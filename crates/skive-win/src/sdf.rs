//! Analytical anti-aliased CPU SDF rasterizer writing premultiplied BGRA directly
//! into a Win32 DIB section (`LayeredSurface.bits`). Zero D2D, zero WIC, zero COM.

use skive_core::ui::layout::RectF;
use skive_core::ui::theme::{ColorRgba, ThemePalette};

#[derive(Debug, Clone, Copy)]
struct ClipPx {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

pub struct Canvas<'a> {
    bits: &'a mut [u8],
    pub w: u32,
    pub h: u32,
    pub scale: f32,
    pub origin_x_dip: f32,
    pub origin_y_dip: f32,
    clip_stack: Vec<ClipPx>,
}

impl<'a> Canvas<'a> {
    pub fn new(bits: &'a mut [u8], w: u32, h: u32, dpi: u32) -> Self {
        let mut clip_stack = Vec::with_capacity(4);
        clip_stack.push(ClipPx {
            x0: 0,
            y0: 0,
            x1: w as i32,
            y1: h as i32,
        });
        Self {
            bits,
            w,
            h,
            scale: (dpi as f32 / 96.0).max(1.0),
            origin_x_dip: 0.0,
            origin_y_dip: 0.0,
            clip_stack,
        }
    }

    pub fn set_origin_dip(&mut self, ox: f32, oy: f32) {
        self.origin_x_dip = ox;
        self.origin_y_dip = oy;
    }

    pub fn clear_transparent(&mut self) {
        let end = ((self.w as usize) * (self.h as usize) * 4).min(self.bits.len());
        self.bits[..end].fill(0);
    }

