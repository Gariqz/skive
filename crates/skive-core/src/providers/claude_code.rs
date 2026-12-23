use crate::auth_discovery::{
    find_macos_keychain_account, home_dir, nonempty_env, parse_flexible_timestamp, read_json_file,
    read_macos_keychain_secret, write_json_atomic, write_macos_keychain_secret,
};
use crate::config::AppConfig;
use crate::http::HttpRequest;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";
const OAUTH_TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
const OAUTH_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const OAUTH_SCOPE: &str =
    "user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload";
const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const ANTHROPIC_BETA: &str = "oauth-2025-04-20";
const USER_AGENT: &str = "claude-cli/2.1.318 (external, cli)";
const REFRESH_LEAD_SECS: i64 = 300;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::ClaudeCode
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        matches!(discover_credentials(), CredDiscovery::Found(_))
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let mut cred = match discover_credentials() {
            CredDiscovery::Found(c) => c,
            CredDiscovery::RejectedScope(msg) => {
                let snap = mgr.record_auth_failure(self.id(), "default", "Claude Code", msg);
                return snapshot_single(self.id(), snap);
            }
            CredDiscovery::Missing => {
                return RefreshManager::not_configured_snapshot(
                    self.id(),
                    "Sign in with `claude login` to connect Claude Code",
                );
            }
        };

        let account_id = cred
            .email
            .clone()
            .unwrap_or_else(|| "default".to_string());
        let account_label = cred
            .email
            .clone()
            .unwrap_or_else(|| "Claude Code".to_string());

        if let Some(until) = mgr.is_in_cooldown(self.id(), &account_id, now) {
            return snapshot_single(
                self.id(),
                cooldown_snapshot(mgr, self.id(), &account_id, &account_label, until),
            );
        }

        let mut refreshed_this_turn = false;
        if needs_proactive_refresh(&cred, now) {
            if let Some(rt) = cred.refresh_token.clone() {
                match perform_token_refresh(&rt, now) {
                    Ok(rotated) => {
                        apply_rotated_token(&mut cred, rotated);
                        refreshed_this_turn = true;
                    }
                    Err(RefreshTokenError::Auth(msg)) => {
                        let snap = mgr.record_auth_failure(
                            self.id(),
                            &account_id,
                            &account_label,
                            msg,
                        );
                        return snapshot_single(self.id(), snap);
                    }
                    Err(RefreshTokenError::Transient(reason)) => {
                        let still_valid = cred.expires_at.map(|e| e > now).unwrap_or(false);
                        if !still_valid {
                            let snap = mgr.record_transient_failure(
                                self.id(),
                                &account_id,
                                &account_label,
                                reason,
                            );
                            return snapshot_single(self.id(), snap);
                        }
                    }
                }
            }
        }

        let mut outcome = fetch_usage(&cred.access_token, now);
        if matches!(outcome, UsageFetchOutcome::Unauthorized(_)) && !refreshed_this_turn {
            if let Some(rt) = cred.refresh_token.clone() {
                if let Ok(rotated) = perform_token_refresh(&rt, now) {
                    apply_rotated_token(&mut cred, rotated);
                    outcome = fetch_usage(&cred.access_token, now);
                }
            }
        }

        let account_snap = match outcome {
            UsageFetchOutcome::Ok(body) => {
                let snap = build_account_snapshot(
                    &account_id,
                    &account_label,
                    cred.plan_name.as_deref(),
                    &body,
                    now,
                );
                mgr.record_success(self.id(), snap)
            }
            UsageFetchOutcome::RateLimited { retry_after } => mgr.record_rate_limited(
                self.id(),
                &account_id,
                &account_label,
                retry_after,
                now,
            ),
            UsageFetchOutcome::Unauthorized(msg) | UsageFetchOutcome::Forbidden(msg) => {
                mgr.record_auth_failure(self.id(), &account_id, &account_label, msg)
            }
            UsageFetchOutcome::Transient(reason) => mgr.record_transient_failure(
                self.id(),
                &account_id,
                &account_label,
                reason,
            ),
        };

        snapshot_single(self.id(), account_snap)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CredSource {
    Keychain { service: String, account: String },
    File(PathBuf),
    Env,
}

