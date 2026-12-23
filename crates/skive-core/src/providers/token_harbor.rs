use crate::auth_discovery::{home_dir, nonempty_env, parse_flexible_timestamp, read_json_file};
use crate::config::AppConfig;
use crate::http::HttpRequest;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration as StdDuration;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::TokenHarbor
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_token_harbor_auth().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(creds) = discover_token_harbor_auth() else {
            return RefreshManager::not_configured_snapshot(
                ProviderId::TokenHarbor,
                "Set TOKENHARBOR_API_KEY, ~/.tokenharbor/config.json, or Claude settings.json pointing to tokenharbor.ai",
            );
        };

        let account_id = creds.account_id.clone();
        let account_label = creds.label.clone();

        if let Some(until) = mgr.is_in_cooldown(ProviderId::TokenHarbor, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::TokenHarbor,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::TokenHarbor,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let res = HttpRequest::get("https://tokenharbor.ai/api/cli/free-tier")
            .timeout(StdDuration::from_secs(10))
            .max_body_bytes(1024 * 512)
            .header("Authorization", format!("Bearer {}", creds.api_key))
            .header("Accept", "application/json")
            .send();

        let snap = match res {
            Ok(resp) if (200..300).contains(&resp.status) => {
                if let Some((plan_name, windows)) = parse_token_harbor_free_tier(&resp.body) {
                    mgr.record_success(
                        ProviderId::TokenHarbor,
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
                        ProviderId::TokenHarbor,
                        &account_id,
                        &account_label,
                        "Unexpected Token Harbor response format".into(),
                    )
                }
            }
            Ok(resp) if resp.status == 401 => mgr.record_auth_failure(
                ProviderId::TokenHarbor,
                &account_id,
                &account_label,
                "Token Harbor API key rejected (401)".into(),
            ),
            Ok(resp) if resp.status == 403 => {
                let body = resp.text_lossy();
                let msg = classify_token_harbor_403(&body);
                mgr.record_auth_failure(ProviderId::TokenHarbor, &account_id, &account_label, msg)
            }
            Ok(resp) if resp.status == 429 => {
                let retry = resp.header("Retry-After").map(str::to_string);
                let secs = parse_retry_after(retry.as_deref(), now);
                mgr.record_rate_limited(
                    ProviderId::TokenHarbor,
                    &account_id,
                    &account_label,
                    secs,
                    now,
                )
            }
            Ok(resp) => mgr.record_transient_failure(
                ProviderId::TokenHarbor,
                &account_id,
                &account_label,
                format!("Token Harbor HTTP {}", resp.status),
            ),
            Err(_) => mgr.record_transient_failure(
                ProviderId::TokenHarbor,
                &account_id,
                &account_label,
                "Token Harbor endpoint unreachable".into(),
            ),
        };

        ProviderSnapshot {
            provider: ProviderId::TokenHarbor,
            accounts: vec![snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TokenHarborCredentials {
    account_id: String,
    label: String,
    api_key: String,
}

fn discover_token_harbor_auth() -> Option<TokenHarborCredentials> {
    if let Some(key) = nonempty_env("TOKENHARBOR_API_KEY")
        .or_else(|| nonempty_env("TOKEN_HARBOR_API_KEY"))
    {
        return Some(TokenHarborCredentials {
            account_id: "tokenharbor-env".into(),
            label: "Token Harbor".into(),
            api_key: key,
        });
    }

    let home = home_dir();
    let th_cfg = home.as_ref().map(|h| h.join(".tokenharbor").join("config.json"));
    let claude_cfg = nonempty_env("CLAUDE_CONFIG_DIR")
        .map(|d| PathBuf::from(d).join("settings.json"))
        .filter(|p| p.is_file())
        .or_else(|| home.as_ref().map(|h| h.join(".claude").join("settings.json")));
    discover_token_harbor_from_paths(th_cfg.as_deref(), claude_cfg.as_deref())
}

fn discover_token_harbor_from_paths(
    config_path: Option<&Path>,
    claude_settings_path: Option<&Path>,
) -> Option<TokenHarborCredentials> {
    if let Some(p) = config_path {
        if let Some(val) = read_json_file(p) {
            let key = val
                .get("key")
                .or_else(|| val.get("apiKey"))
                .or_else(|| val.get("api_key"))
                .or_else(|| val.get("token"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(api_key) = key {
                return Some(TokenHarborCredentials {
                    account_id: "tokenharbor-config".into(),
                    label: "Token Harbor".into(),
                    api_key: api_key.to_string(),
                });
            }
        }
    }

    if let Some(p) = claude_settings_path {
        if let Some(val) = read_json_file(p) {
            let env_obj = val.get("env").unwrap_or(&val);
            if let Some(base) = env_obj.get("ANTHROPIC_BASE_URL").and_then(|v| v.as_str()) {
                if base.to_ascii_lowercase().contains("tokenharbor.ai") {
                    let key = env_obj
                        .get("ANTHROPIC_AUTH_TOKEN")
                        .or_else(|| env_obj.get("ANTHROPIC_API_KEY"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let Some(api_key) = key {
                        return Some(TokenHarborCredentials {
                            account_id: "tokenharbor-claude".into(),
                            label: "Token Harbor (Claude)".into(),
                            api_key: api_key.to_string(),
                        });
                    }
                }
            }
        }
    }

    None
}

fn classify_token_harbor_403(body: &str) -> String {
    if body
        .to_ascii_lowercase()
        .contains("email_verification_required")
    {
        "Token Harbor requires email verification before quota checks (403)".to_string()
    } else {
        "Token Harbor access denied (403)".to_string()
    }
}

pub fn parse_token_harbor_free_tier(raw: &[u8]) -> Option<(Option<String>, Vec<QuotaWindow>)> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    let obj = root.as_object()?;

    let on_plan = obj.get("on_plan").and_then(|v| v.as_bool()).unwrap_or(false);
    let plan_name = obj
        .get("plan_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| Some(if on_plan { "Pass".into() } else { "Free Tier".into() }));

    let plan_used = obj.get("plan_used_pct").and_then(|v| v.as_f64());
    let free_used = obj.get("used_pct").and_then(|v| v.as_f64());
    let plan_exhausted = obj
        .get("plan_exhausted")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let free_exhausted = obj
        .get("exhausted")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let used_percent = if on_plan {
        if plan_exhausted {
            100.0
        } else {
            plan_used.or(free_used)?
        }
    } else if free_exhausted {
        100.0
    } else {
        free_used.or(plan_used)?
    };

    if !used_percent.is_finite() {
        return None;
    }

    let resets_at = obj
        .get("reset_at")
        .or_else(|| obj.get("period_ends_at"))
        .and_then(parse_flexible_timestamp);

    let mut win = QuotaWindow::new(QuotaKind::Weekly7d, used_percent.clamp(0.0, 100.0), resets_at);
    if let Some(models) = obj.get("models").and_then(|v| v.as_array()) {
        if !models.is_empty() {
            win = win.with_detail(format!("{} models", models.len()));
        }
    }

    Some((plan_name, vec![win]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_active_pass_and_free_tier_responses() {
        let pass_raw = br#"{
          "plan_name": "Office Pass",
          "on_plan": true,
          "plan_used_pct": 37,
          "plan_exhausted": false,
          "used_pct": 12,
          "exhausted": false,
          "reset_at": "2026-12-12T09:12:44Z",
          "models": ["deepseek-v4.1-flash:free", "mimo-v2.6-flash:free"]
        }"#;

        let (plan, wins) = parse_token_harbor_free_tier(pass_raw).unwrap();
        assert_eq!(plan.as_deref(), Some("Office Pass"));
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].kind, QuotaKind::Weekly7d);
        assert_eq!(wins[0].used_percent, 37.0);
        assert_eq!(wins[0].extra_detail.as_deref(), Some("2 models"));
        assert!(wins[0].resets_at.is_some());

        let free_raw = br#"{
          "plan_name": null,
          "on_plan": false,
          "plan_used_pct": 0,
          "used_pct": 64,
          "exhausted": false,
          "period_ends_at": "2026-12-12T09:12:44+00:00"
        }"#;
        let (free_plan, free_wins) = parse_token_harbor_free_tier(free_raw).unwrap();
        assert_eq!(free_plan.as_deref(), Some("Free Tier"));
        assert_eq!(free_wins[0].used_percent, 64.0);
    }

    #[test]
    fn detects_email_verification_required_403() {
        let msg = classify_token_harbor_403(r#"{"error":"email_verification_required"}"#);
        assert!(msg.to_ascii_lowercase().contains("email verification"));
    }

    #[test]
    fn discovers_from_config_json_and_claude_settings() {
        let dir = std::env::temp_dir().join(format!("skive_th_disc_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let th_cfg = dir.join("config.json");
        fs::write(&th_cfg, r#"{"key":"th_key_123"}"#).unwrap();

        let claude_cfg = dir.join("settings.json");
        fs::write(
            &claude_cfg,
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://tokenharbor.ai/anthropic","ANTHROPIC_AUTH_TOKEN":"th_claude_456"}}"#,
        )
        .unwrap();

        let c1 = discover_token_harbor_from_paths(Some(&th_cfg), Some(&claude_cfg)).unwrap();
        assert_eq!(c1.api_key, "th_key_123");

        let c2 = discover_token_harbor_from_paths(None, Some(&claude_cfg)).unwrap();
        assert_eq!(c2.api_key, "th_claude_456");

        let _ = fs::remove_dir_all(&dir);
    }
}
