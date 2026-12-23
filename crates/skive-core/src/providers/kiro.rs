use crate::auth_discovery::{
    home_dir, nonempty_env, parse_flexible_timestamp, read_json_file, write_json_atomic,
};
use crate::config::AppConfig;
use crate::http::{build_url_with_params, HttpRequest, DEFAULT_USER_AGENT};
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const DEFAULT_REGION: &str = "us-east-1";
const USER_AGENT: &str = DEFAULT_USER_AGENT;
const REFRESH_LEAD_SECS: i64 = 300;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::Kiro
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_credential().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(mut cred) = discover_credential() else {
            return RefreshManager::not_configured_snapshot(
                self.id(),
                "Sign in to Kiro or set `KIRO_API_KEY` to track Kiro credits",
            );
        };

        let account_id = cred
            .profile_arn
            .clone()
            .unwrap_or_else(|| "default".to_string());
        let account_label = "Kiro".to_string();

        if let Some(until) = mgr.is_in_cooldown(self.id(), &account_id, now) {
            return snapshot_single(
                self.id(),
                cooldown_snapshot(mgr, self.id(), &account_id, &account_label, until),
            );
        }

        let mut refreshed_this_turn = false;
        if needs_proactive_refresh(&cred, now) {
            if let Some(rt) = cred.refresh_token.clone() {
                if let Some(client_reg) = resolve_client_registration(&cred) {
                    match perform_oidc_refresh(&cred.region, &client_reg, &rt, now) {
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
        }

        let mut outcome = fetch_usage(
            &cred.region,
            &cred.access_token,
            cred.profile_arn.as_deref(),
            now,
        );
        if matches!(outcome, UsageFetchOutcome::Auth(_)) && !refreshed_this_turn {
            if let Some(rt) = cred.refresh_token.clone() {
                if let Some(client_reg) = resolve_client_registration(&cred) {
                    if let Ok(rotated) = perform_oidc_refresh(&cred.region, &client_reg, &rt, now) {
                        apply_rotated_token(&mut cred, rotated);
                        outcome = fetch_usage(
                            &cred.region,
                            &cred.access_token,
                            cred.profile_arn.as_deref(),
                            now,
                        );
                    }
                }
            }
        }

        let account_snap = match outcome {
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
enum CredSource {
    CacheFile(PathBuf),
    ApiKeyEnv,
}

#[derive(Debug, Clone)]
struct KiroCredential {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    region: String,
    client_id_hash: Option<String>,
    inline_client_id: Option<String>,
    inline_client_secret: Option<String>,
    profile_arn: Option<String>,
    source: CredSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClientRegistration {
    client_id: String,
    client_secret: String,
}

#[derive(Debug)]
struct RotatedToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<DateTime<Utc>>,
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
    Auth(String),
    Transient(String),
}

/// Validates AWS region strictly matching `^[a-z]{2}(-[a-z]+)+-\d+$`, falling back to `us-east-1`.
fn validate_aws_region(raw: Option<&str>) -> String {
    let Some(candidate) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return DEFAULT_REGION.to_string();
    };
    if is_valid_aws_region(candidate) {
        candidate.to_string()
    } else {
        DEFAULT_REGION.to_string()
    }
}

fn is_valid_aws_region(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() < 3 {
        return false;
    }
    let first = parts[0];
    if first.len() != 2 || !first.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    let last = parts[parts.len() - 1];
    if last.is_empty() || !last.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    parts[1..parts.len() - 1]
        .iter()
        .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_lowercase()))
}

fn sso_cache_dir(home: Option<&PathBuf>) -> Option<PathBuf> {
    home.map(|h| h.join(".aws").join("sso").join("cache"))
}

fn candidate_token_files(home: Option<&PathBuf>) -> Vec<PathBuf> {
    let Some(dir) = sso_cache_dir(home) else {
        return Vec::new();
    };
    vec![
        dir.join("kiro-auth-token.json"),
        dir.join("kiro-auth-token-cli.json"),
    ]
}

fn discover_credential() -> Option<KiroCredential> {
    let home = home_dir();
    for path in candidate_token_files(home.as_ref()) {
        if let Some(val) = read_json_file(&path) {
            if let Some(cred) = parse_kiro_token_value(&val, CredSource::CacheFile(path)) {
                return Some(cred);
            }
        }
    }

    if let Some(api_key) = nonempty_env("KIRO_API_KEY") {
        let region = validate_aws_region(
            nonempty_env("KIRO_REGION")
                .or_else(|| nonempty_env("AWS_REGION"))
                .as_deref(),
        );
        return Some(KiroCredential {
            access_token: api_key,
            refresh_token: None,
            expires_at: None,
            region,
            client_id_hash: None,
            inline_client_id: None,
            inline_client_secret: None,
            profile_arn: None,
            source: CredSource::ApiKeyEnv,
        });
    }

    None
}

fn parse_kiro_token_value(val: &Value, source: CredSource) -> Option<KiroCredential> {
    let obj = val.as_object()?;
    let access_token = obj
        .get("accessToken")
        .or_else(|| obj.get("access_token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();

    let refresh_token = obj
        .get("refreshToken")
        .or_else(|| obj.get("refresh_token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let expires_at = obj
        .get("expiresAt")
        .or_else(|| obj.get("expires_at"))
        .and_then(parse_flexible_timestamp);

    let region = validate_aws_region(obj.get("region").and_then(Value::as_str));

    let client_id_hash = obj
        .get("clientIdHash")
        .or_else(|| obj.get("client_id_hash"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_safe_cache_hash(s))
        .map(str::to_string);

    let inline_client_id = obj
        .get("clientId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let inline_client_secret = obj
        .get("clientSecret")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let profile_arn = obj
        .get("profileArn")
        .or_else(|| obj.get("profile_arn"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Some(KiroCredential {
        access_token,
        refresh_token,
        expires_at,
        region,
        client_id_hash,
        inline_client_id,
        inline_client_secret,
        profile_arn,
        source,
    })
}

fn is_safe_cache_hash(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn resolve_client_registration(cred: &KiroCredential) -> Option<ClientRegistration> {
    if let (Some(id), Some(secret)) = (&cred.inline_client_id, &cred.inline_client_secret) {
        return Some(ClientRegistration {
            client_id: id.clone(),
            client_secret: secret.clone(),
        });
    }

    let hash = cred.client_id_hash.as_deref()?;
    let cache_dir = match &cred.source {
        CredSource::CacheFile(path) => path.parent().map(Path::to_path_buf),
        CredSource::ApiKeyEnv => sso_cache_dir(home_dir().as_ref()),
    }?;
    load_client_registration_from_dir(&cache_dir, hash)
}

fn load_client_registration_from_dir(cache_dir: &Path, hash: &str) -> Option<ClientRegistration> {
    if !is_safe_cache_hash(hash) {
        return None;
    }
    let reg_path = cache_dir.join(format!("{hash}.json"));
    let val = read_json_file(&reg_path)?;
    let client_id = val
        .get("clientId")
        .or_else(|| val.get("client_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let client_secret = val
        .get("clientSecret")
        .or_else(|| val.get("client_secret"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();

    Some(ClientRegistration {
        client_id,
        client_secret,
    })
}

fn needs_proactive_refresh(cred: &KiroCredential, now: DateTime<Utc>) -> bool {
    if cred.refresh_token.is_none() {
        return false;
    }
    cred.expires_at
        .map(|exp| exp <= now + Duration::seconds(REFRESH_LEAD_SECS))
        .unwrap_or(false)
}

fn perform_oidc_refresh(
    region: &str,
    client_reg: &ClientRegistration,
    refresh_token: &str,
    now: DateTime<Utc>,
) -> Result<RotatedToken, RefreshTokenError> {
    let safe_region = validate_aws_region(Some(region));
    let url = format!("https://oidc.{safe_region}.amazonaws.com/token");
    let payload = json!({
        "clientId": client_reg.client_id,
        "clientSecret": client_reg.client_secret,
        "grantType": "refresh_token",
        "refreshToken": refresh_token,
    });

    let req = HttpRequest::post(url)
        .header("Accept", "application/json")
        .header("User-Agent", USER_AGENT)
        .json_body(&payload)
        .map_err(RefreshTokenError::Transient)?;

    match req.send() {
        Ok(resp) if (200..300).contains(&resp.status) => {
            let body: Value = resp.json().map_err(|e| {
                RefreshTokenError::Transient(format!("parse Kiro OIDC response: {e}"))
            })?;
            let access_token = body
                .get("accessToken")
                .or_else(|| body.get("access_token"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .ok_or_else(|| {
                    RefreshTokenError::Transient("Kiro OIDC response missing accessToken".into())
                })?;

            let new_refresh = body
                .get("refreshToken")
                .or_else(|| body.get("refresh_token"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let expires_at = body
                .get("expiresIn")
                .or_else(|| body.get("expires_in"))
                .and_then(Value::as_i64)
                .filter(|&s| s > 0)
                .map(|s| now + Duration::seconds(s))
                .or_else(|| {
                    body.get("expiresAt")
                        .or_else(|| body.get("expires_at"))
                        .and_then(parse_flexible_timestamp)
                });

            Ok(RotatedToken {
                access_token,
                refresh_token: new_refresh,
                expires_at,
            })
        }
        Ok(resp) => {
            let code = resp.status;
            let body_text = resp.text_lossy();
            if matches!(code, 400 | 401 | 403) {
                Err(RefreshTokenError::Auth(format!(
                    "Kiro SSO session expired (HTTP {code}) — sign in again in Kiro"
                )))
            } else {
                Err(RefreshTokenError::Transient(format!(
                    "Kiro OIDC refresh HTTP {code}: {}",
                    summarize_err_text(&body_text)
                )))
            }
        }
        Err(e) => Err(RefreshTokenError::Transient(format!(
            "Kiro OIDC refresh failed: {e}"
        ))),
    }
}

fn apply_rotated_token(cred: &mut KiroCredential, rotated: RotatedToken) {
    cred.access_token = rotated.access_token;
    if let Some(rt) = rotated.refresh_token {
        cred.refresh_token = Some(rt);
    }
    if rotated.expires_at.is_some() {
        cred.expires_at = rotated.expires_at;
    }

    if let CredSource::CacheFile(ref path) = cred.source {
        let mut doc = read_json_file(path).unwrap_or_else(|| json!({}));
        if !doc.is_object() {
            doc = json!({});
        }
        doc["accessToken"] = json!(cred.access_token);
        if let Some(ref rt) = cred.refresh_token {
            doc["refreshToken"] = json!(rt);
        }
        if let Some(exp) = cred.expires_at {
            doc["expiresAt"] = json!(exp.to_rfc3339());
        }
        let _ = write_json_atomic(path, &doc);
    }
}

fn build_usage_url(region: &str, profile_arn: Option<&str>) -> String {
    let safe_region = validate_aws_region(Some(region));
    let base = format!("https://q.{safe_region}.amazonaws.com/getUsageLimits");
    let mut params = vec![("origin", "AI_EDITOR"), ("resourceType", "AGENTIC_REQUEST")];
    if let Some(arn) = profile_arn.map(str::trim).filter(|s| !s.is_empty()) {
        params.push(("profileArn", arn));
    }
    build_url_with_params(&base, &params)
}

fn fetch_usage(
    region: &str,
    access_token: &str,
    profile_arn: Option<&str>,
    now: DateTime<Utc>,
) -> UsageFetchOutcome {
    let url = build_usage_url(region, profile_arn);

    match HttpRequest::get(url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Accept", "application/json")
        .header("User-Agent", USER_AGENT)
        .send()
    {
        Ok(resp) if (200..300).contains(&resp.status) => match resp.json::<Value>() {
            Ok(v) => UsageFetchOutcome::Ok(v),
            Err(e) => UsageFetchOutcome::Transient(format!("invalid Kiro usage JSON: {e}")),
        },
        Ok(resp) if resp.status == 429 => {
            let retry_after = parse_retry_after(resp.header("retry-after"), now);
            UsageFetchOutcome::RateLimited { retry_after }
        }
        Ok(resp) if matches!(resp.status, 401 | 403) => UsageFetchOutcome::Auth(format!(
            "Kiro session unauthorized (HTTP {}) — sign in again in Kiro",
            resp.status
        )),
        Ok(resp) => {
            let code = resp.status;
            let body = resp.text_lossy();
            UsageFetchOutcome::Transient(format!(
                "Kiro API HTTP {code}: {}",
                summarize_err_text(&body)
            ))
        }
        Err(e) => UsageFetchOutcome::Transient(format!("Kiro API unreachable: {e}")),
    }
}

fn build_account_snapshot(
    account_id: &str,
    account_label: &str,
    body: &Value,
    now: DateTime<Utc>,
) -> AccountSnapshot {
    let mut windows = Vec::new();
    let root_reset = body
        .get("nextDateReset")
        .and_then(parse_flexible_timestamp)
        .or_else(|| {
            body.get("daysUntilReset")
                .and_then(Value::as_i64)
                .filter(|&d| d >= 0)
                .map(|d| now + Duration::days(d))
        });

    if let Some(list) = body.get("usageBreakdownList").and_then(Value::as_array) {
        if let Some(credit_entry) = list.iter().find(|item| {
            item.get("resourceType")
                .and_then(Value::as_str)
                .map(|r| r.eq_ignore_ascii_case("CREDIT"))
                .unwrap_or(false)
        }) {
            if let Some(w) = parse_credit_breakdown(credit_entry, root_reset) {
                windows.push(w);
            }
            if let Some(trial) = credit_entry.get("freeTrialInfo") {
                if let Some(w) = parse_free_trial(trial, now) {
                    windows.push(w);
                }
            }
        }
    }

    if windows.iter().all(|w| w.kind != QuotaKind::ExtraUsage) {
        if let Some(trial) = body.get("freeTrialInfo") {
            if let Some(w) = parse_free_trial(trial, now) {
                windows.push(w);
            }
        }
    }

    let plan_name = extract_kiro_plan(body.get("subscriptionInfo"));
    let user_email = body
        .get("userInfo")
        .and_then(|u| u.get("email"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let final_id = user_email.unwrap_or(account_id).to_string();
    let final_label = user_email.unwrap_or(account_label).to_string();

    AccountSnapshot {
        account_id: final_id,
        account_label: final_label,
        plan_name,
        windows,
        fetched_at: Some(now),
        freshness: FreshnessState::Current,
    }
}

fn parse_credit_breakdown(
    entry: &Value,
    root_reset: Option<DateTime<Utc>>,
) -> Option<QuotaWindow> {
    let obj = entry.as_object()?;
    let used = obj
        .get("currentUsageWithPrecision")
        .or_else(|| obj.get("currentUsage"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let limit = obj
        .get("usageLimitWithPrecision")
        .or_else(|| obj.get("usageLimit"))
        .and_then(Value::as_f64)?;

    if !used.is_finite() || !limit.is_finite() {
        return None;
    }

    let used_pct = if limit > 0.0 {
        (used / limit) * 100.0
    } else {
        0.0
    };
    let resets_at = obj
        .get("nextDateReset")
        .and_then(parse_flexible_timestamp)
        .or(root_reset);

    let mut detail = format!("{} / {} credits", format_num(used), format_num(limit));
    if let Some(overage) = obj
        .get("overageCharges")
        .and_then(Value::as_f64)
        .filter(|&o| o.is_finite() && o > 0.0)
    {
        detail.push_str(&format!(" · ${overage:.2} overage"));
    }

    Some(QuotaWindow::new(QuotaKind::Credits, used_pct, resets_at).with_detail(detail))
}

fn parse_free_trial(trial: &Value, now: DateTime<Utc>) -> Option<QuotaWindow> {
    let obj = trial.as_object()?;
    let expiry = obj.get("freeTrialExpiry").and_then(parse_flexible_timestamp);

    let active = match obj.get("freeTrialStatus").and_then(Value::as_str) {
        Some(status) => status.trim().eq_ignore_ascii_case("ACTIVE"),
        None => expiry.map(|e| e > now).unwrap_or(false),
    };
    if !active {
        return None;
    }

    let used = obj
        .get("currentUsageWithPrecision")
        .or_else(|| obj.get("currentUsage"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let limit = obj
        .get("usageLimitWithPrecision")
        .or_else(|| obj.get("usageLimit"))
        .and_then(Value::as_f64)?;

    if !used.is_finite() || !limit.is_finite() || limit <= 0.0 {
        return None;
    }

    let used_pct = (used / limit) * 100.0;
    let detail = format!("{} / {} credits", format_num(used), format_num(limit));

    Some(
        QuotaWindow::new(QuotaKind::ExtraUsage, used_pct, expiry)
            .with_label("Free Trial")
            .with_detail(detail),
    )
}

fn extract_kiro_plan(sub_info: Option<&Value>) -> Option<String> {
    let obj = sub_info?.as_object()?;
    if let Some(title) = obj
        .get("subscriptionTitle")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let stripped = title
            .strip_prefix("Kiro ")
            .or_else(|| title.strip_prefix("kiro "))
            .unwrap_or(title)
            .trim();
        if !stripped.is_empty() {
            return Some(stripped.to_string());
        }
    }

    obj.get("type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn format_num(n: f64) -> String {
    if n.fract().abs() < 0.05 {
        format!("{n:.0}")
    } else {
        format!("{n:.1}")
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

    #[test]
    fn validates_aws_region_strictly_with_us_east_1_fallback() {
        assert!(is_valid_aws_region("us-east-1"));
        assert!(is_valid_aws_region("ap-southeast-2"));
        assert!(is_valid_aws_region("us-gov-west-1"));
        assert_eq!(validate_aws_region(Some("eu-central-1")), "eu-central-1");

        assert!(!is_valid_aws_region("us-east"));
        assert!(!is_valid_aws_region("u1-east-1"));
        assert!(!is_valid_aws_region("US-EAST-1"));
        assert!(!is_valid_aws_region("us--east-1"));
        assert!(!is_valid_aws_region("us-east-1a"));
        assert!(!is_valid_aws_region("us-east-1.evil.example"));
        assert_eq!(
            validate_aws_region(Some("us-east-1/evil")),
            "us-east-1"
        );
        assert_eq!(validate_aws_region(None), "us-east-1");
    }

    #[test]
    fn parses_kiro_usage_credits_active_free_trial_and_plan_title() {
        let now = Utc::now();
        let body = json!({
            "daysUntilReset": 10,
            "nextDateReset": 1_767_225_600.0,
            "userInfo": {
                "email": "builder@example.com",
                "userId": "u-123"
            },
            "subscriptionInfo": {
                "subscriptionTitle": "Kiro Pro+",
                "type": "Q_DEVELOPER_STANDALONE_PRO_PLUS"
            },
            "usageBreakdownList": [
                {
                    "resourceType": "CREDIT",
                    "currentUsageWithPrecision": 125.5,
                    "usageLimitWithPrecision": 500.0,
                    "nextDateReset": 1_767_225_600.0,
                    "overageCharges": 2.5,
                    "freeTrialInfo": {
                        "freeTrialStatus": "ACTIVE",
                        "freeTrialExpiry": (now + Duration::days(7)).timestamp(),
                        "currentUsageWithPrecision": 50.0,
                        "usageLimitWithPrecision": 200.0
                    }
                }
            ]
        });

        let snap = build_account_snapshot("default", "Kiro", &body, now);
        assert_eq!(snap.account_id, "builder@example.com");
        assert_eq!(snap.plan_name.as_deref(), Some("Pro+"));
        assert_eq!(snap.windows.len(), 2);

        assert_eq!(snap.windows[0].kind, QuotaKind::Credits);
        assert!((snap.windows[0].used_percent - 25.1).abs() < 0.05);
        assert_eq!(
            snap.windows[0].extra_detail.as_deref(),
            Some("125.5 / 500 credits · $2.50 overage")
        );

        assert_eq!(snap.windows[1].kind, QuotaKind::ExtraUsage);
        assert_eq!(snap.windows[1].label, "Free Trial");
        assert!((snap.windows[1].used_percent - 25.0).abs() < 0.05);
    }

    #[test]
    fn skips_inactive_free_trial_and_strips_kiro_prefix_only() {
        let now = Utc::now();
        let body = json!({
            "subscriptionInfo": { "subscriptionTitle": "Kiro Free" },
            "usageBreakdownList": [
                {
                    "resourceType": "CREDIT",
                    "currentUsage": 10.0,
                    "usageLimit": 50.0,
                    "freeTrialInfo": {
                        "freeTrialStatus": "EXPIRED",
                        "currentUsage": 50.0,
                        "usageLimit": 50.0
                    }
                }
            ]
        });

        let snap = build_account_snapshot("default", "Kiro", &body, now);
        assert_eq!(snap.plan_name.as_deref(), Some("Free"));
        assert_eq!(snap.windows.len(), 1);
        assert_eq!(snap.windows[0].kind, QuotaKind::Credits);
    }

    #[test]
    fn loads_client_registration_and_persists_rotated_kiro_token() {
        let dir = std::env::temp_dir().join("skive_kiro_cache_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let tok_path = dir.join("kiro-auth-token.json");
        let reg_path = dir.join("abc123def456.json");

        write_json_atomic(
            &reg_path,
            &json!({
                "clientId": "test-kiro-client-id",
                "clientSecret": "test-kiro-client-secret"
            }),
        )
        .unwrap();

        let now = Utc::now();
        write_json_atomic(
            &tok_path,
            &json!({
                "accessToken": "old-kiro-access",
                "refreshToken": "old-kiro-refresh",
                "expiresAt": (now + Duration::seconds(60)).to_rfc3339(),
                "clientIdHash": "abc123def456",
                "region": "us-west-2",
                "profileArn": "arn:aws:codewhisperer:us-west-2:123456789012:profile/ABC"
            }),
        )
        .unwrap();

        let val = read_json_file(&tok_path).unwrap();
        let mut cred = parse_kiro_token_value(&val, CredSource::CacheFile(tok_path.clone())).unwrap();
        assert_eq!(cred.region, "us-west-2");
        assert!(needs_proactive_refresh(&cred, now));

        let reg = resolve_client_registration(&cred).unwrap();
        assert_eq!(reg.client_id, "test-kiro-client-id");
        assert_eq!(reg.client_secret, "test-kiro-client-secret");

        apply_rotated_token(
            &mut cred,
            RotatedToken {
                access_token: "new-kiro-access".to_string(),
                refresh_token: Some("new-kiro-refresh".to_string()),
                expires_at: Some(now + Duration::hours(1)),
            },
        );

        let updated = read_json_file(&tok_path).unwrap();
        assert_eq!(updated["accessToken"], "new-kiro-access");
        assert_eq!(updated["refreshToken"], "new-kiro-refresh");
        assert_eq!(updated["region"], "us-west-2");

        let _ = fs::remove_dir_all(&dir);
    }
}
