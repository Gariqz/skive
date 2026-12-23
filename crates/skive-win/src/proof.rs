use crate::renderer::{RenderInput, SkiveEngine, SplashRenderInput};
use chrono::{DateTime, Duration, Utc};
use skive_core::config::{AppConfig, NotchPlacement, ThemeMode};
use skive_core::ledger::SparklineSummary;
use skive_core::model::{
    AccountSnapshot, FreshnessState, NumberMode, ProviderId, ProviderSnapshot, QuotaKind,
    QuotaWindow,
};
use skive_core::ui::layout::{ActivePage, DesktopWorkArea};
use std::path::Path;

pub fn sample_snapshots_full(now: DateTime<Utc>) -> Vec<ProviderSnapshot> {
    vec![
        ProviderSnapshot {
            provider: ProviderId::Antigravity,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![
                AccountSnapshot {
                    account_id: "acc-1".into(),
                    account_label: "alex@skive.dev".into(),
                    plan_name: Some("Google AI Pro".into()),
                    fetched_at: Some(now - Duration::seconds(35)),
                    freshness: FreshnessState::Current,
                    windows: vec![
                        QuotaWindow::new(
                            QuotaKind::Session5h,
                            42.0,
                            Some(now + Duration::minutes(220)),
                        ),
                        QuotaWindow::new(
                            QuotaKind::Weekly7d,
                            64.0,
                            Some(now + Duration::hours(77)),
                        ),
                        QuotaWindow::new(
                            QuotaKind::ArgonWeekly,
                            16.0,
                            Some(now + Duration::hours(112)),
                        ),
                        QuotaWindow::new(
                            QuotaKind::ClaudePool5h,
                            85.0,
                            Some(now + Duration::minutes(195)),
                        ),
                        QuotaWindow::new(
                            QuotaKind::ClaudePoolWeekly,
                            9.0,
                            Some(now + Duration::hours(135)),
                        ),
                    ],
                },
                AccountSnapshot {
                    account_id: "acc-2".into(),
                    account_label: "studio".into(),
                    plan_name: Some("Free".into()),
                    fetched_at: Some(now - Duration::minutes(4)),
                    freshness: FreshnessState::Current,
                    windows: vec![
                        QuotaWindow::new(
                            QuotaKind::Session5h,
                            12.0,
                            Some(now + Duration::hours(4)),
                        ),
                        QuotaWindow::new(
                            QuotaKind::Weekly7d,
                            20.0,
                            Some(now + Duration::days(6)),
                        ),
                    ],
                },
            ],
        },
        ProviderSnapshot {
            provider: ProviderId::ClaudeCode,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![AccountSnapshot {
                account_id: "claude-default".into(),
                account_label: "alex@skive.dev".into(),
                plan_name: Some("Claude Max".into()),
                fetched_at: Some(now - Duration::seconds(28)),
                freshness: FreshnessState::Current,
                windows: vec![
                    QuotaWindow::new(
                        QuotaKind::Session5h,
                        28.0,
                        Some(now + Duration::minutes(190)),
                    ),
                    QuotaWindow::new(
                        QuotaKind::Weekly7d,
                        46.0,
                        Some(now + Duration::hours(92)),
                    ),
                    QuotaWindow::new(
                        QuotaKind::SonnetWeekly,
                        18.0,
                        Some(now + Duration::hours(92)),
                    ),
                    QuotaWindow::new(QuotaKind::ExtraUsage, 37.0, None)
                        .with_detail("$18.40 / $50"),
                ],
            }],
        },
        ProviderSnapshot {
            provider: ProviderId::Codex,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![AccountSnapshot {
                account_id: "codex-default".into(),
                account_label: "ChatGPT Pro".into(),
                plan_name: Some("Pro".into()),
                fetched_at: Some(now - Duration::seconds(42)),
                freshness: FreshnessState::Current,
                windows: vec![
                    QuotaWindow::new(
                        QuotaKind::Session5h,
                        16.0,
                        Some(now + Duration::minutes(245)),
                    ),
                    QuotaWindow::new(
                        QuotaKind::Weekly7d,
                        34.0,
                        Some(now + Duration::hours(118)),
                    ),
                ],
            }],
        },
        ProviderSnapshot {
            provider: ProviderId::GitHubCopilot,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![AccountSnapshot {
                account_id: "copilot-default".into(),
                account_label: "Copilot Pro".into(),
                plan_name: Some("Pro".into()),
                fetched_at: Some(now - Duration::minutes(1)),
                freshness: FreshnessState::Current,
                windows: vec![
                    QuotaWindow::new(QuotaKind::Credits, 34.0, Some(now + Duration::days(12)))
                        .with_detail("198 / 300 left"),
                    QuotaWindow::new(
                        QuotaKind::Weekly7d,
                        19.0,
                        Some(now + Duration::hours(120)),
                    ),
                ],
            }],
        },
        ProviderSnapshot {
            provider: ProviderId::Cursor,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![AccountSnapshot {
                account_id: "cursor-default".into(),
                account_label: "Cursor Pro".into(),
                plan_name: Some("Pro".into()),
                fetched_at: Some(now - Duration::minutes(2)),
                freshness: FreshnessState::Current,
                windows: vec![
                    QuotaWindow::new(
                        QuotaKind::Weekly7d,
                        51.0,
                        Some(now + Duration::days(9)),
                    ),
                    QuotaWindow::new(QuotaKind::ExtraUsage, 31.0, None)
                        .with_detail("$6.20 / $20"),
                ],
            }],
        },
    ]
}

