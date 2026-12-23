use crate::auth_discovery::{
    home_dir, local_data_dir, nonempty_env, open_url_in_browser, parse_flexible_timestamp,
    read_json_file, read_windows_credential, roaming_config_dir, run_command_with_timeout,
};
#[cfg(target_os = "macos")]
use crate::auth_discovery::read_macos_keychain_secret;
use crate::config::AppConfig;
use crate::crypto_store::{fill_random_bytes, AccountsStore, StoredAntigravityAccount};
use crate::http::{build_url_with_params, parse_query_params, HttpRequest, ParsedUrl};
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant, SystemTime};

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::Antigravity
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        if !AccountsStore::load_default().antigravity.is_empty() {
            return true;
        }
        if !discover_local_accounts().is_empty() {
            return true;
        }
        if !discover_agy_cli_candidates().is_empty() {
            return true;
        }
        !discover_language_server_processes().is_empty()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        refresh_all_accounts(mgr, now)
    }
}

pub(crate) const CLOUD_BASES: [&str; 2] = [
    "https://cloudcode-pa.googleapis.com",
    "https://daily-cloudcode-pa.googleapis.com",
];
pub(crate) const SUMMARY_BASES: [&str; 2] = [
    "https://daily-cloudcode-pa.googleapis.com",
    "https://cloudcode-pa.googleapis.com",
];
pub(crate) const PLAN_PATH: &str = "/v1internal:loadCodeAssist";
pub(crate) const SUMMARY_PATH: &str = "/v1internal:retrieveUserQuotaSummary";
const GOOGLE_OAUTH_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const GOOGLE_OAUTH_SCOPES: &str = "openid email profile https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs";
const DEFAULT_CLIENT_ID: &str =
    "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com";
// Intentional CLI mimicry UA required by Google Cloud Code endpoints.
const USER_AGENT: &str = "antigravity/hub/2.24.0 (aidev_client; os_type=darwin; arch=amd64)";
pub(crate) const CODE_ASSIST_BODY: &str =
    r#"{"metadata":{"ideType":"ANTIGRAVITY","platform":"PLATFORM_UNSPECIFIED","pluginType":"GEMINI"}}"#;
const ARGON_GROUP_NAME: &str = "Gemini 4 Argon";
const AGY_CLI_TIMEOUT: StdDuration = StdDuration::from_secs(4);
const MAX_HTTP_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OAuthClientConfig {
    pub client_id: String,
    pub client_secret: Option<String>,
}

fn has_data_dir_override() -> bool {
    std::env::var_os("SKIVE_DATA_DIR")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("BRIM_DATA_DIR").filter(|v| !v.is_empty()))
        .is_some()
}

pub(crate) fn resolve_oauth_client_config() -> OAuthClientConfig {
    let mut dirs = Vec::new();
    if let Some(dir) = AppConfig::app_data_dir() {
        dirs.push(dir);
    }
    if !has_data_dir_override() {
        dirs.extend(AppConfig::legacy_app_data_dirs());
    }
    resolve_oauth_client_config_from(
        nonempty_env("SKIVE_ANTIGRAVITY_CLIENT_ID")
            .or_else(|| nonempty_env("BRIM_ANTIGRAVITY_CLIENT_ID")),
        nonempty_env("SKIVE_ANTIGRAVITY_CLIENT_SECRET")
            .or_else(|| nonempty_env("BRIM_ANTIGRAVITY_CLIENT_SECRET")),
        &dirs,
    )
}

fn resolve_oauth_client_config_from(
    env_id: Option<String>,
    env_secret: Option<String>,
    candidate_dirs: &[PathBuf],
) -> OAuthClientConfig {
    let mut file_id: Option<String> = None;
    let mut file_secret: Option<String> = None;

    for dir in candidate_dirs {
        let oauth_path = dir.join("antigravity-oauth.json");
        if let Some(val) = read_json_file(&oauth_path) {
            let obj = val
                .get("installed")
                .or_else(|| val.get("web"))
                .unwrap_or(&val);
            if file_id.is_none() {
                file_id = trimmed_str(obj.get("client_id")).map(str::to_string);
            }
            if file_secret.is_none() {
                file_secret = trimmed_str(obj.get("client_secret")).map(str::to_string);
            }
            if file_id.is_some() && file_secret.is_some() {
                break;
            }
        }
    }

    OAuthClientConfig {
        client_id: env_id
            .or(file_id)
            .unwrap_or_else(|| DEFAULT_CLIENT_ID.to_string()),
        client_secret: env_secret.or(file_secret),
    }
}

fn shared_pool_kind(bucket_id: &str) -> Option<QuotaKind> {
    match bucket_id {
        "gemini-5h" => Some(QuotaKind::Session5h),
        "gemini-weekly" => Some(QuotaKind::Weekly7d),
        "3p-5h" => Some(QuotaKind::ClaudePool5h),
        "3p-weekly" => Some(QuotaKind::ClaudePoolWeekly),
        _ => None,
    }
}

fn is_argon_bucket_id(bucket_id: &str) -> bool {
    matches!(bucket_id, "gemini-argon-wtu-weekly" | "gemini-argon-weekly")
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedCodeAssist {
    pub plan_name: Option<String>,
    pub project: Option<String>,
}

pub fn parse_code_assist(raw: &[u8]) -> Option<ParsedCodeAssist> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    let obj = root.as_object()?;

    let plan_name = {
        let paid_tier = obj.get("paidTier").and_then(|v| v.as_object());
        if let Some(pt) = paid_tier {
            match pt.get("id").and_then(|v| v.as_str()) {
                Some("g1-pro-tier") => Some("Google AI Pro".to_string()),
                Some("g1-ultra-tier") => Some("Google AI Ultra".to_string()),
                Some("g1-ultra-lite-tier") => Some("Google AI Ultra Lite".to_string()),
                _ => trimmed_str(pt.get("name")).map(format_plan_name),
            }
        } else {
            let current_tier = obj.get("currentTier").and_then(|v| v.as_object());
            if current_tier.and_then(|t| t.get("id")).and_then(|v| v.as_str())
                == Some("free-tier")
            {
                Some("Free".to_string())
            } else {
                trimmed_str(current_tier.and_then(|t| t.get("name")))
                    .filter(|n| !n.eq_ignore_ascii_case("Antigravity"))
                    .map(format_plan_name)
            }
        }
    };

    let project = trimmed_str(obj.get("cloudaicompanionProject")).map(|s| s.to_string());
    Some(ParsedCodeAssist { plan_name, project })
}

fn trimmed_str(val: Option<&Value>) -> Option<&str> {
    let s = val?.as_str()?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn is_disabled_flag(val: &Value) -> bool {
    match val.get("disabled") {
        Some(d) if !d.is_null() => d.as_bool() != Some(false),
        _ => false,
    }
}

fn format_plan_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for tier in ["Ultra Lite", "Ultra", "Pro"] {
        if lower.contains(&tier.to_ascii_lowercase()) {
            return format!("Google AI {tier}");
        }
    }
    name.split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_groups_owned(raw: &[u8]) -> Option<Vec<Value>> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    let container = root
        .get("response")
        .and_then(|v| v.as_object())
        .or_else(|| root.as_object())?;
    Some(container.get("groups")?.as_array()?.clone())
}

fn bucket_has_usable_quota(bucket: &Value) -> bool {
    if is_disabled_flag(bucket) {
        return false;
    }
    let has_fraction = bucket
        .get("remainingFraction")
        .and_then(|v| v.as_f64())
        .map(f64::is_finite)
        .unwrap_or(false);
    let has_reset = bucket
        .get("resetTime")
        .and_then(parse_flexible_timestamp)
        .is_some();
    has_fraction || has_reset
}

/// Checks if a single summary body already contains all 4 shared pool buckets with usable data.
pub fn is_complete_summary(raw: &[u8]) -> bool {
    let Some(groups) = parse_groups_owned(raw) else {
        return false;
    };
    let mut usable: HashSet<String> = HashSet::new();
    for group in &groups {
        if group.get("displayName").and_then(|v| v.as_str()) == Some(ARGON_GROUP_NAME) {
            continue;
        }
        if let Some(buckets) = group.get("buckets").and_then(|v| v.as_array()) {
            for bucket in buckets {
                if bucket_has_usable_quota(bucket) {
                    if let Some(id) = bucket.get("bucketId").and_then(|v| v.as_str()) {
                        usable.insert(id.to_string());
                    }
                }
            }
        }
    }
    ["gemini-5h", "gemini-weekly", "3p-5h", "3p-weekly"]
        .iter()
        .all(|k| usable.contains(*k))
}

fn parse_bucket_window(kind: QuotaKind, bucket: &Value) -> Option<QuotaWindow> {
    if is_disabled_flag(bucket) {
        return None;
    }
    let resets_at = bucket
        .get("resetTime")
        .and_then(parse_flexible_timestamp);

    let remaining = match bucket.get("remainingFraction").and_then(|v| v.as_f64()) {
        Some(r) if r.is_finite() => r,
        Some(_) => return None,
        // Proto3 omits numeric 0.0 fields: absent remainingFraction with resetTime and not disabled => 0.0 remaining (100% used).
        None if resets_at.is_some() => 0.0,
        None => return None,
    };

    let clamped = remaining.clamp(0.0, 1.0);
    let used_percent = ((1.0 - clamped) * 100.0).round();
    Some(QuotaWindow::new(kind, used_percent, resets_at))
}

fn parse_argon_window(groups: &[Value]) -> Option<QuotaWindow> {
    let mut candidates: HashMap<String, &Value> = HashMap::new();
    for group in groups {
        let is_argon_group =
            group.get("displayName").and_then(|v| v.as_str()) == Some(ARGON_GROUP_NAME);
        let Some(buckets) = group.get("buckets").and_then(|v| v.as_array()) else {
            continue;
        };
        for bucket in buckets {
            let Some(id) = bucket.get("bucketId").and_then(|v| v.as_str()) else {
                continue;
            };
            if shared_pool_kind(id).is_some() {
                continue;
            }
            let is_weekly = bucket.get("window").and_then(|v| v.as_str()) == Some("weekly");
            if is_argon_bucket_id(id) || (is_argon_group && is_weekly) {
                candidates.insert(id.to_string(), bucket);
            }
        }
    }
    if candidates.len() != 1 {
        return None;
    }
    let bucket = candidates.values().next().copied()?;
    parse_bucket_window(QuotaKind::ArgonWeekly, bucket)
}

fn kind_sort_rank(kind: QuotaKind) -> usize {
    match kind {
        QuotaKind::Session5h => 0,
        QuotaKind::Weekly7d => 1,
        QuotaKind::ArgonWeekly => 2,
        QuotaKind::ClaudePool5h => 3,
        QuotaKind::ClaudePoolWeekly => 4,
        _ => 99,
    }
}

/// Maps one or more `RetrieveUserQuotaSummary` responses (daily host first).
/// Respects Proto3 zero-omission when `resetTime` is present and bucket is not disabled.
pub fn parse_quota_summary(bodies: &[&[u8]]) -> Option<Vec<QuotaWindow>> {
    let group_lists: Vec<Vec<Value>> = bodies
        .iter()
        .filter_map(|b| parse_groups_owned(b))
        .collect();
    if group_lists.is_empty() {
        return None;
    }

    let mut windows: Vec<QuotaWindow> = Vec::new();
    for groups in &group_lists {
        for group in groups {
            if group.get("displayName").and_then(|v| v.as_str()) == Some(ARGON_GROUP_NAME) {
                continue;
            }
            let Some(buckets) = group.get("buckets").and_then(|v| v.as_array()) else {
                continue;
            };
            for bucket in buckets {
                let Some(id) = bucket.get("bucketId").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(kind) = shared_pool_kind(id) else {
                    continue;
                };
                if windows.iter().any(|w| w.kind == kind) {
                    continue;
                }
                if let Some(w) = parse_bucket_window(kind, bucket) {
                    windows.push(w);
                }
            }
        }
    }

    if let Some(argon) = group_lists.iter().find_map(|g| parse_argon_window(g)) {
        windows.push(argon);
    }

    windows.sort_by_key(|w| kind_sort_rank(w.kind));
    Some(windows)
}

