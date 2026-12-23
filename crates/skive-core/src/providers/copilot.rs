use crate::auth_discovery::{
    home_dir, local_data_dir, nonempty_env, parse_flexible_timestamp, read_json_file,
    read_macos_keychain_secret, read_windows_credential, roaming_config_dir,
    run_command_with_timeout,
};
use crate::config::AppConfig;
use crate::http::{HttpRequest, HttpResponse, DEFAULT_USER_AGENT};
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration as StdDuration;

const KEYCHAIN_SERVICE: &str = "gh:github.com";
const KEYRING_B64_PREFIX: &str = "go-keyring-base64:";
const USAGE_URL: &str = "https://api.github.com/copilot_internal/user";
const EDITOR_VERSION: &str = "vscode/1.96.0";
const USER_AGENT: &str = DEFAULT_USER_AGENT;
const GH_CLI_TIMEOUT_MS: u64 = 1500;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::GitHubCopilot
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_token().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(cred) = discover_token() else {
            return RefreshManager::not_configured_snapshot(
                self.id(),
                "Sign in with GitHub Copilot in VS Code or `gh auth login`",
            );
        };

        let account_id = cred
            .user
            .clone()
            .unwrap_or_else(|| "default".to_string());
        let account_label = cred
            .user
            .clone()
            .unwrap_or_else(|| "GitHub Copilot".to_string());

        if let Some(until) = mgr.is_in_cooldown(self.id(), &account_id, now) {
            return snapshot_single(
                self.id(),
                cooldown_snapshot(mgr, self.id(), &account_id, &account_label, until),
            );
        }

        let account_snap = match fetch_usage(&cred.token, now) {
            UsageFetchOutcome::Ok(body) => {
                let snap = build_account_snapshot(&account_id, &account_label, &body, now);
                mgr.record_success(self.id(), snap)
            }
            UsageFetchOutcome::RateLimited { retry_after } => mgr.record_rate_limited(
                self.id(),
                &account_id,
                &account_label,
                retry_after,
                now,
            ),
            UsageFetchOutcome::Auth(msg) => {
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
struct CopilotCredential {
    token: String,
    user: Option<String>,
}

#[derive(Debug)]
enum UsageFetchOutcome {
    Ok(Value),
    RateLimited { retry_after: Option<i64> },
    Auth(String),
    Transient(String),
}

fn candidate_copilot_json_files(
    local_dir: Option<&PathBuf>,
    roaming_dir: Option<&PathBuf>,
    home: Option<&PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(d) = local_dir {
        dirs.push(d.join("github-copilot"));
    }
    if let Some(d) = roaming_dir {
        let p = d.join("github-copilot");
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    if let Some(h) = home {
        let p = h.join(".config").join("github-copilot");
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }

    let mut files = Vec::new();
    for dir in dirs {
        files.push(dir.join("hosts.json"));
        files.push(dir.join("apps.json"));
    }
    files
}

fn candidate_gh_hosts_yml_files(
    roaming_dir: Option<&PathBuf>,
    home: Option<&PathBuf>,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(d) = roaming_dir {
        files.push(d.join("GitHub CLI").join("hosts.yml"));
        let gh = d.join("gh").join("hosts.yml");
        if !files.contains(&gh) {
            files.push(gh);
        }
    }
    if let Some(h) = home {
        let p = h.join(".config").join("gh").join("hosts.yml");
        if !files.contains(&p) {
            files.push(p);
        }
    }
    files
}

fn discover_token() -> Option<CopilotCredential> {
    if let Some(tok) = nonempty_env("COPILOT_GITHUB_TOKEN") {
        return Some(CopilotCredential {
            token: tok,
            user: None,
        });
    }

    let local = local_data_dir();
    let roaming = roaming_config_dir();
    let home = home_dir();

    for path in candidate_copilot_json_files(local.as_ref(), roaming.as_ref(), home.as_ref()) {
        if let Some(val) = read_json_file(&path) {
            if let Some(cred) = parse_copilot_hosts_json(&val) {
                return Some(cred);
            }
        }
    }

    let mut has_gh_hosts_yml = false;
    for path in candidate_gh_hosts_yml_files(roaming.as_ref(), home.as_ref()) {
        if path.exists() {
            has_gh_hosts_yml = true;
        }
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Some(cred) = parse_gh_hosts_yml(&raw) {
                return Some(cred);
            }
        }
    }

    if let Some(secret) = read_macos_keychain_secret(KEYCHAIN_SERVICE, None) {
        if let Some(tok) = decode_keychain_token(&secret) {
            return Some(CopilotCredential {
                token: tok,
                user: None,
            });
        }
    }

    let win_cred = read_windows_credential(KEYCHAIN_SERVICE);
    if let Some(ref secret) = win_cred {
        if let Some(tok) = decode_keychain_token(secret) {
            return Some(CopilotCredential {
                token: tok,
                user: None,
            });
        }
    }

    // On Windows cold boot, avoid spawning `gh.exe` unless gh config or Credential Manager entry exists.
    #[cfg(target_os = "windows")]
    if !has_gh_hosts_yml && win_cred.is_none() {
        return None;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = has_gh_hosts_yml;

    if let Some(tok) = read_gh_cli_token() {
        return Some(CopilotCredential {
            token: tok,
            user: None,
        });
    }

    None
}

fn parse_copilot_hosts_json(val: &Value) -> Option<CopilotCredential> {
    let map = val.as_object()?;
    for (host, entry) in map {
        if !host.to_ascii_lowercase().starts_with("github.com") {
            continue;
        }
        if let Some(cred) = extract_json_oauth_entry(entry) {
            return Some(cred);
        }
    }
    for entry in map.values() {
        if let Some(cred) = extract_json_oauth_entry(entry) {
            return Some(cred);
        }
    }
    None
}

fn extract_json_oauth_entry(entry: &Value) -> Option<CopilotCredential> {
    let obj = entry.as_object()?;
    let token = obj
        .get("oauth_token")
        .or_else(|| obj.get("token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let user = obj
        .get("user")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(CopilotCredential { token, user })
}

fn parse_gh_hosts_yml(raw: &str) -> Option<CopilotCredential> {
    let mut current_host: Option<String> = None;
    let mut github_token: Option<String> = None;
    let mut github_user: Option<String> = None;
    let mut fallback_token: Option<String> = None;
    let mut fallback_user: Option<String> = None;

    for line in raw.lines() {
        let stripped_comment = strip_yaml_comment(line);
        if stripped_comment.trim().is_empty() {
            continue;
        }
        let indent = stripped_comment
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .count();
        let trimmed = stripped_comment.trim();

        if indent == 0 {
            if let Some(host_key) = trimmed.strip_suffix(':') {
                let host = clean_yaml_scalar(host_key).to_ascii_lowercase();
                current_host = Some(host);
                continue;
            }
        }

        let in_github_com = current_host.as_deref() == Some("github.com");
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = clean_yaml_scalar(v);
            if val.is_empty() {
                continue;
            }
            if key == "oauth_token" {
                if in_github_com && github_token.is_none() {
                    github_token = Some(val);
                } else if current_host.is_none() && fallback_token.is_none() {
                    fallback_token = Some(val);
                }
            } else if key == "user" {
                if in_github_com && github_user.is_none() {
                    github_user = Some(val);
                } else if current_host.is_none() && fallback_user.is_none() {
                    fallback_user = Some(val);
                }
            }
        }
    }

    if let Some(token) = github_token {
        return Some(CopilotCredential {
            token,
            user: github_user,
        });
    }
    fallback_token.map(|token| CopilotCredential {
        token,
        user: fallback_user,
    })
}

fn strip_yaml_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b'#' if !in_single && !in_double && (i == 0 || bytes[i - 1].is_ascii_whitespace()) => {
                return &line[..i];
            }
            _ => {}
        }
    }
    line
}

fn clean_yaml_scalar(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s = &s[1..s.len() - 1];
    }
    s.trim().to_string()
}

