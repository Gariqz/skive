use crate::config::{AppConfig, NotchPlacement, ThemeMode};
use crate::model::{FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow};
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePage {
    Overview,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn zero() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }

    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
            w: a.w + (b.w - a.w) * t,
            h: a.h + (b.h - a.h) * t,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitAction {
    CollapsedNotch,
    ModeLeft,
    ModeUsed,
    Refresh,
    OpenSettings,
    BackToOverview,
    TogglePin,
    SignInGoogle,
    CancelSignIn,
    SelectAccount(ProviderId, usize),
    RemoveAccount(usize),
    ToggleProviderEnabled(ProviderId),
    ToggleProviderInNotch(ProviderId),
    TogglePinnedWindow(ProviderId, QuotaKind),
    SetPlacement(NotchPlacement),
    SetTheme(ThemeMode),
    CycleRefreshMinutes,
    ToggleHoverExpand,
    ToggleHideFullscreen,
    ToggleLaunchLogin,
    ToggleAlerts,
    ToggleSkipSplash,
    CycleMonitorTarget,
    CycleGlobalHotkey,
    QuitApp,
}

#[derive(Debug, Clone)]
pub struct HitTarget {
    pub rect: RectF,
    pub action: HitAction,
}

#[derive(Debug, Clone, Copy)]
pub struct DesktopWorkArea {
    pub screen_w_dip: f32,
    pub screen_h_dip: f32,
    pub work_top_dip: f32,
    pub work_left_dip: f32,
    pub work_right_dip: f32,
}

impl Default for DesktopWorkArea {
    fn default() -> Self {
        Self {
            screen_w_dip: 1920.0,
            screen_h_dip: 1080.0,
            work_top_dip: 28.0,
            work_left_dip: 0.0,
            work_right_dip: 1920.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CollapsedNotchEntry<'a> {
    pub provider: ProviderId,
    pub window: &'a QuotaWindow,
    pub show_provider_logo: bool,
}

#[derive(Debug, Clone)]
pub struct OverviewCardLayout {
    pub provider: ProviderId,
    pub rect: RectF,
    pub show_account_tabs: bool,
    pub account_seg_rect: Option<RectF>,
    pub account_tab_rects: Vec<(usize, RectF)>,
    pub add_acc_rect: Option<RectF>,
    pub windows_y_start: f32,
    pub status_strip_rect: Option<RectF>,
    pub sign_in_btn: Option<RectF>,
}

#[derive(Debug, Clone)]
pub struct SettingsRowLayout {
    pub provider: ProviderId,
    pub rect: RectF,
    pub track_switch_rect: RectF,
    pub notch_switch_rect: RectF,
    pub window_checks: Vec<(QuotaKind, RectF, &'static str)>,
}

#[derive(Debug, Clone)]
pub struct SettingsLayoutInfo {
    pub providers_heading_y: f32,
    pub providers_box_rect: RectF,
    pub providers_table_header_y: f32,
    pub accounts_heading_y: f32,
    pub accounts_box_rect: RectF,
    pub account_row_rects: Vec<(usize, RectF, RectF)>,
    pub add_account_row_rect: RectF,
    pub general_heading_y: f32,
    pub general_box_rect: RectF,
    pub numbers_seg_rect: RectF,
    pub placement_seg_rect: RectF,
    pub refresh_btn_rect: RectF,
    pub theme_seg_rect: RectF,
    pub hover_switch_rect: RectF,
    pub fullscreen_switch_rect: RectF,
    pub login_switch_rect: RectF,
    pub alerts_switch_rect: RectF,
    pub skip_splash_switch_rect: RectF,
    pub monitor_btn_rect: RectF,
    pub hotkey_btn_rect: RectF,
}

#[derive(Debug, Clone)]
pub struct ComputedLayout {
    pub host_w: f32,
    pub host_h: f32,
    pub collapsed_rect: RectF,
    pub expanded_rect: RectF,
    pub current_rect: RectF,
    pub is_notch_attached: bool,
    pub header_rect: RectF,
    pub content_clip_rect: RectF,
    pub footer_rect: RectF,
    pub footer_bar_rect: RectF,
    pub footer_capsule_rect: Option<RectF>,
    pub quit_btn_rect: Option<RectF>,
    pub mode_seg_rect: RectF,
    pub max_scroll: f32,
    pub content_total_h: f32,
    pub hits: Vec<HitTarget>,
    pub settings_rows: Vec<SettingsRowLayout>,
    pub settings_info: Option<SettingsLayoutInfo>,
    pub overview_cards: Vec<OverviewCardLayout>,
}

pub const OUTER_PAD: f32 = 10.0;
pub const HEADER_H: f32 = 42.0;
pub const FOOTER_H: f32 = 50.0;
pub const EXPANDED_W: f32 = 392.0;
pub const MAX_EXPANDED_H: f32 = 588.0;
pub const EAR_R: f32 = 10.0;
pub const SHADOW_PAD: f32 = 10.0;
pub const QUOTA_ROW_H: f32 = 66.0;

/// Selects up to 3 providers whose `enabled && show_in_notch`.
/// - If >1 notch provider has live windows: shows the first pinned window per provider (up to 3).
/// - If 1 notch provider has live windows: shows up to 3 pinned windows for that provider.
pub fn collapsed_notch_entries<'a>(
    cfg: &AppConfig,
    snapshots: &'a [ProviderSnapshot],
) -> Vec<CollapsedNotchEntry<'a>> {
    let mut active: Vec<(&crate::config::ProviderPref, &'a crate::model::AccountSnapshot)> =
        Vec::new();
    for pref in &cfg.providers {
        if !pref.enabled || !pref.show_in_notch {
            continue;
        }
        if let Some(acc) = snapshots
            .iter()
            .find(|s| s.provider == pref.id)
            .and_then(|s| s.active_account())
        {
            if !acc.windows.is_empty() {
                active.push((pref, acc));
                if active.len() == 3 {
                    break;
                }
            }
        }
    }

    if active.is_empty() {
        return Vec::new();
    }

    if active.len() == 1 {
        let (pref, acc) = active[0];
        let mut chosen: Vec<&'a QuotaWindow> = Vec::new();
        for kind in &pref.pinned_windows {
            if let Some(w) = acc.windows.iter().find(|w| w.kind == *kind) {
                if !chosen.iter().any(|c| c.kind == w.kind) {
                    chosen.push(w);
                    if chosen.len() == 3 {
                        break;
                    }
                }
            }
        }
        if chosen.is_empty() {
            chosen.extend(acc.windows.iter().take(2));
        }
        return chosen
            .into_iter()
            .enumerate()
            .map(|(i, window)| CollapsedNotchEntry {
                provider: pref.id,
                window,
                show_provider_logo: i == 0,
            })
            .collect();
    }

    let mut out = Vec::with_capacity(active.len());
    for (pref, acc) in active {
        let win = pref
            .pinned_windows
            .iter()
            .find_map(|k| acc.windows.iter().find(|w| w.kind == *k))
            .or_else(|| acc.windows.first());
        if let Some(window) = win {
            out.push(CollapsedNotchEntry {
                provider: pref.id,
                window,
                show_provider_logo: true,
            });
        }
    }
    out
}

pub fn collapsed_pinned_windows<'a>(
    cfg: &AppConfig,
    snapshots: &'a [ProviderSnapshot],
) -> Vec<&'a QuotaWindow> {
    collapsed_notch_entries(cfg, snapshots)
        .into_iter()
        .map(|e| e.window)
        .collect()
}

