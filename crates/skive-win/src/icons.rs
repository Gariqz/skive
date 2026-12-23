//! Pure-Rust SDF geometric icons + Skive precision brand mark.
//! Zero Direct2D, zero COM, zero raster assets.

use crate::sdf::Canvas;
use skive_core::ui::layout::RectF;
use skive_core::ui::theme::{ColorRgba, ThemePalette};

#[derive(Debug, Clone, Copy)]
pub enum IconKind {
    SkiveMark,
    NotchBars,
    Refresh,
    Settings,
    Back,
    Pin(bool),
    Check,
    CheckCircle,
    Clock,
    Hourglass,
    Warning,
    Plus,
    ChevronUpDown,
}

/// Fills a right-beveled horizontal bar matching `assets/brand/skive-mark.svg`
/// (`x_left` straight, `x_right` slopes `-0.5` down across `[y0, y1]`).
fn fill_bevel_bar(
    canvas: &mut Canvas<'_>,
    ox: f32,
    oy: f32,
    s: f32,
    x0: f32,
    y0: f32,
    x_top_right: f32,
    y1: f32,
    col: ColorRgba,
) {
    let sc = canvas.scale;
    let px_y0 = ((oy + y0) * sc).floor() as i32;
    let px_y1 = ((oy + y1) * sc).ceil() as i32;
    let px_x0 = ((ox + x0) * sc).floor() as i32;
    let max_x = ((ox + x_top_right) * sc).ceil() as i32;
    for py in px_y0..=px_y1 {
        let yd = (py as f32 + 0.5) / sc - oy;
        let cy_cov = ((yd - y0).min(y1 - yd) * sc + 0.5).clamp(0.0, 1.0);
        if cy_cov <= 0.0 {
            continue;
        }
        let xr = x_top_right - 0.5 * (yd - y0);
        for px in px_x0..=max_x {
            let xd = (px as f32 + 0.5) / sc - ox;
            let cx_left = ((xd - x0) * sc + 0.5).clamp(0.0, 1.0);
            let cx_right = ((xr - xd) * sc + 0.5).clamp(0.0, 1.0);
            let cov = cy_cov * cx_left.min(cx_right);
            if cov > 0.002 {
                let a = col.a * cov;
                canvas.blend_px_raw(px, py, col.r, col.g, col.b, a);
            }
        }
    }
    let _ = s;
}

/// Draws the Skive app tile mark (used on the splash screen) matching `skive-app-icon.svg`:
/// obsidian rounded bezel + 4 diagonal-bevel gauge bars (`slope -0.5`).
pub fn draw_skive_app_tile(
    canvas: &mut Canvas<'_>,
    cx: f32,
    cy: f32,
    size: f32,
    pal: &ThemePalette,
    alpha: f32,
) {
    let half = size * 0.5;
    let rect = RectF::new(cx - half, cy - half, size, size);
    let r = size * 0.24;

    let top_bg = if pal.is_dark {
        ColorRgba::from_hex(0x131922, 1.0)
    } else {
        ColorRgba::from_hex(0x101722, 1.0)
    };
    let bot_bg = ColorRgba::from_hex(0x07090D, 1.0);
    canvas.fill_rounded_rect_vgrad(rect, r, top_bg.mul_alpha(alpha), bot_bg.mul_alpha(alpha));
    canvas.stroke_rounded_rect_vgrad(
        rect,
        r,
        1.1,
        ColorRgba::from_hex(0xFFFFFF, 0.22 * alpha),
        ColorRgba::from_hex(0x22D3EE, 0.20 * alpha),
        ColorRgba::from_hex(0xFFFFFF, 0.08 * alpha),
    );

    // Coordinates scaled directly from assets/brand/skive-mark.svg (64x64 viewBox).
    let s = size / 64.0;
    let ox = rect.x;
    let oy = rect.y;
    let cyan = ColorRgba::from_hex(0x22D3EE, 0.98 * alpha);
    let ink = ColorRgba::from_hex(0xF3F6FA, 1.0);
    fill_bevel_bar(canvas, ox, oy, s, 13.0 * s, 10.0 * s, 57.0 * s, 22.0 * s, cyan);
    fill_bevel_bar(
        canvas,
        ox,
        oy,
        s,
        13.0 * s,
        27.0 * s,
        48.5 * s,
        33.0 * s,
        ink.mul_alpha(0.95 * alpha),
    );
    fill_bevel_bar(
        canvas,
        ox,
        oy,
        s,
        13.0 * s,
        38.0 * s,
        43.0 * s,
        44.0 * s,
        ink.mul_alpha(0.68 * alpha),
    );
    fill_bevel_bar(
        canvas,
        ox,
        oy,
        s,
        13.0 * s,
        49.0 * s,
        37.5 * s,
        55.0 * s,
        ink.mul_alpha(0.38 * alpha),
    );
}

