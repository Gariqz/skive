use crate::auth_discovery::{home_dir, local_data_dir, nonempty_env, read_json_file};
use crate::config::AppConfig;
use crate::http::HttpRequest;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Datelike, Duration, Utc};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration as StdDuration;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::OpenRouter
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_openrouter_key().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(creds) = discover_openrouter_key() else {
            return RefreshManager::not_configured_snapshot(
                ProviderId::OpenRouter,
                "Set OPENROUTER_API_KEY to monitor balance, daily & weekly spend",
            );
        };

        let account_id = creds.account_id.clone();
        let account_label = creds.label.clone();

        if let Some(until) = mgr.is_in_cooldown(ProviderId::OpenRouter, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::OpenRouter,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::OpenRouter,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let key_res = get_openrouter("https://openrouter.ai/api/v1/auth/key", &creds.api_key);

        let credits_key = creds.management_key.as_deref().unwrap_or(&creds.api_key);
        let credits_res = get_openrouter("https://openrouter.ai/api/v1/credits", credits_key);

        let key_bytes = match &key_res {
            OrHttp::Ok(b) => Some(b.as_slice()),
            _ => None,
        };
        let credits_bytes = match &credits_res {
            OrHttp::Ok(b) => Some(b.as_slice()),
            _ => None,
        };

        let snap = if key_bytes.is_some() || credits_bytes.is_some() {
            if let Some((plan_name, windows)) =
                parse_openrouter_responses(key_bytes, credits_bytes, now)
            {
                mgr.record_success(
                    ProviderId::OpenRouter,
                    AccountSnapshot {
                        account_id,
                        account_label,
                        plan_name,
                        windows,
                        fetched_at: Some(now),
                        freshness: FreshnessState::Current,
                    },
                )
            } else {
                mgr.record_transient_failure(
                    ProviderId::OpenRouter,
                    &account_id,
                    &account_label,
                    "Unexpected OpenRouter response format".into(),
                )
            }
        } else {
            match key_res {
                OrHttp::AuthErr => mgr.record_auth_failure(
                    ProviderId::OpenRouter,
                    &account_id,
                    &account_label,
                    "OpenRouter API key rejected (401/403)".into(),
                ),
                OrHttp::RateLimited(retry) => {
                    let secs = parse_retry_after(retry.as_deref(), now);
                    mgr.record_rate_limited(
                        ProviderId::OpenRouter,
                        &account_id,
                        &account_label,
                        secs,
                        now,
                    )
                }
                OrHttp::Transient(reason) => mgr.record_transient_failure(
                    ProviderId::OpenRouter,
                    &account_id,
                    &account_label,
                    reason,
                ),
                OrHttp::Ok(_) => unreachable!(),
            }
        };

        ProviderSnapshot {
            provider: ProviderId::OpenRouter,
            accounts: vec![snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OpenRouterCredentials {
    account_id: String,
    label: String,
    api_key: String,
    management_key: Option<String>,
}

fn discover_openrouter_key() -> Option<OpenRouterCredentials> {
    let mgmt = nonempty_env("OPENROUTER_MANAGEMENT_KEY");
    if let Some(key) = nonempty_env("OPENROUTER_API_KEY") {
        return Some(OpenRouterCredentials {
            account_id: "openrouter-env".into(),
            label: "OpenRouter".into(),
            api_key: key,
            management_key: mgmt,
        });
    }

    let mut opencode_paths: Vec<PathBuf> = Vec::new();
    if let Some(h) = home_dir() {
        opencode_paths.push(
            h.join(".local")
                .join("share")
                .join("opencode")
                .join("auth.json"),
        );
    }
    if let Some(local) = local_data_dir() {
        let p = local.join("opencode").join("auth.json");
        if !opencode_paths.contains(&p) {
            opencode_paths.push(p);
        }
    }

    for path in opencode_paths {
        if let Some(val) = read_json_file(&path) {
            if let Some(entry) = val.get("openrouter") {
                if let Some(key) = entry
                    .get("key")
                    .or_else(|| entry.get("apiKey"))
                    .or_else(|| entry.get("token"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    return Some(OpenRouterCredentials {
                        account_id: "openrouter-opencode".into(),
                        label: "OpenRouter".into(),
                        api_key: key.to_string(),
                        management_key: mgmt,
                    });
                }
            }
        }
    }

    None
}

enum OrHttp {
    Ok(Vec<u8>),
    AuthErr,
    RateLimited(Option<String>),
    Transient(String),
}

fn get_openrouter(url: &str, api_key: &str) -> OrHttp {
    let res = HttpRequest::get(url)
        .timeout(StdDuration::from_secs(10))
        .max_body_bytes(1024 * 512)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .send();

    match res {
        Ok(resp) if (200..300).contains(&resp.status) => OrHttp::Ok(resp.body),
        Ok(resp) if matches!(resp.status, 401 | 403) => OrHttp::AuthErr,
        Ok(resp) if resp.status == 429 => {
            OrHttp::RateLimited(resp.header("Retry-After").map(str::to_string))
        }
        Ok(resp) => OrHttp::Transient(format!("OpenRouter HTTP {}", resp.status)),
        Err(_) => OrHttp::Transient("OpenRouter endpoint unreachable".into()),
    }
}

fn next_utc_midnight(now: DateTime<Utc>) -> DateTime<Utc> {
    let next_date = now.date_naive() + Duration::days(1);
    let naive = next_date
        .and_hms_opt(0, 0, 0)
        .expect("valid midnight time");
    DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc)
}

fn next_monday_utc(now: DateTime<Utc>) -> DateTime<Utc> {
    let days_since_mon = i64::from(now.weekday().num_days_from_monday());
    let delta = 7 - days_since_mon;
    let next_date = now.date_naive() + Duration::days(delta);
    let naive = next_date
        .and_hms_opt(0, 0, 0)
        .expect("valid midnight time");
    DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc)
}

pub fn parse_openrouter_responses(
    key_raw: Option<&[u8]>,
    credits_raw: Option<&[u8]>,
    now: DateTime<Utc>,
) -> Option<(Option<String>, Vec<QuotaWindow>)> {
    let key_val: Option<Value> = key_raw.and_then(|b| serde_json::from_slice(b).ok());
    let credits_val: Option<Value> = credits_raw.and_then(|b| serde_json::from_slice(b).ok());

    if key_val.is_none() && credits_val.is_none() {
        return None;
    }

    let key_data = key_val
        .as_ref()
        .map(|v| v.get("data").unwrap_or(v));
    let credits_data = credits_val
        .as_ref()
        .map(|v| v.get("data").unwrap_or(v));

    let is_free = key_data
        .and_then(|d| d.get("is_free_tier"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let plan_name = Some(if is_free {
        "Free Tier".to_string()
    } else {
        "Pay-as-you-go".to_string()
    });

    let total_credits = credits_data
        .and_then(|d| d.get("total_credits"))
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && *n >= 0.0);
    let total_usage = credits_data
        .and_then(|d| d.get("total_usage"))
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && *n >= 0.0);

    let key_limit = key_data
        .and_then(|d| d.get("limit"))
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && *n > 0.0);
    let key_limit_rem = key_data
        .and_then(|d| d.get("limit_remaining"))
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && *n >= 0.0);
    let key_usage = key_data
        .and_then(|d| d.get("usage"))
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && *n >= 0.0);
    let usage_daily = key_data
        .and_then(|d| d.get("usage_daily"))
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && *n >= 0.0);
    let usage_weekly = key_data
        .and_then(|d| d.get("usage_weekly"))
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite() && *n >= 0.0);

    let mut windows = Vec::new();

    if let (Some(tot), Some(used)) = (total_credits, total_usage) {
        if tot > 0.0 {
            let left = (tot - used).max(0.0);
            let used_pct = ((used / tot) * 100.0).clamp(0.0, 100.0);
            windows.push(
                QuotaWindow::new(QuotaKind::Balance, used_pct, None)
                    .with_detail(format!("${left:.2} left")),
            );
        } else {
            windows.push(
                QuotaWindow::new(QuotaKind::Balance, 0.0, None)
                    .with_detail("$0.00 left"),
            );
        }
    } else if let Some(limit) = key_limit {
        let left = key_limit_rem.unwrap_or_else(|| (limit - key_usage.unwrap_or(0.0)).max(0.0));
        let used_pct = (((limit - left) / limit) * 100.0).clamp(0.0, 100.0);
        windows.push(
            QuotaWindow::new(QuotaKind::Balance, used_pct, None)
                .with_detail(format!("${left:.2} left")),
        );
    } else if let Some(used) = key_usage {
        windows.push(
            QuotaWindow::new(QuotaKind::Balance, 0.0, None)
                .with_detail(format!("${used:.2} used")),
        );
    }

    let denom = key_limit.or_else(|| total_credits.filter(|t| *t > 0.0));

    if let Some(daily) = usage_daily {
        let used_pct = denom
            .map(|d| ((daily / d) * 100.0).clamp(0.0, 100.0))
            .unwrap_or(0.0);
        windows.push(
            QuotaWindow::new(QuotaKind::Daily, used_pct, Some(next_utc_midnight(now)))
                .with_detail(format!("${daily:.2} today")),
        );
    }

    if let Some(weekly) = usage_weekly {
        let used_pct = denom
            .map(|d| ((weekly / d) * 100.0).clamp(0.0, 100.0))
            .unwrap_or(0.0);
        windows.push(
            QuotaWindow::new(QuotaKind::Weekly7d, used_pct, Some(next_monday_utc(now)))
                .with_detail(format!("${weekly:.2} this week")),
        );
    }

    if windows.is_empty() {
        return None;
    }

    Some((plan_name, windows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parses_key_and_credits_into_balance_daily_weekly() {
        let key_raw = br#"{
          "data": {
            "is_free_tier": false,
            "limit": null,
            "usage": 25.25,
            "usage_daily": 2.50,
            "usage_weekly": 12.00
          }
        }"#;
        let credits_raw = br#"{
          "data": {
            "total_credits": 100.0,
            "total_usage": 25.25
          }
        }"#;
        let now = Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();

        let (plan, wins) =
            parse_openrouter_responses(Some(key_raw), Some(credits_raw), now).unwrap();
        assert_eq!(plan.as_deref(), Some("Pay-as-you-go"));
        assert_eq!(wins.len(), 3);
        assert_eq!(wins[0].kind, QuotaKind::Balance);
        assert!((wins[0].used_percent - 25.25).abs() < 0.01);
        assert_eq!(wins[0].extra_detail.as_deref(), Some("$74.75 left"));
        assert_eq!(wins[1].kind, QuotaKind::Daily);
        assert_eq!(wins[1].extra_detail.as_deref(), Some("$2.50 today"));
        assert_eq!(wins[2].kind, QuotaKind::Weekly7d);
        assert_eq!(wins[2].extra_detail.as_deref(), Some("$12.00 this week"));
    }

    #[test]
    fn falls_back_to_key_limit_when_credits_endpoint_unavailable() {
        let key_raw = br#"{
          "data": {
            "is_free_tier": false,
            "limit": 50.0,
            "limit_remaining": 35.0,
            "usage": 15.0,
            "usage_daily": 5.0,
            "usage_weekly": 15.0
          }
        }"#;
        let now = Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();

        let (_plan, wins) = parse_openrouter_responses(Some(key_raw), None, now).unwrap();
        assert_eq!(wins[0].kind, QuotaKind::Balance);
        assert!((wins[0].used_percent - 30.0).abs() < 0.01);
        assert_eq!(wins[0].extra_detail.as_deref(), Some("$35.00 left"));
        assert!((wins[1].used_percent - 10.0).abs() < 0.01);
        assert!((wins[2].used_percent - 30.0).abs() < 0.01);
    }

    #[test]
    fn handles_unlimited_free_tier_key_without_credits() {
        let key_raw = br#"{
          "data": {
            "is_free_tier": true,
            "limit": null,
            "usage": 0.0,
            "usage_daily": 0.0,
            "usage_weekly": 0.0
          }
        }"#;
        let now = Utc.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();

        let (plan, wins) = parse_openrouter_responses(Some(key_raw), None, now).unwrap();
        assert_eq!(plan.as_deref(), Some("Free Tier"));
        assert_eq!(wins[0].extra_detail.as_deref(), Some("$0.00 used"));
    }
}
