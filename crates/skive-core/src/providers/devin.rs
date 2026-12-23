use crate::auth_discovery::{
    home_dir, local_data_dir, nonempty_env, parse_flexible_timestamp, parse_simple_toml_strings,
};
use crate::config::AppConfig;
use crate::http::HttpRequest;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration as StdDuration;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::Devin
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_devin_auth().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(creds) = discover_devin_auth() else {
            return RefreshManager::not_configured_snapshot(
                ProviderId::Devin,
                "Sign in with Devin CLI (~/.local/share/devin/credentials.toml) or set DEVIN_API_KEY",
            );
        };

        let account_id = creds.account_id.clone();
        let account_label = creds.label.clone();

        if let Some(until) = mgr.is_in_cooldown(ProviderId::Devin, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::Devin,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::Devin,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let base = creds
            .server_url
            .as_deref()
            .unwrap_or("https://server.codeium.com")
            .trim_end_matches('/');
        let url = format!("{base}/exa.seat_management_pb.SeatManagementService/GetUserStatus");
        let body = json!({
            "metadata": {
                "apiKey": creds.token,
                "ideName": "devin"
            }
        })
        .to_string();

        let res = HttpRequest::post(url)
            .timeout(StdDuration::from_secs(12))
            .max_body_bytes(1024 * 512)
            .header("Content-Type", "application/json")
            .header("Connect-Protocol-Version", "1")
            .header("Authorization", format!("Bearer {}", creds.token))
            .body_string(body)
            .send();

        let snap = match res {
            Ok(resp) if (200..300).contains(&resp.status) => {
                if let Some((email, plan_name, windows)) = parse_devin_user_status(&resp.body) {
                    let label = email.unwrap_or(account_label);
                    mgr.record_success(
                        ProviderId::Devin,
                        AccountSnapshot {
                            account_id,
                            account_label: label,
                            plan_name,
                            windows,
                            fetched_at: Some(now),
                            freshness: FreshnessState::Current,
                        },
                    )
                } else {
                    mgr.record_transient_failure(
                        ProviderId::Devin,
                        &account_id,
                        &account_label,
                        "Unexpected Devin SeatManagement response".into(),
                    )
                }
            }
            Ok(resp) if matches!(resp.status, 401 | 403) => mgr.record_auth_failure(
                ProviderId::Devin,
                &account_id,
                &account_label,
                "Devin credentials expired or rejected (401/403)".into(),
            ),
            Ok(resp) if resp.status == 429 => {
                let retry = resp.header("Retry-After").map(str::to_string);
                let secs = parse_retry_after(retry.as_deref(), now);
                mgr.record_rate_limited(ProviderId::Devin, &account_id, &account_label, secs, now)
            }
            Ok(resp) => mgr.record_transient_failure(
                ProviderId::Devin,
                &account_id,
                &account_label,
                format!("Devin SeatManagement HTTP {}", resp.status),
            ),
            Err(_) => mgr.record_transient_failure(
                ProviderId::Devin,
                &account_id,
                &account_label,
                "Devin SeatManagement endpoint unreachable".into(),
            ),
        };

        ProviderSnapshot {
            provider: ProviderId::Devin,
            accounts: vec![snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DevinCredentials {
    account_id: String,
    label: String,
    token: String,
    server_url: Option<String>,
}

fn discover_devin_auth() -> Option<DevinCredentials> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(home) = home_dir() {
        paths.push(
            home.join(".local")
                .join("share")
                .join("devin")
                .join("credentials.toml"),
        );
    }
    if let Some(local) = local_data_dir() {
        let p = local.join("devin").join("credentials.toml");
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    for path in paths {
        if let Some(creds) = discover_devin_from_toml(&path) {
            return Some(creds);
        }
    }

    if let Some(key) = nonempty_env("DEVIN_API_KEY") {
        return Some(DevinCredentials {
            account_id: "devin-env".into(),
            label: "Devin".into(),
            token: key,
            server_url: nonempty_env("DEVIN_SERVER_URL"),
        });
    }

    None
}

fn discover_devin_from_toml(path: &Path) -> Option<DevinCredentials> {
    let raw = fs::read_to_string(path).ok()?;
    let map = parse_simple_toml_strings(&raw);
    let token = [
        "token",
        "access_token",
        "api_key",
        "apiKey",
        "auth.token",
        "auth.access_token",
        "auth.api_key",
        "credentials.token",
        "credentials.access_token",
        "session_token",
        "refresh_token",
    ]
    .iter()
    .find_map(|k| map.get(*k))
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())?;

    let server_url = [
        "server_url",
        "api_url",
        "base_url",
        "endpoint",
        "auth.server_url",
    ]
    .iter()
    .find_map(|k| map.get(*k))
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());

    let label = map
        .get("email")
        .or_else(|| map.get("user.email"))
        .cloned()
        .unwrap_or_else(|| "Devin".to_string());

    Some(DevinCredentials {
        account_id: "devin-toml".into(),
        label,
        token,
        server_url,
    })
}

fn parse_acu_window(
    kind: QuotaKind,
    rem_pct: Option<f64>,
    reset_time: Option<DateTime<Utc>>,
    detail: Option<String>,
) -> Option<QuotaWindow> {
    let used_percent = match (rem_pct.filter(|v| v.is_finite()), reset_time) {
        (Some(rem), _) => (100.0 - rem.clamp(0.0, 100.0)).clamp(0.0, 100.0),
        // Proto3 omits numeric 0 fields: missing *QuotaRemainingPercent alongside resetTime => 100% used
        (None, Some(_)) => 100.0,
        (None, None) => return None,
    };

    let mut w = QuotaWindow::new(kind, used_percent, reset_time);
    if let Some(d) = detail {
        w = w.with_detail(d);
    }
    Some(w)
}

pub fn parse_devin_user_status(
    raw: &[u8],
) -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>)> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    let status = root.get("userStatus").unwrap_or(&root);
    let plan_status = status.get("planStatus").unwrap_or(status);

    let email = status
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let plan_name = plan_status
        .get("planInfo")
        .and_then(|i| i.get("planName"))
        .or_else(|| status.get("planInfo").and_then(|i| i.get("planName")))
        .or_else(|| status.get("userTier").and_then(|t| t.get("name")))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let daily_rem = plan_status
        .get("dailyQuotaRemainingPercent")
        .or_else(|| status.get("dailyQuotaRemainingPercent"))
        .or_else(|| plan_status.get("dailyAcuQuotaRemainingPercent"))
        .and_then(|v| v.as_f64());
    let daily_reset = plan_status
        .get("dailyQuotaResetTime")
        .or_else(|| status.get("dailyQuotaResetTime"))
        .or_else(|| plan_status.get("dailyAcuResetTime"))
        .and_then(parse_flexible_timestamp);

    let weekly_rem = plan_status
        .get("weeklyQuotaRemainingPercent")
        .or_else(|| status.get("weeklyQuotaRemainingPercent"))
        .or_else(|| plan_status.get("weeklyAcuQuotaRemainingPercent"))
        .and_then(|v| v.as_f64());
    let weekly_reset = plan_status
        .get("weeklyQuotaResetTime")
        .or_else(|| status.get("weeklyQuotaResetTime"))
        .or_else(|| plan_status.get("weeklyAcuResetTime"))
        .and_then(parse_flexible_timestamp);

    let mut windows = Vec::new();
    if let Some(w) = parse_acu_window(QuotaKind::Daily, daily_rem, daily_reset, None) {
        windows.push(w);
    }
    if let Some(w) = parse_acu_window(QuotaKind::Weekly7d, weekly_rem, weekly_reset, None) {
        windows.push(w);
    }

    if windows.is_empty() && email.is_none() && plan_name.is_none() {
        return None;
    }

    Some((email, plan_name, windows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_daily_and_weekly_acu_quotas() {
        let raw = br#"{
          "userStatus": {
            "email": "eng@example.com",
            "planStatus": {
              "planInfo": { "planName": "Devin Team" },
              "dailyQuotaRemainingPercent": 72.5,
              "dailyQuotaResetTime": "2026-12-09T00:00:00Z",
              "weeklyQuotaRemainingPercent": 40.0,
              "weeklyQuotaResetTime": "2026-12-14T00:00:00Z"
            }
          }
        }"#;

        let (email, plan, windows) = parse_devin_user_status(raw).unwrap();
        assert_eq!(email.as_deref(), Some("eng@example.com"));
        assert_eq!(plan.as_deref(), Some("Devin Team"));
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].kind, QuotaKind::Daily);
        assert!((windows[0].used_percent - 27.5).abs() < 0.01);
        assert_eq!(windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(windows[1].used_percent, 60.0);
    }

    #[test]
    fn handles_proto3_omitted_zero_remaining_percent_when_reset_time_present() {
        let raw = br#"{
          "userStatus": {
            "planStatus": {
              "planInfo": { "planName": "Devin Core" },
              "dailyQuotaResetTime": "2026-12-09T00:00:00Z"
            }
          }
        }"#;

        let (_email, _plan, windows) = parse_devin_user_status(raw).unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].kind, QuotaKind::Daily);
        assert_eq!(windows[0].used_percent, 100.0);
        assert!(windows[0].resets_at.is_some());
    }

    #[test]
    fn discovers_credentials_from_toml() {
        let dir = std::env::temp_dir().join(format!("skive_devin_toml_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let toml_file = dir.join("credentials.toml");
        fs::write(
            &toml_file,
            "[auth]\napi_key = \"devin_tok_123\"\nserver_url = \"https://server.codeium.com\"\n",
        )
        .unwrap();

        let creds = discover_devin_from_toml(&toml_file).unwrap();
        assert_eq!(creds.token, "devin_tok_123");
        assert_eq!(
            creds.server_url.as_deref(),
            Some("https://server.codeium.com")
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
