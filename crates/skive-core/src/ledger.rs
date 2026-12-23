//! Compact append-only usage ledger, sparklines, depletion ETA, and alert dispatch.

use crate::config::AppConfig;
use crate::model::{FreshnessState, ProviderId, ProviderSnapshot, QuotaKind};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration as StdDuration;

pub const MAX_AGE_DAYS: i64 = 7;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MIN_DELTA_PCT: f64 = 0.5;
pub const SPARKLINE_POINTS: usize = 24;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SparklineSummary {
    pub provider: ProviderId,
    pub points: Vec<f64>,
    pub burn_rate_per_hour: Option<f64>,
    pub depletion_eta_mins: Option<i64>,
    pub deficit_mins: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    LowQuota,
    HighBurnPace,
    QuotaRefilled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertEvent {
    pub timestamp: DateTime<Utc>,
    pub provider: ProviderId,
    pub account_id: String,
    pub kind: AlertKind,
    pub window_label: String,
    pub remaining_percent: f64,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub ts: DateTime<Utc>,
    pub provider: ProviderId,
    pub account_id: String,
    pub window_kind: QuotaKind,
    pub remaining_pct: f64,
    pub resets_at: Option<DateTime<Utc>>,
    pub state: String,
}

#[derive(Debug, Clone, Default)]
pub struct UsageLedger {
    entries: Vec<LedgerEntry>,
}

impl UsageLedger {
    pub fn default_path() -> Option<PathBuf> {
        AppConfig::app_data_dir().map(|d| d.join("ledger.jsonl"))
    }

    pub fn load_default() -> Self {
        let Some(path) = Self::default_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut entries = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<LedgerEntry>(trimmed) {
                entries.push(entry);
            }
        }
        Self { entries }
    }

    pub fn save_default(&self) -> Result<(), String> {
        let path = Self::default_path().ok_or_else(|| "Skive data directory unavailable".to_string())?;
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create ledger dir: {e}"))?;
        }
        let payload = self.encode_compacted(Utc::now())?;
        let tmp = path.with_extension("jsonl.tmp");
        let mut file = fs::File::create(&tmp).map_err(|e| format!("create temp ledger: {e}"))?;
        file.write_all(&payload)
            .map_err(|e| format!("write temp ledger: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("sync temp ledger: {e}"))?;
        drop(file);
        fs::rename(&tmp, path).map_err(|e| format!("replace ledger: {e}"))?;
        Ok(())
    }

    pub fn entries(&self) -> &[LedgerEntry] {
        &self.entries
    }

    /// Appends changed quota readings (`>= 0.5%` delta or state/reset transition), auto-compacts,
    /// and returns edge-triggered alert events.
    pub fn record_snapshots(
        &mut self,
        snapshots: &[ProviderSnapshot],
        cfg: &AppConfig,
        now: DateTime<Utc>,
    ) -> Vec<AlertEvent> {
        let mut alerts = Vec::new();
        let low_threshold = cfg.alert_low_threshold_pct.clamp(1, 50) as f64;
        let pace_mult = (cfg.alert_pace_multiplier as f64).max(1.05);

        let mut latest_by_key: HashMap<(ProviderId, String, QuotaKind), LedgerEntry> =
            HashMap::new();
        for entry in &self.entries {
            latest_by_key.insert(
                (entry.provider, entry.account_id.clone(), entry.window_kind),
                entry.clone(),
            );
        }

        for snap in snapshots {
            let Some(account) = snap.active_account() else {
                continue;
            };
            let state = freshness_key(&account.freshness).to_string();

            if account.windows.is_empty() {
                let sentinel_kind = snap
                    .provider
                    .supported_windows()
                    .first()
                    .copied()
                    .unwrap_or(QuotaKind::Session5h);
                let key = (snap.provider, account.account_id.clone(), sentinel_kind);
                let prev = latest_by_key.get(&key);
                if prev.is_none_or(|p| p.state != state) {
                    let entry = LedgerEntry {
                        ts: now,
                        provider: snap.provider,
                        account_id: account.account_id.clone(),
                        window_kind: sentinel_kind,
                        remaining_pct: prev.map(|p| p.remaining_pct).unwrap_or(0.0),
                        resets_at: None,
                        state: state.clone(),
                    };
                    latest_by_key.insert(key, entry.clone());
                    self.entries.push(entry);
                }
                continue;
            }

            for win in &account.windows {
                let rem = round_2(win.remaining_percent());
                let key = (snap.provider, account.account_id.clone(), win.kind);
                let prev = latest_by_key.get(&key).cloned();

                if cfg.alerts_enabled && matches!(account.freshness, FreshnessState::Current) {
                    // Low quota edge transition
                    let crossed_low = match &prev {
                        Some(p) => p.remaining_pct > low_threshold && rem <= low_threshold,
                        None => rem <= low_threshold,
                    };
                    if crossed_low {
                        alerts.push(AlertEvent {
                            timestamp: now,
                            provider: snap.provider,
                            account_id: account.account_id.clone(),
                            kind: AlertKind::LowQuota,
                            window_label: win.label.clone(),
                            remaining_percent: rem,
                            message: format!(
                                "{} {} is down to {:.0}% left.",
                                snap.provider.display_name(),
                                win.label,
                                rem
                            ),
                        });
                    }

                    // Refill edge transition
                    if cfg.alert_on_reset {
                        if let Some(p) = &prev {
                            let reset_rolled = matches!((p.resets_at, win.resets_at), (Some(old), Some(new)) if new > old + Duration::minutes(10));
                            let jumped_full = p.remaining_pct <= 50.0 && rem >= 80.0 && (rem - p.remaining_pct) >= 25.0;
                            if jumped_full || (reset_rolled && rem >= p.remaining_pct + 20.0) {
                                alerts.push(AlertEvent {
                                    timestamp: now,
                                    provider: snap.provider,
                                    account_id: account.account_id.clone(),
                                    kind: AlertKind::QuotaRefilled,
                                    window_label: win.label.clone(),
                                    remaining_percent: rem,
                                    message: format!(
                                        "{} {} refilled to {:.0}% left.",
                                        snap.provider.display_name(),
                                        win.label,
                                        rem
                                    ),
                                });
                            }
                        }
                    }

                    // High burn pace edge detection for session-paced windows
                    if win.kind.is_session_paced() && win.used_percent >= 10.0 {
                        if let Some(elapsed_frac) = win.elapsed_fraction(now) {
                            if elapsed_frac >= 0.05 {
                                let curr_ratio = (win.used_percent / 100.0) / elapsed_frac;
                                let prev_was_hot = prev.as_ref().is_some_and(|p| {
                                    if let Some(r) = p.resets_at {
                                        let len = win.window_secs as i64;
                                        if len > 0 {
                                            let start = r - Duration::seconds(len);
                                            let e = ((p.ts - start).num_seconds() as f64) / (len as f64);
                                            let used_p = (100.0 - p.remaining_pct).clamp(0.0, 100.0);
                                            return e >= 0.05 && used_p >= 10.0 && ((used_p / 100.0) / e) >= pace_mult;
                                        }
                                    }
                                    false
                                });
                                if curr_ratio >= pace_mult && !prev_was_hot {
                                    alerts.push(AlertEvent {
                                        timestamp: now,
                                        provider: snap.provider,
                                        account_id: account.account_id.clone(),
                                        kind: AlertKind::HighBurnPace,
                                        window_label: win.label.clone(),
                                        remaining_percent: rem,
                                        message: format!(
                                            "{} {} burn pace is {:.1}x expected rate ({:.0}% left).",
                                            snap.provider.display_name(),
                                            win.label,
                                            curr_ratio,
                                            rem
                                        ),
                                    });
                                }
                            }
                        }
                    }
                }

                let should_append = match &prev {
                    None => true,
                    Some(p) => {
                        (p.remaining_pct - rem).abs() >= MIN_DELTA_PCT
                            || p.state != state
                            || p.resets_at != win.resets_at
                    }
                };

                if should_append {
                    let entry = LedgerEntry {
                        ts: now,
                        provider: snap.provider,
                        account_id: account.account_id.clone(),
                        window_kind: win.kind,
                        remaining_pct: rem,
                        resets_at: win.resets_at,
                        state: state.clone(),
                    };
                    latest_by_key.insert(key, entry.clone());
                    self.entries.push(entry);
                }
            }
        }

        self.compact(now);
        alerts
    }

    pub fn compact(&mut self, now: DateTime<Utc>) {
        let cutoff = now - Duration::days(MAX_AGE_DAYS);
        self.entries.retain(|e| e.ts >= cutoff);

        while self.entries.len() > 1 {
            let total_bytes = self.estimated_jsonl_bytes();
            if total_bytes <= MAX_BYTES {
                break;
            }
            let drop_count = (self.entries.len() / 10).max(1);
            self.entries.drain(0..drop_count);
        }
    }

    /// Computes up to 24 recent points, rolling burn rate (%/hr), depletion ETA (mins),
    /// and deficit before reset (mins) for the provider's primary active series.
    pub fn sparkline(&self, provider: ProviderId) -> Option<SparklineSummary> {
        let mut by_kind: HashMap<QuotaKind, Vec<&LedgerEntry>> = HashMap::new();
        for entry in &self.entries {
            if entry.provider == provider {
                by_kind.entry(entry.window_kind).or_default().push(entry);
            }
        }
        if by_kind.is_empty() {
            return None;
        }

        let preferred_order = [
            QuotaKind::Session5h,
            QuotaKind::Daily,
            QuotaKind::Weekly7d,
            QuotaKind::Credits,
            QuotaKind::Balance,
        ];
        let mut series = preferred_order
            .iter()
            .find_map(|k| by_kind.remove(k))
            .unwrap_or_else(|| {
                by_kind
                    .into_values()
                    .max_by_key(|v| (v.len(), v.last().map(|e| e.ts)))
                    .unwrap_or_default()
            });

        if series.is_empty() {
            return None;
        }
        series.sort_by_key(|e| e.ts);

        // Keep only the latest account series if multiple accounts exist
        let active_account = series.last()?.account_id.clone();
        series.retain(|e| e.account_id == active_account);

        let start_idx = series.len().saturating_sub(SPARKLINE_POINTS);
        let tail = &series[start_idx..];
        let points: Vec<f64> = tail.iter().map(|e| round_1(e.remaining_pct)).collect();

        let (burn_rate_per_hour, depletion_eta_mins, deficit_mins) = compute_depletion(tail);

        Some(SparklineSummary {
            provider,
            points,
            burn_rate_per_hour,
            depletion_eta_mins,
            deficit_mins,
        })
    }

    fn estimated_jsonl_bytes(&self) -> usize {
        self.entries
            .iter()
            .map(|e| serde_json::to_vec(e).map(|v| v.len() + 1).unwrap_or(0))
            .sum()
    }

    fn encode_compacted(&self, now: DateTime<Utc>) -> Result<Vec<u8>, String> {
        let mut cloned = self.clone();
        cloned.compact(now);
        let mut out = Vec::with_capacity(cloned.entries.len().min(512) * 140);
        for entry in &cloned.entries {
            let line = serde_json::to_vec(entry).map_err(|e| format!("serialize ledger entry: {e}"))?;
            out.extend_from_slice(&line);
            out.push(b'\n');
        }
        Ok(out)
    }
}

/// Dispatches an alert JSON payload to `cfg.webhook_url` when alerts are enabled.
/// Returns `Ok(false)` if no webhook is configured or alerts are disabled.
pub fn dispatch_webhook_if_configured(cfg: &AppConfig, event: &AlertEvent) -> Result<bool, String> {
    if !cfg.alerts_enabled {
        return Ok(false);
    }
    let Some(raw_url) = cfg.webhook_url.as_deref() else {
        return Ok(false);
    };
    let url = raw_url.trim();
    if url.is_empty() {
        return Ok(false);
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("webhook_url must start with http:// or https://".to_string());
    }

    let body = serde_json::to_vec(event).map_err(|e| format!("serialize alert payload: {e}"))?;
    let resp = crate::http::HttpRequest::post(url)
        .timeout(StdDuration::from_secs(5))
        .header("Content-Type", "application/json")
        .body_bytes(body)
        .send()
        .map_err(|e| format!("webhook POST failed: {e}"))?;

    if resp.status >= 200 && resp.status < 300 {
        Ok(true)
    } else {
        Err(format!("webhook returned HTTP {}", resp.status))
    }
}

fn compute_depletion(tail: &[&LedgerEntry]) -> (Option<f64>, Option<i64>, Option<i64>) {
    let Some(latest) = tail.last() else {
        return (None, None, None);
    };
    if tail.len() < 2 {
        return (None, None, None);
    }

    // Walk backward to collect the contiguous post-refill segment.
    let mut seg_start = tail.len() - 1;
    while seg_start > 0 {
        let prev = tail[seg_start - 1];
        let curr = tail[seg_start];
        // Stop at a refill jump (> +5% remaining).
        if curr.remaining_pct > prev.remaining_pct + 5.0 {
            break;
        }
        // Focus on the recent 6h rolling window for responsive burn rate.
        if (latest.ts - prev.ts).num_minutes() > 360 {
            break;
        }
        seg_start -= 1;
    }

    let first = tail[seg_start];
    let elapsed_secs = (latest.ts - first.ts).num_seconds();
    if elapsed_secs < 60 {
        return (None, None, None);
    }
    let elapsed_hours = (elapsed_secs as f64) / 3600.0;
    let drop_pct = first.remaining_pct - latest.remaining_pct;
    if drop_pct <= 0.01 {
        return (Some(0.0), None, None);
    }

    let rate_per_hour = drop_pct / elapsed_hours;
    let eta_mins = if latest.remaining_pct <= 0.0 {
        0
    } else {
        ((latest.remaining_pct / rate_per_hour) * 60.0).round() as i64
    };

    let deficit_mins = latest.resets_at.and_then(|reset| {
        if reset <= latest.ts {
            return None;
        }
        let mins_to_reset = (reset - latest.ts).num_minutes();
        if eta_mins < mins_to_reset {
            Some(mins_to_reset - eta_mins)
        } else {
            None
        }
    });

    (Some(round_2(rate_per_hour)), Some(eta_mins), deficit_mins)
}

pub(crate) fn freshness_key(state: &FreshnessState) -> &'static str {
    match state {
        FreshnessState::Current => "current",
        FreshnessState::Stale { .. } => "stale",
        FreshnessState::RateLimited { .. } => "rate_limited",
        FreshnessState::AuthRequired { .. } => "auth_required",
        FreshnessState::Unavailable { .. } => "unavailable",
        FreshnessState::NotConfigured { .. } => "not_configured",
    }
}