pub fn collapsed_item_width(w: &QuotaWindow, now: DateTime<Utc>) -> f32 {
    // Micro superscript label (16) + gap (3) + tabular proportional pct (33) + optional hourglass (13)
    let base = 52.0;
    if w.pace_exhaustion(now).is_some() {
        base + 13.0
    } else {
        base
    }
}

pub fn collapsed_width_for(
    cfg: &AppConfig,
    snapshots: &[ProviderSnapshot],
    now: DateTime<Utc>,
) -> f32 {
    let entries = collapsed_notch_entries(cfg, snapshots);
    if entries.is_empty() {
        return 156.0;
    }
    let is_multi_provider = entries.iter().filter(|e| e.show_provider_logo).count() > 1;
    let sep_w = (entries.len().saturating_sub(1) as f32) * 12.0;
    let body_w: f32 = if is_multi_provider {
        entries
            .iter()
            .map(|e| {
                let logo_w = if e.show_provider_logo { 18.0 } else { 0.0 };
                logo_w + collapsed_item_width(e.window, now)
            })
            .sum()
    } else {
        let items_w: f32 = entries
            .iter()
            .map(|e| collapsed_item_width(e.window, now))
            .sum();
        22.0 + items_w
    };
    (14.0 + body_w + sep_w + 14.0).clamp(124.0, 320.0)
}

pub fn collapsed_height_for(cfg: &AppConfig, area: DesktopWorkArea) -> f32 {
    match cfg.placement {
        NotchPlacement::NotchTopCenter => {
            if area.work_top_dip >= 22.0 {
                area.work_top_dip.clamp(24.0, 36.0)
            } else {
                30.0
            }
        }
        _ => 30.0,
    }
}

fn short_window_checkbox_label(kind: QuotaKind) -> &'static str {
    match kind {
        QuotaKind::Session5h => "Session 5h",
        QuotaKind::Weekly7d => "Weekly",
        QuotaKind::ArgonWeekly => "Argon",
        QuotaKind::ClaudePool5h => "Claude 5h",
        QuotaKind::ClaudePoolWeekly => "Claude 7d",
        QuotaKind::SonnetWeekly => "Sonnet 7d",
        QuotaKind::FableWeekly => "Fable 7d",
        QuotaKind::Spark5h => "Spark 5h",
        QuotaKind::SparkWeekly => "Spark 7d",
        QuotaKind::Credits => "Credits",
        QuotaKind::ExtraUsage => "Extra",
        QuotaKind::Daily => "Daily",
        QuotaKind::WebSearches => "Searches",
        QuotaKind::Balance => "Balance",
    }
}

