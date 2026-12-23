//! Smart routing advisor for ranking AI quota pools and pre-flight agent checks.

use crate::model::{FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskWeight {
    Light,
    #[default]
    Medium,
    Heavy,
}

impl TaskWeight {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Heavy => "heavy",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" | "small" | "low" => Some(Self::Light),
            "medium" | "normal" | "default" | "mid" => Some(Self::Medium),
            "heavy" | "large" | "high" | "refactor" => Some(Self::Heavy),
            _ => None,
        }
    }

    /// Minimum remaining percent headroom desired before recommending a heavy/medium/light run.
    pub fn required_headroom_pct(self) -> f64 {
        match self {
            Self::Light => 10.0,
            Self::Medium => 20.0,
            Self::Heavy => 35.0,
        }
    }

    fn runway_weight_factor(self) -> f64 {
        match self {
            Self::Light => 1.0,
            Self::Medium => 0.85,
            Self::Heavy => 0.65,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BestPoolRecommendation {
    pub provider: ProviderId,
    pub display_name: String,
    pub window_label: String,
    pub remaining_percent: f64,
    pub score: f64,
    pub reason: String,
    pub switch_hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreFlightVerdict {
    Allow,
    SoftBrake,
    SwitchRecommended,
}

impl PreFlightVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::SoftBrake => "soft_brake",
            Self::SwitchRecommended => "switch_recommended",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreFlightReport {
    pub provider: ProviderId,
    pub display_name: String,
    pub task_weight: TaskWeight,
    pub verdict: PreFlightVerdict,
    pub remaining_percent: Option<f64>,
    pub window_label: Option<String>,
    pub score: Option<f64>,
    pub reason: String,
    pub action_hint: String,
    pub recommended_alternative: Option<BestPoolRecommendation>,
}

/// Returns the single highest-scoring healthy, authenticated pool for a typical task.
pub fn best_available(snapshots: &[ProviderSnapshot]) -> Option<BestPoolRecommendation> {
    best_available_at(snapshots, TaskWeight::Medium, Utc::now())
}

/// Deterministic variant of [`best_available`] for testing and synchronized ticks.
pub fn best_available_at(
    snapshots: &[ProviderSnapshot],
    task_weight: TaskWeight,
    now: DateTime<Utc>,
) -> Option<BestPoolRecommendation> {
    snapshots
        .iter()
        .filter(|s| {
            s.active_account().is_some_and(|acc| {
                !acc.windows.is_empty()
                    && matches!(acc.freshness, FreshnessState::Current | FreshnessState::Stale { .. })
            })
        })
        .filter_map(|s| score_provider(s, task_weight, now))
        .filter(|r| r.remaining_percent > 0.0)
        .max_by(|a, b| compare_recommendations(a, b))
}

/// Ranks all configured providers that have quota windows by deterministic Headroom Score (0–100).
pub fn rank_providers(
    snapshots: &[ProviderSnapshot],
    task_weight: TaskWeight,
) -> Vec<BestPoolRecommendation> {
    rank_providers_at(snapshots, task_weight, Utc::now())
}

/// Deterministic variant of [`rank_providers`] for testing and synchronized ticks.
pub fn rank_providers_at(
    snapshots: &[ProviderSnapshot],
    task_weight: TaskWeight,
    now: DateTime<Utc>,
) -> Vec<BestPoolRecommendation> {
    let mut ranked: Vec<BestPoolRecommendation> = snapshots
        .iter()
        .filter_map(|s| score_provider(s, task_weight, now))
        .collect();
    ranked.sort_by(|a, b| compare_recommendations(b, a));
    ranked
}

/// Evaluates whether starting or continuing a task on `provider` is safe right now.
pub fn check_preflight(
    snapshots: &[ProviderSnapshot],
    provider: ProviderId,
    task_weight: TaskWeight,
    low_threshold_pct: u8,
) -> PreFlightReport {
    check_preflight_at(snapshots, provider, task_weight, low_threshold_pct, Utc::now())
}

/// Deterministic variant of [`check_preflight`] for testing and synchronized ticks.
pub fn check_preflight_at(
    snapshots: &[ProviderSnapshot],
    provider: ProviderId,
    task_weight: TaskWeight,
    low_threshold_pct: u8,
    now: DateTime<Utc>,
) -> PreFlightReport {
    let display_name = provider.display_name().to_string();
    let alt = best_alternative(snapshots, provider, task_weight, now);

    let Some(snap) = snapshots.iter().find(|s| s.provider == provider) else {
        return PreFlightReport {
            provider,
            display_name: display_name.clone(),
            task_weight,
            verdict: if alt.is_some() {
                PreFlightVerdict::SwitchRecommended
            } else {
                PreFlightVerdict::SoftBrake
            },
            remaining_percent: None,
            window_label: None,
            score: None,
            reason: format!("{display_name} has no active quota snapshot."),
            action_hint: alternative_or_brake_hint(&display_name, alt.as_ref()),
            recommended_alternative: alt,
        };
    };

    let Some(account) = snap.active_account() else {
        return PreFlightReport {
            provider,
            display_name: display_name.clone(),
            task_weight,
            verdict: if alt.is_some() {
                PreFlightVerdict::SwitchRecommended
            } else {
                PreFlightVerdict::SoftBrake
            },
            remaining_percent: None,
            window_label: None,
            score: None,
            reason: format!("{display_name} has no configured account."),
            action_hint: alternative_or_brake_hint(&display_name, alt.as_ref()),
            recommended_alternative: alt,
        };
    };

    match &account.freshness {
        FreshnessState::AuthRequired { message } => {
            return PreFlightReport {
                provider,
                display_name: display_name.clone(),
                task_weight,
                verdict: PreFlightVerdict::SwitchRecommended,
                remaining_percent: None,
                window_label: None,
                score: None,
                reason: format!("{display_name} requires authentication: {message}"),
                action_hint: alternative_or_brake_hint(&display_name, alt.as_ref()),
                recommended_alternative: alt,
            };
        }
        FreshnessState::NotConfigured { hint } => {
            return PreFlightReport {
                provider,
                display_name: display_name.clone(),
                task_weight,
                verdict: PreFlightVerdict::SwitchRecommended,
                remaining_percent: None,
                window_label: None,
                score: None,
                reason: format!("{display_name} is not configured: {hint}"),
                action_hint: alternative_or_brake_hint(&display_name, alt.as_ref()),
                recommended_alternative: alt,
            };
        }
        FreshnessState::RateLimited { retry_at } => {
            let until = retry_at
                .map(|t| format!(" until {}", t.format("%H:%M UTC")))
                .unwrap_or_default();
            return PreFlightReport {
                provider,
                display_name: display_name.clone(),
                task_weight,
                verdict: PreFlightVerdict::SwitchRecommended,
                remaining_percent: constraining_window(&account.windows).map(|w| round_1(w.remaining_percent())),
                window_label: constraining_window(&account.windows).map(|w| w.label.clone()),
                score: score_provider(snap, task_weight, now).map(|r| r.score),
                reason: format!("{display_name} is rate limited{until}."),
                action_hint: alternative_or_brake_hint(&display_name, alt.as_ref()),
                recommended_alternative: alt,
            };
        }
        FreshnessState::Unavailable { reason } => {
            return PreFlightReport {
                provider,
                display_name: display_name.clone(),
                task_weight,
                verdict: if alt.is_some() {
                    PreFlightVerdict::SwitchRecommended
                } else {
                    PreFlightVerdict::SoftBrake
                },
                remaining_percent: None,
                window_label: None,
                score: None,
                reason: format!("{display_name} is unavailable: {reason}"),
                action_hint: alternative_or_brake_hint(&display_name, alt.as_ref()),
                recommended_alternative: alt,
            };
        }
        FreshnessState::Current | FreshnessState::Stale { .. } => {}
    }

    let Some(win) = constraining_window(&account.windows) else {
        return PreFlightReport {
            provider,
            display_name: display_name.clone(),
            task_weight,
            verdict: PreFlightVerdict::SoftBrake,
            remaining_percent: None,
            window_label: None,
            score: None,
            reason: format!("{display_name} returned no quota windows."),
            action_hint: format!("Proceed cautiously on {display_name} with small steps."),
            recommended_alternative: alt,
        };
    };

    let scored = score_provider(snap, task_weight, now);
    let score = scored.as_ref().map(|r| r.score);
    let rem = round_1(win.remaining_percent());
    let hard_pct = low_threshold_pct.clamp(1, 50) as f64;
    let soft_pct = match task_weight {
        TaskWeight::Light => hard_pct + 10.0,
        TaskWeight::Medium => hard_pct + 15.0,
        TaskWeight::Heavy => hard_pct + 25.0,
    }
    .min(60.0);

    let pace_eta_mins = win.pace_exhaustion(now).map(|d| d.num_minutes());
    let urgent_burn = match (task_weight, pace_eta_mins) {
        (TaskWeight::Heavy, Some(m)) => m <= 30,
        (TaskWeight::Medium, Some(m)) => m <= 15,
        (TaskWeight::Light, Some(m)) => m <= 8,
        _ => false,
    };
    let is_stale = matches!(account.freshness, FreshnessState::Stale { .. });
    let alt_clearly_better = alt.as_ref().is_some_and(|a| {
        a.remaining_percent >= rem + 15.0
            || score.is_some_and(|s| a.score >= s + 10.0)
    });

    let (verdict, reason, action_hint) = if rem <= hard_pct || urgent_burn {
        let detail = if rem <= hard_pct {
            format!(
                "{:.0}% left on {} (at or below {}% threshold)",
                rem, win.label, low_threshold_pct.clamp(1, 50)
            )
        } else {
            format!(
                "burn rate on {} projects exhaustion in ~{}m",
                win.label,
                pace_eta_mins.unwrap_or(0)
            )
        };
        if alt_clearly_better {
            (
                PreFlightVerdict::SwitchRecommended,
                format!("{display_name} is constrained: {detail}."),
                alternative_or_brake_hint(&display_name, alt.as_ref()),
            )
        } else {
            (
                PreFlightVerdict::SoftBrake,
                format!("{display_name} is constrained: {detail}."),
                format!(
                    "Pause wide edits on {display_name}, checkpoint state, and finish with minimal turns."
                ),
            )
        }
    } else if rem <= soft_pct || is_stale || pace_eta_mins.is_some() {
        let mut flags = Vec::new();
        if rem <= soft_pct {
            flags.push(format!("{:.0}% left on {}", rem, win.label));
        }
        if is_stale {
            flags.push("cached quota is stale".to_string());
        }
        if let Some(m) = pace_eta_mins {
            flags.push(format!("pace exhaustion ~{m}m"));
        }
        let use_switch = task_weight == TaskWeight::Heavy
            && rem < hard_pct + 10.0
            && alt.as_ref().is_some_and(|a| a.remaining_percent >= rem + 25.0);
        if use_switch {
            (
                PreFlightVerdict::SwitchRecommended,
                format!(
                    "{display_name} is tight for a heavy task ({}).",
                    flags.join(", ")
                ),
                alternative_or_brake_hint(&display_name, alt.as_ref()),
            )
        } else {
            (
                PreFlightVerdict::SoftBrake,
                format!("{display_name} needs pacing ({}).", flags.join(", ")),
                format!(
                    "Keep prompts concise on {display_name} and avoid large refactors until reset."
                ),
            )
        }
    } else {
        (
            PreFlightVerdict::Allow,
            format!(
                "{display_name} has {:.0}% left on {} with sustainable headroom for a {} task.",
                rem,
                win.label,
                task_weight.as_str()
            ),
            format!("Proceed normally on {display_name}."),
        )
    };

    PreFlightReport {
        provider,
        display_name,
        task_weight,
        verdict,
        remaining_percent: Some(rem),
        window_label: Some(win.label.clone()),
        score,
        reason,
        action_hint,
        recommended_alternative: if verdict == PreFlightVerdict::Allow {
            None
        } else {
            alt
        },
    }
}

fn best_alternative(
    snapshots: &[ProviderSnapshot],
    exclude: ProviderId,
    task_weight: TaskWeight,
    now: DateTime<Utc>,
) -> Option<BestPoolRecommendation> {
    snapshots
        .iter()
        .filter(|s| s.provider != exclude)
        .filter(|s| {
            s.active_account().is_some_and(|acc| {
                !acc.windows.is_empty()
                    && matches!(acc.freshness, FreshnessState::Current | FreshnessState::Stale { .. })
            })
        })
        .filter_map(|s| score_provider(s, task_weight, now))
        .filter(|r| r.remaining_percent > 0.0)
        .max_by(|a, b| compare_recommendations(a, b))
}

fn alternative_or_brake_hint(current: &str, alt: Option<&BestPoolRecommendation>) -> String {
    if let Some(best) = alt {
        format!(
            "Switch to {} ({:.0}% left on {}) or pause and summarize.",
            best.display_name, best.remaining_percent, best.window_label
        )
    } else {
        format!("No healthier pool available; pause wide changes on {current} and summarize.")
    }
}

fn score_provider(
    snapshot: &ProviderSnapshot,
    task_weight: TaskWeight,
    now: DateTime<Utc>,
) -> Option<BestPoolRecommendation> {
    let account = snapshot.active_account()?;
    if matches!(account.freshness, FreshnessState::NotConfigured { .. }) {
        return None;
    }
    let window = effective_pool_window(snapshot.provider, &account.windows)?;
    let rem = window.remaining_percent();

    // 1. Remaining quota component (0..65)
    let remaining_component = rem * 0.65;

    // 2. Time-until-reset component (0..20)
    let reset_component = reset_score(window, rem, now);

    // 3. Burn-rate runway component (0..15)
    let runway_component = match (window.pace_exhaustion(now), window.resets_at) {
        (Some(eta), Some(reset)) if reset > now => {
            let secs_to_reset = (reset - now).num_seconds().max(1) as f64;
            let ratio = (eta.num_seconds().max(0) as f64 / secs_to_reset).clamp(0.0, 1.0);
            15.0 * (ratio * task_weight.runway_weight_factor()).clamp(0.0, 1.0)
        }
        _ => 15.0,
    };

    // 4. Task-weight headroom shortfall penalty (0..15)
    let required = task_weight.required_headroom_pct();
    let weight_penalty = if rem < required {
        ((required - rem) * 0.6).min(15.0)
    } else {
        0.0
    };

    // 5. Freshness / health penalty
    let (freshness_penalty, freshness_note) = match &account.freshness {
        FreshnessState::Current => (0.0, "live"),
        FreshnessState::Stale { .. } => (15.0, "stale cache"),
        FreshnessState::RateLimited { .. } => (45.0, "rate limited"),
        FreshnessState::Unavailable { .. } => (60.0, "unavailable"),
        FreshnessState::AuthRequired { .. } => (70.0, "auth required"),
        FreshnessState::NotConfigured { .. } => return None,
    };

    let raw_score = if rem <= 0.0 {
        0.0
    } else {
        remaining_component + reset_component + runway_component - weight_penalty - freshness_penalty
    };
    let score = round_1(raw_score.clamp(0.0, 100.0));
    let rem_rounded = round_1(rem);

    let reset_clause = match window.resets_at {
        Some(reset) if reset > now => {
            let mins = (reset - now).num_minutes();
            if mins >= 1440 {
                format!("resets in {}d {}h", mins / 1440, (mins % 1440) / 60)
            } else if mins >= 60 {
                format!("resets in {}h {:02}m", mins / 60, mins % 60)
            } else {
                format!("resets in {mins}m")
            }
        }
        Some(_) => "resetting now".to_string(),
        None => "no reset timer".to_string(),
    };

    let pace_clause = if rem <= 0.0 {
        "exhausted".to_string()
    } else {
        match window.pace_exhaustion(now) {
            Some(eta) => format!("pace ~{}m", eta.num_minutes().max(0)),
            None => "sustainable pace".to_string(),
        }
    };

    let display_name = snapshot.provider.display_name().to_string();
    let reason = format!(
        "{:.0}% left on {} · {reset_clause} · {pace_clause} · {freshness_note}",
        rem_rounded, window.label
    );
    let switch_hint = if rem <= 0.0 {
        format!("Avoid {display_name} until reset")
    } else {
        match &account.freshness {
            FreshnessState::Current => {
                format!("Route {} tasks to {display_name}", task_weight.as_str())
            }
            FreshnessState::Stale { .. } => format!("Verify {display_name} before heavy runs"),
            FreshnessState::RateLimited { .. } => {
                format!("Avoid {display_name} until cooldown expires")
            }
            FreshnessState::AuthRequired { .. } => {
                format!("Re-authenticate {display_name} before use")
            }
            FreshnessState::Unavailable { .. } => {
                format!("{display_name} unreachable; pick another pool")
            }
            FreshnessState::NotConfigured { .. } => format!("Configure {display_name}"),
        }
    };

    Some(BestPoolRecommendation {
        provider: snapshot.provider,
        display_name,
        window_label: window.label.clone(),
        remaining_percent: rem_rounded,
        score,
        reason,
        switch_hint,
    })
}

fn reset_score(window: &QuotaWindow, remaining_pct: f64, now: DateTime<Utc>) -> f64 {
    let Some(reset) = window.resets_at else {
        return 10.0;
    };
    if reset <= now {
        return 20.0;
    }
    let hours_left = (reset - now).num_seconds().max(0) as f64 / 3600.0;

    if remaining_pct >= 25.0 {
        // Favor pools resetting sooner when headroom is comfortable (use it before reset).
        if window.kind.is_session_paced() {
            let t = (hours_left / 24.0).clamp(0.0, 1.0);
            20.0 - 12.0 * t
        } else {
            let t = (hours_left / 168.0).clamp(0.0, 1.0);
            20.0 - 14.0 * t
        }
    } else {
        // Low remaining quota: short reset is much better than a multi-day lockout.
        let t = (hours_left / 48.0).clamp(0.0, 1.0);
        10.0 - 8.0 * t
    }
}

/// For multi-pool providers (Antigravity separates Gemini, Argon, and Claude pools),
/// evaluates the constraining window inside each independent pool family and picks the
/// healthiest family so an exhausted Claude pool does not hide 80%+ Gemini headroom.
fn effective_pool_window(provider: ProviderId, windows: &[QuotaWindow]) -> Option<&QuotaWindow> {
    if provider != ProviderId::Antigravity {
        return constraining_window(windows);
    }
    let families: [&[QuotaKind]; 3] = [
        &[QuotaKind::Session5h, QuotaKind::Weekly7d],
        &[QuotaKind::ArgonWeekly],
        &[QuotaKind::ClaudePool5h, QuotaKind::ClaudePoolWeekly],
    ];
    families
        .iter()
        .filter_map(|kinds| {
            windows
                .iter()
                .filter(|w| kinds.contains(&w.kind))
                .min_by(|a, b| {
                    a.remaining_percent()
                        .total_cmp(&b.remaining_percent())
                        .then_with(|| a.label.cmp(&b.label))
                })
        })
        .max_by(|a, b| {
            a.remaining_percent()
                .total_cmp(&b.remaining_percent())
                .then_with(|| b.label.cmp(&a.label))
        })
        .or_else(|| constraining_window(windows))
}

/// Picks the constraining primary window for a provider account.
/// Secondary auxiliary pools (extra usage / web searches) only participate if no primary window exists.
pub(crate) fn constraining_window(windows: &[QuotaWindow]) -> Option<&QuotaWindow> {
    if windows.is_empty() {
        return None;
    }
    let primary_iter = windows
        .iter()
        .filter(|w| !matches!(w.kind, QuotaKind::ExtraUsage | QuotaKind::WebSearches));
    primary_iter
        .min_by(|a, b| {
            a.remaining_percent()
                .total_cmp(&b.remaining_percent())
                .then_with(|| a.label.cmp(&b.label))
        })
        .or_else(|| {
            windows.iter().min_by(|a, b| {
                a.remaining_percent()
                    .total_cmp(&b.remaining_percent())
                    .then_with(|| a.label.cmp(&b.label))
            })
        })
}

fn compare_recommendations(
    a: &BestPoolRecommendation,
    b: &BestPoolRecommendation,
) -> std::cmp::Ordering {
    a.score
        .total_cmp(&b.score)
        .then_with(|| a.remaining_percent.total_cmp(&b.remaining_percent))
        .then_with(|| b.provider.slug().cmp(a.provider.slug()))
}

fn round_1(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountSnapshot, QuotaWindow};
    use chrono::Duration;

    fn make_snap(
        provider: ProviderId,
        windows: Vec<QuotaWindow>,
        freshness: FreshnessState,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        ProviderSnapshot {
            provider,
            accounts: vec![AccountSnapshot {
                account_id: "default".into(),
                account_label: "Main".into(),
                plan_name: None,
                windows,
                fetched_at: Some(now),
                freshness,
            }],
            active_account_idx: 0,
            refreshing: false,
        }
    }

    #[test]
    fn ranks_healthy_pool_above_stale_rate_limited_and_auth_required() {
        let now = Utc::now();
        let healthy = make_snap(
            ProviderId::ClaudeCode,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                25.0,
                Some(now + Duration::hours(2)),
            )],
            FreshnessState::Current,
            now,
        );
        let stale = make_snap(
            ProviderId::Codex,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                10.0,
                Some(now + Duration::hours(2)),
            )],
            FreshnessState::Stale {
                reason: "timeout".into(),
            },
            now,
        );
        let limited = make_snap(
            ProviderId::Antigravity,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                5.0,
                Some(now + Duration::hours(2)),
            )],
            FreshnessState::RateLimited {
                retry_at: Some(now + Duration::minutes(10)),
            },
            now,
        );
        let auth_err = make_snap(
            ProviderId::Cursor,
            vec![QuotaWindow::new(QuotaKind::Weekly7d, 0.0, None)],
            FreshnessState::AuthRequired {
                message: "expired".into(),
            },
            now,
        );

        let ranked = rank_providers_at(&[auth_err, limited, stale, healthy], TaskWeight::Medium, now);
        assert_eq!(ranked.len(), 4);
        assert_eq!(ranked[0].provider, ProviderId::ClaudeCode);
        assert_eq!(ranked[1].provider, ProviderId::Codex);
        assert_eq!(ranked[2].provider, ProviderId::Antigravity);
        assert_eq!(ranked[3].provider, ProviderId::Cursor);
        assert!(ranked[0].score > ranked[1].score);
        assert!(ranked[1].score > ranked[2].score);
        assert!(ranked[2].score > ranked[3].score);
    }

    #[test]
    fn best_available_skips_rate_limited_and_auth_required() {
        let now = Utc::now();
        let limited = make_snap(
            ProviderId::Antigravity,
            vec![QuotaWindow::new(QuotaKind::Session5h, 10.0, None)],
            FreshnessState::RateLimited {
                retry_at: Some(now + Duration::minutes(5)),
            },
            now,
        );
        let auth = make_snap(
            ProviderId::Codex,
            vec![QuotaWindow::new(QuotaKind::Session5h, 5.0, None)],
            FreshnessState::AuthRequired {
                message: "expired".into(),
            },
            now,
        );
        assert!(best_available_at(&[limited, auth], TaskWeight::Light, now).is_none());
    }

    #[test]
    fn soon_reset_breaks_tie_in_favor_of_expiring_headroom() {
        let now = Utc::now();
        let expiring = make_snap(
            ProviderId::ClaudeCode,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                30.0,
                Some(now + Duration::minutes(40)),
            )],
            FreshnessState::Current,
            now,
        );
        let distant = make_snap(
            ProviderId::Codex,
            vec![QuotaWindow::new(
                QuotaKind::Weekly7d,
                30.0,
                Some(now + Duration::days(6)),
            )],
            FreshnessState::Current,
            now,
        );

        let ranked = rank_providers_at(&[distant, expiring], TaskWeight::Medium, now);
        assert_eq!(ranked[0].provider, ProviderId::ClaudeCode);
        assert!(ranked[0].score > ranked[1].score);
    }

    #[test]
    fn preflight_recommends_switch_when_low_and_better_pool_exists() {
        let now = Utc::now();
        let low = make_snap(
            ProviderId::ClaudeCode,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                90.0,
                Some(now + Duration::hours(3)),
            )],
            FreshnessState::Current,
            now,
        );
        let full = make_snap(
            ProviderId::Codex,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                15.0,
                Some(now + Duration::hours(4)),
            )],
            FreshnessState::Current,
            now,
        );

        let report = check_preflight_at(&[low, full], ProviderId::ClaudeCode, TaskWeight::Heavy, 15, now);
        assert_eq!(report.verdict, PreFlightVerdict::SwitchRecommended);
        assert_eq!(
            report.recommended_alternative.as_ref().map(|a| a.provider),
            Some(ProviderId::Codex)
        );
    }

    #[test]
    fn preflight_allows_healthy_pool_and_soft_brakes_without_alt() {
        let now = Utc::now();
        let healthy = make_snap(
            ProviderId::Antigravity,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                20.0,
                Some(now + Duration::hours(4)),
            )],
            FreshnessState::Current,
            now,
        );
        let allow_report =
            check_preflight_at(&[healthy], ProviderId::Antigravity, TaskWeight::Heavy, 15, now);
        assert_eq!(allow_report.verdict, PreFlightVerdict::Allow);
        assert!(allow_report.recommended_alternative.is_none());

        let solo_low = make_snap(
            ProviderId::Antigravity,
            vec![QuotaWindow::new(
                QuotaKind::Session5h,
                92.0,
                Some(now + Duration::hours(3)),
            )],
            FreshnessState::Current,
            now,
        );
        let brake_report =
            check_preflight_at(&[solo_low], ProviderId::Antigravity, TaskWeight::Medium, 15, now);
        assert_eq!(brake_report.verdict, PreFlightVerdict::SoftBrake);
    }
}