fn round_1(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

fn round_2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountSnapshot, QuotaWindow};

    fn make_snap(
        provider: ProviderId,
        used_pct: f64,
        resets_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        ProviderSnapshot {
            provider,
            accounts: vec![AccountSnapshot {
                account_id: "default".into(),
                account_label: "Main".into(),
                plan_name: None,
                windows: vec![QuotaWindow::new(QuotaKind::Session5h, used_pct, resets_at)],
                fetched_at: Some(now),
                freshness: FreshnessState::Current,
            }],
            active_account_idx: 0,
            refreshing: false,
        }
    }

    #[test]
    fn delta_gating_skips_tiny_changes_and_emits_alerts() {
        let mut ledger = UsageLedger::default();
        let cfg = AppConfig::default();
        let t0 = Utc::now();
        let reset = t0 + Duration::hours(4);

        // Initial 80% left -> appended, no alert
        let a1 = ledger.record_snapshots(&[make_snap(ProviderId::ClaudeCode, 20.0, Some(reset), t0)], &cfg, t0);
        assert_eq!(ledger.entries().len(), 1);
        assert!(a1.is_empty());

        // Tiny change 0.3% -> skipped
        let a2 = ledger.record_snapshots(
            &[make_snap(ProviderId::ClaudeCode, 20.3, Some(reset), t0 + Duration::minutes(5))],
            &cfg,
            t0 + Duration::minutes(5),
        );
        assert_eq!(ledger.entries().len(), 1);
        assert!(a2.is_empty());

        // Drop to 12% left -> crosses 15% threshold -> LowQuota alert!
        let a3 = ledger.record_snapshots(
            &[make_snap(ProviderId::ClaudeCode, 88.0, Some(reset), t0 + Duration::minutes(30))],
            &cfg,
            t0 + Duration::minutes(30),
        );
        assert_eq!(ledger.entries().len(), 2);
        assert!(a3.iter().any(|e| e.kind == AlertKind::LowQuota));

        // Refill back to 98% left -> QuotaRefilled alert!
        let a4 = ledger.record_snapshots(
            &[make_snap(ProviderId::ClaudeCode, 2.0, Some(reset + Duration::hours(5)), t0 + Duration::hours(4))],
            &cfg,
            t0 + Duration::hours(4),
        );
        assert_eq!(ledger.entries().len(), 3);
        assert!(a4.iter().any(|e| e.kind == AlertKind::QuotaRefilled));
    }

    #[test]
    fn sparkline_computes_burn_rate_eta_and_deficit() {
        let mut ledger = UsageLedger::default();
        let cfg = AppConfig::default();
        let t0 = Utc::now() - Duration::minutes(60);
        let reset = t0 + Duration::hours(5);

        // Burn 30% in 1 hour (80% -> 50% left) => 30%/hr => ~100m ETA vs 240m until reset => 140m deficit
        ledger.record_snapshots(&[make_snap(ProviderId::Codex, 20.0, Some(reset), t0)], &cfg, t0);
        ledger.record_snapshots(
            &[make_snap(ProviderId::Codex, 35.0, Some(reset), t0 + Duration::minutes(30))],
            &cfg,
            t0 + Duration::minutes(30),
        );
        ledger.record_snapshots(
            &[make_snap(ProviderId::Codex, 50.0, Some(reset), t0 + Duration::minutes(60))],
            &cfg,
            t0 + Duration::minutes(60),
        );

        let sp = ledger.sparkline(ProviderId::Codex).expect("sparkline");
        assert_eq!(sp.points, vec![80.0, 65.0, 50.0]);
        assert!((sp.burn_rate_per_hour.unwrap() - 30.0).abs() < 0.2);
        assert_eq!(sp.depletion_eta_mins, Some(100));
        assert_eq!(sp.deficit_mins, Some(140));
    }

    #[test]
    fn jsonl_roundtrip_and_7day_compaction() {
        let tmp = std::env::temp_dir().join("skive_ledger_roundtrip_test.jsonl");
        let _ = fs::remove_file(&tmp);

        let now = Utc::now();
        let cfg = AppConfig::default();
        let mut ledger = UsageLedger::default();
        ledger.record_snapshots(
            &[make_snap(ProviderId::Antigravity, 10.0, None, now - Duration::days(9))],
            &cfg,
            now - Duration::days(9),
        );
        ledger.record_snapshots(
            &[make_snap(ProviderId::Antigravity, 25.0, None, now)],
            &cfg,
            now,
        );
        assert_eq!(ledger.entries().len(), 1);

        ledger.save_to(&tmp).unwrap();
        let loaded = UsageLedger::load_from(&tmp);
        assert_eq!(loaded.entries().len(), 1);
        assert_eq!(loaded.entries()[0].remaining_pct, 75.0);

        let _ = fs::remove_file(&tmp);
    }
}
