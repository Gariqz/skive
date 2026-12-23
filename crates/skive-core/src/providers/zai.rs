use crate::auth_discovery::{
    home_dir, local_data_dir, nonempty_env, parse_flexible_timestamp, read_json_file,
};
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
        ProviderId::Zai
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_zai_auth().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(creds) = discover_zai_auth() else {
            return RefreshManager::not_configured_snapshot(
                ProviderId::Zai,
                "Set ZAI_API_KEY or configure Z.ai / Zhipu in Claude settings.json or OpenCode auth.json",
            );
        };

        let account_id = creds.account_id.clone();
        let account_label = creds.label.clone();

        if let Some(until) = mgr.is_in_cooldown(ProviderId::Zai, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::Zai,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::Zai,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let url = format!("{}/api/monitor/usage/quota/limit", creds.base_url);

        let snap = match fetch_quota(&url, &creds.api_key, true) {
            FetchRes::Ok(bytes) => {
                if let Some((plan_name, windows)) = parse_zai_quota(&bytes) {
                    mgr.record_success(
                        ProviderId::Zai,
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
                        ProviderId::Zai,
                        &account_id,
                        &account_label,
                        "Unexpected Z.ai quota response format".into(),
                    )
                }
            }
            FetchRes::AuthErr => {
                // Retry once without Bearer prefix for legacy Zhipu token formats
                match fetch_quota(&url, &creds.api_key, false) {
                    FetchRes::Ok(bytes) => {
                        if let Some((plan_name, windows)) = parse_zai_quota(&bytes) {
                            mgr.record_success(
                                ProviderId::Zai,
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
                                ProviderId::Zai,
                                &account_id,
                                &account_label,
                                "Unexpected Z.ai quota response format".into(),
                            )
                        }
                    }
                    FetchRes::AuthErr => mgr.record_auth_failure(
                        ProviderId::Zai,
                        &account_id,
                        &account_label,
                        "Z.ai API key rejected (401/403)".into(),
                    ),
                    FetchRes::RateLimited(retry) => {
                        let secs = parse_retry_after(retry.as_deref(), now);
                        mgr.record_rate_limited(
                            ProviderId::Zai,
                            &account_id,
                            &account_label,
                            secs,
                            now,
                        )
                    }
                    FetchRes::Transient(reason) => mgr.record_transient_failure(
                        ProviderId::Zai,
                        &account_id,
                        &account_label,
                        reason,
                    ),
                }
            }
            FetchRes::RateLimited(retry) => {
                let secs = parse_retry_after(retry.as_deref(), now);
                mgr.record_rate_limited(ProviderId::Zai, &account_id, &account_label, secs, now)
            }
            FetchRes::Transient(reason) => {
                mgr.record_transient_failure(ProviderId::Zai, &account_id, &account_label, reason)
            }
        };

        ProviderSnapshot {
            provider: ProviderId::Zai,
            accounts: vec![snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ZaiCredentials {
    account_id: String,
    label: String,
    base_url: String,
    api_key: String,
}

fn normalize_zai_base(raw_url: &str) -> String {
    let lower = raw_url.to_ascii_lowercase();
    if lower.contains("open.bigmodel.cn") {
        "https://open.bigmodel.cn".to_string()
    } else {
        "https://api.z.ai".to_string()
    }
}

fn discover_zai_auth() -> Option<ZaiCredentials> {
    if let Some(key) = nonempty_env("ZAI_API_KEY") {
        let base = nonempty_env("ZAI_BASE_URL")
            .map(|u| normalize_zai_base(&u))
            .unwrap_or_else(|| "https://api.z.ai".to_string());
        let label = if base.contains("bigmodel") {
            "Zhipu BigModel"
        } else {
            "Z.ai"
        };
        return Some(ZaiCredentials {
            account_id: "zai-env".into(),
            label: label.into(),
            base_url: base,
            api_key: key,
        });
    }

    let home = home_dir();
    let claude_path = nonempty_env("CLAUDE_CONFIG_DIR")
        .map(|d| PathBuf::from(d).join("settings.json"))
        .filter(|p| p.is_file())
        .or_else(|| home.as_ref().map(|h| h.join(".claude").join("settings.json")));
    let mut opencode_paths = Vec::new();
    if let Some(h) = &home {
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

    discover_zai_from_paths(claude_path.as_deref(), &opencode_paths)
}

fn discover_zai_from_paths(
    claude_settings_path: Option<&Path>,
    opencode_auth_paths: &[std::path::PathBuf],
) -> Option<ZaiCredentials> {
    if let Some(p) = claude_settings_path {
        if let Some(val) = read_json_file(p) {
            let env_obj = val.get("env").unwrap_or(&val);
            if let Some(base_raw) = env_obj.get("ANTHROPIC_BASE_URL").and_then(|v| v.as_str()) {
                let lower = base_raw.to_ascii_lowercase();
                if lower.contains("api.z.ai") || lower.contains("open.bigmodel.cn") {
                    let token = env_obj
                        .get("ANTHROPIC_AUTH_TOKEN")
                        .or_else(|| env_obj.get("ANTHROPIC_API_KEY"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let Some(key) = token {
                        let base_url = normalize_zai_base(base_raw);
                        let label = if base_url.contains("bigmodel") {
                            "Zhipu (Claude Code)"
                        } else {
                            "Z.ai (Claude Code)"
                        };
                        return Some(ZaiCredentials {
                            account_id: "zai-claude".into(),
                            label: label.into(),
                            base_url,
                            api_key: key.to_string(),
                        });
                    }
                }
            }
        }
    }

    let opencode_keys = [
        ("zai-coding-plan", "https://api.z.ai", "Z.ai Coding Plan"),
        ("zai", "https://api.z.ai", "Z.ai (OpenCode)"),
        (
            "zhipuai-coding-plan",
            "https://open.bigmodel.cn",
            "Zhipu Coding Plan",
        ),
        ("zhipuai", "https://open.bigmodel.cn", "Zhipu (OpenCode)"),
    ];

    for path in opencode_auth_paths {
        let Some(val) = read_json_file(path) else {
            continue;
        };
        for (provider_key, default_base, label) in opencode_keys {
            if let Some(entry) = val.get(provider_key) {
                let key = entry
                    .get("key")
                    .or_else(|| entry.get("apiKey"))
                    .or_else(|| entry.get("api_key"))
                    .or_else(|| entry.get("token"))
                    .or_else(|| entry.get("access"))
                    .or_else(|| entry.as_str().map(|_| entry))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(api_key) = key {
                    let base = entry
                        .get("baseUrl")
                        .or_else(|| entry.get("base_url"))
                        .and_then(|v| v.as_str())
                        .map(normalize_zai_base)
                        .unwrap_or_else(|| default_base.to_string());
                    return Some(ZaiCredentials {
                        account_id: format!("zai-{provider_key}"),
                        label: label.into(),
                        base_url: base,
                        api_key: api_key.to_string(),
                    });
                }
            }
        }
    }

    None
}

enum FetchRes {
    Ok(Vec<u8>),
    AuthErr,
    RateLimited(Option<String>),
    Transient(String),
}

fn fetch_quota(url: &str, api_key: &str, use_bearer: bool) -> FetchRes {
    let auth_hdr = if use_bearer && !api_key.to_ascii_lowercase().starts_with("bearer ") {
        format!("Bearer {api_key}")
    } else {
        api_key.to_string()
    };

    let res = HttpRequest::get(url)
        .timeout(StdDuration::from_secs(10))
        .max_body_bytes(1024 * 512)
        .header("Authorization", auth_hdr)
        .header("Accept", "application/json")
        .send();

    match res {
        Ok(resp) if (200..300).contains(&resp.status) => FetchRes::Ok(resp.body),
        Ok(resp) if matches!(resp.status, 401 | 403) => FetchRes::AuthErr,
        Ok(resp) if resp.status == 429 => {
            FetchRes::RateLimited(resp.header("Retry-After").map(str::to_string))
        }
        Ok(resp) => FetchRes::Transient(format!("Z.ai HTTP error {}", resp.status)),
        Err(_) => FetchRes::Transient("Z.ai endpoint unreachable".into()),
    }
}

fn limit_kind(limit_type: &str, unit: Option<i64>, number: Option<i64>) -> Option<QuotaKind> {
    match limit_type {
        "TIME_LIMIT" => Some(QuotaKind::WebSearches),
        "CREDIT_LIMIT" | "TOKENS_LIMIT" => {
            let u = unit.unwrap_or(0);
            let n = number.unwrap_or(0);
            match (u, n) {
                (3, n) if n <= 12 => Some(QuotaKind::Session5h),
                (3, _) => Some(QuotaKind::Daily),
                (4, n) if n <= 1 => Some(QuotaKind::Daily),
                (4, _) | (6, _) => Some(QuotaKind::Weekly7d),
                _ => {
                    if n == 5 {
                        Some(QuotaKind::Session5h)
                    } else if n == 1 || n == 24 {
                        Some(QuotaKind::Daily)
                    } else {
                        Some(QuotaKind::Weekly7d)
                    }
                }
            }
        }
        _ => None,
    }
}

pub fn parse_zai_quota(raw: &[u8]) -> Option<(Option<String>, Vec<QuotaWindow>)> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    let data = root.get("data").unwrap_or(&root);
    let limits = data.get("limits").and_then(|v| v.as_array())?;

    let plan_name = data
        .get("level")
        .or_else(|| data.get("plan"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut chars = s.chars();
            match chars.next() {
                Some(first) => format!("GLM {}{}", first.to_uppercase(), chars.as_str()),
                None => "GLM".to_string(),
            }
        });

    let mut windows: Vec<QuotaWindow> = Vec::new();

    for item in limits {
        let Some(raw_type) = item.get("type").and_then(|v| v.as_str()) else {
            continue;
        };
        let norm_type = raw_type.trim().to_ascii_uppercase();
        let unit = item.get("unit").and_then(|v| v.as_i64());
        let number = item.get("number").and_then(|v| v.as_i64());
        let Some(kind) = limit_kind(&norm_type, unit, number) else {
            continue;
        };

        let usage = item.get("usage").and_then(|v| v.as_f64());
        let current = item.get("currentValue").and_then(|v| v.as_f64());
        let remaining = item.get("remaining").and_then(|v| v.as_f64());
        let pct_field = item.get("percentage").and_then(|v| v.as_f64());

        let used_percent = if let Some(p) = pct_field.filter(|p| p.is_finite()) {
            p.clamp(0.0, 100.0)
        } else if let (Some(curr), Some(tot)) = (current, usage) {
            if tot > 0.0 {
                ((curr / tot) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            }
        } else if let (Some(rem), Some(tot)) = (remaining, usage) {
            if tot > 0.0 {
                ((1.0 - (rem / tot)) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            }
        } else {
            continue;
        };

        let resets_at = item
            .get("nextResetTime")
            .or_else(|| item.get("resetTime"))
            .and_then(parse_flexible_timestamp);

        let mut win = QuotaWindow::new(kind, used_percent, resets_at);
        if kind == QuotaKind::WebSearches {
            if let (Some(curr), Some(tot)) = (current, usage) {
                win = win.with_detail(format!("{curr:.0} / {tot:.0}"));
            }
        } else if let (Some(curr), Some(tot)) = (current, usage) {
            if tot > 0.0 {
                win = win.with_detail(format!("{curr:.0} / {tot:.0} credits"));
            }
        }

        if let Some(existing) = windows.iter_mut().find(|w| w.kind == kind) {
            if norm_type == "CREDIT_LIMIT" || win.used_percent > existing.used_percent {
                *existing = win;
            }
        } else {
            windows.push(win);
        }
    }

    windows.sort_by_key(|w| match w.kind {
        QuotaKind::Session5h => 0,
        QuotaKind::Daily => 1,
        QuotaKind::Weekly7d => 2,
        QuotaKind::WebSearches => 3,
        _ => 99,
    });

    Some((plan_name, windows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_credit_limit_5h_and_weekly_with_plan_level() {
        let raw = br#"{
          "code": 200,
          "data": {
            "level": "lite",
            "limits": [
              {
                "type": "CREDIT_LIMIT",
                "unit": 3,
                "number": 5,
                "usage": 2000,
                "currentValue": 400,
                "remaining": 1600,
                "percentage": 20,
                "nextResetTime": 1786073946574
              },
              {
                "type": "CREDIT_LIMIT",
                "unit": 6,
                "number": 1,
                "usage": 10000,
                "currentValue": 1500,
                "remaining": 8500,
                "percentage": 15,
                "nextResetTime": 1786660486998
              }
            ]
          },
          "success": true
        }"#;

        let (plan, windows) = parse_zai_quota(raw).unwrap();
        assert_eq!(plan.as_deref(), Some("GLM Lite"));
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].kind, QuotaKind::Session5h);
        assert_eq!(windows[0].used_percent, 20.0);
        assert!(windows[0].resets_at.is_some());
        assert_eq!(windows[1].kind, QuotaKind::Weekly7d);
        assert_eq!(windows[1].used_percent, 15.0);
    }

    #[test]
    fn parses_tokens_limit_daily_and_time_limit_web_searches() {
        let raw = br#"{
          "data": {
            "plan": "pro",
            "limits": [
              {
                "type": "TOKENS_LIMIT",
                "unit": 4,
                "number": 1,
                "usage": 500000,
                "currentValue": 125000,
                "nextResetTime": 1786073946000
              },
              {
                "type": "TIME_LIMIT",
                "usage": 100,
                "currentValue": 18,
                "percentage": 18
              }
            ]
          }
        }"#;

        let (plan, windows) = parse_zai_quota(raw).unwrap();
        assert_eq!(plan.as_deref(), Some("GLM Pro"));
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].kind, QuotaKind::Daily);
        assert_eq!(windows[0].used_percent, 25.0);
        assert_eq!(windows[1].kind, QuotaKind::WebSearches);
        assert_eq!(windows[1].used_percent, 18.0);
        assert_eq!(windows[1].extra_detail.as_deref(), Some("18 / 100"));
    }

    #[test]
    fn discovers_from_claude_settings_and_opencode_auth() {
        let dir = std::env::temp_dir().join(format!("skive_zai_disc_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let claude_file = dir.join("claude_settings.json");
        fs::write(
            &claude_file,
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://open.bigmodel.cn/api/anthropic","ANTHROPIC_AUTH_TOKEN":"tok_zhipu_1"}}"#,
        )
        .unwrap();

        let opencode_file = dir.join("opencode_auth.json");
        fs::write(
            &opencode_file,
            r#"{"zai-coding-plan":{"key":"tok_zai_2"}}"#,
        )
        .unwrap();

        let found_claude =
            discover_zai_from_paths(Some(&claude_file), &[opencode_file.clone()]).unwrap();
        assert_eq!(found_claude.base_url, "https://open.bigmodel.cn");
        assert_eq!(found_claude.api_key, "tok_zhipu_1");

        let found_opencode = discover_zai_from_paths(None, &[opencode_file]).unwrap();
        assert_eq!(found_opencode.base_url, "https://api.z.ai");
        assert_eq!(found_opencode.api_key, "tok_zai_2");

        let _ = fs::remove_dir_all(&dir);
    }
}