pub(crate) enum CloudHttpResp {
    Ok(Vec<u8>),
    Status(u16, Option<String>),
    TransportErr,
}

pub(crate) fn post_cloudcode(url: &str, access_token: &str, body_str: &str) -> CloudHttpResp {
    let res = HttpRequest::post(url)
        .connect_timeout(StdDuration::from_secs(6))
        .read_timeout(StdDuration::from_secs(12))
        .write_timeout(StdDuration::from_secs(6))
        .max_body_bytes(MAX_HTTP_BYTES)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Content-Type", "application/json")
        .header("User-Agent", USER_AGENT)
        .body_string(body_str)
        .send();

    match res {
        Ok(resp) if (200..300).contains(&resp.status) => CloudHttpResp::Ok(resp.body),
        Ok(resp) => {
            let retry = resp.header("Retry-After").map(str::to_string);
            CloudHttpResp::Status(resp.status, retry)
        }
        Err(_) => CloudHttpResp::TransportErr,
    }
}

pub(crate) enum RefreshOutcome {
    Refreshed { token: String, expires_in: i64 },
    MissingSecret,
    Rejected,
    Unavailable,
}

pub(crate) fn refresh_google_token_with_oauth(
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
) -> RefreshOutcome {
    if client_id == DEFAULT_CLIENT_ID && client_secret.is_none() {
        return RefreshOutcome::MissingSecret;
    }

    let mut form: Vec<(&str, &str)> = vec![
        ("client_id", client_id),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
    ];
    if let Some(secret) = client_secret {
        if !secret.is_empty() {
            form.push(("client_secret", secret));
        }
    }

    let res = HttpRequest::post(GOOGLE_OAUTH_TOKEN_URL)
        .connect_timeout(StdDuration::from_secs(6))
        .read_timeout(StdDuration::from_secs(12))
        .write_timeout(StdDuration::from_secs(6))
        .max_body_bytes(MAX_HTTP_BYTES)
        .form_body(&form)
        .send();

    match res {
        Ok(resp) if (200..300).contains(&resp.status) => {
            let Ok(val) = resp.json::<Value>() else {
                return RefreshOutcome::Unavailable;
            };
            let Some(tok) = val
                .get("access_token")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            else {
                return RefreshOutcome::Unavailable;
            };
            let exp = val.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(3600);
            RefreshOutcome::Refreshed {
                token: tok.to_string(),
                expires_in: exp,
            }
        }
        Ok(resp) if matches!(resp.status, 408 | 429) => RefreshOutcome::Unavailable,
        Ok(resp) if (400..=499).contains(&resp.status) => RefreshOutcome::Rejected,
        _ => RefreshOutcome::Unavailable,
    }
}

pub(crate) enum QuotaReadResult {
    Success(Vec<QuotaWindow>),
    TokenRefused,
    Denied,
    RateLimited(Option<i64>),
    Unavailable(String),
}

pub(crate) fn read_quota_once(
    access_token: &str,
    project: Option<&str>,
    now: DateTime<Utc>,
) -> QuotaReadResult {
    let body_str = match project {
        Some(p) => json!({ "project": p }).to_string(),
        None => "{}".to_string(),
    };

    let mut ok_bodies: Vec<Vec<u8>> = Vec::new();
    let mut saw_401 = false;
    let mut denied_count = 0usize;
    let mut saw_429: Option<i64> = None;
    let mut saw_outage = false;

    for (idx, base) in SUMMARY_BASES.iter().enumerate() {
        let url = format!("{base}{SUMMARY_PATH}");
        match post_cloudcode(&url, access_token, &body_str) {
            CloudHttpResp::Ok(bytes) => {
                let complete = idx == 0 && is_complete_summary(&bytes);
                ok_bodies.push(bytes);
                if complete {
                    break;
                }
            }
            CloudHttpResp::Status(429, retry) => {
                let wait = parse_retry_after(retry.as_deref(), now);
                saw_429 = saw_429.or(wait);
            }
            CloudHttpResp::Status(408 | 500..=599, _) | CloudHttpResp::TransportErr => {
                // Fall back to production cloudcode-pa host when daily host has an outage.
                saw_outage = true;
            }
            CloudHttpResp::Status(401, _) => saw_401 = true,
            CloudHttpResp::Status(403, _) => denied_count += 1,
            CloudHttpResp::Status(_, _) => {}
        }
    }

    if !ok_bodies.is_empty() {
        let refs: Vec<&[u8]> = ok_bodies.iter().map(|v| v.as_slice()).collect();
        if let Some(windows) = parse_quota_summary(&refs) {
            return QuotaReadResult::Success(windows);
        }
        return QuotaReadResult::Unavailable("Invalid quota response shape".to_string());
    }
    if saw_401 {
        return QuotaReadResult::TokenRefused;
    }
    if denied_count == SUMMARY_BASES.len() {
        return QuotaReadResult::Denied;
    }
    if let Some(wait) = saw_429 {
        return QuotaReadResult::RateLimited(Some(wait));
    }
    if saw_outage {
        return QuotaReadResult::Unavailable("Quota hosts temporarily unreachable".to_string());
    }
    QuotaReadResult::Unavailable("Quota service unavailable".to_string())
}

pub(crate) fn fetch_code_assist(access_token: &str) -> Result<ParsedCodeAssist, u16> {
    let mut saw_401 = false;
    let mut saw_403 = false;
    for base in CLOUD_BASES {
        let url = format!("{base}{PLAN_PATH}");
        match post_cloudcode(&url, access_token, CODE_ASSIST_BODY) {
            CloudHttpResp::Ok(bytes) => {
                if let Some(parsed) = parse_code_assist(&bytes) {
                    return Ok(parsed);
                }
            }
            CloudHttpResp::Status(401, _) => saw_401 = true,
            CloudHttpResp::Status(403, _) => saw_403 = true,
            _ => {}
        }
    }
    if saw_401 {
        Err(401)
    } else if saw_403 {
        Err(403)
    } else {
        Err(503)
    }
}

// =============================================================================
// Tier 1: Official `agy usage --json` CLI discovery & parser
// =============================================================================

fn discover_agy_cli_candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let exe_name = if cfg!(target_os = "windows") {
        "agy.exe"
    } else {
        "agy"
    };

    // 1. PATH entries
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() && !out.contains(&candidate) {
                out.push(candidate);
            }
        }
    }

    // 2. T3 tools directory (newest mtime first)
    if let Some(home) = home_dir() {
        let t3_root = home.join(".t3").join("tools").join("antigravity-acp");
        let mut t3_bins: Vec<(SystemTime, PathBuf)> = Vec::new();
        if let Ok(plat_dirs) = fs::read_dir(&t3_root) {
            for plat in plat_dirs.flatten() {
                let versions_dir = plat.path().join("versions");
                if let Ok(vers) = fs::read_dir(&versions_dir) {
                    for ver in vers.flatten() {
                        let bin = ver.path().join(exe_name);
                        if bin.is_file() {
                            let mtime = bin
                                .metadata()
                                .and_then(|m| m.modified())
                                .unwrap_or(SystemTime::UNIX_EPOCH);
                            t3_bins.push((mtime, bin));
                        }
                    }
                }
            }
        }
        t3_bins.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, bin) in t3_bins {
            if !out.contains(&bin) {
                out.push(bin);
            }
        }
    }

    // 3. Standard install locations
    #[cfg(target_os = "windows")]
    if let Some(local) = local_data_dir() {
        let p = local.join("Programs").join("antigravity").join("agy.exe");
        if p.is_file() && !out.contains(&p) {
            out.push(p);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for static_p in ["/opt/homebrew/bin/agy", "/usr/local/bin/agy"] {
            let p = PathBuf::from(static_p);
            if p.is_file() && !out.contains(&p) {
                out.push(p);
            }
        }
        if let Some(home) = home_dir() {
            let p = home.join(".local").join("bin").join("agy");
            if p.is_file() && !out.contains(&p) {
                out.push(p);
            }
        }
    }

    out
}

fn probe_agy_cli_usage() -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>)> {
    for bin in discover_agy_cli_candidates().into_iter().take(4) {
        let mut cmd = Command::new(&bin);
        cmd.args(["usage", "--json"]);
        let Some(out) = run_command_with_timeout(&mut cmd, AGY_CLI_TIMEOUT) else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        if let Some(parsed) = parse_agy_usage_json(&out.stdout) {
            return Some(parsed);
        }
    }
    None
}

fn parse_agy_usage_json(
    raw: &[u8],
) -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>)> {
    let text = std::str::from_utf8(raw).ok()?.trim();
    if text.is_empty() || text.to_ascii_lowercase().contains("please sign in") {
        return None;
    }
    let root: Value = serde_json::from_str(text).ok()?;
    if let Some(err) = root.get("error").and_then(Value::as_str) {
        if !err.trim().is_empty() {
            return None;
        }
    }

    let email = trimmed_str(root.get("email"))
        .or_else(|| trimmed_str(root.get("account")))
        .or_else(|| trimmed_str(root.get("user").and_then(|u| u.get("email"))))
        .map(str::to_string);
    let plan = trimmed_str(root.get("plan"))
        .or_else(|| trimmed_str(root.get("planName")))
        .or_else(|| trimmed_str(root.get("tier")))
        .or_else(|| trimmed_str(root.get("userStatus").and_then(|u| u.get("planStatus")).and_then(|p| p.get("planInfo")).and_then(|i| i.get("planName"))))
        .map(format_plan_name);

    if let Some(windows) = parse_quota_summary(std::slice::from_ref(&text.as_bytes())) {
        if !windows.is_empty() {
            return Some((email, plan, windows));
        }
    }
    if let Some((ls_email, ls_plan, windows)) = parse_language_server_user_status(text.as_bytes()) {
        if !windows.is_empty() {
            return Some((email.or(ls_email), plan.or(ls_plan), windows));
        }
    }

    let arr = root
        .get("windows")
        .or_else(|| root.get("quotas"))
        .or_else(|| root.get("buckets"))
        .or_else(|| root.get("limits"))
        .and_then(Value::as_array)?;

    let mut windows = Vec::new();
    for item in arr {
        if is_disabled_flag(item) {
            continue;
        }
        let id = trimmed_str(item.get("bucketId"))
            .or_else(|| trimmed_str(item.get("id")))
            .or_else(|| trimmed_str(item.get("name")))
            .or_else(|| trimmed_str(item.get("label")))
            .or_else(|| trimmed_str(item.get("model")))
            .unwrap_or("");
        let kind = shared_pool_kind(id).unwrap_or_else(|| classify_model_label(id));
        if windows.iter().any(|w: &QuotaWindow| w.kind == kind) {
            continue;
        }
        let resets_at = item
            .get("resetTime")
            .or_else(|| item.get("reset_time"))
            .or_else(|| item.get("resetsAt"))
            .or_else(|| item.get("resets_at"))
            .and_then(parse_flexible_timestamp);

        let used_percent = if let Some(u) = item
            .get("usedPercent")
            .or_else(|| item.get("used_percent"))
            .or_else(|| item.get("utilization"))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            u.clamp(0.0, 100.0)
        } else if let Some(rem_frac) = item
            .get("remainingFraction")
            .or_else(|| item.get("remaining_fraction"))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            ((1.0 - rem_frac.clamp(0.0, 1.0)) * 100.0).round()
        } else if let Some(rem_pct) = item
            .get("remainingPercent")
            .or_else(|| item.get("remaining_percent"))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            (100.0 - rem_pct.clamp(0.0, 100.0)).round()
        } else if resets_at.is_some() {
            // Proto3 zero-omission.
            100.0
        } else {
            continue;
        };

        windows.push(QuotaWindow::new(kind, used_percent, resets_at));
    }

    if windows.is_empty() {
        return None;
    }
    windows.sort_by_key(|w| kind_sort_rank(w.kind));
    Some((email, plan, windows))
}

