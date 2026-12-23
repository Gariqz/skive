# Skive Architecture

Skive isolates all quota fetching, 4-tier credential discovery, encrypted storage, usage ledger math, routing advice, MCP stdio transport, and UI layout primitives inside a single Rust core crate (`skive-core`), paired with native OS hosts on Windows (`skive-win` zero-WARP Win32) and macOS (`SkiveMac` SwiftUI + AppKit via `skive-cli`).

```mermaid
flowchart TB
    subgraph Core["skive-core (Rust Library)"]
        Model["model.rs — ProviderId (15), QuotaWindow, FreshnessState, Pace Math"]
        Http["http.rs — Zero-Dep Native HTTP Client (bounded timeouts)"]
        Providers["providers/* — UsageProvider Trait & Scoped Parallel RefreshManager"]
        Auth["auth_discovery.rs, sqlite_vscdb.rs & crypto_store.rs — 4-Tier Auth, DPAPI, Keychain, Portable Vault"]
        Guard["advisor.rs, ledger.rs, mcp.rs & status_cache.rs — Routing, Sparklines, MCP, Local SSE"]
        Config["config.rs — AppConfig, ProviderPref, Alerts, Placement, Hotkey"]
        UIPrimitives["ui/* — Layout Geometry, ThemePalette, Cubic-Bezier Motion & HoverIntent"]
    end

    subgraph Windows["Windows Native Host (skive-win)"]
        WinMain["skive.exe — Layered Win32 Popup (WS_EX_NOACTIVATE, HTTRANSPARENT)"]
        GDI["Win32 GDI/DIB + DirectWrite (tnum) -> Dynamic DIB -> UpdateLayeredWindow (Zero-WARP)"]
        Proof["--features proof -> 8 Deterministic Proof PNGs"]
    end

    subgraph Bridge["Cross-Platform CLI & Agent Guard (skive-cli)"]
        CLI["skive-cli — snapshot | providers | config | doctor | mcp | advisor | preflight | hooks | serve | accounts"]
    end

    subgraph macOS["macOS Native Host (SkiveMac SwiftPM)"]
        Menu["MenuBarController — NSStatusItem, NSTrackingArea Hover, Context Menu"]
        Panel["FloatingPanelController — Non-Activating NSPanel & Startup Splash"]
        SwiftViews["SwiftUI Views — Overview, Settings, Sparklines, Alert Badges"]
        SwiftBridge["CoreBridge & SkiveStore — Process Subprocess + LaunchAgentManager"]
    end

    Model --> Providers
    Http --> Providers
    Auth --> Providers
    Config --> Providers
    Providers --> Guard
    Model --> UIPrimitives
    Config --> UIPrimitives

    Core --> WinMain
    UIPrimitives --> GDI
    GDI --> Proof

    Core --> CLI
    CLI -->|"JSON over stdout"| SwiftBridge
    SwiftBridge --> Menu
    SwiftBridge --> Panel
    Panel --> SwiftViews
```

## Module Map

| Component | Target / Language | Responsibility |
| --- | --- | --- |
| `crates/skive-core` | Rust library | 15 `UsageProvider` adapters, native HTTP client, `RefreshManager`, 4-tier Antigravity auth, DPAPI/Keychain/portable vault, `ledger`, `advisor`, `mcp`, `status_cache`, `ThemePalette`, `MotionState`, `HoverIntent` |
| `crates/skive-cli` | Rust binary (`skive-cli`) | Headless CLI, JSON bridge, stdio MCP server, routing advisor, preflight checks, prompt hooks, vault export/import, localhost SSE server |
| `crates/skive-win` | Rust Windows binary (`skive.exe`) | Borderless layered Win32 notch window, zero-WARP GDI/DIB + DirectWrite renderer, tray icon/menu, loopback OAuth helper, optional `--features proof` exporter |
| `crates/skive-installer` | Rust Windows binary (`skive-setup.exe`) | Custom installer & uninstaller with PNG-compressed icon, SHA-256 verification, and graceful legacy Brim takeover |
| `macos/` (`SkiveMac`) | Swift 5.10 executable (`Skive`) | macOS 13+ menu bar `NSStatusItem` & non-activating `NSPanel`, `CoreBridge`, `LaunchAgentManager` |
| `assets/` | SVG / PNG / ICO / RC | Diagonal-bevel Skive mark, `10.3 KB` PNG-compressed `skive.ico`, `64x64` white-alpha provider masks |
| `scripts/` | PowerShell / Shell / Node.js | Cross-platform installers, universal `.dmg` packager, chart/DMG/logo generators |
| `web/` | Vite + TypeScript + Three.js + GSAP/Lenis | Showcase site, 15-provider explorer, benchmark viewer, and `/docs` reader |

## 1. Zero-WARP Windows Rendering Pipeline (`skive-win`)