/// Draws the Skive precision vector mark inline (14-20 px) matching `assets/brand/skive-mark.svg`.
pub fn draw_skive_mark(canvas: &mut Canvas<'_>, cx: f32, cy: f32, size: f32, col: ColorRgba) {
    let s = size / 64.0;
    let ox = cx - size * 0.5;
    let oy = cy - size * 0.5;
    fill_bevel_bar(canvas, ox, oy, s, 13.0 * s, 10.0 * s, 57.0 * s, 22.0 * s, col);
    fill_bevel_bar(canvas, ox, oy, s, 13.0 * s, 27.0 * s, 48.5 * s, 33.0 * s, col);
    fill_bevel_bar(
        canvas,
        ox,
        oy,
        s,
        13.0 * s,
        38.0 * s,
        43.0 * s,
        44.0 * s,
        col.mul_alpha(0.72),
    );
    fill_bevel_bar(
        canvas,
        ox,
        oy,
        s,
        13.0 * s,
        49.0 * s,
        37.5 * s,
        55.0 * s,
        col.mul_alpha(0.40),
    );
}

pub fn draw_refresh_rotated(
    canvas: &mut Canvas<'_>,
    cx: f32,
    cy: f32,
    size: f32,
    col: ColorRgba,
    angle_rad: f32,
) {
    let s = size / 16.0;
    let sw = (1.5 * s).max(1.05);
    let r = 5.2 * s;
    let start_a = -0.35 + angle_rad;
    let sweep = 4.9;
    canvas.draw_arc_aa(cx, cy, r, start_a, sweep, sw, col);

    let rot = |px: f32, py: f32| -> (f32, f32) {
        let lx = (px - 8.0) * s;
        let ly = (py - 8.0) * s;
        let c = angle_rad.cos();
        let sn = angle_rad.sin();
        (cx + lx * c - ly * sn, cy + lx * sn + ly * c)
    };
    let (p0x, p0y) = rot(11.3, 3.0);
    let (p1x, p1y) = rot(13.2, 6.0);
    let (p2x, p2y) = rot(10.0, 6.4);
    canvas.draw_line_aa(p0x, p0y, p1x, p1y, sw, col);
    canvas.draw_line_aa(p1x, p1y, p2x, p2y, sw, col);
}

