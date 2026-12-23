//! Zero-WARP Skive CPU SDF + Hybrid Typography renderer.
//! Writes premultiplied BGRA directly into caller-owned `LayeredSurface.bits` (zero intermediate copy).

use crate::icons::{draw_icon, draw_refresh_rotated, draw_skive_app_tile, draw_skive_mark, IconKind};
use crate::logos::draw_provider_logo;
use crate::sdf::Canvas;
use crate::text::{TextEngine, TextStyle};
use chrono::{DateTime, Utc};
use skive_core::advisor::best_available;
use skive_core::config::{AppConfig, NotchPlacement, ThemeMode};
use skive_core::ledger::SparklineSummary;
use skive_core::model::{
    format_duration_compact, format_relative_age, AccountSnapshot, FreshnessState, NumberMode,
    ProviderId, ProviderSnapshot, QuotaWindow,
};
use skive_core::ui::layout::{
    collapsed_item_width, collapsed_notch_entries, compute_layout_at, ActivePage, ComputedLayout,
    DesktopWorkArea, HitAction, RectF, EAR_R, EXPANDED_W, OUTER_PAD, QUOTA_ROW_H,
};
use skive_core::ui::theme::{ColorRgba, ThemePalette};

pub const SPLASH_W: f32 = 296.0;
pub const SPLASH_H: f32 = 180.0;

#[derive(Debug, Clone)]
pub struct RenderInput<'a> {
    pub cfg: &'a AppConfig,
    pub snapshots: &'a [ProviderSnapshot],
    pub sparklines: &'a [SparklineSummary],
    pub page: ActivePage,
    pub expand_phase: f32,
    pub mode_thumb: f32,
    pub spin_rad: f32,
    pub scroll_y: f32,
    pub pinned: bool,
    pub oauth_pending: bool,
    pub oauth_error: Option<&'a str>,
    pub hover_action: Option<&'a HitAction>,
    pub pressed_action: Option<&'a HitAction>,
    pub system_dark: bool,
    pub now: DateTime<Utc>,
    pub area: DesktopWorkArea,
}

#[derive(Debug, Clone)]
pub struct SplashRenderInput<'a> {
    pub progress: f32,
    pub alpha: f32,
    pub scale: f32,
    pub status: &'a str,
    pub theme: ThemeMode,
    pub system_dark: bool,
}

pub struct FramePlan {
    pub w_px: u32,
    pub h_px: u32,
    pub crop_x_px: i32,
    pub crop_x_dip: f32,
    pub layout: ComputedLayout,
}

pub struct SkiveEngine {
    pub text: TextEngine,
}

impl SkiveEngine {
    pub fn new() -> Self {
        Self {
            text: TextEngine::new(),
        }
    }

    pub fn trim_expanded(&mut self) {
        self.text.trim_expanded();
    }

    pub fn plan_frame(input: &RenderInput<'_>, dpi: u32, compact_idle: bool) -> FramePlan {
        let layout = compute_layout_at(
            input.cfg,
            input.snapshots,
            input.page,
            input.expand_phase,
            input.scroll_y,
            input.area,
            input.oauth_pending,
            input.now,
        );
        let scale = (dpi as f32 / 96.0).max(1.0);
        let (w_px, h_px, crop_x_px, crop_x_dip) = if compact_idle && input.expand_phase <= 0.0001 {
            let pad_x = if layout.is_notch_attached { 8.0 } else { 2.0 };
            let crop_x_dip_raw = (layout.collapsed_rect.x - pad_x).floor().max(0.0);
            let crop_right_dip = (layout.collapsed_rect.right() + pad_x)
                .ceil()
                .min(layout.host_w);
            let crop_x_px = (crop_x_dip_raw * scale).floor() as i32;
            let crop_x_dip = crop_x_px as f32 / scale;
            let crop_w_dip = (crop_right_dip - crop_x_dip).max(1.0);
            let w_px = (crop_w_dip * scale).ceil().max(1.0) as u32;
            let h_px = (layout.host_h * scale).ceil().max(1.0) as u32;
            (w_px, h_px, crop_x_px, crop_x_dip)
        } else {
            let w_px = (layout.host_w * scale).ceil().max(1.0) as u32;
            let h_px = (layout.host_h * scale).ceil().max(1.0) as u32;
            (w_px, h_px, 0, 0.0)
        };
        FramePlan {
            w_px,
            h_px,
            crop_x_px,
            crop_x_dip,
            layout,
        }
    }

    pub fn render_into_surface(
        &mut self,
        bits: &mut [u8],
        plan: &FramePlan,
        input: &RenderInput<'_>,
        dpi: u32,
        prefer_dwrite: bool,
    ) {
        let mut canvas = Canvas::new(bits, plan.w_px, plan.h_px, dpi);
        canvas.clear_transparent();
        if plan.crop_x_dip.abs() > 0.001 {
            canvas.set_origin_dip(plan.crop_x_dip, 0.0);
        }
        let pal = ThemePalette::resolve(input.cfg.theme, input.system_dark);
        let use_dw = prefer_dwrite || input.expand_phase > 0.01;
        draw_frame(&mut canvas, &mut self.text, pal, input, &plan.layout, use_dw);
    }

    pub fn plan_splash(dpi: u32) -> (u32, u32, f32) {
        let pad = 16.0f32;
        let scale = (dpi as f32 / 96.0).max(1.0);
        let w_px = ((SPLASH_W + pad * 2.0) * scale).ceil().max(1.0) as u32;
        let h_px = ((SPLASH_H + pad * 2.0) * scale).ceil().max(1.0) as u32;
        (w_px, h_px, pad)
    }

    pub fn render_splash_into_surface(
        &mut self,
        bits: &mut [u8],
        w_px: u32,
        h_px: u32,
        pad_dip: f32,
        input: &SplashRenderInput<'_>,
        dpi: u32,
    ) {
        let mut canvas = Canvas::new(bits, w_px, h_px, dpi);
        canvas.clear_transparent();
        let pal = ThemePalette::resolve(input.theme, input.system_dark);
        // Splash uses pure GDI rasterizer to stay zero-DirectWrite during startup!
        draw_splash_card(
            &mut canvas,
            &mut self.text,
            pal,
            input,
            RectF::new(pad_dip, pad_dip, SPLASH_W, SPLASH_H),
            false,
        );
    }

    #[cfg(feature = "proof")]
    pub fn render_splash_to_png(
        &mut self,
        path: &std::path::Path,
        input: &SplashRenderInput<'_>,
        dpi: u32,
    ) -> Result<(u32, u32), String> {
        let pad = 28.0f32;
        let scale = (dpi as f32 / 96.0).max(1.0);
        let w_px = ((SPLASH_W + pad * 2.0) * scale).ceil().max(1.0) as u32;
        let h_px = ((SPLASH_H + pad * 2.0) * scale).ceil().max(1.0) as u32;
        let mut buf = vec![0u8; (w_px as usize) * (h_px as usize) * 4];
        let mut canvas = Canvas::new(&mut buf, w_px, h_px, dpi);
        let pal = ThemePalette::resolve(input.theme, input.system_dark);
        canvas.draw_proof_backdrop(pal, false);
        draw_splash_card(
            &mut canvas,
            &mut self.text,
            pal,
            input,
            RectF::new(pad, pad, SPLASH_W, SPLASH_H),
            true,
        );
        crate::png::write_pbgra_png(path, w_px, h_px, &buf)?;
        Ok((w_px, h_px))
    }