pub fn compute_layout(
    cfg: &AppConfig,
    snapshots: &[ProviderSnapshot],
    page: ActivePage,
    phase: f32,
    scroll_y: f32,
    area: DesktopWorkArea,
    oauth_pending: bool,
) -> ComputedLayout {
    compute_layout_at(
        cfg,
        snapshots,
        page,
        phase,
        scroll_y,
        area,
        oauth_pending,
        Utc::now(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compute_layout_at(
    cfg: &AppConfig,
    snapshots: &[ProviderSnapshot],
    page: ActivePage,
    phase: f32,
    scroll_y: f32,
    area: DesktopWorkArea,
    oauth_pending: bool,
    now: DateTime<Utc>,
) -> ComputedLayout {
    let cw = collapsed_width_for(cfg, snapshots, now);
    let ch = collapsed_height_for(cfg, area);
    let is_notch_attached = cfg.placement == NotchPlacement::NotchTopCenter;

    let side_margin = if is_notch_attached { EAR_R } else { 0.0 };
    let host_w = EXPANDED_W + side_margin * 2.0;
    let inner_x = side_margin + OUTER_PAD;
    let inner_w = EXPANDED_W - OUTER_PAD * 2.0; // 372px

    let mut overview_cards = Vec::new();
    let mut settings_rows = Vec::new();
    let mut settings_info = None;
    let mut hits = Vec::new();

    let mode_seg_rect = RectF::new(side_margin + EXPANDED_W - 14.0 - 104.0, 9.0, 104.0, 24.0);

    let content_h = match page {
        ActivePage::Overview => {
            let mut y = 4.0f32;
            let mut rendered_any = false;
            for pref in &cfg.providers {
                if !pref.enabled {
                    continue;
                }
                rendered_any = true;
                let snap = snapshots.iter().find(|s| s.provider == pref.id);
                let acc = snap.and_then(|s| s.active_account());

                let has_configured = snap
                    .map(|s| {
                        !s.accounts.is_empty()
                            && !matches!(
                                s.accounts[0].freshness,
                                FreshnessState::NotConfigured { .. }
                            )
                    })
                    .unwrap_or(false);
                let show_tabs = if pref.id == ProviderId::Antigravity {
                    has_configured
                } else {
                    snap.map(|s| s.accounts.len() > 1).unwrap_or(false)
                };
                let tab_h = if show_tabs { 32.0 } else { 0.0 };

                let card_top = y;
                let card_header_h = 38.0;
                let windows_count = acc.map(|a| a.windows.len()).unwrap_or(0);
                let has_status_strip = windows_count > 0
                    && acc
                        .map(|a| {
                            matches!(
                                a.freshness,
                                FreshnessState::Stale { .. } | FreshnessState::RateLimited { .. }
                            )
                        })
                        .unwrap_or(false);
                let status_strip_h = if has_status_strip { 24.0 } else { 0.0 };

                let body_h = if windows_count > 0 {
                    let grid_rows = (windows_count + 1) / 2;
                    (grid_rows as f32) * QUOTA_ROW_H + 6.0 + status_strip_h
                } else if pref.id == ProviderId::Antigravity {
                    102.0
                } else {
                    48.0
                };

                let card_h = card_header_h + tab_h + body_h;
                let card_rect = RectF::new(inner_x, card_top, inner_w, card_h);

                let mut account_tab_rects = Vec::new();
                let mut account_seg_rect = None;
                let mut add_acc_rect = None;
                if show_tabs {
                    let ty = card_top + card_header_h;
                    let has_add = pref.id == ProviderId::Antigravity;
                    let seg_w = if has_add {
                        inner_w - 24.0 - 24.0 - 8.0
                    } else {
                        inner_w - 24.0
                    };
                    let seg_r = RectF::new(inner_x + 12.0, ty, seg_w, 24.0);
                    account_seg_rect = Some(seg_r);
                    if let Some(s) = snap {
                        let max_tabs = s.accounts.len().min(3).max(1);
                        let each_w = seg_w / max_tabs as f32;
                        for idx in 0..max_tabs {
                            account_tab_rects.push((
                                idx,
                                RectF::new(seg_r.x + (idx as f32) * each_w, ty, each_w, 24.0),
                            ));
                        }
                        if has_add {
                            add_acc_rect = Some(RectF::new(seg_r.right() + 8.0, ty, 24.0, 24.0));
                        }
                    }
                }

                let win_start = card_top + card_header_h + tab_h + 2.0;
                let status_strip_rect = if has_status_strip {
                    Some(RectF::new(
                        inner_x + 12.0,
                        card_top + card_h - 26.0,
                        inner_w - 24.0,
                        20.0,
                    ))
                } else {
                    None
                };
                let sign_in_btn = if pref.id == ProviderId::Antigravity && windows_count == 0 {
                    Some(RectF::new(
                        inner_x + 14.0,
                        card_top + card_header_h + tab_h + 52.0,
                        inner_w - 28.0,
                        34.0,
                    ))
                } else {
                    None
                };

                overview_cards.push(OverviewCardLayout {
                    provider: pref.id,
                    rect: card_rect,
                    show_account_tabs: show_tabs,
                    account_seg_rect,
                    account_tab_rects,
                    add_acc_rect,
                    windows_y_start: win_start,
                    status_strip_rect,
                    sign_in_btn,
                });
                y += card_h + 8.0;
            }
            if !rendered_any {
                y += 110.0;
            }
            y
        }
        ActivePage::Settings => {
            let mut y = 4.0f32;

            // --- Section 1: Unified Providers Liquid Glass Table (all 15 providers) ---
            let providers_heading_y = y;
            y += 24.0;
            let providers_box_top = y;
            let providers_table_header_y = y;
            y += 28.0; // Column header: Provider | Track | Notch

            let track_x = inner_x + 244.0;
            let notch_x = inner_x + 318.0;

            for pref in &cfg.providers {
                let supported = pref.id.supported_windows();
                let show_checks = pref.enabled && !supported.is_empty();
                let check_rows = if show_checks {
                    (supported.len() + 2) / 3
                } else {
                    0
                };
                let row_h = match check_rows {
                    0 => 42.0,
                    1 => 62.0,
                    _ => 82.0,
                };
                let r = RectF::new(inner_x, y, inner_w, row_h);
                let track_switch_rect = RectF::new(track_x, r.y + 11.5, 34.0, 19.0);
                let notch_switch_rect = RectF::new(notch_x, r.y + 11.5, 34.0, 19.0);

                let mut window_checks = Vec::new();
                if show_checks {
                    let base_x = inner_x + 40.0;
                    let col_xs = [base_x, base_x + 102.0, base_x + 204.0];
                    let col_ws = [96.0, 96.0, 102.0];
                    let row_ys = [r.y + 39.0, r.y + 59.0];
                    for (idx, &kind) in supported.iter().take(6).enumerate() {
                        let col = idx % 3;
                        let row_idx = idx / 3;
                        window_checks.push((
                            kind,
                            RectF::new(col_xs[col], row_ys[row_idx], col_ws[col], 18.0),
                            short_window_checkbox_label(kind),
                        ));
                    }
                }

                settings_rows.push(SettingsRowLayout {
                    provider: pref.id,
                    rect: r,
                    track_switch_rect,
                    notch_switch_rect,
                    window_checks,
                });
                y += row_h;
            }
            let providers_box_rect =
                RectF::new(inner_x, providers_box_top, inner_w, y - providers_box_top);
            y += 14.0;

            // --- Section 2: Unified Accounts Glass Group ---
            let accounts_heading_y = y;
            y += 24.0;
            let accounts_box_top = y;
            let acc_count = snapshots
                .iter()
                .find(|s| s.provider == ProviderId::Antigravity)
                .map(|s| {
                    s.accounts
                        .iter()
                        .filter(|a| !matches!(a.freshness, FreshnessState::NotConfigured { .. }))
                        .count()
                })
                .unwrap_or(0);
            let mut account_row_rects = Vec::new();
            for idx in 0..acc_count {
                let row_r = RectF::new(inner_x, y, inner_w, 38.0);
                let rm_r = RectF::new(inner_x + inner_w - 72.0, y + 7.0, 60.0, 24.0);
                account_row_rects.push((idx, row_r, rm_r));
                y += 38.0;
            }
            let add_account_row_rect = RectF::new(inner_x, y, inner_w, 38.0);
            y += 38.0;
            let accounts_box_rect =
                RectF::new(inner_x, accounts_box_top, inner_w, y - accounts_box_top);
            y += 14.0;

            // --- Section 3: Unified General Glass Group ---
            let general_heading_y = y;
            y += 24.0;
            let general_box_top = y;

            let numbers_seg_rect = RectF::new(inner_x + inner_w - 116.0, y + 7.0, 104.0, 24.0);
            y += 38.0;

            let placement_seg_rect = RectF::new(inner_x + inner_w - 236.0, y + 7.0, 224.0, 24.0);
            y += 38.0;

            let refresh_btn_rect = RectF::new(inner_x + inner_w - 156.0, y + 7.0, 144.0, 24.0);
            y += 38.0;

            let theme_seg_rect = RectF::new(inner_x + inner_w - 168.0, y + 7.0, 156.0, 24.0);
            y += 38.0;

            let hover_switch_rect = RectF::new(inner_x + inner_w - 46.0, y + 8.5, 34.0, 19.0);
            y += 36.0;
            let fullscreen_switch_rect = RectF::new(inner_x + inner_w - 46.0, y + 8.5, 34.0, 19.0);
            y += 36.0;
            let login_switch_rect = RectF::new(inner_x + inner_w - 46.0, y + 8.5, 34.0, 19.0);
            y += 36.0;
            let alerts_switch_rect = RectF::new(inner_x + inner_w - 46.0, y + 8.5, 34.0, 19.0);
            y += 36.0;
            let skip_splash_switch_rect = RectF::new(inner_x + inner_w - 46.0, y + 8.5, 34.0, 19.0);
            y += 36.0;
            let monitor_btn_rect = RectF::new(inner_x + inner_w - 156.0, y + 7.0, 144.0, 24.0);
            y += 38.0;
            let hotkey_btn_rect = RectF::new(inner_x + inner_w - 156.0, y + 7.0, 144.0, 24.0);
            y += 38.0;

            let general_box_rect =
                RectF::new(inner_x, general_box_top, inner_w, y - general_box_top);
            y += 8.0;

            settings_info = Some(SettingsLayoutInfo {
                providers_heading_y,
                providers_box_rect,
                providers_table_header_y,
                accounts_heading_y,
                accounts_box_rect,
                account_row_rects,
                add_account_row_rect,
                general_heading_y,
                general_box_rect,
                numbers_seg_rect,
                placement_seg_rect,
                refresh_btn_rect,
                theme_seg_rect,
                hover_switch_rect,
                fullscreen_switch_rect,
                login_switch_rect,
                alerts_switch_rect,
                skip_splash_switch_rect,
                monitor_btn_rect,
                hotkey_btn_rect,
            });
            y
        }
    };

    let expanded_h = (HEADER_H + content_h + FOOTER_H).clamp(192.0, MAX_EXPANDED_H);
    let max_scroll = (content_h - (expanded_h - HEADER_H - FOOTER_H)).max(0.0);
    let clamped_scroll = scroll_y.clamp(0.0, max_scroll);

    let collapsed_x = (host_w - cw) * 0.5;
    let collapsed_rect = RectF::new(collapsed_x, 0.0, cw, ch);
    let expanded_rect = RectF::new(side_margin, 0.0, EXPANDED_W, expanded_h);
    let current_rect = RectF::lerp(collapsed_rect, expanded_rect, phase);

    let header_rect = RectF::new(side_margin, 0.0, EXPANDED_W, HEADER_H);
    let content_clip_rect = RectF::new(
        side_margin,
        HEADER_H,
        EXPANDED_W,
        expanded_h - HEADER_H - FOOTER_H,
    );
    let footer_rect = RectF::new(side_margin, expanded_h - FOOTER_H, EXPANDED_W, FOOTER_H);
    let footer_bar_rect = RectF::new(side_margin + 10.0, expanded_h - 44.0, inner_w, 36.0);

    let mut footer_capsule_rect = None;
    let mut quit_btn_rect = None;

    if phase < 0.25 {
        hits.push(HitTarget {
            rect: current_rect,
            action: HitAction::CollapsedNotch,
        });
    } else if page == ActivePage::Overview {
        hits.push(HitTarget {
            rect: RectF::new(side_margin + 10.0, 0.0, 140.0, HEADER_H),
            action: HitAction::CollapsedNotch,
        });

        let half_w = mode_seg_rect.w * 0.5;
        hits.push(HitTarget {
            rect: RectF::new(mode_seg_rect.x, mode_seg_rect.y, half_w, mode_seg_rect.h),
            action: HitAction::ModeLeft,
        });
        hits.push(HitTarget {
            rect: RectF::new(
                mode_seg_rect.x + half_w,
                mode_seg_rect.y,
                half_w,
                mode_seg_rect.h,
            ),
            action: HitAction::ModeUsed,
        });

        let cap_r = RectF::new(
            footer_bar_rect.right() - 6.0 - 88.0,
            footer_bar_rect.y + 5.0,
            88.0,
            26.0,
        );
        footer_capsule_rect = Some(cap_r);
        hits.push(HitTarget {
            rect: RectF::new(cap_r.x + 2.0, cap_r.y, 28.0, cap_r.h),
            action: HitAction::Refresh,
        });
        hits.push(HitTarget {
            rect: RectF::new(cap_r.x + 30.0, cap_r.y, 28.0, cap_r.h),
            action: HitAction::TogglePin,
        });
        hits.push(HitTarget {
            rect: RectF::new(cap_r.x + 58.0, cap_r.y, 28.0, cap_r.h),
            action: HitAction::OpenSettings,
        });

        let dy = HEADER_H - clamped_scroll;
        for card in &overview_cards {
            for (idx, r) in &card.account_tab_rects {
                let adj = RectF::new(r.x, r.y + dy, r.w, r.h);
                if adj.bottom() >= HEADER_H && adj.y <= content_clip_rect.bottom() {
                    hits.push(HitTarget {
                        rect: adj,
                        action: HitAction::SelectAccount(card.provider, *idx),
                    });
                }
            }
            if let Some(add_r) = card.add_acc_rect {
                let adj = RectF::new(add_r.x, add_r.y + dy, add_r.w, add_r.h);
                if adj.bottom() >= HEADER_H && adj.y <= content_clip_rect.bottom() {
                    hits.push(HitTarget {
                        rect: adj,
                        action: if oauth_pending {
                            HitAction::CancelSignIn
                        } else {
                            HitAction::SignInGoogle
                        },
                    });
                }
            }
            if let Some(btn) = card.sign_in_btn {
                let adj = RectF::new(btn.x, btn.y + dy, btn.w, btn.h);
                if adj.bottom() >= HEADER_H && adj.y <= content_clip_rect.bottom() {
                    hits.push(HitTarget {
                        rect: adj,
                        action: if oauth_pending {
                            HitAction::CancelSignIn
                        } else {
                            HitAction::SignInGoogle
                        },
                    });
                }
            }
        }
    } else if let Some(si) = &settings_info {
        hits.push(HitTarget {
            rect: RectF::new(side_margin + 12.0, 8.0, 74.0, 26.0),
            action: HitAction::BackToOverview,
        });

        let qb = RectF::new(
            footer_bar_rect.right() - 8.0 - 54.0,
            footer_bar_rect.y + 6.0,
            54.0,
            24.0,
        );
        quit_btn_rect = Some(qb);
        hits.push(HitTarget {
            rect: qb,
            action: HitAction::QuitApp,
        });

        let dy = HEADER_H - clamped_scroll;
        let in_view = |r: RectF| r.bottom() >= HEADER_H && r.y <= content_clip_rect.bottom();

        for row in &settings_rows {
            let tr = RectF::new(
                row.track_switch_rect.x - 4.0,
                row.track_switch_rect.y + dy - 4.0,
                row.track_switch_rect.w + 8.0,
                row.track_switch_rect.h + 8.0,
            );
            if in_view(tr) {
                hits.push(HitTarget {
                    rect: tr,
                    action: HitAction::ToggleProviderEnabled(row.provider),
                });
            }
            let nr = RectF::new(
                row.notch_switch_rect.x - 4.0,
                row.notch_switch_rect.y + dy - 4.0,
                row.notch_switch_rect.w + 8.0,
                row.notch_switch_rect.h + 8.0,
            );
            if in_view(nr) {
                hits.push(HitTarget {
                    rect: nr,
                    action: HitAction::ToggleProviderInNotch(row.provider),
                });
            }
            for (kind, cr, _) in &row.window_checks {
                let adj = RectF::new(cr.x, cr.y + dy, cr.w, cr.h);
                if in_view(adj) {
                    hits.push(HitTarget {
                        rect: adj,
                        action: HitAction::TogglePinnedWindow(row.provider, *kind),
                    });
                }
            }
        }

        for (idx, _, rm) in &si.account_row_rects {
            let adj = RectF::new(rm.x, rm.y + dy, rm.w, rm.h);
            if in_view(adj) {
                hits.push(HitTarget {
                    rect: adj,
                    action: HitAction::RemoveAccount(*idx),
                });
            }
        }
        let add_adj = RectF::new(
            si.add_account_row_rect.x,
            si.add_account_row_rect.y + dy,
            si.add_account_row_rect.w,
            si.add_account_row_rect.h,
        );
        if in_view(add_adj) {
            hits.push(HitTarget {
                rect: add_adj,
                action: if oauth_pending {
                    HitAction::CancelSignIn
                } else {
                    HitAction::SignInGoogle
                },
            });
        }

        let nw = si.numbers_seg_rect.w * 0.5;
        let n_left = RectF::new(
            si.numbers_seg_rect.x,
            si.numbers_seg_rect.y + dy,
            nw,
            si.numbers_seg_rect.h,
        );
        let n_used = RectF::new(
            si.numbers_seg_rect.x + nw,
            si.numbers_seg_rect.y + dy,
            nw,
            si.numbers_seg_rect.h,
        );
        if in_view(n_left) {
            hits.push(HitTarget {
                rect: n_left,
                action: HitAction::ModeLeft,
            });
            hits.push(HitTarget {
                rect: n_used,
                action: HitAction::ModeUsed,
            });
        }

        let pw = si.placement_seg_rect.w / 4.0;
        for (i, &pl) in NotchPlacement::ALL.iter().enumerate() {
            let r = RectF::new(
                si.placement_seg_rect.x + (i as f32) * pw,
                si.placement_seg_rect.y + dy,
                pw,
                si.placement_seg_rect.h,
            );
            if in_view(r) {
                hits.push(HitTarget {
                    rect: r,
                    action: HitAction::SetPlacement(pl),
                });
            }
        }

        let rb = RectF::new(
            si.refresh_btn_rect.x,
            si.refresh_btn_rect.y + dy,
            si.refresh_btn_rect.w,
            si.refresh_btn_rect.h,
        );
        if in_view(rb) {
            hits.push(HitTarget {
                rect: rb,
                action: HitAction::CycleRefreshMinutes,
            });
        }

        let tw = si.theme_seg_rect.w / 3.0;
        for (i, tm) in [ThemeMode::System, ThemeMode::Dark, ThemeMode::Light]
            .iter()
            .enumerate()
        {
            let r = RectF::new(
                si.theme_seg_rect.x + (i as f32) * tw,
                si.theme_seg_rect.y + dy,
                tw,
                si.theme_seg_rect.h,
            );
            if in_view(r) {
                hits.push(HitTarget {
                    rect: r,
                    action: HitAction::SetTheme(*tm),
                });
            }
        }

        for (sw_r, act) in [
            (si.hover_switch_rect, HitAction::ToggleHoverExpand),
            (si.fullscreen_switch_rect, HitAction::ToggleHideFullscreen),
            (si.login_switch_rect, HitAction::ToggleLaunchLogin),
            (si.alerts_switch_rect, HitAction::ToggleAlerts),
            (si.skip_splash_switch_rect, HitAction::ToggleSkipSplash),
        ] {
            let row_r = RectF::new(inner_x, sw_r.y + dy - 8.5, inner_w, 36.0);
            if in_view(row_r) {
                hits.push(HitTarget {
                    rect: row_r,
                    action: act,
                });
            }
        }

        let mon_r = RectF::new(
            si.monitor_btn_rect.x,
            si.monitor_btn_rect.y + dy,
            si.monitor_btn_rect.w,
            si.monitor_btn_rect.h,
        );
        if in_view(mon_r) {
            hits.push(HitTarget {
                rect: mon_r,
                action: HitAction::CycleMonitorTarget,
            });
        }
        let hk_r = RectF::new(
            si.hotkey_btn_rect.x,
            si.hotkey_btn_rect.y + dy,
            si.hotkey_btn_rect.w,
            si.hotkey_btn_rect.h,
        );
        if in_view(hk_r) {
            hits.push(HitTarget {
                rect: hk_r,
                action: HitAction::CycleGlobalHotkey,
            });
        }
    }

    let shadow_pad = if phase > 0.01 { SHADOW_PAD } else { 0.0 };
    let host_h = (current_rect.bottom() + shadow_pad).ceil();

    ComputedLayout {
        host_w,
        host_h,
        collapsed_rect,
        expanded_rect,
        current_rect,
        is_notch_attached,
        header_rect,
        content_clip_rect,
        footer_rect,
        footer_bar_rect,
        footer_capsule_rect,
        quit_btn_rect,
        mode_seg_rect,
        max_scroll,
        content_total_h: content_h,
        hits,
        settings_rows,
        settings_info,
        overview_cards,
    }
}

/// Computes the physical Win32 window top-left position (pixels) for a host window.
pub fn compute_host_window_origin(
    cfg: &AppConfig,
    host_w_px: i32,
    mon_left: i32,
    mon_top: i32,
    mon_w: i32,
    work_top: i32,
    dpi: u32,
) -> (i32, i32) {
    let scale = dpi as f32 / 96.0;
    let margin = (10.0 * scale).round() as i32;
    let ox = (cfg.offset_x as f32 * scale).round() as i32;
    let oy = (cfg.offset_y as f32 * scale).round() as i32;

    match cfg.placement {
        NotchPlacement::NotchTopCenter => {
            (mon_left + (mon_w - host_w_px) / 2 + ox, mon_top + oy)
        }
        NotchPlacement::BelowBarCenter => {
            let bar_bottom = work_top.max(mon_top);
            (
                mon_left + (mon_w - host_w_px) / 2 + ox,
                bar_bottom + (6.0 * scale).round() as i32 + oy,
            )
        }
        NotchPlacement::TopRight => {
            let bar_bottom = work_top.max(mon_top);
            (
                mon_left + mon_w - host_w_px - margin + ox,
                bar_bottom + (6.0 * scale).round() as i32 + oy,
            )
        }
        NotchPlacement::TopLeft => {
            let bar_bottom = work_top.max(mon_top);
            (
                mon_left + margin + ox,
                bar_bottom + (6.0 * scale).round() as i32 + oy,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountSnapshot, QuotaWindow};

    fn make_snap(provider: ProviderId, kinds: &[QuotaKind]) -> ProviderSnapshot {
        ProviderSnapshot {
            provider,
            accounts: vec![AccountSnapshot {
                account_id: "default".into(),
                account_label: provider.display_name().into(),
                plan_name: Some("Pro".into()),
                windows: kinds
                    .iter()
                    .map(|&k| QuotaWindow::new(k, 25.0, None))
                    .collect(),
                fetched_at: Some(Utc::now()),
                freshness: FreshnessState::Current,
            }],
            active_account_idx: 0,
            refreshing: false,
        }
    }

    #[test]
    fn host_origin_centers_flush_on_28px_bar() {
        let cfg = AppConfig::default();
        let (x, y) = compute_host_window_origin(&cfg, 412, 0, 0, 1920, 28, 96);
        assert_eq!(x, 754);
        assert_eq!(y, 0);
        assert_eq!(collapsed_height_for(&cfg, DesktopWorkArea::default()), 28.0);
    }

    #[test]
    fn multi_provider_collapsed_notch_selects_up_to_3_providers() {
        let mut cfg = AppConfig::default();
        cfg.provider_pref_mut(ProviderId::Antigravity).show_in_notch = true;
        cfg.provider_pref_mut(ProviderId::ClaudeCode).show_in_notch = true;
        cfg.provider_pref_mut(ProviderId::Codex).show_in_notch = true;
        cfg.provider_pref_mut(ProviderId::Cursor).enabled = true;
        cfg.provider_pref_mut(ProviderId::Cursor).show_in_notch = true;

        let snaps = vec![
            make_snap(
                ProviderId::Antigravity,
                &[QuotaKind::Session5h, QuotaKind::Weekly7d],
            ),
            make_snap(
                ProviderId::ClaudeCode,
                &[QuotaKind::Session5h, QuotaKind::Weekly7d],
            ),
            make_snap(
                ProviderId::Codex,
                &[QuotaKind::Session5h, QuotaKind::Weekly7d],
            ),
            make_snap(ProviderId::Cursor, &[QuotaKind::Weekly7d]),
        ];

        let entries = collapsed_notch_entries(&cfg, &snaps);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].provider, ProviderId::Antigravity);
        assert_eq!(entries[1].provider, ProviderId::ClaudeCode);
        assert_eq!(entries[2].provider, ProviderId::Codex);
        assert!(entries.iter().all(|e| e.show_provider_logo));
    }

    #[test]
    fn single_provider_collapsed_notch_shows_up_to_3_windows() {
        let mut cfg = AppConfig::default();
        for p in &mut cfg.providers {
            p.show_in_notch = p.id == ProviderId::Antigravity;
        }
        cfg.provider_pref_mut(ProviderId::Antigravity).pinned_windows = vec![
            QuotaKind::Session5h,
            QuotaKind::Weekly7d,
            QuotaKind::ClaudePool5h,
        ];
        let snaps = vec![make_snap(
            ProviderId::Antigravity,
            &[
                QuotaKind::Session5h,
                QuotaKind::Weekly7d,
                QuotaKind::ArgonWeekly,
                QuotaKind::ClaudePool5h,
            ],
        )];
        let entries = collapsed_notch_entries(&cfg, &snaps);
        assert_eq!(entries.len(), 3);
        assert!(entries[0].show_provider_logo);
        assert!(!entries[1].show_provider_logo);
        assert!(!entries[2].show_provider_logo);
    }

    #[test]
    fn hit_targets_populate_for_collapsed_overview_and_settings() {
        let cfg = AppConfig::default();
        let area = DesktopWorkArea::default();
        let c = compute_layout(&cfg, &[], ActivePage::Overview, 0.0, 0.0, area, false);
        assert_eq!(c.hits.len(), 1);
        assert_eq!(c.hits[0].action, HitAction::CollapsedNotch);

        let e = compute_layout(&cfg, &[], ActivePage::Overview, 1.0, 0.0, area, false);
        assert!(e.hits.iter().any(|h| h.action == HitAction::OpenSettings));
        assert!(e.hits.iter().any(|h| h.action == HitAction::Refresh));
        assert!(e.hits.iter().any(|h| h.action == HitAction::TogglePin));
        assert!(e.hits.iter().any(|h| h.action == HitAction::SignInGoogle));

        let s = compute_layout(&cfg, &[], ActivePage::Settings, 1.0, 0.0, area, false);
        assert_eq!(s.settings_rows.len(), 15);
        assert!(s
            .hits
            .iter()
            .any(|h| h.action == HitAction::ToggleProviderEnabled(ProviderId::Codex)));
        assert!(s
            .hits
            .iter()
            .any(|h| h.action == HitAction::ToggleProviderInNotch(ProviderId::Antigravity)));
        assert!(s.hits.iter().any(|h| h.action == HitAction::QuitApp));

        let sb = compute_layout(&cfg, &[], ActivePage::Settings, 1.0, 9999.0, area, false);
        assert!(sb.max_scroll > 200.0);
        assert!(sb
            .hits
            .iter()
            .any(|h| h.action == HitAction::CycleRefreshMinutes));
        assert!(sb.hits.iter().any(|h| h.action == HitAction::ToggleLaunchLogin));
        assert!(sb.hits.iter().any(|h| h.action == HitAction::ToggleAlerts));
        assert!(sb.hits.iter().any(|h| h.action == HitAction::ToggleSkipSplash));
        assert!(sb
            .hits
            .iter()
            .any(|h| h.action == HitAction::CycleMonitorTarget));
        assert!(sb
            .hits
            .iter()
            .any(|h| h.action == HitAction::CycleGlobalHotkey));
    }
}