pub fn draw_icon(
    canvas: &mut Canvas<'_>,
    kind: IconKind,
    cx: f32,
    cy: f32,
    size: f32,
    col: ColorRgba,
) {
    if col.a <= 0.001 {
        return;
    }
    let s = size / 16.0;
    let ox = cx - size * 0.5;
    let oy = cy - size * 0.5;
    let sw = (1.45 * s).max(1.05);
    let pt = |px: f32, py: f32| -> (f32, f32) { (ox + px * s, oy + py * s) };

    match kind {
        IconKind::SkiveMark => {
            draw_skive_mark(canvas, cx, cy, size, col);
        }
        IconKind::NotchBars => {
            let bw = 2.6 * s;
            let bars = [(2.5, 4.0, 9.5), (6.7, 2.0, 11.5), (10.9, 6.0, 7.5)];
            for (bx, by, bh) in bars {
                canvas.fill_rounded_rect(
                    RectF::new(ox + bx * s, oy + by * s, bw, bh * s),
                    bw * 0.5,
                    col,
                );
            }
        }
        IconKind::Refresh => {
            draw_refresh_rotated(canvas, cx, cy, size, col, 0.0);
        }
        IconKind::Settings => {
            canvas.stroke_circle(cx, cy, 4.2 * s, sw, col);
            canvas.stroke_circle(cx, cy, 1.5 * s, sw * 0.9, col);
            for (x0, y0, x1, y1) in [
                (8.0, 1.6, 8.0, 3.3),
                (8.0, 12.7, 8.0, 14.4),
                (1.6, 8.0, 3.3, 8.0),
                (12.7, 8.0, 14.4, 8.0),
                (3.4, 3.4, 4.6, 4.6),
                (11.4, 11.4, 12.6, 12.6),
                (12.6, 3.4, 11.4, 4.6),
                (4.6, 11.4, 3.4, 12.6),
            ] {
                let (ax, ay) = pt(x0, y0);
                let (bx, by) = pt(x1, y1);
                canvas.draw_line_aa(ax, ay, bx, by, sw, col);
            }
        }
        IconKind::Back => {
            let (ax, ay) = pt(10.0, 3.2);
            let (bx, by) = pt(5.2, 8.0);
            let (cx1, cy1) = pt(10.0, 12.8);
            canvas.draw_line_aa(ax, ay, bx, by, sw * 1.15, col);
            canvas.draw_line_aa(bx, by, cx1, cy1, sw * 1.15, col);
        }
        IconKind::Pin(pinned) => {
            if pinned {
                // Filled pin head bar + waist + flange base.
                canvas.fill_rounded_rect(
                    RectF::new(ox + 4.9 * s, oy + 2.6 * s, 6.2 * s, 2.2 * s),
                    0.9 * s,
                    col,
                );
                canvas.fill_rounded_rect(
                    RectF::new(ox + 5.9 * s, oy + 4.4 * s, 4.2 * s, 3.6 * s),
                    0.6 * s,
                    col,
                );
                canvas.fill_rounded_rect(
                    RectF::new(ox + 3.8 * s, oy + 7.6 * s, 8.4 * s, 2.0 * s),
                    0.9 * s,
                    col,
                );
            } else {
                let pts = [
                    pt(5.2, 3.0),
                    pt(10.8, 3.0),
                    pt(9.8, 6.8),
                    pt(12.0, 9.2),
                    pt(4.0, 9.2),
                    pt(6.2, 6.8),
                    pt(5.2, 3.0),
                ];
                canvas.draw_polyline_aa(&pts, sw, col);
            }
            let (sx, sy) = pt(8.0, 9.2);
            let (ex, ey) = pt(8.0, 14.0);
            canvas.draw_line_aa(sx, sy, ex, ey, sw, col);
        }
        IconKind::Check => {
            let (ax, ay) = pt(3.5, 8.4);
            let (bx, by) = pt(6.7, 11.6);
            let (cx1, cy1) = pt(12.8, 4.6);
            canvas.draw_line_aa(ax, ay, bx, by, sw * 1.25, col);
            canvas.draw_line_aa(bx, by, cx1, cy1, sw * 1.25, col);
        }
        IconKind::CheckCircle => {
            canvas.stroke_circle(cx, cy, 5.8 * s, sw, col);
            let (ax, ay) = pt(5.2, 8.2);
            let (bx, by) = pt(7.2, 10.2);
            let (cx1, cy1) = pt(11.0, 6.0);
            canvas.draw_line_aa(ax, ay, bx, by, sw * 1.1, col);
            canvas.draw_line_aa(bx, by, cx1, cy1, sw * 1.1, col);
        }
        IconKind::Clock => {
            canvas.stroke_circle(cx, cy, 5.6 * s, sw, col);
            let (ax, ay) = pt(8.0, 4.7);
            let (bx, by) = pt(8.0, 8.2);
            let (cx1, cy1) = pt(10.5, 9.6);
            canvas.draw_line_aa(ax, ay, bx, by, sw, col);
            canvas.draw_line_aa(bx, by, cx1, cy1, sw, col);
        }
        IconKind::Hourglass => {
            let pts = [
                pt(4.2, 2.5),
                pt(11.8, 2.5),
                pt(8.0, 8.0),
                pt(11.8, 13.5),
                pt(4.2, 13.5),
                pt(8.0, 8.0),
                pt(4.2, 2.5),
            ];
            canvas.draw_polyline_aa(&pts, sw, col);
        }
        IconKind::Warning => {
            let pts = [pt(8.0, 2.6), pt(13.8, 13.0), pt(2.2, 13.0), pt(8.0, 2.6)];
            canvas.draw_polyline_aa(&pts, sw, col);
            let (ax, ay) = pt(8.0, 6.4);
            let (bx, by) = pt(8.0, 9.6);
            canvas.draw_line_aa(ax, ay, bx, by, sw, col);
            let (dx, dy) = pt(8.0, 11.4);
            canvas.fill_circle(dx, dy, sw * 0.58, col);
        }
        IconKind::Plus => {
            let (ax, ay) = pt(8.0, 3.2);
            let (bx, by) = pt(8.0, 12.8);
            let (cx0, cy0) = pt(3.2, 8.0);
            let (cx1, cy1) = pt(12.8, 8.0);
            canvas.draw_line_aa(ax, ay, bx, by, sw, col);
            canvas.draw_line_aa(cx0, cy0, cx1, cy1, sw, col);
        }
        IconKind::ChevronUpDown => {
            let (a0x, a0y) = pt(5.0, 6.2);
            let (a1x, a1y) = pt(8.0, 3.3);
            let (a2x, a2y) = pt(11.0, 6.2);
            canvas.draw_line_aa(a0x, a0y, a1x, a1y, sw, col);
            canvas.draw_line_aa(a1x, a1y, a2x, a2y, sw, col);

            let (b0x, b0y) = pt(5.0, 9.8);
            let (b1x, b1y) = pt(8.0, 12.7);
            let (b2x, b2y) = pt(11.0, 9.8);
            canvas.draw_line_aa(b0x, b0y, b1x, b1y, sw, col);
            canvas.draw_line_aa(b1x, b1y, b2x, b2y, sw, col);
        }
    }
}