// =============================================================================
// Tier 2: Native cross-OS local language server discovery & probing
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
struct PortTarget {
    port: u16,
    has_v4: bool,
    has_v6: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LanguageServerTarget {
    pid: Option<u32>,
    csrf_token: String,
    /// Actual OS listening ports for this PID come FIRST, followed by cmdline fallback ports.
    ports: Vec<PortTarget>,
}

fn contains_token_agy(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let needle = b"agy";
    let mut start = 0;
    while let Some(rel) = lower[start..].find("agy") {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after_idx = idx + needle.len();
        let after_ok = after_idx >= bytes.len() || !bytes[after_idx].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_antigravity_process_match(exe_or_path: &str, cmdline: &str) -> bool {
    let exe_l = exe_or_path.to_ascii_lowercase();
    let cmd_l = cmdline.to_ascii_lowercase();
    let is_candidate = exe_l.contains("language_server")
        || cmd_l.contains("language_server")
        || exe_l.ends_with("agy.exe")
        || exe_l.ends_with("/agy")
        || exe_l == "agy"
        || contains_token_agy(&cmd_l);
    if !is_candidate {
        return false;
    }
    let has_ag = cmd_l.contains("antigravity")
        || exe_l.contains("antigravity")
        || contains_token_agy(&cmd_l);
    let is_other_ide = cmd_l.contains("windsurf") || cmd_l.contains("codeium");
    if is_other_ide && !has_ag {
        return false;
    }
    true
}

fn parse_language_server_cmdline(line: &str) -> Option<(String, Vec<u16>)> {
    if !is_antigravity_process_match("", line) {
        return None;
    }
    let tokens = split_cmdline_tokens(line);
    let mut csrf: Option<String> = None;
    let mut ports: Vec<u16> = Vec::new();

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        if let Some(val) = tok
            .strip_prefix("--csrf_token=")
            .or_else(|| tok.strip_prefix("-csrf_token="))
            .or_else(|| tok.strip_prefix("--extension_server_csrf_token="))
        {
            if !val.trim().is_empty() && csrf.is_none() {
                csrf = Some(val.trim().to_string());
            }
        } else if matches!(
            tok,
            "--csrf_token" | "-csrf_token" | "--extension_server_csrf_token"
        ) {
            if let Some(next) = tokens.get(i + 1) {
                if !next.trim().is_empty() && csrf.is_none() {
                    csrf = Some(next.trim().to_string());
                    i += 1;
                }
            }
        } else if let Some(val) = tok
            .strip_prefix("--extension_server_port=")
            .or_else(|| tok.strip_prefix("--http_server_port="))
            .or_else(|| tok.strip_prefix("--https_server_port="))
            .or_else(|| tok.strip_prefix("--server_port="))
        {
            if let Ok(p) = val.parse::<u16>() {
                if p > 0 && !ports.contains(&p) {
                    ports.push(p);
                }
            }
        } else if matches!(
            tok,
            "--extension_server_port" | "--http_server_port" | "--https_server_port" | "--server_port"
        ) {
            if let Some(next) = tokens.get(i + 1) {
                if let Ok(p) = next.parse::<u16>() {
                    if p > 0 && !ports.contains(&p) {
                        ports.push(p);
                        i += 1;
                    }
                }
            }
        }
        i += 1;
    }

    csrf.map(|c| (c, ports))
}

fn split_cmdline_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes: Option<char> = None;

    for ch in input.chars() {
        match in_quotes {
            Some(q) if ch == q => in_quotes = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => in_quotes = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn merge_ports(actual_listening: Vec<PortTarget>, cmdline_ports: Vec<u16>) -> Vec<PortTarget> {
    let mut merged = actual_listening;
    for p in cmdline_ports {
        if !merged.iter().any(|existing| existing.port == p) {
            merged.push(PortTarget {
                port: p,
                has_v4: true,
                has_v6: false,
            });
        }
    }
    merged
}

fn env_language_server_target() -> Option<LanguageServerTarget> {
    let addr = nonempty_env("ANTIGRAVITY_LS_ADDRESS")?;
    let csrf = nonempty_env("ANTIGRAVITY_CSRF_TOKEN")?;
    let normalized = if addr.contains("://") {
        addr
    } else {
        format!("http://{addr}")
    };
    let parsed = ParsedUrl::parse(&normalized).ok()?;
    let is_v6 = parsed.host == "::1";
    Some(LanguageServerTarget {
        pid: None,
        csrf_token: csrf,
        ports: vec![PortTarget {
            port: parsed.port,
            has_v4: !is_v6,
            has_v6: is_v6,
        }],
    })
}

fn discover_language_server_processes() -> Vec<LanguageServerTarget> {
    let mut targets = Vec::new();
    if let Some(env_target) = env_language_server_target() {
        targets.push(env_target);
    }
    targets.extend(discover_os_language_server_processes());
    targets
}

#[cfg(target_os = "windows")]
fn discover_os_language_server_processes() -> Vec<LanguageServerTarget> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() && !self.0.0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    let Ok(snap_handle) = snap else {
        return Vec::new();
    };
    if snap_handle == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let _snap_guard = HandleGuard(snap_handle);

    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap_handle, &mut entry) }.is_err() {
        return Vec::new();
    }

    let mut candidates: Vec<(u32, String)> = Vec::new();
    loop {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        let exe_l = exe_name.to_ascii_lowercase();
        if exe_l.contains("language_server") || exe_l == "agy.exe" || exe_l == "agy" {
            candidates.push((entry.th32ProcessID, exe_name));
        }
        if unsafe { Process32NextW(snap_handle, &mut entry) }.is_err() {
            break;
        }
    }

    if candidates.is_empty() {
        return Vec::new();
    }

    let listener_map = collect_windows_tcp_listeners();
    let env_csrf = nonempty_env("ANTIGRAVITY_CSRF_TOKEN");
    let mut targets = Vec::new();

    for (pid, exe_name) in candidates {
        let Some(cmdline) = query_process_cmdline_windows(pid) else {
            continue;
        };
        if !is_antigravity_process_match(&exe_name, &cmdline) {
            continue;
        }
        let actual_ports = listener_map.get(&pid).cloned().unwrap_or_default();
        if let Some((csrf, cmd_ports)) = parse_language_server_cmdline(&cmdline) {
            let ports = merge_ports(actual_ports, cmd_ports);
            if !ports.is_empty() {
                targets.push(LanguageServerTarget {
                    pid: Some(pid),
                    csrf_token: csrf,
                    ports,
                });
            }
        } else if let Some(ref csrf) = env_csrf {
            if !actual_ports.is_empty() {
                targets.push(LanguageServerTarget {
                    pid: Some(pid),
                    csrf_token: csrf.clone(),
                    ports: actual_ports,
                });
            }
        }
    }

    targets
}

#[cfg(target_os = "windows")]
pub(crate) fn query_process_cmdline_windows(pid: u32) -> Option<String> {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::{s, w};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    type NtQueryInformationProcessFn =
        unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;

    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
    const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
    const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005u32 as i32;

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *const u16,
    }

    static NT_QUERY: OnceLock<Option<NtQueryInformationProcessFn>> = OnceLock::new();
    let nt_query = (*NT_QUERY.get_or_init(|| unsafe {
        let hmod = GetModuleHandleW(w!("ntdll.dll"))
            .or_else(|_| LoadLibraryW(w!("ntdll.dll")))
            .ok()?;
        let proc = GetProcAddress(hmod, s!("NtQueryInformationProcess"))?;
        Some(std::mem::transmute::<_, NtQueryInformationProcessFn>(proc))
    }))?;

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    struct ProcGuard(HANDLE);
    impl Drop for ProcGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let _guard = ProcGuard(handle);

    let mut byte_len: usize = 4096;
    for _ in 0..4 {
        let u64_len = (byte_len + 7) / 8;
        let mut buf: Vec<u64> = vec![0u64; u64_len];
        let mut needed: u32 = 0;
        let status = unsafe {
            nt_query(
                handle,
                PROCESS_COMMAND_LINE_INFORMATION,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut needed,
            )
        };
        if status == 0 {
            let start_addr = buf.as_ptr() as usize;
            let end_addr = start_addr + buf.len() * 8;
            let us = unsafe { &*(buf.as_ptr().cast::<UnicodeString>()) };
            let str_bytes = us.length as usize;
            if str_bytes == 0 || us.buffer.is_null() || (str_bytes % 2) != 0 {
                return None;
            }
            let ptr_addr = us.buffer as usize;
            if ptr_addr < start_addr || ptr_addr.checked_add(str_bytes)? > end_addr {
                return None;
            }
            let u16s = unsafe { std::slice::from_raw_parts(us.buffer, str_bytes / 2) };
            return Some(String::from_utf16_lossy(u16s));
        }
        if matches!(
            status,
            STATUS_INFO_LENGTH_MISMATCH | STATUS_BUFFER_TOO_SMALL | STATUS_BUFFER_OVERFLOW
        ) {
            let next = (needed as usize).max(byte_len.saturating_mul(2));
            if next > 262_144 {
                return None;
            }
            byte_len = next;
        } else {
            return None;
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn collect_windows_tcp_listeners() -> HashMap<u32, Vec<PortTarget>> {
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    let mut out: HashMap<u32, Vec<PortTarget>> = HashMap::new();

    fn record_port(map: &mut HashMap<u32, Vec<PortTarget>>, pid: u32, port: u16, is_v6: bool) {
        if port == 0 {
            return;
        }
        let list = map.entry(pid).or_default();
        if let Some(existing) = list.iter_mut().find(|p| p.port == port) {
            if is_v6 {
                existing.has_v6 = true;
            } else {
                existing.has_v4 = true;
            }
        } else {
            list.push(PortTarget {
                port,
                has_v4: !is_v6,
                has_v6: is_v6,
            });
        }
    }

    // IPv4 listeners
    let mut size: u32 = 16_384;
    for _ in 0..4 {
        let mut buf: Vec<u64> = vec![0u64; ((size as usize) + 7) / 8];
        let mut actual = (buf.len() * 8) as u32;
        let rc = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr().cast()),
                &mut actual,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if rc == 0 {
            let table = unsafe { &*(buf.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>()) };
            let count = table.dwNumEntries as usize;
            let row_ptr = std::ptr::addr_of!(table.table[0]);
            let max_rows = (buf.len() * 8).saturating_sub(4)
                / std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
            for i in 0..count.min(max_rows) {
                let row = unsafe { &*row_ptr.add(i) };
                let port = u16::from_be(row.dwLocalPort as u16);
                record_port(&mut out, row.dwOwningPid, port, false);
            }
            break;
        } else if rc == ERROR_INSUFFICIENT_BUFFER.0 && actual > size && actual <= 4 * 1024 * 1024 {
            size = actual;
        } else {
            break;
        }
    }

    // IPv6 listeners
    size = 16_384;
    for _ in 0..4 {
        let mut buf: Vec<u64> = vec![0u64; ((size as usize) + 7) / 8];
        let mut actual = (buf.len() * 8) as u32;
        let rc = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr().cast()),
                &mut actual,
                false,
                AF_INET6.0 as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if rc == 0 {
            let table = unsafe { &*(buf.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>()) };
            let count = table.dwNumEntries as usize;
            let row_ptr = std::ptr::addr_of!(table.table[0]);
            let max_rows = (buf.len() * 8).saturating_sub(4)
                / std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
            for i in 0..count.min(max_rows) {
                let row = unsafe { &*row_ptr.add(i) };
                let port = u16::from_be(row.dwLocalPort as u16);
                record_port(&mut out, row.dwOwningPid, port, true);
            }
            break;
        } else if rc == ERROR_INSUFFICIENT_BUFFER.0 && actual > size && actual <= 4 * 1024 * 1024 {
            size = actual;
        } else {
            break;
        }
    }

    out
}

#[cfg(not(target_os = "windows"))]
fn discover_os_language_server_processes() -> Vec<LanguageServerTarget> {
    #[cfg(target_os = "linux")]
    {
        if let Some(targets) = discover_linux_proc_language_servers() {
            if !targets.is_empty() {
                return targets;
            }
        }
    }

    // `ps -awwx` avoids 80-column command truncation on macOS and Linux.
    let mut cmd = Command::new("ps");
    cmd.args(["-awwx", "-o", "pid=,command="]);
    let Some(out) = run_command_with_timeout(&mut cmd, StdDuration::from_secs(2)) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut targets = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let Some((pid_str, cmdline)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let pid = pid_str.trim().parse::<u32>().ok();
        if let Some((csrf, cmd_ports)) = parse_language_server_cmdline(cmdline) {
            let actual = pid.map(discover_unix_listening_ports).unwrap_or_default();
            let ports = merge_ports(actual, cmd_ports);
            if !ports.is_empty() {
                targets.push(LanguageServerTarget {
                    pid,
                    csrf_token: csrf,
                    ports,
                });
            }
        }
    }
    targets
}

#[cfg(target_os = "linux")]
fn discover_linux_proc_language_servers() -> Option<Vec<LanguageServerTarget>> {
    let entries = fs::read_dir("/proc").ok()?;
    let env_csrf = nonempty_env("ANTIGRAVITY_CSRF_TOKEN");
    let tcp_v4 = parse_proc_net_tcp_listeners("/proc/net/tcp");
    let tcp_v6 = parse_proc_net_tcp_listeners("/proc/net/tcp6");
    let mut targets = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let cmd_bytes = match fs::read(entry.path().join("cmdline")) {
            Ok(b) if !b.is_empty() => b,
            _ => continue,
        };
        let cmdline = cmd_bytes
            .split(|&b| b == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        let exe_path = fs::read_link(entry.path().join("exe"))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !is_antigravity_process_match(&exe_path, &cmdline) {
            continue;
        }
        let mut actual_ports = proc_fd_listening_ports(&entry.path().join("fd"), &tcp_v4, &tcp_v6);
        if actual_ports.is_empty() {
            actual_ports = discover_unix_listening_ports(pid);
        }
        if let Some((csrf, cmd_ports)) = parse_language_server_cmdline(&cmdline) {
            let ports = merge_ports(actual_ports, cmd_ports);
            if !ports.is_empty() {
                targets.push(LanguageServerTarget {
                    pid: Some(pid),
                    csrf_token: csrf,
                    ports,
                });
            }
        } else if let Some(ref csrf) = env_csrf {
            if !actual_ports.is_empty() {
                targets.push(LanguageServerTarget {
                    pid: Some(pid),
                    csrf_token: csrf.clone(),
                    ports: actual_ports,
                });
            }
        }
    }
    Some(targets)
}

#[cfg(target_os = "linux")]
fn parse_proc_net_tcp_listeners(path: &str) -> HashMap<u64, u16> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 10 || cols[3] != "0A" {
            continue;
        }
        let Some((_, port_hex)) = cols[1].rsplit_once(':') else {
            continue;
        };
        let (Ok(port), Ok(inode)) = (u16::from_str_radix(port_hex, 16), cols[9].parse::<u64>())
        else {
            continue;
        };
        if port > 0 && inode > 0 {
            map.insert(inode, port);
        }
    }
    map
}

