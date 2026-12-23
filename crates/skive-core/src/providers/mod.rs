pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod command_code;
pub mod copilot;
pub mod cursor;
pub mod devin;
pub mod gemini_cli;
pub mod grok;
pub mod kiro;
pub mod local_activity;
pub mod nine_router;
pub mod openrouter;
pub mod registry;
pub mod token_harbor;
pub mod zai;

use crate::config::AppConfig;
use crate::model::{AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot};
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;

pub trait UsageProvider: Send + Sync {
    fn id(&self) -> ProviderId;
    fn detect_auth(&self, cfg: &AppConfig) -> bool;
    fn refresh(&self, cfg: &AppConfig, mgr: &mut RefreshManager, now: DateTime<Utc>) -> ProviderSnapshot;
}

#[derive(Debug, Default)]
pub struct RefreshManager {
    last_good: HashMap<(ProviderId, String), AccountSnapshot>,
    cooldowns: HashMap<(ProviderId, String), CooldownState>,
}

#[derive(Debug, Clone)]
struct CooldownState {
    until: DateTime<Utc>,
    consecutive_429: u32,
}

impl RefreshManager {
    pub fn is_in_cooldown(
        &self,
        provider: ProviderId,
        account_id: &str,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        self.cooldowns
            .get(&(provider, account_id.to_string()))
            .and_then(|c| if now < c.until { Some(c.until) } else { None })
    }

    pub fn last_good_for(&self, provider: ProviderId, account_id: &str) -> Option<&AccountSnapshot> {
        self.last_good.get(&(provider, account_id.to_string()))
    }

    pub fn take_provider_state(&mut self, provider: ProviderId) -> Self {
        let mut sub = Self::default();
        let lg_keys: Vec<_> = self
            .last_good
            .keys()
            .filter(|(p, _)| *p == provider)
            .cloned()
            .collect();
        for k in lg_keys {
            if let Some(v) = self.last_good.remove(&k) {
                sub.last_good.insert(k, v);
            }
        }
        let cd_keys: Vec<_> = self
            .cooldowns
            .keys()
            .filter(|(p, _)| *p == provider)
            .cloned()
            .collect();
        for k in cd_keys {
            if let Some(v) = self.cooldowns.remove(&k) {
                sub.cooldowns.insert(k, v);
            }
        }
        sub
    }

    pub fn merge_provider_state(&mut self, other: Self) {
        self.last_good.extend(other.last_good);
        self.cooldowns.extend(other.cooldowns);
    }

    pub fn record_success(&mut self, provider: ProviderId, snap: AccountSnapshot) -> AccountSnapshot {
        let key = (provider, snap.account_id.clone());
        self.cooldowns.remove(&key);
        self.last_good.insert(key, snap.clone());
        snap
    }

    pub fn record_rate_limited(
        &mut self,
        provider: ProviderId,
        account_id: &str,
        account_label: &str,
        retry_after_secs: Option<i64>,
        now: DateTime<Utc>,
    ) -> AccountSnapshot {
        let key = (provider, account_id.to_string());
        let prev_count = self.cooldowns.get(&key).map(|c| c.consecutive_429).unwrap_or(0);
        let next_count = prev_count.saturating_add(1).min(6);
        let backoff_secs = (300i64 << prev_count.min(4)).min(3600);
        let wait_secs = retry_after_secs
            .map(|r| r.clamp(60, 3600).max(backoff_secs))
            .unwrap_or(backoff_secs);
        let until = now + Duration::seconds(wait_secs);

        self.cooldowns.insert(
            key.clone(),
            CooldownState {
                until,
                consecutive_429: next_count,
            },
        );

        if let Some(mut prior) = self.last_good.get(&key).cloned() {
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

    pub fn record_transient_failure(
        &mut self,
        provider: ProviderId,
        account_id: &str,
        account_label: &str,
        reason: String,
    ) -> AccountSnapshot {
        let key = (provider, account_id.to_string());
        if let Some(mut prior) = self.last_good.get(&key).cloned() {
            prior.freshness = FreshnessState::Stale { reason };
            return prior;
        }
        AccountSnapshot {
            account_id: account_id.to_string(),
            account_label: account_label.to_string(),
            plan_name: None,
            windows: Vec::new(),
            fetched_at: None,
            freshness: FreshnessState::Unavailable { reason },
        }
    }

    /// Auth failures clear prior cached snapshots so revoked tokens never show as current.
    pub fn record_auth_failure(
        &mut self,
        provider: ProviderId,
        account_id: &str,
        account_label: &str,
        message: String,
    ) -> AccountSnapshot {
        let key = (provider, account_id.to_string());
        self.last_good.remove(&key);
        self.cooldowns.remove(&key);
        AccountSnapshot {
            account_id: account_id.to_string(),
            account_label: account_label.to_string(),
            plan_name: None,
            windows: Vec::new(),
            fetched_at: None,
            freshness: FreshnessState::AuthRequired { message },
        }
    }

    pub fn not_configured_snapshot(
        provider: ProviderId,
        hint: impl Into<String>,
    ) -> ProviderSnapshot {
        ProviderSnapshot {
            provider,
            accounts: vec![AccountSnapshot {
                account_id: "default".into(),
                account_label: provider.display_name().into(),
                plan_name: None,
                windows: Vec::new(),
                fetched_at: None,
                freshness: FreshnessState::NotConfigured { hint: hint.into() },
            }],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

pub fn parse_retry_after(header_val: Option<&str>, now: DateTime<Utc>) -> Option<i64> {
    let raw = header_val?.trim();
    if let Ok(secs) = raw.parse::<i64>() {
        return Some(secs.clamp(1, 3600));
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(raw) {
        let diff = (dt.with_timezone(&Utc) - now).num_seconds();
        return Some(diff.clamp(1, 3600));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{QuotaKind, QuotaWindow};

    #[test]
    fn retry_after_and_stale_retention_policy() {
        let mut mgr = RefreshManager::default();
        let now = Utc::now();
        let good = AccountSnapshot {
            account_id: "a1".into(),
            account_label: "Personal".into(),
            plan_name: Some("Google AI Pro".into()),
            windows: vec![QuotaWindow::new(QuotaKind::Session5h, 30.0, None)],
            fetched_at: Some(now),
            freshness: FreshnessState::Current,
        };
        mgr.record_success(ProviderId::Antigravity, good);

        let stale = mgr.record_transient_failure(
            ProviderId::Antigravity,
            "a1",
            "Personal",
            "Daily host unreachable".into(),
        );
        assert_eq!(stale.windows.len(), 1);
        assert!(matches!(stale.freshness, FreshnessState::Stale { .. }));

        let limited =
            mgr.record_rate_limited(ProviderId::Antigravity, "a1", "Personal", Some(120), now);
        assert_eq!(limited.windows.len(), 1);
        assert!(mgr
            .is_in_cooldown(ProviderId::Antigravity, "a1", now + Duration::seconds(60))
            .is_some());

        let auth_err = mgr.record_auth_failure(
            ProviderId::Antigravity,
            "a1",
            "Personal",
            "Sign in again".into(),
        );
        assert!(auth_err.windows.is_empty());
        assert!(matches!(auth_err.freshness, FreshnessState::AuthRequired { .. }));
    }
}
