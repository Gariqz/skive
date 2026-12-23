use crate::icons::{draw_icon, IconKind};
use crate::logos::{LogoAtlas, LogoBitmapCache, LogoTone};
use brim_core::config::{AppConfig, NotchPlacement, ThemeMode};
use brim_core::model::{
    format_duration_compact, format_relative_age, AccountSnapshot, FreshnessState, NumberMode,
    ProviderId, ProviderSnapshot, QuotaWindow,
};
use brim_core::ui::layout::{
    collapsed_item_width, collapsed_notch_entries, compute_layout_at, ActivePage, ComputedLayout,
    DesktopWorkArea, HitAction, RectF, EAR_R, EXPANDED_W, OUTER_PAD, QUOTA_ROW_H,
};
use brim_core::ui::theme::{ColorRgba, ThemePalette};
use chrono::{DateTime, Utc};
use std::os::windows::ffi::OsStrExt;
use windows::core::{Interface, IUnknown, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1Factory, ID2D1LinearGradientBrush, ID2D1PathGeometry,
    ID2D1RadialGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTypography,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA, IWICBitmap,
    IWICBitmapEncoder, IWICBitmapFrameEncode, IWICImagingFactory, WICBitmapCacheOnDemand,
    WICBitmapEncoderNoCache, WICBitmapLockRead, WICRect,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows_numerics::{Matrix3x2, Vector2};

pub(crate) trait D2dColorExt {
    fn d2d(self) -> D2D1_COLOR_F;
}

impl D2dColorExt for ColorRgba {
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderInput<'a> {
    pub cfg: &'a AppConfig,
    pub snapshots: &'a [ProviderSnapshot],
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

pub const SPLASH_W: f32 = 312.0;
pub const SPLASH_H: f32 = 196.0;

#[derive(Debug, Clone)]
pub struct SplashRenderInput<'a> {
    pub progress: f32,
    pub alpha: f32,
    pub scale: f32,
    pub status: &'a str,
    pub theme: ThemeMode,
    pub system_dark: bool,
}

pub struct TextStyles {
    pub ui_title: IDWriteTextFormat,
    pub ui_splash_title: IDWriteTextFormat,
    pub ui_splash_sub: IDWriteTextFormat,
    pub ui_card_title: IDWriteTextFormat,
    pub ui_section: IDWriteTextFormat,
    pub ui_body: IDWriteTextFormat,
    pub ui_body_med: IDWriteTextFormat,
    pub ui_label: IDWriteTextFormat,
    pub ui_meta: IDWriteTextFormat,
    pub ui_small: IDWriteTextFormat,
    pub ui_small_right: IDWriteTextFormat,
    pub ui_small_center: IDWriteTextFormat,
    pub ui_btn_center: IDWriteTextFormat,
    pub ui_micro: IDWriteTextFormat,
    pub ui_notch_num: IDWriteTextFormat,
    pub ui_pct_num: IDWriteTextFormat,
}

pub struct D2dEngine {
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    pub wic: IWICImagingFactory,
    pub stroke_round: ID2D1StrokeStyle,
    pub tab_typo: IDWriteTypography,
    pub styles: TextStyles,
    pub logo_atlas: LogoAtlas,
    logo_cache: LogoBitmapCache,
    bitmap: Option<(u32, u32, IWICBitmap, ID2D1RenderTarget)>,
}

impl D2dEngine {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WIC factory: {e}"))?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory: {e}"))?;

            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                ..Default::default()
            };
            let stroke_round = d2d
                .CreateStrokeStyle(&stroke_props, None)
                .map_err(|e| format!("CreateStrokeStyle: {e}"))?;

            let tab_typo = dwrite
                .CreateTypography()
                .map_err(|e| format!("CreateTypography: {e}"))?;
            tab_typo
                .AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                })
                .map_err(|e| format!("AddFontFeature(tnum): {e}"))?;

            let styles = create_styles(&dwrite)?;
            let logo_atlas = LogoAtlas::load(&wic)?;

            Ok(Self {
                d2d,
                dwrite,
                wic,
                stroke_round,
                tab_typo,
                styles,
                logo_atlas,
                logo_cache: LogoBitmapCache::default(),
                bitmap: None,
            })
        }
    }

    fn ensure_target(
        &mut self,
        w_px: u32,
        h_px: u32,
        dpi: u32,
    ) -> Result<(IWICBitmap, ID2D1RenderTarget), String> {
        if let Some((bw, bh, bmp, rt)) = &self.bitmap {
            if *bw == w_px && *bh == h_px {
                unsafe {
                    rt.SetDpi(dpi as f32, dpi as f32);
                }
                return Ok((bmp.clone(), rt.clone()));
            }
        }
        unsafe {
            let bmp = self
                .wic
                .CreateBitmap(
                    w_px,
                    h_px,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnDemand,
                )
                .map_err(|e| format!("CreateBitmap({w_px}x{h_px}): {e}"))?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi as f32,
                dpiY: dpi as f32,
                ..Default::default()
            };
            let rt = self
                .d2d
                .CreateWicBitmapRenderTarget(&bmp, &props)
                .map_err(|e| format!("CreateWicBitmapRenderTarget: {e}"))?;
            let _ = rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.logo_cache.clear();
            self.bitmap = Some((w_px, h_px, bmp.clone(), rt.clone()));
            Ok((bmp, rt))
        }
    }

    pub fn render_to_bgra(
        &mut self,
        input: &RenderInput<'_>,
        dpi: u32,
    ) -> Result<(u32, u32, ComputedLayout, Vec<u8>), String> {
        let (w_px, h_px, _, _, layout, pixels) =
            self.render_to_bgra_with_mode(input, dpi, false)?;
        Ok((w_px, h_px, layout, pixels))
    }

    /// Renders to a BGRA buffer, optionally shrinking the WIC bitmap and D2D target to just the
    /// collapsed notch bounding box (`~290x32`) when settled at `expand_phase == 0.0`.
    pub fn render_to_bgra_with_mode(
        &mut self,
        input: &RenderInput<'_>,
        dpi: u32,
        compact_idle: bool,
    ) -> Result<(u32, u32, i32, f32, ComputedLayout, Vec<u8>), String> {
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
        let scale = dpi as f32 / 96.0;
        let (w_px, h_px, crop_x_px, actual_crop_x_dip) =
            if compact_idle && input.expand_phase <= 0.0001 {
                let pad_x = if layout.is_notch_attached { 8.0 } else { 2.0 };
                let crop_x_dip = (layout.collapsed_rect.x - pad_x).floor().max(0.0);
                let crop_right_dip = (layout.collapsed_rect.right() + pad_x)
                    .ceil()
                    .min(layout.host_w);
                let crop_x_px = (crop_x_dip * scale).floor() as i32;
                let actual_crop_x_dip = crop_x_px as f32 / scale;
                let crop_w_dip = (crop_right_dip - actual_crop_x_dip).max(1.0);
                let w_px = (crop_w_dip * scale).ceil().max(1.0) as u32;
                let h_px = (layout.host_h * scale).ceil().max(1.0) as u32;
                (w_px, h_px, crop_x_px, actual_crop_x_dip)
            } else {
                let w_px = (layout.host_w * scale).ceil().max(1.0) as u32;
                let h_px = (layout.host_h * scale).ceil().max(1.0) as u32;
                (w_px, h_px, 0, 0.0)
            };

        let (bmp, rt) = self.ensure_target(w_px, h_px, dpi)?;
        let pal = ThemePalette::resolve(input.cfg.theme, input.system_dark);

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            if actual_crop_x_dip.abs() > 0.001 {
                rt.SetTransform(&Matrix3x2::translation(-actual_crop_x_dip, 0.0));
            }

            draw_frame(
                &self.d2d,
                &self.dwrite,
                &rt,
                &self.stroke_round,
                &self.tab_typo,
                &self.styles,
                &self.logo_atlas,
                &mut self.logo_cache,
                pal,
                input,
                &layout,
            )?;

            rt.SetTransform(&Matrix3x2::identity());
            rt.EndDraw(None, None)
                .map_err(|e| format!("EndDraw: {e}"))?;

            let pixels = extract_locked_pbgra(&bmp, w_px, h_px)?;
            Ok((w_px, h_px, crop_x_px, actual_crop_x_dip, layout, pixels))
        }
    }

    pub fn render_splash_to_bgra(
        &mut self,
        input: &SplashRenderInput<'_>,
        dpi: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let pad = 16.0f32;
        let host_w = SPLASH_W + pad * 2.0;
        let host_h = SPLASH_H + pad * 2.0;
        let scale_dpi = dpi as f32 / 96.0;
        let w_px = (host_w * scale_dpi).ceil().max(1.0) as u32;
        let h_px = (host_h * scale_dpi).ceil().max(1.0) as u32;

        let (bmp, rt) = self.ensure_target(w_px, h_px, dpi)?;
        let pal = ThemePalette::resolve(input.theme, input.system_dark);

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            draw_splash_card(
                &rt,
                &self.styles,
                &self.logo_atlas,
                &mut self.logo_cache,
                pal,
                input,
                RectF::new(pad, pad, SPLASH_W, SPLASH_H),
            )?;

            rt.EndDraw(None, None)
                .map_err(|e| format!("Splash EndDraw: {e}"))?;

            let pixels = extract_locked_pbgra(&bmp, w_px, h_px)?;
            Ok((w_px, h_px, pixels))
        }
    }

    pub fn render_splash_to_png(
        &mut self,
        path: &std::path::Path,
        input: &SplashRenderInput<'_>,
        dpi: u32,
    ) -> Result<(u32, u32), String> {
        let pad = 28.0f32;
        let host_w = SPLASH_W + pad * 2.0;
        let host_h = SPLASH_H + pad * 2.0;
        let scale_dpi = dpi as f32 / 96.0;
        let w_px = (host_w * scale_dpi).ceil().max(1.0) as u32;
        let h_px = (host_h * scale_dpi).ceil().max(1.0) as u32;

        let (bmp, rt) = self.ensure_target(w_px, h_px, dpi)?;
        let pal = ThemePalette::resolve(input.theme, input.system_dark);

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            let bg_clear = if pal.is_dark {
                ColorRgba::from_hex(0x0D131D, 1.0)
            } else {
                ColorRgba::from_hex(0xDCE6F2, 1.0)
            };
            rt.Clear(Some(&bg_clear.d2d()));

            let dummy_layout = ComputedLayout {
                host_w,
                host_h,
                collapsed_rect: RectF::zero(),
                expanded_rect: RectF::zero(),
                current_rect: RectF::zero(),
                is_notch_attached: false,
                header_rect: RectF::zero(),
                content_clip_rect: RectF::zero(),
                footer_rect: RectF::zero(),
                footer_bar_rect: RectF::zero(),
                footer_capsule_rect: None,
                quit_btn_rect: None,
                mode_seg_rect: RectF::zero(),
                max_scroll: 0.0,
                content_total_h: 0.0,
                hits: Vec::new(),
                settings_rows: Vec::new(),
                settings_info: None,
                overview_cards: Vec::new(),
            };
            draw_proof_backdrop(&rt, pal, NotchPlacement::BelowBarCenter, &dummy_layout)?;
            draw_splash_card(
                &rt,
                &self.styles,
                &self.logo_atlas,
                &mut self.logo_cache,
                pal,
                input,
                RectF::new(pad, pad, SPLASH_W, SPLASH_H),
            )?;
            rt.EndDraw(None, None)
                .map_err(|e| format!("Splash PNG EndDraw: {e}"))?;
            save_wic_bitmap_png(&self.wic, &bmp, path, w_px, h_px)?;
            Ok((w_px, h_px))
        }
    }

    pub fn render_to_png(
        &mut self,
        path: &std::path::Path,
        input: &RenderInput<'_>,
        dpi: u32,
        backdrop: Option<ColorRgba>,
    ) -> Result<(u32, u32), String> {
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
        let scale = dpi as f32 / 96.0;
        let w_px = (layout.host_w * scale).ceil().max(1.0) as u32;
        let h_px = (layout.host_h * scale).ceil().max(1.0) as u32;

        let (bmp, rt) = self.ensure_target(w_px, h_px, dpi)?;
        let pal = ThemePalette::resolve(input.cfg.theme, input.system_dark);

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            let clear = backdrop.map(|c| c.d2d()).unwrap_or(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            });
            rt.Clear(Some(&clear));

            if backdrop.is_some() {
                draw_proof_backdrop(&rt, pal, input.cfg.placement, &layout)?;
            }

            draw_frame(
                &self.d2d,
                &self.dwrite,
                &rt,
                &self.stroke_round,
                &self.tab_typo,
                &self.styles,
                &self.logo_atlas,
                &mut self.logo_cache,
                pal,
                input,
                &layout,
            )?;
            rt.EndDraw(None, None)
                .map_err(|e| format!("EndDraw: {e}"))?;

            save_wic_bitmap_png(&self.wic, &bmp, path, w_px, h_px)?;
            Ok((w_px, h_px))
        }
    }
}

