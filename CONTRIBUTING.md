# Contributing to Skive

Thanks for contributing to **Skive** across Windows and macOS.

## Repository Layout

| Path | Purpose |
| --- | --- |
| `crates/skive-core` | Cross-platform quota engine, native HTTP client, 15 provider adapters, 4-tier Antigravity discovery, encrypted vault, `ledger`, `advisor`, `mcp`, `status_cache`, and shared UI primitives |
| `crates/skive-cli` | Headless CLI, stdio MCP server, routing advisor, preflight checks, shell hooks, vault export/import, localhost SSE server, and macOS JSON bridge |
| `crates/skive-win` | Zero-WARP native Windows Win32 GDI/DIB + DirectWrite dynamic notch (`skive.exe`) |
| `crates/skive-installer` | Native Windows installer & uninstaller (`skive-setup.exe`) with legacy Brim takeover |
| `macos/` | Native SwiftUI + AppKit `NSPanel` macOS menu bar client (`SkiveMac`) |
| `assets/` | Precision geometric brand assets (`SVG`/`PNG`/`ICO`/`RC`) and `64x64` white-alpha provider logo masks |
| `scripts/` | Installer, packaging, chart, and asset generators |
| `benchmarks/` | Reproducible Windows x64 cold-idle benchmark harness and methodology |
| `docs/` | Architecture and provider contract documentation |
| `web/` | Vite + TypeScript showcase and `/docs` site |

## Prerequisites

### Windows (`x86_64-pc-windows-msvc`)
- Rust toolchain (`stable`) with `x86_64-pc-windows-msvc`
- Visual Studio C++ Build Tools (Desktop development with C++ + Windows 10/11 SDK)
- Node.js 20+ (for `web/` and asset generator scripts)

### macOS (`arm64` / `x86_64`, macOS 13+)
- Xcode 15+ or Xcode Command Line Tools (`swift` 5.10+)
- Rust toolchain (`stable`) with `aarch64-apple-darwin` and `x86_64-apple-darwin` targets

## Build & Test Commands

### Windows PowerShell
```powershell
cargo test --workspace
cargo build --release --workspace
cargo build --release --bin skive --features proof

# Render deterministic UI proofs (requires --features proof)
.\target\release\skive.exe --render-proof proofs-local

# Verify CLI registry & diagnostics
.\target\release\skive-cli.exe providers --json
.\target\release\skive-cli.exe doctor
```

### macOS
```bash
cargo test -p skive-core -p skive-cli
cargo build --release -p skive-cli

cd macos
swift test
swift build -c release
```

### Web Showcase & Docs
```bash
cd web
npm ci
npm run typecheck
npm run build
```

## Adding or Updating a Provider

1. Add or update the variant in `crates/skive-core/src/model.rs` (`ProviderId`, `supported_windows()`, `subtitle_hint()`).
2. Implement `UsageProvider` in `crates/skive-core/src/providers/<slug>.rs`, wire it in `mod.rs` and `registry.rs`, and obey `RefreshManager` policies:
   - Bound all network requests with native HTTP client timeouts (never hang indefinitely).
   - On HTTP `429`, honor `Retry-After` via `parse_retry_after` and call `mgr.record_rate_limited(...)`.
   - On HTTP `401` / `403` / revoked tokens, call `mgr.record_auth_failure(...)` so stale snapshots clear immediately.
   - On transient failures, call `mgr.record_transient_failure(...)` to preserve last-known-good windows as `FreshnessState::Stale`.
3. Add a `64x64` white-alpha mask at `assets/logos/<slug>.png` plus its SVG source at `assets/logos/svg/<slug>.svg` and document attribution in `assets/logos/ATTRIBUTION.md`.
4. Add unit tests covering parsing, missing fields, and error mapping, and update [`docs/provider-contracts.md`](./docs/provider-contracts.md).

## Engineering Standards

- **Zero secrets or personal paths:** Never commit API keys, OAuth client secrets, usernames, or machine-specific paths in code, fixtures, or docs.
- **Zero-WARP Windows surface:** Keep `skive-win` free of Direct2D/WARP and WebView dependencies. Use GDI/DIB + DirectWrite glyphs only.
- **Focus-safe & idle-quiet:** Never steal foreground focus (`WS_EX_NOACTIVATE` / `MA_NOACTIVATE` on Windows; `.nonactivatingPanel` on macOS) and kill animation timers immediately once settled.
- **Tabular numerals:** Align numeric quota figures with `tnum` / `.monospacedDigit()` without forcing monospace across UI prose.
- **Verify proof output:** After visual or layout changes, compile `skive --features proof`, run `--render-proof`, and inspect all 8 PNG outputs.

## Pull Request Checklist

- [ ] `cargo test --workspace` passes (Windows) or `cargo test -p skive-core -p skive-cli` + `swift test` pass (macOS)
- [ ] `skive-cli providers --json` outputs valid JSON for all 15 providers
- [ ] `web/` passes `npm run typecheck && npm run build` when web or doc files changed
- [ ] Docs (`README.md`, `docs/architecture.md`, `docs/provider-contracts.md`) match shipped flags and behavior
- [ ] Zero secrets, personal usernames, or local machine paths introduced