    #[cfg(feature = "proof")]
    pub fn render_to_png(
        &mut self,
        path: &std::path::Path,
        input: &RenderInput<'_>,
        dpi: u32,
    ) -> Result<(u32, u32), String> {
        let plan = Self::plan_frame(input, dpi, false);
        let mut buf = vec![0u8; (plan.w_px as usize) * (plan.h_px as usize) * 4];
        let mut canvas = Canvas::new(&mut buf, plan.w_px, plan.h_px, dpi);
        let pal = ThemePalette::resolve(input.cfg.theme, input.system_dark);
        canvas.draw_proof_backdrop(pal, input.cfg.placement == NotchPlacement::NotchTopCenter);
        let use_dw = input.expand_phase > 0.01;
        draw_frame(&mut canvas, &mut self.text, pal, input, &plan.layout, use_dw);
        crate::png::write_pbgra_png(path, plan.w_px, plan.h_px, &buf)?;
        Ok((plan.w_px, plan.h_px))
    }
}

fn draw_splash_card(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    pal: &ThemePalette,
    input: &SplashRenderInput<'_>,
    base_rect: RectF,
    prefer_dwrite: bool,
) {
    let alpha = input.alpha.clamp(0.0, 1.0);
    let sc = input.scale.clamp(0.88, 1.06);
    let w = base_rect.w * sc;
    let h = base_rect.h * sc;
    let cx = base_rect.x + base_rect.w * 0.5;
    let cy = base_rect.y + base_rect.h * 0.5;
    let rect = RectF::new(cx - w * 0.5, cy - h * 0.5, w, h);

    // Soft multi-step elevation shadows (calibrated per dark/light surface).
    let shadow_layers: [(f32, f32, f32); 3] = if pal.is_dark {
        [(8.0, 12.0, 0.08), (4.0, 7.0, 0.14), (1.5, 3.0, 0.22)]
    } else {
        [(9.0, 12.0, 0.03), (4.5, 6.0, 0.055), (1.5, 2.5, 0.08)]
    };
    for (pad_x, dy_s, sa) in shadow_layers {
        let sr = RectF::new(
            rect.x - pad_x,
            rect.y + dy_s * 0.65,
            rect.w + pad_x * 2.0,
            rect.h + dy_s * 0.35,
        );
        canvas.fill_rounded_rect(sr, 24.0 + pad_x * 0.4, ColorRgba::from_hex(0x000000, sa * alpha));
    }

    canvas.draw_glass_surface(
        rect,
        22.0,
        pal.shell_top,
        pal.shell_bottom,
        pal.shell_rim_top,
        pal.shell_rim_mid,
        pal.shell_rim_bottom,
        alpha,
    );

    draw_skive_app_tile(canvas, cx, rect.y + 52.0 * sc, 56.0 * sc, pal, alpha);

    text.draw_text(
        canvas,
        "Skive",
        TextStyle::SplashTitle,
        RectF::new(rect.x + 16.0, rect.y + 88.0 * sc, rect.w - 32.0, 26.0),
        pal.text_primary.mul_alpha(alpha),
        prefer_dwrite,
    );
    text.draw_text(
        canvas,
        input.status,
        TextStyle::SplashSub,
        RectF::new(rect.x + 16.0, rect.y + 114.0 * sc, rect.w - 32.0, 18.0),
        pal.text_secondary.mul_alpha(alpha),
        prefer_dwrite,
    );

    let bar_w = 136.0 * sc;
    let bar_h = 3.5;
    let bar_x = cx - bar_w * 0.5;
    let bar_y = rect.y + 146.0 * sc;
    canvas.draw_progress_bar(
        RectF::new(bar_x, bar_y, bar_w, bar_h),
        input.progress.clamp(0.08, 1.0),
        pal.accent,
        None,
        pal,
        alpha,
    );
}

fn draw_frame(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
    prefer_dwrite: bool,
) {
    let phase = input.expand_phase.clamp(0.0, 1.0);
    let shell_top = ColorRgba::lerp(pal.collapsed_shell, pal.shell_top, phase);
    let shell_bot = ColorRgba::lerp(pal.collapsed_shell, pal.shell_bottom, phase);
    let rim_a = 0.35 + 0.65 * phase;
    let rim_top = pal.shell_rim_top.mul_alpha(rim_a);
    let rim_mid = pal.shell_rim_mid.mul_alpha(rim_a);
    let rim_bot = pal.shell_rim_bottom.mul_alpha(rim_a);

    if phase > 0.05 {
        let layers: [(f32, f32, f32); 2] = if pal.is_dark {
            [(2.5, 5.5, 0.10), (1.0, 2.0, 0.18)]
        } else {
            [(3.0, 5.5, 0.045), (1.0, 2.0, 0.08)]
        };
        for (pad_x, dy_s, sa) in layers {
            let sr = RectF::new(
                layout.current_rect.x - pad_x,
                layout.current_rect.y + dy_s,
                layout.current_rect.w + pad_x * 2.0,
                layout.current_rect.h,
            );
            let scol = ColorRgba::from_hex(0x000000, sa * phase);
            if layout.is_notch_attached {
                let ear_r = 7.0 + (EAR_R - 7.0) * phase;
                let bot_r = 14.0 + 8.0 * phase;
                canvas.fill_notch_vgrad(sr, ear_r, bot_r, scol, scol);
            } else {
                let rad = 14.0 + 8.0 * phase;
                canvas.fill_rounded_rect(sr, rad, scol);
            }
        }
    }

    if layout.is_notch_attached {
        let ear_r = 7.0 + (EAR_R - 7.0) * phase;
        let bot_r = 14.0 + 8.0 * phase;
        canvas.fill_notch_vgrad(layout.current_rect, ear_r, bot_r, shell_top, shell_bot);
        if phase > 0.05 || !pal.is_dark {
            canvas.stroke_notch_vgrad(layout.current_rect, ear_r, bot_r, 1.0, rim_top, rim_mid, rim_bot);
        } else {
            let edge = pal.text_primary.mul_alpha(0.18);
            canvas.stroke_notch_vgrad(layout.current_rect, ear_r, bot_r, 1.0, edge, edge, edge);
        }
    } else {
        let rad = 14.0 + 8.0 * phase;
        canvas.fill_rounded_rect_vgrad(layout.current_rect, rad, shell_top, shell_bot);
        canvas.stroke_rounded_rect_vgrad(layout.current_rect, rad, 1.0, rim_top, rim_mid, rim_bot);
    }

    if phase < 0.35 {
        let a = 1.0 - (phase / 0.35);
        draw_collapsed_notch(
            canvas,
            text,
            pal,
            input,
            layout.collapsed_rect,
            a,
            prefer_dwrite && phase > 0.01,
        );
    }

    if phase > 0.20 {
        let a = ((phase - 0.20) / 0.80).clamp(0.0, 1.0);
        canvas.push_clip(layout.current_rect);
        draw_expanded_shell(canvas, text, pal, input, layout, a, prefer_dwrite);
        canvas.pop_clip();
    }
}