#[cfg(target_os = "linux")]
fn proc_fd_listening_ports(
    fd_dir: &Path,
    v4: &HashMap<u64, u16>,
    v6: &HashMap<u64, u16>,
) -> Vec<PortTarget> {
    let mut ports: Vec<PortTarget> = Vec::new();
    let Ok(rd) = fs::read_dir(fd_dir) else {
        return ports;
    };
    for entry in rd.flatten() {
        let Ok(target) = fs::read_link(entry.path()) else {
            continue;
        };
        let s = target.to_string_lossy();
        let Some(inode_str) = s.strip_prefix("socket:[").and_then(|r| r.strip_suffix(']')) else {
            continue;
        };
        let Ok(inode) = inode_str.parse::<u64>() else {
            continue;
        };
        if let Some(&port) = v4.get(&inode) {
            if let Some(p) = ports.iter_mut().find(|p| p.port == port) {
                p.has_v4 = true;
            } else {
                ports.push(PortTarget {
                    port,
                    has_v4: true,
                    has_v6: false,
                });
            }
        }
        if let Some(&port) = v6.get(&inode) {
            if let Some(p) = ports.iter_mut().find(|p| p.port == port) {
                p.has_v6 = true;
            } else {
                ports.push(PortTarget {
                    port,
                    has_v4: false,
                    has_v6: true,
                });
            }
        }
    }
    ports
}

#[cfg(not(target_os = "windows"))]
fn discover_unix_listening_ports(pid: u32) -> Vec<PortTarget> {
    #[cfg(target_os = "linux")]
    {
        let mut ss_cmd = Command::new("ss");
        ss_cmd.args(["-tlnp"]);
        if let Some(out) = run_command_with_timeout(&mut ss_cmd, StdDuration::from_secs(2)) {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let needle = format!("pid={pid},");
                let needle_end = format!("pid={pid})");
                let mut ports: Vec<PortTarget> = Vec::new();
                for line in text.lines() {
                    if !(line.contains(&needle) || line.contains(&needle_end)) {
                        continue;
                    }
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() < 4 {
                        continue;
                    }
                    let local = cols[3];
                    let is_v6 = local.starts_with('[') || local.matches(':').count() > 1;
                    if let Some((_, p_str)) = local.rsplit_once(':') {
                        if let Ok(port) = p_str.parse::<u16>() {
                            if port > 0 {
                                if let Some(e) = ports.iter_mut().find(|e| e.port == port) {
                                    if is_v6 {
                                        e.has_v6 = true;
                                    } else {
                                        e.has_v4 = true;
                                    }
                                } else {
                                    ports.push(PortTarget {
                                        port,
                                        has_v4: !is_v6,
                                        has_v6: is_v6,
                                    });
                                }
                            }
                        }
                    }
                }
                if !ports.is_empty() {
                    return ports;
                }
            }
        }
    }

    let pid_arg = pid.to_string();
    let mut cmd = Command::new("lsof");
    cmd.args(["-nP", "-a", "-p", &pid_arg, "-iTCP", "-sTCP:LISTEN"]);
    let Some(out) = run_command_with_timeout(&mut cmd, StdDuration::from_secs(2)) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut ports: Vec<PortTarget> = Vec::new();
    for line in text.lines() {
        let is_v6 = line.contains("[::") || line.contains("IPv6");
        if let Some(idx) = line.rfind(':') {
            let after = &line[idx + 1..];
            let port_str = after.split_whitespace().next().unwrap_or("");
            if let Ok(port) = port_str.parse::<u16>() {
                if port > 0 {
                    if let Some(e) = ports.iter_mut().find(|e| e.port == port) {
                        if is_v6 {
                            e.has_v6 = true;
                        } else {
                            e.has_v4 = true;
                        }
                    } else {
                        ports.push(PortTarget {
                            port,
                            has_v4: !is_v6,
                            has_v6: is_v6,
                        });
                    }
                }
            }
        }
    }
    ports
}

fn classify_model_label(label: &str) -> QuotaKind {
    let lower = label.to_ascii_lowercase();
    let is_weekly = lower.contains("week");
    let is_3p = lower.contains("claude")
        || lower.contains("opus")
        || lower.contains("sonnet")
        || lower.contains("haiku")
        || lower.contains("anthropic")
        || lower.contains("gpt")
        || lower.contains("openai")
        || lower.contains("deepseek")
        || lower.contains("llama")
        || lower.contains("qwen")
        || lower.contains("mistral")
        || lower.contains("3p")
        || lower.contains("third-party")
        || lower.contains("third_party")
        || contains_o_series_token(&lower);

    if is_3p {
        if is_weekly {
            QuotaKind::ClaudePoolWeekly
        } else {
            QuotaKind::ClaudePool5h
        }
    } else if lower.contains("argon") {
        QuotaKind::ArgonWeekly
    } else if is_weekly {
        QuotaKind::Weekly7d
    } else {
        QuotaKind::Session5h
    }
}

fn contains_o_series_token(lower: &str) -> bool {
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| matches!(tok, "o1" | "o3" | "o4"))
}

fn parse_language_server_user_status(
    raw: &[u8],
) -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>)> {
    if let Some(windows) = parse_quota_summary(&[raw]) {
        if !windows.is_empty() {
            return Some((None, None, windows));
        }
    }

    let root: Value = serde_json::from_slice(raw).ok()?;
    let status = root.get("userStatus").unwrap_or(&root);
    let email = trimmed_str(status.get("email")).map(str::to_string);
    let plan_name = trimmed_str(
        status
            .get("planStatus")
            .and_then(|p| p.get("planInfo"))
            .and_then(|i| i.get("planName")),
    )
    .or_else(|| trimmed_str(status.get("userTier").and_then(|t| t.get("name"))))
    .map(format_plan_name);

    let configs = status
        .get("cascadeModelConfigData")
        .and_then(|c| c.get("clientModelConfigs"))
        .and_then(|c| c.as_array())?;

    let mut best: HashMap<QuotaKind, QuotaWindow> = HashMap::new();
    for cfg in configs {
        let Some(quota) = cfg.get("quotaInfo") else {
            continue;
        };
        if is_disabled_flag(quota) || is_disabled_flag(cfg) {
            continue;
        }
        let resets_at = quota
            .get("resetTime")
            .and_then(parse_flexible_timestamp);

        let rem = match quota.get("remainingFraction").and_then(|v| v.as_f64()) {
            Some(r) if r.is_finite() => r,
            Some(_) => continue,
            None if resets_at.is_some() => 0.0,
            None => continue,
        };
        let label = trimmed_str(cfg.get("label"))
            .or_else(|| trimmed_str(cfg.get("modelOrAlias").and_then(|m| m.get("model"))))
            .unwrap_or("");
        let kind = classify_model_label(label);

        let used_percent = ((1.0 - rem.clamp(0.0, 1.0)) * 100.0).round();
        let replace = match best.get(&kind) {
            Some(prev) => used_percent > prev.used_percent,
            None => true,
        };
        if replace {
            best.insert(kind, QuotaWindow::new(kind, used_percent, resets_at));
        }
    }

    if best.is_empty() {
        return None;
    }

    let mut windows: Vec<QuotaWindow> = best.into_values().collect();
    windows.sort_by_key(|w| kind_sort_rank(w.kind));
    Some((email, plan_name, windows))
}

fn probe_urls_for_port(pt: &PortTarget) -> Vec<String> {
    let mut urls = Vec::new();
    if pt.has_v4 || !pt.has_v6 {
        urls.push(format!(
            "https://127.0.0.1:{}/exa.language_server_pb.LanguageServerService/GetUserStatus",
            pt.port
        ));
        urls.push(format!(
            "http://127.0.0.1:{}/exa.language_server_pb.LanguageServerService/GetUserStatus",
            pt.port
        ));
    }
    if pt.has_v6 {
        urls.push(format!(
            "https://[::1]:{}/exa.language_server_pb.LanguageServerService/GetUserStatus",
            pt.port
        ));
        urls.push(format!(
            "http://[::1]:{}/exa.language_server_pb.LanguageServerService/GetUserStatus",
            pt.port
        ));
    }
    urls
}

