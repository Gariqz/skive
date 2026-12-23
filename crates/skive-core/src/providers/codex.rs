use crate::auth_discovery::{
    find_macos_keychain_account, home_dir, nonempty_env, parse_flexible_timestamp, read_json_file,
    read_macos_keychain_secret, write_json_atomic, write_macos_keychain_secret,
};
use crate::config::AppConfig;
use crate::http::{HttpRequest, HttpResponse, DEFAULT_USER_AGENT};
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::path::PathBuf;

const KEYCHAIN_SERVICE: &str = "Codex Auth";
const OAUTH_TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
const OAUTH_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
const USER_AGENT: &str = DEFAULT_USER_AGENT;
const REFRESH_LEAD_SECS: i64 = 300;
const LAST_REFRESH_MAX_DAYS: i64 = 8;
const API_KEY_MSG: &str = "Usage not available for API key";

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::Codex
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        !matches!(discover_auth(), CodexAuth::Missing)
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let mut cred = match discover_auth() {
            CodexAuth::OAuth(c) => c,
            CodexAuth::ApiKeyOnly => {
                let snap = mgr.record_auth_failure(
                    self.id(),
                    "default",
                    "Codex",
                    API_KEY_MSG.to_string(),
                );
                return snapshot_single(self.id(), snap);
            }
            CodexAuth::Missing => {
                return RefreshManager::not_configured_snapshot(
                    self.id(),
                    "Sign in with `codex login` to track Codex quota",
                );
            }
        };

        let account_id = cred
            .account_id
            .clone()
            .or_else(|| cred.email.clone())
            .unwrap_or_else(|| "default".to_string());
        let account_label = cred
            .email
            .clone()
            .unwrap_or_else(|| "Codex".to_string());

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
                        apply_rotated_token(&mut cred, rotated, now);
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
                        let still_valid = cred.jwt_exp.map(|e| e > now).unwrap_or(false);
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

        let mut outcome = fetch_usage(&cred.access_token, cred.account_id.as_deref(), now);
        if matches!(outcome, UsageFetchOutcome::Auth(_)) && !refreshed_this_turn {
            if let Some(rt) = cred.refresh_token.clone() {
                if let Ok(rotated) = perform_token_refresh(&rt, now) {
                    apply_rotated_token(&mut cred, rotated, now);
                    outcome = fetch_usage(&cred.access_token, cred.account_id.as_deref(), now);
                }
            }
        }

        let account_snap = match outcome {
            UsageFetchOutcome::Ok { body, headers } => {
                let snap = build_account_snapshot(
                    &account_id,
                    &account_label,
                    cred.plan_hint.as_deref(),
                    &body,
                    &headers,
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
enum CredSource {
    File(PathBuf),
    Keychain { service: String, account: String },
}

#[derive(Debug, Clone)]
struct CodexCredential {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    account_id: Option<String>,
    email: Option<String>,
    plan_hint: Option<String>,
    jwt_exp: Option<DateTime<Utc>>,
    last_refresh: Option<DateTime<Utc>>,
    source: CredSource,
    nested_tokens: bool,
}

#[derive(Debug)]
enum CodexAuth {
    OAuth(CodexCredential),
    ApiKeyOnly,
    Missing,
}

#[derive(Debug)]
struct RotatedToken {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
}

#[derive(Debug)]
enum RefreshTokenError {
    Auth(String),
    Transient(String),
}

#[derive(Debug, Default, Clone)]
struct CodexHeaders {
    primary_used_percent: Option<f64>,
    primary_window_minutes: Option<u64>,
    primary_reset_at: Option<DateTime<Utc>>,
    primary_reset_after_secs: Option<i64>,
    secondary_used_percent: Option<f64>,
    secondary_window_minutes: Option<u64>,
    secondary_reset_at: Option<DateTime<Utc>>,
    secondary_reset_after_secs: Option<i64>,
    credits_balance: Option<f64>,
    plan_type: Option<String>,
}

#[derive(Debug)]
enum UsageFetchOutcome {
    Ok { body: Value, headers: CodexHeaders },
    RateLimited { retry_after: Option<i64> },
    Auth(String),
    Transient(String),
}

fn candidate_auth_files(codex_home: Option<&str>, home: Option<&PathBuf>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(dir) = codex_home.map(str::trim).filter(|s| !s.is_empty()) {
        paths.push(PathBuf::from(dir).join("auth.json"));
    }
    if let Some(h) = home {
        let xdg = h.join(".config").join("codex").join("auth.json");
        let dot = h.join(".codex").join("auth.json");
        if !paths.contains(&xdg) {
            paths.push(xdg);
        }
        if !paths.contains(&dot) {
            paths.push(dot);
        }
    }
    paths
}

fn discover_auth() -> CodexAuth {
    let codex_home = nonempty_env("CODEX_HOME");
    let home = home_dir();
    let mut saw_api_key = false;

    for path in candidate_auth_files(codex_home.as_deref(), home.as_ref()) {
        if let Some(val) = read_json_file(&path) {
            match parse_auth_value(&val, CredSource::File(path)) {
                CodexAuth::OAuth(c) => return CodexAuth::OAuth(c),
                CodexAuth::ApiKeyOnly => saw_api_key = true,
                CodexAuth::Missing => {}
            }
        }
    }

    if let Some(raw) = read_macos_keychain_secret(KEYCHAIN_SERVICE, None) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            let account = find_macos_keychain_account(KEYCHAIN_SERVICE)
                .or_else(|| nonempty_env("USER"))
                .unwrap_or_default();
            let source = CredSource::Keychain {
                service: KEYCHAIN_SERVICE.to_string(),
                account,
            };
            match parse_auth_value(&val, source) {
                CodexAuth::OAuth(c) => return CodexAuth::OAuth(c),
                CodexAuth::ApiKeyOnly => saw_api_key = true,
                CodexAuth::Missing => {}
            }
        }
    }

    if saw_api_key || nonempty_env("OPENAI_API_KEY").is_some() {
        CodexAuth::ApiKeyOnly
    } else {
        CodexAuth::Missing
    }
}

fn parse_auth_value(val: &Value, source: CredSource) -> CodexAuth {
    let Some(root) = val.as_object() else {
        return CodexAuth::Missing;
    };

    let (tokens_obj, nested_tokens) = if let Some(t) = root.get("tokens").and_then(Value::as_object)
    {
        (t, true)
    } else {
        (root, false)
    };

    let access_token = tokens_obj
        .get("access_token")
        .or_else(|| tokens_obj.get("accessToken"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(access) = access_token {
        let refresh_token = tokens_obj
            .get("refresh_token")
            .or_else(|| tokens_obj.get("refreshToken"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let id_token = tokens_obj
            .get("id_token")
            .or_else(|| tokens_obj.get("idToken"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let access_claims = decode_jwt_payload(&access);
        let id_claims = id_token.as_deref().and_then(decode_jwt_payload);

        let account_id = tokens_obj
            .get("account_id")
            .or_else(|| tokens_obj.get("accountId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| extract_claim_account_id(access_claims.as_ref()))
            .or_else(|| extract_claim_account_id(id_claims.as_ref()));

        let email = extract_claim_email(id_claims.as_ref())
            .or_else(|| extract_claim_email(access_claims.as_ref()));

        let plan_hint = extract_claim_plan(access_claims.as_ref())
            .or_else(|| extract_claim_plan(id_claims.as_ref()))
            .and_then(|p| map_codex_plan(Some(&p)));

        let jwt_exp = access_claims
            .as_ref()
            .and_then(|c| c.get("exp"))
            .and_then(parse_flexible_timestamp);

        let last_refresh = root
            .get("last_refresh")
            .or_else(|| root.get("lastRefresh"))
            .and_then(parse_flexible_timestamp);

        return CodexAuth::OAuth(CodexCredential {
            access_token: access,
            refresh_token,
            id_token,
            account_id,
            email,
            plan_hint,
            jwt_exp,
            last_refresh,
            source,
            nested_tokens,
        });
    }

    let has_api_key = root
        .get("OPENAI_API_KEY")
        .or_else(|| root.get("openai_api_key"))
        .and_then(Value::as_str)
        .map(str::trim)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let api_mode = root
        .get("auth_mode")
        .and_then(Value::as_str)
        .map(|s| s.eq_ignore_ascii_case("apikey") || s.eq_ignore_ascii_case("api_key"))
        .unwrap_or(false);

    if has_api_key || api_mode {
        CodexAuth::ApiKeyOnly
    } else {
        CodexAuth::Missing
    }
}

fn decode_jwt_payload(token: &str) -> Option<Value> {
    let payload_b64 = token.split('.').nth(1)?.trim().trim_end_matches('=');
    if payload_b64.is_empty() {
        return None;
    }
    let decoded = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    serde_json::from_slice(&decoded).ok()
}

fn extract_claim_email(claims: Option<&Value>) -> Option<String> {
    let c = claims?;
    c.get("email")
        .and_then(Value::as_str)
        .or_else(|| {
            c.get("https://api.openai.com/profile")
                .and_then(|p| p.get("email"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_claim_account_id(claims: Option<&Value>) -> Option<String> {
    let c = claims?;
    c.get("https://api.openai.com/auth")
        .and_then(|a| a.get("chatgpt_account_id"))
        .and_then(Value::as_str)
        .or_else(|| c.get("chatgpt_account_id").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_claim_plan(claims: Option<&Value>) -> Option<String> {
    let c = claims?;
    c.get("https://api.openai.com/auth")
        .and_then(|a| a.get("chatgpt_plan_type"))
        .and_then(Value::as_str)
        .or_else(|| c.get("chatgpt_plan_type").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn needs_proactive_refresh(cred: &CodexCredential, now: DateTime<Utc>) -> bool {
    if cred.refresh_token.is_none() {
        return false;
    }
    let exp_soon = cred
        .jwt_exp
        .map(|exp| exp <= now + Duration::seconds(REFRESH_LEAD_SECS))
        .unwrap_or(false);
    let stale_refresh = cred
        .last_refresh
        .map(|lr| (now - lr) > Duration::days(LAST_REFRESH_MAX_DAYS))
        .unwrap_or(false);
    exp_soon || stale_refresh
}

fn perform_token_refresh(
    refresh_token: &str,
    _now: DateTime<Utc>,
) -> Result<RotatedToken, RefreshTokenError> {
    let payload = json!({
        "client_id": OAUTH_CLIENT_ID,
        "grant_type": "refresh_token",
        "refresh_token": refresh_token,
        "scope": "openid profile email",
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
                    RefreshTokenError::Transient("Codex refresh missing access_token".into())
                })?;
            let new_refresh = body
                .get("refresh_token")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let id_token = body
                .get("id_token")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            Ok(RotatedToken {
                access_token,
                refresh_token: new_refresh,
                id_token,
            })
        }
        Ok(resp) => {
            let code = resp.status;
            let body_text = resp.text_lossy();
            if matches!(code, 400 | 401 | 403) {
                Err(RefreshTokenError::Auth(format!(
                    "Codex OAuth session expired (HTTP {code}) — run `codex login`"
                )))
            } else {
                Err(RefreshTokenError::Transient(format!(
                    "Codex token refresh HTTP {code}: {}",
                    summarize_err_text(&body_text)
                )))
            }
        }
        Err(e) => Err(RefreshTokenError::Transient(format!(
            "Codex token refresh failed: {e}"
        ))),
    }
}

fn apply_rotated_token(
    cred: &mut CodexCredential,
    rotated: RotatedToken,
    now: DateTime<Utc>,
) {
    cred.access_token = rotated.access_token;
    if let Some(rt) = rotated.refresh_token {
        cred.refresh_token = Some(rt);
    }
    if let Some(idt) = rotated.id_token {
        cred.id_token = Some(idt);
    }
    cred.last_refresh = Some(now);
    let claims = decode_jwt_payload(&cred.access_token);
    cred.jwt_exp = claims
        .as_ref()
        .and_then(|c| c.get("exp"))
        .and_then(parse_flexible_timestamp);

    match cred.source.clone() {
        CredSource::File(path) => {
            let mut doc = read_json_file(&path).unwrap_or_else(|| json!({}));
            update_auth_json_doc(&mut doc, cred, now);
            let _ = write_json_atomic(&path, &doc);
        }
        CredSource::Keychain { service, account } => {
            let mut doc = read_macos_keychain_secret(&service, None)
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .unwrap_or_else(|| json!({}));
            update_auth_json_doc(&mut doc, cred, now);
            if let Ok(serialized) = serde_json::to_string(&doc) {
                let _ = write_macos_keychain_secret(&service, &account, &serialized);
            }
        }
    }
}

fn update_auth_json_doc(doc: &mut Value, cred: &CodexCredential, now: DateTime<Utc>) {
    if !doc.is_object() {
        *doc = json!({});
    }
    doc["last_refresh"] = json!(now.to_rfc3339());
    let target = if cred.nested_tokens || doc.get("tokens").is_some() {
        if !doc.get("tokens").map(Value::is_object).unwrap_or(false) {
            doc["tokens"] = json!({});
        }
        doc.get_mut("tokens").and_then(Value::as_object_mut)
    } else {
        doc.as_object_mut()
    };

    if let Some(obj) = target {
        obj.insert("access_token".to_string(), json!(cred.access_token));
        if let Some(ref rt) = cred.refresh_token {
            obj.insert("refresh_token".to_string(), json!(rt));
        }
        if let Some(ref idt) = cred.id_token {
            obj.insert("id_token".to_string(), json!(idt));
        }
        if let Some(ref acc) = cred.account_id {
            obj.insert("account_id".to_string(), json!(acc));
        }
    }
}

fn fetch_usage(
    access_token: &str,
    account_id: Option<&str>,
    now: DateTime<Utc>,
) -> UsageFetchOutcome {
    let mut req = HttpRequest::get(USAGE_URL)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Accept", "application/json")
        .header("User-Agent", USER_AGENT);
    if let Some(acc) = account_id.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.header("ChatGPT-Account-Id", acc);
    }

    match req.send() {
        Ok(resp) if (200..300).contains(&resp.status) => {
            let headers = extract_codex_headers(&resp);
            match resp.json::<Value>() {
                Ok(body) => UsageFetchOutcome::Ok { body, headers },
                Err(e) => UsageFetchOutcome::Transient(format!("invalid Codex usage JSON: {e}")),
            }
        }
        Ok(resp) if resp.status == 429 => {
            let retry_after = parse_retry_after(resp.header("retry-after"), now);
            UsageFetchOutcome::RateLimited { retry_after }
        }
        Ok(resp) if matches!(resp.status, 401 | 403) => UsageFetchOutcome::Auth(format!(
            "Codex session unauthorized (HTTP {}) — run `codex login`",
            resp.status
        )),
        Ok(resp) => {
            let code = resp.status;
            let body = resp.text_lossy();
            UsageFetchOutcome::Transient(format!(
                "Codex API HTTP {code}: {}",
                summarize_err_text(&body)
            ))
        }
        Err(e) => UsageFetchOutcome::Transient(format!("Codex API unreachable: {e}")),
    }
}

fn extract_codex_headers(resp: &HttpResponse) -> CodexHeaders {
    let parse_f64 = |name: &str| {
        resp.header(name)
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    let parse_u64 = |name: &str| resp.header(name).and_then(|s| s.trim().parse::<u64>().ok());
    let parse_i64 = |name: &str| resp.header(name).and_then(|s| s.trim().parse::<i64>().ok());
    let parse_ts = |name: &str| {
        resp.header(name)
            .map(|s| json!(s))
            .and_then(|v| parse_flexible_timestamp(&v))
    };

    CodexHeaders {
        primary_used_percent: parse_f64("x-codex-primary-used-percent"),
        primary_window_minutes: parse_u64("x-codex-primary-window-minutes"),
        primary_reset_at: parse_ts("x-codex-primary-reset-at"),
        primary_reset_after_secs: parse_i64("x-codex-primary-reset-after-seconds"),
        secondary_used_percent: parse_f64("x-codex-secondary-used-percent"),
        secondary_window_minutes: parse_u64("x-codex-secondary-window-minutes"),
        secondary_reset_at: parse_ts("x-codex-secondary-reset-at"),
        secondary_reset_after_secs: parse_i64("x-codex-secondary-reset-after-seconds"),
        credits_balance: parse_f64("x-codex-credits-balance"),
        plan_type: resp
            .header("x-codex-plan-type")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

fn classify_standard_window(limit_window_secs: Option<u64>, is_secondary: bool) -> QuotaKind {
    match limit_window_secs {
        Some(18000) => QuotaKind::Session5h,
        Some(604800) => QuotaKind::Weekly7d,
        Some(s) if s <= 24 * 3600 => QuotaKind::Session5h,
        Some(_) => QuotaKind::Weekly7d,
        None => {
            if is_secondary {
                QuotaKind::Weekly7d
            } else {
                QuotaKind::Session5h
            }
        }
    }
}

fn classify_spark_window(limit_window_secs: Option<u64>, is_secondary: bool) -> QuotaKind {
    match limit_window_secs {
        Some(18000) => QuotaKind::Spark5h,
        Some(604800) => QuotaKind::SparkWeekly,
        Some(s) if s <= 24 * 3600 => QuotaKind::Spark5h,
        Some(_) => QuotaKind::SparkWeekly,
        None => {
            if is_secondary {
                QuotaKind::SparkWeekly
            } else {
                QuotaKind::Spark5h
            }
        }
    }
}

fn parse_rate_limit_window(
    val: Option<&Value>,
    now: DateTime<Utc>,
    is_secondary: bool,
    spark: bool,
) -> Option<QuotaWindow> {
    let obj = val?.as_object()?;
    let used = obj.get("used_percent").and_then(parse_json_f64)?;
    if !used.is_finite() {
        return None;
    }
    let window_secs = obj.get("limit_window_seconds").and_then(Value::as_u64);
    let resets_at = obj
        .get("reset_at")
        .and_then(parse_flexible_timestamp)
        .or_else(|| {
            obj.get("reset_after_seconds")
                .and_then(Value::as_i64)
                .filter(|&s| s > 0)
                .map(|s| now + Duration::seconds(s))
        });

    let kind = if spark {
        classify_spark_window(window_secs, is_secondary)
    } else {
        classify_standard_window(window_secs, is_secondary)
    };
    Some(QuotaWindow::new(kind, used, resets_at))
}

fn header_fallback_window(
    used_pct: Option<f64>,
    window_mins: Option<u64>,
    reset_at: Option<DateTime<Utc>>,
    reset_after_secs: Option<i64>,
    now: DateTime<Utc>,
    is_secondary: bool,
) -> Option<QuotaWindow> {
    let used = used_pct?;
    if !used.is_finite() {
        return None;
    }
    let secs = window_mins.map(|m| m.saturating_mul(60));
    let kind = classify_standard_window(secs, is_secondary);
    let resets = reset_at.or_else(|| {
        reset_after_secs
            .filter(|&s| s > 0)
            .map(|s| now + Duration::seconds(s))
    });
    Some(QuotaWindow::new(kind, used, resets))
}

fn build_account_snapshot(
    account_id: &str,
    account_label: &str,
    plan_hint: Option<&str>,
    body: &Value,
    headers: &CodexHeaders,
    now: DateTime<Utc>,
) -> AccountSnapshot {
    let mut windows = Vec::new();
    let rl = body.get("rate_limit");

    let primary = parse_rate_limit_window(
        rl.and_then(|r| r.get("primary_window")),
        now,
        false,
        false,
    )
    .or_else(|| {
        header_fallback_window(
            headers.primary_used_percent,
            headers.primary_window_minutes,
            headers.primary_reset_at,
            headers.primary_reset_after_secs,
            now,
            false,
        )
    });
    if let Some(w) = primary {
        windows.push(w);
    }

    let secondary = parse_rate_limit_window(
        rl.and_then(|r| r.get("secondary_window")),
        now,
        true,
        false,
    )
    .or_else(|| {
        header_fallback_window(
            headers.secondary_used_percent,
            headers.secondary_window_minutes,
            headers.secondary_reset_at,
            headers.secondary_reset_after_secs,
            now,
            true,
        )
    });
    if let Some(w) = secondary {
        windows.push(w);
    }

    parse_spark_windows(body.get("additional_rate_limits"), now, &mut windows);

    if let Some(w) = parse_credits_window(body.get("credits"), headers.credits_balance) {
        windows.push(w);
    }

    let plan_name = map_codex_plan(
        body.get("plan_type")
            .and_then(Value::as_str)
            .or(headers.plan_type.as_deref()),
    )
    .or_else(|| plan_hint.map(str::to_string));

    let label = body
        .get("email")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(account_label)
        .to_string();

    AccountSnapshot {
        account_id: account_id.to_string(),
        account_label: label,
        plan_name,
        windows,
        fetched_at: Some(now),
        freshness: FreshnessState::Current,
    }
}

fn parse_spark_windows(
    additional: Option<&Value>,
    now: DateTime<Utc>,
    windows: &mut Vec<QuotaWindow>,
) {
    let Some(val) = additional else {
        return;
    };

    let mut spark_entries: Vec<&Value> = Vec::new();
    if let Some(arr) = val.as_array() {
        for item in arr {
            let is_spark = ["limit_name", "metered_feature", "name", "feature", "id"]
                .iter()
                .filter_map(|k| item.get(*k).and_then(Value::as_str))
                .any(|s| s.to_ascii_lowercase().contains("spark"));
            if is_spark {
                spark_entries.push(item);
            }
        }
    } else if let Some(map) = val.as_object() {
        for (k, v) in map {
            if k.to_ascii_lowercase().contains("spark") {
                spark_entries.push(v);
            }
        }
    }

    for entry in spark_entries {
        let rl = entry.get("rate_limit").unwrap_or(entry);
        if let Some(w) = parse_rate_limit_window(rl.get("primary_window"), now, false, true) {
            windows.push(w);
        }
        if let Some(w) = parse_rate_limit_window(rl.get("secondary_window"), now, true, true) {
            windows.push(w);
        }
    }
}

fn parse_credits_window(credits: Option<&Value>, header_balance: Option<f64>) -> Option<QuotaWindow> {
    if let Some(obj) = credits.and_then(Value::as_object) {
        let unlimited = obj
            .get("unlimited")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if unlimited {
            return Some(QuotaWindow::new(QuotaKind::Credits, 0.0, None).with_detail("Unlimited"));
        }
        let has_credits = obj.get("has_credits").and_then(Value::as_bool);
        let balance = obj.get("balance").and_then(parse_json_f64).or(header_balance);
        if let Some(bal) = balance {
            if bal.is_finite() && (has_credits != Some(false) || bal > 0.0) {
                let used_pct = if bal > 0.0 { 0.0 } else { 100.0 };
                return Some(
                    QuotaWindow::new(QuotaKind::Credits, used_pct, None)
                        .with_detail(format!("${bal:.2} left")),
                );
            }
        }
        return None;
    }

    let bal = header_balance.filter(|b| b.is_finite())?;
    let used_pct = if bal > 0.0 { 0.0 } else { 100.0 };
    Some(QuotaWindow::new(QuotaKind::Credits, used_pct, None).with_detail(format!("${bal:.2} left")))
}

fn map_codex_plan(raw: Option<&str>) -> Option<String> {
    let raw_trimmed = raw?.trim();
    if raw_trimmed.is_empty() {
        return None;
    }
    let norm = raw_trimmed.to_ascii_lowercase().replace('-', "_");
    let mapped = match norm.as_str() {
        "prolite" | "pro_lite" => "Pro 100",
        "pro" => "Pro 200",
        "promax" | "pro_max" => "Pro 500",
        "self_serve_business_prolite" => "Business Premium",
        "plus" => "Plus",
        "team" => "Team",
        "enterprise" => "Enterprise",
        "free" => "Free",
        _ => return Some(raw_trimmed.to_string()),
    };
    Some(mapped.to_string())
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

    fn make_test_jwt(payload: &Value) -> String {
        let hdr = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
        let body = URL_SAFE_NO_PAD.encode(payload.to_string().as_bytes());
        format!("{hdr}.{body}.sig")
    }

    #[test]
    fn api_key_only_is_detected_as_api_key_auth_required() {
        let auth = json!({
            "OPENAI_API_KEY": "test-openai-api-key",
            "tokens": null
        });
        assert!(matches!(
            parse_auth_value(
                &auth,
                CredSource::Keychain {
                    service: KEYCHAIN_SERVICE.into(),
                    account: "test".into(),
                },
            ),
            CodexAuth::ApiKeyOnly
        ));
    }

    #[test]
    fn detects_proactive_refresh_from_jwt_exp_or_last_refresh() {
        let now = Utc::now();
        let soon_jwt = make_test_jwt(&json!({
            "exp": (now + Duration::seconds(120)).timestamp(),
            "email": "dev@example.com"
        }));
        let fresh_jwt = make_test_jwt(&json!({
            "exp": (now + Duration::hours(6)).timestamp(),
            "email": "dev@example.com"
        }));

        let val_exp_soon = json!({
            "tokens": {
                "access_token": soon_jwt,
                "refresh_token": "rt-test-1",
                "account_id": "acct-1"
            },
            "last_refresh": now.to_rfc3339()
        });
        let cred_soon = match parse_auth_value(
            &val_exp_soon,
            CredSource::Keychain {
                service: KEYCHAIN_SERVICE.into(),
                account: "test".into(),
            },
        ) {
            CodexAuth::OAuth(c) => c,
            _ => panic!("expected OAuth"),
        };
        assert!(needs_proactive_refresh(&cred_soon, now));
        assert_eq!(cred_soon.email.as_deref(), Some("dev@example.com"));

        let val_stale_refresh = json!({
            "tokens": {
                "access_token": fresh_jwt,
                "refresh_token": "rt-test-2"
            },
            "last_refresh": (now - Duration::days(9)).to_rfc3339()
        });
        let cred_stale = match parse_auth_value(
            &val_stale_refresh,
            CredSource::Keychain {
                service: KEYCHAIN_SERVICE.into(),
                account: "test".into(),
            },
        ) {
            CodexAuth::OAuth(c) => c,
            _ => panic!("expected OAuth"),
        };
        assert!(needs_proactive_refresh(&cred_stale, now));
    }

    #[test]
    fn parses_wham_usage_windows_spark_credits_and_plan_names() {
        let now = Utc::now();
        let body = json!({
            "plan_type": "promax",
            "rate_limit": {
                "primary_window": {
                    "used_percent": 31.0,
                    "limit_window_seconds": 18000,
                    "reset_after_seconds": 7200
                },
                "secondary_window": {
                    "used_percent": 64.5,
                    "limit_window_seconds": 604800,
                    "reset_at": (now + Duration::days(3)).timestamp()
                }
            },
            "additional_rate_limits": [
                {
                    "limit_name": "GPT-5.3-Codex-Spark",
                    "metered_feature": "codex_spark",
                    "rate_limit": {
                        "primary_window": {
                            "used_percent": 12.0,
                            "limit_window_seconds": 18000,
                            "reset_after_seconds": 3600
                        },
                        "secondary_window": {
                            "used_percent": 40.0,
                            "limit_window_seconds": 604800,
                            "reset_after_seconds": 86400
                        }
                    }
                }
            ],
            "credits": {
                "has_credits": true,
                "unlimited": false,
                "balance": "18.75"
            }
        });

        let snap = build_account_snapshot(
            "acct-1",
            "Codex",
            None,
            &body,
            &CodexHeaders::default(),
            now,
        );
        assert_eq!(snap.plan_name.as_deref(), Some("Pro 500"));
        assert_eq!(snap.windows.len(), 5);
        assert_eq!(snap.windows[0].kind, QuotaKind::Session5h);
        assert_eq!(snap.windows[0].used_percent, 31.0);
        assert_eq!(snap.windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(snap.windows[2].kind, QuotaKind::Spark5h);
        assert_eq!(snap.windows[3].kind, QuotaKind::SparkWeekly);
        assert_eq!(snap.windows[4].kind, QuotaKind::Credits);
        assert_eq!(snap.windows[4].extra_detail.as_deref(), Some("$18.75 left"));

        assert_eq!(map_codex_plan(Some("prolite")).as_deref(), Some("Pro 100"));
        assert_eq!(map_codex_plan(Some("pro")).as_deref(), Some("Pro 200"));
        assert_eq!(
            map_codex_plan(Some("self_serve_business_prolite")).as_deref(),
            Some("Business Premium")
        );
    }

    #[test]
    fn falls_back_to_response_headers_when_json_rate_limit_absent() {
        let now = Utc::now();
        let headers = CodexHeaders {
            primary_used_percent: Some(18.0),
            primary_window_minutes: Some(300),
            primary_reset_after_secs: Some(3600),
            secondary_used_percent: Some(55.0),
            secondary_window_minutes: Some(10080),
            secondary_reset_after_secs: Some(86400),
            credits_balance: Some(9.5),
            plan_type: Some("prolite".to_string()),
            ..CodexHeaders::default()
        };

        let snap = build_account_snapshot("acct-h", "Codex", None, &json!({}), &headers, now);
        assert_eq!(snap.plan_name.as_deref(), Some("Pro 100"));
        assert_eq!(snap.windows.len(), 3);
        assert_eq!(snap.windows[0].kind, QuotaKind::Session5h);
        assert_eq!(snap.windows[0].used_percent, 18.0);
        assert_eq!(snap.windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(snap.windows[1].used_percent, 55.0);
        assert_eq!(snap.windows[2].kind, QuotaKind::Credits);
        assert_eq!(snap.windows[2].extra_detail.as_deref(), Some("$9.50 left"));
    }

    #[test]
    fn persists_rotated_codex_tokens_to_auth_json() {
        let tmp = std::env::temp_dir().join("skive_codex_auth_rotate_test.json");
        let _ = fs::remove_file(&tmp);

        let now = Utc::now();
        let old_jwt = make_test_jwt(&json!({ "exp": (now - Duration::minutes(1)).timestamp() }));
        let new_jwt = make_test_jwt(&json!({ "exp": (now + Duration::hours(2)).timestamp() }));

        let initial = json!({
            "OPENAI_API_KEY": null,
            "tokens": {
                "access_token": old_jwt,
                "refresh_token": "old-codex-rt",
                "account_id": "acct-99"
            },
            "last_refresh": (now - Duration::days(10)).to_rfc3339()
        });
        write_json_atomic(&tmp, &initial).unwrap();

        let loaded = read_json_file(&tmp).unwrap();
        let mut cred = match parse_auth_value(&loaded, CredSource::File(tmp.clone())) {
            CodexAuth::OAuth(c) => c,
            _ => panic!("expected OAuth"),
        };

        apply_rotated_token(
            &mut cred,
            RotatedToken {
                access_token: new_jwt.clone(),
                refresh_token: Some("new-codex-rt".to_string()),
                id_token: None,
            },
            now,
        );

        let saved = read_json_file(&tmp).unwrap();
        assert_eq!(saved["tokens"]["access_token"], new_jwt);
        assert_eq!(saved["tokens"]["refresh_token"], "new-codex-rt");
        assert_eq!(saved["tokens"]["account_id"], "acct-99");

        let _ = fs::remove_file(&tmp);
    }
}