fn sample_sparklines() -> Vec<SparklineSummary> {
    vec![
        SparklineSummary {
            provider: ProviderId::Antigravity,
            points: vec![12.0, 18.0, 21.0, 25.0, 29.0, 34.0, 38.0, 42.0],
            burn_rate_per_hour: Some(14.5),
            depletion_eta_mins: Some(142),
            deficit_mins: Some(38),
        },
        SparklineSummary {
            provider: ProviderId::ClaudeCode,
            points: vec![8.0, 11.0, 14.0, 15.0, 19.0, 23.0, 25.0, 28.0],
            burn_rate_per_hour: Some(7.2),
            depletion_eta_mins: None,
            deficit_mins: None,
        },
        SparklineSummary {
            provider: ProviderId::Codex,
            points: vec![4.0, 6.0, 7.0, 10.0, 11.0, 13.0, 15.0, 16.0],
            burn_rate_per_hour: Some(4.1),
            depletion_eta_mins: None,
            deficit_mins: None,
        },
    ]
}

fn showcase_config(theme: ThemeMode, number_mode: NumberMode) -> AppConfig {
    let mut cfg = AppConfig::default();
    cfg.placement = NotchPlacement::NotchTopCenter;
    cfg.theme = theme;
    cfg.number_mode = number_mode;
    for id in [
        ProviderId::Antigravity,
        ProviderId::ClaudeCode,
        ProviderId::Codex,
        ProviderId::GitHubCopilot,
        ProviderId::Cursor,
    ] {
        cfg.provider_pref_mut(id).enabled = true;
    }
    cfg.provider_pref_mut(ProviderId::Antigravity).show_in_notch = true;
    cfg.provider_pref_mut(ProviderId::ClaudeCode).show_in_notch = true;
    cfg.provider_pref_mut(ProviderId::Codex).show_in_notch = true;
    cfg
}

