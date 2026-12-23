use brim_core::model::ProviderId;
use brim_core::ui::theme::ColorRgba;
use std::collections::HashMap;
use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1RenderTarget, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::IStream;

pub const LOGO_MASK_SIZE: u32 = 64;
const MASK_LEN: usize = (LOGO_MASK_SIZE * LOGO_MASK_SIZE) as usize;
pub const BRIM_ICON_SIZE: u32 = 128;

const BRIM_ICON_128_PNG: &[u8] = include_bytes!("../../../assets/brand/brim-icon-128.png");
const BRIM_MARK_64_PNG: &[u8] = include_bytes!("../../../assets/brand/brim-mark-64.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogoTone {
    Primary,
    Muted,
}

fn embedded_logo_png(provider: ProviderId) -> &'static [u8] {
    match provider {
        ProviderId::Antigravity => include_bytes!("../../../assets/logos/antigravity.png"),
        ProviderId::NineRouter => include_bytes!("../../../assets/logos/nine_router.png"),
        ProviderId::ClaudeCode => include_bytes!("../../../assets/logos/claude_code.png"),
        ProviderId::Codex => include_bytes!("../../../assets/logos/codex.png"),
        ProviderId::Cursor => include_bytes!("../../../assets/logos/cursor.png"),
        ProviderId::GitHubCopilot => include_bytes!("../../../assets/logos/github_copilot.png"),
        ProviderId::Kiro => include_bytes!("../../../assets/logos/kiro.png"),
        ProviderId::Zai => include_bytes!("../../../assets/logos/zai.png"),
        ProviderId::Grok => include_bytes!("../../../assets/logos/grok.png"),
        ProviderId::Devin => include_bytes!("../../../assets/logos/devin.png"),
        ProviderId::CommandCode => include_bytes!("../../../assets/logos/command_code.png"),
        ProviderId::TokenHarbor => include_bytes!("../../../assets/logos/token_harbor.png"),
        ProviderId::LocalActivity => include_bytes!("../../../assets/logos/local_activity.png"),
        ProviderId::OpenRouter => include_bytes!("../../../assets/logos/openrouter.png"),
        ProviderId::GeminiCli => include_bytes!("../../../assets/logos/gemini_cli.png"),
    }
}

pub struct LogoAtlas {
    masks: HashMap<ProviderId, Vec<u8>>,
    brim_mark_mask: Vec<u8>,
    brim_icon_pbgra: Vec<u8>,
}

impl LogoAtlas {
    pub fn load(wic: &IWICImagingFactory) -> Result<Self, String> {
        let mut masks = HashMap::with_capacity(ProviderId::ALL.len());
        for provider in ProviderId::ALL {
            let png = embedded_logo_png(provider);
            let alpha_mask = unsafe { decode_png_alpha_mask(wic, png, LOGO_MASK_SIZE)? };
            masks.insert(provider, alpha_mask);
        }
        let brim_mark_mask =
            unsafe { decode_png_alpha_mask(wic, BRIM_MARK_64_PNG, LOGO_MASK_SIZE)? };
        let brim_icon_pbgra =
            unsafe { decode_png_pbgra(wic, BRIM_ICON_128_PNG, BRIM_ICON_SIZE)? };
        Ok(Self {
            masks,
            brim_mark_mask,
            brim_icon_pbgra,
        })
    }

    pub fn mask(&self, provider: ProviderId) -> Option<&[u8]> {
        self.masks.get(&provider).map(|v| v.as_slice())
    }

    pub fn brim_mark(&self) -> &[u8] {
        &self.brim_mark_mask
    }

    pub fn brim_icon_pbgra(&self) -> &[u8] {
        &self.brim_icon_pbgra
    }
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

unsafe fn decode_png_alpha_mask(
    wic: &IWICImagingFactory,
    png: &[u8],
    expected_size: u32,
) -> Result<Vec<u8>, String> {
    let pbgra = decode_png_pbgra(wic, png, expected_size)?;
    Ok(pbgra.chunks_exact(4).map(|px| px[3]).collect())
}

#[derive(Default)]
pub struct LogoBitmapCache {
    bitmaps: HashMap<(ProviderId, bool, LogoTone), ID2D1Bitmap>,
    brim_marks: HashMap<bool, ID2D1Bitmap>,
    brim_app_icon: Option<ID2D1Bitmap>,
}

impl LogoBitmapCache {
    pub fn clear(&mut self) {
        self.bitmaps.clear();
        self.brim_marks.clear();
        self.brim_app_icon = None;
    }