unsafe fn extract_locked_pbgra(
    bmp: &IWICBitmap,
    w_px: u32,
    h_px: u32,
) -> Result<Vec<u8>, String> {
    let lock = bmp
        .Lock(
            &WICRect {
                X: 0,
                Y: 0,
                Width: w_px as i32,
                Height: h_px as i32,
            },
            WICBitmapLockRead.0 as u32,
        )
        .map_err(|e| format!("Lock bitmap: {e}"))?;
    let stride = lock.GetStride().map_err(|e| format!("GetStride: {e}"))? as usize;
    let mut size = 0u32;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    lock.GetDataPointer(&mut size, &mut ptr)
        .map_err(|e| format!("GetDataPointer: {e}"))?;
    let row_bytes = (w_px as usize) * 4;
    let src = std::slice::from_raw_parts(ptr, size as usize);
    if stride == row_bytes && src.len() >= row_bytes * (h_px as usize) {
        return Ok(src[..row_bytes * (h_px as usize)].to_vec());
    }
    let mut out = vec![0u8; row_bytes * (h_px as usize)];
    for row in 0..(h_px as usize) {
        let s_off = row * stride;
        let d_off = row * row_bytes;
        out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
    }
    Ok(out)
}

unsafe fn save_wic_bitmap_png(
    wic: &IWICImagingFactory,
    bmp: &IWICBitmap,
    path: &std::path::Path,
    w_px: u32,
    h_px: u32,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let stream = wic.CreateStream().map_err(|e| format!("CreateStream: {e}"))?;
    let path_w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    const GENERIC_WRITE_ACCESS: u32 = 0x40000000;
    stream
        .InitializeFromFilename(PCWSTR(path_w.as_ptr()), GENERIC_WRITE_ACCESS)
        .map_err(|e| format!("InitializeFromFilename: {e}"))?;
    let encoder: IWICBitmapEncoder = wic
        .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
        .map_err(|e| format!("CreateEncoder: {e}"))?;
    encoder
        .Initialize(&stream, WICBitmapEncoderNoCache)
        .map_err(|e| format!("Encoder init: {e}"))?;

    let mut frame: Option<IWICBitmapFrameEncode> = None;
    encoder
        .CreateNewFrame(&mut frame, std::ptr::null_mut())
        .map_err(|e| format!("CreateNewFrame: {e}"))?;
    let frame = frame.ok_or_else(|| "Missing PNG frame".to_string())?;
    frame.Initialize(None).map_err(|e| format!("Frame init: {e}"))?;
    frame
        .SetSize(w_px, h_px)
        .map_err(|e| format!("Frame SetSize: {e}"))?;
    let mut fmt = GUID_WICPixelFormat32bppPBGRA;
    frame
        .SetPixelFormat(&mut fmt)
        .map_err(|e| format!("Frame SetPixelFormat: {e}"))?;
    frame
        .WriteSource(bmp, std::ptr::null())
        .map_err(|e| format!("Frame WriteSource: {e}"))?;
    frame.Commit().map_err(|e| format!("Frame commit: {e}"))?;
    encoder.Commit().map_err(|e| format!("Encoder commit: {e}"))?;
    Ok(())
}