pub fn render_all_proofs(out_dir: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create proofs dir: {e}"))?;
    let mut engine = SkiveEngine::new();
    let now = Utc::now();
    let area = DesktopWorkArea::default();
    let snaps = sample_snapshots_full(now);
    let sparks = sample_sparklines();
    let mut generated = Vec::new();

    // 00. Dark Liquid Glass Splash
    let p0a = out_dir.join("00-skive-splash-dark.png");
    engine.render_splash_to_png(
        &p0a,
        &SplashRenderInput {
            progress: 0.72,
            alpha: 1.0,
            scale: 1.0,
            status: "AI Quota Meter",
            theme: ThemeMode::Dark,
            system_dark: true,
        },
        96,
    )?;
    generated.push(p0a.display().to_string());

    // 00b. Light Liquid Glass Splash
    let p0b = out_dir.join("00-skive-splash-light.png");
    engine.render_splash_to_png(
        &p0b,
        &SplashRenderInput {
            progress: 0.72,
            alpha: 1.0,
            scale: 1.0,
            status: "AI Quota Meter",
            theme: ThemeMode::Light,
            system_dark: false,
        },
        96,
    )?;
    generated.push(p0b.display().to_string());

    // 01. Collapsed Dark Notch
    let cfg_dark = showcase_config(ThemeMode::Dark, NumberMode::Left);
    let p1 = out_dir.join("01-notch-collapsed-dark.png");
    engine.render_to_png(
        &p1,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
            sparklines: &sparks,
            page: ActivePage::Overview,
            expand_phase: 0.0,
            mode_thumb: 0.0,
            spin_rad: 0.0,
            scroll_y: 0.0,
            pinned: false,
            oauth_pending: false,
            oauth_error: None,
            hover_action: None,
            pressed_action: None,
            system_dark: true,
            now,
            area,
        },
        96,
    )?;
    generated.push(p1.display().to_string());

    // 02. Expanded Island Dark (Overview with sparklines & best-pool badge)
    let p2 = out_dir.join("02-island-expanded-dark.png");
    engine.render_to_png(
        &p2,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
            sparklines: &sparks,
            page: ActivePage::Overview,
            expand_phase: 1.0,
            mode_thumb: 0.0,
            spin_rad: 0.0,
            scroll_y: 0.0,
            pinned: false,
            oauth_pending: false,
            oauth_error: None,
            hover_action: None,
            pressed_action: None,
            system_dark: true,
            now,
            area,
        },
        96,
    )?;
    generated.push(p2.display().to_string());

    // 03. Expanded Island Light (Used mode)
    let cfg_light = showcase_config(ThemeMode::Light, NumberMode::Used);
    let p3 = out_dir.join("03-island-expanded-light.png");
    engine.render_to_png(
        &p3,
        &RenderInput {
            cfg: &cfg_light,
            snapshots: &snaps,
            sparklines: &sparks,
            page: ActivePage::Overview,
            expand_phase: 1.0,
            mode_thumb: 1.0,
            spin_rad: 0.0,
            scroll_y: 0.0,
            pinned: true,
            oauth_pending: false,
            oauth_error: None,
            hover_action: None,
            pressed_action: None,
            system_dark: false,
            now,
            area,
        },
        96,
    )?;
    generated.push(p3.display().to_string());

    // 04. Settings Providers Matrix (all 15 providers)
    let p4 = out_dir.join("04-island-settings-providers.png");
    engine.render_to_png(
        &p4,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
            sparklines: &sparks,
            page: ActivePage::Settings,
            expand_phase: 1.0,
            mode_thumb: 0.0,
            spin_rad: 0.0,
            scroll_y: 0.0,
            pinned: false,
            oauth_pending: false,
            oauth_error: None,
            hover_action: None,
            pressed_action: None,
            system_dark: true,
            now,
            area,
        },
        96,
    )?;
    generated.push(p4.display().to_string());

    // 04b. Settings Behavior (Numbers, Position, Refresh, Theme, Alerts, Skip splash, Monitor, Hotkey)
    let p4b = out_dir.join("04b-island-settings-behavior.png");
    engine.render_to_png(
        &p4b,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
            sparklines: &sparks,
            page: ActivePage::Settings,
            expand_phase: 1.0,
            mode_thumb: 0.0,
            spin_rad: 0.0,
            scroll_y: 9999.0,
            pinned: false,
            oauth_pending: false,
            oauth_error: None,
            hover_action: None,
            pressed_action: None,
            system_dark: true,
            now,
            area,
        },
        96,
    )?;
    generated.push(p4b.display().to_string());

    // 05. Rate-limited, Stale & Signed-out cards
    let mut cfg_states = AppConfig::default();
    cfg_states.provider_pref_mut(ProviderId::Antigravity).enabled = true;
    cfg_states.provider_pref_mut(ProviderId::ClaudeCode).enabled = true;
    cfg_states.provider_pref_mut(ProviderId::Codex).enabled = true;
    cfg_states.provider_pref_mut(ProviderId::GitHubCopilot).enabled = false;

    let state_snaps = vec![
        ProviderSnapshot {
            provider: ProviderId::Antigravity,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![AccountSnapshot {
                account_id: "unconfigured".into(),
                account_label: "Not signed in".into(),
                plan_name: None,
                windows: Vec::new(),
                fetched_at: None,
                freshness: FreshnessState::NotConfigured {
                    hint: "Connect your Google account (read-only) to load Gemini 5h, Weekly, Argon & Claude quotas.".into(),
                },
            }],
        },
        ProviderSnapshot {
            provider: ProviderId::ClaudeCode,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![AccountSnapshot {
                account_id: "claude-rl".into(),
                account_label: "alex@skive.dev".into(),
                plan_name: Some("Claude Max".into()),
                fetched_at: Some(now - Duration::minutes(6)),
                freshness: FreshnessState::RateLimited {
                    retry_at: Some(now + Duration::minutes(4)),
                },
                windows: vec![
                    QuotaWindow::new(
                        QuotaKind::Session5h,
                        54.0,
                        Some(now + Duration::minutes(160)),
                    ),
                    QuotaWindow::new(
                        QuotaKind::Weekly7d,
                        72.0,
                        Some(now + Duration::hours(64)),
                    ),
                ],
            }],
        },
        ProviderSnapshot {
            provider: ProviderId::Codex,
            active_account_idx: 0,
            refreshing: false,
            accounts: vec![AccountSnapshot {
                account_id: "codex-stale".into(),
                account_label: "Codex".into(),
                plan_name: Some("Pro".into()),
                fetched_at: Some(now - Duration::minutes(18)),
                freshness: FreshnessState::Stale {
                    reason: "Host unreachable · showing cached quota".into(),
                },
                windows: vec![
                    QuotaWindow::new(
                        QuotaKind::Session5h,
                        38.0,
                        Some(now + Duration::minutes(190)),
                    ),
                    QuotaWindow::new(
                        QuotaKind::Weekly7d,
                        65.0,
                        Some(now + Duration::hours(96)),
                    ),
                ],
            }],
        },
    ];

    let p5 = out_dir.join("05-island-states-stale-signedout.png");
    engine.render_to_png(
        &p5,
        &RenderInput {
            cfg: &cfg_states,
            snapshots: &state_snaps,
            sparklines: &[],
            page: ActivePage::Overview,
            expand_phase: 1.0,
            mode_thumb: 0.0,
            spin_rad: 0.0,
            scroll_y: 0.0,
            pinned: false,
            oauth_pending: false,
            oauth_error: None,
            hover_action: None,
            pressed_action: None,
            system_dark: true,
            now,
            area,
        },
        96,
    )?;
    generated.push(p5.display().to_string());

    Ok(generated)
}