    unsafe fn create_tinted_bitmap(
        rt: &ID2D1RenderTarget,
        mask: &[u8],
        dim: u32,
        color: ColorRgba,
        label: &str,
    ) -> Result<ID2D1Bitmap, String> {
        let mut pbgra = vec![0u8; (dim * dim * 4) as usize];
        for (idx, &mask_a) in mask.iter().enumerate() {
            let a_f = (mask_a as f32 / 255.0) * color.a.clamp(0.0, 1.0);
            let a_u8 = (a_f * 255.0).round().clamp(0.0, 255.0) as u8;
            let b_u8 = (color.b * a_f * 255.0).round().clamp(0.0, 255.0) as u8;
            let g_u8 = (color.g * a_f * 255.0).round().clamp(0.0, 255.0) as u8;
            let r_u8 = (color.r * a_f * 255.0).round().clamp(0.0, 255.0) as u8;

            let off = idx * 4;
            pbgra[off] = b_u8;
            pbgra[off + 1] = g_u8;
            pbgra[off + 2] = r_u8;
            pbgra[off + 3] = a_u8;
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        rt.CreateBitmap(
            D2D_SIZE_U {
                width: dim,
                height: dim,
            },
            Some(pbgra.as_ptr() as *const _),
            dim * 4,
            &props,
        )
        .map_err(|e| format!("CreateBitmap({label}): {e}"))
    }

    pub unsafe fn get_or_create_bitmap(
        &mut self,
        rt: &ID2D1RenderTarget,
        atlas: &LogoAtlas,
        provider: ProviderId,
        is_dark: bool,
        tone: LogoTone,
        color: ColorRgba,
    ) -> Result<ID2D1Bitmap, String> {
        let key = (provider, is_dark, tone);
        if let Some(existing) = self.bitmaps.get(&key) {
            return Ok(existing.clone());
        }
        let mask = atlas
            .mask(provider)
            .ok_or_else(|| format!("Missing logo mask for {:?}", provider))?;
        let bmp = Self::create_tinted_bitmap(
            rt,
            mask,
            LOGO_MASK_SIZE,
            color,
            &format!("{:?}", provider),
        )?;
        self.bitmaps.insert(key, bmp.clone());
        Ok(bmp)
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_provider_logo(
        &mut self,
        rt: &ID2D1RenderTarget,
        atlas: &LogoAtlas,
        provider: ProviderId,
        is_dark: bool,
        tone: LogoTone,
        color: ColorRgba,
        cx: f32,
        cy: f32,
        size: f32,
        opacity: f32,
    ) -> Result<(), String> {
        let bmp = self.get_or_create_bitmap(rt, atlas, provider, is_dark, tone, color)?;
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
            opacity.clamp(0.0, 1.0),
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_brim_mark(
        &mut self,
        rt: &ID2D1RenderTarget,
        atlas: &LogoAtlas,
        is_dark: bool,
        color: ColorRgba,
        cx: f32,
        cy: f32,
        size: f32,
        opacity: f32,
    ) -> Result<(), String> {
        let bmp = if let Some(b) = self.brim_marks.get(&is_dark) {
            b.clone()
        } else {
            let created = Self::create_tinted_bitmap(
                rt,
                atlas.brim_mark(),
                LOGO_MASK_SIZE,
                color,
                "brim_mark",
            )?;
            self.brim_marks.insert(is_dark, created.clone());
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
            opacity.clamp(0.0, 1.0),
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        Ok(())
    }

    pub unsafe fn draw_brim_app_icon(
        &mut self,
        rt: &ID2D1RenderTarget,
        atlas: &LogoAtlas,
        cx: f32,
        cy: f32,
        size: f32,
        opacity: f32,
    ) -> Result<(), String> {
        let bmp = if let Some(b) = &self.brim_app_icon {
            b.clone()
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
                        width: BRIM_ICON_SIZE,
                        height: BRIM_ICON_SIZE,
                    },
                    Some(atlas.brim_icon_pbgra().as_ptr() as *const _),
                    BRIM_ICON_SIZE * 4,
                    &props,
                )
                .map_err(|e| format!("CreateBitmap(brim_icon): {e}"))?;
            self.brim_app_icon = Some(created.clone());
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
            opacity.clamp(0.0, 1.0),
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };

    #[test]
    fn all_15_official_logos_decode_non_empty() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let atlas = LogoAtlas::load(&wic).unwrap();
            assert_eq!(ProviderId::ALL.len(), 15);
            for provider in ProviderId::ALL {
                let mask = atlas.mask(provider).expect("provider mask exists");
                assert_eq!(mask.len(), MASK_LEN);
                let lit = mask.iter().filter(|&&a| a > 64).count();
                assert!(
                    lit > 100,
                    "Provider {:?} decoded with too few non-transparent pixels: {lit}",
                    provider
                );
            }
            assert_eq!(atlas.brim_mark().len(), MASK_LEN);
            assert!(atlas.brim_mark().iter().filter(|&&a| a > 64).count() > 80);
            assert_eq!(
                atlas.brim_icon_pbgra().len(),
                (BRIM_ICON_SIZE * BRIM_ICON_SIZE * 4) as usize
            );
            assert!(
                atlas
                    .brim_icon_pbgra()
                    .chunks_exact(4)
                    .filter(|px| px[3] > 64)
                    .count()
                    > 1000
            );
        }
    }
}
