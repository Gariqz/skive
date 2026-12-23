use crate::installer::{middle_elide_path, ExistingInstall, InstallOptions, InstallReceipt};
use skive_core::config::ThemeMode;
use skive_core::model::ProviderId;
use skive_core::ui::layout::RectF;
use skive_core::ui::theme::{ColorRgba, ThemePalette};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Brush, ID2D1Factory, ID2D1LinearGradientBrush,
    ID2D1RadialGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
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
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA, IWICBitmap,
    IWICBitmapEncoder, IWICBitmapFrameEncode, IWICImagingFactory, WICBitmapCacheOnDemand,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapLockRead,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad, WICRect,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IStream, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows_numerics::{Matrix3x2, Vector2};

pub const SHELL_W: f32 = 560.0;
pub const SHELL_H: f32 = 420.0;
pub const LIVE_PAD: f32 = 16.0;
pub const PROOF_PAD: f32 = 28.0;
pub const HEADER_H: f32 = 52.0;
const OUTER_PAD: f32 = 24.0;
pub const SHELL_RADIUS: f32 = 20.0;
const SKIVE_ICON_SIZE: u32 = 128;

const SKIVE_ICON_128_PNG: &[u8] = include_bytes!("../../../assets/brand/skive-icon-128.png");
const SKIVE_MARK_64_PNG: &[u8] = include_bytes!("../../../assets/brand/skive-mark-64.png");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallerScreen {
    Welcome,
    Installing,
    Complete,
    UninstallConfirm,
    Uninstalling,
    UninstallComplete,
    Error {
        from_uninstall: bool,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallerAction {
    Minimize,
    Close,
    ToggleShortcut,
    ToggleAutostart,
    TogglePath,
    ToggleLaunchAfter,
    Install,
    GoUninstall,
    LaunchSkive,
    Done,
    ToggleRemoveUserData,
    ConfirmUninstall,
    CancelUninstall,
    BackFromError,
}

#[derive(Debug, Clone)]
pub struct InstallerHit {
    pub rect: RectF,
    pub action: InstallerAction,
}

#[derive(Debug, Clone)]
pub struct InstallerViewState {
    pub screen: InstallerScreen,
    pub options: InstallOptions,
    pub existing: Option<ExistingInstall>,
    pub scanning: bool,
    pub detected_providers: Vec<ProviderId>,
    pub step_index: usize,
    pub progress: f32,
    pub status_message: String,
    pub receipt: Option<InstallReceipt>,
    pub theme: ThemeMode,
    pub system_dark: bool,
    pub hover: Option<InstallerAction>,
    pub pressed: Option<InstallerAction>,
}

impl InstallerViewState {
    pub fn new(start_uninstall: bool, options: InstallOptions, existing: Option<ExistingInstall>, system_dark: bool) -> Self {
        let screen = if start_uninstall {
            InstallerScreen::UninstallConfirm
        } else {
            InstallerScreen::Welcome
        };
        Self {
            screen,
            options,
            existing,
            scanning: !start_uninstall,
            detected_providers: Vec::new(),
            step_index: 0,
            progress: 0.0,
            status_message: String::new(),
            receipt: None,
            theme: ThemeMode::System,
            system_dark,
            hover: None,
            pressed: None,
        }
    }
}

pub struct InstallerFrameLayout {
    pub host_w: f32,
    pub host_h: f32,
    pub shell_rect: RectF,
    pub hits: Vec<InstallerHit>,
}

trait ColorExt {
    fn d2d(self) -> D2D1_COLOR_F;
}

impl ColorExt for ColorRgba {
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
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

struct TextStyles {
    ui_header: IDWriteTextFormat,
    ui_title: IDWriteTextFormat,
    ui_sub: IDWriteTextFormat,
    ui_card_title: IDWriteTextFormat,
    ui_body: IDWriteTextFormat,
    ui_body_med: IDWriteTextFormat,
    ui_small: IDWriteTextFormat,
    ui_small_med: IDWriteTextFormat,
    ui_small_center: IDWriteTextFormat,
    ui_small_right: IDWriteTextFormat,
    ui_btn: IDWriteTextFormat,
    ui_pct: IDWriteTextFormat,
    ui_wrap: IDWriteTextFormat,
}

pub struct D2dInstallerRenderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    stroke_round: ID2D1StrokeStyle,
    tab_typo: IDWriteTypography,
    styles: TextStyles,
    skive_icon_pbgra: Vec<u8>,
    skive_mark_alpha: Vec<u8>,
    cached_icon: Option<ID2D1Bitmap>,
    cached_mark: Option<(bool, ID2D1Bitmap)>,
    bitmap: Option<(u32, u32, IWICBitmap, ID2D1RenderTarget)>,
}

impl D2dInstallerRenderer {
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
            let skive_icon_pbgra = decode_png_pbgra(&wic, SKIVE_ICON_128_PNG, SKIVE_ICON_SIZE)?;
            let mark_pbgra = decode_png_pbgra(&wic, SKIVE_MARK_64_PNG, 64)?;
            let skive_mark_alpha = mark_pbgra.chunks_exact(4).map(|px| px[3]).collect();

            Ok(Self {
                d2d,
                dwrite,
                wic,
                stroke_round,
                tab_typo,
                styles,
                skive_icon_pbgra,
                skive_mark_alpha,
                cached_icon: None,
                cached_mark: None,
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
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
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
            self.cached_icon = None;
            self.cached_mark = None;
            self.bitmap = Some((w_px, h_px, bmp.clone(), rt.clone()));
            Ok((bmp, rt))
        }
    }

    pub fn render_to_bgra(
        &mut self,
        state: &InstallerViewState,
        dpi: u32,
    ) -> Result<(u32, u32, InstallerFrameLayout, Vec<u8>), String> {
        let host_w = SHELL_W + LIVE_PAD * 2.0;
        let host_h = SHELL_H + LIVE_PAD * 2.0;
        let shell_rect = RectF::new(LIVE_PAD, LIVE_PAD, SHELL_W, SHELL_H);
        let scale = dpi as f32 / 96.0;
        let w_px = (host_w * scale).ceil().max(1.0) as u32;
        let h_px = (host_h * scale).ceil().max(1.0) as u32;

        let (bmp, rt) = self.ensure_target(w_px, h_px, dpi)?;
        let pal = ThemePalette::resolve(state.theme, state.system_dark);
        let mut hits = Vec::new();

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            self.draw_installer_shell(&rt, pal, state, shell_rect, &mut hits)?;

            rt.EndDraw(None, None)
                .map_err(|e| format!("Installer EndDraw: {e}"))?;

            let pixels = extract_locked_pbgra(&bmp, w_px, h_px)?;
            let layout = InstallerFrameLayout {
                host_w,
                host_h,
                shell_rect,
                hits,
            };
            Ok((w_px, h_px, layout, pixels))
        }
    }

    pub fn render_to_png(
        &mut self,
        path: &Path,
        state: &InstallerViewState,
        dpi: u32,
    ) -> Result<(u32, u32), String> {
        let host_w = SHELL_W + PROOF_PAD * 2.0;
        let host_h = SHELL_H + PROOF_PAD * 2.0;
        let shell_rect = RectF::new(PROOF_PAD, PROOF_PAD, SHELL_W, SHELL_H);
        let scale = dpi as f32 / 96.0;
        let w_px = (host_w * scale).ceil().max(1.0) as u32;
        let h_px = (host_h * scale).ceil().max(1.0) as u32;

        let (bmp, rt) = self.ensure_target(w_px, h_px, dpi)?;
        let pal = ThemePalette::resolve(state.theme, state.system_dark);
        let mut hits = Vec::new();

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            let bg_clear = if pal.is_dark {
                ColorRgba::from_hex(0x0D131D, 1.0)
            } else {
                ColorRgba::from_hex(0xDCE6F2, 1.0)
            };
            rt.Clear(Some(&bg_clear.d2d()));
            draw_proof_backdrop(&rt, pal, host_w, host_h)?;
            self.draw_installer_shell(&rt, pal, state, shell_rect, &mut hits)?;
            rt.EndDraw(None, None)
                .map_err(|e| format!("Installer PNG EndDraw: {e}"))?;
            save_wic_bitmap_png(&self.wic, &bmp, path, w_px, h_px)?;
            Ok((w_px, h_px))
        }
    }

    unsafe fn draw_skive_icon(
        &mut self,
        rt: &ID2D1RenderTarget,
        cx: f32,
        cy: f32,
        size: f32,
    ) -> Result<(), String> {
        let bmp = if let Some(existing) = &self.cached_icon {
            existing.clone()
        } else {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let created = rt
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: SKIVE_ICON_SIZE,
                        height: SKIVE_ICON_SIZE,
                    },
                    Some(self.skive_icon_pbgra.as_ptr() as *const _),
                    SKIVE_ICON_SIZE * 4,
                    &props,
                )
                .map_err(|e| format!("CreateBitmap(skive-icon): {e}"))?;
            self.cached_icon = Some(created.clone());
            created
        };
        let half = size * 0.5;
        let dest = D2D_RECT_F {
            left: cx - half,
            top: cy - half,
            right: cx + half,
            bottom: cy + half,
        };
        rt.DrawBitmap(
            &bmp,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        Ok(())
    }

    unsafe fn draw_skive_mark(
        &mut self,
        rt: &ID2D1RenderTarget,
        is_dark: bool,
        color: ColorRgba,
        cx: f32,
        cy: f32,
        size: f32,
    ) -> Result<(), String> {
        let bmp = match &self.cached_mark {
            Some((cached_dark, b)) if *cached_dark == is_dark => b.clone(),
            _ => {
                let mut pbgra = vec![0u8; 64 * 64 * 4];
                for (idx, &mask_a) in self.skive_mark_alpha.iter().enumerate() {
                    let a_f = (mask_a as f32 / 255.0) * color.a.clamp(0.0, 1.0);
                    let off = idx * 4;
                    pbgra[off] = (color.b * a_f * 255.0).round().clamp(0.0, 255.0) as u8;
                    pbgra[off + 1] = (color.g * a_f * 255.0).round().clamp(0.0, 255.0) as u8;
                    pbgra[off + 2] = (color.r * a_f * 255.0).round().clamp(0.0, 255.0) as u8;
                    pbgra[off + 3] = (a_f * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let created = rt
                    .CreateBitmap(
                        D2D_SIZE_U {
                            width: 64,
                            height: 64,
                        },
                        Some(pbgra.as_ptr() as *const _),
                        64 * 4,
                        &props,
                    )
                    .map_err(|e| format!("CreateBitmap(skive-mark): {e}"))?;
                self.cached_mark = Some((is_dark, created.clone()));
                created
            }
        };
        let half = size * 0.5;
        let dest = D2D_RECT_F {
            left: cx - half,
            top: cy - half,
            right: cx + half,
            bottom: cy + half,
        };
        rt.DrawBitmap(
            &bmp,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        Ok(())
    }

    unsafe fn draw_installer_shell(
        &mut self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        shell: RectF,
        hits: &mut Vec<InstallerHit>,
    ) -> Result<(), String> {
        for (pad_x, dy_s, sa) in [(4.0f32, 8.0f32, 0.13f32), (1.5f32, 3.0f32, 0.17f32)] {
            let s_br = rt
                .CreateSolidColorBrush(&ColorRgba::from_hex(0x000000, sa).d2d(), None)
                .map_err(|e| format!("shadow br: {e}"))?;
            let sr = RectF::new(
                shell.x - pad_x,
                shell.y + dy_s,
                shell.w + pad_x * 2.0,
                shell.h + 2.0,
            );
            rt.FillRoundedRectangle(&d2d_rrect(sr, SHELL_RADIUS + 2.0), &s_br);
        }

        draw_glass_surface(
            rt,
            shell,
            SHELL_RADIUS,
            pal.shell_top,
            pal.shell_bottom,
            pal.shell_rim_top,
            pal.shell_rim_mid,
            pal.shell_rim_bottom,
        )?;

        let bevel_br = rt
            .CreateSolidColorBrush(&pal.shell_rim_top.mul_alpha(0.55).d2d(), None)
            .map_err(|e| format!("bevel br: {e}"))?;
        rt.DrawLine(
            Vector2 {
                X: shell.x + SHELL_RADIUS,
                Y: shell.y + 1.0,
            },
            Vector2 {
                X: shell.right() - SHELL_RADIUS,
                Y: shell.y + 1.0,
            },
            &bevel_br,
            1.0,
            None,
        );

        let sec_br = rt
            .CreateSolidColorBrush(&pal.text_secondary.d2d(), None)
            .map_err(|e| format!("sec br: {e}"))?;
        let mut_br = rt
            .CreateSolidColorBrush(&pal.text_muted.d2d(), None)
            .map_err(|e| format!("mut br: {e}"))?;

        self.draw_skive_mark(
            rt,
            pal.is_dark,
            pal.healthy,
            shell.x + OUTER_PAD + 7.0,
            shell.y + HEADER_H * 0.5,
            14.0,
        )?;
        draw_text(
            rt,
            "Skive Setup",
            &self.styles.ui_header,
            RectF::new(shell.x + OUTER_PAD + 22.0, shell.y + 12.0, 92.0, 28.0),
            &sec_br,
        );
        draw_text_tnum(
            &self.dwrite,
            rt,
            env!("CARGO_PKG_VERSION"),
            &self.styles.ui_small_med,
            &self.tab_typo,
            RectF::new(shell.x + OUTER_PAD + 94.0, shell.y + 18.0, 56.0, 20.0),
            &mut_br,
        );

        let close_r = RectF::new(shell.right() - 16.0 - 28.0, shell.y + 12.0, 28.0, 28.0);
        let min_r = RectF::new(close_r.x - 8.0 - 28.0, shell.y + 12.0, 28.0, 28.0);

        self.draw_window_button(rt, pal, state, min_r, InstallerAction::Minimize, false)?;
        self.draw_window_button(rt, pal, state, close_r, InstallerAction::Close, true)?;
        hits.push(InstallerHit {
            rect: min_r,
            action: InstallerAction::Minimize,
        });
        hits.push(InstallerHit {
            rect: close_r,
            action: InstallerAction::Close,
        });

        match &state.screen {
            InstallerScreen::Welcome => {
                self.draw_welcome_body(rt, pal, state, shell, hits)?;
            }
            InstallerScreen::Installing => {
                self.draw_progress_body(rt, pal, state, shell, false)?;
            }
            InstallerScreen::Complete => {
                self.draw_complete_body(rt, pal, state, shell, hits)?;
            }
            InstallerScreen::UninstallConfirm => {
                self.draw_uninstall_confirm_body(rt, pal, state, shell, hits)?;
            }
            InstallerScreen::Uninstalling => {
                self.draw_progress_body(rt, pal, state, shell, true)?;
            }
            InstallerScreen::UninstallComplete => {
                self.draw_uninstall_complete_body(rt, pal, state, shell, hits)?;
            }
            InstallerScreen::Error {
                from_uninstall,
                message,
            } => {
                self.draw_error_body(rt, pal, state, shell, *from_uninstall, message, hits)?;
            }
        }

        Ok(())
    }

    unsafe fn draw_window_button(
        &self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        rect: RectF,
        action: InstallerAction,
        is_close: bool,
    ) -> Result<(), String> {
        let is_pressed = state.pressed == Some(action);
        let is_hover = state.hover == Some(action);
        let bg = if is_pressed {
            pal.control_pressed
        } else if is_hover {
            pal.control_hover
        } else {
            pal.control_bg
        };
        let bg_br = rt
            .CreateSolidColorBrush(&bg.d2d(), None)
            .map_err(|e| format!("wbtn bg: {e}"))?;
        let rim_br = rt
            .CreateSolidColorBrush(&pal.hairline.d2d(), None)
            .map_err(|e| format!("wbtn rim: {e}"))?;
        rt.FillRoundedRectangle(&d2d_rrect(rect, 14.0), &bg_br);
        rt.DrawRoundedRectangle(&d2d_rrect(rect, 14.0), &rim_br, 0.75, None);

        let fg_col = if is_hover {
            pal.text_primary
        } else {
            pal.text_secondary
        };
        let fg_br = rt
            .CreateSolidColorBrush(&fg_col.d2d(), None)
            .map_err(|e| format!("wbtn fg: {e}"))?;
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        if is_close {
            let r = 4.0;
            rt.DrawLine(
                Vector2 { X: cx - r, Y: cy - r },
                Vector2 { X: cx + r, Y: cy + r },
                &fg_br,
                1.5,
                Some(&self.stroke_round),
            );
            rt.DrawLine(
                Vector2 { X: cx + r, Y: cy - r },
                Vector2 { X: cx - r, Y: cy + r },
                &fg_br,
                1.5,
                Some(&self.stroke_round),
            );
        } else {
            rt.DrawLine(
                Vector2 { X: cx - 4.5, Y: cy + 0.5 },
                Vector2 { X: cx + 4.5, Y: cy + 0.5 },
                &fg_br,
                1.5,
                Some(&self.stroke_round),
            );
        }
        Ok(())
    }

    unsafe fn draw_welcome_body(
        &mut self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        shell: RectF,
        hits: &mut Vec<InstallerHit>,
    ) -> Result<(), String> {
        let inner_x = shell.x + OUTER_PAD;
        let inner_w = SHELL_W - OUTER_PAD * 2.0;

        let prim_br = rt
            .CreateSolidColorBrush(&pal.text_primary.d2d(), None)
            .map_err(|e| format!("prim: {e}"))?;
        let sec_br = rt
            .CreateSolidColorBrush(&pal.text_secondary.d2d(), None)
            .map_err(|e| format!("sec: {e}"))?;
        let mut_br = rt
            .CreateSolidColorBrush(&pal.text_muted.d2d(), None)
            .map_err(|e| format!("mut: {e}"))?;
        let hair_br = rt
            .CreateSolidColorBrush(&pal.hairline.d2d(), None)
            .map_err(|e| format!("hair: {e}"))?;

        self.draw_skive_icon(rt, inner_x + 26.0, shell.y + 82.0, 52.0)?;

        let title = match &state.existing {
            Some(ex) if ex.is_legacy_brim => format!("Upgrade to Skive {}", env!("CARGO_PKG_VERSION")),
            Some(_) => format!("Update Skive {}", env!("CARGO_PKG_VERSION")),
            None => format!("Install Skive {}", env!("CARGO_PKG_VERSION")),
        };
        draw_text_tnum(
            &self.dwrite,
            rt,
            &title,
            &self.styles.ui_title,
            &self.tab_typo,
            RectF::new(inner_x + 68.0, shell.y + 56.0, inner_w - 68.0, 28.0),
            &prim_br,
        );
        draw_text(
            rt,
            "Top-bar AI quota monitor for Windows",
            &self.styles.ui_sub,
            RectF::new(inner_x + 68.0, shell.y + 86.0, inner_w - 68.0, 20.0),
            &sec_br,
        );

        let scan_r = RectF::new(inner_x, shell.y + 120.0, inner_w, 32.0);
        draw_glass_surface(
            rt,
            scan_r,
            10.0,
            pal.capsule_fill,
            pal.card_bottom,
            pal.card_rim_top,
            pal.card_rim_mid,
            pal.card_rim_bottom,
        )?;
        let (dot_col, count_label, detail_label) = format_provider_scan(state);
        let dot_br = rt
            .CreateSolidColorBrush(&dot_color_for(pal, dot_col).d2d(), None)
            .map_err(|e| format!("dot br: {e}"))?;
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: scan_r.x + 16.0,
                    Y: scan_r.y + scan_r.h * 0.5,
                },
                radiusX: 3.5,
                radiusY: 3.5,
            },
            &dot_br,
        );
        draw_text_tnum(
            &self.dwrite,
            rt,
            &count_label,
            &self.styles.ui_small_med,
            &self.tab_typo,
            RectF::new(scan_r.x + 28.0, scan_r.y + 6.0, 128.0, 20.0),
            &prim_br,
        );
        if !detail_label.is_empty() {
            draw_text(
                rt,
                &detail_label,
                &self.styles.ui_small_right,
                RectF::new(scan_r.x + 150.0, scan_r.y, scan_r.w - 164.0, scan_r.h),
                &sec_br,
            );
        }

        let card_r = RectF::new(inner_x, shell.y + 164.0, inner_w, 152.0);
        draw_glass_card(rt, card_r, 14.0, pal)?;

        let rows = [
            (
                "Start Menu shortcut",
                state.options.create_shortcut,
                InstallerAction::ToggleShortcut,
            ),
            (
                "Launch at sign-in",
                state.options.launch_at_login,
                InstallerAction::ToggleAutostart,
            ),
            (
                "Add skive-cli to PATH",
                state.options.add_to_path,
                InstallerAction::TogglePath,
            ),
            (
                "Open Skive when finished",
                state.options.launch_after,
                InstallerAction::ToggleLaunchAfter,
            ),
        ];

        for (idx, (label, on, action)) in rows.iter().enumerate() {
            let ry = card_r.y + (idx as f32) * 38.0;
            let row_r = RectF::new(card_r.x, ry, card_r.w, 38.0);
            if state.hover == Some(*action) || state.pressed == Some(*action) {
                let hl_col = if state.pressed == Some(*action) {
                    pal.control_hover
                } else {
                    pal.control_bg
                };
                let hl_br = rt
                    .CreateSolidColorBrush(&hl_col.mul_alpha(0.65).d2d(), None)
                    .map_err(|e| format!("row hl: {e}"))?;
                let hl_r = RectF::new(row_r.x + 4.0, row_r.y + 3.0, row_r.w - 8.0, row_r.h - 6.0);
                rt.FillRoundedRectangle(&d2d_rrect(hl_r, 8.0), &hl_br);
            }

            draw_text(
                rt,
                label,
                &self.styles.ui_body,
                RectF::new(row_r.x + 16.0, row_r.y, row_r.w - 76.0, row_r.h),
                &prim_br,
            );
            let sw_r = RectF::new(row_r.right() - 16.0 - 36.0, row_r.y + 9.0, 36.0, 20.0);
            draw_macos_switch(rt, sw_r, *on, pal)?;
            hits.push(InstallerHit {
                rect: row_r,
                action: *action,
            });

            if idx + 1 < rows.len() {
                let ly = row_r.bottom();
                rt.DrawLine(
                    Vector2 {
                        X: card_r.x + 16.0,
                        Y: ly,
                    },
                    Vector2 {
                        X: card_r.right() - 16.0,
                        Y: ly,
                    },
                    &hair_br,
                    0.75,
                    None,
                );
            }
        }

        let path_y = shell.y + 324.0;
        draw_text(
            rt,
            "Location",
            &self.styles.ui_small,
            RectF::new(inner_x, path_y, 60.0, 22.0),
            &mut_br,
        );
        let elided_path = middle_elide_path(&state.options.install_dir, 58);
        draw_text(
            rt,
            &elided_path,
            &self.styles.ui_small_right,
            RectF::new(inner_x + 64.0, path_y, inner_w - 64.0, 22.0),
            &sec_br,
        );

        let footer_y = shell.y + 360.0;
        if state.existing.as_ref().is_some_and(|e| !e.is_legacy_brim) {
            let un_r = RectF::new(inner_x, footer_y, 96.0, 36.0);
            self.draw_secondary_button(
                rt,
                pal,
                state,
                un_r,
                "Uninstall",
                InstallerAction::GoUninstall,
            )?;
            hits.push(InstallerHit {
                rect: un_r,
                action: InstallerAction::GoUninstall,
            });
        }

        let cta_lbl = match &state.existing {
            Some(ex) if ex.is_legacy_brim => "Upgrade Skive",
            Some(_) => "Update Skive",
            None => "Install Skive",
        };
        let cta_r = RectF::new(shell.right() - OUTER_PAD - 136.0, footer_y, 136.0, 36.0);
        self.draw_primary_button(
            rt,
            pal,
            state,
            cta_r,
            cta_lbl,
            pal.primary_btn_bg,
            InstallerAction::Install,
        )?;
        hits.push(InstallerHit {
            rect: cta_r,
            action: InstallerAction::Install,
        });

        Ok(())
    }

    unsafe fn draw_progress_body(
        &mut self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        shell: RectF,
        is_uninstall: bool,
    ) -> Result<(), String> {
        let inner_x = shell.x + OUTER_PAD;
        let inner_w = SHELL_W - OUTER_PAD * 2.0;

        let prim_br = rt
            .CreateSolidColorBrush(&pal.text_primary.d2d(), None)
            .map_err(|e| format!("prim: {e}"))?;
        let sec_br = rt
            .CreateSolidColorBrush(&pal.text_secondary.d2d(), None)
            .map_err(|e| format!("sec: {e}"))?;
        let mut_br = rt
            .CreateSolidColorBrush(&pal.text_muted.d2d(), None)
            .map_err(|e| format!("mut: {e}"))?;
        let hair_br = rt
            .CreateSolidColorBrush(&pal.hairline.d2d(), None)
            .map_err(|e| format!("hair: {e}"))?;
        let healthy_br = rt
            .CreateSolidColorBrush(&pal.healthy.d2d(), None)
            .map_err(|e| format!("healthy: {e}"))?;
        let succ_br = rt
            .CreateSolidColorBrush(&pal.success.d2d(), None)
            .map_err(|e| format!("succ: {e}"))?;
        let track_br = rt
            .CreateSolidColorBrush(&pal.track_bg.d2d(), None)
            .map_err(|e| format!("track: {e}"))?;

        self.draw_skive_icon(rt, inner_x + 26.0, shell.y + 82.0, 52.0)?;
        let title = if is_uninstall {
            "Removing Skive".to_string()
        } else if state.existing.as_ref().is_some_and(|e| e.is_legacy_brim) {
            format!("Upgrading to Skive {}", env!("CARGO_PKG_VERSION"))
        } else if state.existing.is_some() {
            format!("Updating Skive {}", env!("CARGO_PKG_VERSION"))
        } else {
            format!("Installing Skive {}", env!("CARGO_PKG_VERSION"))
        };
        draw_text_tnum(
            &self.dwrite,
            rt,
            &title,
            &self.styles.ui_title,
            &self.tab_typo,
            RectF::new(inner_x + 68.0, shell.y + 56.0, inner_w - 68.0, 28.0),
            &prim_br,
        );
        let sub = if state.status_message.is_empty() {
            if is_uninstall {
                "Removing installed components"
            } else {
                "Preparing files"
            }
        } else {
            state.status_message.as_str()
        };
        draw_text(
            rt,
            sub,
            &self.styles.ui_sub,
            RectF::new(inner_x + 68.0, shell.y + 86.0, inner_w - 68.0, 20.0),
            &sec_br,
        );

        let pct = (state.progress.clamp(0.0, 1.0) * 100.0).round() as u32;
        draw_text(
            rt,
            if is_uninstall { "Removal progress" } else { "Install progress" },
            &self.styles.ui_small_med,
            RectF::new(inner_x, shell.y + 128.0, 240.0, 20.0),
            &sec_br,
        );
        draw_text_tnum(
            &self.dwrite,
            rt,
            &format!("{pct}%"),
            &self.styles.ui_pct,
            &self.tab_typo,
            RectF::new(inner_x + inner_w - 72.0, shell.y + 127.0, 72.0, 22.0),
            &prim_br,
        );

        let bar_r = RectF::new(inner_x, shell.y + 154.0, inner_w, 8.0);
        rt.FillRoundedRectangle(&d2d_rrect(bar_r, 4.0), &track_br);
        let frac = state.progress.clamp(0.0, 1.0);
        if frac > 0.005 {
            let fill_w = (bar_r.w * frac).max(8.0);
            rt.FillRoundedRectangle(
                &d2d_rrect(RectF::new(bar_r.x, bar_r.y, fill_w, bar_r.h), 4.0),
                &healthy_br,
            );
        }

        let card_r = RectF::new(inner_x, shell.y + 180.0, inner_w, 160.0);
        draw_glass_card(rt, card_r, 14.0, pal)?;

        let steps = if is_uninstall {
            [
                "Stop running Skive process",
                "Remove Start Menu shortcut",
                "Clean PATH, startup, and Apps registry",
                "Delete application binaries",
            ]
        } else {
            [
                "Stop running Skive / legacy Brim",
                "Verify SHA-256 and write binaries",
                "Create shortcuts and update PATH",
                "Register Skive in Windows Apps",
            ]
        };

        for (idx, step_label) in steps.iter().enumerate() {
            let ry = card_r.y + (idx as f32) * 40.0;
            let cy = ry + 20.0;
            let ix = card_r.x + 24.0;
            let done = idx < state.step_index || state.progress >= 0.999;
            let active = !done && idx == state.step_index;

            if done {
                self.draw_check_circle(rt, ix, cy, 7.0, &succ_br)?;
            } else if active {
                rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: ix, Y: cy },
                        radiusX: 7.0,
                        radiusY: 7.0,
                    },
                    &healthy_br,
                    1.5,
                    Some(&self.stroke_round),
                );
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: ix, Y: cy },
                        radiusX: 2.6,
                        radiusY: 2.6,
                    },
                    &healthy_br,
                );
            } else {
                rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: ix, Y: cy },
                        radiusX: 6.5,
                        radiusY: 6.5,
                    },
                    &mut_br,
                    1.25,
                    Some(&self.stroke_round),
                );
            }

            let text_br = if done || active { &prim_br } else { &mut_br };
            draw_text(
                rt,
                step_label,
                if active { &self.styles.ui_body_med } else { &self.styles.ui_body },
                RectF::new(card_r.x + 44.0, ry, card_r.w - 144.0, 40.0),
                text_br,
            );

            let (tag, tag_br) = if done {
                ("Done", &succ_br)
            } else if active {
                ("Running", &healthy_br)
            } else {
                ("Queued", &mut_br)
            };
            draw_text(
                rt,
                tag,
                &self.styles.ui_small_right,
                RectF::new(card_r.right() - 104.0, ry, 88.0, 40.0),
                tag_br,
            );

            if idx + 1 < steps.len() {
                rt.DrawLine(
                    Vector2 {
                        X: card_r.x + 44.0,
                        Y: ry + 40.0,
                    },
                    Vector2 {
                        X: card_r.right() - 16.0,
                        Y: ry + 40.0,
                    },
                    &hair_br,
                    0.75,
                    None,
                );
            }
        }

        let elided_path = middle_elide_path(&state.options.install_dir, 64);
        draw_text(
            rt,
            &elided_path,
            &self.styles.ui_small,
            RectF::new(inner_x, shell.y + 366.0, inner_w, 22.0),
            &mut_br,
        );

        Ok(())
    }

    unsafe fn draw_complete_body(
        &mut self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        shell: RectF,
        hits: &mut Vec<InstallerHit>,
    ) -> Result<(), String> {
        let inner_x = shell.x + OUTER_PAD;
        let inner_w = SHELL_W - OUTER_PAD * 2.0;

        let prim_br = rt
            .CreateSolidColorBrush(&pal.text_primary.d2d(), None)
            .map_err(|e| format!("prim: {e}"))?;
        let sec_br = rt
            .CreateSolidColorBrush(&pal.text_secondary.d2d(), None)
            .map_err(|e| format!("sec: {e}"))?;
        let succ_br = rt
            .CreateSolidColorBrush(&pal.success.d2d(), None)
            .map_err(|e| format!("succ: {e}"))?;
        let hair_br = rt
            .CreateSolidColorBrush(&pal.hairline.d2d(), None)
            .map_err(|e| format!("hair: {e}"))?;

        self.draw_skive_icon(rt, inner_x + 26.0, shell.y + 84.0, 52.0)?;
        draw_text(
            rt,
            "Skive is installed",
            &self.styles.ui_title,
            RectF::new(inner_x + 68.0, shell.y + 58.0, inner_w - 68.0, 28.0),
            &prim_br,
        );
        let dir_display = state
            .receipt
            .as_ref()
            .map(|r| middle_elide_path(&r.install_dir, 54))
            .unwrap_or_else(|| middle_elide_path(&state.options.install_dir, 54));
        draw_text(
            rt,
            &dir_display,
            &self.styles.ui_sub,
            RectF::new(inner_x + 68.0, shell.y + 88.0, inner_w - 68.0, 20.0),
            &sec_br,
        );

        let card_r = RectF::new(inner_x, shell.y + 136.0, inner_w, 192.0);
        draw_glass_card(rt, card_r, 14.0, pal)?;

        self.draw_check_circle(rt, card_r.x + 24.0, card_r.y + 24.0, 7.5, &succ_br)?;
        draw_text(
            rt,
            "SHA-256 verified",
            &self.styles.ui_card_title,
            RectF::new(card_r.x + 42.0, card_r.y + 10.0, 180.0, 28.0),
            &prim_br,
        );

        let sha_short = state
            .receipt
            .as_ref()
            .map(|r| format_short_sha(&r.skive_sha256))
            .unwrap_or_else(|| "Verified".to_string());
        let badge_w = 104.0;
        let badge_r = RectF::new(card_r.right() - 16.0 - badge_w, card_r.y + 12.0, badge_w, 24.0);
        draw_glass_surface(
            rt,
            badge_r,
            8.0,
            pal.capsule_fill,
            pal.card_bottom,
            pal.card_rim_top,
            pal.card_rim_mid,
            pal.card_rim_bottom,
        )?;
        draw_text_tnum(
            &self.dwrite,
            rt,
            &sha_short,
            &self.styles.ui_small_center,
            &self.tab_typo,
            badge_r,
            &succ_br,
        );

        let div_y = card_r.y + 48.0;
        rt.DrawLine(
            Vector2 {
                X: card_r.x + 16.0,
                Y: div_y,
            },
            Vector2 {
                X: card_r.right() - 16.0,
                Y: div_y,
            },
            &hair_br,
            0.75,
            None,
        );

        let shortcut_on = state
            .receipt
            .as_ref()
            .map(|r| r.shortcut_created)
            .unwrap_or(state.options.create_shortcut);
        let login_on = state
            .receipt
            .as_ref()
            .map(|r| r.launch_at_login)
            .unwrap_or(state.options.launch_at_login);
        let path_on = state
            .receipt
            .as_ref()
            .map(|r| r.path_updated)
            .unwrap_or(state.options.add_to_path);

        let summary = [
            ("Applications", "skive.exe, skive-cli.exe"),
            ("Start Menu shortcut", if shortcut_on { "Added" } else { "Skipped" }),
            ("Launch at sign-in", if login_on { "Enabled" } else { "Off" }),
            ("Command line PATH", if path_on { "Added" } else { "Skipped" }),
        ];

        for (idx, (k, v)) in summary.iter().enumerate() {
            let ry = div_y + (idx as f32) * 36.0;
            draw_text(
                rt,
                k,
                &self.styles.ui_body,
                RectF::new(card_r.x + 16.0, ry, 240.0, 36.0),
                &sec_br,
            );
            draw_text(
                rt,
                v,
                &self.styles.ui_small_right,
                RectF::new(card_r.right() - 220.0, ry, 204.0, 36.0),
                &prim_br,
            );
            if idx + 1 < summary.len() {
                rt.DrawLine(
                    Vector2 {
                        X: card_r.x + 16.0,
                        Y: ry + 36.0,
                    },
                    Vector2 {
                        X: card_r.right() - 16.0,
                        Y: ry + 36.0,
                    },
                    &hair_br,
                    0.75,
                    None,
                );
            }
        }

        let footer_y = shell.y + 360.0;
        let launch_r = RectF::new(shell.right() - OUTER_PAD - 132.0, footer_y, 132.0, 36.0);
        let done_r = RectF::new(launch_r.x - 12.0 - 88.0, footer_y, 88.0, 36.0);

        self.draw_secondary_button(rt, pal, state, done_r, "Done", InstallerAction::Done)?;
        self.draw_primary_button(
            rt,
            pal,
            state,
            launch_r,
            "Launch Skive",
            pal.primary_btn_bg,
            InstallerAction::LaunchSkive,
        )?;
        hits.push(InstallerHit {
            rect: done_r,
            action: InstallerAction::Done,
        });
        hits.push(InstallerHit {
            rect: launch_r,
            action: InstallerAction::LaunchSkive,
        });

        Ok(())
    }

    unsafe fn draw_uninstall_confirm_body(
        &mut self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        shell: RectF,
        hits: &mut Vec<InstallerHit>,
    ) -> Result<(), String> {
        let inner_x = shell.x + OUTER_PAD;
        let inner_w = SHELL_W - OUTER_PAD * 2.0;

        let prim_br = rt
            .CreateSolidColorBrush(&pal.text_primary.d2d(), None)
            .map_err(|e| format!("prim: {e}"))?;
        let sec_br = rt
            .CreateSolidColorBrush(&pal.text_secondary.d2d(), None)
            .map_err(|e| format!("sec: {e}"))?;
        let mut_br = rt
            .CreateSolidColorBrush(&pal.text_muted.d2d(), None)
            .map_err(|e| format!("mut: {e}"))?;
        let hair_br = rt
            .CreateSolidColorBrush(&pal.hairline.d2d(), None)
            .map_err(|e| format!("hair: {e}"))?;

        self.draw_skive_icon(rt, inner_x + 26.0, shell.y + 84.0, 52.0)?;
        draw_text(
            rt,
            "Uninstall Skive",
            &self.styles.ui_title,
            RectF::new(inner_x + 68.0, shell.y + 58.0, inner_w - 68.0, 28.0),
            &prim_br,
        );
        draw_text(
            rt,
            "Remove Skive binaries and Windows integration",
            &self.styles.ui_sub,
            RectF::new(inner_x + 68.0, shell.y + 88.0, inner_w - 68.0, 20.0),
            &sec_br,
        );

        let card_r = RectF::new(inner_x, shell.y + 140.0, inner_w, 128.0);
        draw_glass_card(rt, card_r, 14.0, pal)?;
        draw_text(
            rt,
            "Removes skive.exe, skive-cli.exe, the Start Menu shortcut, sign-in startup, user PATH entry, and Windows Apps registration.",
            &self.styles.ui_wrap,
            RectF::new(card_r.x + 16.0, card_r.y + 16.0, card_r.w - 32.0, 56.0),
            &sec_br,
        );

        let div_y = card_r.y + 80.0;
        rt.DrawLine(
            Vector2 {
                X: card_r.x + 16.0,
                Y: div_y,
            },
            Vector2 {
                X: card_r.right() - 16.0,
                Y: div_y,
            },
            &hair_br,
            0.75,
            None,
        );

        let toggle_row = RectF::new(card_r.x, div_y, card_r.w, 48.0);
        if state.hover == Some(InstallerAction::ToggleRemoveUserData) {
            let hl_br = rt
                .CreateSolidColorBrush(&pal.control_bg.mul_alpha(0.65).d2d(), None)
                .map_err(|e| format!("hl: {e}"))?;
            rt.FillRoundedRectangle(
                &d2d_rrect(
                    RectF::new(
                        toggle_row.x + 4.0,
                        toggle_row.y + 4.0,
                        toggle_row.w - 8.0,
                        toggle_row.h - 8.0,
                    ),
                    8.0,
                ),
                &hl_br,
            );
        }
        draw_text(
            rt,
            "Also delete local settings and saved accounts",
            &self.styles.ui_body,
            RectF::new(toggle_row.x + 16.0, toggle_row.y, toggle_row.w - 76.0, toggle_row.h),
            &prim_br,
        );
        let sw_r = RectF::new(
            toggle_row.right() - 16.0 - 36.0,
            toggle_row.y + 14.0,
            36.0,
            20.0,
        );
        draw_macos_switch(
            rt,
            sw_r,
            state.options.remove_user_data_on_uninstall,
            pal,
        )?;
        hits.push(InstallerHit {
            rect: toggle_row,
            action: InstallerAction::ToggleRemoveUserData,
        });

        draw_text(
            rt,
            "Location",
            &self.styles.ui_small,
            RectF::new(inner_x, shell.y + 284.0, 60.0, 22.0),
            &mut_br,
        );
        draw_text(
            rt,
            &middle_elide_path(&state.options.install_dir, 58),
            &self.styles.ui_small_right,
            RectF::new(inner_x + 64.0, shell.y + 284.0, inner_w - 64.0, 22.0),
            &sec_br,
        );

        let footer_y = shell.y + 360.0;
        let cancel_r = RectF::new(inner_x, footer_y, 92.0, 36.0);
        let confirm_r = RectF::new(shell.right() - OUTER_PAD - 140.0, footer_y, 140.0, 36.0);
        self.draw_secondary_button(
            rt,
            pal,
            state,
            cancel_r,
            "Cancel",
            InstallerAction::CancelUninstall,
        )?;
        self.draw_primary_button(
            rt,
            pal,
            state,
            confirm_r,
            "Uninstall Skive",
            pal.critical,
            InstallerAction::ConfirmUninstall,
        )?;
        hits.push(InstallerHit {
            rect: cancel_r,
            action: InstallerAction::CancelUninstall,
        });
        hits.push(InstallerHit {
            rect: confirm_r,
            action: InstallerAction::ConfirmUninstall,
        });

        Ok(())
    }

    unsafe fn draw_uninstall_complete_body(
        &mut self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        shell: RectF,
        hits: &mut Vec<InstallerHit>,
    ) -> Result<(), String> {
        let inner_x = shell.x + OUTER_PAD;
        let inner_w = SHELL_W - OUTER_PAD * 2.0;

        let prim_br = rt
            .CreateSolidColorBrush(&pal.text_primary.d2d(), None)
            .map_err(|e| format!("prim: {e}"))?;
        let sec_br = rt
            .CreateSolidColorBrush(&pal.text_secondary.d2d(), None)
            .map_err(|e| format!("sec: {e}"))?;
        let succ_br = rt
            .CreateSolidColorBrush(&pal.success.d2d(), None)
            .map_err(|e| format!("succ: {e}"))?;

        self.draw_skive_icon(rt, inner_x + 26.0, shell.y + 84.0, 52.0)?;
        draw_text(
            rt,
            "Skive was removed",
            &self.styles.ui_title,
            RectF::new(inner_x + 68.0, shell.y + 58.0, inner_w - 68.0, 28.0),
            &prim_br,
        );
        draw_text(
            rt,
            "Binaries and Windows integration have been cleaned up",
            &self.styles.ui_sub,
            RectF::new(inner_x + 68.0, shell.y + 88.0, inner_w - 68.0, 20.0),
            &sec_br,
        );

        let card_r = RectF::new(inner_x, shell.y + 144.0, inner_w, 88.0);
        draw_glass_card(rt, card_r, 14.0, pal)?;
        self.draw_check_circle(rt, card_r.x + 24.0, card_r.y + 28.0, 7.5, &succ_br)?;
        draw_text(
            rt,
            "Uninstall complete",
            &self.styles.ui_card_title,
            RectF::new(card_r.x + 42.0, card_r.y + 14.0, 240.0, 28.0),
            &prim_br,
        );
        let note = if state.options.remove_user_data_on_uninstall {
            "Local config and saved accounts were removed."
        } else {
            "Local config and saved accounts in AppData were kept."
        };
        draw_text(
            rt,
            note,
            &self.styles.ui_body,
            RectF::new(card_r.x + 42.0, card_r.y + 44.0, card_r.w - 58.0, 24.0),
            &sec_br,
        );

        let done_r = RectF::new(shell.right() - OUTER_PAD - 104.0, shell.y + 360.0, 104.0, 36.0);
        self.draw_primary_button(
            rt,
            pal,
            state,
            done_r,
            "Done",
            pal.primary_btn_bg,
            InstallerAction::Done,
        )?;
        hits.push(InstallerHit {
            rect: done_r,
            action: InstallerAction::Done,
        });

        Ok(())
    }

    unsafe fn draw_error_body(
        &mut self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        shell: RectF,
        from_uninstall: bool,
        message: &str,
        hits: &mut Vec<InstallerHit>,
    ) -> Result<(), String> {
        let inner_x = shell.x + OUTER_PAD;
        let inner_w = SHELL_W - OUTER_PAD * 2.0;

        let prim_br = rt
            .CreateSolidColorBrush(&pal.text_primary.d2d(), None)
            .map_err(|e| format!("prim: {e}"))?;
        let sec_br = rt
            .CreateSolidColorBrush(&pal.text_secondary.d2d(), None)
            .map_err(|e| format!("sec: {e}"))?;
        let err_br = rt
            .CreateSolidColorBrush(&pal.critical.d2d(), None)
            .map_err(|e| format!("err: {e}"))?;

        self.draw_skive_icon(rt, inner_x + 26.0, shell.y + 84.0, 52.0)?;
        draw_text(
            rt,
            if from_uninstall {
                "Uninstall did not finish"
            } else {
                "Setup did not finish"
            },
            &self.styles.ui_title,
            RectF::new(inner_x + 68.0, shell.y + 58.0, inner_w - 68.0, 28.0),
            &prim_br,
        );
        draw_text(
            rt,
            "No further changes were applied",
            &self.styles.ui_sub,
            RectF::new(inner_x + 68.0, shell.y + 88.0, inner_w - 68.0, 20.0),
            &sec_br,
        );

        let card_r = RectF::new(inner_x, shell.y + 144.0, inner_w, 168.0);
        draw_glass_card(rt, card_r, 14.0, pal)?;
        rt.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: card_r.x + 24.0,
                    Y: card_r.y + 28.0,
                },
                radiusX: 7.5,
                radiusY: 7.5,
            },
            &err_br,
            1.5,
            Some(&self.stroke_round),
        );
        rt.DrawLine(
            Vector2 {
                X: card_r.x + 24.0,
                Y: card_r.y + 24.0,
            },
            Vector2 {
                X: card_r.x + 24.0,
                Y: card_r.y + 28.5,
            },
            &err_br,
            1.5,
            Some(&self.stroke_round),
        );
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: card_r.x + 24.0,
                    Y: card_r.y + 31.5,
                },
                radiusX: 0.9,
                radiusY: 0.9,
            },
            &err_br,
        );
        draw_text(
            rt,
            "Error details",
            &self.styles.ui_card_title,
            RectF::new(card_r.x + 42.0, card_r.y + 14.0, 200.0, 28.0),
            &prim_br,
        );
        draw_text(
            rt,
            message,
            &self.styles.ui_wrap,
            RectF::new(card_r.x + 16.0, card_r.y + 52.0, card_r.w - 32.0, card_r.h - 68.0),
            &sec_br,
        );

        let footer_y = shell.y + 360.0;
        let back_r = RectF::new(inner_x, footer_y, 88.0, 36.0);
        let close_r = RectF::new(shell.right() - OUTER_PAD - 96.0, footer_y, 96.0, 36.0);
        self.draw_secondary_button(
            rt,
            pal,
            state,
            back_r,
            "Back",
            InstallerAction::BackFromError,
        )?;
        self.draw_primary_button(
            rt,
            pal,
            state,
            close_r,
            "Close",
            pal.primary_btn_bg,
            InstallerAction::Done,
        )?;
        hits.push(InstallerHit {
            rect: back_r,
            action: InstallerAction::BackFromError,
        });
        hits.push(InstallerHit {
            rect: close_r,
            action: InstallerAction::Done,
        });

        Ok(())
    }

    unsafe fn draw_check_circle(
        &self,
        rt: &ID2D1RenderTarget,
        cx: f32,
        cy: f32,
        r: f32,
        brush: &ID2D1SolidColorBrush,
    ) -> Result<(), String> {
        let base: ID2D1Brush = brush.clone().into();
        rt.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            },
            &base,
            1.5,
            Some(&self.stroke_round),
        );
        if let Ok(geo) = self.d2d.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                let s = r / 6.0;
                sink.BeginFigure(
                    Vector2 {
                        X: cx - 2.8 * s,
                        Y: cy + 0.2 * s,
                    },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddLine(Vector2 {
                    X: cx - 0.8 * s,
                    Y: cy + 2.2 * s,
                });
                sink.AddLine(Vector2 {
                    X: cx + 3.0 * s,
                    Y: cy - 2.0 * s,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
                rt.DrawGeometry(&geo, &base, 1.5, Some(&self.stroke_round));
            }
        }
        Ok(())
    }

    unsafe fn draw_primary_button(
        &self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        rect: RectF,
        label: &str,
        base_col: ColorRgba,
        action: InstallerAction,
    ) -> Result<(), String> {
        let col = if state.pressed == Some(action) {
            ColorRgba::lerp(base_col, ColorRgba::from_hex(0x000000, 1.0), 0.16)
        } else if state.hover == Some(action) {
            ColorRgba::lerp(base_col, ColorRgba::from_hex(0xFFFFFF, 1.0), 0.12)
        } else {
            base_col
        };
        let bg_br = rt
            .CreateSolidColorBrush(&col.d2d(), None)
            .map_err(|e| format!("pbtn bg: {e}"))?;
        let fg_br = rt
            .CreateSolidColorBrush(&pal.primary_btn_fg.d2d(), None)
            .map_err(|e| format!("pbtn fg: {e}"))?;
        let rim_br = rt
            .CreateSolidColorBrush(&ColorRgba::from_hex(0xFFFFFF, 0.22).d2d(), None)
            .map_err(|e| format!("pbtn rim: {e}"))?;

        let rr = d2d_rrect(rect, 10.0);
        rt.FillRoundedRectangle(&rr, &bg_br);
        rt.DrawRoundedRectangle(&rr, &rim_br, 0.75, None);
        draw_text(rt, label, &self.styles.ui_btn, rect, &fg_br);
        Ok(())
    }

    unsafe fn draw_secondary_button(
        &self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        state: &InstallerViewState,
        rect: RectF,
        label: &str,
        action: InstallerAction,
    ) -> Result<(), String> {
        let top = if state.pressed == Some(action) {
            pal.control_pressed
        } else if state.hover == Some(action) {
            pal.control_hover
        } else {
            pal.capsule_fill
        };
        draw_glass_surface(
            rt,
            rect,
            10.0,
            top,
            pal.card_bottom,
            pal.card_rim_top,
            pal.card_rim_mid,
            pal.card_rim_bottom,
        )?;
        let fg_br = rt
            .CreateSolidColorBrush(&pal.text_primary.d2d(), None)
            .map_err(|e| format!("sbtn fg: {e}"))?;
        draw_text(rt, label, &self.styles.ui_btn, rect, &fg_br);
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum DotColor {
    Healthy,
    Success,
    Muted,
}

fn dot_color_for(pal: &ThemePalette, c: DotColor) -> ColorRgba {
    match c {
        DotColor::Healthy => pal.healthy,
        DotColor::Success => pal.success,
        DotColor::Muted => pal.text_muted,
    }
}

fn format_provider_scan(state: &InstallerViewState) -> (DotColor, String, String) {
    if state.scanning {
        return (
            DotColor::Healthy,
            "Scanning local tools".to_string(),
            "Checking credentials".to_string(),
        );
    }
    let count = state.detected_providers.len();
    if count == 0 {
        return (
            DotColor::Muted,
            "0 local tools found".to_string(),
            "Configure providers in Skive".to_string(),
        );
    }
    let noun = if count == 1 { "tool" } else { "tools" };
    let count_str = format!("{count} {noun} found");

    let mut names: Vec<&'static str> = Vec::new();
    let mut total_chars = 0usize;
    let mut omitted = 0usize;
    for id in &state.detected_providers {
        let name = id.display_name();
        let next_len = total_chars + if names.is_empty() { 0 } else { 2 } + name.len();
        if next_len <= 38 && names.len() < 4 {
            names.push(name);
            total_chars = next_len;
        } else {
            omitted += 1;
        }
    }
    let detail = if omitted > 0 {
        format!("{} +{omitted} more", names.join(", "))
    } else {
        names.join(", ")
    };
    (DotColor::Success, count_str, detail)
}

fn format_short_sha(sha: &str) -> String {
    if sha.len() >= 10 {
        format!("{}...{}", &sha[..6], &sha[sha.len() - 4..])
    } else if sha.is_empty() {
        "Verified".to_string()
    } else {
        sha.to_string()
    }
}

pub fn hit_test_layout(layout: &InstallerFrameLayout, dx: f32, dy: f32) -> Option<InstallerAction> {
    for h in layout.hits.iter().rev() {
        if h.rect.contains(dx, dy) {
            return Some(h.action);
        }
    }
    None
}

pub fn render_all_proofs(out_dir: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create proofs dir: {e}"))?;
    let mut renderer = D2dInstallerRenderer::new()?;
    let mut generated = Vec::new();

    let demo_dir = PathBuf::from(r"C:\Users\Demo\AppData\Local\Skive\bin");
    let demo_providers = vec![
        ProviderId::Antigravity,
        ProviderId::ClaudeCode,
        ProviderId::Codex,
        ProviderId::GitHubCopilot,
        ProviderId::Cursor,
    ];

    let mut base_opts = InstallOptions::default();
    base_opts.install_dir = demo_dir.clone();

    let mut welcome_dark = InstallerViewState::new(false, base_opts.clone(), None, true);
    welcome_dark.theme = ThemeMode::Dark;
    welcome_dark.scanning = false;
    welcome_dark.detected_providers = demo_providers.clone();
    let p1 = out_dir.join("installer-welcome-dark.png");
    renderer.render_to_png(&p1, &welcome_dark, 96)?;
    generated.push(p1.display().to_string());

    let mut welcome_light = welcome_dark.clone();
    welcome_light.theme = ThemeMode::Light;
    welcome_light.system_dark = false;
    let p2 = out_dir.join("installer-welcome-light.png");
    renderer.render_to_png(&p2, &welcome_light, 96)?;
    generated.push(p2.display().to_string());

    let mut installing_dark = InstallerViewState::new(false, base_opts.clone(), None, true);
    installing_dark.theme = ThemeMode::Dark;
    installing_dark.screen = InstallerScreen::Installing;
    installing_dark.step_index = 2;
    installing_dark.progress = 0.68;
    installing_dark.status_message = "Configuring Start Menu shortcut and user PATH".to_string();
    let p3 = out_dir.join("installer-installing-dark.png");
    renderer.render_to_png(&p3, &installing_dark, 96)?;
    generated.push(p3.display().to_string());

    let mut complete_dark = InstallerViewState::new(false, base_opts, None, true);
    complete_dark.theme = ThemeMode::Dark;
    complete_dark.screen = InstallerScreen::Complete;
    complete_dark.step_index = 3;
    complete_dark.progress = 1.0;
    complete_dark.receipt = Some(InstallReceipt {
        install_dir: demo_dir,
        skive_sha256: "8f3a12b49d704c21e0a6e39b1177c902a1d88f2390b17c5c94d2f0e819a2c21e".to_string(),
        skive_cli_sha256: "4b19d2e800a3f92174c3b8d9f0123a6c5e7721b90123456789abcdef01234567"
            .to_string(),
        shortcut_created: true,
        launch_at_login: true,
        path_updated: true,
        registry_written: true,
    });
    let p4 = out_dir.join("installer-complete-dark.png");
    renderer.render_to_png(&p4, &complete_dark, 96)?;
    generated.push(p4.display().to_string());

    Ok(generated)
}

unsafe fn decode_png_pbgra(
    wic: &IWICImagingFactory,
    png: &[u8],
    expected_size: u32,
) -> Result<Vec<u8>, String> {
    let stream = wic
        .CreateStream()
        .map_err(|e| format!("WIC CreateStream: {e}"))?;
    stream
        .InitializeFromMemory(png)
        .map_err(|e| format!("WIC InitializeFromMemory: {e}"))?;
    let istream: IStream = stream
        .cast()
        .map_err(|e| format!("IWICStream -> IStream: {e}"))?;
    let decoder = wic
        .CreateDecoderFromStream(&istream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
        .map_err(|e| format!("CreateDecoderFromStream: {e}"))?;
    let frame = decoder
        .GetFrame(0)
        .map_err(|e| format!("Decoder GetFrame: {e}"))?;
    let conv = wic
        .CreateFormatConverter()
        .map_err(|e| format!("CreateFormatConverter: {e}"))?;
    conv.Initialize(
        &frame,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.0,
        WICBitmapPaletteTypeCustom,
    )
    .map_err(|e| format!("FormatConverter Initialize: {e}"))?;

    let (mut w, mut h) = (0u32, 0u32);
    conv.GetSize(&mut w, &mut h)
        .map_err(|e| format!("Converter GetSize: {e}"))?;
    if w != expected_size || h != expected_size {
        return Err(format!(
            "Expected {expected_size}x{expected_size} bitmap, got {w}x{h}"
        ));
    }

    let mut pbgra = vec![0u8; (expected_size * expected_size * 4) as usize];
    conv.CopyPixels(std::ptr::null(), w * 4, &mut pbgra)
        .map_err(|e| format!("CopyPixels: {e}"))?;
    Ok(pbgra)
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
    path: &Path,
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
        ui_header: mk_fmt(
            dw,
            text,
            12.5,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_title: mk_fmt(
            dw,
            disp,
            20.0,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_sub: mk_fmt(
            dw,
            text,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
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
        ui_small: mk_fmt(
            dw,
            text,
            11.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_small_med: mk_fmt(
            dw,
            text,
            11.0,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_LEADING,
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
        ui_small_right: mk_fmt(
            dw,
            text,
            11.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_btn: mk_fmt(
            dw,
            text,
            12.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_pct: mk_fmt(
            dw,
            disp,
            12.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )?,
        ui_wrap: mk_fmt(
            dw,
            text,
            11.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            true,
        )?,
    })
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
    host_w: f32,
    host_h: f32,
) -> Result<(), String> {
    let full = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: host_w,
        bottom: host_h,
    };
    let glows = if pal.is_dark {
        [
            (
                host_w * 0.18,
                host_h * 0.25,
                260.0,
                190.0,
                ColorRgba::from_hex(0x0E7A6D, 0.55),
                ColorRgba::from_hex(0x0E7A6D, 0.0),
            ),
            (
                host_w * 0.72,
                host_h * 0.50,
                280.0,
                210.0,
                ColorRgba::from_hex(0x1450A3, 0.58),
                ColorRgba::from_hex(0x1450A3, 0.0),
            ),
            (
                host_w * 0.30,
                host_h * 0.85,
                240.0,
                160.0,
                ColorRgba::from_hex(0xB85D19, 0.40),
                ColorRgba::from_hex(0xB85D19, 0.0),
            ),
        ]
    } else {
        [
            (
                host_w * 0.20,
                host_h * 0.26,
                260.0,
                190.0,
                ColorRgba::from_hex(0x52E2CC, 0.55),
                ColorRgba::from_hex(0x52E2CC, 0.0),
            ),
            (
                host_w * 0.70,
                host_h * 0.50,
                280.0,
                210.0,
                ColorRgba::from_hex(0x63A8FF, 0.55),
                ColorRgba::from_hex(0x63A8FF, 0.0),
            ),
            (
                host_w * 0.28,
                host_h * 0.84,
                240.0,
                160.0,
                ColorRgba::from_hex(0xFFB470, 0.48),
                ColorRgba::from_hex(0xFFB470, 0.0),
            ),
        ]
    };

    for (cx, cy, rx, ry, inner, outer) in glows {
        let rg = make_radial_glow(rt, cx, cy, rx, ry, inner, outer)?;
        rt.FillRectangle(&full, &rg);
    }
    Ok(())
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
) -> Result<(), String> {
    let rr = d2d_rrect(rect, radius);
    let fill_grad = make_vgrad_brush(rt, rect.y, rect.bottom(), &[(0.0, top_col), (1.0, bot_col)])?;
    rt.FillRoundedRectangle(&rr, &fill_grad);

    let rim_grad = make_vgrad_brush(
        rt,
        rect.y,
        rect.bottom(),
        &[(0.0, rim_top), (0.45, rim_mid), (1.0, rim_bot)],
    )?;
    rt.DrawRoundedRectangle(&rr, &rim_grad, 1.0, None);
    Ok(())
}

unsafe fn draw_glass_card(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    radius: f32,
    pal: &ThemePalette,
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
    )
}

unsafe fn draw_macos_switch(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    on: bool,
    pal: &ThemePalette,
) -> Result<(), String> {
    let rad = rect.h * 0.5;
    let rr = d2d_rrect(rect, rad);
    let track_col = if on { pal.accent } else { pal.switch_off };
    let track_br = rt
        .CreateSolidColorBrush(&track_col.d2d(), None)
        .map_err(|e| format!("sw track br: {e}"))?;
    rt.FillRoundedRectangle(&rr, &track_br);

    if !on {
        let rim_br = rt
            .CreateSolidColorBrush(&pal.hairline.d2d(), None)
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
        .CreateSolidColorBrush(&ColorRgba::from_hex(0x000000, 0.22).d2d(), None)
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
        .CreateSolidColorBrush(&pal.switch_knob.d2d(), None)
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

pub(crate) fn point_in_rounded_rect(r: RectF, radius: f32, x: f32, y: f32) -> bool {
    if !r.contains(x, y) {
        return false;
    }
    let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
    if rad <= 0.0 {
        return true;
    }
    let cx = if x < r.x + rad {
        r.x + rad
    } else if x > r.right() - rad {
        r.right() - rad
    } else {
        return true;
    };
    let cy = if y < r.y + rad {
        r.y + rad
    } else if y > r.bottom() - rad {
        r.bottom() - rad
    } else {
        return true;
    };
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= rad * rad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_layout_prefers_topmost_target() {
        let layout = InstallerFrameLayout {
            host_w: SHELL_W + LIVE_PAD * 2.0,
            host_h: SHELL_H + LIVE_PAD * 2.0,
            shell_rect: RectF::new(LIVE_PAD, LIVE_PAD, SHELL_W, SHELL_H),
            hits: vec![
                InstallerHit {
                    rect: RectF::new(100.0, 100.0, 200.0, 40.0),
                    action: InstallerAction::Install,
                },
                InstallerHit {
                    rect: RectF::new(120.0, 105.0, 40.0, 30.0),
                    action: InstallerAction::Close,
                },
            ],
        };

        assert_eq!(hit_test_layout(&layout, 130.0, 115.0), Some(InstallerAction::Close));
        assert_eq!(hit_test_layout(&layout, 250.0, 115.0), Some(InstallerAction::Install));
        assert_eq!(hit_test_layout(&layout, 10.0, 10.0), None);
    }

    #[test]
    fn rounded_rect_hit_excludes_outside_corners() {
        let r = RectF::new(16.0, 16.0, SHELL_W, SHELL_H);
        assert!(point_in_rounded_rect(r, SHELL_RADIUS, 16.0 + 40.0, 16.0 + 40.0));
        assert!(point_in_rounded_rect(r, SHELL_RADIUS, 16.0 + 20.0, 16.0));
        assert!(!point_in_rounded_rect(r, SHELL_RADIUS, 17.0, 17.0));
        assert!(!point_in_rounded_rect(r, SHELL_RADIUS, 10.0, 100.0));
    }

    #[test]
    fn provider_scan_formatting_handles_empty_single_and_overflow() {
        let mut st = InstallerViewState::new(false, InstallOptions::default(), None, true);
        assert!(st.scanning);
        assert_eq!(st.screen, InstallerScreen::Welcome);
        let (_, scanning_lbl, _) = format_provider_scan(&st);
        assert_eq!(scanning_lbl, "Scanning local tools");

        st.scanning = false;
        let (_, zero_lbl, _) = format_provider_scan(&st);
        assert_eq!(zero_lbl, "0 local tools found");

        st.detected_providers = vec![ProviderId::Codex];
        let (_, one_lbl, one_detail) = format_provider_scan(&st);
        assert_eq!(one_lbl, "1 tool found");
        assert_eq!(one_detail, "Codex");

        st.detected_providers = vec![
            ProviderId::Antigravity,
            ProviderId::ClaudeCode,
            ProviderId::Codex,
            ProviderId::GitHubCopilot,
            ProviderId::Cursor,
        ];
        let (_, many_lbl, many_detail) = format_provider_scan(&st);
        assert_eq!(many_lbl, "5 tools found");
        assert!(many_detail.contains("more"));
    }

    #[test]
    fn short_sha_formats_prefix_and_suffix() {
        assert_eq!(
            format_short_sha("8f3a12b49d704c21e0a6e39b1177c902a1d88f2390b17c5c94d2f0e819a2c21e"),
            "8f3a12...c21e"
        );
        assert_eq!(format_short_sha(""), "Verified");
    }

    #[test]
    fn view_state_uninstall_starts_on_confirm_without_scan() {
        let st = InstallerViewState::new(true, InstallOptions::default(), None, false);
        assert_eq!(st.screen, InstallerScreen::UninstallConfirm);
        assert!(!st.scanning);
    }
}