    pub fn clear_solid(&mut self, col: ColorRgba) {
        let a = (col.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (col.b.clamp(0.0, 1.0) * col.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (col.g.clamp(0.0, 1.0) * col.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        let r = (col.r.clamp(0.0, 1.0) * col.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        let px = [b, g, r, a];
        let end = ((self.w as usize) * (self.h as usize) * 4).min(self.bits.len());
        for chunk in self.bits[..end].chunks_exact_mut(4) {
            chunk.copy_from_slice(&px);
        }
    }

    #[inline]
    fn clip(&self) -> ClipPx {
        self.clip_stack.last().copied().unwrap_or(ClipPx {
            x0: 0,
            y0: 0,
            x1: self.w as i32,
            y1: self.h as i32,
        })
    }

    pub fn push_clip(&mut self, rect_dip: RectF) {
        let s = self.scale;
        let cur = self.clip();
        let x0 = ((rect_dip.x - self.origin_x_dip) * s).floor() as i32;
        let y0 = ((rect_dip.y - self.origin_y_dip) * s).floor() as i32;
        let x1 = ((rect_dip.right() - self.origin_x_dip) * s).ceil() as i32;
        let y1 = ((rect_dip.bottom() - self.origin_y_dip) * s).ceil() as i32;
        self.clip_stack.push(ClipPx {
            x0: x0.max(cur.x0),
            y0: y0.max(cur.y0),
            x1: x1.min(cur.x1),
            y1: y1.min(cur.y1),
        });
    }

    pub fn pop_clip(&mut self) {
        if self.clip_stack.len() > 1 {
            self.clip_stack.pop();
        }
    }

    #[inline]
    fn to_px_x(&self, x_dip: f32) -> f32 {
        (x_dip - self.origin_x_dip) * self.scale
    }

    #[inline]
    fn to_px_y(&self, y_dip: f32) -> f32 {
        (y_dip - self.origin_y_dip) * self.scale
    }

    #[inline]
    fn bounds_for(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<ClipPx> {
        let c = self.clip();
        let ix0 = (x0.floor() as i32).max(c.x0);
        let iy0 = (y0.floor() as i32).max(c.y0);
        let ix1 = (x1.ceil() as i32).min(c.x1);
        let iy1 = (y1.ceil() as i32).min(c.y1);
        if ix0 >= ix1 || iy0 >= iy1 {
            None
        } else {
            Some(ClipPx {
                x0: ix0,
                y0: iy0,
                x1: ix1,
                y1: iy1,
            })
        }
    }

    /// Blends a premultiplied BGRA pixel over destination `(x, y)` using source-over.
    #[inline]
    pub fn blend_px_raw(&mut self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
        let c = self.clip();
        if x < c.x0 || x >= c.x1 || y < c.y0 || y >= c.y1 {
            return;
        }
        let sa = a.clamp(0.0, 1.0);
        if sa <= 0.001 {
            return;
        }
        let idx = ((y as usize) * (self.w as usize) + (x as usize)) * 4;
        if idx + 3 >= self.bits.len() {
            return;
        }
        let inv = 1.0 - sa;
        let sb = b * sa * 255.0;
        let sg = g * sa * 255.0;
        let sr = r * sa * 255.0;
        let sa255 = sa * 255.0;

        if sa >= 0.998 {
            self.bits[idx] = sb.round().clamp(0.0, 255.0) as u8;
            self.bits[idx + 1] = sg.round().clamp(0.0, 255.0) as u8;
            self.bits[idx + 2] = sr.round().clamp(0.0, 255.0) as u8;
            self.bits[idx + 3] = 255;
        } else {
            self.bits[idx] = (sb + self.bits[idx] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            self.bits[idx + 1] = (sg + self.bits[idx + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            self.bits[idx + 2] = (sr + self.bits[idx + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            self.bits[idx + 3] = (sa255 + self.bits[idx + 3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
        }
    }

    #[inline]
    pub fn blend_px_alpha_u8(&mut self, x: i32, y: i32, col: ColorRgba, cov_u8: u8) {
        if cov_u8 == 0 {
            return;
        }
        let a = col.a * (cov_u8 as f32 / 255.0);
        self.blend_px_raw(x, y, col.r, col.g, col.b, a);
    }

    pub fn fill_rect(&mut self, rect: RectF, col: ColorRgba) {
        if col.a <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let x0 = self.to_px_x(rect.x);
        let y0 = self.to_px_y(rect.y);
        let x1 = self.to_px_x(rect.right());
        let y1 = self.to_px_y(rect.bottom());
        let Some(b) = self.bounds_for(x0, y0, x1, y1) else {
            return;
        };
        let w = self.w as usize;
        for py in b.y0..b.y1 {
            let cy = py as f32 + 0.5;
            let cov_y = (y1.min(cy + 0.5) - y0.max(cy - 0.5)).clamp(0.0, 1.0);
            if cov_y <= 0.001 {
                continue;
            }
            let row_off = (py as usize) * w * 4;
            for px in b.x0..b.x1 {
                let cx = px as f32 + 0.5;
                let cov_x = (x1.min(cx + 0.5) - x0.max(cx - 0.5)).clamp(0.0, 1.0);
                let sa = col.a * cov_x * cov_y;
                if sa <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, sa);
            }
        }
    }

    pub fn fill_rounded_rect(&mut self, rect: RectF, radius_dip: f32, col: ColorRgba) {
        self.fill_rounded_rect_vgrad(rect, radius_dip, col, col);
    }

    pub fn fill_rounded_rect_vgrad(
        &mut self,
        rect: RectF,
        radius_dip: f32,
        top: ColorRgba,
        bot: ColorRgba,
    ) {
        if (top.a <= 0.001 && bot.a <= 0.001) || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let s = self.scale;
        let x0 = self.to_px_x(rect.x);
        let y0 = self.to_px_y(rect.y);
        let w_px = rect.w * s;
        let h_px = rect.h * s;
        let rad = (radius_dip * s).min(w_px * 0.5).min(h_px * 0.5).max(0.0);
        let cx = x0 + w_px * 0.5;
        let cy = y0 + h_px * 0.5;
        let hx = w_px * 0.5;
        let hy = h_px * 0.5;
        let Some(b) = self.bounds_for(x0 - 1.0, y0 - 1.0, x0 + w_px + 1.0, y0 + h_px + 1.0) else {
            return;
        };
        let inv_h = 1.0 / h_px.max(1.0);
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let fy = py as f32 + 0.5;
            let t = ((fy - y0) * inv_h).clamp(0.0, 1.0);
            let col = ColorRgba::lerp(top, bot, t);
            if col.a <= 0.001 {
                continue;
            }
            let dy = (fy - cy).abs();
            let row_off = (py as usize) * stride * 4;
            let interior_y = dy <= hy - rad;
            for px in b.x0..b.x1 {
                let fx = px as f32 + 0.5;
                let dx = (fx - cx).abs();
                let sd = if interior_y && dx <= hx - 1.0 {
                    -2.0
                } else {
                    sd_rounded_box(dx, dy, hx, hy, rad)
                };
                let cov = (0.5 - sd).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, col.a * cov);
            }
        }
    }

    pub fn stroke_rounded_rect(
        &mut self,
        rect: RectF,
        radius_dip: f32,
        stroke_dip: f32,
        col: ColorRgba,
    ) {
        self.stroke_rounded_rect_vgrad(rect, radius_dip, stroke_dip, col, col, col);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_rounded_rect_vgrad(
        &mut self,
        rect: RectF,
        radius_dip: f32,
        stroke_dip: f32,
        rim_top: ColorRgba,
        rim_mid: ColorRgba,
        rim_bot: ColorRgba,
    ) {
        if (rim_top.a <= 0.001 && rim_mid.a <= 0.001 && rim_bot.a <= 0.001)
            || rect.w <= 0.0
            || rect.h <= 0.0
        {
            return;
        }
        let s = self.scale;
        let sw = (stroke_dip * s).max(0.75);
        let half_sw = sw * 0.5;
        let x0 = self.to_px_x(rect.x);
        let y0 = self.to_px_y(rect.y);
        let w_px = rect.w * s;
        let h_px = rect.h * s;
        let rad = (radius_dip * s).min(w_px * 0.5).min(h_px * 0.5).max(0.0);
        let cx = x0 + w_px * 0.5;
        let cy = y0 + h_px * 0.5;
        let hx = w_px * 0.5;
        let hy = h_px * 0.5;
        let pad = half_sw + 1.5;
        let Some(b) = self.bounds_for(x0 - pad, y0 - pad, x0 + w_px + pad, y0 + h_px + pad) else {
            return;
        };
        let inv_h = 1.0 / h_px.max(1.0);
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let fy = py as f32 + 0.5;
            let t = ((fy - y0) * inv_h).clamp(0.0, 1.0);
            let col = lerp3(rim_top, rim_mid, rim_bot, 0.45, t);
            if col.a <= 0.001 {
                continue;
            }
            let dy = (fy - cy).abs();
            let row_off = (py as usize) * stride * 4;
            let inside_band_y = dy < hy - rad.max(sw + 1.5);
            for px in b.x0..b.x1 {
                let fx = px as f32 + 0.5;
                let dx = (fx - cx).abs();
                if inside_band_y && dx < hx - sw - 1.5 {
                    continue;
                }
                let sd = sd_rounded_box(dx, dy, hx, hy, rad);
                let ring = sd.abs() - half_sw;
                let cov = (0.5 - ring).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, col.a * cov);
            }
        }
    }

    pub fn fill_notch_vgrad(
        &mut self,
        rect: RectF,
        ear_r_dip: f32,
        bot_r_dip: f32,
        top: ColorRgba,
        bot: ColorRgba,
    ) {
        let s = self.scale;
        let x0 = self.to_px_x(rect.x);
        let x1 = self.to_px_x(rect.right());
        let y0 = self.to_px_y(rect.y);
        let y1 = self.to_px_y(rect.bottom());
        let er = (ear_r_dip * s).min(x0.max(0.0)).max(0.0);
        let br = (bot_r_dip * s)
            .min((x1 - x0) * 0.45)
            .min((y1 - y0) * 0.48)
            .max(0.0);
        let Some(b) = self.bounds_for(x0 - er - 1.0, y0 - 1.0, x1 + er + 1.0, y1 + 1.0) else {
            return;
        };
        let inv_h = 1.0 / (y1 - y0).max(1.0);
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let fy = py as f32 + 0.5;
            let t = ((fy - y0) * inv_h).clamp(0.0, 1.0);
            let col = ColorRgba::lerp(top, bot, t);
            if col.a <= 0.001 {
                continue;
            }
            let row_off = (py as usize) * stride * 4;
            for px in b.x0..b.x1 {
                let fx = px as f32 + 0.5;
                let sd = sd_notch(fx, fy, x0, x1, y0, y1, er, br);
                let cov = (0.5 - sd).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, col.a * cov);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_notch_vgrad(
        &mut self,
        rect: RectF,
        ear_r_dip: f32,
        bot_r_dip: f32,
        stroke_dip: f32,
        rim_top: ColorRgba,
        rim_mid: ColorRgba,
        rim_bot: ColorRgba,
    ) {
        let s = self.scale;
        let sw = (stroke_dip * s).max(0.75);
        let x0 = self.to_px_x(rect.x);
        let x1 = self.to_px_x(rect.right());
        let y0 = self.to_px_y(rect.y);
        let y1 = self.to_px_y(rect.bottom());
        let er = (ear_r_dip * s).min(x0.max(0.0)).max(0.0);
        let br = (bot_r_dip * s)
            .min((x1 - x0) * 0.45)
            .min((y1 - y0) * 0.48)
            .max(0.0);
        let Some(b) = self.bounds_for(x0 - er - 1.5, y0 - 0.5, x1 + er + 1.5, y1 + 1.5) else {
            return;
        };
        let inv_h = 1.0 / (y1 - y0).max(1.0);
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let fy = py as f32 + 0.5;
            if fy < y0 {
                continue;
            }
            let t = ((fy - y0) * inv_h).clamp(0.0, 1.0);
            let col = lerp3(rim_top, rim_mid, rim_bot, 0.42, t);
            if col.a <= 0.001 {
                continue;
            }
            let row_off = (py as usize) * stride * 4;
            for px in b.x0..b.x1 {
                let fx = px as f32 + 0.5;
                // Skip interior fast-path
                if fx > x0 + sw + 2.0
                    && fx < x1 - sw - 2.0
                    && fy > y0 + sw + 1.0
                    && fy < y1 - br.max(sw + 2.0)
                {
                    continue;
                }
                // Inner-aligned rim excludes flat top bezel edge flush with screen top.
                let sd_out = sd_notch(fx, fy, x0, x1, y0, y1, er, br);
                let sd_in = sd_notch_open_top(fx, fy, x0, x1, y0, y1, er, br) + sw;
                let cov = (0.5 - sd_out).clamp(0.0, 1.0) - (0.5 - sd_in).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, col.a * cov);
            }
        }
    }

    pub fn fill_circle(&mut self, cx_dip: f32, cy_dip: f32, r_dip: f32, col: ColorRgba) {
        if col.a <= 0.001 || r_dip <= 0.0 {
            return;
        }
        let s = self.scale;
        let cx = self.to_px_x(cx_dip);
        let cy = self.to_px_y(cy_dip);
        let r = r_dip * s;
        let Some(b) = self.bounds_for(cx - r - 1.5, cy - r - 1.5, cx + r + 1.5, cy + r + 1.5)
        else {
            return;
        };
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let dy = (py as f32 + 0.5) - cy;
            let row_off = (py as usize) * stride * 4;
            for px in b.x0..b.x1 {
                let dx = (px as f32 + 0.5) - cx;
                let sd = (dx * dx + dy * dy).sqrt() - r;
                let cov = (0.5 - sd).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, col.a * cov);
            }
        }
    }

    pub fn stroke_circle(
        &mut self,
        cx_dip: f32,
        cy_dip: f32,
        r_dip: f32,
        stroke_dip: f32,
        col: ColorRgba,
    ) {
        if col.a <= 0.001 || r_dip <= 0.0 {
            return;
        }
        let s = self.scale;
        let cx = self.to_px_x(cx_dip);
        let cy = self.to_px_y(cy_dip);
        let r = r_dip * s;
        let half_sw = (stroke_dip * s).max(0.75) * 0.5;
        let pad = r + half_sw + 1.5;
        let Some(b) = self.bounds_for(cx - pad, cy - pad, cx + pad, cy + pad) else {
            return;
        };
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let dy = (py as f32 + 0.5) - cy;
            let row_off = (py as usize) * stride * 4;
            for px in b.x0..b.x1 {
                let dx = (px as f32 + 0.5) - cx;
                let ring = ((dx * dx + dy * dy).sqrt() - r).abs() - half_sw;
                let cov = (0.5 - ring).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, col.a * cov);
            }
        }
    }

    pub fn draw_arc_aa(
        &mut self,
        cx_dip: f32,
        cy_dip: f32,
        r_dip: f32,
        start_rad: f32,
        sweep_rad: f32,
        stroke_dip: f32,
        col: ColorRgba,
    ) {
        if col.a <= 0.001 || sweep_rad.abs() <= 0.001 {
            return;
        }
        let segs = ((sweep_rad.abs() * r_dip * 0.9).ceil() as usize).clamp(8, 32);
        let mut prev_x = cx_dip + r_dip * start_rad.cos();
        let mut prev_y = cy_dip + r_dip * start_rad.sin();
        for i in 1..=segs {
            let a = start_rad + sweep_rad * (i as f32 / segs as f32);
            let nx = cx_dip + r_dip * a.cos();
            let ny = cy_dip + r_dip * a.sin();
            self.draw_line_aa(prev_x, prev_y, nx, ny, stroke_dip, col);
            prev_x = nx;
            prev_y = ny;
        }
    }

    pub fn draw_line_aa(
        &mut self,
        x0_dip: f32,
        y0_dip: f32,
        x1_dip: f32,
        y1_dip: f32,
        stroke_dip: f32,
        col: ColorRgba,
    ) {
        if col.a <= 0.001 {
            return;
        }
        let s = self.scale;
        let x0 = self.to_px_x(x0_dip);
        let y0 = self.to_px_y(y0_dip);
        let x1 = self.to_px_x(x1_dip);
        let y1 = self.to_px_y(y1_dip);
        let half_sw = (stroke_dip * s).max(0.75) * 0.5;
        let pad = half_sw + 1.5;
        let Some(b) = self.bounds_for(
            x0.min(x1) - pad,
            y0.min(y1) - pad,
            x0.max(x1) + pad,
            y0.max(y1) + pad,
        ) else {
            return;
        };
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let fy = py as f32 + 0.5;
            let row_off = (py as usize) * stride * 4;
            for px in b.x0..b.x1 {
                let fx = px as f32 + 0.5;
                let sd = if len_sq < 1e-6 {
                    ((fx - x0) * (fx - x0) + (fy - y0) * (fy - y0)).sqrt() - half_sw
                } else {
                    let t = (((fx - x0) * vx + (fy - y0) * vy) / len_sq).clamp(0.0, 1.0);
                    let dx = fx - (x0 + vx * t);
                    let dy = fy - (y0 + vy * t);
                    (dx * dx + dy * dy).sqrt() - half_sw
                };
                let cov = (0.5 - sd).clamp(0.0, 1.0);
                if cov <= 0.001 {
                    continue;
                }
                let idx = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[idx..idx + 4], col.r, col.g, col.b, col.a * cov);
            }
        }
    }

    pub fn draw_polyline_aa(&mut self, pts: &[(f32, f32)], stroke_dip: f32, col: ColorRgba) {
        if pts.len() < 2 || col.a <= 0.001 {
            return;
        }
        for pair in pts.windows(2) {
            self.draw_line_aa(
                pair[0].0, pair[0].1, pair[1].0, pair[1].1, stroke_dip, col,
            );
        }
    }

    /// Renders a micro burn-rate sparkline inside `rect` with hairline baseline and soft area fill.
    pub fn draw_sparkline(&mut self, rect: RectF, values: &[f64], line_col: ColorRgba, alpha: f32) {
        if values.len() < 2 || rect.w < 8.0 || rect.h < 6.0 {
            return;
        }
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for &v in values {
            if v.is_finite() {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
        if !min_v.is_finite() || !max_v.is_finite() {
            return;
        }
        let span = (max_v - min_v).max(4.0);
        let pad_y = 2.0f32;
        let plot_h = (rect.h - pad_y * 2.0).max(2.0);
        let step_x = rect.w / (values.len() - 1) as f32;

        // Subtle area fill beneath polyline.
        let fill_top = line_col.mul_alpha(0.20 * alpha);
        let s = self.scale;
        let x0 = self.to_px_x(rect.x);
        let x1 = self.to_px_x(rect.right());
        let y_bot = self.to_px_y(rect.bottom() - 0.5);
        let y_top_limit = self.to_px_y(rect.y);
        if let Some(b) = self.bounds_for(x0, y_top_limit, x1, y_bot + 1.0) {
            let stride = self.w as usize;
            let inv_w = 1.0 / (x1 - x0).max(1.0);
            for px in b.x0..b.x1 {
                let u = (((px as f32 + 0.5) - x0) * inv_w).clamp(0.0, 1.0);
                let fi = u * (values.len() - 1) as f32;
                let idx0 = (fi.floor() as usize).min(values.len() - 1);
                let idx1 = (idx0 + 1).min(values.len() - 1);
                let frac = fi - idx0 as f32;
                let v = values[idx0] as f32 * (1.0 - frac) + values[idx1] as f32 * frac;
                let norm = ((v - min_v as f32) / span as f32).clamp(0.0, 1.0);
                let py_curve = self.to_px_y(rect.y + pad_y + plot_h * (1.0 - norm));
                let span_h = (y_bot - py_curve).max(1.0);
                for py in (py_curve.floor() as i32).max(b.y0)..b.y1 {
                    let fy = py as f32 + 0.5;
                    let cov = (fy - py_curve + 0.5).clamp(0.0, 1.0);
                    let grad = (1.0 - ((fy - py_curve) / span_h).clamp(0.0, 1.0)).powf(1.2);
                    let sa = fill_top.a * cov * grad;
                    if sa <= 0.002 {
                        continue;
                    }
                    let off = (py as usize) * stride * 4 + (px as usize) * 4;
                    blend_slice_px(&mut self.bits[off..off + 4], fill_top.r, fill_top.g, fill_top.b, sa);
                }
            }
        }

        // Crisp hairline polyline.
        let col = line_col.mul_alpha(alpha);
        let mut prev_x = rect.x;
        let norm0 = (((values[0] - min_v) / span) as f32).clamp(0.0, 1.0);
        let mut prev_y = rect.y + pad_y + plot_h * (1.0 - norm0);
        for (i, &val) in values.iter().enumerate().skip(1) {
            let nx = rect.x + (i as f32) * step_x;
            let norm = (((val - min_v) / span) as f32).clamp(0.0, 1.0);
            let ny = rect.y + pad_y + plot_h * (1.0 - norm);
            self.draw_line_aa(prev_x, prev_y, nx, ny, 1.15 / s.max(1.0).sqrt(), col);
            prev_x = nx;
            prev_y = ny;
        }
        // End-cap precision dot.
        self.fill_circle(prev_x, prev_y, 1.7, col);
    }

    /// Blits a square grayscale alpha mask (`dim x dim`) using bilinear sampling directly into
    /// the premultiplied BGRA surface with tint color and opacity.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_alpha_mask(
        &mut self,
        mask: &[u8],
        dim: usize,
        cx_dip: f32,
        cy_dip: f32,
        size_dip: f32,
        col: ColorRgba,
        opacity: f32,
    ) {
        let eff_a = col.a * opacity.clamp(0.0, 1.0);
        if eff_a <= 0.001 || size_dip <= 0.0 || mask.len() < dim * dim {
            return;
        }
        let s = self.scale;
        let dst_sz = size_dip * s;
        let x0 = self.to_px_x(cx_dip - size_dip * 0.5);
        let y0 = self.to_px_y(cy_dip - size_dip * 0.5);
        let Some(b) = self.bounds_for(x0, y0, x0 + dst_sz, y0 + dst_sz) else {
            return;
        };
        let scale_src = dim as f32 / dst_sz.max(1.0);
        let max_idx = (dim - 1) as f32;
        let stride = self.w as usize;
        for py in b.y0..b.y1 {
            let sy = (((py as f32 + 0.5) - y0) * scale_src - 0.5).clamp(0.0, max_idx);
            let sy0 = sy.floor() as usize;
            let sy1 = (sy0 + 1).min(dim - 1);
            let fy = sy - sy0 as f32;
            let row_off = (py as usize) * stride * 4;
            for px in b.x0..b.x1 {
                let sx = (((px as f32 + 0.5) - x0) * scale_src - 0.5).clamp(0.0, max_idx);
                let sx0 = sx.floor() as usize;
                let sx1 = (sx0 + 1).min(dim - 1);
                let fx = sx - sx0 as f32;

                let m00 = mask[sy0 * dim + sx0] as f32;
                let m10 = mask[sy0 * dim + sx1] as f32;
                let m01 = mask[sy1 * dim + sx0] as f32;
                let m11 = mask[sy1 * dim + sx1] as f32;
                let m0 = m00 + (m10 - m00) * fx;
                let m1 = m01 + (m11 - m01) * fx;
                let a_mask = (m0 + (m1 - m0) * fy) / 255.0;
                if a_mask <= 0.002 {
                    continue;
                }
                let off = row_off + (px as usize) * 4;
                blend_slice_px(&mut self.bits[off..off + 4], col.r, col.g, col.b, eff_a * a_mask);
            }
        }
    }

    /// Subtle dark/frost backdrop for proof exports (industrial precision grid, zero purple blobs).
    #[cfg(feature = "proof")]
    pub fn draw_proof_backdrop(&mut self, pal: &ThemePalette, is_notch: bool) {
        let top = if pal.is_dark {
            ColorRgba::from_hex(0x0D1117, 1.0)
        } else {
            ColorRgba::from_hex(0xDCE4EE, 1.0)
        };
        let bot = if pal.is_dark {
            ColorRgba::from_hex(0x07090D, 1.0)
        } else {
            ColorRgba::from_hex(0xC9D5E3, 1.0)
        };
        let full = RectF::new(0.0, 0.0, self.w as f32 / self.scale, self.h as f32 / self.scale);
        self.fill_rounded_rect_vgrad(full, 0.0, top, bot);

        // Subtle calibrated precision grid dots.
        let dot_col = if pal.is_dark {
            ColorRgba::from_hex(0xFFFFFF, 0.045)
        } else {
            ColorRgba::from_hex(0x0F172A, 0.06)
        };
        let mut y = 16.0f32;
        while y < full.h {
            let mut x = 16.0f32;
            while x < full.w {
                self.fill_circle(x, y, 0.75, dot_col);
                x += 24.0;
            }
            y += 24.0;
        }

        if is_notch {
            let bar_col = if pal.is_dark {
                ColorRgba::from_hex(0x05070A, 0.85)
            } else {
                ColorRgba::from_hex(0xF8FAFC, 0.86)
            };
            self.fill_rect(RectF::new(0.0, 0.0, full.w, 28.0), bar_col);
            let line = if pal.is_dark {
                ColorRgba::from_hex(0xFFFFFF, 0.07)
            } else {
                ColorRgba::from_hex(0x0F172A, 0.08)
            };
            self.draw_line_aa(0.0, 28.0, full.w, 28.0, 0.75, line);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_glass_surface(
        &mut self,
        rect: RectF,
        radius: f32,
        top_col: ColorRgba,
        bot_col: ColorRgba,
        rim_top: ColorRgba,
        rim_mid: ColorRgba,
        rim_bot: ColorRgba,
        alpha: f32,
    ) {
        self.fill_rounded_rect_vgrad(
            rect,
            radius,
            top_col.mul_alpha(alpha),
            bot_col.mul_alpha(alpha),
        );
        self.stroke_rounded_rect_vgrad(
            rect,
            radius,
            1.0,
            rim_top.mul_alpha(alpha),
            rim_mid.mul_alpha(alpha),
            rim_bot.mul_alpha(alpha),
        );
    }

    pub fn draw_glass_card(&mut self, rect: RectF, radius: f32, pal: &ThemePalette, alpha: f32) {
        self.draw_glass_surface(
            rect,
            radius,
            pal.card_top,
            pal.card_bottom,
            pal.card_rim_top,
            pal.card_rim_mid,
            pal.card_rim_bottom,
            alpha,
        );
    }

    pub fn draw_switch(&mut self, rect: RectF, on: bool, disabled: bool, pal: &ThemePalette, alpha: f32) {
        let eff_a = if disabled { alpha * 0.45 } else { alpha };
        let rad = rect.h * 0.5;
        let track_col = if on {
            pal.accent.mul_alpha(eff_a)
        } else {
            pal.switch_off.mul_alpha(eff_a)
        };
        self.fill_rounded_rect(rect, rad, track_col);
        if !on {
            self.stroke_rounded_rect(rect, rad, 0.75, pal.hairline.mul_alpha(eff_a));
        }
        let knob_r = (rect.h - 4.0) * 0.5;
        let knob_cx = if on {
            rect.right() - 2.0 - knob_r
        } else {
            rect.x + 2.0 + knob_r
        };
        let knob_cy = rect.y + rect.h * 0.5;
        self.fill_circle(
            knob_cx,
            knob_cy + 0.75,
            knob_r,
            ColorRgba::from_hex(0x000000, 0.24 * eff_a),
        );
        self.fill_circle(knob_cx, knob_cy, knob_r, pal.switch_knob.mul_alpha(eff_a));
    }

    pub fn draw_checkbox(
        &mut self,
        rect: RectF,
        checked: bool,
        disabled: bool,
        pal: &ThemePalette,
        alpha: f32,
    ) {
        let eff_a = if disabled { alpha * 0.45 } else { alpha };
        if checked {
            self.fill_rounded_rect(rect, 4.0, pal.accent.mul_alpha(eff_a));
            let tick_col = pal.primary_btn_fg.mul_alpha(eff_a);
            crate::icons::draw_icon(
                self,
                crate::icons::IconKind::Check,
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                10.0,
                tick_col,
            );
        } else {
            self.fill_rounded_rect(rect, 4.0, pal.control_bg.mul_alpha(eff_a));
            self.stroke_rounded_rect(rect, 4.0, 1.0, pal.card_rim_top.mul_alpha(eff_a * 0.8));
        }
    }

    pub fn draw_progress_bar(
        &mut self,
        rect: RectF,
        fill_frac: f32,
        fill_col: ColorRgba,
        pace_tick_frac: Option<f32>,
        pal: &ThemePalette,
        alpha: f32,
    ) {
        let r = rect.h * 0.5;
        self.fill_rounded_rect(rect, r, pal.track_bg.mul_alpha(alpha));
        let frac = fill_frac.clamp(0.0, 1.0);
        if frac > 0.005 {
            let fw = (rect.w * frac).max(rect.h);
            self.fill_rounded_rect(
                RectF::new(rect.x, rect.y, fw, rect.h),
                r,
                fill_col.mul_alpha(alpha),
            );
        }
        if let Some(tf) = pace_tick_frac {
            let tx = rect.x + rect.w * tf.clamp(0.0, 1.0);
            self.draw_line_aa(
                tx,
                rect.y - 1.5,
                tx,
                rect.bottom() + 1.5,
                1.25,
                pal.pace_tick.mul_alpha(alpha),
            );
        }
    }
}

#[inline]
fn blend_slice_px(px: &mut [u8], r: f32, g: f32, b: f32, sa: f32) {
    let sa = sa.clamp(0.0, 1.0);
    if sa >= 0.998 {
        px[0] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
        px[1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
        px[2] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
        px[3] = 255;
    } else {
        let inv = 1.0 - sa;
        px[0] = (b * sa * 255.0 + px[0] as f32 * inv).round().clamp(0.0, 255.0) as u8;
        px[1] = (g * sa * 255.0 + px[1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
        px[2] = (r * sa * 255.0 + px[2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
        px[3] = (sa * 255.0 + px[3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    }
}

#[inline]
fn lerp3(a: ColorRgba, b: ColorRgba, c: ColorRgba, mid: f32, t: f32) -> ColorRgba {
    if t <= mid {
        ColorRgba::lerp(a, b, t / mid.max(1e-4))
    } else {
        ColorRgba::lerp(b, c, (t - mid) / (1.0 - mid).max(1e-4))
    }
}

/// Signed distance to centered rounded box with half-extents `(hx, hy)` and radius `r`.
#[inline]
fn sd_rounded_box(dx: f32, dy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = dx - (hx - r);
    let qy = dy - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// Signed distance to top-attached notch with rounded bottom corners (`br`) and C1 concave ears (`er`).
#[inline]
fn sd_notch(fx: f32, fy: f32, x0: f32, x1: f32, y0: f32, y1: f32, er: f32, br: f32) -> f32 {
    let d_body = sd_notch_body(fx, fy, x0, x1, y0, y1, br, true);
    if er <= 0.5 {
        return d_body;
    }
    let d_left = {
        let dlx = fx - (x0 - er);
        let dly = fy - (y0 + er);
        let d_circ = er - (dlx * dlx + dly * dly).sqrt();
        d_circ.max(y0 - fy).max(fx - x0).max(fy - (y0 + er))
    };
    let d_right = {
        let drx = fx - (x1 + er);
        let dry = fy - (y0 + er);
        let d_circ = er - (drx * drx + dry * dry).sqrt();
        d_circ.max(y0 - fy).max(x1 - fx).max(fy - (y0 + er))
    };
    d_body.min(d_left).min(d_right)
}

#[inline]
fn sd_notch_open_top(
    fx: f32,
    fy: f32,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    er: f32,
    br: f32,
) -> f32 {
    let d_body = sd_notch_body(fx, fy, x0, x1, y0, y1, br, false);
    if er <= 0.5 {
        return d_body;
    }
    let d_left = {
        let dlx = fx - (x0 - er);
        let dly = fy - (y0 + er);
        let d_circ = er - (dlx * dlx + dly * dly).sqrt();
        d_circ.max(fx - x0).max(fy - (y0 + er))
    };
    let d_right = {
        let drx = fx - (x1 + er);
        let dry = fy - (y0 + er);
        let d_circ = er - (drx * drx + dry * dry).sqrt();
        d_circ.max(x1 - fx).max(fy - (y0 + er))
    };
    d_body.min(d_left).min(d_right)
}

/// Top-flat, bottom-rounded box SDF.
#[inline]
fn sd_notch_body(
    fx: f32,
    fy: f32,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    br: f32,
    include_top: bool,
) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let hx = (x1 - x0) * 0.5;
    let dx = (fx - cx).abs();
    let d_top = if include_top { y0 - fy } else { -1e6 };
    if fy < y1 - br {
        let d_side = dx - hx;
        d_side.max(d_top)
    } else {
        let qx = dx - (hx - br);
        let qy = fy - (y1 - br);
        let ox = qx.max(0.0);
        let oy = qy.max(0.0);
        let d_bot = (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - br;
        d_bot.max(d_top)
    }
}
