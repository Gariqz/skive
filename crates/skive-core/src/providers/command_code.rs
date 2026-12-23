use crate::auth_discovery::{home_dir, nonempty_env, parse_flexible_timestamp, read_json_file};
use crate::config::AppConfig;
use crate::http::HttpRequest;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::path::Path;
use std::time::Duration as StdDuration;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::CommandCode
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_command_code_auth().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(creds) = discover_command_code_auth() else {
            return RefreshManager::not_configured_snapshot(
                ProviderId::CommandCode,
                "Set COMMAND_CODE_API_KEY or sign in via Command Code (~/.commandcode/auth.json)",
            );
        };

        let account_id = creds.account_id.clone();
        let account_label = creds.label.clone();

        if let Some(until) = mgr.is_in_cooldown(ProviderId::CommandCode, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::CommandCode,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::CommandCode,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let whoami_res = get_json_bytes(
            "https://api.commandcode.ai/alpha/whoami?limits=1",
            &creds.api_key,
        );

        let whoami_bytes = match whoami_res {
            HttpBytes::Ok(b) => Some(b),
            HttpBytes::AuthErr => {
                let snap = mgr.record_auth_failure(
                    ProviderId::CommandCode,
                    &account_id,
                    &account_label,
                    "Command Code API key rejected (401/403)".into(),
                );
                return ProviderSnapshot {
                    provider: ProviderId::CommandCode,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                };
            }
            HttpBytes::RateLimited(retry) => {
                let secs = parse_retry_after(retry.as_deref(), now);
                let snap = mgr.record_rate_limited(
                    ProviderId::CommandCode,
                    &account_id,
                    &account_label,
                    secs,
                    now,
                );
                return ProviderSnapshot {
                    provider: ProviderId::CommandCode,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                };
            }
            HttpBytes::Transient(reason) => {
                let snap = mgr.record_transient_failure(
                    ProviderId::CommandCode,
                    &account_id,
                    &account_label,
                    reason,
                );
                return ProviderSnapshot {
                    provider: ProviderId::CommandCode,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                };
            }
        };

        let credits_bytes = match get_json_bytes(
            "https://api.commandcode.ai/alpha/billing/credits",
            &creds.api_key,
        ) {
            HttpBytes::Ok(b) => Some(b),
            _ => None,
        };

        let snap = if let Some((label, plan_name, windows)) =
            parse_command_code_responses(whoami_bytes.as_deref(), credits_bytes.as_deref())
        {
            mgr.record_success(
                ProviderId::CommandCode,
                AccountSnapshot {
                    account_id,
                    account_label: label.unwrap_or(account_label),
                    plan_name,
                    windows,
                    fetched_at: Some(now),
                    freshness: FreshnessState::Current,
                },
            )
        } else {
            mgr.record_transient_failure(
                ProviderId::CommandCode,
                &account_id,
                &account_label,
                "Invalid Command Code usage response".into(),
            )
        };

        ProviderSnapshot {
            provider: ProviderId::CommandCode,
            accounts: vec![snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CommandCodeCredentials {
    account_id: String,
    label: String,
    api_key: String,
}

fn discover_command_code_auth() -> Option<CommandCodeCredentials> {
    if let Some(key) = nonempty_env("COMMAND_CODE_API_KEY") {
        return Some(CommandCodeCredentials {
            account_id: "commandcode-env".into(),
            label: "Command Code".into(),
            api_key: key,
        });
    }
    let path = home_dir().map(|h| h.join(".commandcode").join("auth.json"));
    discover_command_code_from_path(path.as_deref())
}

fn discover_command_code_from_path(path: Option<&Path>) -> Option<CommandCodeCredentials> {
    let val = read_json_file(path?)?;
    let api_key = val
        .get("apiKey")
        .or_else(|| val.get("api_key"))
        .or_else(|| val.get("token"))
        .or_else(|| val.get("access_token"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();

    let email = val
        .get("email")
        .or_else(|| val.get("username"))
        .or_else(|| val.get("user").and_then(|u| u.get("email")))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Some(CommandCodeCredentials {
        account_id: email
            .clone()
            .unwrap_or_else(|| "commandcode-auth".to_string()),
        label: email.unwrap_or_else(|| "Command Code".to_string()),
        api_key,
    })
}

enum HttpBytes {
    Ok(Vec<u8>),
    AuthErr,
    RateLimited(Option<String>),
    Transient(String),
}

fn get_json_bytes(url: &str, api_key: &str) -> HttpBytes {
    let res = HttpRequest::get(url)
        .timeout(StdDuration::from_secs(10))
        .max_body_bytes(1024 * 512)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .send();

    match res {
        Ok(resp) if (200..300).contains(&resp.status) => HttpBytes::Ok(resp.body),
        Ok(resp) if matches!(resp.status, 401 | 403) => HttpBytes::AuthErr,
        Ok(resp) if resp.status == 429 => {
            HttpBytes::RateLimited(resp.header("Retry-After").map(str::to_string))
        }
        Ok(resp) => HttpBytes::Transient(format!("Command Code HTTP {}", resp.status)),
        Err(_) => HttpBytes::Transient("Command Code endpoint unreachable".into()),
    }
}

fn parse_window_entry(kind: QuotaKind, obj: &Value) -> Option<QuotaWindow> {
    let exceeded = obj.get("exceeded").and_then(|v| v.as_bool()) == Some(true);
    let used = obj.get("used").and_then(|v| v.as_f64());
    let cap = obj
        .get("cap")
        .or_else(|| obj.get("limit"))
        .or_else(|| obj.get("total"))
        .and_then(|v| v.as_f64());
    let pct_direct = obj
        .get("usedPercent")
        .or_else(|| obj.get("usedPct"))
        .or_else(|| obj.get("percentage"))
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite());

    let used_percent = if exceeded {
        100.0
    } else if let Some(p) = pct_direct {
        p.clamp(0.0, 100.0)
    } else if let (Some(u), Some(c)) = (used, cap) {
        if c > 0.0 {
            ((u / c) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        }
    } else {
        return None;
    };

    let resets_at = obj
        .get("resetAt")
        .or_else(|| obj.get("resetsAt"))
        .or_else(|| obj.get("reset_at"))
        .and_then(parse_flexible_timestamp);

    let mut w = QuotaWindow::new(kind, used_percent, resets_at);
    if let (Some(u), Some(c)) = (used, cap) {
        if c > 0.0 {
            w = w.with_detail(format!("{u:.0} / {c:.0}"));
        }
    }
    Some(w)
}

pub fn parse_command_code_responses(
    whoami_raw: Option<&[u8]>,
    credits_raw: Option<&[u8]>,
) -> Option<(Option<String>, Option<String>, Vec<QuotaWindow>)> {
    let whoami: Option<Value> = whoami_raw.and_then(|b| serde_json::from_slice(b).ok());
    let credits: Option<Value> = credits_raw.and_then(|b| serde_json::from_slice(b).ok());

    if whoami.is_none() && credits.is_none() {
        return None;
    }

    let label = whoami.as_ref().and_then(|w| {
        w.get("email")
            .or_else(|| w.get("username"))
            .or_else(|| w.get("user").and_then(|u| u.get("email")))
            .or_else(|| w.get("user").and_then(|u| u.get("name")))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    });

    let plan_name = credits
        .as_ref()
        .and_then(|c| {
            c.get("plan")
                .or_else(|| c.get("planName"))
                .or_else(|| c.get("tier"))
                .or_else(|| c.get("subscription").and_then(|s| s.get("plan")))
        })
        .or_else(|| {
            whoami.as_ref().and_then(|w| {
                w.get("plan")
                    .or_else(|| w.get("planName"))
                    .or_else(|| w.get("tier"))
            })
        })
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let limits_obj = whoami
        .as_ref()
        .and_then(|w| w.get("windowLimits").or_else(|| w.get("limits")))
        .or_else(|| {
            credits
                .as_ref()
                .and_then(|c| c.get("windowLimits").or_else(|| c.get("limits")))
        });

    let mut windows = Vec::new();
    if let Some(lim) = limits_obj {
        if let Some(fh) = lim.get("fiveHour").or_else(|| lim.get("five_hour")) {
            if let Some(w) = parse_window_entry(QuotaKind::Session5h, fh) {
                windows.push(w);
            }
        }
        if let Some(wk) = lim.get("weekly") {
            if let Some(w) = parse_window_entry(QuotaKind::Weekly7d, wk) {
                windows.push(w);
            }
        }
    }

    if windows.is_empty() && credits.is_none() && whoami.is_none() {
        return None;
    }

    Some((label, plan_name, windows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_whoami_window_limits_and_credits_plan() {
        let whoami = br#"{
          "email": "coder@example.com",
          "windowLimits": {
            "fiveHour": { "used": 45, "cap": 100, "resetAt": "2026-12-08T15:00:00Z", "exceeded": false },
            "weekly": { "used": 250, "cap": 1000, "resetAt": "2026-12-14T00:00:00Z", "exceeded": false }
          }
        }"#;
        let credits = br#"{
          "plan": "Pro",
          "credits": 750
        }"#;

        let (label, plan, windows) =
            parse_command_code_responses(Some(whoami), Some(credits)).unwrap();
        assert_eq!(label.as_deref(), Some("coder@example.com"));
        assert_eq!(plan.as_deref(), Some("Pro"));
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].kind, QuotaKind::Session5h);
        assert_eq!(windows[0].used_percent, 45.0);
        assert_eq!(windows[0].extra_detail.as_deref(), Some("45 / 100"));
        assert_eq!(windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(windows[1].used_percent, 25.0);
    }

    #[test]
    fn handles_exceeded_flag_and_credits_embedded_limits() {
        let whoami = br#"{"username":"alice"}"#;
        let credits = br#"{
          "planName": "Max",
          "windowLimits": {
            "fiveHour": { "used": 100, "cap": 100, "exceeded": true }
          }
        }"#;
        let (label, plan, windows) =
            parse_command_code_responses(Some(whoami), Some(credits)).unwrap();
        assert_eq!(label.as_deref(), Some("alice"));
        assert_eq!(plan.as_deref(), Some("Max"));
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].used_percent, 100.0);
    }

    #[test]
    fn discovers_auth_json_apikey() {
        let dir = std::env::temp_dir().join(format!("skive_cmdcode_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let auth_file = dir.join("auth.json");
        fs::write(&auth_file, r#"{"apiKey":"user_cmd_key_999","email":"dev@example.com"}"#).unwrap();

        let creds = discover_command_code_from_path(Some(&auth_file)).unwrap();
        assert_eq!(creds.api_key, "user_cmd_key_999");
        assert_eq!(creds.label, "dev@example.com");

        let _ = fs::remove_dir_all(&dir);
    }
}
