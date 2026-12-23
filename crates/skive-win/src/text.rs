//! Hybrid Zero-WARP Typography Engine:
//! - Collapsed idle: pure GDI `CreateFontW` + `GetGlyphOutlineW(GGO_GRAY8_BITMAP)` (cached),
//!   zero `dwrite.dll`, zero `d2d1.dll`, zero COM threads.
//! - Expanded active / proof: dynamically loads `dwrite.dll` via `LoadLibraryW` + `GetProcAddress`
//!   with `DWRITE_FACTORY_TYPE_ISOLATED` (zero static PE import of `dwrite.dll`!), rasterizing
//!   crisp `Segoe UI Variable Display/Text` via `IDWriteGlyphRunAnalysis::CreateAlphaTexture`
//!   straight into `Canvas`, with seamless per-glyph fallback to GDI.
//! - Post-collapse trim drops the isolated `IDWriteFactory`, font faces, and expanded caches.

use crate::sdf::Canvas;
use skive_core::ui::layout::RectF;
use skive_core::ui::theme::ColorRgba;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{s, w, Interface, BOOL, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteFontCollection, IDWriteFontFace, DWRITE_FACTORY_TYPE,
    DWRITE_FACTORY_TYPE_ISOLATED, DWRITE_FONT_METRICS, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_GLYPH_METRICS,
    DWRITE_GLYPH_RUN, DWRITE_MEASURING_MODE_NATURAL, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
    DWRITE_TEXTURE_CLEARTYPE_3x1,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateFontW, DeleteDC, DeleteObject, GetGlyphOutlineW, GetTextMetricsW,
    SelectObject, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_QUALITY, FIXED, GGO_GRAY8_BITMAP,
    GLYPHMETRICS, HDC, HFONT, HGDIOBJ, MAT2, OUT_DEFAULT_PRECIS, TEXTMETRICW,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextStyle {
    Title,
    SplashTitle,
    SplashSub,
    CardTitle,
    Section,
    Body,
    BodyMed,
    Label,
    Meta,
    Small,
    SmallRight,
    SmallCenter,
    BtnCenter,
    Micro,
    NotchNum,
    PctNum,
    Badge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy)]
struct StyleSpec {
    display: bool,
    size_dip: f32,
    weight: i32,
    align: TextAlign,
    wrap: bool,
    tnum: bool,
    top_align: bool,
}

