# Skive — Design Spec & Tokens

## Brand Identity (`Skive`)

- **Name:** `Skive` — slicing a razor-thin layer off the top edge of the display.
- **Signature Mark (`assets/brand/skive-mark.svg`, `assets/brand/skive-app-icon.svg`, `assets/brand/skive.ico`):**
  - Crisp **diagonal-bevel bar silhouette** (`slope -0.5` along `x = 62 - 0.5 * y` on a `64x64` viewBox) sliced cleanly with **3 calibrated gauge ticks** below the primary top datum bar.
  - Accent tick rendered in `#22D3EE` on obsidian `#090B0E` (dark) / `#F4F7FA` (light), framed by a 1 px machined border (`#26303D`) and zero glow, zero purple gradients, and zero organic blobs.
  - `skive.ico` packs 7 PNG-compressed frames (`16`, `24`, `32`, `48`, `64`, `128`, `256` px) into `10.3 KB`.
- **Startup Splash Screen:** Compact centered instrument plate displaying the Skive icon, `"Skive"`, version metadata, and linear progress capsule, transitioning smoothly into the top-edge notch.

## Direction

- **Product:** Zero-WARP native top-edge AI coding quota monitor and active agent router for Windows (`skive.exe`, Win32 GDI/DIB + DirectWrite) and macOS (`SkiveMac`, SwiftUI + AppKit `NSPanel`).
- **Character:** `precise, quiet, industrial`.
- **World:** Machined obsidian hardware instrument anchored flush to the top screen edge (`#090B0E` dark / `#F4F7FA` light), crisp 1 px perimeter hairlines, single calibrated cyan precision accent (`#22D3EE`).
- **Moments:**
  1. Compact `28-30 px` top-edge notch morphing smoothly (`cubic-bezier(0.22, 1, 0.36, 1)`, 180 ms) into a `392 px` 2-column telemetry deck.
  2. Tabular quota readouts (`58% left`) paired with slim capsule tracks, **Elapsed-Time Pace Ticks**, and sparkline depletion trends sourced from the local usage ledger.

## Spacing & Geometry (4 px Grid)

- Spacing scale: `4, 8, 12, 16, 20, 24` px.
- Collapsed notch height: `workArea.top` clamped `[24, 36]` px (`28 px` default on 96 DPI; hardware notch safe area on notched MacBooks).
- Collapsed notch width: dynamic `[124, 290]` px (`156 px` fallback when no windows pinned).
- Expanded deck width: `392 px` (`372 px` content width inside `10 px` outer inset padding).
- Expanded max height: `588 px` (scrolls smoothly inside Overview & Settings).
- Nested radii:
  - Outer shell bottom radius: `22 px` (`10 px` top concave ear fillet in `NotchTopCenter`).
  - Inner cards & containers: `16-18 px`.
  - Segmented controls, switches, and capsules: `radius = height / 2`.
  - Meter tracks: `4.5 px` tall (`2.25 px` radius).

## Color Tokens

### Dark (Default)

| Role | Value | Usage |
| --- | --- | --- |
| Obsidian Canvas / Notch | `#090B0E` | Primary background and collapsed top-edge notch |
| Elevated Surface | `#0F1318` | Cards, panels, chart frames |
| Raised Surface | `#151A22` | Interactive pills, rows, hover steps |
| Machined Hairline | `#242C37` / `#FFFFFF` @ 10% | Crisp 1 px structural borders |
| Primary / Secondary / Muted Ink | `#F4F7FA` / `#A8B1BE` / `#7E8898` | Label hierarchy (`>= 4.5:1` contrast) |
| Precision Accent (Cyan) | `#22D3EE` | Active mark tick, healthy telemetry, focus indicators |
| Healthy / Caution / Critical | `#22D3EE` / `#F59E0B` / `#EF4444` | `<60%` / `60-84.9%` / `>=85%` used thresholds |

### Light

| Role | Value |
| --- | --- |
| Canvas / Notch | `#F4F7FA` |
| Card / Elevated | `#FFFFFF` |
| Border Hairline | `#D2DAE3` |
| Primary / Secondary / Muted Ink | `#090B0E` / `#4D5766` / `#636E7E` |
| Precision Accent / Text | `#0891B2` / `#0E7490` |
| Caution / Critical | `#D97706` / `#DC2626` |

## Typography

- **Windows:** `Segoe UI Variable Display` / `Segoe UI Variable Text` rendered via DirectWrite with explicit `DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES` (`tnum`).
- **macOS:** `SF Pro Display` / `SF Pro Text` with `.monospacedDigit()`.
- **Web (`web/`):** Self-hosted `Geist Variable` for interface prose and `Geist Mono Variable` strictly for commands, SHA-256 digests, paths, and numeric specs.

## Platform Surface Discipline

- **Zero-WARP Windows (`skive-win`):** Direct2D, WIC, and WebView dependencies are removed from the notch binary; pixels render into a tightly sized DIB buffer and present via `UpdateLayeredWindow(..., ULW_ALPHA)`.
- **Zero-Activation Focus Discipline:** `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` with `MA_NOACTIVATE` and `HTTRANSPARENT` outside the silhouette on Windows; `.nonactivatingPanel` on macOS.
- **Hover Intent & Reduced Motion:** `160 ms` enter debounce, `260 ms` leave grace, instant snap when OS reduced-motion is enabled.