#[derive(Debug, Clone)]
struct ClaudeCredential {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    plan_name: Option<String>,
    email: Option<String>,
    source: CredSource,
    nested_oauth_obj: bool,
}

#[derive(Debug)]
enum CredDiscovery {
    Found(ClaudeCredential),
    RejectedScope(String),
    Missing,
}

#[derive(Debug)]
struct RotatedToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    scopes: Option<Vec<String>>,
}

#[derive(Debug)]
enum RefreshTokenError {
    Auth(String),
    Transient(String),
}

#[derive(Debug)]
enum UsageFetchOutcome {
    Ok(Value),
    RateLimited { retry_after: Option<i64> },
    Unauthorized(String),
    Forbidden(String),
    Transient(String),
}

fn claude_config_dir_hash8(dir: &str) -> String {
    let digest = Sha256::digest(dir.as_bytes());
    let mut out = String::with_capacity(8);
    for b in &digest[..4] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn candidate_credential_files(
    claude_config_dir: Option<&str>,
    home: Option<&PathBuf>,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(dir) = claude_config_dir.map(str::trim).filter(|s| !s.is_empty()) {
        paths.push(PathBuf::from(dir).join(".credentials.json"));
    }
    if let Some(h) = home {
        let default_path = h.join(".claude").join(".credentials.json");
        if !paths.contains(&default_path) {
            paths.push(default_path);
        }
    }
    paths
}

fn discover_credentials() -> CredDiscovery {
    let config_dir = nonempty_env("CLAUDE_CONFIG_DIR");
    let home = home_dir();
    let mut rejected_reason: Option<String> = None;

    // 1. macOS Keychain ("Claude Code-credentials" + optional hashed $CLAUDE_CONFIG_DIR suffix)
    let mut keychain_services = Vec::new();
    if let Some(ref dir) = config_dir {
        keychain_services.push(format!("{KEYCHAIN_SERVICE}-{}", claude_config_dir_hash8(dir)));
    }
    keychain_services.push(KEYCHAIN_SERVICE.to_string());

    for svc in &keychain_services {
        if let Some(raw) = read_macos_keychain_secret(svc, None) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                let account = find_macos_keychain_account(svc)
                    .or_else(|| nonempty_env("USER"))
                    .unwrap_or_default();
                let source = CredSource::Keychain {
                    service: svc.clone(),
                    account,
                };
                match parse_credential_value(&val, source) {
                    Ok(Some(cred)) => return CredDiscovery::Found(cred),
                    Ok(None) => {}
                    Err(msg) => {
                        if rejected_reason.is_none() {
                            rejected_reason = Some(msg);
                        }
                    }
                }
            }
        }
    }

    // 2. Credential JSON files
    for path in candidate_credential_files(config_dir.as_deref(), home.as_ref()) {
        if let Some(val) = read_json_file(&path) {
            match parse_credential_value(&val, CredSource::File(path)) {
                Ok(Some(cred)) => return CredDiscovery::Found(cred),
                Ok(None) => {}
                Err(msg) => {
                    if rejected_reason.is_none() {
                        rejected_reason = Some(msg);
                    }
                }
            }
        }
    }

    // 3. CLAUDE_CODE_OAUTH_TOKEN environment fallback
    if let Some(raw_env) = nonempty_env("CLAUDE_CODE_OAUTH_TOKEN") {
        if raw_env.starts_with('{') {
            if let Ok(val) = serde_json::from_str::<Value>(&raw_env) {
                match parse_credential_value(&val, CredSource::Env) {
                    Ok(Some(cred)) => return CredDiscovery::Found(cred),
                    Ok(None) => {}
                    Err(msg) => {
                        if rejected_reason.is_none() {
                            rejected_reason = Some(msg);
                        }
                    }
                }
            }
        } else {
            return CredDiscovery::Found(ClaudeCredential {
                access_token: raw_env,
                refresh_token: None,
                expires_at: None,
                plan_name: None,
                email: None,
                source: CredSource::Env,
                nested_oauth_obj: false,
            });
        }
    }

    if let Some(msg) = rejected_reason {
        CredDiscovery::RejectedScope(msg)
    } else {
        CredDiscovery::Missing
    }
}