fn spec_for(style: TextStyle) -> StyleSpec {
    match style {
        TextStyle::Title => StyleSpec {
            display: true,
            size_dip: 15.0,
            weight: 600,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::SplashTitle => StyleSpec {
            display: true,
            size_dip: 22.0,
            weight: 600,
            align: TextAlign::Center,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::SplashSub => StyleSpec {
            display: false,
            size_dip: 11.5,
            weight: 500,
            align: TextAlign::Center,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::CardTitle => StyleSpec {
            display: true,
            size_dip: 13.5,
            weight: 600,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::Section => StyleSpec {
            display: true,
            size_dip: 12.5,
            weight: 600,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::Body => StyleSpec {
            display: false,
            size_dip: 12.5,
            weight: 400,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::BodyMed => StyleSpec {
            display: false,
            size_dip: 12.5,
            weight: 500,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::Label => StyleSpec {
            display: false,
            size_dip: 11.5,
            weight: 500,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::Meta => StyleSpec {
            display: false,
            size_dip: 11.0,
            weight: 400,
            align: TextAlign::Left,
            wrap: true,
            tnum: false,
            top_align: true,
        },
        TextStyle::Small => StyleSpec {
            display: false,
            size_dip: 10.5,
            weight: 400,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::SmallRight => StyleSpec {
            display: false,
            size_dip: 10.5,
            weight: 400,
            align: TextAlign::Right,
            wrap: false,
            tnum: true,
            top_align: false,
        },
        TextStyle::SmallCenter => StyleSpec {
            display: false,
            size_dip: 11.0,
            weight: 500,
            align: TextAlign::Center,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::BtnCenter => StyleSpec {
            display: false,
            size_dip: 12.0,
            weight: 600,
            align: TextAlign::Center,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::Micro => StyleSpec {
            display: false,
            size_dip: 9.0,
            weight: 600,
            align: TextAlign::Left,
            wrap: false,
            tnum: false,
            top_align: false,
        },
        TextStyle::NotchNum => StyleSpec {
            display: false,
            size_dip: 12.0,
            weight: 500,
            align: TextAlign::Left,
            wrap: false,
            tnum: true,
            top_align: false,
        },
        TextStyle::PctNum => StyleSpec {
            display: true,
            size_dip: 16.0,
            weight: 600,
            align: TextAlign::Right,
            wrap: false,
            tnum: true,
            top_align: false,
        },
        TextStyle::Badge => StyleSpec {
            display: false,
            size_dip: 10.0,
            weight: 600,
            align: TextAlign::Center,
            wrap: false,
            tnum: true,
            top_align: false,
        },
    }
}

// ============================================================================
// GDI GetGlyphOutlineW(GGO_GRAY8_BITMAP) Rasterizer (Collapsed Idle + Fallback)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GdiFontKey {
    display: bool,
    px_height: i32,
    weight: i32,
    compact_keep: bool,
}

struct GdiFontEntry {
    hfont: HFONT,
    ascent: f32,
    descent: f32,
    line_height: f32,
    digit_advance: f32,
}

struct GdiGlyph {
    w: u32,
    h: u32,
    origin_x: i32,
    origin_y: i32,
    advance: f32,
    alpha: Vec<u8>,
}

struct GdiTextRasterizer {
    hdc: HDC,
    fonts: HashMap<GdiFontKey, GdiFontEntry>,
    glyphs: HashMap<(GdiFontKey, char), GdiGlyph>,
}

impl GdiTextRasterizer {
    fn new() -> Self {
        let hdc = unsafe { CreateCompatibleDC(None) };
        Self {
            hdc,
            fonts: HashMap::new(),
            glyphs: HashMap::new(),
        }
    }

    fn trim_expanded(&mut self) {
        let mut removed_keys = Vec::new();
        for (k, entry) in self.fonts.iter() {
            if !k.compact_keep {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(entry.hfont.0));
                }
                removed_keys.push(*k);
            }
        }
        for k in &removed_keys {
            self.fonts.remove(k);
        }
        self.glyphs.retain(|(fk, _), _| fk.compact_keep);
    }

    fn ensure_font(&mut self, key: GdiFontKey) -> Option<&GdiFontEntry> {
        if !self.fonts.contains_key(&key) {
            let face = if key.display {
                w!("Segoe UI Variable Display")
            } else {
                w!("Segoe UI Variable Text")
            };
            let hfont = unsafe {
                let mut f = CreateFontW(
                    -key.px_height.max(8),
                    0,
                    0,
                    0,
                    key.weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    DEFAULT_QUALITY,
                    0,
                    face,
                );
                if f.is_invalid() {
                    f = CreateFontW(
                        -key.px_height.max(8),
                        0,
                        0,
                        0,
                        key.weight,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_DEFAULT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        DEFAULT_QUALITY,
                        0,
                        w!("Segoe UI"),
                    );
                }
                f
            };
            if hfont.is_invalid() {
                return None;
            }
            let (ascent, descent, line_height) = unsafe {
                let old = SelectObject(self.hdc, HGDIOBJ(hfont.0));
                let mut tm = TEXTMETRICW::default();
                let ok = GetTextMetricsW(self.hdc, &mut tm).as_bool();
                let _ = SelectObject(self.hdc, old);
                if ok {
                    let a = tm.tmAscent as f32;
                    let d = tm.tmDescent as f32;
                    (a, d, (a + d + tm.tmExternalLeading as f32).max(key.px_height as f32))
                } else {
                    (
                        key.px_height as f32 * 0.80,
                        key.px_height as f32 * 0.20,
                        key.px_height as f32 * 1.25,
                    )
                }
            };
            self.fonts.insert(
                key,
                GdiFontEntry {
                    hfont,
                    ascent,
                    descent,
                    line_height,
                    digit_advance: 0.0,
                },
            );
            // Measure max digit advance for tabular numbers.
            let mut max_d = 0.0f32;
            for ch in '0'..='9' {
                if let Some(g) = self.ensure_glyph(key, ch) {
                    max_d = max_d.max(g.advance);
                }
            }
            if let Some(entry) = self.fonts.get_mut(&key) {
                entry.digit_advance = max_d;
            }
        }
        self.fonts.get(&key)
    }

    fn ensure_glyph(&mut self, key: GdiFontKey, ch: char) -> Option<&GdiGlyph> {
        let gk = (key, ch);
        if !self.glyphs.contains_key(&gk) {
            let entry = self.fonts.get(&key)?;
            let glyph = unsafe { rasterize_gdi_glyph(self.hdc, entry.hfont, ch, key.px_height) };
            self.glyphs.insert(gk, glyph);
        }
        self.glyphs.get(&gk)
    }

    fn measure_char(&mut self, key: GdiFontKey, ch: char, tnum: bool) -> f32 {
        let digit_adv = self.fonts.get(&key).map(|f| f.digit_advance).unwrap_or(0.0);
        if tnum && ch.is_ascii_digit() && digit_adv > 0.0 {
            return digit_adv;
        }
        self.ensure_glyph(key, ch).map(|g| g.advance).unwrap_or(0.0)
    }

    fn measure_str(&mut self, key: GdiFontKey, text: &str, tnum: bool) -> f32 {
        let mut w = 0.0f32;
        for ch in text.chars() {
            w += self.measure_char(key, ch, tnum);
        }
        w
    }

    fn draw_line(
        &mut self,
        canvas: &mut Canvas<'_>,
        key: GdiFontKey,
        text: &str,
        start_x_px: f32,
        baseline_y_px: f32,
        col: ColorRgba,
        tnum: bool,
    ) {
        let mut pen_x = start_x_px;
        let digit_adv = self.fonts.get(&key).map(|f| f.digit_advance).unwrap_or(0.0);
        let origin_x_px = canvas.origin_x_dip * canvas.scale;
        let origin_y_px = canvas.origin_y_dip * canvas.scale;

        for ch in text.chars() {
            let Some(g) = self.ensure_glyph(key, ch) else {
                continue;
            };
            let adv = if tnum && ch.is_ascii_digit() && digit_adv > 0.0 {
                digit_adv
            } else {
                g.advance
            };
            let x_shift = if tnum && ch.is_ascii_digit() && digit_adv > g.advance {
                (digit_adv - g.advance) * 0.5
            } else {
                0.0
            };
            if g.w > 0 && g.h > 0 && !g.alpha.is_empty() {
                let gx0 = (pen_x + x_shift + g.origin_x as f32 - origin_x_px).round() as i32;
                let gy0 = (baseline_y_px - g.origin_y as f32 - origin_y_px).round() as i32;
                for row in 0..g.h {
                    let row_off = (row * g.w) as usize;
                    let py = gy0 + row as i32;
                    for col_i in 0..g.w {
                        let a = g.alpha[row_off + col_i as usize];
                        if a > 0 {
                            canvas.blend_px_alpha_u8(gx0 + col_i as i32, py, col, a);
                        }
                    }
                }
            }
            pen_x += adv;
        }
    }

    fn draw_char_fallback(
        &mut self,
        canvas: &mut Canvas<'_>,
        display: bool,
        px_height: i32,
        weight: i32,
        ch: char,
        pen_x_abs: f32,
        baseline_y_abs: f32,
        col: ColorRgba,
        compact_keep: bool,
    ) -> f32 {
        let key = GdiFontKey {
            display,
            px_height,
            weight,
            compact_keep,
        };
        if self.ensure_font(key).is_none() {
            return 0.0;
        }
        let Some(g) = self.ensure_glyph(key, ch) else {
            return 0.0;
        };
        let origin_x_px = canvas.origin_x_dip * canvas.scale;
        let origin_y_px = canvas.origin_y_dip * canvas.scale;
        if g.w > 0 && g.h > 0 && !g.alpha.is_empty() {
            let gx0 = (pen_x_abs + g.origin_x as f32 - origin_x_px).round() as i32;
            let gy0 = (baseline_y_abs - g.origin_y as f32 - origin_y_px).round() as i32;
            for row in 0..g.h {
                let row_off = (row * g.w) as usize;
                let py = gy0 + row as i32;
                for col_i in 0..g.w {
                    let a = g.alpha[row_off + col_i as usize];
                    if a > 0 {
                        canvas.blend_px_alpha_u8(gx0 + col_i as i32, py, col, a);
                    }
                }
            }
        }
        g.advance
    }
}

impl Drop for GdiTextRasterizer {
    fn drop(&mut self) {
        unsafe {
            for entry in self.fonts.values() {
                let _ = DeleteObject(HGDIOBJ(entry.hfont.0));
            }
            if !self.hdc.is_invalid() {
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}

fn identity_mat2() -> MAT2 {
    MAT2 {
        eM11: FIXED { fract: 0, value: 1 },
        eM12: FIXED { fract: 0, value: 0 },
        eM21: FIXED { fract: 0, value: 0 },
        eM22: FIXED { fract: 0, value: 1 },
    }
}

unsafe fn rasterize_gdi_glyph(hdc: HDC, hfont: HFONT, ch: char, px_height: i32) -> GdiGlyph {
    let old = SelectObject(hdc, HGDIOBJ(hfont.0));
    let mut gm = GLYPHMETRICS::default();
    let mat = identity_mat2();
    let code = ch as u32;
    let size = GetGlyphOutlineW(hdc, code, GGO_GRAY8_BITMAP, &mut gm, 0, None, &mat);
    const GDI_ERR: u32 = u32::MAX;
    if size == GDI_ERR {
        let _ = SelectObject(hdc, old);
        let fallback_adv = if ch == ' ' {
            (px_height as f32 * 0.28).max(2.0)
        } else {
            (px_height as f32 * 0.50).max(3.0)
        };
        return GdiGlyph {
            w: 0,
            h: 0,
            origin_x: 0,
            origin_y: 0,
            advance: fallback_adv,
            alpha: Vec::new(),
        };
    }
    if size == 0 {
        let _ = SelectObject(hdc, old);
        return GdiGlyph {
            w: 0,
            h: 0,
            origin_x: gm.gmptGlyphOrigin.x,
            origin_y: gm.gmptGlyphOrigin.y,
            advance: (gm.gmCellIncX as f32).max(1.0),
            alpha: Vec::new(),
        };
    }
    let mut raw = vec![0u8; size as usize];
    let got = GetGlyphOutlineW(
        hdc,
        code,
        GGO_GRAY8_BITMAP,
        &mut gm,
        size,
        Some(raw.as_mut_ptr() as *mut c_void),
        &mat,
    );
    let _ = SelectObject(hdc, old);
    if got == GDI_ERR {
        return GdiGlyph {
            w: 0,
            h: 0,
            origin_x: 0,
            origin_y: 0,
            advance: (gm.gmCellIncX as f32).max(1.0),
            alpha: Vec::new(),
        };
    }

    let w = gm.gmBlackBoxX;
    let h = gm.gmBlackBoxY;
    let stride = ((w + 3) & !3) as usize;
    let mut alpha = vec![0u8; (w * h) as usize];
    for row in 0..h as usize {
        for col in 0..w as usize {
            let s_idx = row * stride + col;
            if s_idx < raw.len() {
                let g64 = raw[s_idx].min(64) as u16;
                alpha[row * w as usize + col] = ((g64 * 255 + 32) / 64).min(255) as u8;
            }
        }
    }
    GdiGlyph {
        w,
        h,
        origin_x: gm.gmptGlyphOrigin.x,
        origin_y: gm.gmptGlyphOrigin.y,
        advance: gm.gmCellIncX as f32,
        alpha,
    }
}

// ============================================================================
// Dynamic DirectWrite Isolated Rasterizer (Expanded Active + Proofs Only)
// ============================================================================

type DWriteCreateFactoryFn = unsafe extern "system" fn(
    factory_type: DWRITE_FACTORY_TYPE,
    iid: *const GUID,
    factory: *mut *mut c_void,
) -> HRESULT;

struct DwFaceEntry {
    face: IDWriteFontFace,
    units_per_em: f32,
    ascent_em: f32,
    descent_em: f32,
    line_gap_em: f32,
    digit_adv_em: f32,
}

struct DWriteRasterizer {
    factory: IDWriteFactory,
    collection: IDWriteFontCollection,
    faces: HashMap<(bool, i32), DwFaceEntry>,
}

impl DWriteRasterizer {
    fn try_load() -> Result<Self, String> {
        unsafe {
            let hmod =
                LoadLibraryW(w!("dwrite.dll")).map_err(|e| format!("LoadLibrary(dwrite.dll): {e}"))?;
            let proc_addr = GetProcAddress(hmod, s!("DWriteCreateFactory"))
                .ok_or_else(|| "GetProcAddress(DWriteCreateFactory) missing".to_string())?;
            let create_fn: DWriteCreateFactoryFn = std::mem::transmute(proc_addr);

            let mut raw_factory: *mut c_void = std::ptr::null_mut();
            let hr = create_fn(
                DWRITE_FACTORY_TYPE_ISOLATED,
                &IDWriteFactory::IID,
                &mut raw_factory,
            );
            if hr.is_err() || raw_factory.is_null() {
                return Err(format!("DWriteCreateFactory(ISOLATED) failed: {hr:?}"));
            }
            let factory = IDWriteFactory::from_raw(raw_factory);
            let mut coll_opt: Option<IDWriteFontCollection> = None;
            factory
                .GetSystemFontCollection(&mut coll_opt, false)
                .map_err(|e| format!("GetSystemFontCollection: {e}"))?;
            let collection =
                coll_opt.ok_or_else(|| "System font collection unavailable".to_string())?;
            Ok(Self {
                factory,
                collection,
                faces: HashMap::new(),
            })
        }
    }

    fn face_for(&mut self, display: bool, weight_i32: i32) -> Option<&DwFaceEntry> {
        let key = (display, weight_i32);
        if !self.faces.contains_key(&key) {
            let weight = match weight_i32 {
                600.. => DWRITE_FONT_WEIGHT_SEMI_BOLD,
                500..=599 => DWRITE_FONT_WEIGHT_MEDIUM,
                _ => DWRITE_FONT_WEIGHT_NORMAL,
            };
            let primary = if display {
                w!("Segoe UI Variable Display")
            } else {
                w!("Segoe UI Variable Text")
            };
            let entry = unsafe {
                load_dw_face(&self.collection, primary, weight)
                    .or_else(|| load_dw_face(&self.collection, w!("Segoe UI"), weight))
            }?;
            self.faces.insert(key, entry);
        }
        self.faces.get(&key)
    }

    fn measure_str(&mut self, display: bool, weight_i32: i32, size_px: f32, tnum: bool, text: &str) -> f32 {
        let Some(f) = self.face_for(display, weight_i32) else {
            return 0.0;
        };
        if text.is_empty() {
            return 0.0;
        }
        let cps: Vec<u32> = text.chars().map(|c| c as u32).collect();
        let mut gids = vec![0u16; cps.len()];
        let mut metrics = vec![DWRITE_GLYPH_METRICS::default(); cps.len()];
        unsafe {
            if f.face
                .GetGlyphIndices(cps.as_ptr(), cps.len() as u32, gids.as_mut_ptr())
                .is_err()
            {
                return 0.0;
            }
            if f.face
                .GetDesignGlyphMetrics(gids.as_ptr(), gids.len() as u32, metrics.as_mut_ptr(), false)
                .is_err()
            {
                return 0.0;
            }
        }
        let em_scale = size_px / f.units_per_em;
        let digit_px = f.digit_adv_em * size_px;
        let mut total = 0.0f32;
        for (i, ch) in text.chars().enumerate() {
            if tnum && ch.is_ascii_digit() && digit_px > 0.0 {
                total += digit_px;
            } else {
                total += (metrics[i].advanceWidth as f32 * em_scale).max(0.0);
            }
        }
        total
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_run(
        &mut self,
        canvas: &mut Canvas<'_>,
        gdi: &mut GdiTextRasterizer,
        display: bool,
        weight_i32: i32,
        size_px: f32,
        tnum: bool,
        text: &str,
        start_x_abs: f32,
        baseline_y_abs: f32,
        col: ColorRgba,
    ) -> bool {
        if text.is_empty() || col.a <= 0.001 {
            return true;
        }
        let Some(f) = self.face_for(display, weight_i32) else {
            return false;
        };
        let chars: Vec<char> = text.chars().collect();
        let cps: Vec<u32> = chars.iter().map(|&c| c as u32).collect();
        let mut gids = vec![0u16; cps.len()];
        let mut metrics = vec![DWRITE_GLYPH_METRICS::default(); cps.len()];
        let (face_clone, units_per_em, digit_adv_em) = (f.face.clone(), f.units_per_em, f.digit_adv_em);

        unsafe {
            if face_clone
                .GetGlyphIndices(cps.as_ptr(), cps.len() as u32, gids.as_mut_ptr())
                .is_err()
            {
                return false;
            }
            if face_clone
                .GetDesignGlyphMetrics(gids.as_ptr(), gids.len() as u32, metrics.as_mut_ptr(), false)
                .is_err()
            {
                return false;
            }
        }

        // If any glyph is missing in the primary face (id == 0), render piecewise with GDI fallback.
        if gids.contains(&0) {
            let mut pen_x = start_x_abs;
            let em_scale = size_px / units_per_em;
            let digit_px = digit_adv_em * size_px;
            for (i, &ch) in chars.iter().enumerate() {
                if gids[i] == 0 {
                    pen_x += gdi.draw_char_fallback(
                        canvas,
                        display,
                        size_px.round() as i32,
                        weight_i32,
                        ch,
                        pen_x,
                        baseline_y_abs,
                        col,
                        false,
                    );
                } else {
                    let adv = if tnum && ch.is_ascii_digit() && digit_px > 0.0 {
                        digit_px
                    } else {
                        metrics[i].advanceWidth as f32 * em_scale
                    };
                    let _ = self.draw_single_glyph_run(
                        canvas,
                        &face_clone,
                        size_px,
                        gids[i],
                        adv,
                        pen_x,
                        baseline_y_abs,
                        col,
                    );
                    pen_x += adv;
                }
            }
            return true;
        }

        let em_scale = size_px / units_per_em;
        let digit_px = digit_adv_em * size_px;
        let mut advances = Vec::with_capacity(chars.len());
        let mut offsets = Vec::with_capacity(chars.len());
        for (i, &ch) in chars.iter().enumerate() {
            let raw_adv = (metrics[i].advanceWidth as f32 * em_scale).max(0.0);
            if tnum && ch.is_ascii_digit() && digit_px > 0.0 {
                advances.push(digit_px);
                offsets.push(windows::Win32::Graphics::DirectWrite::DWRITE_GLYPH_OFFSET {
                    advanceOffset: ((digit_px - raw_adv) * 0.5).max(0.0),
                    ascenderOffset: 0.0,
                });
            } else {
                advances.push(raw_adv);
                offsets.push(windows::Win32::Graphics::DirectWrite::DWRITE_GLYPH_OFFSET::default());
            }
        }

        self.rasterize_glyph_slice(
            canvas,
            &face_clone,
            size_px,
            &gids,
            &advances,
            &offsets,
            start_x_abs,
            baseline_y_abs,
            col,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_single_glyph_run(
        &self,
        canvas: &mut Canvas<'_>,
        face: &IDWriteFontFace,
        size_px: f32,
        gid: u16,
        adv: f32,
        pen_x: f32,
        baseline_y: f32,
        col: ColorRgba,
    ) -> bool {
        let gids = [gid];
        let advs = [adv];
        let offs = [windows::Win32::Graphics::DirectWrite::DWRITE_GLYPH_OFFSET::default()];
        self.rasterize_glyph_slice(canvas, face, size_px, &gids, &advs, &offs, pen_x, baseline_y, col)
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_glyph_slice(
        &self,
        canvas: &mut Canvas<'_>,
        face: &IDWriteFontFace,
        size_px: f32,
        gids: &[u16],
        advances: &[f32],
        offsets: &[windows::Win32::Graphics::DirectWrite::DWRITE_GLYPH_OFFSET],
        start_x_abs: f32,
        baseline_y_abs: f32,
        col: ColorRgba,
    ) -> bool {
        let run = DWRITE_GLYPH_RUN {
            fontFace: std::mem::ManuallyDrop::new(Some(face.clone())),
            fontEmSize: size_px,
            glyphCount: gids.len() as u32,
            glyphIndices: gids.as_ptr(),
            glyphAdvances: advances.as_ptr(),
            glyphOffsets: offsets.as_ptr(),
            isSideways: BOOL(0),
            bidiLevel: 0,
        };
        let origin_x_px = canvas.origin_x_dip * canvas.scale;
        let origin_y_px = canvas.origin_y_dip * canvas.scale;
        let rel_x = start_x_abs - origin_x_px;
        let rel_y = baseline_y_abs - origin_y_px;

        let ok = unsafe {
            let analysis = match self.factory.CreateGlyphRunAnalysis(
                &run,
                1.0,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                rel_x,
                rel_y,
            ) {
                Ok(a) => a,
                Err(_) => {
                    let mut run_drop = run;
                    std::mem::ManuallyDrop::drop(&mut run_drop.fontFace);
                    return false;
                }
            };
            let bounds: RECT = match analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1) {
                Ok(b) => b,
                Err(_) => {
                    let mut run_drop = run;
                    std::mem::ManuallyDrop::drop(&mut run_drop.fontFace);
                    return false;
                }
            };
            let bw = bounds.right - bounds.left;
            let bh = bounds.bottom - bounds.top;
            if bw > 0 && bh > 0 && bw < 4096 && bh < 512 {
                let mut rgb = vec![0u8; (bw as usize) * (bh as usize) * 3];
                if analysis
                    .CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &bounds, &mut rgb)
                    .is_ok()
                {
                    let bw_u = bw as usize;
                    for row in 0..bh as usize {
                        let py = bounds.top + row as i32;
                        let r_off = row * bw_u * 3;
                        for cx in 0..bw_u {
                            let p = r_off + cx * 3;
                            let cov = ((rgb[p] as u16 + rgb[p + 1] as u16 + rgb[p + 2] as u16 + 1) / 3) as u8;
                            if cov > 0 {
                                canvas.blend_px_alpha_u8(bounds.left + cx as i32, py, col, cov);
                            }
                        }
                    }
                    true
                } else {
                    false
                }
            } else {
                true
            }
        };
        // Release ManuallyDrop fontFace ref.
        unsafe {
            let mut run_drop = run;
            std::mem::ManuallyDrop::drop(&mut run_drop.fontFace);
        }
        ok
    }
}

unsafe fn load_dw_face(
    collection: &IDWriteFontCollection,
    family: PCWSTR,
    weight: DWRITE_FONT_WEIGHT,
) -> Option<DwFaceEntry> {
    let mut index = 0u32;
    let mut exists = BOOL(0);
    collection
        .FindFamilyName(family, &mut index, &mut exists)
        .ok()?;
    if !exists.as_bool() {
        return None;
    }
    let fam = collection.GetFontFamily(index).ok()?;
    let font = fam
        .GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)
        .ok()?;
    let face = font.CreateFontFace().ok()?;
    let mut fm = DWRITE_FONT_METRICS::default();
    face.GetMetrics(&mut fm);
    let upem = (fm.designUnitsPerEm as f32).max(1.0);

    let digits: [u32; 10] = [
        b'0' as u32, b'1' as u32, b'2' as u32, b'3' as u32, b'4' as u32,
        b'5' as u32, b'6' as u32, b'7' as u32, b'8' as u32, b'9' as u32,
    ];
    let mut dgids = [0u16; 10];
    let mut dmet = [DWRITE_GLYPH_METRICS::default(); 10];
    let mut max_d = 0.0f32;
    if face.GetGlyphIndices(digits.as_ptr(), 10, dgids.as_mut_ptr()).is_ok()
        && face
            .GetDesignGlyphMetrics(dgids.as_ptr(), 10, dmet.as_mut_ptr(), false)
            .is_ok()
    {
        for m in dmet {
            max_d = max_d.max(m.advanceWidth as f32 / upem);
        }
    }

    Some(DwFaceEntry {
        face,
        units_per_em: upem,
        ascent_em: fm.ascent as f32 / upem,
        descent_em: fm.descent as f32 / upem,
        line_gap_em: fm.lineGap as f32 / upem,
        digit_adv_em: max_d,
    })
}

// ============================================================================
// Unified Hybrid TextEngine
// ============================================================================

pub struct TextEngine {
    gdi: GdiTextRasterizer,
    dwrite: Option<DWriteRasterizer>,
    dwrite_failed: bool,
}

impl TextEngine {
    pub fn new() -> Self {
        Self {
            gdi: GdiTextRasterizer::new(),
            dwrite: None,
            dwrite_failed: false,
        }
    }

    /// Drops the isolated DirectWrite factory, font faces, and expanded-size GDI font cache.
    pub fn trim_expanded(&mut self) {
        self.dwrite = None;
        self.gdi.trim_expanded();
    }

    pub fn is_dwrite_loaded(&self) -> bool {
        self.dwrite.is_some()
    }

    fn ensure_dwrite(&mut self) -> Option<&mut DWriteRasterizer> {
        if self.dwrite.is_none() && !self.dwrite_failed {
            match DWriteRasterizer::try_load() {
                Ok(dw) => self.dwrite = Some(dw),
                Err(_) => self.dwrite_failed = true,
            }
        }
        self.dwrite.as_mut()
    }

    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: TextStyle,
        rect: RectF,
        col: ColorRgba,
        prefer_dwrite: bool,
    ) {
        if text.is_empty() || col.a <= 0.001 || rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        let sp = spec_for(style);
        let scale = canvas.scale;
        let size_px = sp.size_dip * scale;
        let rect_x_px = rect.x * scale;
        let rect_y_px = rect.y * scale;
        let rect_w_px = rect.w * scale;
        let rect_h_px = rect.h * scale;

        canvas.push_clip(rect);

        if prefer_dwrite {
            let _ = self.ensure_dwrite();
            if let Some(mut dw) = self.dwrite.take() {
                let metrics_opt = dw
                    .face_for(sp.display, sp.weight)
                    .map(|f| (f.ascent_em * size_px, f.descent_em * size_px, f.line_gap_em * size_px));
                if let Some((asc, desc, gap)) = metrics_opt {
                    let line_h = (asc + desc + gap).max(size_px * 1.18);
                    let lines = if sp.wrap {
                        wrap_lines(text, rect_w_px, |s| {
                            dw.measure_str(sp.display, sp.weight, size_px, sp.tnum, s)
                        })
                    } else {
                        vec![text.to_string()]
                    };
                    let mut baseline_y = if sp.top_align {
                        rect_y_px + asc + 1.0
                    } else {
                        rect_y_px + (rect_h_px + asc - desc) * 0.5
                    };
                    for line in &lines {
                        let line_w = dw.measure_str(sp.display, sp.weight, size_px, sp.tnum, line);
                        let start_x = match sp.align {
                            TextAlign::Left => rect_x_px,
                            TextAlign::Center => rect_x_px + (rect_w_px - line_w) * 0.5,
                            TextAlign::Right => rect_x_px + rect_w_px - line_w,
                        };
                        let ok = dw.draw_run(
                            canvas,
                            &mut self.gdi,
                            sp.display,
                            sp.weight,
                            size_px,
                            sp.tnum,
                            line,
                            start_x,
                            baseline_y,
                            col,
                        );
                        if !ok {
                            let gk = GdiFontKey {
                                display: sp.display,
                                px_height: size_px.round() as i32,
                                weight: sp.weight,
                                compact_keep: false,
                            };
                            if self.gdi.ensure_font(gk).is_some() {
                                self.gdi.draw_line(
                                    canvas,
                                    gk,
                                    line,
                                    start_x,
                                    baseline_y,
                                    col,
                                    sp.tnum,
                                );
                            }
                        }
                        baseline_y += line_h;
                        if baseline_y - asc > rect_y_px + rect_h_px + 2.0 {
                            break;
                        }
                    }
                    self.dwrite = Some(dw);
                    canvas.pop_clip();
                    return;
                }
                self.dwrite = Some(dw);
            }
        }

        // Pure GDI path (collapsed idle OR DWrite fallback).
        let compact_keep = !prefer_dwrite;
        let gk = GdiFontKey {
            display: sp.display,
            px_height: size_px.round() as i32,
            weight: sp.weight,
            compact_keep,
        };
        let Some((asc, desc, line_h)) = self
            .gdi
            .ensure_font(gk)
            .map(|f| (f.ascent, f.descent, f.line_height))
        else {
            canvas.pop_clip();
            return;
        };

        let lines = if sp.wrap {
            wrap_lines(text, rect_w_px, |s| self.gdi.measure_str(gk, s, sp.tnum))
        } else {
            vec![text.to_string()]
        };

        let mut baseline_y = if sp.top_align {
            rect_y_px + asc + 1.0
        } else {
            rect_y_px + (rect_h_px + asc - desc) * 0.5
        };
        for line in &lines {
            let line_w = self.gdi.measure_str(gk, line, sp.tnum);
            let start_x = match sp.align {
                TextAlign::Left => rect_x_px,
                TextAlign::Center => rect_x_px + (rect_w_px - line_w) * 0.5,
                TextAlign::Right => rect_x_px + rect_w_px - line_w,
            };
            self.gdi
                .draw_line(canvas, gk, line, start_x, baseline_y, col, sp.tnum);
            baseline_y += line_h;
            if baseline_y - asc > rect_y_px + rect_h_px + 2.0 {
                break;
            }
        }
        canvas.pop_clip();
    }

    pub fn measure_width(
        &mut self,
        text: &str,
        style: TextStyle,
        scale: f32,
        prefer_dwrite: bool,
    ) -> f32 {
        let sp = spec_for(style);
        let size_px = sp.size_dip * scale;
        if prefer_dwrite {
            if let Some(dw) = self.ensure_dwrite() {
                return dw.measure_str(sp.display, sp.weight, size_px, sp.tnum, text) / scale;
            }
        }
        let gk = GdiFontKey {
            display: sp.display,
            px_height: size_px.round() as i32,
            weight: sp.weight,
            compact_keep: !prefer_dwrite,
        };
        if self.gdi.ensure_font(gk).is_none() {
            return 0.0;
        }
        self.gdi.measure_str(gk, text, sp.tnum) / scale
    }

    /// Draws right-aligned `"58%"` (bold tabular display) + `" left"` (muted small medium)
    /// sharing an exact pixel baseline inside `rect`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_quota_percent_pair(
        &mut self,
        canvas: &mut Canvas<'_>,
        pct_str: &str,
        suffix_str: &str,
        rect: RectF,
        val_col: ColorRgba,
        suf_col: ColorRgba,
        prefer_dwrite: bool,
    ) {
        let scale = canvas.scale;
        let suf_w = self.measure_width(suffix_str, TextStyle::Small, scale, prefer_dwrite);
        let gap = 3.0;
        let pct_r = RectF::new(rect.x, rect.y, (rect.w - suf_w - gap).max(12.0), rect.h);
        let suf_r = RectF::new(rect.right() - suf_w, rect.y + 2.0, suf_w + 1.0, rect.h - 2.0);
        self.draw_text(canvas, pct_str, TextStyle::PctNum, pct_r, val_col, prefer_dwrite);
        self.draw_text(canvas, suffix_str, TextStyle::Small, suf_r, suf_col, prefer_dwrite);
    }
}

fn wrap_lines(text: &str, max_w_px: f32, mut measure: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if cur.is_empty() || measure(&candidate) <= max_w_px {
            cur = candidate;
        } else {
            out.push(cur);
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}
