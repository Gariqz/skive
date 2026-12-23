//! Embedded 64x64 4-bit RLE provider logo masks — zero WIC, zero PNG decoding,
//! zero COM, zero persistent heap retention.

use crate::logo_masks::{self, LOGO_DIM, LOGO_PIXELS};
use crate::sdf::Canvas;
use skive_core::model::ProviderId;
use skive_core::ui::theme::ColorRgba;

pub fn encoded_mask(provider: ProviderId) -> &'static [u8] {
    match provider {
        ProviderId::Antigravity => logo_masks::ANTIGRAVITY,
        ProviderId::NineRouter => logo_masks::NINE_ROUTER,
        ProviderId::ClaudeCode => logo_masks::CLAUDE_CODE,
        ProviderId::Codex => logo_masks::CODEX,
        ProviderId::Cursor => logo_masks::CURSOR,
        ProviderId::GitHubCopilot => logo_masks::GITHUB_COPILOT,
        ProviderId::Kiro => logo_masks::KIRO,
        ProviderId::Zai => logo_masks::ZAI,
        ProviderId::Grok => logo_masks::GROK,
        ProviderId::Devin => logo_masks::DEVIN,
        ProviderId::CommandCode => logo_masks::COMMAND_CODE,
        ProviderId::TokenHarbor => logo_masks::TOKEN_HARBOR,
        ProviderId::LocalActivity => logo_masks::LOCAL_ACTIVITY,
        ProviderId::OpenRouter => logo_masks::OPENROUTER,
        ProviderId::GeminiCli => logo_masks::GEMINI_CLI,
    }
}

/// Decodes a 4-bit RLE mask into a stack-allocated 4 KB buffer (`LOGO_PIXELS`).
pub fn decode_mask_into(encoded: &[u8], out: &mut [u8; LOGO_PIXELS]) -> usize {
    let mut pos = 0usize;
    for &byte in encoded {
        let run = ((byte >> 4) as usize) + 1;
        let alpha8 = (byte & 0x0F) * 17;
        let end = (pos + run).min(LOGO_PIXELS);
        out[pos..end].fill(alpha8);
        pos = end;
        if pos >= LOGO_PIXELS {
            break;
        }
    }
    pos
}

/// Draws a provider logo directly into `canvas` with zero heap allocation.
pub fn draw_provider_logo(
    canvas: &mut Canvas<'_>,
    provider: ProviderId,
    cx: f32,
    cy: f32,
    size: f32,
    col: ColorRgba,
    opacity: f32,
) {
    let mut buf = [0u8; LOGO_PIXELS];
    decode_mask_into(encoded_mask(provider), &mut buf);
    canvas.blit_alpha_mask(&buf, LOGO_DIM, cx, cy, size, col, opacity);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_15_provider_rle_masks_decode_cleanly() {
        assert_eq!(ProviderId::ALL.len(), 15);
        for provider in ProviderId::ALL {
            let mut buf = [0u8; LOGO_PIXELS];
            let written = decode_mask_into(encoded_mask(provider), &mut buf);
            assert_eq!(
                written, LOGO_PIXELS,
                "Provider {:?} decoded unexpected length {written}",
                provider
            );
            let lit = buf.iter().filter(|&&a| a > 64).count();
            assert!(
                lit > 100,
                "Provider {:?} decoded too few lit pixels: {lit}",
                provider
            );
        }
    }
}