fn probe_local_language_server() -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>)> {
    let targets = discover_language_server_processes();
    let body = json!({
        "metadata": {
            "ideName": "antigravity",
            "extensionName": "antigravity",
            "locale": "en"
        }
    })
    .to_string();

    for target in targets {
        for pt in target.ports.into_iter().take(8) {
            for url in probe_urls_for_port(&pt) {
                let res = HttpRequest::post(url)
                    .timeout(StdDuration::from_millis(1500))
                    .max_body_bytes(MAX_HTTP_BYTES)
                    .allow_loopback_self_signed(true)
                    .header("Content-Type", "application/json")
                    .header("Connect-Protocol-Version", "1")
                    .header("X-Codeium-Csrf-Token", &target.csrf_token)
                    .body_string(&body)
                    .send();

                if let Ok(resp) = res {
                    if (200..300).contains(&resp.status) {
                        if let Some(parsed) = parse_language_server_user_status(&resp.body) {
                            return Some(parsed);
                        }
                    }
                }
            }
        }
    }
    None
}

fn try_local_tiers() -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>, &'static str)> {
    if let Some((email, plan, windows)) = probe_agy_cli_usage() {
        return Some((email, plan, windows, "agy-cli"));
    }
    if let Some((email, plan, windows)) = probe_local_language_server() {
        return Some((email, plan, windows, "local-language-server"));
    }
    None
}

// =============================================================================
// Tier 3: Real local credential store discovery (state.vscdb, T3, OS stores)
// =============================================================================

#[derive(Debug, Clone)]
struct DiscoveredLocalAccount {
    account: StoredAntigravityAccount,
    client_id: Option<String>,
    client_secret: Option<String>,
}

