use crate::auth_discovery::{
    home_dir, parse_flexible_timestamp, read_json_file, read_macos_keychain_secret,
    roaming_config_dir,
};
use crate::config::AppConfig;
use crate::http::{HttpRequest, DEFAULT_USER_AGENT};
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use crate::sqlite_vscdb::read_item_table_keys;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const USAGE_URL: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage";
const PLAN_URL: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService/GetPlanInfo";
const KEYCHAIN_ACCESS_SERVICE: &str = "cursor-access-token";
const KEYCHAIN_REFRESH_SERVICE: &str = "cursor-refresh-token";
const SEALED_PREFIX: &str = "cursor-safe-storage:v1:";
const USER_AGENT: &str = DEFAULT_USER_AGENT;

const KEY_ACCESS_TOKEN: &str = "cursorAuth/accessToken";
const KEY_REFRESH_TOKEN: &str = "cursorAuth/refreshToken";
const KEY_CACHED_EMAIL: &str = "cursorAuth/cachedEmail";
const KEY_MEMBERSHIP: &str = "cursorAuth/stripeMembershipType";

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::Cursor
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        !matches!(discover_auth(), CursorAuth::Missing)
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let cred = match discover_auth() {
            CursorAuth::Ready(c) => c,
            CursorAuth::Sealed => {
                let snap = mgr.record_auth_failure(
                    self.id(),
                    "default",
                    "Cursor",
                    "Cursor IDE token is sealed (`cursor-safe-storage:v1:`) — run `agent login` to authenticate Cursor CLI".to_string(),
                );
                return snapshot_single(self.id(), snap);
            }
            CursorAuth::Missing => {
                return RefreshManager::not_configured_snapshot(
                    self.id(),
                    "Sign in to Cursor or run `agent login` to connect Cursor",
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
            .unwrap_or_else(|| "Cursor".to_string());

        if let Some(until) = mgr.is_in_cooldown(self.id(), &account_id, now) {
            return snapshot_single(
                self.id(),
                cooldown_snapshot(mgr, self.id(), &account_id, &account_label, until),
            );
        }

        let usage_outcome = call_connect_rpc(USAGE_URL, &cred.access_token, now);
        let account_snap = match usage_outcome {
            RpcOutcome::Ok(usage_body) => {
                let plan_body = match call_connect_rpc(PLAN_URL, &cred.access_token, now) {
                    RpcOutcome::Ok(v) => Some(v),
                    _ => None,
                };
                let snap = build_account_snapshot(
                    &account_id,
                    &account_label,
                    cred.plan_hint.as_deref(),
                    &usage_body,
                    plan_body.as_ref(),
                    now,
                );
                mgr.record_success(self.id(), snap)
            }
            RpcOutcome::RateLimited { retry_after } => mgr.record_rate_limited(
                self.id(),
                &account_id,
                &account_label,
                retry_after,
                now,
            ),
            RpcOutcome::Auth(msg) => {
                mgr.record_auth_failure(self.id(), &account_id, &account_label, msg)
            }
            RpcOutcome::Transient(reason) => mgr.record_transient_failure(
                self.id(),
                &account_id,
                &account_label,
                reason,
            ),
        };

        snapshot_single(self.id(), account_snap)
    }
}

#[derive(Debug, Clone)]
struct CursorCredential {
    access_token: String,
    _refresh_token: Option<String>,
    email: Option<String>,
    plan_hint: Option<String>,
}

#[derive(Debug)]
enum CursorAuth {
    Ready(CursorCredential),
    Sealed,
    Missing,
}

#[derive(Debug)]
enum RpcOutcome {
    Ok(Value),
    RateLimited { retry_after: Option<i64> },
    Auth(String),
    Transient(String),
}

fn candidate_cli_json_files(home: Option<&PathBuf>) -> Vec<PathBuf> {
    let Some(h) = home else {
        return Vec::new();
    };
    let dir = h.join(".cursor");
    vec![dir.join("cli-config.json"), dir.join("auth.json")]
}

fn candidate_vscdb_files(roaming: Option<&PathBuf>, home: Option<&PathBuf>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(r) = roaming {
        paths.push(r.join("Cursor").join("User").join("globalStorage").join("state.vscdb"));
    }
    #[cfg(target_os = "macos")]
    if let Some(h) = home {
        let p = h
            .join("Library")
            .join("Application Support")
            .join("Cursor")
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = home;
    paths
}

fn discover_auth() -> CursorAuth {
    let home = home_dir();
    let roaming = roaming_config_dir();
    discover_auth_from_sources(
        read_macos_keychain_secret(KEYCHAIN_ACCESS_SERVICE, None).as_deref(),
        read_macos_keychain_secret(KEYCHAIN_REFRESH_SERVICE, None).as_deref(),
        &candidate_cli_json_files(home.as_ref()),
        &candidate_vscdb_files(roaming.as_ref(), home.as_ref()),
    )
}

fn discover_auth_from_sources(
    keychain_access: Option<&str>,
    keychain_refresh: Option<&str>,
    cli_files: &[PathBuf],
    vscdb_files: &[PathBuf],
) -> CursorAuth {
    let mut saw_sealed = false;
    let mut email_hint: Option<String> = None;
    let mut plan_hint: Option<String> = None;

    // 1. Cursor CLI Keychain items
    if let Some(raw_tok) = keychain_access.map(str::trim).filter(|s| !s.is_empty()) {
        if is_sealed_token(raw_tok) {
            saw_sealed = true;
        } else {
            let clean_tok = extract_token_or_json(raw_tok);
            if let Some(tok) = clean_tok {
                if is_sealed_token(&tok) {
                    saw_sealed = true;
                } else {
                    return CursorAuth::Ready(CursorCredential {
                        email: email_from_jwt(&tok),
                        access_token: tok,
                        _refresh_token: keychain_refresh.map(str::trim).map(str::to_string),
                        plan_hint: None,
                    });
                }
            }
        }
    }

    // 2. ~/.cursor/cli-config.json & ~/.cursor/auth.json
    for path in cli_files {
        if let Some(val) = read_json_file(path) {
            match parse_cli_auth_json(&val) {
                CursorAuth::Ready(mut cred) => {
                    if cred.email.is_none() {
                        cred.email = email_from_jwt(&cred.access_token);
                    }
                    return CursorAuth::Ready(cred);
                }
                CursorAuth::Sealed => saw_sealed = true,
                CursorAuth::Missing => {}
            }
        }
    }

    // 3. Cursor IDE state.vscdb
    for path in vscdb_files {
        if let Some(kv) = read_cursor_vscdb_items(path) {
            if email_hint.is_none() {
                email_hint = kv.get(KEY_CACHED_EMAIL).cloned();
            }
            if plan_hint.is_none() {
                plan_hint = kv.get(KEY_MEMBERSHIP).cloned();
            }
            if let Some(raw_access) = kv.get(KEY_ACCESS_TOKEN) {
                let tok = unwrap_json_quoted_string(raw_access);
                if is_sealed_token(&tok) {
                    saw_sealed = true;
                } else if !tok.is_empty() {
                    let refresh = kv
                        .get(KEY_REFRESH_TOKEN)
                        .map(|s| unwrap_json_quoted_string(s))
                        .filter(|s| !s.is_empty() && !is_sealed_token(s));
                    let email = email_hint.or_else(|| email_from_jwt(&tok));
                    return CursorAuth::Ready(CursorCredential {
                        access_token: tok,
                        _refresh_token: refresh,
                        email,
                        plan_hint,
                    });
                }
            }
        }
    }

    if saw_sealed {
        CursorAuth::Sealed
    } else {
        CursorAuth::Missing
    }
}

fn is_sealed_token(tok: &str) -> bool {
    tok.trim().starts_with(SEALED_PREFIX)
}

fn unwrap_json_quoted_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        if let Ok(unquoted) = serde_json::from_str::<String>(trimmed) {
            return unquoted.trim().to_string();
        }
    }
    trimmed.to_string()
}