fn parse_credential_value(
    val: &Value,
    source: CredSource,
) -> Result<Option<ClaudeCredential>, String> {
    let (oauth_obj, nested) = if let Some(inner) = val.get("claudeAiOauth").and_then(Value::as_object)
    {
        (inner, true)
    } else if let Some(top) = val.as_object() {
        (top, false)
    } else {
        return Ok(None);
    };

    let access_token = oauth_obj
        .get("accessToken")
        .or_else(|| oauth_obj.get("access_token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let Some(access_token) = access_token else {
        return Ok(None);
    };

    if let Some(scopes) = oauth_obj.get("scopes").and_then(Value::as_array) {
        if !scopes.is_empty() {
            let has_profile = scopes
                .iter()
                .filter_map(Value::as_str)
                .any(|s| s.trim() == "user:profile");
            if !has_profile {
                return Err(
                    "Claude Code OAuth token is missing `user:profile` scope — run `claude login`"
                        .to_string(),
                );
            }
        }
    }

    let refresh_token = oauth_obj
        .get("refreshToken")
        .or_else(|| oauth_obj.get("refresh_token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let expires_at = oauth_obj
        .get("expiresAt")
        .or_else(|| oauth_obj.get("expires_at"))
        .and_then(parse_flexible_timestamp);

    let sub_type = oauth_obj
        .get("subscriptionType")
        .or_else(|| oauth_obj.get("subscription_type"))
        .and_then(Value::as_str);
    let tier = oauth_obj
        .get("rateLimitTier")
        .or_else(|| oauth_obj.get("rate_limit_tier"))
        .and_then(Value::as_str);
    let plan_name = map_claude_plan(sub_type, tier);

    let email = oauth_obj
        .get("email")
        .and_then(Value::as_str)
        .or_else(|| {
            val.get("oauthAccount")
                .and_then(|o| o.get("emailAddress"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(Some(ClaudeCredential {
        access_token,
        refresh_token,
        expires_at,
        plan_name,
        email,
        source,
        nested_oauth_obj: nested,
    }))
}

fn map_claude_plan(sub_type: Option<&str>, rate_limit_tier: Option<&str>) -> Option<String> {
    let tier = rate_limit_tier.unwrap_or("").trim().to_ascii_lowercase();
    let sub = sub_type.unwrap_or("").trim().to_ascii_lowercase();

    if tier.contains("20x") || tier.contains("ultra") || sub.contains("ultra") {
        return Some("Ultra".to_string());
    }
    if tier.contains("max") || sub.contains("max") {
        return Some("Max".to_string());
    }
    if tier.contains("pro") || sub.contains("pro") {
        return Some("Pro".to_string());
    }
    if tier.contains("team") || sub.contains("team") {
        return Some("Team".to_string());
    }
    if tier.contains("enterprise") || sub.contains("enterprise") {
        return Some("Enterprise".to_string());
    }

    let raw = sub_type.or(rate_limit_tier)?.trim();
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

fn needs_proactive_refresh(cred: &ClaudeCredential, now: DateTime<Utc>) -> bool {
    let Some(exp) = cred.expires_at else {
        return false;
    };
    exp <= now + Duration::seconds(REFRESH_LEAD_SECS)
}

fn perform_token_refresh(
    refresh_token: &str,
    now: DateTime<Utc>,
) -> Result<RotatedToken, RefreshTokenError> {
    let payload = json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh_token,
        "client_id": OAUTH_CLIENT_ID,
        "scope": OAUTH_SCOPE,
    });

    let req = HttpRequest::post(OAUTH_TOKEN_URL)
        .header("Accept", "application/json")
        .header("User-Agent", USER_AGENT)
        .json_body(&payload)
        .map_err(RefreshTokenError::Transient)?;

    match req.send() {
        Ok(resp) if (200..300).contains(&resp.status) => {
            let body: Value = resp
                .json()
                .map_err(|e| RefreshTokenError::Transient(format!("parse refresh response: {e}")))?;
            let access_token = body
                .get("access_token")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .ok_or_else(|| {
                    RefreshTokenError::Transient("refresh response missing access_token".into())
                })?;

            let new_refresh = body
                .get("refresh_token")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let expires_at = body
                .get("expires_in")
                .and_then(Value::as_i64)
                .filter(|&s| s > 0)
                .map(|s| now + Duration::seconds(s))
                .or_else(|| body.get("expires_at").and_then(parse_flexible_timestamp));

            let scopes = body
                .get("scope")
                .and_then(Value::as_str)
                .map(|s| {
                    s.split_whitespace()
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .filter(|v| !v.is_empty());

            Ok(RotatedToken {
                access_token,
                refresh_token: new_refresh,
                expires_at,
                scopes,
            })
        }
        Ok(resp) => {
            let code = resp.status;
            let body_text = resp.text_lossy();
            if matches!(code, 400 | 401 | 403) {
                Err(RefreshTokenError::Auth(format!(
                    "Claude Code OAuth session expired (HTTP {code}) — run `claude login`"
                )))
            } else {
                Err(RefreshTokenError::Transient(format!(
                    "Claude Code token refresh HTTP {code}: {}",
                    summarize_err_text(&body_text)
                )))
            }
        }
        Err(e) => Err(RefreshTokenError::Transient(format!(
            "Claude Code token refresh failed: {e}"
        ))),
    }
}

fn apply_rotated_token(cred: &mut ClaudeCredential, rotated: RotatedToken) {
    cred.access_token = rotated.access_token.clone();
    if let Some(ref rt) = rotated.refresh_token {
        cred.refresh_token = Some(rt.clone());
    }
    if rotated.expires_at.is_some() {
        cred.expires_at = rotated.expires_at;
    }

    match cred.source.clone() {
        CredSource::File(path) => {
            let mut doc = read_json_file(&path).unwrap_or_else(|| json!({}));
            update_credentials_json_doc(&mut doc, cred, rotated.scopes.as_deref());
            let _ = write_json_atomic(&path, &doc);
        }
        CredSource::Keychain { service, account } => {
            let mut doc = read_macos_keychain_secret(&service, None)
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .unwrap_or_else(|| json!({}));
            update_credentials_json_doc(&mut doc, cred, rotated.scopes.as_deref());
            if let Ok(serialized) = serde_json::to_string(&doc) {
                let _ = write_macos_keychain_secret(&service, &account, &serialized);
            }
        }
        CredSource::Env => {}
    }
}

fn update_credentials_json_doc(
    doc: &mut Value,
    cred: &ClaudeCredential,
    scopes: Option<&[String]>,
) {
    if !doc.is_object() {
        *doc = json!({});
    }
    let target = if cred.nested_oauth_obj || doc.get("claudeAiOauth").is_some() {
        if !doc.get("claudeAiOauth").map(Value::is_object).unwrap_or(false) {
            doc["claudeAiOauth"] = json!({});
        }
        doc.get_mut("claudeAiOauth").and_then(Value::as_object_mut)
    } else {
        doc.as_object_mut()
    };

    if let Some(obj) = target {
        obj.insert("accessToken".to_string(), json!(cred.access_token));
        if let Some(ref rt) = cred.refresh_token {
            obj.insert("refreshToken".to_string(), json!(rt));
        }
        if let Some(exp) = cred.expires_at {
            obj.insert("expiresAt".to_string(), json!(exp.timestamp_millis()));
        }
        if let Some(s) = scopes {
            obj.insert("scopes".to_string(), json!(s));
        }
    }
}

fn fetch_usage(access_token: &str, now: DateTime<Utc>) -> UsageFetchOutcome {
    match HttpRequest::get(USAGE_URL)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("anthropic-beta", ANTHROPIC_BETA)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
    {
        Ok(resp) if (200..300).contains(&resp.status) => match resp.json::<Value>() {
            Ok(v) => UsageFetchOutcome::Ok(v),
            Err(e) => UsageFetchOutcome::Transient(format!("invalid Claude usage JSON: {e}")),
        },
        Ok(resp) if resp.status == 429 => {
            let retry_after = parse_retry_after(resp.header("retry-after"), now);
            UsageFetchOutcome::RateLimited { retry_after }
        }
        Ok(resp) if resp.status == 401 => {
            let body = resp.text_lossy();
            UsageFetchOutcome::Unauthorized(classify_auth_error(401, &body))
        }
        Ok(resp) if resp.status == 403 => {
            let body = resp.text_lossy();
            UsageFetchOutcome::Forbidden(classify_auth_error(403, &body))
        }
        Ok(resp) => {
            let code = resp.status;
            let body = resp.text_lossy();
            UsageFetchOutcome::Transient(format!(
                "Claude API HTTP {code}: {}",
                summarize_err_text(&body)
            ))
        }
        Err(e) => UsageFetchOutcome::Transient(format!("Claude API unreachable: {e}")),
    }
}

fn classify_auth_error(status: u16, body: &str) -> String {
    let lower = body.to_ascii_lowercase();
    if lower.contains("oauth_not_allowed_for_organization") {
        return "Claude Code OAuth is not allowed for your organization (`oauth_not_allowed_for_organization`)"
            .to_string();
    }
    if lower.contains("user:profile") || lower.contains("scope") {
        return "Claude Code OAuth token lacks `user:profile` scope — run `claude login`".to_string();
    }
    format!("Claude Code authentication failed (HTTP {status}) — run `claude login`")
}

fn build_account_snapshot(
    account_id: &str,
    account_label: &str,
    cred_plan: Option<&str>,
    body: &Value,
    now: DateTime<Utc>,
) -> AccountSnapshot {
    let mut windows = Vec::new();

    if let Some(w) = parse_standard_window(body.get("five_hour"), QuotaKind::Session5h) {
        windows.push(w);
    }
    if let Some(w) = parse_standard_window(body.get("seven_day"), QuotaKind::Weekly7d) {
        windows.push(w);
    }
    if let Some(w) = parse_standard_window(body.get("seven_day_sonnet"), QuotaKind::SonnetWeekly) {
        windows.push(w);
    }
    if let Some(w) = parse_fable_window(body) {
        windows.push(w);
    }
    if let Some(w) = parse_extra_usage_window(body.get("extra_usage")) {
        windows.push(w);
    }

    let plan_name = cred_plan
        .map(str::to_string)
        .or_else(|| {
            let sub = body
                .get("subscriptionType")
                .or_else(|| body.get("subscription_type"))
                .and_then(Value::as_str);
            let tier = body
                .get("rateLimitTier")
                .or_else(|| body.get("rate_limit_tier"))
                .and_then(Value::as_str);
            map_claude_plan(sub, tier)
        });

    AccountSnapshot {
        account_id: account_id.to_string(),
        account_label: account_label.to_string(),
        plan_name,
        windows,
        fetched_at: Some(now),
        freshness: FreshnessState::Current,
    }
}

fn parse_standard_window(entry: Option<&Value>, kind: QuotaKind) -> Option<QuotaWindow> {
    let obj = entry?.as_object()?;
    let used = obj.get("utilization").and_then(Value::as_f64)?;
    if !used.is_finite() {
        return None;
    }
    let resets_at = obj.get("resets_at").and_then(parse_flexible_timestamp);
    Some(QuotaWindow::new(kind, used, resets_at))
}

fn parse_fable_window(body: &Value) -> Option<QuotaWindow> {
    if let Some(w) = parse_standard_window(body.get("seven_day_fable"), QuotaKind::FableWeekly) {
        return Some(w);
    }
    let limits = body.get("limits")?;
    if let Some(arr) = limits.as_array() {
        for item in arr {
            let is_fable = ["id", "name", "key", "slug", "type", "model"]
                .iter()
                .filter_map(|k| item.get(*k).and_then(Value::as_str))
                .any(|s| s.to_ascii_lowercase().contains("fable"));
            if is_fable {
                if let Some(w) = parse_standard_window(Some(item), QuotaKind::FableWeekly) {
                    return Some(w);
                }
            }
        }
    } else if let Some(map) = limits.as_object() {
        for (k, v) in map {
            if k.to_ascii_lowercase().contains("fable") {
                if let Some(w) = parse_standard_window(Some(v), QuotaKind::FableWeekly) {
                    return Some(w);
                }
            }
        }
    }
    None
}

fn parse_extra_usage_window(entry: Option<&Value>) -> Option<QuotaWindow> {
    let obj = entry?.as_object()?;
    if obj.get("is_enabled").and_then(Value::as_bool) == Some(false) {
        return None;
    }

    let used_credits = obj.get("used_credits").and_then(Value::as_f64);
    let monthly_limit = obj.get("monthly_limit").and_then(Value::as_f64);
    let explicit_util = obj.get("utilization").and_then(Value::as_f64);

    let used_pct = match (explicit_util, used_credits, monthly_limit) {
        (Some(u), _, _) if u.is_finite() => u,
        (_, Some(used), Some(limit)) if used.is_finite() && limit.is_finite() && limit > 0.0 => {
            (used / limit) * 100.0
        }
        _ => return None,
    };

    let resets_at = obj.get("resets_at").and_then(parse_flexible_timestamp);
    let mut win = QuotaWindow::new(QuotaKind::ExtraUsage, used_pct, resets_at);
    if let (Some(used), Some(limit)) = (used_credits, monthly_limit) {
        if used.is_finite() && limit.is_finite() && limit > 0.0 {
            win = win.with_detail(format!("${:.2} / ${:.2}", used / 100.0, limit / 100.0));
        }
    }
    Some(win)
}

fn summarize_err_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "empty error body".to_string()
    } else if trimmed.len() > 140 {
        format!("{}...", &trimmed[..140])
    } else {
        trimmed.to_string()
    }
}

fn cooldown_snapshot(
    mgr: &RefreshManager,
    provider: ProviderId,
    account_id: &str,
    account_label: &str,
    until: DateTime<Utc>,
) -> AccountSnapshot {
    if let Some(mut prior) = mgr.last_good_for(provider, account_id).cloned() {
        prior.freshness = FreshnessState::RateLimited {
            retry_at: Some(until),
        };
        return prior;
    }
    AccountSnapshot {
        account_id: account_id.to_string(),
        account_label: account_label.to_string(),
        plan_name: None,
        windows: Vec::new(),
        fetched_at: None,
        freshness: FreshnessState::RateLimited {
            retry_at: Some(until),
        },
    }
}

fn snapshot_single(provider: ProviderId, account: AccountSnapshot) -> ProviderSnapshot {
    ProviderSnapshot {
        provider,
        accounts: vec![account],
        active_account_idx: 0,
        refreshing: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn rejects_oauth_token_missing_user_profile_scope() {
        let missing_profile = json!({
            "claudeAiOauth": {
                "accessToken": "test-claude-access-token",
                "refreshToken": "test-claude-refresh-token",
                "expiresAt": 1_800_000_000_000i64,
                "scopes": ["user:inference"],
                "subscriptionType": "max"
            }
        });
        let err = parse_credential_value(&missing_profile, CredSource::Env).unwrap_err();
        assert!(err.contains("user:profile"));

        let empty_scopes = json!({
            "claudeAiOauth": {
                "accessToken": "test-claude-access-token",
                "scopes": [],
                "rateLimitTier": "default_claude_max_20x"
            }
        });
        let ok = parse_credential_value(&empty_scopes, CredSource::Env)
            .unwrap()
            .expect("empty scopes array should be accepted");
        assert_eq!(ok.plan_name.as_deref(), Some("Ultra"));
    }

    #[test]
    fn maps_subscription_and_rate_limit_tiers() {
        assert_eq!(
            map_claude_plan(Some("max"), Some("default_claude_max_20x")).as_deref(),
            Some("Ultra")
        );
        assert_eq!(
            map_claude_plan(Some("ultra"), None).as_deref(),
            Some("Ultra")
        );
        assert_eq!(
            map_claude_plan(Some("max"), Some("default_claude_max_5x")).as_deref(),
            Some("Max")
        );
        assert_eq!(
            map_claude_plan(Some("pro"), None).as_deref(),
            Some("Pro")
        );
    }

    #[test]
    fn parses_usage_windows_including_fable_and_extra_usage() {
        let now = Utc::now();
        let body = json!({
            "five_hour": { "utilization": 22.5, "resets_at": "2026-12-08T15:00:00Z" },
            "seven_day": { "utilization": 48.0, "resets_at": "2026-12-12T00:00:00Z" },
            "seven_day_sonnet": { "utilization": 15.0, "resets_at": "2026-12-12T00:00:00Z" },
            "limits": [
                { "id": "fable", "name": "Fable", "utilization": 33.0, "resets_at": "2026-12-12T00:00:00Z" }
            ],
            "extra_usage": {
                "is_enabled": true,
                "used_credits": 1250,
                "monthly_limit": 5000
            }
        });

        let snap = build_account_snapshot("default", "Claude Code", Some("Max"), &body, now);
        assert_eq!(snap.plan_name.as_deref(), Some("Max"));
        assert_eq!(snap.windows.len(), 5);
        assert_eq!(snap.windows[0].kind, QuotaKind::Session5h);
        assert_eq!(snap.windows[0].used_percent, 22.5);
        assert_eq!(snap.windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(snap.windows[2].kind, QuotaKind::SonnetWeekly);
        assert_eq!(snap.windows[3].kind, QuotaKind::FableWeekly);
        assert_eq!(snap.windows[3].used_percent, 33.0);
        assert_eq!(snap.windows[4].kind, QuotaKind::ExtraUsage);
        assert_eq!(snap.windows[4].used_percent, 25.0);
        assert_eq!(snap.windows[4].extra_detail.as_deref(), Some("$12.50 / $50.00"));
    }

    #[test]
    fn persists_rotated_credentials_to_file_preserving_metadata() {
        let tmp = std::env::temp_dir().join("skive_claude_creds_rotate_test.json");
        let _ = fs::remove_file(&tmp);

        let initial = json!({
            "claudeAiOauth": {
                "accessToken": "old-access",
                "refreshToken": "old-refresh",
                "expiresAt": 1_700_000_000_000i64,
                "scopes": ["user:profile", "user:inference"],
                "subscriptionType": "max",
                "rateLimitTier": "default_claude_max_20x"
            }
        });
        write_json_atomic(&tmp, &initial).unwrap();

        let loaded = read_json_file(&tmp).unwrap();
        let mut cred = parse_credential_value(&loaded, CredSource::File(tmp.clone()))
            .unwrap()
            .unwrap();
        let now = Utc::now();
        assert!(needs_proactive_refresh(&cred, now));

        apply_rotated_token(
            &mut cred,
            RotatedToken {
                access_token: "new-access".to_string(),
                refresh_token: Some("new-refresh".to_string()),
                expires_at: Some(now + Duration::hours(8)),
                scopes: Some(vec!["user:profile".to_string(), "user:inference".to_string()]),
            },
        );

        let persisted = read_json_file(&tmp).unwrap();
        assert_eq!(persisted["claudeAiOauth"]["accessToken"], "new-access");
        assert_eq!(persisted["claudeAiOauth"]["refreshToken"], "new-refresh");
        assert_eq!(
            persisted["claudeAiOauth"]["rateLimitTier"],
            "default_claude_max_20x"
        );

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn classifies_org_forbidden_and_config_dir_hash_suffix() {
        let msg = classify_auth_error(
            403,
            r#"{"error":{"type":"permission_error","message":"oauth_not_allowed_for_organization"}}"#,
        );
        assert!(msg.contains("oauth_not_allowed_for_organization"));

        let h = claude_config_dir_hash8("/tmp/custom-claude");
        assert_eq!(h.len(), 8);
        assert!(h.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    }
}