fn parse_local_antigravity_secret(raw: &str, fallback_id: &str) -> Option<DiscoveredLocalAccount> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let decoded_json = if let Some(b64) = trimmed.strip_prefix("go-keyring-base64:") {
        let bytes = decode_b64_flexible(b64.trim())?;
        serde_json::from_slice::<Value>(&bytes).ok()?
    } else {
        serde_json::from_str::<Value>(trimmed).ok()?
    };

    let token_obj = decoded_json.get("token").unwrap_or(&decoded_json);
    let access_token = trimmed_str(token_obj.get("access_token"))
        .or_else(|| trimmed_str(token_obj.get("accessToken")))
        .or_else(|| trimmed_str(decoded_json.get("access_token")))
        .or_else(|| trimmed_str(decoded_json.get("accessToken")))
        .map(str::to_string);
    let refresh_token = trimmed_str(token_obj.get("refresh_token"))
        .or_else(|| trimmed_str(token_obj.get("refreshToken")))
        .or_else(|| trimmed_str(decoded_json.get("refresh_token")))
        .or_else(|| trimmed_str(decoded_json.get("refreshToken")))
        .map(str::to_string)
        .unwrap_or_default();

    if access_token.is_none() && refresh_token.is_empty() {
        return None;
    }

    let expiry = token_obj
        .get("expiry")
        .or_else(|| token_obj.get("expiry_date"))
        .or_else(|| decoded_json.get("expiry"))
        .or_else(|| decoded_json.get("expiry_date"))
        .and_then(parse_flexible_timestamp);

    let id_token = trimmed_str(token_obj.get("id_token"))
        .or_else(|| trimmed_str(decoded_json.get("id_token")));
    let (jwt_email, jwt_name) = id_token
        .map(decode_jwt_identity)
        .unwrap_or((None, None));

    let email = trimmed_str(decoded_json.get("email"))
        .or_else(|| trimmed_str(decoded_json.get("id_token_email")))
        .or_else(|| trimmed_str(token_obj.get("email")))
        .or_else(|| trimmed_str(token_obj.get("id_token_email")))
        .map(str::to_string)
        .or(jwt_email);

    let client_id = trimmed_str(decoded_json.get("client_id"))
        .or_else(|| trimmed_str(token_obj.get("client_id")))
        .map(str::to_string);
    let client_secret = trimmed_str(decoded_json.get("client_secret"))
        .or_else(|| trimmed_str(token_obj.get("client_secret")))
        .map(str::to_string);
    let project = trimmed_str(decoded_json.get("project"))
        .or_else(|| trimmed_str(decoded_json.get("cloudaicompanionProject")))
        .map(str::to_string);

    build_discovered_account(
        email,
        jwt_name,
        refresh_token,
        access_token,
        expiry,
        project,
        client_id,
        client_secret,
        fallback_id,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_discovered_account(
    email: Option<String>,
    name_hint: Option<String>,
    refresh_token: String,
    access_token: Option<String>,
    expiry: Option<DateTime<Utc>>,
    project: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    fallback_id: &str,
) -> Option<DiscoveredLocalAccount> {
    if access_token.is_none() && refresh_token.is_empty() {
        return None;
    }
    let seed = email
        .as_deref()
        .or_else(|| (!refresh_token.is_empty()).then_some(refresh_token.as_str()))
        .unwrap_or(fallback_id);
    let id = format!("{:x}", Sha256::digest(seed.as_bytes()))[..12].to_string();
    let label = email
        .clone()
        .or(name_hint)
        .unwrap_or_else(|| "Antigravity (Local)".to_string());

    Some(DiscoveredLocalAccount {
        account: StoredAntigravityAccount {
            id,
            label,
            email_display: email,
            refresh_token,
            cached_access_token: access_token,
            access_expires_at: expiry,
            cached_plan: None,
            cached_project: project,
            plan_fetched_at: None,
        },
        client_id,
        client_secret,
    })
}

fn decode_b64_flexible(s: &str) -> Option<Vec<u8>> {
    let trimmed = s.trim();
    if trimmed.len() < 16 {
        return None;
    }
    STANDARD
        .decode(trimmed)
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
        .or_else(|_| URL_SAFE.decode(trimmed))
        .or_else(|_| URL_SAFE_NO_PAD.decode(trimmed))
        .ok()
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/' | b'~')
}

fn find_prefixed_ascii_token(bytes: &[u8], prefix: &[u8], min_len: usize) -> Option<String> {
    if bytes.len() < prefix.len() + 1 {
        return None;
    }
    let mut i = 0;
    while i + prefix.len() <= bytes.len() {
        if &bytes[i..i + prefix.len()] == prefix {
            let mut end = i + prefix.len();
            while end < bytes.len() && is_token_byte(bytes[end]) {
                end += 1;
            }
            if end - i >= min_len {
                if let Ok(s) = std::str::from_utf8(&bytes[i..end]) {
                    return Some(s.to_string());
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}

fn find_ascii_email(bytes: &[u8]) -> Option<String> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let mut start = i;
            while start > 0
                && (bytes[start - 1].is_ascii_alphanumeric()
                    || matches!(bytes[start - 1], b'.' | b'_' | b'-' | b'+'))
            {
                start -= 1;
            }
            let mut end = i + 1;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'.' | b'-'))
            {
                end += 1;
            }
            if start < i && end > i + 3 {
                if let Ok(candidate) = std::str::from_utf8(&bytes[start..end]) {
                    let (_, domain) = candidate.split_once('@').unwrap_or(("", ""));
                    if domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') {
                        return Some(candidate.to_string());
                    }
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}

fn extract_oauth_from_vscdb_value(raw: &str, fallback_id: &str) -> Option<DiscoveredLocalAccount> {
    if let Some(acc) = parse_local_antigravity_secret(raw, fallback_id) {
        return Some(acc);
    }

    let mut blobs: Vec<Vec<u8>> = vec![raw.as_bytes().to_vec()];
    if let Some(decoded) = decode_b64_flexible(raw) {
        if let Ok(as_text) = std::str::from_utf8(&decoded) {
            if let Some(acc) = parse_local_antigravity_secret(as_text, fallback_id) {
                return Some(acc);
            }
        }
        // Check nested base64 runs inside protobuf blobs (depth 2, bounded).
        let nested_candidates = extract_b64_runs(&decoded);
        blobs.push(decoded);
        for nc in nested_candidates.into_iter().take(6) {
            if let Some(inner) = decode_b64_flexible(&nc) {
                if let Ok(as_text) = std::str::from_utf8(&inner) {
                    if let Some(acc) = parse_local_antigravity_secret(as_text, fallback_id) {
                        return Some(acc);
                    }
                }
                blobs.push(inner);
            }
        }
    }

    let mut access_token: Option<String> = None;
    let mut refresh_token: Option<String> = None;
    let mut email: Option<String> = None;

    for blob in &blobs {
        if access_token.is_none() {
            access_token = find_prefixed_ascii_token(blob, b"ya29.", 20);
        }
        if refresh_token.is_none() {
            refresh_token = find_prefixed_ascii_token(blob, b"1//", 20);
        }
        if email.is_none() {
            email = find_ascii_email(blob);
        }
    }

    if access_token.is_none() && refresh_token.is_none() {
        return None;
    }

    build_discovered_account(
        email,
        None,
        refresh_token.unwrap_or_default(),
        access_token,
        None,
        None,
        None,
        None,
        fallback_id,
    )
}

fn extract_b64_runs(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'+' | b'/' | b'-' | b'_' | b'=') {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || matches!(bytes[i], b'+' | b'/' | b'-' | b'_' | b'='))
            {
                i += 1;
            }
            if i - start >= 32 {
                if let Ok(s) = std::str::from_utf8(&bytes[start..i]) {
                    out.push(s.to_string());
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

fn candidate_vscdb_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(roaming) = roaming_config_dir() {
        paths.push(
            roaming
                .join("Antigravity")
                .join("User")
                .join("globalStorage")
                .join("state.vscdb"),
        );
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = home_dir() {
        let p = home
            .join("Library")
            .join("Application Support")
            .join("Antigravity")
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    paths
}

fn candidate_t3_token_files(home: Option<&Path>, app_data_env: Option<&str>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(env_dir) = app_data_env.map(str::trim).filter(|s| !s.is_empty()) {
        out.push(PathBuf::from(env_dir).join("antigravity-oauth-token"));
    }
    if let Some(h) = home {
        let root = h
            .join(".t3")
            .join("userdata")
            .join("providers")
            .join("antigravity");
        if let Ok(rd) = fs::read_dir(&root) {
            let mut entries: Vec<(SystemTime, PathBuf)> = Vec::new();
            for entry in rd.flatten() {
                let p = entry
                    .path()
                    .join("antigravity-acp")
                    .join("antigravity-oauth-token");
                if p.is_file() {
                    let mtime = p
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    entries.push((mtime, p));
                }
            }
            entries.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, p) in entries {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    out
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_linux_secret_tool() -> Option<String> {
    let mut cmd = Command::new("secret-tool");
    cmd.args(["lookup", "service", "gemini", "account", "antigravity"]);
    let out = run_command_with_timeout(&mut cmd, StdDuration::from_millis(1500))?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn push_unique_account(list: &mut Vec<DiscoveredLocalAccount>, acc: DiscoveredLocalAccount) {
    if !list.iter().any(|existing| existing.account.id == acc.account.id) {
        list.push(acc);
    }
}

fn discover_local_accounts() -> Vec<DiscoveredLocalAccount> {
    let mut found: Vec<DiscoveredLocalAccount> = Vec::new();

    // 1. OS credential stores
    #[cfg(target_os = "windows")]
    if let Some(secret) = read_windows_credential("gemini:antigravity") {
        if let Some(acc) = parse_local_antigravity_secret(&secret, "windows-cred") {
            push_unique_account(&mut found, acc);
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(secret) = read_macos_keychain_secret("gemini", Some("antigravity")) {
        if let Some(acc) = parse_local_antigravity_secret(&secret, "macos-keychain") {
            push_unique_account(&mut found, acc);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(secret) = read_linux_secret_tool() {
        if let Some(acc) = parse_local_antigravity_secret(&secret, "secret-tool") {
            push_unique_account(&mut found, acc);
        }
    }

    // 2. T3 & $ANTIGRAVITY_APP_DATA_DIR token files
    let home = home_dir();
    let app_data_env = nonempty_env("ANTIGRAVITY_APP_DATA_DIR");
    for path in candidate_t3_token_files(home.as_deref(), app_data_env.as_deref()) {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Some(acc) = parse_local_antigravity_secret(&raw, "antigravity-oauth-token") {
                push_unique_account(&mut found, acc);
            }
        }
    }

    // 3. Antigravity IDE state.vscdb via pure-Rust sqlite_vscdb reader
    const VSCDB_KEYS: &[&str] = &[
        "antigravityUnifiedStateSync.oauthToken",
        "jetskiStateSync.agentManagerInitState",
        "antigravityAuthStatus",
    ];
    for vscdb_path in candidate_vscdb_paths() {
        if !vscdb_path.is_file() {
            continue;
        }
        if let Ok(map) = crate::sqlite_vscdb::read_item_table_keys(&vscdb_path, VSCDB_KEYS) {
            for key in VSCDB_KEYS {
                if let Some(raw_val) = map.get(*key) {
                    if let Some(acc) = extract_oauth_from_vscdb_value(raw_val, key) {
                        push_unique_account(&mut found, acc);
                    }
                }
            }
        }
    }

    // 4. Plain JSON candidate files
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();
    if let Some(h) = &home {
        candidate_dirs.push(h.join(".antigravity"));
    }
    if let Some(roaming) = roaming_config_dir() {
        candidate_dirs.push(roaming.join("Antigravity"));
    }
    if let Some(local) = local_data_dir() {
        candidate_dirs.push(local.join("Antigravity"));
    }
    let file_names = [
        "oauth_creds.json",
        "auth.json",
        "credentials.json",
        "accounts.json",
        "token.json",
    ];
    for dir in candidate_dirs {
        for name in file_names {
            let p = dir.join(name);
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Some(acc) = parse_local_antigravity_secret(&raw, name) {
                    push_unique_account(&mut found, acc);
                }
            }
        }
    }

    found
}

// =============================================================================
// Tier 4: Refresh orchestration & OAuth loopback login
// =============================================================================

pub fn refresh_all_accounts(mgr: &mut RefreshManager, now: DateTime<Utc>) -> ProviderSnapshot {
    let mut store = AccountsStore::load_default();
    let local_discovered = discover_local_accounts();
    let oauth_cfg = resolve_oauth_client_config();
    refresh_accounts_internal(&mut store, &local_discovered, oauth_cfg, mgr, now, true)
}

fn refresh_accounts_internal(
    store: &mut AccountsStore,
    local_discovered: &[DiscoveredLocalAccount],
    mut oauth_cfg: OAuthClientConfig,
    mgr: &mut RefreshManager,
    now: DateTime<Utc>,
    allow_local_probe: bool,
) -> ProviderSnapshot {
    // Tier 1 first when no saved/discovered accounts exist; also used as fallback on any failure.
    let mut extra_local_creds: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for d in local_discovered {
        extra_local_creds.insert(
            d.account.id.clone(),
            (d.client_id.clone(), d.client_secret.clone()),
        );
        if oauth_cfg.client_secret.is_none() {
            if let Some(sec) = &d.client_secret {
                oauth_cfg.client_secret = Some(sec.clone());
                if let Some(cid) = &d.client_id {
                    oauth_cfg.client_id = cid.clone();
                }
            }
        }
    }

    let mut working_accounts: Vec<StoredAntigravityAccount> = store.antigravity.clone();
    for d in local_discovered {
        if !working_accounts.iter().any(|a| a.id == d.account.id) {
            working_accounts.push(d.account.clone());
        }
    }

    if working_accounts.is_empty() {
        if allow_local_probe {
            if let Some((email, plan_name, windows, source_id)) = try_local_tiers() {
                let snap = mgr.record_success(
                    ProviderId::Antigravity,
                    AccountSnapshot {
                        account_id: source_id.into(),
                        account_label: email.unwrap_or_else(|| "Antigravity (Local)".into()),
                        plan_name,
                        windows,
                        fetched_at: Some(now),
                        freshness: FreshnessState::Current,
                    },
                );
                return ProviderSnapshot {
                    provider: ProviderId::Antigravity,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                };
            }
        }

        if oauth_cfg.client_secret.is_none() {
            return ProviderSnapshot {
                provider: ProviderId::Antigravity,
                accounts: vec![AccountSnapshot {
                    account_id: "unconfigured".into(),
                    account_label: "Not signed in".into(),
                    plan_name: None,
                    windows: Vec::new(),
                    fetched_at: None,
                    freshness: FreshnessState::NotConfigured {
                        hint: "Set SKIVE_ANTIGRAVITY_CLIENT_SECRET (or antigravity-oauth.json), run `agy`, or open Antigravity locally".into(),
                    },
                }],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        return RefreshManager::not_configured_snapshot(
            ProviderId::Antigravity,
            "Sign in with Google or open Antigravity locally to track Gemini 5h, Weekly, Argon & Claude pools",
        );
    }

    let mut account_snaps = Vec::with_capacity(working_accounts.len());
    let mut store_dirty = false;
    let mut cached_local_probe: Option<Option<(Option<String>, Option<String>, Vec<QuotaWindow>, &'static str)>> = None;

    let mut probe_local_once = || -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>, &'static str)> {
        if !allow_local_probe {
            return None;
        }
        cached_local_probe.get_or_insert_with(try_local_tiers).clone()
    };

    for acc in &mut working_accounts {
        if let Some(until) = mgr.is_in_cooldown(ProviderId::Antigravity, &acc.id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::Antigravity,
                &acc.id,
                &acc.label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            prior.plan_name = prior.plan_name.or_else(|| acc.cached_plan.clone());
            account_snaps.push(prior);
            continue;
        }

        let needs_refresh = match (&acc.cached_access_token, acc.access_expires_at) {
            (Some(t), Some(exp)) if !t.is_empty() => (exp - now).num_seconds() <= 60,
            (Some(t), None) if !t.is_empty() => false,
            _ => true,
        };

        let (cid_override, csec_override) = extra_local_creds
            .get(&acc.id)
            .cloned()
            .unwrap_or((None, None));
        let eff_client_id = cid_override
            .as_deref()
            .unwrap_or(oauth_cfg.client_id.as_str());
        let eff_client_secret = csec_override
            .as_deref()
            .or(oauth_cfg.client_secret.as_deref());

        if needs_refresh {
            if acc.refresh_token.is_empty() {
                if let Some((_email, plan_name, windows, _src)) = probe_local_once() {
                    let s = AccountSnapshot {
                        account_id: acc.id.clone(),
                        account_label: acc.label.clone(),
                        plan_name: plan_name.or_else(|| acc.cached_plan.clone()),
                        windows,
                        fetched_at: Some(now),
                        freshness: FreshnessState::Current,
                    };
                    account_snaps.push(mgr.record_success(ProviderId::Antigravity, s));
                    continue;
                }
                account_snaps.push(mgr.record_auth_failure(
                    ProviderId::Antigravity,
                    &acc.id,
                    &acc.label,
                    "No Antigravity refresh token or local session found".into(),
                ));
                continue;
            }

            match refresh_google_token_with_oauth(
                eff_client_id,
                eff_client_secret,
                &acc.refresh_token,
            ) {
                RefreshOutcome::Refreshed { token, expires_in } => {
                    acc.cached_access_token = Some(token);
                    acc.access_expires_at = Some(now + Duration::seconds(expires_in));
                    store_dirty = true;
                }
                RefreshOutcome::MissingSecret => {
                    if let Some((_email, plan_name, windows, _src)) = probe_local_once() {
                        let s = AccountSnapshot {
                            account_id: acc.id.clone(),
                            account_label: acc.label.clone(),
                            plan_name: plan_name.or_else(|| acc.cached_plan.clone()),
                            windows,
                            fetched_at: Some(now),
                            freshness: FreshnessState::Current,
                        };
                        account_snaps.push(mgr.record_success(ProviderId::Antigravity, s));
                        continue;
                    }
                    account_snaps.push(mgr.record_auth_failure(
                        ProviderId::Antigravity,
                        &acc.id,
                        &acc.label,
                        "Set SKIVE_ANTIGRAVITY_CLIENT_SECRET (or antigravity-oauth.json) or launch Antigravity locally".into(),
                    ));
                    continue;
                }
                RefreshOutcome::Rejected => {
                    if let Some((_email, plan_name, windows, _src)) = probe_local_once() {
                        let s = AccountSnapshot {
                            account_id: acc.id.clone(),
                            account_label: acc.label.clone(),
                            plan_name: plan_name.or_else(|| acc.cached_plan.clone()),
                            windows,
                            fetched_at: Some(now),
                            freshness: FreshnessState::Current,
                        };
                        account_snaps.push(mgr.record_success(ProviderId::Antigravity, s));
                        continue;
                    }
                    account_snaps.push(mgr.record_auth_failure(
                        ProviderId::Antigravity,
                        &acc.id,
                        &acc.label,
                        "Google session expired — sign in again".into(),
                    ));
                    continue;
                }
                RefreshOutcome::Unavailable => {
                    if let Some((_email, plan_name, windows, _src)) = probe_local_once() {
                        let s = AccountSnapshot {
                            account_id: acc.id.clone(),
                            account_label: acc.label.clone(),
                            plan_name: plan_name.or_else(|| acc.cached_plan.clone()),
                            windows,
                            fetched_at: Some(now),
                            freshness: FreshnessState::Current,
                        };
                        account_snaps.push(mgr.record_success(ProviderId::Antigravity, s));
                        continue;
                    }
                    account_snaps.push(mgr.record_transient_failure(
                        ProviderId::Antigravity,
                        &acc.id,
                        &acc.label,
                        "Token refresh unreachable".into(),
                    ));
                    continue;
                }
            }
        }

        let Some(mut access_token) = acc.cached_access_token.clone() else {
            continue;
        };

        let plan_stale = acc
            .plan_fetched_at
            .map(|t| (now - t).num_seconds() >= 3600)
            .unwrap_or(true);
        if plan_stale || acc.cached_project.is_none() {
            if let Ok(ca) = fetch_code_assist(&access_token) {
                if ca.plan_name.is_some() {
                    acc.cached_plan = ca.plan_name;
                }
                if ca.project.is_some() {
                    acc.cached_project = ca.project;
                }
                acc.plan_fetched_at = Some(now);
                store_dirty = true;
            }
        }

        let mut res = read_quota_once(&access_token, acc.cached_project.as_deref(), now);
        if matches!(res, QuotaReadResult::TokenRefused) && !acc.refresh_token.is_empty() {
            match refresh_google_token_with_oauth(
                eff_client_id,
                eff_client_secret,
                &acc.refresh_token,
            ) {
                RefreshOutcome::Refreshed { token, expires_in } => {
                    access_token = token.clone();
                    acc.cached_access_token = Some(token);
                    acc.access_expires_at = Some(now + Duration::seconds(expires_in));
                    store_dirty = true;
                    res = read_quota_once(&access_token, acc.cached_project.as_deref(), now);
                }
                RefreshOutcome::MissingSecret => {
                    if let Some((_email, plan_name, windows, _src)) = probe_local_once() {
                        res = QuotaReadResult::Success(windows);
                        if plan_name.is_some() {
                            acc.cached_plan = plan_name;
                        }
                    } else {
                        account_snaps.push(mgr.record_auth_failure(
                            ProviderId::Antigravity,
                            &acc.id,
                            &acc.label,
                            "Antigravity OAuth secret missing — configure SKIVE_ANTIGRAVITY_CLIENT_SECRET or run Antigravity locally".into(),
                        ));
                        continue;
                    }
                }
                RefreshOutcome::Rejected => {
                    if let Some((_email, plan_name, windows, _src)) = probe_local_once() {
                        res = QuotaReadResult::Success(windows);
                        if plan_name.is_some() {
                            acc.cached_plan = plan_name;
                        }
                    } else {
                        account_snaps.push(mgr.record_auth_failure(
                            ProviderId::Antigravity,
                            &acc.id,
                            &acc.label,
                            "Google session revoked — sign in again".into(),
                        ));
                        continue;
                    }
                }
                RefreshOutcome::Unavailable => {
                    res = QuotaReadResult::Unavailable("Auth refresh unreachable".into());
                }
            }
        }

        // Fall back through Tier 1 -> Tier 2 whenever cloud quota fails for any non-rate-limit reason.
        if matches!(
            res,
            QuotaReadResult::TokenRefused | QuotaReadResult::Denied | QuotaReadResult::Unavailable(_)
        ) {
            if let Some((_email, plan_name, windows, _src)) = probe_local_once() {
                if plan_name.is_some() {
                    acc.cached_plan = plan_name;
                }
                res = QuotaReadResult::Success(windows);
            }
        }

        let snap = match res {
            QuotaReadResult::Success(windows) => {
                let s = AccountSnapshot {
                    account_id: acc.id.clone(),
                    account_label: acc.label.clone(),
                    plan_name: acc.cached_plan.clone(),
                    windows,
                    fetched_at: Some(now),
                    freshness: FreshnessState::Current,
                };
                mgr.record_success(ProviderId::Antigravity, s)
            }
            QuotaReadResult::TokenRefused => mgr.record_auth_failure(
                ProviderId::Antigravity,
                &acc.id,
                &acc.label,
                "Sign in again to refresh Antigravity access".into(),
            ),
            QuotaReadResult::Denied => {
                if eff_client_secret.is_none() {
                    mgr.record_auth_failure(
                        ProviderId::Antigravity,
                        &acc.id,
                        &acc.label,
                        "Cloud Code returned 403 and no OAuth secret or local Antigravity server is available".into(),
                    )
                } else {
                    mgr.record_transient_failure(
                        ProviderId::Antigravity,
                        &acc.id,
                        &acc.label,
                        "Google does not expose quota summary for this account (403)".into(),
                    )
                }
            }
            QuotaReadResult::RateLimited(retry_secs) => {
                mgr.record_rate_limited(ProviderId::Antigravity, &acc.id, &acc.label, retry_secs, now)
            }
            QuotaReadResult::Unavailable(reason) => {
                mgr.record_transient_failure(ProviderId::Antigravity, &acc.id, &acc.label, reason)
            }
        };
        account_snaps.push(snap);
    }

    if store_dirty && !store.antigravity.is_empty() {
        for stored in &mut store.antigravity {
            if let Some(updated) = working_accounts.iter().find(|w| w.id == stored.id) {
                *stored = updated.clone();
            }
        }
        let _ = store.save_default();
    }

    ProviderSnapshot {
        provider: ProviderId::Antigravity,
        accounts: account_snaps,
        active_account_idx: 0,
        refreshing: false,
    }
}

fn generate_random_urlsafe(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    if fill_random_bytes(&mut buf).is_err() {
        let t = Utc::now().timestamp_nanos_opt().unwrap_or(0);
        let pid = std::process::id();
        let d1 = Sha256::digest([t.to_le_bytes().as_slice(), pid.to_le_bytes().as_slice()].concat());
        for (i, b) in buf.iter_mut().enumerate() {
            *b = d1[i % d1.len()];
        }
    }
    URL_SAFE_NO_PAD.encode(&buf)
}

/// Interactive RFC 8252 loopback Google OAuth 2.0 + PKCE login flow.
/// Requires `SKIVE_ANTIGRAVITY_CLIENT_SECRET` (or `BRIM_ANTIGRAVITY_CLIENT_SECRET`) or
/// `antigravity-oauth.json` in Skive's data directory.
pub fn perform_oauth_login(cancel: Arc<AtomicBool>) -> Result<StoredAntigravityAccount, String> {
    let oauth_cfg = resolve_oauth_client_config();
    if oauth_cfg.client_id == DEFAULT_CLIENT_ID && oauth_cfg.client_secret.is_none() {
        return Err(
            "Antigravity OAuth client secret not configured. Set SKIVE_ANTIGRAVITY_CLIENT_SECRET or create antigravity-oauth.json in Skive's app data directory."
                .to_string(),
        );
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind local OAuth callback port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Local port read error: {e}"))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Set nonblocking error: {e}"))?;

    let redirect_uri = format!("http://127.0.0.1:{port}");
    let state = generate_random_urlsafe(24);
    let code_verifier = generate_random_urlsafe(48);
    let challenge_digest = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(challenge_digest);

    let auth_url = build_url_with_params(
        GOOGLE_OAUTH_AUTH_URL,
        &[
            ("client_id", oauth_cfg.client_id.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", GOOGLE_OAUTH_SCOPES),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("state", state.as_str()),
            ("code_challenge", code_challenge.as_str()),
            ("code_challenge_method", "S256"),
        ],
    );

    open_url_in_browser(&auth_url)?;

    let deadline = Instant::now() + StdDuration::from_secs(120);
    let auth_code = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled".to_string());
        }
        if Instant::now() >= deadline {
            return Err("Google sign-in timed out after 2 minutes".to_string());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(StdDuration::from_secs(3)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path_part = first_line.split_whitespace().nth(1).unwrap_or("/");
                if path_part.starts_with("/favicon") {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let mut got_code: Option<String> = None;
                let mut got_state: Option<String> = None;
                let mut got_err: Option<String> = None;
                if let Some((_, query)) = path_part.split_once('?') {
                    for (k, v) in parse_query_params(query) {
                        match k.as_str() {
                            "code" => got_code = Some(v),
                            "state" => got_state = Some(v),
                            "error" => got_err = Some(v),
                            _ => {}
                        }
                    }
                }

                if got_state.as_deref() != Some(state.as_str()) {
                    let html = "<!doctype html><html><body style='font-family:system-ui;background:#0f1218;color:#eef0f5;padding:40px'><h3>Sign-in state mismatch</h3><p>Close this tab and try again from Skive.</p></body></html>";
                    let resp = format!("HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", html.len(), html);
                    let _ = stream.write_all(resp.as_bytes());
                    continue;
                }

                if let Some(err) = got_err {
                    let safe_err = escape_html(&err);
                    let html = format!("<!doctype html><html><body style='font-family:system-ui;background:#0f1218;color:#eef0f5;padding:40px'><h3>Sign-in declined</h3><p>Google returned: {safe_err}</p></body></html>");
                    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", html.len(), html);
                    let _ = stream.write_all(resp.as_bytes());
                    return Err(format!("Google sign-in denied: {err}"));
                }

                if let Some(code) = got_code {
                    let html = "<!doctype html><html><body style='font-family:system-ui;background:#0f1218;color:#eef0f5;padding:40px'><h3>Signed in to Skive</h3><p>You can close this browser tab and return to Skive.</p></body></html>";
                    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", html.len(), html);
                    let _ = stream.write_all(resp.as_bytes());
                    break code;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(StdDuration::from_millis(60));
            }
            Err(e) => return Err(format!("OAuth listener error: {e}")),
        }
    };

    let mut form: Vec<(&str, &str)> = vec![
        ("client_id", oauth_cfg.client_id.as_str()),
        ("code", auth_code.as_str()),
        ("code_verifier", code_verifier.as_str()),
        ("redirect_uri", redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
    ];
    if let Some(secret) = oauth_cfg.client_secret.as_deref() {
        form.push(("client_secret", secret));
    }

    let token_resp = HttpRequest::post(GOOGLE_OAUTH_TOKEN_URL)
        .timeout(StdDuration::from_secs(15))
        .max_body_bytes(MAX_HTTP_BYTES)
        .form_body(&form)
        .send()
        .map_err(|e| format!("Token exchange failed: {e}"))?;
    if !(200..300).contains(&token_resp.status) {
        return Err(format!("Token exchange returned HTTP {}", token_resp.status));
    }

    let token_json: Value = token_resp
        .json()
        .map_err(|e| format!("Invalid token JSON: {e}"))?;
    let access_token = token_json
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing access_token in OAuth response".to_string())?
        .to_string();
    let refresh_token = token_json
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            "Missing refresh_token (revoke & re-consent if already authorized)".to_string()
        })?
        .to_string();
    let expires_in = token_json
        .get("expires_in")
        .and_then(|v| v.as_i64())
        .unwrap_or(3600);

    let (email, name) = fetch_account_identity(
        &access_token,
        token_json.get("id_token").and_then(|v| v.as_str()),
    );
    let id_seed = email.as_deref().unwrap_or(&refresh_token);
    let id = format!("{:x}", Sha256::digest(id_seed.as_bytes()))[..12].to_string();
    let label = email
        .clone()
        .or(name)
        .unwrap_or_else(|| format!("Account {}", &id[..6]));

    let now = Utc::now();
    let ca = fetch_code_assist(&access_token).ok();

    Ok(StoredAntigravityAccount {
        id,
        label,
        email_display: email,
        refresh_token,
        cached_access_token: Some(access_token),
        access_expires_at: Some(now + Duration::seconds(expires_in)),
        cached_plan: ca.as_ref().and_then(|c| c.plan_name.clone()),
        cached_project: ca.as_ref().and_then(|c| c.project.clone()),
        plan_fetched_at: ca.map(|_| now),
    })
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(crate) fn decode_jwt_identity(jwt: &str) -> (Option<String>, Option<String>) {
    let mut parts = jwt.split('.');
    let _hdr = parts.next();
    if let Some(payload) = parts.next() {
        if let Ok(bytes) = URL_SAFE_NO_PAD
            .decode(payload)
            .or_else(|_| STANDARD.decode(payload))
        {
            if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                let email = v
                    .get("email")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());
                let name = v
                    .get("name")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());
                return (email, name);
            }
        }
    }
    (None, None)
}

fn fetch_account_identity(
    access_token: &str,
    id_token: Option<&str>,
) -> (Option<String>, Option<String>) {
    if let Ok(resp) = HttpRequest::get(GOOGLE_USERINFO_URL)
        .timeout(StdDuration::from_secs(6))
        .max_body_bytes(MAX_HTTP_BYTES)
        .header("Authorization", format!("Bearer {access_token}"))
        .send()
    {
        if (200..300).contains(&resp.status) {
            if let Ok(v) = resp.json::<Value>() {
                let email = v
                    .get("email")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());
                let name = v
                    .get("name")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());
                if email.is_some() || name.is_some() {
                    return (email, name);
                }
            }
        }
    }
    if let Some(jwt) = id_token {
        return decode_jwt_identity(jwt);
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_5_antigravity_pools_and_plan_tiers() {
        let ca_raw = br#"{
            "paidTier": { "id": "g1-pro-tier", "name": "Google AI Pro" },
            "cloudaicompanionProject": "projects/my-proj"
        }"#;
        let ca = parse_code_assist(ca_raw).unwrap();
        assert_eq!(ca.plan_name.as_deref(), Some("Google AI Pro"));
        assert_eq!(ca.project.as_deref(), Some("projects/my-proj"));

        let free_raw = br#"{"currentTier": {"id": "free-tier", "name": "Antigravity"}}"#;
        assert_eq!(
            parse_code_assist(free_raw).unwrap().plan_name.as_deref(),
            Some("Free")
        );

        let daily_raw = br#"{
          "groups": [
            {
              "displayName": "Gemini",
              "buckets": [
                {"bucketId": "gemini-5h", "remainingFraction": 0.68, "resetTime": "2026-12-03T08:30:00Z"},
                {"bucketId": "gemini-weekly", "remainingFraction": 0.42, "resetTime": "2026-12-08T06:00:00Z"}
              ]
            },
            {
              "displayName": "Gemini 4 Argon",
              "buckets": [
                {"bucketId": "gemini-argon-wtu-weekly", "window": "weekly", "remainingFraction": 0.84, "resetTime": "2026-12-07T00:00:00Z", "disabled": false}
              ]
            },
            {
              "displayName": "Claude Pool",
              "buckets": [
                {"bucketId": "3p-5h", "remainingFraction": 0.55, "resetTime": "2026-12-03T09:15:00Z"},
                {"bucketId": "3p-weekly", "remainingFraction": 0.91, "resetTime": "2026-12-09T00:00:00Z"}
              ]
            }
          ]
        }"#;

        assert!(is_complete_summary(daily_raw));
        let windows = parse_quota_summary(&[daily_raw]).unwrap();
        assert_eq!(windows.len(), 5);
        assert_eq!(windows[0].kind, QuotaKind::Session5h);
        assert_eq!(windows[0].used_percent, 32.0);
        assert_eq!(windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(windows[1].used_percent, 58.0);
        assert_eq!(windows[2].kind, QuotaKind::ArgonWeekly);
        assert_eq!(windows[2].used_percent, 16.0);
        assert_eq!(windows[3].kind, QuotaKind::ClaudePool5h);
        assert_eq!(windows[3].used_percent, 45.0);
        assert_eq!(windows[4].kind, QuotaKind::ClaudePoolWeekly);
        assert_eq!(windows[4].used_percent, 9.0);
    }

    #[test]
    fn merges_partial_daily_with_prod_without_overwriting_daily() {
        let daily_partial = br#"{
          "groups": [{
            "displayName": "Gemini",
            "buckets": [
              {"bucketId": "gemini-5h", "remainingFraction": 0.25},
              {"bucketId": "gemini-weekly", "remainingFraction": 0.50}
            ]
          }]
        }"#;
        let prod_full = br#"{
          "groups": [{
            "displayName": "All",
            "buckets": [
              {"bucketId": "gemini-5h", "remainingFraction": 1.0},
              {"bucketId": "gemini-weekly", "remainingFraction": 1.0},
              {"bucketId": "3p-5h", "remainingFraction": 0.70}
            ]
          }]
        }"#;

        assert!(!is_complete_summary(daily_partial));
        let windows = parse_quota_summary(&[daily_partial, prod_full]).unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].used_percent, 75.0);
        assert_eq!(windows[1].used_percent, 50.0);
        assert_eq!(windows[2].kind, QuotaKind::ClaudePool5h);
        assert_eq!(windows[2].used_percent, 30.0);
    }

    #[test]
    fn handles_proto3_zero_omission_and_drops_disabled_or_empty_buckets() {
        let raw = br#"{
          "groups": [
            {
              "displayName": "Gemini",
              "buckets": [
                {"bucketId": "gemini-5h", "resetTime": "2026-12-03T08:30:00Z"},
                {"bucketId": "gemini-weekly", "remainingFraction": 0.9},
                {"bucketId": "3p-5h"}
              ]
            },
            {
              "displayName": "Gemini 4 Argon",
              "buckets": [
                {"bucketId": "gemini-argon-wtu-weekly", "window": "weekly", "remainingFraction": 0.5, "disabled": true}
              ]
            }
          ]
        }"#;
        let windows = parse_quota_summary(&[raw]).unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].kind, QuotaKind::Session5h);
        assert_eq!(windows[0].used_percent, 100.0);
        assert_eq!(windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(windows[1].used_percent, 10.0);
    }

    #[test]
    fn parses_agy_usage_json_and_rejects_signed_out_output() {
        assert!(parse_agy_usage_json(b"Error: Please sign in to view account usage.").is_none());
        assert!(parse_agy_usage_json(br#"{"error":"not signed in"}"#).is_none());

        let direct = br#"{
          "email": "dev@example.com",
          "plan": "Google AI Pro",
          "quotas": [
            {"bucketId": "gemini-5h", "remainingFraction": 0.60, "resetTime": "2026-12-09T12:00:00Z"},
            {"bucketId": "3p-weekly", "usedPercent": 22.0, "resetTime": "2026-12-14T00:00:00Z"},
            {"label": "GPT-5 Codex", "resetTime": "2026-12-09T15:00:00Z"}
          ]
        }"#;
        let (email, plan, wins) = parse_agy_usage_json(direct).unwrap();
        assert_eq!(email.as_deref(), Some("dev@example.com"));
        assert_eq!(plan.as_deref(), Some("Google AI Pro"));
        assert_eq!(wins.len(), 3);
        assert_eq!(wins[0].kind, QuotaKind::Session5h);
        assert_eq!(wins[0].used_percent, 40.0);
        assert_eq!(wins[1].kind, QuotaKind::ClaudePool5h);
        assert_eq!(wins[1].used_percent, 100.0);
        assert_eq!(wins[2].kind, QuotaKind::ClaudePoolWeekly);
        assert_eq!(wins[2].used_percent, 22.0);
    }

    #[test]
    fn discovers_t3_antigravity_oauth_token_with_id_token_email() {
        let dir = std::env::temp_dir().join(format!("skive_t3_token_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let acp_dir = dir
            .join(".t3")
            .join("userdata")
            .join("providers")
            .join("antigravity")
            .join("hash123")
            .join("antigravity-acp");
        fs::create_dir_all(&acp_dir).unwrap();
        let tok_file = acp_dir.join("antigravity-oauth-token");
        fs::write(
            &tok_file,
            r#"{"token":{"access_token":"ya29.sample_t3_access_token_123456","token_type":"Bearer","refresh_token":"1//sample_t3_refresh_123456","expiry":"2026-12-23T08:00:00Z","expires_in":3600},"auth_method":"oauth","id_token_email":"t3dev@example.com"}"#,
        )
        .unwrap();

        let paths = candidate_t3_token_files(Some(&dir), None);
        assert_eq!(paths, vec![tok_file.clone()]);

        let raw = fs::read_to_string(&tok_file).unwrap();
        let acc = parse_local_antigravity_secret(&raw, "t3").unwrap();
        assert_eq!(acc.account.email_display.as_deref(), Some("t3dev@example.com"));
        assert_eq!(
            acc.account.cached_access_token.as_deref(),
            Some("ya29.sample_t3_access_token_123456")
        );
        assert_eq!(acc.account.refresh_token, "1//sample_t3_refresh_123456");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_oauth_tokens_from_binary_vscdb_protobuf_blob() {
        let mut raw_proto = Vec::new();
        raw_proto.extend_from_slice(&[0x0A, 0x20, 0xFF, 0xFE]);
        raw_proto.extend_from_slice(b"ya29.sample_proto_access_token_987654321");
        raw_proto.extend_from_slice(&[0x12, 0x00, 0x99]);
        raw_proto.extend_from_slice(b"1//sample_proto_refresh_token_123456789");
        raw_proto.extend_from_slice(&[0x1A, 0x10]);
        raw_proto.extend_from_slice(b"proto@example.com");
        raw_proto.extend_from_slice(&[0x00, 0xAB]);
        let b64 = STANDARD.encode(&raw_proto);

        let acc = extract_oauth_from_vscdb_value(&b64, "vscdb-key").unwrap();
        assert_eq!(acc.account.email_display.as_deref(), Some("proto@example.com"));
        assert_eq!(
            acc.account.cached_access_token.as_deref(),
            Some("ya29.sample_proto_access_token_987654321")
        );
        assert_eq!(
            acc.account.refresh_token,
            "1//sample_proto_refresh_token_123456789"
        );
    }

    #[test]
    fn resolves_oauth_config_from_json_and_env_without_hardcoded_secret() {
        let dir = std::env::temp_dir().join(format!("skive_ag_oauth_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("antigravity-oauth.json"),
            r#"{"client_id":"custom-id","client_secret":"custom-secret-val"}"#,
        )
        .unwrap();

        let cfg_file = resolve_oauth_client_config_from(None, None, &[dir.clone()]);
        assert_eq!(cfg_file.client_id, "custom-id");
        assert_eq!(cfg_file.client_secret.as_deref(), Some("custom-secret-val"));

        let cfg_env = resolve_oauth_client_config_from(
            Some("env-id".into()),
            Some("env-secret".into()),
            &[dir.clone()],
        );
        assert_eq!(cfg_env.client_id, "env-id");
        assert_eq!(cfg_env.client_secret.as_deref(), Some("env-secret"));

        let cfg_none = resolve_oauth_client_config_from(None, None, &[]);
        assert_eq!(cfg_none.client_id, DEFAULT_CLIENT_ID);
        assert!(cfg_none.client_secret.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_go_keyring_base64_cmdline_and_3p_models() {
        let payload = br#"{"auth_method":"oauth","email":"dev@example.com","token":{"access_token":"ya29.abc","refresh_token":"1//ref","expiry":"2026-12-09T00:00:00Z"}}"#;
        let encoded = format!("go-keyring-base64:{}", STANDARD.encode(payload));
        let discovered = parse_local_antigravity_secret(&encoded, "keychain").unwrap();
        assert_eq!(
            discovered.account.email_display.as_deref(),
            Some("dev@example.com")
        );
        assert_eq!(
            discovered.account.cached_access_token.as_deref(),
            Some("ya29.abc")
        );
        assert_eq!(discovered.account.refresh_token, "1//ref");

        let cmd = r#""C:\Program Files\Antigravity\language_server_windows_x64.exe" --extension_server_csrf_token=tok_ext --extension_server_port 44123 --https_server_port=44124"#;
        let (csrf, ports) = parse_language_server_cmdline(cmd).unwrap();
        assert_eq!(csrf, "tok_ext");
        assert_eq!(ports, vec![44123, 44124]);

        // Exclude Windsurf/Codeium processes without Antigravity/agy marker.
        let windsurf = r#""C:\Program Files\Windsurf\language_server_windows_x64.exe" --csrf_token=nope"#;
        assert!(parse_language_server_cmdline(windsurf).is_none());

        let status_json = br#"{
          "userStatus": {
            "email": "dev@example.com",
            "planStatus": { "planInfo": { "planName": "Google AI Pro" } },
            "cascadeModelConfigData": {
              "clientModelConfigs": [
                { "label": "Gemini 3 Pro", "quotaInfo": { "remainingFraction": 0.72, "resetTime": "2026-12-08T18:00:00Z" } },
                { "label": "DeepSeek R1", "quotaInfo": { "remainingFraction": 0.40, "resetTime": "2026-12-08T18:00:00Z" } }
              ]
            }
          }
        }"#;
        let (email, plan, windows) = parse_language_server_user_status(status_json).unwrap();
        assert_eq!(email.as_deref(), Some("dev@example.com"));
        assert_eq!(plan.as_deref(), Some("Google AI Pro"));
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].kind, QuotaKind::Session5h);
        assert_eq!(windows[0].used_percent, 28.0);
        assert_eq!(windows[1].kind, QuotaKind::ClaudePool5h);
        assert_eq!(windows[1].used_percent, 60.0);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn nt_query_information_process_reads_self_cmdline() {
        let cmdline = query_process_cmdline_windows(std::process::id())
            .expect("NtQueryInformationProcess should read self command line");
        assert!(!cmdline.trim().is_empty());
        assert!(cmdline.to_ascii_lowercase().contains("skive"));
    }

    #[test]
    fn refresh_returns_auth_required_when_secret_and_local_server_absent() {
        let mut store = AccountsStore {
            antigravity: vec![StoredAntigravityAccount {
                id: "acc1".into(),
                label: "dev@example.com".into(),
                email_display: Some("dev@example.com".into()),
                refresh_token: "1//sample-refresh".into(),
                cached_access_token: None,
                access_expires_at: None,
                cached_plan: None,
                cached_project: None,
                plan_fetched_at: None,
            }],
        };
        let oauth_cfg = OAuthClientConfig {
            client_id: DEFAULT_CLIENT_ID.to_string(),
            client_secret: None,
        };
        let mut mgr = RefreshManager::default();
        let now = Utc::now();
        let snap = refresh_accounts_internal(&mut store, &[], oauth_cfg, &mut mgr, now, false);
        assert_eq!(snap.accounts.len(), 1);
        assert!(matches!(
            snap.accounts[0].freshness,
            FreshnessState::AuthRequired { .. }
        ));
    }
}