unsafe fn mk_fmt(
    dw: &IDWriteFactory,
    face: &str,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    valign: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT,
    wrap: bool,
) -> Result<IDWriteTextFormat, String> {
    let face_w: Vec<u16> = face.encode_utf16().chain(Some(0)).collect();
    let loc_w: Vec<u16> = "en-US\0".encode_utf16().collect();
    let fmt = dw
        .CreateTextFormat(
            PCWSTR(face_w.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(loc_w.as_ptr()),
        )
        .map_err(|e| format!("CreateTextFormat({face}): {e}"))?;
    let _ = fmt.SetTextAlignment(align);
    let _ = fmt.SetParagraphAlignment(valign);
    let _ = fmt.SetWordWrapping(if wrap {
        DWRITE_WORD_WRAPPING_WRAP
    } else {
        DWRITE_WORD_WRAPPING_NO_WRAP
    });
    Ok(fmt)
}

unsafe fn create_styles(dw: &IDWriteFactory) -> Result<TextStyles, String> {
    let disp = "Segoe UI Variable Display";
    let text = "Segoe UI Variable Text";
    Ok(TextStyles {
        ui_title: mk_fmt(
            dw,
            disp,
            15.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_splash_title: mk_fmt(
            dw,
            disp,
            22.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_splash_sub: mk_fmt(
            dw,
            text,
            11.5,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_card_title: mk_fmt(
            dw,
            disp,
            13.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_section: mk_fmt(
            dw,
            disp,
            12.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_body: mk_fmt(
            dw,
            text,
            12.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_body_med: mk_fmt(
            dw,
            text,
            12.5,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_label: mk_fmt(
            dw,
            text,
            11.5,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_meta: mk_fmt(
            dw,
            text,
            11.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            true,
        )?,
        ui_small: mk_fmt(
            dw,
            text,
            10.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_small_right: mk_fmt(
            dw,
            text,
            10.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_small_center: mk_fmt(
            dw,
            text,
            11.0,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_btn_center: mk_fmt(
            dw,
            text,
            12.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_micro: mk_fmt(
            dw,
            text,
            9.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_notch_num: mk_fmt(
            dw,
            text,
            12.0,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_pct_num: mk_fmt(
            dw,
            disp,
            16.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
    })
}

fn d2d_rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn d2d_rrect(r: RectF, rad: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: d2d_rect(r),
        radiusX: rad,
        radiusY: rad,
    }
}

unsafe fn make_vgrad_brush(
    rt: &ID2D1RenderTarget,
    y0: f32,
    y1: f32,
    stops: &[(f32, ColorRgba)],
) -> Result<ID2D1LinearGradientBrush, String> {
    let d_stops: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|(pos, col)| D2D1_GRADIENT_STOP {
            position: *pos,
            color: col.d2d(),
        })
        .collect();
    let coll = rt
        .CreateGradientStopCollection(&d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        .map_err(|e| format!("CreateGradientStopCollection: {e}"))?;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2 { X: 0.0, Y: y0 },
        endPoint: Vector2 { X: 0.0, Y: y1 },
    };
    rt.CreateLinearGradientBrush(&props, None, &coll)
        .map_err(|e| format!("CreateLinearGradientBrush: {e}"))
}

unsafe fn make_radial_glow(
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    inner: ColorRgba,
    outer: ColorRgba,
) -> Result<ID2D1RadialGradientBrush, String> {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: inner.d2d(),
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: outer.d2d(),
        },
    ];
    let coll = rt
        .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        .map_err(|e| format!("radial stops: {e}"))?;
    let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
        center: Vector2 { X: cx, Y: cy },
        gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
        radiusX: rx,
        radiusY: ry,
    };
    rt.CreateRadialGradientBrush(&props, None, &coll)
        .map_err(|e| format!("CreateRadialGradientBrush: {e}"))
}

unsafe fn draw_proof_backdrop(
    rt: &ID2D1RenderTarget,
    pal: &ThemePalette,
    placement: NotchPlacement,
    layout: &ComputedLayout,
) -> Result<(), String> {
    let full = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: layout.host_w,
        bottom: layout.host_h,
    };
    let glows = if pal.is_dark {
        [
            (
                layout.host_w * 0.16,
                layout.host_h * 0.28,
                210.0,
                160.0,
                ColorRgba::from_hex(0x0E7A6D, 0.55),
                ColorRgba::from_hex(0x0E7A6D, 0.0),
            ),
            (
                layout.host_w * 0.65,
                layout.host_h * 0.48,
                240.0,
                180.0,
                ColorRgba::from_hex(0x1450A3, 0.58),
                ColorRgba::from_hex(0x1450A3, 0.0),
            ),
            (
                layout.host_w * 0.28,
                layout.host_h * 0.84,
                220.0,
                150.0,
                ColorRgba::from_hex(0xB85D19, 0.42),
                ColorRgba::from_hex(0xB85D19, 0.0),
            ),
        ]
    } else {
        [
            (
                layout.host_w * 0.18,
                layout.host_h * 0.28,
                210.0,
                160.0,
                ColorRgba::from_hex(0x52E2CC, 0.55),
                ColorRgba::from_hex(0x52E2CC, 0.0),
            ),
            (
                layout.host_w * 0.66,
                layout.host_h * 0.48,
                230.0,
                180.0,
                ColorRgba::from_hex(0x63A8FF, 0.55),
                ColorRgba::from_hex(0x63A8FF, 0.0),
            ),
            (
                layout.host_w * 0.25,
                layout.host_h * 0.82,
                210.0,
                145.0,
                ColorRgba::from_hex(0xFFB470, 0.48),
                ColorRgba::from_hex(0xFFB470, 0.0),
            ),
        ]
    };

    for (cx, cy, rx, ry, inner, outer) in glows {
        let rg = make_radial_glow(rt, cx, cy, rx, ry, inner, outer)?;
        rt.FillRectangle(&full, &rg);
    }

    if placement == NotchPlacement::NotchTopCenter {
        let bar_col = if pal.is_dark {
            ColorRgba::from_hex(0x0B0F17, 0.72)
        } else {
            ColorRgba::from_hex(0xF6F8FC, 0.72)
        };
        if let Ok(bar_br) = rt.CreateSolidColorBrush(&bar_col.d2d(), None) {
            rt.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: layout.host_w,
                    bottom: 28.0,
                },
                &bar_br,
            );
        }
    }
    Ok(())
}

unsafe fn draw_text(
    rt: &ID2D1RenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    brush: &ID2D1SolidColorBrush,
) {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let base_brush: ID2D1Brush = brush.clone().into();
    let dr = d2d_rect(rect);
    rt.DrawText(
        &utf16,
        fmt,
        &dr,
        &base_brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
        DWRITE_MEASURING_MODE_NATURAL,
    );
}

unsafe fn draw_text_tnum(
    dw: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    typo: &IDWriteTypography,
    rect: RectF,
    brush: &ID2D1SolidColorBrush,
) {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let Ok(tl) = dw.CreateTextLayout(&utf16, fmt, rect.w.max(1.0), rect.h.max(1.0)) else {
        draw_text(rt, text, fmt, rect, brush);
        return;
    };
    let _ = tl.SetTypography(
        typo,
        DWRITE_TEXT_RANGE {
            startPosition: 0,
            length: utf16.len() as u32,
        },
    );
    let base_brush: ID2D1Brush = brush.clone().into();
    rt.DrawTextLayout(
        Vector2 {
            X: rect.x,
            Y: rect.y,
        },
        &tl,
        &base_brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_quota_percent_pair(
    dw: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    pct_str: &str,
    suffix_str: &str,
    st: &TextStyles,
    typo: &IDWriteTypography,
    rect: RectF,
    val_brush: &ID2D1SolidColorBrush,
    suf_brush: &ID2D1SolidColorBrush,
) {
    let pct_w_len = pct_str.encode_utf16().count() as u32;
    let combined = format!("{pct_str} {suffix_str}");
    let full_w: Vec<u16> = combined.encode_utf16().collect();
    let total_len = full_w.len() as u32;
    let suf_len = total_len.saturating_sub(pct_w_len);

    let Ok(tl) = dw.CreateTextLayout(&full_w, &st.ui_pct_num, rect.w.max(1.0), rect.h.max(1.0))
    else {
        draw_text(rt, &combined, &st.ui_pct_num, rect, val_brush);
        return;
    };

    let pct_range = DWRITE_TEXT_RANGE {
        startPosition: 0,
        length: pct_w_len,
    };
    let _ = tl.SetTypography(typo, pct_range);
    if let Ok(unk) = val_brush.cast::<IUnknown>() {
        let _ = tl.SetDrawingEffect(&unk, pct_range);
    }

    if suf_len > 0 {
        let suf_range = DWRITE_TEXT_RANGE {
            startPosition: pct_w_len,
            length: suf_len,
        };
        let _ = tl.SetFontSize(10.5, suf_range);
        let _ = tl.SetFontWeight(DWRITE_FONT_WEIGHT_MEDIUM, suf_range);
        if let Ok(unk) = suf_brush.cast::<IUnknown>() {
            let _ = tl.SetDrawingEffect(&unk, suf_range);
        }
    }

    let base_brush: ID2D1Brush = val_brush.clone().into();
    rt.DrawTextLayout(
        Vector2 {
            X: rect.x,
            Y: rect.y,
        },
        &tl,
        &base_brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_glass_surface(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    radius: f32,
    top_col: ColorRgba,
    bot_col: ColorRgba,
    rim_top: ColorRgba,
    rim_mid: ColorRgba,
    rim_bot: ColorRgba,
    alpha: f32,
) -> Result<(), String> {
    let rr = d2d_rrect(rect, radius);
    let fill_grad = make_vgrad_brush(
        rt,
        rect.y,
        rect.bottom(),
        &[
            (0.0, top_col.mul_alpha(alpha)),
            (1.0, bot_col.mul_alpha(alpha)),
        ],
    )?;
    rt.FillRoundedRectangle(&rr, &fill_grad);

    let rim_grad = make_vgrad_brush(
        rt,
        rect.y,
        rect.bottom(),
        &[
            (0.0, rim_top.mul_alpha(alpha)),
            (0.45, rim_mid.mul_alpha(alpha)),
            (1.0, rim_bot.mul_alpha(alpha)),
        ],
    )?;
    rt.DrawRoundedRectangle(&rr, &rim_grad, 1.0, None);
    Ok(())
}

unsafe fn draw_glass_card(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    radius: f32,
    pal: &ThemePalette,
    alpha: f32,
) -> Result<(), String> {
    draw_glass_surface(
        rt,
        rect,
        radius,
        pal.card_top,
        pal.card_bottom,
        pal.card_rim_top,
        pal.card_rim_mid,
        pal.card_rim_bottom,
        alpha,
    )
}

unsafe fn draw_macos_switch(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    on: bool,
    disabled: bool,
    pal: &ThemePalette,
    alpha: f32,
) -> Result<(), String> {
    let eff_a = if disabled { alpha * 0.45 } else { alpha };
    let rad = rect.h * 0.5;
    let rr = d2d_rrect(rect, rad);
    let track_col = if on {
        pal.accent.mul_alpha(eff_a)
    } else {
        pal.switch_off.mul_alpha(eff_a)
    };
    let track_br = rt
        .CreateSolidColorBrush(&track_col.d2d(), None)
        .map_err(|e| format!("sw track br: {e}"))?;
    rt.FillRoundedRectangle(&rr, &track_br);

    if !on {
        let rim_br = rt
            .CreateSolidColorBrush(&pal.hairline.mul_alpha(eff_a).d2d(), None)
            .map_err(|e| format!("sw rim br: {e}"))?;
        rt.DrawRoundedRectangle(&rr, &rim_br, 0.75, None);
    }

    let knob_r = (rect.h - 4.0) * 0.5;
    let knob_cx = if on {
        rect.right() - 2.0 - knob_r
    } else {
        rect.x + 2.0 + knob_r
    };
    let knob_cy = rect.y + rect.h * 0.5;

    let sh_br = rt
        .CreateSolidColorBrush(&ColorRgba::from_hex(0x000000, 0.22 * eff_a).d2d(), None)
        .map_err(|e| format!("sw shadow: {e}"))?;
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: Vector2 {
                X: knob_cx,
                Y: knob_cy + 0.8,
            },
            radiusX: knob_r,
            radiusY: knob_r,
        },
        &sh_br,
    );

    let knob_br = rt
        .CreateSolidColorBrush(&pal.switch_knob.mul_alpha(eff_a).d2d(), None)
        .map_err(|e| format!("sw knob br: {e}"))?;
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: Vector2 {
                X: knob_cx,
                Y: knob_cy,
            },
            radiusX: knob_r,
            radiusY: knob_r,
        },
        &knob_br,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_macos_checkbox(
    d2d: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    rect: RectF,
    checked: bool,
    disabled: bool,
    pal: &ThemePalette,
    alpha: f32,
) -> Result<(), String> {
    let eff_a = if disabled { alpha * 0.45 } else { alpha };
    let rr = d2d_rrect(rect, 4.0);
    if checked {
        let acc_br = rt
            .CreateSolidColorBrush(&pal.accent.mul_alpha(eff_a).d2d(), None)
            .map_err(|e| format!("chk fill: {e}"))?;
        rt.FillRoundedRectangle(&rr, &acc_br);
        let white_br = rt
            .CreateSolidColorBrush(&ColorRgba::from_hex(0xFFFFFF, eff_a).d2d(), None)
            .map_err(|e| format!("chk tick: {e}"))?;
        let base_w: ID2D1Brush = white_br.into();
        draw_icon(
            d2d,
            rt,
            &base_w,
            stroke,
            IconKind::Check,
            rect.x + rect.w * 0.5,
            rect.y + rect.h * 0.5,
            10.5,
        );
    } else {
        let bg_br = rt
            .CreateSolidColorBrush(&pal.control_bg.mul_alpha(eff_a).d2d(), None)
            .map_err(|e| format!("chk bg: {e}"))?;
        let rim_br = rt
            .CreateSolidColorBrush(&pal.card_rim_top.mul_alpha(eff_a * 0.8).d2d(), None)
            .map_err(|e| format!("chk rim: {e}"))?;
        rt.FillRoundedRectangle(&rr, &bg_br);
        rt.DrawRoundedRectangle(&rr, &rim_br, 1.0, None);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_segmented_control(
    rt: &ID2D1RenderTarget,
    st: &TextStyles,
    rect: RectF,
    labels: &[&str],
    active_frac: f32,
    active_idx: usize,
    use_accent_thumb: bool,
    pal: &ThemePalette,
    alpha: f32,
) -> Result<(), String> {
    let n = labels.len().max(1) as f32;
    let outer_r = rect.h * 0.5;
    let track_br = rt
        .CreateSolidColorBrush(&pal.control_bg.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("seg bg: {e}"))?;
    let rim_br = rt
        .CreateSolidColorBrush(&pal.hairline.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("seg rim: {e}"))?;
    rt.FillRoundedRectangle(&d2d_rrect(rect, outer_r), &track_br);
    rt.DrawRoundedRectangle(&d2d_rrect(rect, outer_r), &rim_br, 0.75, None);

    let seg_w = rect.w / n;
    let thumb_w = seg_w - 4.0;
    let thumb_x = rect.x + 2.0 + active_frac.clamp(0.0, n - 1.0) * seg_w;
    let thumb_rect = RectF::new(thumb_x, rect.y + 2.0, thumb_w, rect.h - 4.0);
    let thumb_col = if use_accent_thumb {
        pal.accent.mul_alpha(alpha)
    } else {
        pal.seg_thumb.mul_alpha(alpha)
    };
    let thumb_br = rt
        .CreateSolidColorBrush(&thumb_col.d2d(), None)
        .map_err(|e| format!("seg thumb: {e}"))?;
    rt.FillRoundedRectangle(&d2d_rrect(thumb_rect, thumb_rect.h * 0.5), &thumb_br);
    if !use_accent_thumb {
        let th_rim = rt
            .CreateSolidColorBrush(&pal.card_rim_top.mul_alpha(alpha * 0.65).d2d(), None)
            .map_err(|e| format!("seg th rim: {e}"))?;
        rt.DrawRoundedRectangle(&d2d_rrect(thumb_rect, thumb_rect.h * 0.5), &th_rim, 0.75, None);
    }

    let prim_br = rt
        .CreateSolidColorBrush(&pal.text_primary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("prim: {e}"))?;
    let sec_br = rt
        .CreateSolidColorBrush(&pal.text_secondary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("sec: {e}"))?;
    let white_br = rt
        .CreateSolidColorBrush(&ColorRgba::from_hex(0xFFFFFF, alpha).d2d(), None)
        .map_err(|e| format!("white: {e}"))?;

    for (i, lbl) in labels.iter().enumerate() {
        let item_r = RectF::new(rect.x + (i as f32) * seg_w, rect.y, seg_w, rect.h);
        let text_br = if i == active_idx {
            if use_accent_thumb {
                &white_br
            } else {
                &prim_br
            }
        } else {
            &sec_br
        };
        draw_text(rt, lbl, &st.ui_small_center, item_r, text_br);
    }
    Ok(())
}

unsafe fn build_notch_geometry(
    d2d: &ID2D1Factory,
    rect: RectF,
    ear_r: f32,
    bot_r: f32,
) -> Result<ID2D1PathGeometry, String> {
    let geo = d2d
        .CreatePathGeometry()
        .map_err(|e| format!("CreatePathGeometry: {e}"))?;
    let sink = geo.Open().map_err(|e| format!("geo.Open: {e}"))?;

    let x0 = rect.x;
    let x1 = rect.right();
    let y0 = rect.y;
    let y1 = rect.bottom();
    let er = ear_r.min(x0.max(0.0)).max(0.0);
    let br = bot_r.min(rect.w * 0.45).min(rect.h * 0.48);

    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };

    sink.BeginFigure(v(x0 - er, y0), D2D1_FIGURE_BEGIN_FILLED);
    if er > 0.5 {
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: v(x0 - er * 0.35, y0),
            point2: v(x0, y0 + er * 0.28),
            point3: v(x0, y0 + er),
        });
    }
    sink.AddLine(v(x0, y1 - br));
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: v(x0, y1 - br * 0.45),
        point2: v(x0 + br * 0.45, y1),
        point3: v(x0 + br, y1),
    });
    sink.AddLine(v(x1 - br, y1));
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: v(x1 - br * 0.45, y1),
        point2: v(x1, y1 - br * 0.45),
        point3: v(x1, y1 - br),
    });
    sink.AddLine(v(x1, y0 + er));
    if er > 0.5 {
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: v(x1, y0 + er * 0.28),
            point2: v(x1 + er * 0.35, y0),
            point3: v(x1 + er, y0),
        });
    }
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close().map_err(|e| format!("geo.Close: {e}"))?;
    Ok(geo)
}

unsafe fn draw_splash_card(
    rt: &ID2D1RenderTarget,
    st: &TextStyles,
    atlas: &LogoAtlas,
    logo_cache: &mut LogoBitmapCache,
    pal: &ThemePalette,
    input: &SplashRenderInput<'_>,
    rect: RectF,
) -> Result<(), String> {
    let alpha = input.alpha.clamp(0.0, 1.0);
    let sc = input.scale.clamp(0.85, 1.08);
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    if (sc - 1.0).abs() > 0.001 {
        let mat = Matrix3x2 {
            M11: sc,
            M12: 0.0,
            M21: 0.0,
            M22: sc,
            M31: cx * (1.0 - sc),
            M32: cy * (1.0 - sc),
        };
        rt.SetTransform(&mat);
    }

    for (pad_x, dy_s, sa) in [(4.0f32, 8.0f32, 0.10f32), (1.5f32, 3.0f32, 0.16f32)] {
        let s_br = rt
            .CreateSolidColorBrush(&ColorRgba::from_hex(0x000000, sa * alpha).d2d(), None)
            .map_err(|e| format!("splash shadow br: {e}"))?;
        let sr = RectF::new(
            rect.x - pad_x,
            rect.y + dy_s,
            rect.w + pad_x * 2.0,
            rect.h + 2.0,
        );
        rt.FillRoundedRectangle(&d2d_rrect(sr, 26.0), &s_br);
    }

    draw_glass_surface(
        rt,
        rect,
        24.0,
        pal.shell_top,
        pal.shell_bottom,
        pal.shell_rim_top,
        pal.shell_rim_mid,
        pal.shell_rim_bottom,
        alpha,
    )?;

    logo_cache.draw_brim_app_icon(rt, atlas, cx, rect.y + 56.0, 62.0, alpha)?;

    let prim_br = rt
        .CreateSolidColorBrush(&pal.text_primary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("prim: {e}"))?;
    let sec_br = rt
        .CreateSolidColorBrush(&pal.text_secondary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("sec: {e}"))?;
    draw_text(
        rt,
        "Brim",
        &st.ui_splash_title,
        RectF::new(rect.x + 16.0, rect.y + 96.0, rect.w - 32.0, 28.0),
        &prim_br,
    );
    draw_text(
        rt,
        input.status,
        &st.ui_splash_sub,
        RectF::new(rect.x + 16.0, rect.y + 124.0, rect.w - 32.0, 18.0),
        &sec_br,
    );

    let bar_w = 148.0;
    let bar_h = 4.0;
    let bar_x = cx - bar_w * 0.5;
    let bar_y = rect.y + 158.0;
    let track_br = rt
        .CreateSolidColorBrush(&pal.track_bg.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("trk: {e}"))?;
    let fill_br = rt
        .CreateSolidColorBrush(&pal.healthy.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("fill: {e}"))?;
    rt.FillRoundedRectangle(
        &d2d_rrect(RectF::new(bar_x, bar_y, bar_w, bar_h), bar_h * 0.5),
        &track_br,
    );
    let fw = (bar_w * input.progress.clamp(0.08, 1.0)).max(bar_h);
    rt.FillRoundedRectangle(
        &d2d_rrect(RectF::new(bar_x, bar_y, fw, bar_h), bar_h * 0.5),
        &fill_br,
    );

    rt.SetTransform(&Matrix3x2::identity());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_frame(
    d2d: &ID2D1Factory,
    dw: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    typo: &IDWriteTypography,
    st: &TextStyles,
    atlas: &LogoAtlas,
    logo_cache: &mut LogoBitmapCache,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
) -> Result<(), String> {
    let phase = input.expand_phase.clamp(0.0, 1.0);
    let shell_top = ColorRgba::lerp(pal.collapsed_shell, pal.shell_top, phase);
    let shell_bot = ColorRgba::lerp(pal.collapsed_shell, pal.shell_bottom, phase);
    let shell_grad = make_vgrad_brush(
        rt,
        layout.current_rect.y,
        layout.current_rect.bottom(),
        &[(0.0, shell_top), (1.0, shell_bot)],
    )?;
    let rim_grad = make_vgrad_brush(
        rt,
        layout.current_rect.y,
        layout.current_rect.bottom(),
        &[
            (0.0, pal.shell_rim_top.mul_alpha(0.3 + 0.7 * phase)),
            (0.42, pal.shell_rim_mid.mul_alpha(0.3 + 0.7 * phase)),
            (1.0, pal.shell_rim_bottom.mul_alpha(0.3 + 0.7 * phase)),
        ],
    )?;

    if phase > 0.05 {
        for (pad_x, dy_s, sa) in [(2.0f32, 5.0f32, 0.08f32), (1.0f32, 2.0f32, 0.14f32)] {
            let s_br = rt
                .CreateSolidColorBrush(&ColorRgba::from_hex(0x000000, sa * phase).d2d(), None)
                .map_err(|e| format!("shadow br: {e}"))?;
            let sr = RectF::new(
                layout.current_rect.x - pad_x,
                layout.current_rect.y + dy_s,
                layout.current_rect.w + pad_x * 2.0,
                layout.current_rect.h,
            );
            if layout.is_notch_attached {
                let ear_r = 7.0 + (EAR_R - 7.0) * phase;
                let bot_r = 14.0 + 8.0 * phase;
                let sgeo = build_notch_geometry(d2d, sr, ear_r, bot_r)?;
                rt.FillGeometry(&sgeo, &s_br, None);
            } else {
                let rad = 14.0 + 8.0 * phase;
                rt.FillRoundedRectangle(&d2d_rrect(sr, rad), &s_br);
            }
        }
    }

    if layout.is_notch_attached {
        let ear_r = 7.0 + (EAR_R - 7.0) * phase;
        let bot_r = 14.0 + 8.0 * phase;
        let geo = build_notch_geometry(d2d, layout.current_rect, ear_r, bot_r)?;
        rt.FillGeometry(&geo, &shell_grad, None);
        if phase > 0.05 || !pal.is_dark {
            rt.DrawGeometry(&geo, &rim_grad, 1.0, None);
        } else if let Ok(edge_br) =
            rt.CreateSolidColorBrush(&pal.text_primary.mul_alpha(0.18).d2d(), None)
        {
            rt.DrawGeometry(&geo, &edge_br, 1.0, None);
        }
    } else {
        let rad = 14.0 + 8.0 * phase;
        let rr = d2d_rrect(layout.current_rect, rad);
        rt.FillRoundedRectangle(&rr, &shell_grad);
        rt.DrawRoundedRectangle(&rr, &rim_grad, 1.0, None);
    }

    if phase < 0.35 {
        let a = 1.0 - (phase / 0.35);
        draw_collapsed_notch(
            d2d,
            dw,
            rt,
            stroke,
            typo,
            st,
            atlas,
            logo_cache,
            pal,
            input,
            layout.collapsed_rect,
            a,
        )?;
    }

    if phase > 0.20 {
        let a = ((phase - 0.20) / 0.80).clamp(0.0, 1.0);
        let clip_r = d2d_rect(layout.current_rect);
        let _ = rt.PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        draw_expanded_shell(
            d2d,
            dw,
            rt,
            stroke,
            typo,
            st,
            atlas,
            logo_cache,
            pal,
            input,
            layout,
            a,
        )?;
        let _ = rt.PopAxisAlignedClip();
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_collapsed_notch(
    d2d: &ID2D1Factory,
    dw: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    typo: &IDWriteTypography,
    st: &TextStyles,
    atlas: &LogoAtlas,
    logo_cache: &mut LogoBitmapCache,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    rect: RectF,
    alpha: f32,
) -> Result<(), String> {
    let prim_br = rt
        .CreateSolidColorBrush(&pal.text_primary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let mut_br = rt
        .CreateSolidColorBrush(&pal.text_muted.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let cau_br = rt
        .CreateSolidColorBrush(&pal.caution.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;

    let cy = rect.y + rect.h * 0.5;
    let entries = collapsed_notch_entries(input.cfg, input.snapshots);

    if entries.is_empty() {
        logo_cache.draw_brim_mark(
            rt,
            atlas,
            pal.is_dark,
            pal.healthy,
            rect.x + 14.0 + 7.0,
            cy,
            14.0,
            alpha,
        )?;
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
            "Brim · Reconnect"
        } else if has_rate {
            "Brim · Cooldown"
        } else if has_offline {
            "Brim · Offline"
        } else if has_ag_unconfigured {
            "Brim · Sign in"
        } else {
            "Brim · Ready"
        };
        draw_text(
            rt,
            msg,
            &st.ui_label,
            RectF::new(rect.x + 34.0, rect.y, rect.right() - (rect.x + 34.0) - 10.0, rect.h),
            &prim_br,
        );
        return Ok(());
    }

    let is_multi_provider = entries.iter().filter(|e| e.show_provider_logo).count() > 1;
    let mut sx = rect.x + 14.0;
    let count = entries.len();

    if !is_multi_provider {
        logo_cache.draw_provider_logo(
            rt,
            atlas,
            entries[0].provider,
            pal.is_dark,
            LogoTone::Primary,
            pal.text_primary,
            sx + 7.0,
            cy,
            14.0,
            alpha,
        )?;
        sx += 22.0;
    }

    for (i, entry) in entries.iter().enumerate() {
        if is_multi_provider && entry.show_provider_logo {
            logo_cache.draw_provider_logo(
                rt,
                atlas,
                entry.provider,
                pal.is_dark,
                LogoTone::Primary,
                pal.text_primary,
                sx + 6.5,
                cy,
                13.0,
                alpha,
            )?;
            sx += 18.0;
        }

        let w = entry.window;
        let item_w = collapsed_item_width(w, input.now);

        draw_text(
            rt,
            &w.short_label,
            &st.ui_micro,
            RectF::new(sx, rect.y + 1.5, 18.0, rect.h - 4.0),
            &mut_br,
        );

        let pct_str = format!("{:.0}%", w.display_percent(input.cfg.number_mode));
        let val_col = pal.value_text_color(w.used_percent).mul_alpha(alpha);
        let val_br = rt
            .CreateSolidColorBrush(&val_col.d2d(), None)
            .map_err(|e| format!("val_br: {e}"))?;
        draw_text_tnum(
            dw,
            rt,
            &pct_str,
            &st.ui_notch_num,
            typo,
            RectF::new(sx + 17.0, rect.y, 34.0, rect.h),
            &val_br,
        );

        if w.pace_exhaustion(input.now).is_some() {
            let base_c: ID2D1Brush = cau_br.clone().into();
            draw_icon(
                d2d,
                rt,
                &base_c,
                stroke,
                IconKind::Hourglass,
                sx + 53.5,
                cy,
                10.5,
            );
        }

        sx += item_w;
        if i + 1 < count {
            draw_text(
                rt,
                "·",
                &st.ui_small_center,
                RectF::new(sx, rect.y, 12.0, rect.h),
                &prim_br,
            );
            sx += 12.0;
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_expanded_shell(
    d2d: &ID2D1Factory,
    dw: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    typo: &IDWriteTypography,
    st: &TextStyles,
    atlas: &LogoAtlas,
    logo_cache: &mut LogoBitmapCache,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
    alpha: f32,
) -> Result<(), String> {
    let prim_br = rt
        .CreateSolidColorBrush(&pal.text_primary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let sec_br = rt
        .CreateSolidColorBrush(&pal.text_secondary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let mut_br = rt
        .CreateSolidColorBrush(&pal.text_muted.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let acc_br = rt
        .CreateSolidColorBrush(&pal.accent.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let succ_br = rt
        .CreateSolidColorBrush(&pal.success.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let hover_br = rt
        .CreateSolidColorBrush(&pal.control_hover.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;

    let side_x = layout.expanded_rect.x;
    let is_hover = |act: &HitAction| input.hover_action == Some(act);
    let is_press = |act: &HitAction| input.pressed_action == Some(act);

    match input.page {
        ActivePage::Overview => {
            logo_cache.draw_brim_mark(
                rt,
                atlas,
                pal.is_dark,
                pal.healthy,
                side_x + 21.0,
                21.0,
                16.0,
                alpha,
            )?;
            draw_text(
                rt,
                "Brim",
                &st.ui_title,
                RectF::new(side_x + 34.0, 0.0, 120.0, 42.0),
                &prim_br,
            );

            let active_idx = if input.cfg.number_mode == NumberMode::Used {
                1
            } else {
                0
            };
            draw_segmented_control(
                rt,
                st,
                layout.mode_seg_rect,
                &["Left", "Used"],
                input.mode_thumb,
                active_idx,
                true,
                pal,
                alpha,
            )?;
        }
        ActivePage::Settings => {
            let back_r = RectF::new(side_x + 12.0, 8.0, 74.0, 26.0);
            draw_glass_surface(
                rt,
                back_r,
                13.0,
                if is_hover(&HitAction::BackToOverview) || is_press(&HitAction::BackToOverview) {
                    pal.control_hover
                } else {
                    pal.capsule_fill
                },
                pal.card_bottom,
                pal.card_rim_top,
                pal.card_rim_mid,
                pal.card_rim_bottom,
                alpha,
            )?;
            let base_prim: ID2D1Brush = prim_br.clone().into();
            draw_icon(
                d2d,
                rt,
                &base_prim,
                stroke,
                IconKind::Back,
                back_r.x + 14.0,
                back_r.y + 13.0,
                11.0,
            );
            draw_text(
                rt,
                "Usage",
                &st.ui_small_center,
                RectF::new(back_r.x + 18.0, back_r.y, 48.0, 26.0),
                &prim_br,
            );
            draw_text(
                rt,
                "Settings",
                &st.ui_title,
                RectF::new(side_x + 96.0, 0.0, 140.0, 42.0),
                &prim_br,
            );
        }
    }

    let body_clip = d2d_rect(layout.content_clip_rect);
    let _ = rt.PushAxisAlignedClip(&body_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let dy = layout.header_rect.bottom() - input.scroll_y.clamp(0.0, layout.max_scroll);

    match input.page {
        ActivePage::Overview => draw_overview_body(
            d2d,
            dw,
            rt,
            stroke,
            typo,
            st,
            atlas,
            logo_cache,
            pal,
            input,
            layout,
            dy,
            alpha,
        )?,
        ActivePage::Settings => draw_settings_body(
            d2d,
            rt,
            stroke,
            st,
            atlas,
            logo_cache,
            pal,
            input,
            layout,
            dy,
            alpha,
        )?,
    }

    if layout.max_scroll > 1.0 {
        let track_h = layout.content_clip_rect.h - 8.0;
        let thumb_h =
            (track_h * (layout.content_clip_rect.h / layout.content_total_h)).clamp(24.0, track_h);
        let frac = input.scroll_y.clamp(0.0, layout.max_scroll) / layout.max_scroll;
        let thumb_y = layout.content_clip_rect.y + 4.0 + frac * (track_h - thumb_h);
        let sb_rect = RectF::new(side_x + EXPANDED_W - 5.5, thumb_y, 2.5, thumb_h);
        rt.FillRoundedRectangle(&d2d_rrect(sb_rect, 1.25), &mut_br);
    }

    let _ = rt.PopAxisAlignedClip();

    let fbar = layout.footer_bar_rect;
    draw_glass_surface(
        rt,
        fbar,
        16.0,
        pal.footer_fill,
        pal.card_bottom,
        pal.card_rim_top,
        pal.card_rim_mid,
        pal.card_rim_bottom,
        alpha,
    )?;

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
                let base_s: ID2D1Brush = succ_br.clone().into();
                draw_icon(
                    d2d,
                    rt,
                    &base_s,
                    stroke,
                    IconKind::CheckCircle,
                    fbar.x + 17.0,
                    fbar.y + fbar.h * 0.5,
                    13.0,
                );
                let age = format_relative_age(Some(ts), input.now);
                draw_text(
                    rt,
                    &age,
                    &st.ui_small,
                    RectF::new(fbar.x + 28.0, fbar.y, 230.0, fbar.h),
                    &sec_br,
                );
            } else {
                let base_m: ID2D1Brush = mut_br.clone().into();
                draw_icon(
                    d2d,
                    rt,
                    &base_m,
                    stroke,
                    IconKind::Clock,
                    fbar.x + 17.0,
                    fbar.y + fbar.h * 0.5,
                    12.5,
                );
                let lbl = if refreshing {
                    "Syncing providers..."
                } else {
                    "Ready to connect"
                };
                draw_text(
                    rt,
                    lbl,
                    &st.ui_small,
                    RectF::new(fbar.x + 28.0, fbar.y, 220.0, fbar.h),
                    &sec_br,
                );
            }

            if let Some(cap) = layout.footer_capsule_rect {
                draw_glass_surface(
                    rt,
                    cap,
                    13.0,
                    pal.capsule_fill,
                    pal.card_bottom,
                    pal.card_rim_top,
                    pal.card_rim_mid,
                    pal.card_rim_bottom,
                    alpha,
                )?;

                let btn_specs = [
                    (cap.x + 2.0, HitAction::Refresh, IconKind::Refresh),
                    (
                        cap.x + 30.0,
                        HitAction::TogglePin,
                        IconKind::Pin(input.pinned),
                    ),
                    (cap.x + 58.0, HitAction::OpenSettings, IconKind::Settings),
                ];
                for (bx, act, icon) in btn_specs {
                    let br = RectF::new(bx, cap.y + 1.0, 28.0, cap.h - 2.0);
                    if is_hover(&act) || is_press(&act) {
                        rt.FillRoundedRectangle(&d2d_rrect(br, br.h * 0.5), &hover_br);
                    }
                    let ib: ID2D1Brush =
                        if matches!(act, HitAction::TogglePin) && input.pinned {
                            acc_br.clone().into()
                        } else {
                            prim_br.clone().into()
                        };
                    let cx = br.x + 14.0;
                    let cy = br.y + br.h * 0.5;
                    if matches!(icon, IconKind::Refresh) && refreshing {
                        let cos_a = input.spin_rad.cos();
                        let sin_a = input.spin_rad.sin();
                        let rot = Matrix3x2 {
                            M11: cos_a,
                            M12: sin_a,
                            M21: -sin_a,
                            M22: cos_a,
                            M31: cx - cx * cos_a + cy * sin_a,
                            M32: cy - cx * sin_a - cy * cos_a,
                        };
                        rt.SetTransform(&rot);
                        draw_icon(d2d, rt, &ib, stroke, icon, cx, cy, 13.5);
                        rt.SetTransform(&Matrix3x2::identity());
                    } else {
                        draw_icon(d2d, rt, &ib, stroke, icon, cx, cy, 13.5);
                    }
                }
            }
        }
        ActivePage::Settings => {
            draw_text(
                rt,
                "Brim · Local only",
                &st.ui_small,
                RectF::new(fbar.x + 14.0, fbar.y, 260.0, fbar.h),
                &sec_br,
            );
            if let Some(qb) = layout.quit_btn_rect {
                draw_glass_surface(
                    rt,
                    qb,
                    12.0,
                    if is_hover(&HitAction::QuitApp) {
                        pal.control_hover
                    } else {
                        pal.capsule_fill
                    },
                    pal.card_bottom,
                    pal.card_rim_top,
                    pal.card_rim_mid,
                    pal.card_rim_bottom,
                    alpha,
                )?;
                draw_text(rt, "Quit", &st.ui_small_center, qb, &prim_br);
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_overview_body(
    d2d: &ID2D1Factory,
    dw: &IDWriteFactory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    typo: &IDWriteTypography,
    st: &TextStyles,
    atlas: &LogoAtlas,
    logo_cache: &mut LogoBitmapCache,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
    dy: f32,
    alpha: f32,
) -> Result<(), String> {
    let hair_br = rt
        .CreateSolidColorBrush(&pal.hairline.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let prim_br = rt
        .CreateSolidColorBrush(&pal.text_primary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let sec_br = rt
        .CreateSolidColorBrush(&pal.text_secondary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let mut_br = rt
        .CreateSolidColorBrush(&pal.text_muted.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let track_br = rt
        .CreateSolidColorBrush(&pal.track_bg.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let tick_br = rt
        .CreateSolidColorBrush(&pal.pace_tick.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let cau_br = rt
        .CreateSolidColorBrush(&pal.caution.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let err_br = rt
        .CreateSolidColorBrush(&pal.critical.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let pbtn_bg = rt
        .CreateSolidColorBrush(&pal.primary_btn_bg.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let pbtn_fg = rt
        .CreateSolidColorBrush(&pal.primary_btn_fg.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let ctrl_br = rt
        .CreateSolidColorBrush(&pal.control_bg.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;

    if layout.overview_cards.is_empty() {
        let cr = RectF::new(
            layout.expanded_rect.x + OUTER_PAD,
            4.0 + dy,
            EXPANDED_W - OUTER_PAD * 2.0,
            96.0,
        );
        draw_glass_card(rt, cr, 18.0, pal, alpha)?;
        draw_text(
            rt,
            "No providers enabled",
            &st.ui_card_title,
            RectF::new(cr.x + 16.0, cr.y + 18.0, cr.w - 32.0, 22.0),
            &prim_br,
        );
        draw_text(
            rt,
            "Open Settings below to enable any of the 15 supported AI coding tools.",
            &st.ui_meta,
            RectF::new(cr.x + 16.0, cr.y + 44.0, cr.w - 32.0, 36.0),
            &sec_br,
        );
        return Ok(());
    }

    for card in &layout.overview_cards {
        let cr = RectF::new(card.rect.x, card.rect.y + dy, card.rect.w, card.rect.h);
        if cr.bottom() < layout.content_clip_rect.y - 4.0
            || cr.y > layout.content_clip_rect.bottom() + 4.0
        {
            continue;
        }
        draw_glass_card(rt, cr, 18.0, pal, alpha)?;

        let snap = input.snapshots.iter().find(|s| s.provider == card.provider);
        let acc = snap.and_then(|s| s.active_account());

        logo_cache.draw_provider_logo(
            rt,
            atlas,
            card.provider,
            pal.is_dark,
            LogoTone::Primary,
            pal.text_primary,
            cr.x + 22.0,
            cr.y + 20.0,
            17.0,
            alpha,
        )?;
        draw_text(
            rt,
            card.provider.display_name(),
            &st.ui_card_title,
            RectF::new(cr.x + 37.0, cr.y + 1.0, 185.0, 38.0),
            &prim_br,
        );

        if let Some(plan) = acc.and_then(|a| a.plan_name.as_deref()) {
            let pw = (plan.len() as f32 * 6.4 + 18.0).clamp(54.0, 134.0);
            let pr = RectF::new(cr.right() - 12.0 - pw, cr.y + 9.0, pw, 20.0);
            draw_glass_surface(
                rt,
                pr,
                10.0,
                pal.capsule_fill,
                pal.card_bottom,
                pal.card_rim_top,
                pal.card_rim_mid,
                pal.card_rim_bottom,
                alpha,
            )?;
            draw_text(rt, plan, &st.ui_small_center, pr, &sec_br);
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
                    rt,
                    st,
                    adj_seg,
                    &labels,
                    s.active_account_idx as f32,
                    s.active_account_idx,
                    false,
                    pal,
                    alpha,
                )?;
                if let Some(add_r) = card.add_acc_rect {
                    let adj = RectF::new(add_r.x, add_r.y + dy, add_r.w, add_r.h);
                    draw_glass_surface(
                        rt,
                        adj,
                        12.0,
                        pal.capsule_fill,
                        pal.card_bottom,
                        pal.card_rim_top,
                        pal.card_rim_mid,
                        pal.card_rim_bottom,
                        alpha,
                    )?;
                    let base_p: ID2D1Brush = prim_br.clone().into();
                    draw_icon(
                        d2d,
                        rt,
                        &base_p,
                        stroke,
                        IconKind::Plus,
                        adj.x + 12.0,
                        adj.y + 12.0,
                        11.0,
                    );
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
                    draw_text(
                        rt,
                        &w.label,
                        &st.ui_label,
                        RectF::new(ix, row_y + 4.0, label_w, 22.0),
                        &prim_br,
                    );

                    let pct_val = w.display_percent(input.cfg.number_mode);
                    let pct_num = format!("{:.0}%", pct_val);
                    let suffix = if input.cfg.number_mode == NumberMode::Left {
                        "left"
                    } else {
                        "used"
                    };
                    let val_col = pal.value_text_color(w.used_percent).mul_alpha(alpha);
                    let val_br = rt
                        .CreateSolidColorBrush(&val_col.d2d(), None)
                        .map_err(|e| format!("val_br: {e}"))?;
                    draw_quota_percent_pair(
                        dw,
                        rt,
                        &pct_num,
                        suffix,
                        st,
                        typo,
                        RectF::new(ix + iw - pct_w, row_y + 2.0, pct_w, 24.0),
                        &val_br,
                        &sec_br,
                    );

                    let track_y = row_y + 30.0;
                    let track_h = 4.5;
                    rt.FillRoundedRectangle(
                        &d2d_rrect(RectF::new(ix, track_y, iw, track_h), track_h * 0.5),
                        &track_br,
                    );
                    let fill_frac = (pct_val / 100.0).clamp(0.0, 1.0) as f32;
                    if fill_frac > 0.005 {
                        let fw = (iw * fill_frac).max(track_h);
                        let pcol = pal.progress_color(w.used_percent).mul_alpha(alpha);
                        let pbr = rt
                            .CreateSolidColorBrush(&pcol.d2d(), None)
                            .map_err(|e| format!("pbr: {e}"))?;
                        rt.FillRoundedRectangle(
                            &d2d_rrect(RectF::new(ix, track_y, fw, track_h), track_h * 0.5),
                            &pbr,
                        );
                    }
                    if let Some(tick) = w.pace_tick_fraction(input.cfg.number_mode, input.now) {
                        let tx = ix + iw * (tick as f32);
                        rt.DrawLine(
                            Vector2 {
                                X: tx,
                                Y: track_y - 1.5,
                            },
                            Vector2 {
                                X: tx,
                                Y: track_y + track_h + 1.5,
                            },
                            &tick_br,
                            1.25,
                            None,
                        );
                    }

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
                        let base_c: ID2D1Brush = cau_br.clone().into();
                        draw_icon(
                            d2d,
                            rt,
                            &base_c,
                            stroke,
                            IconKind::Hourglass,
                            ix + 5.0,
                            row_y + 49.0,
                            10.0,
                        );
                        let line = format!("Out {} · {}", format_duration_compact(eta), reset_part);
                        draw_text(
                            rt,
                            &line,
                            &st.ui_small,
                            RectF::new(ix + 14.0, row_y + 41.0, iw - 14.0, 16.0),
                            &cau_br,
                        );
                    } else {
                        let base_m: ID2D1Brush = mut_br.clone().into();
                        draw_icon(
                            d2d,
                            rt,
                            &base_m,
                            stroke,
                            IconKind::Clock,
                            ix + 5.0,
                            row_y + 49.0,
                            10.0,
                        );
                        draw_text(
                            rt,
                            &reset_part,
                            &st.ui_small,
                            RectF::new(ix + 14.0, row_y + 41.0, iw - 14.0, 16.0),
                            &sec_br,
                        );
                    }

                    if col_idx == 0 && is_pair {
                        let vx = grid_x + half_w + 0.5;
                        rt.DrawLine(
                            Vector2 {
                                X: vx,
                                Y: row_y + 7.0,
                            },
                            Vector2 {
                                X: vx,
                                Y: row_y + QUOTA_ROW_H - 9.0,
                            },
                            &hair_br,
                            0.75,
                            None,
                        );
                    }
                }

                if row_idx + 1 < rows.len() {
                    let hy = row_y + QUOTA_ROW_H;
                    rt.DrawLine(
                        Vector2 {
                            X: grid_x + 8.0,
                            Y: hy,
                        },
                        Vector2 {
                            X: grid_x + grid_w - 8.0,
                            Y: hy,
                        },
                        &hair_br,
                        0.75,
                        None,
                    );
                }
            }

            if let (Some(sr), Some(a)) = (card.status_strip_rect, acc) {
                let adj = RectF::new(sr.x, sr.y + dy, sr.w, sr.h);
                rt.DrawLine(
                    Vector2 {
                        X: adj.x,
                        Y: adj.y - 3.0,
                    },
                    Vector2 {
                        X: adj.right(),
                        Y: adj.y - 3.0,
                    },
                    &hair_br,
                    0.75,
                    None,
                );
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
                    let base_c: ID2D1Brush = cau_br.clone().into();
                    draw_icon(
                        d2d,
                        rt,
                        &base_c,
                        stroke,
                        ico,
                        adj.x + 6.0,
                        adj.y + adj.h * 0.5,
                        10.5,
                    );
                    draw_text(
                        rt,
                        &status_line,
                        &st.ui_small,
                        RectF::new(adj.x + 17.0, adj.y, adj.w - 17.0, adj.h),
                        &cau_br,
                    );
                }
            }
        } else if card.provider == ProviderId::Antigravity {
            let top_y = cr.y + if card.show_account_tabs { 70.0 } else { 38.0 };
            let msg = if let Some(err) = input.oauth_error {
                err.to_string()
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

            let msg_br = if input.oauth_error.is_some()
                || matches!(
                    acc.map(|a| &a.freshness),
                    Some(FreshnessState::AuthRequired { .. })
                ) {
                &err_br
            } else {
                &sec_br
            };
            draw_text(
                rt,
                &msg,
                &st.ui_meta,
                RectF::new(cr.x + 14.0, top_y + 4.0, cr.w - 28.0, 42.0),
                msg_br,
            );

            if let Some(btn) = card.sign_in_btn {
                let adj = RectF::new(btn.x, btn.y + dy, btn.w, btn.h);
                if input.oauth_pending {
                    rt.FillRoundedRectangle(&d2d_rrect(adj, 10.0), &ctrl_br);
                    rt.DrawRoundedRectangle(&d2d_rrect(adj, 10.0), &hair_br, 1.0, None);
                    draw_text(rt, "Cancel sign-in", &st.ui_btn_center, adj, &prim_br);
                } else {
                    rt.FillRoundedRectangle(&d2d_rrect(adj, 10.0), &pbtn_bg);
                    draw_text(rt, "Sign in with Google", &st.ui_btn_center, adj, &pbtn_fg);
                }
            }
        } else {
            let (ico, msg, br) = match acc.map(|a| &a.freshness) {
                Some(FreshnessState::AuthRequired { message }) => {
                    (IconKind::Warning, message.as_str(), &err_br)
                }
                Some(FreshnessState::RateLimited { .. }) => (
                    IconKind::Hourglass,
                    "Rate limited · cooldown active, retrying next cycle.",
                    &cau_br,
                ),
                Some(FreshnessState::Stale { reason })
                | Some(FreshnessState::Unavailable { reason }) => {
                    (IconKind::Warning, reason.as_str(), &cau_br)
                }
                Some(FreshnessState::NotConfigured { hint }) => {
                    (IconKind::Clock, hint.as_str(), &sec_br)
                }
                _ => (IconKind::Clock, card.provider.subtitle_hint(), &sec_br),
            };
            let ibr: ID2D1Brush = (*br).clone().into();
            draw_icon(
                d2d,
                rt,
                &ibr,
                stroke,
                ico,
                cr.x + 21.0,
                cr.y + 47.0,
                11.0,
            );
            draw_text(
                rt,
                msg,
                &st.ui_meta,
                RectF::new(cr.x + 33.0, cr.y + 40.0, cr.w - 47.0, 36.0),
                br,
            );
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_settings_body(
    d2d: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    st: &TextStyles,
    atlas: &LogoAtlas,
    logo_cache: &mut LogoBitmapCache,
    pal: &ThemePalette,
    input: &RenderInput<'_>,
    layout: &ComputedLayout,
    dy: f32,
    alpha: f32,
) -> Result<(), String> {
    let Some(si) = &layout.settings_info else {
        return Ok(());
    };

    let hair_br = rt
        .CreateSolidColorBrush(&pal.hairline.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let prim_br = rt
        .CreateSolidColorBrush(&pal.text_primary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let sec_br = rt
        .CreateSolidColorBrush(&pal.text_secondary.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let mut_br = rt
        .CreateSolidColorBrush(&pal.text_muted.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let succ_br = rt
        .CreateSolidColorBrush(&pal.success.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let cau_br = rt
        .CreateSolidColorBrush(&pal.caution.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;
    let acc_br = rt
        .CreateSolidColorBrush(&pal.accent.mul_alpha(alpha).d2d(), None)
        .map_err(|e| format!("br: {e}"))?;

    let inner_x = layout.expanded_rect.x + OUTER_PAD;

    draw_text(
        rt,
        "Providers",
        &st.ui_section,
        RectF::new(inner_x + 4.0, si.providers_heading_y + dy, 90.0, 20.0),
        &prim_br,
    );
    draw_text(
        rt,
        "Track and pin to notch",
        &st.ui_small,
        RectF::new(inner_x + 74.0, si.providers_heading_y + dy, 200.0, 20.0),
        &mut_br,
    );

    let pbox = RectF::new(
        si.providers_box_rect.x,
        si.providers_box_rect.y + dy,
        si.providers_box_rect.w,
        si.providers_box_rect.h,
    );
    draw_glass_card(rt, pbox, 16.0, pal, alpha)?;

    let th_y = si.providers_table_header_y + dy;
    draw_text(
        rt,
        "Provider",
        &st.ui_small,
        RectF::new(inner_x + 12.0, th_y, 120.0, 28.0),
        &mut_br,
    );
    draw_text(
        rt,
        "Track",
        &st.ui_small_center,
        RectF::new(inner_x + 236.0, th_y, 50.0, 28.0),
        &mut_br,
    );
    draw_text(
        rt,
        "Notch",
        &st.ui_small_center,
        RectF::new(inner_x + 310.0, th_y, 50.0, 28.0),
        &mut_br,
    );
    rt.DrawLine(
        Vector2 {
            X: pbox.x,
            Y: th_y + 28.0,
        },
        Vector2 {
            X: pbox.right(),
            Y: th_y + 28.0,
        },
        &hair_br,
        0.75,
        None,
    );

    let row_count = layout.settings_rows.len();
    for (idx, row) in layout.settings_rows.iter().enumerate() {
        let pref = input.cfg.provider_pref(row.provider);
        let ry = row.rect.y + dy;
        let row_bot = ry + row.rect.h;
        if row_bot >= layout.content_clip_rect.y - 4.0
            && ry <= layout.content_clip_rect.bottom() + 4.0
        {
            let snap = input.snapshots.iter().find(|s| s.provider == row.provider);
            let acc = snap.and_then(|s| s.active_account());

            let logo_col = if pref.enabled {
                pal.text_primary
            } else {
                pal.text_muted
            };
            let tone = if pref.enabled {
                LogoTone::Primary
            } else {
                LogoTone::Muted
            };
            logo_cache.draw_provider_logo(
                rt,
                atlas,
                row.provider,
                pal.is_dark,
                tone,
                logo_col,
                inner_x + 22.0,
                ry + 21.0,
                19.0,
                alpha,
            )?;

            draw_text(
                rt,
                row.provider.display_name(),
                &st.ui_body_med,
                RectF::new(inner_x + 40.0, ry + 5.0, 185.0, 18.0),
                if pref.enabled { &prim_br } else { &sec_br },
            );

            let (status_txt, status_col, status_icon) = if !pref.enabled {
                ("Off", &mut_br, None)
            } else {
                match acc.map(|a| &a.freshness) {
                    Some(FreshnessState::Current) => {
                        ("Connected", &succ_br, Some(IconKind::CheckCircle))
                    }
                    Some(FreshnessState::Stale { .. }) => {
                        ("Stale · cached", &cau_br, Some(IconKind::Warning))
                    }
                    Some(FreshnessState::RateLimited { .. }) => {
                        ("Rate limited", &cau_br, Some(IconKind::Hourglass))
                    }
                    Some(FreshnessState::AuthRequired { .. }) => {
                        ("Auth needed", &cau_br, Some(IconKind::Warning))
                    }
                    Some(FreshnessState::Unavailable { .. }) => {
                        ("Unavailable", &cau_br, Some(IconKind::Warning))
                    }
                    Some(FreshnessState::NotConfigured { .. }) => {
                        if row.provider == ProviderId::Antigravity {
                            ("Sign in below", &sec_br, Some(IconKind::Clock))
                        } else {
                            ("Auto-detect / CLI", &sec_br, Some(IconKind::Clock))
                        }
                    }
                    None => ("Pending refresh", &sec_br, Some(IconKind::Clock)),
                }
            };

            let mut st_x = inner_x + 40.0;
            if let Some(ico) = status_icon {
                let ibr: ID2D1Brush = (*status_col).clone().into();
                draw_icon(d2d, rt, &ibr, stroke, ico, st_x + 5.0, ry + 30.0, 9.5);
                st_x += 13.0;
            }
            draw_text(
                rt,
                status_txt,
                &st.ui_small,
                RectF::new(st_x, ry + 22.5, 175.0, 15.0),
                status_col,
            );

            let tr = RectF::new(
                row.track_switch_rect.x,
                row.track_switch_rect.y + dy,
                row.track_switch_rect.w,
                row.track_switch_rect.h,
            );
            draw_macos_switch(rt, tr, pref.enabled, false, pal, alpha)?;

            let nr = RectF::new(
                row.notch_switch_rect.x,
                row.notch_switch_rect.y + dy,
                row.notch_switch_rect.w,
                row.notch_switch_rect.h,
            );
            let notch_disabled = !pref.enabled;
            draw_macos_switch(
                rt,
                nr,
                pref.enabled && pref.show_in_notch,
                notch_disabled,
                pal,
                alpha,
            )?;

            for (kind, cr, label) in &row.window_checks {
                let adj = RectF::new(cr.x, cr.y + dy, cr.w, cr.h);
                let checked = pref.pinned_windows.contains(kind);
                draw_macos_checkbox(
                    d2d,
                    rt,
                    stroke,
                    RectF::new(adj.x, adj.y + 2.0, 14.0, 14.0),
                    checked,
                    !pref.show_in_notch,
                    pal,
                    alpha,
                )?;
                draw_text(
                    rt,
                    label,
                    &st.ui_small,
                    RectF::new(adj.x + 19.0, adj.y, adj.w - 19.0, adj.h),
                    if checked { &prim_br } else { &sec_br },
                );
            }
        }

        if idx + 1 < row_count {
            let line_y = ry + row.rect.h;
            rt.DrawLine(
                Vector2 {
                    X: inner_x + 40.0,
                    Y: line_y,
                },
                Vector2 {
                    X: pbox.right(),
                    Y: line_y,
                },
                &hair_br,
                0.75,
                None,
            );
        }
    }

    draw_text(
        rt,
        "Accounts",
        &st.ui_section,
        RectF::new(inner_x + 4.0, si.accounts_heading_y + dy, 140.0, 20.0),
        &prim_br,
    );
    let abox = RectF::new(
        si.accounts_box_rect.x,
        si.accounts_box_rect.y + dy,
        si.accounts_box_rect.w,
        si.accounts_box_rect.h,
    );
    draw_glass_card(rt, abox, 16.0, pal, alpha)?;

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
        if let Some(acc) = accs.get(*idx) {
            let title = if let Some(plan) = &acc.plan_name {
                format!("{} · {}", acc.account_label, plan)
            } else {
                acc.account_label.clone()
            };
            draw_text(
                rt,
                &title,
                &st.ui_body,
                RectF::new(rr.x + 14.0, rr.y, rr.w - 92.0, rr.h),
                &prim_br,
            );
        }
        let adj_rm = RectF::new(rm_r.x, rm_r.y + dy, rm_r.w, rm_r.h);
        draw_glass_surface(
            rt,
            adj_rm,
            12.0,
            pal.capsule_fill,
            pal.card_bottom,
            pal.card_rim_top,
            pal.card_rim_mid,
            pal.card_rim_bottom,
            alpha,
        )?;
        draw_text(rt, "Remove", &st.ui_small_center, adj_rm, &sec_br);

        rt.DrawLine(
            Vector2 {
                X: rr.x + 14.0,
                Y: rr.bottom(),
            },
            Vector2 {
                X: rr.right(),
                Y: rr.bottom(),
            },
            &hair_br,
            0.75,
            None,
        );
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
    draw_text(
        rt,
        add_lbl,
        &st.ui_body_med,
        RectF::new(add_r.x + 14.0, add_r.y, add_r.w - 28.0, add_r.h),
        &acc_br,
    );

    draw_text(
        rt,
        "General",
        &st.ui_section,
        RectF::new(inner_x + 4.0, si.general_heading_y + dy, 140.0, 20.0),
        &prim_br,
    );
    let gbox = RectF::new(
        si.general_box_rect.x,
        si.general_box_rect.y + dy,
        si.general_box_rect.w,
        si.general_box_rect.h,
    );
    draw_glass_card(rt, gbox, 16.0, pal, alpha)?;

    let mut gy = gbox.y;
    draw_text(
        rt,
        "Numbers",
        &st.ui_body,
        RectF::new(inner_x + 14.0, gy, 120.0, 38.0),
        &prim_br,
    );
    let n_idx = if input.cfg.number_mode == NumberMode::Used {
        1
    } else {
        0
    };
    let n_seg = RectF::new(
        si.numbers_seg_rect.x,
        si.numbers_seg_rect.y + dy,
        si.numbers_seg_rect.w,
        si.numbers_seg_rect.h,
    );
    draw_segmented_control(
        rt,
        st,
        n_seg,
        &["Left", "Used"],
        n_idx as f32,
        n_idx,
        true,
        pal,
        alpha,
    )?;
    gy += 38.0;
    rt.DrawLine(
        Vector2 {
            X: inner_x + 14.0,
            Y: gy,
        },
        Vector2 {
            X: gbox.right(),
            Y: gy,
        },
        &hair_br,
        0.75,
        None,
    );

    draw_text(
        rt,
        "Position",
        &st.ui_body,
        RectF::new(inner_x + 14.0, gy, 100.0, 38.0),
        &prim_br,
    );
    let pl_idx = NotchPlacement::ALL
        .iter()
        .position(|p| *p == input.cfg.placement)
        .unwrap_or(0);
    let p_seg = RectF::new(
        si.placement_seg_rect.x,
        si.placement_seg_rect.y + dy,
        si.placement_seg_rect.w,
        si.placement_seg_rect.h,
    );
    draw_segmented_control(
        rt,
        st,
        p_seg,
        &["Notch", "Below", "Right", "Left"],
        pl_idx as f32,
        pl_idx,
        false,
        pal,
        alpha,
    )?;
    gy += 38.0;
    rt.DrawLine(
        Vector2 {
            X: inner_x + 14.0,
            Y: gy,
        },
        Vector2 {
            X: gbox.right(),
            Y: gy,
        },
        &hair_br,
        0.75,
        None,
    );

    draw_text(
        rt,
        "Refresh",
        &st.ui_body,
        RectF::new(inner_x + 14.0, gy, 120.0, 38.0),
        &prim_br,
    );
    let rb = RectF::new(
        si.refresh_btn_rect.x,
        si.refresh_btn_rect.y + dy,
        si.refresh_btn_rect.w,
        si.refresh_btn_rect.h,
    );
    draw_glass_surface(
        rt,
        rb,
        12.0,
        pal.capsule_fill,
        pal.card_bottom,
        pal.card_rim_top,
        pal.card_rim_mid,
        pal.card_rim_bottom,
        alpha,
    )?;
    let ref_lbl = if input.cfg.refresh_minutes == 1 {
        "Every minute".to_string()
    } else {
        format!("Every {} minutes", input.cfg.refresh_minutes)
    };
    draw_text(
        rt,
        &ref_lbl,
        &st.ui_small_center,
        RectF::new(rb.x + 6.0, rb.y, rb.w - 22.0, rb.h),
        &prim_br,
    );
    let base_s: ID2D1Brush = sec_br.clone().into();
    draw_icon(
        d2d,
        rt,
        &base_s,
        stroke,
        IconKind::ChevronUpDown,
        rb.right() - 12.0,
        rb.y + rb.h * 0.5,
        10.5,
    );
    gy += 38.0;
    rt.DrawLine(
        Vector2 {
            X: inner_x + 14.0,
            Y: gy,
        },
        Vector2 {
            X: gbox.right(),
            Y: gy,
        },
        &hair_br,
        0.75,
        None,
    );

    draw_text(
        rt,
        "Appearance",
        &st.ui_body,
        RectF::new(inner_x + 14.0, gy, 120.0, 38.0),
        &prim_br,
    );
    let tm_idx = match input.cfg.theme {
        ThemeMode::System => 0,
        ThemeMode::Dark => 1,
        ThemeMode::Light => 2,
    };
    let t_seg = RectF::new(
        si.theme_seg_rect.x,
        si.theme_seg_rect.y + dy,
        si.theme_seg_rect.w,
        si.theme_seg_rect.h,
    );
    draw_segmented_control(
        rt,
        st,
        t_seg,
        &["Auto", "Dark", "Light"],
        tm_idx as f32,
        tm_idx,
        false,
        pal,
        alpha,
    )?;
    gy += 38.0;
    rt.DrawLine(
        Vector2 {
            X: inner_x + 14.0,
            Y: gy,
        },
        Vector2 {
            X: gbox.right(),
            Y: gy,
        },
        &hair_br,
        0.75,
        None,
    );

    let toggle_rows = [
        (
            "Expand on hover",
            input.cfg.hover_to_expand,
            si.hover_switch_rect,
        ),
        (
            "Hide in fullscreen",
            input.cfg.hide_in_fullscreen,
            si.fullscreen_switch_rect,
        ),
        (
            "Launch at login",
            input.cfg.launch_at_login,
            si.login_switch_rect,
        ),
    ];
    for (ti, (lbl, on, sw_r)) in toggle_rows.iter().enumerate() {
        draw_text(
            rt,
            lbl,
            &st.ui_body,
            RectF::new(inner_x + 14.0, gy, 240.0, 36.0),
            &prim_br,
        );
        draw_macos_switch(
            rt,
            RectF::new(sw_r.x, sw_r.y + dy, sw_r.w, sw_r.h),
            *on,
            false,
            pal,
            alpha,
        )?;
        gy += 36.0;
        if ti + 1 < toggle_rows.len() {
            rt.DrawLine(
                Vector2 {
                    X: inner_x + 14.0,
                    Y: gy,
                },
                Vector2 {
                    X: gbox.right(),
                    Y: gy,
                },
                &hair_br,
                0.75,
                None,
            );
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_idle_surface_shrinks_and_grows_smoothly() {
        let mut engine = D2dEngine::new().unwrap();
        let cfg = AppConfig::default();
        let now = Utc::now();
        let area = DesktopWorkArea::default();

        let (cw, ch, crop_px, _, _, _) = engine
            .render_to_bgra_with_mode(
                &RenderInput {
                    cfg: &cfg,
                    snapshots: &[],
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
                true,
            )
            .unwrap();
        assert!(cw <= 340, "expected collapsed width <= 340px, got {cw}");
        assert!(ch <= 36, "expected collapsed height <= 36px, got {ch}");
        assert!(crop_px > 0);

        let (ew, eh, ecrop, _, _, _) = engine
            .render_to_bgra_with_mode(
                &RenderInput {
                    cfg: &cfg,
                    snapshots: &[],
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
                true,
            )
            .unwrap();
        assert_eq!(ecrop, 0);
        assert!(ew > cw);
        assert!(eh > 300);
    }
}
