use crate::auth_discovery::nonempty_env;
use crate::config::AppConfig;
use crate::http::{HttpRequest, ParsedUrl};
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::BTreeSet;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration as StdDuration;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::NineRouter
    }

    fn detect_auth(&self, cfg: &AppConfig) -> bool {
        if nonempty_env("NINE_ROUTER_API_KEY").is_some() {
            return true;
        }
        is_loopback_proxy_listening(&effective_base_url(cfg))
    }

    fn refresh(
        &self,
        cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let base_url = effective_base_url(cfg);
        let account_id = format!("9router:{base_url}");
        let host_display = ParsedUrl::parse(&base_url)
            .ok()
            .map(|u| u.host_display())
            .unwrap_or_else(|| base_url.clone());
        let account_label = format!("9Router ({host_display})");

        if let Some(until) = mgr.is_in_cooldown(ProviderId::NineRouter, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::NineRouter,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::NineRouter,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let api_key = nonempty_env("NINE_ROUTER_API_KEY");
        let models_url = format!("{base_url}/v1/models");
        let mut req = HttpRequest::get(models_url)
            .timeout(StdDuration::from_millis(1500))
            .max_body_bytes(1024 * 512)
            .header("Accept", "application/json");
        if let Some(key) = api_key.as_deref() {
            req = req.header("Authorization", format!("Bearer {key}"));
        }

        match req.send() {
            Ok(resp) if (200..300).contains(&resp.status) => {
                if let Some(windows) = parse_nine_router_models(&resp.body) {
                    let snap = mgr.record_success(
                        ProviderId::NineRouter,
                        AccountSnapshot {
                            account_id,
                            account_label,
                            plan_name: Some("Local Proxy".into()),
                            windows,
                            fetched_at: Some(now),
                            freshness: FreshnessState::Current,
                        },
                    );
                    return ProviderSnapshot {
                        provider: ProviderId::NineRouter,
                        accounts: vec![snap],
                        active_account_idx: 0,
                        refreshing: false,
                    };
                }
                let snap = mgr.record_transient_failure(
                    ProviderId::NineRouter,
                    &account_id,
                    &account_label,
                    "Unexpected 9Router /v1/models response".into(),
                );
                ProviderSnapshot {
                    provider: ProviderId::NineRouter,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                }
            }
            Ok(resp) if matches!(resp.status, 401 | 403) => {
                let snap = mgr.record_auth_failure(
                    ProviderId::NineRouter,
                    &account_id,
                    &account_label,
                    "9Router rejected credentials — set NINE_ROUTER_API_KEY".into(),
                );
                ProviderSnapshot {
                    provider: ProviderId::NineRouter,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                }
            }
            Ok(resp) if resp.status == 429 => {
                let retry = resp.header("Retry-After").map(str::to_string);
                let secs = parse_retry_after(retry.as_deref(), now);
                let snap = mgr.record_rate_limited(
                    ProviderId::NineRouter,
                    &account_id,
                    &account_label,
                    secs,
                    now,
                );
                ProviderSnapshot {
                    provider: ProviderId::NineRouter,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                }
            }
            Ok(resp) => {
                let snap = mgr.record_transient_failure(
                    ProviderId::NineRouter,
                    &account_id,
                    &account_label,
                    format!("9Router HTTP {}", resp.status),
                );
                ProviderSnapshot {
                    provider: ProviderId::NineRouter,
                    accounts: vec![snap],
                    active_account_idx: 0,
                    refreshing: false,
                }
            }
            Err(_) => RefreshManager::not_configured_snapshot(
                ProviderId::NineRouter,
                format!("9Router not reachable at {base_url} — start 9Router or update URL"),
            ),
        }
    }
}

fn effective_base_url(cfg: &AppConfig) -> String {
    let trimmed = cfg.nine_router_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        "http://127.0.0.1:20128".to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_loopback_proxy_listening(base_url: &str) -> bool {
    let Ok(parsed) = ParsedUrl::parse(base_url) else {
        return false;
    };
    if !parsed.is_loopback() {
        return false;
    }
    let Ok(addrs) = (parsed.host.as_str(), parsed.port).to_socket_addrs() else {
        return false;
    };
    let timeout = StdDuration::from_millis(250);
    for addr in addrs.take(2) {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

pub fn parse_nine_router_models(raw: &[u8]) -> Option<Vec<QuotaWindow>> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    let models = root
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| root.get("models").and_then(|v| v.as_array()))
        .or_else(|| root.as_array())?;

    let mut pools: BTreeSet<String> = BTreeSet::new();
    for m in models {
        if let Some(owner) = m
            .get("owned_by")
            .or_else(|| m.get("provider"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            pools.insert(owner.to_string());
            continue;
        }
        if let Some(id) = m.get("id").and_then(|v| v.as_str()) {
            if let Some((prefix, _)) = id.split_once('/') {
                let p = prefix.trim();
                if !p.is_empty() {
                    pools.insert(p.to_string());
                }
            }
        }
    }

    let model_count = models.len();
    let pool_count = pools.len();
    let pool_list: Vec<String> = pools.into_iter().take(4).collect();
    let pool_detail = if pool_list.is_empty() {
        format!("{model_count} models online")
    } else if pool_count > 4 {
        format!("{} (+{} more)", pool_list.join(", "), pool_count - 4)
    } else {
        pool_list.join(", ")
    };

    let session_win = QuotaWindow::new(QuotaKind::Session5h, 0.0, None)
        .with_label("Active Models")
        .with_detail(format!("{model_count} models online"));

    let pool_win = QuotaWindow::new(QuotaKind::Weekly7d, 0.0, None)
        .with_label("Provider Pools")
        .with_detail(pool_detail);

    Some(vec![session_win, pool_win])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn parses_openai_compatible_models_and_pools() {
        let raw = br#"{
          "object": "list",
          "data": [
            { "id": "claude-sonnet-4", "owned_by": "claude" },
            { "id": "gpt-5.1", "owned_by": "codex" },
            { "id": "gemini/gemini-2.5-pro" }
          ]
        }"#;
        let wins = parse_nine_router_models(raw).unwrap();
        assert_eq!(wins.len(), 2);
        assert_eq!(wins[0].kind, QuotaKind::Session5h);
        assert_eq!(wins[0].extra_detail.as_deref(), Some("3 models online"));
        assert_eq!(wins[1].kind, QuotaKind::Weekly7d);
        assert_eq!(
            wins[1].extra_detail.as_deref(),
            Some("claude, codex, gemini")
        );
    }

    #[test]
    fn handles_empty_models_list_cleanly() {
        let raw = br#"{"object":"list","data":[]}"#;
        let wins = parse_nine_router_models(raw).unwrap();
        assert_eq!(wins.len(), 2);
        assert_eq!(wins[0].extra_detail.as_deref(), Some("0 models online"));
    }

    #[test]
    fn unreachable_local_port_returns_not_configured() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let mut cfg = AppConfig::default();
        cfg.nine_router_url = format!("http://127.0.0.1:{port}");
        let mut mgr = RefreshManager::default();
        let snap = Provider.refresh(&cfg, &mut mgr, Utc::now());
        assert_eq!(snap.provider, ProviderId::NineRouter);
        assert!(matches!(
            snap.accounts[0].freshness,
            FreshnessState::NotConfigured { .. }
        ));
    }
}