In `v0.3.0`, the notch window initialized Direct2D, WIC, and D3D11/WARP graphics libraries even while idle. **Skive v0.4.0** strips Direct2D/WARP and WebView dependencies from `skive-win` completely:
1. **Non-Activating Layered Popup:** `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` with `WM_MOUSEACTIVATE -> MA_NOACTIVATE` keeps focus in your editor or terminal.
2. **Win32 DIB + DirectWrite Glyphs:** Renders crisp shapes and tabular figures (`DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES`) into a tightly sized DIB buffer and commits premultiplied pixels via `UpdateLayeredWindow(..., ULW_ALPHA)`.
3. **Click-Through Silhouette & Fullscreen Hide:** `WM_NCHITTEST` returns `HTTRANSPARENT` outside the active notch/panel; event-driven `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` hides the notch during monitor-filling fullscreen windows with zero polling timers.
4. **Zero-Idle-CPU Timer Discipline:** Animation ticks run solely while splash, morph, spinner, or hover-intent debounce is active and stop immediately once settled.
5. **Proof Pipeline (`--features proof`):** Release builds keep proof rendering gated behind Cargo feature `proof` so everyday binaries stay lean; CI builds `cargo build --release --bin skive --features proof` and verifies all 8 PNGs (`00-skive-splash-dark.png`, `00-skive-splash-light.png`, `01-notch-collapsed-dark.png`, `02-island-expanded-dark.png`, `03-island-expanded-light.png`, `04-island-settings-providers.png`, `04b-island-settings-behavior.png`, `05-island-states-stale-signedout.png`).

## 2. Active Agent Guard Subsystems

- **Local Usage Ledger (`ledger.rs`):** Appends compact timestamped quota samples locally to compute hourly burn rate, depletion ETA, and sparkline series without external telemetry.
- **Best Pool Routing Advisor (`advisor.rs`):** Evaluates remaining percentage, window duration, burn velocity, and freshness across enabled pools for task weights `light`, `medium`, and `heavy`, returning ranked recommendations and `PreFlightVerdict` (`allow`, `soft_brake`, `switch_recommended`).
- **Stdio MCP Server (`mcp.rs`):** Zero-dependency JSON-RPC over stdin/stdout so agentic IDEs (Claude Code, OpenCode, T3 Code, Cursor) query quota headroom and preflight verdicts without opening any TCP port.
- **Status Cache & Local SSE Feed (`status_cache.rs`):** Persists the latest normalized snapshot to `status.json` for sub-millisecond shell prompt hooks (`starship`, `oh-my-posh`, `tmux`, `claude-code`, `opencode`) and optionally serves `127.0.0.1:17840` SSE streams via `skive-cli serve`.

## 3. Configuration & Encrypted Credential Storage

### Paths (`AppConfig`)
- Override directory via `SKIVE_DATA_DIR` (legacy `BRIM_DATA_DIR` respected when `SKIVE_DATA_DIR` is unset).
- **Windows:** `%LOCALAPPDATA%\Skive\config.json` (one-time migration from `%LOCALAPPDATA%\Brim\config.json` and earlier `%LOCALAPPDATA%\AIUsageIsland\config.json`).
- **macOS:** `~/Library/Application Support/Skive/config.json`.
- **Linux / other Unix:** `$XDG_CONFIG_HOME/skive/config.json` or `~/.config/skive/config.json`.
- Atomic temp-file-and-rename writes guarantee crash-safe configs across concurrent UI and CLI edits.
- Defaults include `alert_low_pct = 15`, `alert_pace_multiplier = 1.5`, `global_hotkey = "Ctrl+Shift+Space"`, `monitor_target = "primary"`, `local_api_port = 17840`, and `nine_router_url = "http://127.0.0.1:20128"`.

### Credential Vault (`AccountsStore`)
- **Windows:** DPAPI (`CryptProtectData` / `CRYPTPROTECT_UI_FORBIDDEN`) in `%LOCALAPPDATA%\Skive\accounts.dpapi` (auto-migrates `%LOCALAPPDATA%\Brim\accounts.dpapi`).
- **macOS:** Login Keychain service `dev.gariqz.skive.accounts` (account `antigravity`), with atomic `0600` file fallback.
- **Cross-Machine Export/Import:** `skive-cli accounts export <file> --passphrase-env <VAR>` and `import <file> --passphrase-env <VAR>` use passphrase-encrypted envelopes read strictly from environment variables.

## 4. macOS Native Shell (`SkiveMac`)

- **Menu Bar Controller:** Variable-length `NSStatusItem` with the diagonal-bevel Skive template mark and pinned quota percentages, hover-to-expand (`280 ms`), and quick context menu.
- **Non-Activating Floating Panel:** Borderless `.nonactivatingPanel` at `.statusBar` level spanning all Spaces with hardware notch clearance (`NSScreen.safeAreaInsets.top`).
- **Zero-CPU Idle Teardown:** Collapsing unmounts the SwiftUI hosting view and cancels timers and monitors immediately.
- **Subprocess Bridge (`CoreBridge`):** Resolves `skive-cli` (`SKIVE_CLI_PATH`, bundle `Contents/MacOS/skive-cli`, sibling dir, `~/.local/bin/skive-cli`, `/usr/local/bin/skive-cli`, `/opt/homebrew/bin/skive-cli`, `target/{release,debug}/skive-cli`).
- **Launch at Login:** Manages `~/Library/LaunchAgents/dev.gariqz.skive.plist`.

## 5. Motion, Hover Intent & Pace Math

- **Easing (`ease_out_expo_quint`):** `cubic-bezier(0.22, 1.0, 0.36, 1.0)` over `180 ms` for panel morphs and `140 ms` for segmented toggles; instant snap when reduced-motion is enabled.
- **Hover Intent:** `160 ms` enter debounce (`280 ms` macOS status item) and `260 ms` leave grace.
- **Elapsed-Time Pace & Exhaustion ETA:** Computes `(now - (resets_at - window_secs)) / window_secs` (inverted in `Left` mode) and flags depletion ETA strictly on `<= 24h` windows after `used_percent >= 5%` and `elapsed_secs >= 60s`.
