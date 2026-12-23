use crate::renderer::{D2dEngine, RenderInput, SplashRenderInput};
use brim_core::config::{AppConfig, NotchPlacement, ThemeMode};
use brim_core::model::{
    AccountSnapshot, FreshnessState, NumberMode, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use brim_core::ui::layout::{ActivePage, DesktopWorkArea};
use brim_core::ui::theme::ColorRgba;
use chrono::{DateTime, Duration, Utc};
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
                    account_label: "alex@brim.dev".into(),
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
                account_label: "alex@brim.dev".into(),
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
    let mut engine = D2dEngine::new()?;
    let now = Utc::now();
    let area = DesktopWorkArea::default();
    let snaps = sample_snapshots_full(now);
    let mut generated = Vec::new();

    // 0a. Dark Liquid Glass Startup Splash
    let p0a = out_dir.join("00-brim-splash-dark.png");
    engine.render_splash_to_png(
        &p0a,
        &SplashRenderInput {
            progress: 0.68,
            alpha: 1.0,
            scale: 1.0,
            status: "AI Quota Monitor",
            theme: ThemeMode::Dark,
            system_dark: true,
        },
        96,
    )?;
    generated.push(p0a.display().to_string());

    // 0b. Light Liquid Glass Startup Splash
    let p0b = out_dir.join("00b-brim-splash-light.png");
    engine.render_splash_to_png(
        &p0b,
        &SplashRenderInput {
            progress: 0.68,
            alpha: 1.0,
            scale: 1.0,
            status: "AI Quota Monitor",
            theme: ThemeMode::Light,
            system_dark: false,
        },
        96,
    )?;
    generated.push(p0b.display().to_string());

    // 1. Collapsed Dark Notch (multi-provider)
    let cfg_dark = showcase_config(ThemeMode::Dark, NumberMode::Left);
    let p1 = out_dir.join("01-notch-collapsed-dark.png");
    engine.render_to_png(
        &p1,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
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
        Some(ColorRgba::from_hex(0x1E2633, 1.0)),
    )?;
    generated.push(p1.display().to_string());

    // 2. Hero Dark (multi-provider expanded dark Liquid Glass)
    let p2 = out_dir.join("02-hero-dark.png");
    engine.render_to_png(
        &p2,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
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
        Some(ColorRgba::from_hex(0x1E2633, 1.0)),
    )?;
    generated.push(p2.display().to_string());

    // 3. Hero Light (multi-provider expanded light Liquid Glass, Used mode)
    let cfg_light = showcase_config(ThemeMode::Light, NumberMode::Used);
    let p3 = out_dir.join("03-hero-light.png");
    engine.render_to_png(
        &p3,
        &RenderInput {
            cfg: &cfg_light,
            snapshots: &snaps,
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
        Some(ColorRgba::from_hex(0xCBD5E1, 1.0)),
    )?;
    generated.push(p3.display().to_string());

    // 4. Settings Providers Matrix (all 15 providers)
    let p4 = out_dir.join("04-settings-providers.png");
    engine.render_to_png(
        &p4,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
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
        Some(ColorRgba::from_hex(0x1E2633, 1.0)),
    )?;
    generated.push(p4.display().to_string());

    // 5. Settings General (accounts + behavior + appearance scrolled into view)
    let p5 = out_dir.join("05-settings-general.png");
    engine.render_to_png(
        &p5,
        &RenderInput {
            cfg: &cfg_dark,
            snapshots: &snaps,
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
        Some(ColorRgba::from_hex(0x1E2633, 1.0)),
    )?;
    generated.push(p5.display().to_string());

    // 6. Rate-limited, Stale & Signed-out cards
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
                account_label: "alex@brim.dev".into(),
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

    let p6 = out_dir.join("06-states-stale-signedout.png");
    engine.render_to_png(
        &p6,
        &RenderInput {
            cfg: &cfg_states,
            snapshots: &state_snaps,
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
        Some(ColorRgba::from_hex(0x1E2633, 1.0)),
    )?;
    generated.push(p6.display().to_string());

    Ok(generated)
}