fn draw_collapsed_notch(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    rect: RectF,
    alpha: f32,
    prefer_dwrite: bool,
) {
    let prim = pal.text_primary.mul_alpha(alpha);
    let muted = pal.text_muted.mul_alpha(alpha);
    let caution = pal.caution.mul_alpha(alpha);
    let cy = rect.y + rect.h * 0.5;
    let entries = collapsed_notch_entries(input.cfg, input.snapshots);

    if entries.is_empty() {
        draw_skive_mark(canvas, rect.x + 21.0, cy, 13.5, pal.accent.mul_alpha(alpha));
        let mut has_auth = false;
        let mut has_rate = false;
        let mut has_offline = false;
        let mut has_ag_unconfigured = false;
        for pref in &input.cfg.providers {
            if !pref.enabled {
                continue;
            }
            if let Some(acc) = input
                .snapshots
                .iter()
                .find(|s| s.provider == pref.id)
                .and_then(|s| s.active_account())
            {
                match &acc.freshness {
                    FreshnessState::AuthRequired { .. } => has_auth = true,
                    FreshnessState::RateLimited { .. } => has_rate = true,
                    FreshnessState::Unavailable { .. } => has_offline = true,
                    FreshnessState::NotConfigured { .. } if pref.id == ProviderId::Antigravity => {
                        has_ag_unconfigured = true
                    }
                    _ => {}
                }
            }
        }
        let msg = if has_auth {
            "Skive · Reconnect"
        } else if has_rate {
            "Skive · Cooldown"
        } else if has_offline {
            "Skive · Offline"
        } else if has_ag_unconfigured {
            "Skive · Sign in"
        } else {
            "Skive · Ready"
        };
        text.draw_text(
            canvas,
            msg,
            TextStyle::Label,
            RectF::new(rect.x + 34.0, rect.y, rect.right() - (rect.x + 34.0) - 10.0, rect.h),
            prim,
            prefer_dwrite,
        );
        return;
    }

    let is_multi_provider = entries.iter().filter(|e| e.show_provider_logo).count() > 1;
    let mut sx = rect.x + 14.0;
    let count = entries.len();

    if !is_multi_provider {
        draw_provider_logo(canvas, entries[0].provider, sx + 7.0, cy, 13.5, prim, alpha);
        sx += 22.0;
    }

    for (i, entry) in entries.iter().enumerate() {
        if is_multi_provider && entry.show_provider_logo {
            draw_provider_logo(canvas, entry.provider, sx + 6.5, cy, 13.0, prim, alpha);
            sx += 18.0;
        }
        let w = entry.window;
        let item_w = collapsed_item_width(w, input.now);

        text.draw_text(
            canvas,
            &w.short_label,
            TextStyle::Micro,
            RectF::new(sx, rect.y + 1.5, 18.0, rect.h - 4.0),
            muted,
            prefer_dwrite,
        );
        let pct_str = format!("{:.0}%", w.display_percent(input.cfg.number_mode));
        let val_col = pal.value_text_color(w.used_percent).mul_alpha(alpha);
        text.draw_text(
            canvas,
            &pct_str,
            TextStyle::NotchNum,
            RectF::new(sx + 17.0, rect.y, 34.0, rect.h),
            val_col,
            prefer_dwrite,
        );

        if w.pace_exhaustion(input.now).is_some() {
            draw_icon(canvas, IconKind::Hourglass, sx + 53.5, cy, 10.5, caution);
        }

        sx += item_w;
        if i + 1 < count {
            canvas.fill_circle(sx + 6.0, cy, 1.3, muted.mul_alpha(0.85));
            sx += 12.0;
        }
    }
}

fn draw_segmented_control(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    rect: RectF,
    labels: &[&str],
    active_frac: f32,
    active_idx: usize,
    use_accent_thumb: bool,
    pal: &ThemePalette,
    alpha: f32,
    prefer_dwrite: bool,
) {
    let n = labels.len().max(1) as f32;
    let outer_r = rect.h * 0.5;
    canvas.fill_rounded_rect(rect, outer_r, pal.control_bg.mul_alpha(alpha));
    canvas.stroke_rounded_rect(rect, outer_r, 0.75, pal.hairline.mul_alpha(alpha));

    let seg_w = rect.w / n;
    let thumb_w = seg_w - 4.0;
    let thumb_x = rect.x + 2.0 + active_frac.clamp(0.0, n - 1.0) * seg_w;
    let thumb_r = RectF::new(thumb_x, rect.y + 2.0, thumb_w, rect.h - 4.0);
    let thumb_col = if use_accent_thumb {
        pal.accent.mul_alpha(alpha)
    } else {
        pal.seg_thumb.mul_alpha(alpha)
    };
    canvas.fill_rounded_rect(thumb_r, thumb_r.h * 0.5, thumb_col);
    if !use_accent_thumb {
        canvas.stroke_rounded_rect(
            thumb_r,
            thumb_r.h * 0.5,
            0.75,
            pal.card_rim_top.mul_alpha(alpha * 0.65),
        );
    }

    for (i, lbl) in labels.iter().enumerate() {
        let item_r = RectF::new(rect.x + (i as f32) * seg_w, rect.y, seg_w, rect.h);
        let fg = if i == active_idx {
            if use_accent_thumb {
                pal.primary_btn_fg.mul_alpha(alpha)
            } else {
                pal.text_primary.mul_alpha(alpha)
            }
        } else {
            pal.text_secondary.mul_alpha(alpha)
        };
        text.draw_text(canvas, lbl, TextStyle::SmallCenter, item_r, fg, prefer_dwrite);
    }
}

