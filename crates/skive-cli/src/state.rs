//! Persisted refresh-cycle state (`refresh-state.json`) so stateless CLI invocations
//! preserve 429 cooldowns, `last_good` stale snapshots, `ledger.jsonl`, and `status.json`.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use skive_core::config::AppConfig;
use skive_core::ledger::{dispatch_webhook_if_configured, UsageLedger};
use skive_core::model::{AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot};
use skive_core::providers::registry::refresh_all_enabled;
use skive_core::providers::RefreshManager;
use skive_core::status_cache::{build_status_cache, write_status_cache, StatusCache};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCooldown {
    pub provider: ProviderId,
    pub account_id: String,
    pub account_label: String,
    pub until: DateTime<Utc>,
    #[serde(default = "default_one")]
    pub consecutive_429: u32,
}

fn default_one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedLastGood {
    pub provider: ProviderId,
    pub account: AccountSnapshot,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RefreshStateFile {
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_good: Vec<SavedLastGood>,
    #[serde(default)]
    pub cooldowns: Vec<SavedCooldown>,
    #[serde(default)]
    pub snapshots: Vec<ProviderSnapshot>,
}

impl RefreshStateFile {
    pub fn default_path() -> Option<PathBuf> {
        AppConfig::app_data_dir().map(|d| d.join("refresh-state.json"))
    }

    pub fn load_default() -> Self {
        let Some(path) = Self::default_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save_default(&self) -> Result<(), String> {
        let path =
            Self::default_path().ok_or_else(|| "Skive data directory unavailable".to_string())?;
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create refresh-state dir: {e}"))?;
        }
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|e| format!("serialize refresh state: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &bytes).map_err(|e| format!("write temp refresh state: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("replace refresh state: {e}"))?;
        Ok(())
    }

    /// Reconstructs a `RefreshManager` with preserved `last_good` entries and exact
    /// remaining 429 cooldown deadlines using only public `RefreshManager` APIs.
    pub fn restore_manager(&self, now: DateTime<Utc>) -> RefreshManager {
        let mut mgr = RefreshManager::default();
        for entry in &self.last_good {
            if !entry.account.windows.is_empty() {
                let mut clean = entry.account.clone();
                clean.freshness = FreshnessState::Current;
                mgr.record_success(entry.provider, clean);
            }
        }
        for cd in &self.cooldowns {
            if cd.until <= now {
                continue;
            }
            let count = cd.consecutive_429.clamp(1, 6);
            // Replay prior hits far in the past, then schedule the final hit so
            // `until == cd.until` exactly with matching `consecutive_429`.
            for prev in 0..count {
                let backoff_secs = (300i64 << prev.min(4)).min(3600);
                let synthetic_now = if prev + 1 == count {
                    cd.until - Duration::seconds(backoff_secs)
                } else {
                    cd.until - Duration::seconds(backoff_secs * 2)
                };
                mgr.record_rate_limited(
                    cd.provider,
                    &cd.account_id,
                    &cd.account_label,
                    Some(backoff_secs),
                    synthetic_now,
                );
            }
        }
        mgr
    }

    /// Merges newly refreshed snapshots into the persisted state file.
    pub fn update_from_snapshots(
        &mut self,
        snapshots: &[ProviderSnapshot],
        mgr: &RefreshManager,
        now: DateTime<Utc>,
    ) {
        let mut lg_map: HashMap<(ProviderId, String), AccountSnapshot> = self
            .last_good
            .drain(..)
            .map(|e| ((e.provider, e.account.account_id.clone()), e.account))
            .collect();

        let mut cd_map: HashMap<(ProviderId, String), SavedCooldown> = self
            .cooldowns
            .drain(..)
            .filter(|c| c.until > now)
            .map(|c| ((c.provider, c.account_id.clone()), c))
            .collect();

        for snap in snapshots {
            for acc in &snap.accounts {
                let key = (snap.provider, acc.account_id.clone());
                match &acc.freshness {
                    FreshnessState::Current => {
                        if !acc.windows.is_empty() {
                            lg_map.insert(key.clone(), acc.clone());
                        }
                        cd_map.remove(&key);
                    }
                    FreshnessState::Stale { .. } => {
                        if let Some(good) = mgr.last_good_for(snap.provider, &acc.account_id) {
                            lg_map.insert(key.clone(), good.clone());
                        } else if !acc.windows.is_empty() {
                            let mut saved = acc.clone();
                            saved.freshness = FreshnessState::Current;
                            lg_map.insert(key.clone(), saved);
                        }
                    }
                    FreshnessState::RateLimited { retry_at } => {
                        if let Some(good) = mgr.last_good_for(snap.provider, &acc.account_id) {
                            lg_map.insert(key.clone(), good.clone());
                        } else if !acc.windows.is_empty() {
                            let mut saved = acc.clone();
                            saved.freshness = FreshnessState::Current;
                            lg_map.insert(key.clone(), saved);
                        }
                        if let Some(until) = mgr
                            .is_in_cooldown(snap.provider, &acc.account_id, now)
                            .or(*retry_at)
                        {
                            if until > now {
                                let prev_count = cd_map
                                    .get(&key)
                                    .map(|c| c.consecutive_429)
                                    .unwrap_or(0);
                                let next_count = if cd_map.get(&key).is_some_and(|c| c.until == until) {
                                    prev_count.max(1)
                                } else {
                                    prev_count.saturating_add(1).min(6)
                                };
                                cd_map.insert(
                                    key,
                                    SavedCooldown {
                                        provider: snap.provider,
                                        account_id: acc.account_id.clone(),
                                        account_label: acc.account_label.clone(),
                                        until,
                                        consecutive_429: next_count,
                                    },
                                );
                            }
                        }
                    }
                    FreshnessState::AuthRequired { .. } => {
                        lg_map.remove(&key);
                        cd_map.remove(&key);
                    }
                    FreshnessState::Unavailable { .. } | FreshnessState::NotConfigured { .. } => {}
                }
            }
        }

        let mut last_good: Vec<SavedLastGood> = lg_map
            .into_iter()
            .map(|((provider, _), account)| SavedLastGood { provider, account })
            .collect();
        last_good.sort_by(|a, b| {
            a.provider
                .slug()
                .cmp(b.provider.slug())
                .then_with(|| a.account.account_id.cmp(&b.account.account_id))
        });

        let mut cooldowns: Vec<SavedCooldown> = cd_map.into_values().collect();
        cooldowns.sort_by(|a, b| {
            a.provider
                .slug()
                .cmp(b.provider.slug())
                .then_with(|| a.account_id.cmp(&b.account_id))
        });

        self.updated_at = Some(now);
        self.last_good = last_good;
        self.cooldowns = cooldowns;
        self.snapshots = snapshots.to_vec();
    }
}

pub struct RefreshOutcome {
    pub generated_at: DateTime<Utc>,
    pub snapshots: Vec<ProviderSnapshot>,
    pub ledger: UsageLedger,
    pub status_cache: StatusCache,
}

/// Refreshes enabled providers (or reuses cached snapshots when within `max_cache_age_secs`),
/// persists `refresh-state.json`, appends `ledger.jsonl`, writes `status.json`, and
/// optionally dispatches configured webhooks.
pub fn refresh_and_persist(
    cfg: &AppConfig,
    now: DateTime<Utc>,
    max_cache_age_secs: Option<i64>,
    quiet_stderr: bool,
) -> RefreshOutcome {
    let mut state = RefreshStateFile::load_default();
    let mut ledger = UsageLedger::load_default();

    if let (Some(max_age), Some(updated_at)) = (max_cache_age_secs, state.updated_at) {
        if !state.snapshots.is_empty() && (now - updated_at).num_seconds() < max_age {
            let status_cache = build_status_cache(&state.snapshots, Some(&ledger), updated_at);
            return RefreshOutcome {
                generated_at: updated_at,
                snapshots: state.snapshots,
                ledger,
                status_cache,
            };
        }
    }

    let mut mgr = state.restore_manager(now);
    let snapshots = refresh_all_enabled(cfg, &mut mgr, now);
    state.update_from_snapshots(&snapshots, &mgr, now);
    if let Err(err) = state.save_default() {
        if !quiet_stderr {
            eprintln!("warning: failed to persist refresh state: {err}");
        }
    }

    let alerts = ledger.record_snapshots(&snapshots, cfg, now);
    if let Err(err) = ledger.save_default() {
        if !quiet_stderr {
            eprintln!("warning: failed to persist usage ledger: {err}");
        }
    }
    for alert in &alerts {
        if let Err(err) = dispatch_webhook_if_configured(cfg, alert) {
            if !quiet_stderr {
                eprintln!("warning: webhook dispatch failed: {err}");
            }
        }
    }

    let status_cache = build_status_cache(&snapshots, Some(&ledger), now);
    if let Err(err) = write_status_cache(&status_cache) {
        if !quiet_stderr {
            eprintln!("warning: failed to write status cache: {err}");
        }
    }

    RefreshOutcome {
        generated_at: now,
        snapshots,
        ledger,
        status_cache,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skive_core::model::{QuotaKind, QuotaWindow};

    #[test]
    fn refresh_state_restores_last_good_and_exact_cooldown_deadline() {
        let now = Utc::now();
        let retry_at = now + Duration::seconds(180);
        let tmp = std::env::temp_dir().join("skive_refresh_state_test.json");
        let _ = fs::remove_file(&tmp);

        let mut mgr = RefreshManager::default();
        let good = AccountSnapshot {
            account_id: "acc-1".into(),
            account_label: "Personal".into(),
            plan_name: Some("Pro".into()),
            windows: vec![QuotaWindow::new(QuotaKind::Session5h, 25.0, None)],
            fetched_at: Some(now),
            freshness: FreshnessState::Current,
        };
        mgr.record_success(ProviderId::ClaudeCode, good);
        let limited =
            mgr.record_rate_limited(ProviderId::ClaudeCode, "acc-1", "Personal", Some(300), retry_at - Duration::seconds(300));
        let snap = ProviderSnapshot {
            provider: ProviderId::ClaudeCode,
            accounts: vec![limited],
            active_account_idx: 0,
            refreshing: false,
        };

        let mut file_state = RefreshStateFile::default();
        file_state.update_from_snapshots(&[snap], &mgr, now);
        file_state.save_to(&tmp).unwrap();

        let loaded = RefreshStateFile::load_from(&tmp);
        let restored = loaded.restore_manager(now);
        assert!(restored
            .last_good_for(ProviderId::ClaudeCode, "acc-1")
            .is_some());
        let restored_until = restored
            .is_in_cooldown(ProviderId::ClaudeCode, "acc-1", now)
            .expect("cooldown active");
        assert!((restored_until - retry_at).num_seconds().abs() <= 1);
        assert!(restored
            .is_in_cooldown(ProviderId::ClaudeCode, "acc-1", retry_at + Duration::seconds(1))
            .is_none());

        let _ = fs::remove_file(&tmp);
    }
}