fn extract_token_or_json(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            return match parse_cli_auth_json(&val) {
                CursorAuth::Ready(c) => Some(c.access_token),
                CursorAuth::Sealed => Some(SEALED_PREFIX.to_string()),
                CursorAuth::Missing => None,
            };
        }
    }
    Some(unwrap_json_quoted_string(trimmed))
}

fn parse_cli_auth_json(val: &Value) -> CursorAuth {
    let Some(root) = val.as_object() else {
        return CursorAuth::Missing;
    };
    let auth_obj = root
        .get("authInfo")
        .or_else(|| root.get("auth"))
        .and_then(Value::as_object)
        .unwrap_or(root);

    let access = auth_obj
        .get("accessToken")
        .or_else(|| auth_obj.get("access_token"))
        .or_else(|| auth_obj.get("token"))
        .or_else(|| root.get("accessToken"))
        .or_else(|| root.get("access_token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(tok) = access else {
        return CursorAuth::Missing;
    };
    if is_sealed_token(tok) {
        return CursorAuth::Sealed;
    }

    let refresh = auth_obj
        .get("refreshToken")
        .or_else(|| auth_obj.get("refresh_token"))
        .or_else(|| root.get("refreshToken"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_sealed_token(s))
        .map(str::to_string);

    let email = auth_obj
        .get("email")
        .or_else(|| root.get("email"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    CursorAuth::Ready(CursorCredential {
        access_token: tok.to_string(),
        _refresh_token: refresh,
        email,
        plan_hint: None,
    })
}

fn email_from_jwt(token: &str) -> Option<String> {
    let payload_b64 = token.split('.').nth(1)?.trim().trim_end_matches('=');
    if payload_b64.is_empty() {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    val.get("email")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn call_connect_rpc(url: &str, access_token: &str, now: DateTime<Utc>) -> RpcOutcome {
    let req = match HttpRequest::post(url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Connect-Protocol-Version", "1")
        .header("Accept", "application/json")
        .header("User-Agent", USER_AGENT)
        .json_body(&json!({}))
    {
        Ok(r) => r,
        Err(e) => return RpcOutcome::Transient(e),
    };

    match req.send() {
        Ok(resp) if (200..300).contains(&resp.status) => match resp.json::<Value>() {
            Ok(v) => RpcOutcome::Ok(v),
            Err(e) => RpcOutcome::Transient(format!("invalid Cursor response JSON: {e}")),
        },
        Ok(resp) if resp.status == 429 => {
            let retry_after = parse_retry_after(resp.header("retry-after"), now);
            RpcOutcome::RateLimited { retry_after }
        }
        Ok(resp) if matches!(resp.status, 401 | 403) => RpcOutcome::Auth(format!(
            "Cursor session unauthorized (HTTP {}) — run `agent login`",
            resp.status
        )),
        Ok(resp) => {
            let code = resp.status;
            let body = resp.text_lossy();
            RpcOutcome::Transient(format!(
                "Cursor API HTTP {code}: {}",
                summarize_err_text(&body)
            ))
        }
        Err(e) => RpcOutcome::Transient(format!("Cursor API unreachable: {e}")),
    }
}

fn build_account_snapshot(
    account_id: &str,
    account_label: &str,
    plan_hint: Option<&str>,
    usage_body: &Value,
    plan_body: Option<&Value>,
    now: DateTime<Utc>,
) -> AccountSnapshot {
    let mut windows = Vec::new();
    let resets_at = usage_body
        .get("billingCycleEnd")
        .or_else(|| usage_body.get("billing_cycle_end"))
        .and_then(parse_flexible_timestamp);

    if let Some(plan_usage) = usage_body
        .get("planUsage")
        .or_else(|| usage_body.get("plan_usage"))
    {
        if let Some(w) = parse_plan_usage_window(plan_usage, resets_at) {
            windows.push(w);
        }
    }

    if let Some(spend_usage) = usage_body
        .get("spendLimitUsage")
        .or_else(|| usage_body.get("spend_limit_usage"))
    {
        if let Some(w) = parse_spend_limit_window(spend_usage, resets_at) {
            windows.push(w);
        }
    }

    let plan_name = extract_plan_name(plan_body, plan_hint);

    AccountSnapshot {
        account_id: account_id.to_string(),
        account_label: account_label.to_string(),
        plan_name,
        windows,
        fetched_at: Some(now),
        freshness: FreshnessState::Current,
    }
}

fn parse_plan_usage_window(
    plan_usage: &Value,
    resets_at: Option<DateTime<Utc>>,
) -> Option<QuotaWindow> {
    let obj = plan_usage.as_object()?;
    let total_pct = obj
        .get("totalPercentUsed")
        .or_else(|| obj.get("total_percent_used"))
        .and_then(parse_json_f64);

    let limit = obj.get("limit").and_then(parse_json_f64);
    let total_spend = obj
        .get("totalSpend")
        .or_else(|| obj.get("total_spend"))
        .or_else(|| obj.get("includedSpend"))
        .and_then(parse_json_f64);
    let remaining = obj.get("remaining").and_then(parse_json_f64);

    let used_pct = if let Some(p) = total_pct.filter(|v| v.is_finite()) {
        p
    } else if let Some(lim) = limit.filter(|v| v.is_finite() && *v > 0.0) {
        if let Some(spent) = total_spend.filter(|v| v.is_finite()) {
            (spent / lim) * 100.0
        } else if let Some(rem) = remaining.filter(|v| v.is_finite()) {
            ((lim - rem) / lim) * 100.0
        } else {
            return None;
        }
    } else {
        return None;
    };

    let auto_pct = obj
        .get("autoPercentUsed")
        .or_else(|| obj.get("auto_percent_used"))
        .and_then(parse_json_f64)
        .filter(|v| v.is_finite());
    let api_pct = obj
        .get("apiPercentUsed")
        .or_else(|| obj.get("api_percent_used"))
        .and_then(parse_json_f64)
        .filter(|v| v.is_finite());

    let mut win = QuotaWindow::new(QuotaKind::Weekly7d, used_pct, resets_at).with_label("Total");
    if let (Some(auto_v), Some(api_v)) = (auto_pct, api_pct) {
        win = win.with_detail(format!("Auto {auto_v:.0}% · API {api_v:.0}%"));
    } else if let (Some(spent), Some(lim)) = (total_spend, limit) {
        if spent.is_finite() && lim.is_finite() && lim > 0.0 {
            win = win.with_detail(format!("${:.2} / ${:.2}", spent / 100.0, lim / 100.0));
        }
    }
    Some(win)
}

fn parse_spend_limit_window(
    spend_usage: &Value,
    resets_at: Option<DateTime<Utc>>,
) -> Option<QuotaWindow> {
    let obj = spend_usage.as_object()?;
    let limit_type = obj
        .get("limitType")
        .or_else(|| obj.get("limit_type"))
        .and_then(Value::as_str)
        .unwrap_or("user");

    let ind_limit = obj
        .get("individualLimit")
        .or_else(|| obj.get("individual_limit"))
        .and_then(parse_json_f64)
        .filter(|v| v.is_finite() && *v > 0.0);

    let limit = ind_limit.or_else(|| {
        if !limit_type.eq_ignore_ascii_case("team") {
            obj.get("limit")
                .and_then(parse_json_f64)
                .filter(|v| v.is_finite() && *v > 0.0)
        } else {
            None
        }
    })?;

    let ind_remaining = obj
        .get("individualRemaining")
        .or_else(|| obj.get("individual_remaining"))
        .and_then(parse_json_f64)
        .filter(|v| v.is_finite());

    let total_spend = obj
        .get("totalSpend")
        .or_else(|| obj.get("total_spend"))
        .or_else(|| obj.get("individualUsed"))
        .and_then(parse_json_f64)
        .filter(|v| v.is_finite());

    let used = if let Some(rem) = ind_remaining {
        (limit - rem).max(0.0)
    } else if let Some(spent) = total_spend {
        spent.max(0.0)
    } else {
        0.0
    };

    let used_pct = (used / limit) * 100.0;
    let detail = format!("${:.2} / ${:.2}", used / 100.0, limit / 100.0);
    Some(
        QuotaWindow::new(QuotaKind::ExtraUsage, used_pct, resets_at)
            .with_label("On-demand")
            .with_detail(detail),
    )
}

fn extract_plan_name(plan_body: Option<&Value>, plan_hint: Option<&str>) -> Option<String> {
    if let Some(body) = plan_body {
        let from_api = body
            .get("planInfo")
            .or_else(|| body.get("plan_info"))
            .and_then(|p| p.get("planName").or_else(|| p.get("plan_name")))
            .or_else(|| body.get("planName").or_else(|| body.get("plan_name")))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if from_api.is_some() {
            return from_api;
        }
    }

    let hint = plan_hint.map(unwrap_json_quoted_string)?;
    if hint.is_empty() {
        return None;
    }
    let mut chars = hint.chars();
    let first = chars.next()?;
    Some(format!(
        "{}{}",
        first.to_uppercase(),
        chars.as_str().to_ascii_lowercase()
    ))
}

fn parse_json_f64(val: &Value) -> Option<f64> {
    if let Some(f) = val.as_f64() {
        Some(f)
    } else if let Some(s) = val.as_str() {
        s.trim().parse::<f64>().ok()
    } else {
        None
    }
}

fn read_cursor_vscdb_items(db_path: &Path) -> Option<HashMap<String, String>> {
    read_item_table_keys(
        db_path,
        &[
            KEY_ACCESS_TOKEN,
            KEY_REFRESH_TOKEN,
            KEY_CACHED_EMAIL,
            KEY_MEMBERSHIP,
        ],
    )
    .ok()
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
    use crate::auth_discovery::write_json_atomic;
    use crate::sqlite_vscdb::parse_item_table_keys;
    use crate::sqlite_vscdb::test_helpers::build_synthetic_vscdb;
    use std::fs;

    #[test]
    fn reads_cursor_auth_items_from_synthetic_vscdb_and_detects_sealed() {
        let db_sealed = build_synthetic_vscdb(&[
            (KEY_ACCESS_TOKEN, "cursor-safe-storage:v1:encrypted_blob_here"),
            (KEY_CACHED_EMAIL, "dev@example.com"),
        ]);
        let parsed = parse_item_table_keys(&db_sealed, None, &[KEY_ACCESS_TOKEN, KEY_CACHED_EMAIL]).unwrap();
        assert_eq!(
            parsed.get(KEY_ACCESS_TOKEN).map(String::as_str),
            Some("cursor-safe-storage:v1:encrypted_blob_here")
        );

        let vscdb_path = std::env::temp_dir().join("skive_cursor_sealed_test.vscdb");
        fs::write(&vscdb_path, &db_sealed).unwrap();

        let auth = discover_auth_from_sources(None, None, &[], &[vscdb_path.clone()]);
        assert!(matches!(auth, CursorAuth::Sealed));

        let _ = fs::remove_file(&vscdb_path);
    }

    #[test]
    fn unsealed_cli_auth_overrides_sealed_vscdb() {
        let db_sealed = build_synthetic_vscdb(&[
            (KEY_ACCESS_TOKEN, "cursor-safe-storage:v1:sealed_blob"),
        ]);
        let vscdb_path = std::env::temp_dir().join("skive_cursor_override_test.vscdb");
        let cli_path = std::env::temp_dir().join("skive_cursor_cli_config_test.json");
        fs::write(&vscdb_path, &db_sealed).unwrap();
        write_json_atomic(
            &cli_path,
            &json!({
                "authInfo": {
                    "accessToken": "test-cli-unsealed-jwt",
                    "refreshToken": "test-cli-refresh",
                    "email": "cli@example.com"
                }
            }),
        )
        .unwrap();

        let auth = discover_auth_from_sources(None, None, &[cli_path.clone()], &[vscdb_path.clone()]);
        match auth {
            CursorAuth::Ready(c) => {
                assert_eq!(c.access_token, "test-cli-unsealed-jwt");
                assert_eq!(c.email.as_deref(), Some("cli@example.com"));
            }
            other => panic!("expected Ready, got {other:?}"),
        }

        let _ = fs::remove_file(&vscdb_path);
        let _ = fs::remove_file(&cli_path);
    }

    #[test]
    fn parses_connect_rpc_current_period_usage_and_plan_info() {
        let now = Utc::now();
        let usage = json!({
            "billingCycleEnd": "1767225600000",
            "planUsage": {
                "totalPercentUsed": 58.4,
                "autoPercentUsed": 30.0,
                "apiPercentUsed": 28.4,
                "totalSpend": 1168,
                "limit": 2000
            },
            "spendLimitUsage": {
                "individualLimit": 5000,
                "individualRemaining": 3750,
                "limitType": "user"
            }
        });
        let plan = json!({
            "planInfo": {
                "planName": "Pro",
                "includedAmountCents": 2000
            }
        });

        let snap = build_account_snapshot("dev@example.com", "dev@example.com", None, &usage, Some(&plan), now);
        assert_eq!(snap.plan_name.as_deref(), Some("Pro"));
        assert_eq!(snap.windows.len(), 2);
        assert_eq!(snap.windows[0].kind, QuotaKind::Weekly7d);
        assert_eq!(snap.windows[0].label, "Total");
        assert!((snap.windows[0].used_percent - 58.4).abs() < 0.01);
        assert_eq!(snap.windows[0].extra_detail.as_deref(), Some("Auto 30% · API 28%"));

        assert_eq!(snap.windows[1].kind, QuotaKind::ExtraUsage);
        assert!((snap.windows[1].used_percent - 25.0).abs() < 0.01);
        assert_eq!(snap.windows[1].extra_detail.as_deref(), Some("$12.50 / $50.00"));
    }

    #[test]
    fn detects_sealed_keychain_and_sealed_cli_config_safely() {
        let auth_kc = discover_auth_from_sources(
            Some("cursor-safe-storage:v1:abc123"),
            None,
            &[],
            &[],
        );
        assert!(matches!(auth_kc, CursorAuth::Sealed));

        let cli_json = json!({ "accessToken": "cursor-safe-storage:v1:xyz" });
        assert!(matches!(parse_cli_auth_json(&cli_json), CursorAuth::Sealed));
    }
}