fn draw_expanded_shell(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
    alpha: f32,
    prefer_dwrite: bool,
) {
    let prim = pal.text_primary.mul_alpha(alpha);
    let sec = pal.text_secondary.mul_alpha(alpha);
    let muted = pal.text_muted.mul_alpha(alpha);
    let acc = pal.accent.mul_alpha(alpha);
    let succ = pal.success.mul_alpha(alpha);
    let hover_col = pal.control_hover.mul_alpha(alpha);

    let side_x = layout.expanded_rect.x;
    let is_hover = |act: &HitAction| input.hover_action == Some(act);
    let is_press = |act: &HitAction| input.pressed_action == Some(act);

    match input.page {
        ActivePage::Overview => {
            draw_skive_mark(canvas, side_x + 21.0, 21.0, 15.5, acc);
            text.draw_text(
                canvas,
                "Skive",
                TextStyle::Title,
                RectF::new(side_x + 34.0, 0.0, 56.0, 42.0),
                prim,
                prefer_dwrite,
            );

            // Best Pool Now recommendation pill (from advisor::best_available).
            if let Some(best) = best_available(input.snapshots) {
                let short_name = best.display_name.split_whitespace().next().unwrap_or(&best.display_name);
                let label = format!("Best: {short_name} {:.0}%", best.remaining_percent.clamp(0.0, 100.0));
                let tw = text.measure_width(&label, TextStyle::Badge, canvas.scale, prefer_dwrite);
                let max_pw = (layout.mode_seg_rect.x - (side_x + 90.0)).max(0.0);
                let pw = (tw + 16.0).clamp(64.0, max_pw.min(176.0));
                if pw >= 64.0 {
                    let pill = RectF::new(side_x + 86.0, 11.0, pw, 20.0);
                    let pill_bg = pal.accent.mul_alpha(if pal.is_dark { 0.14 } else { 0.10 } * alpha);
                    let pill_rim = pal.accent.mul_alpha(0.36 * alpha);
                    canvas.fill_rounded_rect(pill, 10.0, pill_bg);
                    canvas.stroke_rounded_rect(pill, 10.0, 0.85, pill_rim);
                    text.draw_text(
                        canvas,
                        &label,
                        TextStyle::Badge,
                        pill,
                        pal.accent.mul_alpha(alpha),
                        prefer_dwrite,
                    );
                }
            }

            let active_idx = if input.cfg.number_mode == NumberMode::Used {
                1
            } else {
                0
            };
            draw_segmented_control(
                canvas,
                text,
                layout.mode_seg_rect,
                &["Left", "Used"],
                input.mode_thumb,
                active_idx,
                true,
                pal,
                alpha,
                prefer_dwrite,
            );
        }
        ActivePage::Settings => {
            let back_r = RectF::new(side_x + 12.0, 8.0, 74.0, 26.0);
            let top_bg = if is_hover(&HitAction::BackToOverview) || is_press(&HitAction::BackToOverview) {
                pal.control_hover
            } else {
                pal.capsule_fill
            };
            canvas.draw_glass_surface(
                back_r,
                13.0,
                top_bg,
                pal.card_bottom,
                pal.card_rim_top,
                pal.card_rim_mid,
                pal.card_rim_bottom,
                alpha,
            );
            draw_icon(canvas, IconKind::Back, back_r.x + 14.0, back_r.y + 13.0, 11.0, prim);
            text.draw_text(
                canvas,
                "Usage",
                TextStyle::SmallCenter,
                RectF::new(back_r.x + 18.0, back_r.y, 48.0, 26.0),
                prim,
                prefer_dwrite,
            );
            text.draw_text(
                canvas,
                "Settings",
                TextStyle::Title,
                RectF::new(side_x + 96.0, 0.0, 140.0, 42.0),
                prim,
                prefer_dwrite,
            );
        }
    }

    canvas.push_clip(layout.content_clip_rect);
    let dy = layout.header_rect.bottom() - input.scroll_y.clamp(0.0, layout.max_scroll);

    match input.page {
        ActivePage::Overview => {
            draw_overview_body(canvas, text, pal, input, layout, dy, alpha, prefer_dwrite);
        }
        ActivePage::Settings => {
            draw_settings_body(canvas, text, pal, input, layout, dy, alpha, prefer_dwrite);
        }
    }

    if layout.max_scroll > 1.0 {
        let track_h = layout.content_clip_rect.h - 8.0;
        let thumb_h =
            (track_h * (layout.content_clip_rect.h / layout.content_total_h)).clamp(24.0, track_h);
        let frac = input.scroll_y.clamp(0.0, layout.max_scroll) / layout.max_scroll;
        let thumb_y = layout.content_clip_rect.y + 4.0 + frac * (track_h - thumb_h);
        canvas.fill_rounded_rect(
            RectF::new(side_x + EXPANDED_W - 5.5, thumb_y, 2.5, thumb_h),
            1.25,
            muted,
        );
    }
    canvas.pop_clip();

    // Footer glass bar.
    let fbar = layout.footer_bar_rect;
    canvas.draw_glass_surface(
        fbar,
        16.0,
        pal.footer_fill,
        pal.card_bottom,
        pal.card_rim_top,
        pal.card_rim_mid,
        pal.card_rim_bottom,
        alpha,
    );

    match input.page {
        ActivePage::Overview => {
            let latest_fetch = input
                .snapshots
                .iter()
                .filter(|s| input.cfg.provider_pref(s.provider).enabled)
                .filter_map(|s| s.active_account().and_then(|a| a.fetched_at))
                .max();
            let refreshing = input.snapshots.iter().any(|s| s.refreshing);

            if let Some(ts) = latest_fetch {
                draw_icon(
                    canvas,
                    IconKind::CheckCircle,
                    fbar.x + 17.0,
                    fbar.y + fbar.h * 0.5,
                    13.0,
                    succ,
                );
                let age = format_relative_age(Some(ts), input.now);
                text.draw_text(
                    canvas,
                    &age,
                    TextStyle::Small,
                    RectF::new(fbar.x + 28.0, fbar.y, 230.0, fbar.h),
                    sec,
                    prefer_dwrite,
                );
            } else {
                draw_icon(
                    canvas,
                    IconKind::Clock,
                    fbar.x + 17.0,
                    fbar.y + fbar.h * 0.5,
                    12.5,
                    muted,
                );
                let lbl = if refreshing {
                    "Syncing providers..."
                } else {
                    "Ready to connect"
                };
                text.draw_text(
                    canvas,
                    lbl,
                    TextStyle::Small,
                    RectF::new(fbar.x + 28.0, fbar.y, 220.0, fbar.h),
                    sec,
                    prefer_dwrite,
                );
            }

            if let Some(cap) = layout.footer_capsule_rect {
                canvas.draw_glass_surface(
                    cap,
                    13.0,
                    pal.capsule_fill,
                    pal.card_bottom,
                    pal.card_rim_top,
                    pal.card_rim_mid,
                    pal.card_rim_bottom,
                    alpha,
                );
                let btn_specs = [
                    (cap.x + 2.0, HitAction::Refresh, IconKind::Refresh),
                    (cap.x + 30.0, HitAction::TogglePin, IconKind::Pin(input.pinned)),
                    (cap.x + 58.0, HitAction::OpenSettings, IconKind::Settings),
                ];
                for (bx, act, icon) in btn_specs {
                    let br = RectF::new(bx, cap.y + 1.0, 28.0, cap.h - 2.0);
                    if is_hover(&act) || is_press(&act) {
                        canvas.fill_rounded_rect(br, br.h * 0.5, hover_col);
                    }
                    let icol = if matches!(act, HitAction::TogglePin) && input.pinned {
                        acc
                    } else {
                        prim
                    };
                    let cx = br.x + 14.0;
                    let cy = br.y + br.h * 0.5;
                    if matches!(icon, IconKind::Refresh) && refreshing {
                        draw_refresh_rotated(canvas, cx, cy, 13.5, icol, input.spin_rad);
                    } else {
                        draw_icon(canvas, icon, cx, cy, 13.5, icol);
                    }
                }
            }
        }
        ActivePage::Settings => {
            text.draw_text(
                canvas,
                "Skive · Local only",
                TextStyle::Small,
                RectF::new(fbar.x + 14.0, fbar.y, 260.0, fbar.h),
                sec,
                prefer_dwrite,
            );
            if let Some(qb) = layout.quit_btn_rect {
                let top_bg = if is_hover(&HitAction::QuitApp) {
                    pal.control_hover
                } else {
                    pal.capsule_fill
                };
                canvas.draw_glass_surface(
                    qb,
                    12.0,
                    top_bg,
                    pal.card_bottom,
                    pal.card_rim_top,
                    pal.card_rim_mid,
                    pal.card_rim_bottom,
                    alpha,
                );
                text.draw_text(canvas, "Quit", TextStyle::SmallCenter, qb, prim, prefer_dwrite);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_overview_body(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
    dy: f32,
    alpha: f32,
    prefer_dwrite: bool,
) {
    let hair = pal.hairline.mul_alpha(alpha);
    let prim = pal.text_primary.mul_alpha(alpha);
    let sec = pal.text_secondary.mul_alpha(alpha);
    let muted = pal.text_muted.mul_alpha(alpha);
    let cau = pal.caution.mul_alpha(alpha);
    let err = pal.critical.mul_alpha(alpha);
    let pbtn_bg = pal.primary_btn_bg.mul_alpha(alpha);
    let pbtn_fg = pal.primary_btn_fg.mul_alpha(alpha);
    let ctrl = pal.control_bg.mul_alpha(alpha);

    if layout.overview_cards.is_empty() {
        let cr = RectF::new(
            layout.expanded_rect.x + OUTER_PAD,
            4.0 + dy,
            EXPANDED_W - OUTER_PAD * 2.0,
            96.0,
        );
        canvas.draw_glass_card(cr, 18.0, pal, alpha);
        text.draw_text(
            canvas,
            "No providers enabled",
            TextStyle::CardTitle,
            RectF::new(cr.x + 16.0, cr.y + 18.0, cr.w - 32.0, 22.0),
            prim,
            prefer_dwrite,
        );
        text.draw_text(
            canvas,
            "Open Settings below to enable any of the 15 supported AI coding tools.",
            TextStyle::Meta,
            RectF::new(cr.x + 16.0, cr.y + 44.0, cr.w - 32.0, 36.0),
            sec,
            prefer_dwrite,
        );
        return;
    }

    for card in &layout.overview_cards {
        let cr = RectF::new(card.rect.x, card.rect.y + dy, card.rect.w, card.rect.h);
        if cr.bottom() < layout.content_clip_rect.y - 4.0
            || cr.y > layout.content_clip_rect.bottom() + 4.0
        {
            continue;
        }
        canvas.draw_glass_card(cr, 18.0, pal, alpha);

        let snap = input.snapshots.iter().find(|s| s.provider == card.provider);
        let acc = snap.and_then(|s| s.active_account());
        let spark = input.sparklines.iter().find(|s| s.provider == card.provider);

        draw_provider_logo(canvas, card.provider, cr.x + 22.0, cr.y + 20.0, 17.0, prim, alpha);
        text.draw_text(
            canvas,
            card.provider.display_name(),
            TextStyle::CardTitle,
            RectF::new(cr.x + 37.0, cr.y + 1.0, 134.0, 38.0),
            prim,
            prefer_dwrite,
        );

        let mut right_edge = cr.right() - 12.0;
        if let Some(plan) = acc.and_then(|a| a.plan_name.as_deref()) {
            let pw = (text.measure_width(plan, TextStyle::SmallCenter, canvas.scale, prefer_dwrite)
                + 16.0)
                .clamp(50.0, 126.0);
            let pr = RectF::new(right_edge - pw, cr.y + 9.0, pw, 20.0);
            canvas.draw_glass_surface(
                pr,
                10.0,
                pal.capsule_fill,
                pal.card_bottom,
                pal.card_rim_top,
                pal.card_rim_mid,
                pal.card_rim_bottom,
                alpha,
            );
            text.draw_text(canvas, plan, TextStyle::SmallCenter, pr, sec, prefer_dwrite);
            right_edge = pr.x - 8.0;
        }

        // Micro burn-rate sparkline + optional depletion ETA indicator in card header.
        if let Some(sp) = spark {
            if sp.points.len() >= 2 && right_edge - (cr.x + 168.0) >= 48.0 {
                let sw = 54.0f32.min(right_edge - (cr.x + 168.0));
                let sp_r = RectF::new(right_edge - sw, cr.y + 11.0, sw, 16.0);
                let sp_col = if sp.depletion_eta_mins.is_some() {
                    pal.caution
                } else {
                    pal.accent
                };
                canvas.draw_sparkline(sp_r, &sp.points, sp_col, alpha);
                if let Some(eta_m) = sp.depletion_eta_mins {
                    let eta_txt = format!("ETA {}", format_duration_compact(chrono::Duration::minutes(eta_m.max(0))));
                    let ew = text.measure_width(&eta_txt, TextStyle::Micro, canvas.scale, prefer_dwrite) + 2.0;
                    if sp_r.x - ew - 6.0 >= cr.x + 132.0 {
                        text.draw_text(
                            canvas,
                            &eta_txt,
                            TextStyle::Micro,
                            RectF::new(sp_r.x - ew - 5.0, cr.y + 12.0, ew, 14.0),
                            cau,
                            prefer_dwrite,
                        );
                    }
                }
            }
        }

        if card.show_account_tabs {
            if let (Some(s), Some(seg_r)) = (snap, card.account_seg_rect) {
                let adj_seg = RectF::new(seg_r.x, seg_r.y + dy, seg_r.w, seg_r.h);
                let labels: Vec<&str> = card
                    .account_tab_rects
                    .iter()
                    .map(|(idx, _)| {
                        s.accounts
                            .get(*idx)
                            .map(|a| a.account_label.as_str())
                            .unwrap_or("Account")
                    })
                    .collect();
                draw_segmented_control(
                    canvas,
                    text,
                    adj_seg,
                    &labels,
                    s.active_account_idx as f32,
                    s.active_account_idx,
                    false,
                    pal,
                    alpha,
                    prefer_dwrite,
                );
                if let Some(add_r) = card.add_acc_rect {
                    let adj = RectF::new(add_r.x, add_r.y + dy, add_r.w, add_r.h);
                    canvas.draw_glass_surface(
                        adj,
                        12.0,
                        pal.capsule_fill,
                        pal.card_bottom,
                        pal.card_rim_top,
                        pal.card_rim_mid,
                        pal.card_rim_bottom,
                        alpha,
                    );
                    draw_icon(canvas, IconKind::Plus, adj.x + 12.0, adj.y + 12.0, 11.0, prim);
                }
            }
        }

        let windows = acc.map(|a| a.windows.as_slice()).unwrap_or(&[]);
        if !windows.is_empty() {
            let grid_x = cr.x + 8.0;
            let grid_w = cr.w - 16.0;
            let half_w = (grid_w - 1.0) * 0.5;
            let rows: Vec<&[QuotaWindow]> = windows.chunks(2).collect();

            for (row_idx, row_windows) in rows.iter().enumerate() {
                let row_y = card.windows_y_start + dy + (row_idx as f32) * QUOTA_ROW_H;
                for (col_idx, w) in row_windows.iter().enumerate() {
                    let is_pair = row_windows.len() == 2;
                    let tile_x = if is_pair {
                        grid_x + (col_idx as f32) * (half_w + 1.0)
                    } else {
                        grid_x
                    };
                    let tile_w = if is_pair { half_w } else { grid_w };
                    let pad = 8.0;
                    let ix = tile_x + pad;
                    let iw = tile_w - pad * 2.0;

                    let label_w = if is_pair { iw * 0.56 } else { iw * 0.60 };
                    let pct_w = iw - label_w + 4.0;
                    text.draw_text(
                        canvas,
                        &w.label,
                        TextStyle::Label,
                        RectF::new(ix, row_y + 4.0, label_w, 22.0),
                        prim,
                        prefer_dwrite,
                    );

                    let pct_val = w.display_percent(input.cfg.number_mode);
                    let pct_num = format!("{:.0}%", pct_val);
                    let suffix = if input.cfg.number_mode == NumberMode::Left {
                        "left"
                    } else {
                        "used"
                    };
                    let val_col = pal.value_text_color(w.used_percent).mul_alpha(alpha);
                    text.draw_quota_percent_pair(
                        canvas,
                        &pct_num,
                        suffix,
                        RectF::new(ix + iw - pct_w, row_y + 2.0, pct_w, 24.0),
                        val_col,
                        sec,
                        prefer_dwrite,
                    );

                    let track_y = row_y + 30.0;
                    let fill_frac = (pct_val / 100.0).clamp(0.0, 1.0) as f32;
                    let pcol = pal.progress_color(w.used_percent);
                    let tick = w
                        .pace_tick_fraction(input.cfg.number_mode, input.now)
                        .map(|t| t as f32);
                    canvas.draw_progress_bar(
                        RectF::new(ix, track_y, iw, 4.5),
                        fill_frac,
                        pcol,
                        tick,
                        pal,
                        alpha,
                    );

                    let reset_part = match (w.resets_at, &w.extra_detail) {
                        (Some(r), Some(detail)) if !is_pair => {
                            let secs = (r - input.now).num_seconds();
                            if secs > 0 {
                                format!(
                                    "{detail} · Reset {}",
                                    format_duration_compact(chrono::Duration::seconds(secs))
                                )
                            } else {
                                format!("{detail} · Resetting")
                            }
                        }
                        (Some(r), _) => {
                            let secs = (r - input.now).num_seconds();
                            if secs > 0 {
                                format!(
                                    "Reset {}",
                                    format_duration_compact(chrono::Duration::seconds(secs))
                                )
                            } else {
                                "Resetting".to_string()
                            }
                        }
                        (None, Some(detail)) => detail.clone(),
                        (None, None) => "Window active".to_string(),
                    };

                    if let Some(eta) = w.pace_exhaustion(input.now) {
                        draw_icon(canvas, IconKind::Hourglass, ix + 5.0, row_y + 49.0, 10.0, cau);
                        let line = format!("Out {} · {}", format_duration_compact(eta), reset_part);
                        text.draw_text(
                            canvas,
                            &line,
                            TextStyle::Small,
                            RectF::new(ix + 14.0, row_y + 41.0, iw - 14.0, 16.0),
                            cau,
                            prefer_dwrite,
                        );
                    } else {
                        draw_icon(canvas, IconKind::Clock, ix + 5.0, row_y + 49.0, 10.0, muted);
                        text.draw_text(
                            canvas,
                            &reset_part,
                            TextStyle::Small,
                            RectF::new(ix + 14.0, row_y + 41.0, iw - 14.0, 16.0),
                            sec,
                            prefer_dwrite,
                        );
                    }

                    if col_idx == 0 && is_pair {
                        let vx = grid_x + half_w + 0.5;
                        canvas.draw_line_aa(vx, row_y + 7.0, vx, row_y + QUOTA_ROW_H - 9.0, 0.75, hair);
                    }
                }

                if row_idx + 1 < rows.len() {
                    let hy = row_y + QUOTA_ROW_H;
                    canvas.draw_line_aa(grid_x + 8.0, hy, grid_x + grid_w - 8.0, hy, 0.75, hair);
                }
            }

            if let (Some(sr), Some(a)) = (card.status_strip_rect, acc) {
                let adj = RectF::new(sr.x, sr.y + dy, sr.w, sr.h);
                canvas.draw_line_aa(adj.x, adj.y - 3.0, adj.right(), adj.y - 3.0, 0.75, hair);
                let (ico, status_line) = match &a.freshness {
                    FreshnessState::RateLimited { retry_at } => {
                        let retry_txt = retry_at
                            .map(|t| {
                                let secs = (t - input.now).num_seconds().max(0);
                                if secs > 0 {
                                    format!(
                                        "Rate limited · Retry in {} · showing cached",
                                        format_duration_compact(chrono::Duration::seconds(secs))
                                    )
                                } else {
                                    "Rate limited · Retrying shortly · showing cached".to_string()
                                }
                            })
                            .unwrap_or_else(|| {
                                "Rate limited · Cooldown active · showing cached".to_string()
                            });
                        (IconKind::Hourglass, retry_txt)
                    }
                    FreshnessState::Stale { reason } => {
                        (IconKind::Warning, format!("Stale · {reason}"))
                    }
                    _ => (IconKind::Clock, String::new()),
                };
                if !status_line.is_empty() {
                    draw_icon(canvas, ico, adj.x + 6.0, adj.y + adj.h * 0.5, 10.5, cau);
                    text.draw_text(
                        canvas,
                        &status_line,
                        TextStyle::Small,
                        RectF::new(adj.x + 17.0, adj.y, adj.w - 17.0, adj.h),
                        cau,
                        prefer_dwrite,
                    );
                }
            }
        } else if card.provider == ProviderId::Antigravity {
            let top_y = cr.y + if card.show_account_tabs { 70.0 } else { 38.0 };
            let msg = if let Some(err_msg) = input.oauth_error {
                err_msg.to_string()
            } else if input.oauth_pending {
                "Complete Google sign-in in your browser. Waiting for local callback...".to_string()
            } else if let Some(a) = acc {
                match &a.freshness {
                    FreshnessState::AuthRequired { message } => message.clone(),
                    FreshnessState::RateLimited { retry_at } => retry_at
                        .map(|t| {
                            format!(
                                "Rate limited · retry in {}",
                                format_duration_compact(t - input.now)
                            )
                        })
                        .unwrap_or_else(|| "Rate limited · retry shortly".to_string()),
                    FreshnessState::Stale { reason } | FreshnessState::Unavailable { reason } => {
                        reason.clone()
                    }
                    FreshnessState::NotConfigured { hint } => hint.clone(),
                    FreshnessState::Current => {
                        "Connected · no active quota windows returned.".to_string()
                    }
                }
            } else {
                "Sign in with Google (read-only) to load Gemini, Argon & Claude quotas."
                    .to_string()
            };
            let msg_col = if input.oauth_error.is_some()
                || matches!(acc.map(|a| &a.freshness), Some(FreshnessState::AuthRequired { .. }))
            {
                err
            } else {
                sec
            };
            text.draw_text(
                canvas,
                &msg,
                TextStyle::Meta,
                RectF::new(cr.x + 14.0, top_y + 4.0, cr.w - 28.0, 42.0),
                msg_col,
                prefer_dwrite,
            );
            if let Some(btn) = card.sign_in_btn {
                let adj = RectF::new(btn.x, btn.y + dy, btn.w, btn.h);
                if input.oauth_pending {
                    canvas.fill_rounded_rect(adj, 10.0, ctrl);
                    canvas.stroke_rounded_rect(adj, 10.0, 1.0, hair);
                    text.draw_text(canvas, "Cancel sign-in", TextStyle::BtnCenter, adj, prim, prefer_dwrite);
                } else {
                    canvas.fill_rounded_rect(adj, 10.0, pbtn_bg);
                    text.draw_text(
                        canvas,
                        "Sign in with Google",
                        TextStyle::BtnCenter,
                        adj,
                        pbtn_fg,
                        prefer_dwrite,
                    );
                }
            }
        } else {
            let (ico, msg, col) = match acc.map(|a| &a.freshness) {
                Some(FreshnessState::AuthRequired { message }) => {
                    (IconKind::Warning, message.as_str(), err)
                }
                Some(FreshnessState::RateLimited { .. }) => (
                    IconKind::Hourglass,
                    "Rate limited · cooldown active, retrying next cycle.",
                    cau,
                ),
                Some(FreshnessState::Stale { reason })
                | Some(FreshnessState::Unavailable { reason }) => {
                    (IconKind::Warning, reason.as_str(), cau)
                }
                Some(FreshnessState::NotConfigured { hint }) => {
                    (IconKind::Clock, hint.as_str(), sec)
                }
                _ => (IconKind::Clock, card.provider.subtitle_hint(), sec),
            };
            draw_icon(canvas, ico, cr.x + 21.0, cr.y + 47.0, 11.0, col);
            text.draw_text(
                canvas,
                msg,
                TextStyle::Meta,
                RectF::new(cr.x + 33.0, cr.y + 40.0, cr.w - 47.0, 36.0),
                col,
                prefer_dwrite,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_settings_body(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
    dy: f32,
    alpha: f32,
    prefer_dwrite: bool,
) {
    let Some(si) = &layout.settings_info else {
        return;
    };
    let hair = pal.hairline.mul_alpha(alpha);
    let prim = pal.text_primary.mul_alpha(alpha);
    let sec = pal.text_secondary.mul_alpha(alpha);
    let muted = pal.text_muted.mul_alpha(alpha);
    let succ = pal.success.mul_alpha(alpha);
    let cau = pal.caution.mul_alpha(alpha);
    let acc = pal.accent.mul_alpha(alpha);

    let inner_x = layout.expanded_rect.x + OUTER_PAD;

    text.draw_text(
        canvas,
        "Providers",
        TextStyle::Section,
        RectF::new(inner_x + 4.0, si.providers_heading_y + dy, 90.0, 20.0),
        prim,
        prefer_dwrite,
    );
    text.draw_text(
        canvas,
        "Track and pin to notch",
        TextStyle::Small,
        RectF::new(inner_x + 74.0, si.providers_heading_y + dy, 200.0, 20.0),
        muted,
        prefer_dwrite,
    );

    let pbox = RectF::new(
        si.providers_box_rect.x,
        si.providers_box_rect.y + dy,
        si.providers_box_rect.w,
        si.providers_box_rect.h,
    );
    canvas.draw_glass_card(pbox, 16.0, pal, alpha);

    let th_y = si.providers_table_header_y + dy;
    text.draw_text(
        canvas,
        "Provider",
        TextStyle::Small,
        RectF::new(inner_x + 12.0, th_y, 120.0, 28.0),
        muted,
        prefer_dwrite,
    );
    text.draw_text(
        canvas,
        "Track",
        TextStyle::SmallCenter,
        RectF::new(inner_x + 236.0, th_y, 50.0, 28.0),
        muted,
        prefer_dwrite,
    );
    text.draw_text(
        canvas,
        "Notch",
        TextStyle::SmallCenter,
        RectF::new(inner_x + 310.0, th_y, 50.0, 28.0),
        muted,
        prefer_dwrite,
    );
    canvas.draw_line_aa(pbox.x, th_y + 28.0, pbox.right(), th_y + 28.0, 0.75, hair);

    let row_count = layout.settings_rows.len();
    for (idx, row) in layout.settings_rows.iter().enumerate() {
        let pref = input.cfg.provider_pref(row.provider);
        let ry = row.rect.y + dy;
        let row_bot = ry + row.rect.h;
        if row_bot >= layout.content_clip_rect.y - 4.0
            && ry <= layout.content_clip_rect.bottom() + 4.0
        {
            let snap = input.snapshots.iter().find(|s| s.provider == row.provider);
            let acc_opt = snap.and_then(|s| s.active_account());
            let logo_col = if pref.enabled { prim } else { muted };
            draw_provider_logo(canvas, row.provider, inner_x + 22.0, ry + 21.0, 18.5, logo_col, 1.0);

            text.draw_text(
                canvas,
                row.provider.display_name(),
                TextStyle::BodyMed,
                RectF::new(inner_x + 40.0, ry + 5.0, 185.0, 18.0),
                if pref.enabled { prim } else { sec },
                prefer_dwrite,
            );

            let (status_txt, status_col, status_icon) = if !pref.enabled {
                ("Off", muted, None)
            } else {
                match acc_opt.map(|a| &a.freshness) {
                    Some(FreshnessState::Current) => {
                        ("Connected", succ, Some(IconKind::CheckCircle))
                    }
                    Some(FreshnessState::Stale { .. }) => {
                        ("Stale · cached", cau, Some(IconKind::Warning))
                    }
                    Some(FreshnessState::RateLimited { .. }) => {
                        ("Rate limited", cau, Some(IconKind::Hourglass))
                    }
                    Some(FreshnessState::AuthRequired { .. }) => {
                        ("Auth needed", cau, Some(IconKind::Warning))
                    }
                    Some(FreshnessState::Unavailable { .. }) => {
                        ("Unavailable", cau, Some(IconKind::Warning))
                    }
                    Some(FreshnessState::NotConfigured { .. }) => {
                        if row.provider == ProviderId::Antigravity {
                            ("Sign in below", sec, Some(IconKind::Clock))
                        } else {
                            ("Auto-detect / CLI", sec, Some(IconKind::Clock))
                        }
                    }
                    None => ("Pending refresh", sec, Some(IconKind::Clock)),
                }
            };

            let mut st_x = inner_x + 40.0;
            if let Some(ico) = status_icon {
                draw_icon(canvas, ico, st_x + 5.0, ry + 30.0, 9.5, status_col);
                st_x += 13.0;
            }
            text.draw_text(
                canvas,
                status_txt,
                TextStyle::Small,
                RectF::new(st_x, ry + 22.5, 175.0, 15.0),
                status_col,
                prefer_dwrite,
            );

            canvas.draw_switch(
                RectF::new(
                    row.track_switch_rect.x,
                    row.track_switch_rect.y + dy,
                    row.track_switch_rect.w,
                    row.track_switch_rect.h,
                ),
                pref.enabled,
                false,
                pal,
                alpha,
            );
            canvas.draw_switch(
                RectF::new(
                    row.notch_switch_rect.x,
                    row.notch_switch_rect.y + dy,
                    row.notch_switch_rect.w,
                    row.notch_switch_rect.h,
                ),
                pref.enabled && pref.show_in_notch,
                !pref.enabled,
                pal,
                alpha,
            );

            for (kind, cr, label) in &row.window_checks {
                let adj = RectF::new(cr.x, cr.y + dy, cr.w, cr.h);
                let checked = pref.pinned_windows.contains(kind);
                canvas.draw_checkbox(
                    RectF::new(adj.x, adj.y + 2.0, 14.0, 14.0),
                    checked,
                    !pref.show_in_notch,
                    pal,
                    alpha,
                );
                text.draw_text(
                    canvas,
                    label,
                    TextStyle::Small,
                    RectF::new(adj.x + 19.0, adj.y, adj.w - 19.0, adj.h),
                    if checked { prim } else { sec },
                    prefer_dwrite,
                );
            }
        }

        if idx + 1 < row_count {
            let line_y = ry + row.rect.h;
            canvas.draw_line_aa(inner_x + 40.0, line_y, pbox.right(), line_y, 0.75, hair);
        }
    }

    // Accounts box.
    text.draw_text(
        canvas,
        "Accounts",
        TextStyle::Section,
        RectF::new(inner_x + 4.0, si.accounts_heading_y + dy, 140.0, 20.0),
        prim,
        prefer_dwrite,
    );
    let abox = RectF::new(
        si.accounts_box_rect.x,
        si.accounts_box_rect.y + dy,
        si.accounts_box_rect.w,
        si.accounts_box_rect.h,
    );
    canvas.draw_glass_card(abox, 16.0, pal, alpha);

    let accs: Vec<&AccountSnapshot> = input
        .snapshots
        .iter()
        .find(|s| s.provider == ProviderId::Antigravity)
        .map(|s| {
            s.accounts
                .iter()
                .filter(|a| !matches!(a.freshness, FreshnessState::NotConfigured { .. }))
                .collect()
        })
        .unwrap_or_default();

    for (idx, row_r, rm_r) in &si.account_row_rects {
        let rr = RectF::new(row_r.x, row_r.y + dy, row_r.w, row_r.h);
        if let Some(a) = accs.get(*idx) {
            let title = if let Some(plan) = &a.plan_name {
                format!("{} · {}", a.account_label, plan)
            } else {
                a.account_label.clone()
            };
            text.draw_text(
                canvas,
                &title,
                TextStyle::Body,
                RectF::new(rr.x + 14.0, rr.y, rr.w - 92.0, rr.h),
                prim,
                prefer_dwrite,
            );
        }
        let adj_rm = RectF::new(rm_r.x, rm_r.y + dy, rm_r.w, rm_r.h);
        canvas.draw_glass_surface(
            adj_rm,
            12.0,
            pal.capsule_fill,
            pal.card_bottom,
            pal.card_rim_top,
            pal.card_rim_mid,
            pal.card_rim_bottom,
            alpha,
        );
        text.draw_text(canvas, "Remove", TextStyle::SmallCenter, adj_rm, sec, prefer_dwrite);
        canvas.draw_line_aa(rr.x + 14.0, rr.bottom(), rr.right(), rr.bottom(), 0.75, hair);
    }

    let add_r = RectF::new(
        si.add_account_row_rect.x,
        si.add_account_row_rect.y + dy,
        si.add_account_row_rect.w,
        si.add_account_row_rect.h,
    );
    let add_lbl = if input.oauth_pending {
        "Waiting for sign-in · Cancel"
    } else {
        "+ Add Google account"
    };
    text.draw_text(
        canvas,
        add_lbl,
        TextStyle::BodyMed,
        RectF::new(add_r.x + 14.0, add_r.y, add_r.w - 28.0, add_r.h),
        acc,
        prefer_dwrite,
    );

    // Behavior / General box.
    text.draw_text(
        canvas,
        "Behavior",
        TextStyle::Section,
        RectF::new(inner_x + 4.0, si.general_heading_y + dy, 140.0, 20.0),
        prim,
        prefer_dwrite,
    );
    let gbox = RectF::new(
        si.general_box_rect.x,
        si.general_box_rect.y + dy,
        si.general_box_rect.w,
        si.general_box_rect.h,
    );
    canvas.draw_glass_card(gbox, 16.0, pal, alpha);

    let mut gy = gbox.y;
    text.draw_text(
        canvas,
        "Numbers",
        TextStyle::Body,
        RectF::new(inner_x + 14.0, gy, 120.0, 38.0),
        prim,
        prefer_dwrite,
    );
    let n_idx = if input.cfg.number_mode == NumberMode::Used { 1 } else { 0 };
    draw_segmented_control(
        canvas,
        text,
        RectF::new(si.numbers_seg_rect.x, si.numbers_seg_rect.y + dy, si.numbers_seg_rect.w, si.numbers_seg_rect.h),
        &["Left", "Used"],
        n_idx as f32,
        n_idx,
        true,
        pal,
        alpha,
        prefer_dwrite,
    );
    gy += 38.0;
    canvas.draw_line_aa(inner_x + 14.0, gy, gbox.right(), gy, 0.75, hair);

    text.draw_text(
        canvas,
        "Position",
        TextStyle::Body,
        RectF::new(inner_x + 14.0, gy, 100.0, 38.0),
        prim,
        prefer_dwrite,
    );
    let pl_idx = NotchPlacement::ALL
        .iter()
        .position(|p| *p == input.cfg.placement)
        .unwrap_or(0);
    draw_segmented_control(
        canvas,
        text,
        RectF::new(si.placement_seg_rect.x, si.placement_seg_rect.y + dy, si.placement_seg_rect.w, si.placement_seg_rect.h),
        &["Notch", "Below", "Right", "Left"],
        pl_idx as f32,
        pl_idx,
        false,
        pal,
        alpha,
        prefer_dwrite,
    );
    gy += 38.0;
    canvas.draw_line_aa(inner_x + 14.0, gy, gbox.right(), gy, 0.75, hair);

    let ref_lbl = if input.cfg.refresh_minutes == 1 {
        "Every minute".to_string()
    } else {
        format!("Every {} minutes", input.cfg.refresh_minutes)
    };
    draw_cycle_row(
        canvas,
        text,
        pal,
        inner_x,
        gbox.right(),
        gy,
        "Refresh",
        RectF::new(si.refresh_btn_rect.x, si.refresh_btn_rect.y + dy, si.refresh_btn_rect.w, si.refresh_btn_rect.h),
        &ref_lbl,
        alpha,
        prefer_dwrite,
    );
    gy += 38.0;
    canvas.draw_line_aa(inner_x + 14.0, gy, gbox.right(), gy, 0.75, hair);

    text.draw_text(
        canvas,
        "Appearance",
        TextStyle::Body,
        RectF::new(inner_x + 14.0, gy, 120.0, 38.0),
        prim,
        prefer_dwrite,
    );
    let tm_idx = match input.cfg.theme {
        ThemeMode::System => 0,
        ThemeMode::Dark => 1,
        ThemeMode::Light => 2,
    };
    draw_segmented_control(
        canvas,
        text,
        RectF::new(si.theme_seg_rect.x, si.theme_seg_rect.y + dy, si.theme_seg_rect.w, si.theme_seg_rect.h),
        &["Auto", "Dark", "Light"],
        tm_idx as f32,
        tm_idx,
        false,
        pal,
        alpha,
        prefer_dwrite,
    );
    gy += 38.0;
    canvas.draw_line_aa(inner_x + 14.0, gy, gbox.right(), gy, 0.75, hair);

    let toggle_rows = [
        ("Expand on hover", input.cfg.hover_to_expand, si.hover_switch_rect),
        ("Hide in fullscreen", input.cfg.hide_in_fullscreen, si.fullscreen_switch_rect),
        ("Launch at login", input.cfg.launch_at_login, si.login_switch_rect),
        ("Quota alerts", input.cfg.alerts_enabled, si.alerts_switch_rect),
        ("Skip splash", input.cfg.skip_splash, si.skip_splash_switch_rect),
    ];
    for (lbl, on, sw_r) in toggle_rows {
        text.draw_text(
            canvas,
            lbl,
            TextStyle::Body,
            RectF::new(inner_x + 14.0, gy, 240.0, 36.0),
            prim,
            prefer_dwrite,
        );
        canvas.draw_switch(
            RectF::new(sw_r.x, sw_r.y + dy, sw_r.w, sw_r.h),
            on,
            false,
            pal,
            alpha,
        );
        gy += 36.0;
        canvas.draw_line_aa(inner_x + 14.0, gy, gbox.right(), gy, 0.75, hair);
    }

    let mon_lbl = format_monitor_target_label(&input.cfg.monitor_target);
    draw_cycle_row(
        canvas,
        text,
        pal,
        inner_x,
        gbox.right(),
        gy,
        "Monitor",
        RectF::new(si.monitor_btn_rect.x, si.monitor_btn_rect.y + dy, si.monitor_btn_rect.w, si.monitor_btn_rect.h),
        &mon_lbl,
        alpha,
        prefer_dwrite,
    );
    gy += 38.0;
    canvas.draw_line_aa(inner_x + 14.0, gy, gbox.right(), gy, 0.75, hair);

    let hk_lbl = input
        .cfg
        .global_hotkey
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Off");
    draw_cycle_row(
        canvas,
        text,
        pal,
        inner_x,
        gbox.right(),
        gy,
        "Global hotkey",
        RectF::new(si.hotkey_btn_rect.x, si.hotkey_btn_rect.y + dy, si.hotkey_btn_rect.w, si.hotkey_btn_rect.h),
        hk_lbl,
        alpha,
        prefer_dwrite,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_cycle_row(
    canvas: &mut Canvas<'_>,
    text: &mut TextEngine,
    pal: &ThemePalette,
    inner_x: f32,
    box_right: f32,
    y: f32,
    title: &str,
    btn_rect: RectF,
    value_label: &str,
    alpha: f32,
    prefer_dwrite: bool,
) {
    let _ = box_right;
    text.draw_text(
        canvas,
        title,
        TextStyle::Body,
        RectF::new(inner_x + 14.0, y, 140.0, 38.0),
        pal.text_primary.mul_alpha(alpha),
        prefer_dwrite,
    );
    canvas.draw_glass_surface(
        btn_rect,
        12.0,
        pal.capsule_fill,
        pal.card_bottom,
        pal.card_rim_top,
        pal.card_rim_mid,
        pal.card_rim_bottom,
        alpha,
    );
    text.draw_text(
        canvas,
        value_label,
        TextStyle::SmallCenter,
        RectF::new(btn_rect.x + 6.0, btn_rect.y, btn_rect.w - 22.0, btn_rect.h),
        pal.text_primary.mul_alpha(alpha),
        prefer_dwrite,
    );
    draw_icon(
        canvas,
        IconKind::ChevronUpDown,
        btn_rect.right() - 12.0,
        btn_rect.y + btn_rect.h * 0.5,
        10.5,
        pal.text_secondary.mul_alpha(alpha),
    );
}

pub fn format_monitor_target_label(target: &str) -> String {
    match target.trim().to_ascii_lowercase().as_str() {
        "" | "primary" => "Primary".to_string(),
        "cursor" => "Follow cursor".to_string(),
        idx_str => match idx_str.parse::<usize>() {
            Ok(i) => format!("Display {}", i + 1),
            Err(_) => "Primary".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_idle_surface_stays_tiny_and_zero_dwrite() {
        let mut engine = SkiveEngine::new();
        let cfg = AppConfig::default();
        let now = Utc::now();
        let area = DesktopWorkArea::default();
        let input = RenderInput {
            cfg: &cfg,
            snapshots: &[],
            sparklines: &[],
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
        };
        let plan = SkiveEngine::plan_frame(&input, 96, true);
        assert!(plan.w_px <= 220, "expected tiny collapsed width, got {}", plan.w_px);
        assert!(plan.h_px <= 36, "expected collapsed height <= 36, got {}", plan.h_px);
        assert!(plan.crop_x_px > 0);
        let mut bits = vec![0u8; (plan.w_px * plan.h_px * 4) as usize];
        engine.render_into_surface(&mut bits, &plan, &input, 96, false);
        // DirectWrite must NOT have loaded on collapsed idle render!
        assert!(!engine.text.is_dwrite_loaded());
        let non_zero = bits.chunks_exact(4).filter(|p| p[3] > 0).count();
        assert!(non_zero > 500, "collapsed notch rendered empty pixels: {non_zero}");
    }
}