fn decode_keychain_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(b64) = trimmed.strip_prefix(KEYRING_B64_PREFIX) {
        let bytes = STANDARD.decode(b64.trim()).ok()?;
        let s = String::from_utf8(bytes).ok()?;
        let clean = s.trim();
        if clean.is_empty() {
            None
        } else {
            Some(clean.to_string())
        }
    } else {
        Some(trimmed.to_string())
    }
}

fn read_gh_cli_token() -> Option<String> {
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut candidates = vec![PathBuf::from("gh")];
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/opt/homebrew/bin/gh"));
        candidates.push(PathBuf::from("/usr/local/bin/gh"));
    }

    for bin in candidates {
        if bin.is_absolute() && !bin.is_file() {
            continue;
        }
        let mut cmd = Command::new(&bin);
        cmd.args(["auth", "token", "--hostname", "github.com"]);
        let Some(out) = run_command_with_timeout(&mut cmd, StdDuration::from_millis(GH_CLI_TIMEOUT_MS)) else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let s = String::from_utf8_lossy(&out.stdout);
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn fetch_usage(token: &str, now: DateTime<Utc>) -> UsageFetchOutcome {
    match HttpRequest::get(USAGE_URL)
        .header("Authorization", format!("token {token}"))
        .header("Accept", "application/json")
        .header("Editor-Version", EDITOR_VERSION)
        .header("User-Agent", USER_AGENT)
        .send()
    {
        Ok(resp) if (200..300).contains(&resp.status) => match resp.json::<Value>() {
            Ok(v) => UsageFetchOutcome::Ok(v),
            Err(e) => UsageFetchOutcome::Transient(format!("invalid Copilot JSON: {e}")),
        },
        Ok(resp) if resp.status == 429 => {
            let retry_after = parse_retry_after(resp.header("retry-after"), now);
            UsageFetchOutcome::RateLimited { retry_after }
        }
        Ok(resp) if resp.status == 403 => classify_403_response(&resp, now),
        Ok(resp) if resp.status == 401 => UsageFetchOutcome::Auth(
            "GitHub Copilot token unauthorized or expired — run `gh auth login`".to_string(),
        ),
        Ok(resp) => {
            let code = resp.status;
            let body = resp.text_lossy();
            UsageFetchOutcome::Transient(format!(
                "Copilot API HTTP {code}: {}",
                summarize_err_text(&body)
            ))
        }
        Err(e) => UsageFetchOutcome::Transient(format!("Copilot API unreachable: {e}")),
    }
}

fn classify_403_response(resp: &HttpResponse, now: DateTime<Utc>) -> UsageFetchOutcome {
    let retry_after_hdr = parse_retry_after(resp.header("retry-after"), now);
    let remaining_hdr = resp.header("x-ratelimit-remaining").map(str::trim).map(str::to_string);
    let reset_epoch = resp
        .header("x-ratelimit-reset")
        .and_then(|s| s.trim().parse::<i64>().ok());
    let body = resp.text_lossy();

    classify_403_parts(
        remaining_hdr.as_deref(),
        reset_epoch,
        retry_after_hdr,
        &body,
        now,
    )
}

fn classify_403_parts(
    remaining_hdr: Option<&str>,
    reset_epoch: Option<i64>,
    retry_after_hdr: Option<i64>,
    body: &str,
    now: DateTime<Utc>,
) -> UsageFetchOutcome {
    let lower_body = body.to_ascii_lowercase();
    let is_rate_limited = remaining_hdr == Some("0")
        || retry_after_hdr.is_some()
        || (reset_epoch.is_some() && (remaining_hdr.is_none() || lower_body.contains("rate limit")));

    if is_rate_limited {
        let retry_after = retry_after_hdr.or_else(|| {
            reset_epoch.map(|ts| (ts - now.timestamp()).clamp(1, 3600))
        });
        UsageFetchOutcome::RateLimited { retry_after }
    } else {
        UsageFetchOutcome::Auth(
            "GitHub Copilot access denied (HTTP 403) — check Copilot plan or token permissions"
                .to_string(),
        )
    }
}

fn build_account_snapshot(
    account_id: &str,
    account_label: &str,
    body: &Value,
    now: DateTime<Utc>,
) -> AccountSnapshot {
    let resets_at = parse_copilot_reset_time(body);
    let snapshots = body.get("quota_snapshots");
    let mut windows = Vec::new();

    if let Some(prem) = snapshots.and_then(|s| s.get("premium_interactions")) {
        if let Some(w) = parse_quota_snapshot_entry(prem, QuotaKind::Credits, Some("Premium"), resets_at)
        {
            windows.push(w);
        }
    }

    let chat_val = snapshots.and_then(|s| s.get("chat"));
    let comp_val = snapshots.and_then(|s| s.get("completions"));
    if let Some(w) = pick_secondary_copilot_window(chat_val, comp_val, resets_at) {
        windows.push(w);
    }

    let plan_name = map_copilot_plan(
        body.get("copilot_plan").and_then(Value::as_str),
        body.get("access_type_sku").and_then(Value::as_str),
    );

    let login = body
        .get("login")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    AccountSnapshot {
        account_id: login.unwrap_or(account_id).to_string(),
        account_label: login.unwrap_or(account_label).to_string(),
        plan_name,
        windows,
        fetched_at: Some(now),
        freshness: FreshnessState::Current,
    }
}

fn parse_copilot_reset_time(body: &Value) -> Option<DateTime<Utc>> {
    if let Some(ts) = body.get("quota_reset_date_utc").and_then(parse_flexible_timestamp) {
        return Some(ts);
    }
    let date_only = body.get("quota_reset_date").and_then(Value::as_str)?.trim();
    if date_only.is_empty() {
        return None;
    }
    if let Some(ts) = parse_flexible_timestamp(&json!(date_only)) {
        return Some(ts);
    }
    parse_flexible_timestamp(&json!(format!("{date_only}T00:00:00Z")))
}

fn is_unlimited_snapshot(val: &Value) -> bool {
    val.get("unlimited").and_then(Value::as_bool) == Some(true)
}

fn pick_secondary_copilot_window(
    chat: Option<&Value>,
    completions: Option<&Value>,
    resets_at: Option<DateTime<Utc>>,
) -> Option<QuotaWindow> {
    match (chat, completions) {
        (Some(c), Some(comp)) => {
            if is_unlimited_snapshot(c) && !is_unlimited_snapshot(comp) {
                parse_quota_snapshot_entry(comp, QuotaKind::Weekly7d, Some("Completions"), resets_at)
            } else {
                let mut w =
                    parse_quota_snapshot_entry(c, QuotaKind::Weekly7d, Some("Chat"), resets_at)?;
                if is_unlimited_snapshot(c) && is_unlimited_snapshot(comp) {
                    w = w.with_detail("Chat & completions unlimited");
                }
                Some(w)
            }
        }
        (Some(c), None) => {
            parse_quota_snapshot_entry(c, QuotaKind::Weekly7d, Some("Chat"), resets_at)
        }
        (None, Some(comp)) => {
            parse_quota_snapshot_entry(comp, QuotaKind::Weekly7d, Some("Completions"), resets_at)
        }
        (None, None) => None,
    }
}

fn parse_quota_snapshot_entry(
    entry: &Value,
    kind: QuotaKind,
    label_override: Option<&str>,
    resets_at: Option<DateTime<Utc>>,
) -> Option<QuotaWindow> {
    let obj = entry.as_object()?;
    let unlimited = obj.get("unlimited").and_then(Value::as_bool).unwrap_or(false);
    let entitlement = obj.get("entitlement").and_then(Value::as_f64);
    let remaining = obj
        .get("quota_remaining")
        .or_else(|| obj.get("remaining"))
        .and_then(Value::as_f64);
    let pct_remaining = obj.get("percent_remaining").and_then(Value::as_f64);

    let used_pct = if unlimited {
        0.0
    } else if let Some(pr) = pct_remaining.filter(|v| v.is_finite()) {
        (100.0 - pr).clamp(0.0, 100.0)
    } else if let (Some(rem), Some(ent)) = (remaining, entitlement) {
        if rem.is_finite() && ent.is_finite() && ent > 0.0 {
            (100.0 - (rem / ent) * 100.0).clamp(0.0, 100.0)
        } else {
            return None;
        }
    } else {
        return None;
    };

    let mut win = QuotaWindow::new(kind, used_pct, resets_at);
    if let Some(lbl) = label_override {
        win = win.with_label(lbl);
    }

    if unlimited {
        win = win.with_detail("Unlimited");
    } else if let (Some(rem), Some(ent)) = (remaining, entitlement) {
        if rem.is_finite() && ent.is_finite() && ent > 0.0 {
            let rem_str = if (rem.fract()).abs() < 0.05 {
                format!("{rem:.0}")
            } else {
                format!("{rem:.1}")
            };
            win = win.with_detail(format!("{rem_str}/{ent:.0} left"));
        }
    }

    Some(win)
}

fn map_copilot_plan(plan: Option<&str>, sku: Option<&str>) -> Option<String> {
    let combined = format!(
        "{} {}",
        plan.unwrap_or("").trim().to_ascii_lowercase(),
        sku.unwrap_or("").trim().to_ascii_lowercase()
    );
    let norm = combined.trim();
    if norm.is_empty() {
        return None;
    }
    if norm.contains("enterprise") {
        return Some("Enterprise".to_string());
    }
    if norm.contains("business") {
        return Some("Business".to_string());
    }
    if norm.contains("pro_plus") || norm.contains("pro+") {
        return Some("Pro+".to_string());
    }
    if norm.contains("free") {
        return Some("Free".to_string());
    }
    if norm.contains("individual") || norm.contains("pro") {
        return Some("Pro".to_string());
    }
    plan.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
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
    use chrono::Duration;

    #[test]
    fn parses_copilot_hosts_and_apps_json() {
        let hosts = json!({
            "github.com": {
                "user": "dev-octo",
                "oauth_token": "test-copilot-hosts-token"
            }
        });
        let cred = parse_copilot_hosts_json(&hosts).unwrap();
        assert_eq!(cred.token, "test-copilot-hosts-token");
        assert_eq!(cred.user.as_deref(), Some("dev-octo"));

        let apps = json!({
            "github.com:Iv1.0123456789abcdef": {
                "user": "app-user",
                "oauth_token": "test-copilot-apps-token"
            }
        });
        let cred2 = parse_copilot_hosts_json(&apps).unwrap();
        assert_eq!(cred2.token, "test-copilot-apps-token");
        assert_eq!(cred2.user.as_deref(), Some("app-user"));
    }

    #[test]
    fn parses_gh_hosts_yml_scanning_github_com() {
        let yaml = r#"
enterprise.internal:
    oauth_token: "enterprise-only-token"
    user: ent-user
github.com:
    git_protocol: https
    users:
        octo-dev:
            oauth_token: test-gh-yml-token # trailing comment
    user: octo-dev
"#;
        let cred = parse_gh_hosts_yml(yaml).unwrap();
        assert_eq!(cred.token, "test-gh-yml-token");
        assert_eq!(cred.user.as_deref(), Some("octo-dev"));
    }

    #[test]
    fn parses_copilot_user_quota_snapshots() {
        let now = Utc::now();
        let body = json!({
            "login": "octo-dev",
            "copilot_plan": "individual",
            "quota_reset_date_utc": "2027-01-01T00:00:00Z",
            "quota_snapshots": {
                "premium_interactions": {
                    "entitlement": 300,
                    "percent_remaining": 82.5,
                    "quota_remaining": 247.5,
                    "unlimited": false
                },
                "chat": {
                    "entitlement": 500,
                    "percent_remaining": 90.0,
                    "remaining": 450,
                    "unlimited": false
                },
                "completions": {
                    "unlimited": true,
                    "percent_remaining": 100.0
                }
            }
        });

        let snap = build_account_snapshot("default", "GitHub Copilot", &body, now);
        assert_eq!(snap.account_id, "octo-dev");
        assert_eq!(snap.plan_name.as_deref(), Some("Pro"));
        assert_eq!(snap.windows.len(), 2);
        assert_eq!(snap.windows[0].kind, QuotaKind::Credits);
        assert!((snap.windows[0].used_percent - 17.5).abs() < 0.01);
        assert_eq!(snap.windows[0].extra_detail.as_deref(), Some("247.5/300 left"));
        assert_eq!(snap.windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(snap.windows[1].label, "Chat");
        assert!((snap.windows[1].used_percent - 10.0).abs() < 0.01);
    }

    #[test]
    fn handles_403_ratelimit_headers_vs_permission_denied() {
        let now = Utc::now();
        let reset_ts = (now + Duration::seconds(240)).timestamp();

        let rate_limited = classify_403_parts(Some("0"), Some(reset_ts), None, "API rate limit exceeded", now);
        match rate_limited {
            UsageFetchOutcome::RateLimited { retry_after } => {
                let secs = retry_after.unwrap();
                assert!((235..=245).contains(&secs));
            }
            other => panic!("expected RateLimited, got {other:?}"),
        }

        let denied = classify_403_parts(Some("4999"), None, None, "Copilot subscription required", now);
        assert!(matches!(denied, UsageFetchOutcome::Auth(_)));
    }

    #[test]
    fn decodes_go_keyring_base64_and_plain_tokens() {
        let encoded = format!(
            "{KEYRING_B64_PREFIX}{}",
            STANDARD.encode("test-decoded-keyring-tok")
        );
        assert_eq!(
            decode_keychain_token(&encoded).as_deref(),
            Some("test-decoded-keyring-tok")
        );
        assert_eq!(
            decode_keychain_token("  plain-token  ").as_deref(),
            Some("plain-token")
        );
    }
}
