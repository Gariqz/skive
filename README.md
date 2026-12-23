<p align="center">
  <img src="./assets/brand/skive-app-icon.svg" width="84" height="84" alt="Skive logo" />
</p>

<h1 align="center">Skive</h1>

<p align="center">
  Native Windows and macOS top-edge AI coding quota monitor with active agent routing
</p>

<p align="center">
  <a href="https://github.com/Gariqz/skive/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/Gariqz/skive/ci.yml?branch=main&label=CI&logo=github" alt="CI status" />
  </a>
  <a href="https://github.com/Gariqz/skive/releases">
    <img src="https://img.shields.io/github/v/release/Gariqz/skive?include_prereleases&label=Release&color=0891B2" alt="Latest release" />
  </a>
  <a href="https://skive-app.pages.dev">
    <img src="https://img.shields.io/badge/Site-skive--app.pages.dev-22D3EE" alt="Skive Site" />
  </a>
  <a href="#setup">
    <img src="https://img.shields.io/badge/Windows-x64%20Zero--WARP-090B0E" alt="Windows x64 Zero-WARP" />
  </a>
  <a href="#setup">
    <img src="https://img.shields.io/badge/macOS-13%2B%20Universal-090B0E" alt="macOS 13+ Universal" />
  </a>
  <a href="./LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-0891B2" alt="MIT License" />
  </a>
</p>

<p align="center">
  <a href="https://skive-app.pages.dev">Website</a> ·
  <a href="https://skive-app.pages.dev/docs">Docs</a> ·
  <a href="#engineering-differentiators">Architecture Highlights</a> ·
  <a href="#hardware-benchmarks">Benchmarks</a> ·
  <a href="#supported-providers">Providers (15)</a> ·
  <a href="#agent-guard">Active Agent Guard</a> ·
  <a href="#setup">Setup</a> ·
  <a href="#migration-from-brim">Migrate from Brim</a> ·
  <a href="#development">Development</a>
</p>

**Skive** (`v0.4.0`, renamed from Brim) anchors along the top edge of your primary display—a **0.79 MB** zero-WARP dynamic notch on Windows or a non-activating `NSPanel` menu bar deck on macOS—tracking session pools, weekly caps, reset countdowns, and burn-rate pace across **15 AI coding providers** without stealing keyboard focus or idling on browser runtimes.

<p align="center">
  <img src="./.github/readme/01-notch-collapsed-dark.png" width="380" alt="Skive collapsed top-edge notch" />
</p>
<p align="center">
  <img src="./.github/readme/02-island-expanded-dark.png" width="390" alt="Skive expanded dark deck with Best Pool badge and sparklines" />
  &nbsp;&nbsp;
  <img src="./.github/readme/03-island-expanded-light.png" width="390" alt="Skive expanded light deck in Used mode" />
</p>

---

<a id="engineering-differentiators"></a>

## Engineering Differentiators

### 1. Zero-WARP Native Win32 / Swift Architecture
Earlier `v0.3.0` builds initialized Direct2D, WIC, and D3D11/WARP surfaces for the live notch window. In **Skive v0.4.0**, both Direct2D/WARP and WebView overhead are gone:
- **Windows (`skive.exe`):** Pure Win32 GDI/DIB surface compositing paired with DirectWrite tabular glyphs (`tnum`), `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, click-through `HTTRANSPARENT` margins, dynamic surface shrinking to the exact silhouette, and `0%` steady-state idle CPU when settled.
- **macOS (`SkiveMac`):** Native SwiftUI + AppKit `.nonactivatingPanel` (`NSPanel`) over `skive-cli` JSON stdout. Collapsing releases the SwiftUI hosting view and stops timers immediately.
- **PNG-Compressed Multi-Size Icon:** `assets/brand/skive.ico` encodes 16/24/32/48/64/128/256 px frames as PNG chunks (`10.3 KB` total vs `85.3 KB` uncompressed BMPs previously).

### 2. Active Agent Guard (`skive-cli`)
Passive widgets only tell you after a session hits `0%`. Skive exposes live quota intelligence to coding agents and shell prompts:
- **Stdio MCP Server (`skive-cli mcp`):** Zero-dependency JSON-RPC server over stdio for Claude Code, OpenCode, T3 Code, and Cursor.
- **Best Pool Routing Advisor (`advisor` / `preflight`):** Scores available quota windows for `--weight light|medium|heavy` tasks and returns `allow`, `soft_brake`, or `switch_recommended` verdicts.
- **Prompt & Status Integrations (`hooks install`):** Writes or prints ready-to-use snippets for `claude-code`, `opencode`, `starship`, `oh-my-posh`, and `tmux`.
- **Local Ledger, Sparklines & Threshold Alerts:** Tracks historical burn rate, depletion ETA, and configurable low-quota alerts (`alert_low_pct`, `alert_pace_multiplier`) strictly on disk.
- **Zero-Latency Status Feed (`status.json` + optional SSE):** Reads cached snapshots instantly and exposes an optional localhost-only HTTP/SSE server via `skive-cli serve --port 17840 --interval-secs 300`.

### 3. 4-Tier Zero-Config Antigravity Cross-OS Auth
Antigravity quota discovery works out of the box across Windows and macOS without bundling OAuth client secrets:
1. **`agy usage --json` CLI probe:** Queries the local Antigravity CLI when installed.
2. **Native HTTPS/HTTP Language Server Probe:** Detects running `language_server` / `agy` processes and reads `GetUserStatus` over loopback using the session's `--csrf_token`.
3. **Read-Only OS Store & Editor Discovery:** Reads `state.vscdb` (via pure-Rust read-only `SqlitePager` with WAL support), T3 state, macOS Login Keychain, and Windows Credential Manager (`CredReadW`).
4. **Portable Encrypted Vault (`accounts export/import`):** Per-user DPAPI (`accounts.dpapi`) on Windows and Login Keychain on macOS, plus passphrase-encrypted export/import via `skive-cli accounts export <file> --passphrase-env <VAR>` for moving between machines.

---

<a id="hardware-benchmarks"></a>

## Hardware Benchmarks

Measured across `3 × 60 s` unauthenticated cold-idle runs at `500 ms` intervals (`15 s` warmup) on `Windows 11 Pro Build 26200` (`AMD Ryzen 7 9700X`, `31.1 GB RAM`). Every sample tracks the **full recursive Win32 process tree**, including spawned `msedgewebview2.exe` subprocesses. **Skive `v0.4.0`** rows were measured fresh on `2026-12-23T04:00:07Z` and merged transparently with the identical-rig competitor baseline from `2026-12-09T16:06:51Z`.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/readme/bench-memory-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/readme/bench-memory-light.svg" />
    <img src="./.github/readme/bench-memory-dark.svg" alt="Windows x64 idle RAM benchmark chart comparing Skive v0.4.0 against competitors" width="920" />
  </picture>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./.github/readme/bench-footprint-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./.github/readme/bench-footprint-light.svg" />
    <img src="./.github/readme/bench-footprint-dark.svg" alt="Windows x64 disk, download, process, thread, and handle footprint chart" width="920" />
  </picture>
</p>

| App | Stack | Providers | Idle RAM (Priv WS) | P95 WS | Private Commit | Idle CPU (60s) | Startup CPU | Download / Disk | Procs / Threads / Handles |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Skive (Collapsed Idle)** `v0.4.0` | `Rust + Win32 Native (Zero-WARP)` | `15` | **`0.79 MB`** | `1.24 MB` | **`3.18 MB`** | **`0.000%`** | **`62.5 ms`** | **`0.94 MB / 1.84 MB`** | `1 / 9 / 318` |
| **Skive (Expanded Active)** `v0.4.0` | `Rust + Win32 Native (Zero-WARP)` | `15` | **`2.34 MB`** | `2.63 MB` | **`4.60 MB`** | **`0.000%`** | `171.9 ms` | **`0.94 MB / 1.84 MB`** | `1 / 9 / 322` |
| [Quota Usage Monitor](https://github.com/rozsazoltan/quota-usage-monitor) `v2026.10.2` | `Rust + Win32 / WinUI 3` | `7` | `2.13 MB` | `2.22 MB` | `3.02 MB` | `0.003%` | `62.5 ms` | `24.51 MB / 24.51 MB` | `1 / 10 / 276` |
| [Claude Account Switcher](https://github.com/SnlperStripes/claude-account-switcher) `v0.7.0` | `Go Native Tray` | `1 (Claude)` | `2.64 MB` | `2.69 MB` | `46.25 MB` | `0.000%` | `15.6 ms` | `7.71 MB / 7.71 MB` | `1 / 7 / 178` |
| [CodexBar for Windows](https://github.com/dontcallmejames/CodexBar-Windows) `v0.25.8` | `C# / .NET + WinUI 3` | `5` | `30.36 MB` | `31.09 MB` | `85.79 MB` | `0.008%` | `390.6 ms` | `66.03 MB / 167.39 MB` | `1 / 58 / 947` |
| [Costats](https://github.com/fmdz387/costats) `v1.4.6` | `C# / .NET 10 WPF` | `3` | `111.45 MB` | `112.20 MB` | `130.57 MB` | `0.005%` | `1,421.9 ms` | `57.90 MB / 63.35 MB` | `1 / 22 / 784` |
| [Win-CodexBar](https://github.com/nesszer/Win-CodexBar) `v0.70.0` | `Rust + Tauri 2 (WebView2)` | `100+` | `119.47 MB` | `120.09 MB` | `242.47 MB` | `0.016%` | `2,875.0 ms` | `39.13 MB / 39.13 MB` | `8 / 261 / 4,065` |

> **Compared against the prior `v0.3.0` Direct2D/WARP baseline (formerly Brim):** Collapsed Private WS dropped **`10.52 MB → 0.79 MB`** (`-92.5%`), Private Commit dropped **`19.37 MB → 3.18 MB`** (`-83.6%`), Threads dropped **`17 → 9`**, Startup CPU dropped **`500.0 ms → 62.5 ms`** (`8× faster`), ZIP size dropped **`2.60 MB → 0.94 MB`** (`-63.8%`), and installed disk dropped **`5.38 MB → 1.84 MB`** (`-65.8%`).

Full measurement protocol, timer quantization notes, and `-TargetIds` / `-MergeExisting` instructions live in [`benchmarks/METHODOLOGY.md`](./benchmarks/METHODOLOGY.md). Raw data: [`benchmarks/results-windows-x64.json`](./benchmarks/results-windows-x64.json) · [`benchmarks/results-macos-arm64.json`](./benchmarks/results-macos-arm64.json).

### macOS Apple Silicon (`macOS 26.7.3 arm64`)

Measured separately via [`benchmarks/bench-macos.sh`](./benchmarks/bench-macos.sh) using Darwin `libproc_rusage_v2` (`ri_phys_footprint`, Activity Monitor Memory metric) on `Apple M1 (Virtual)` (`3` cores, `7.0 GB` RAM, `Aqua`, `3 × 60 s @ 500 ms`; Skive run `51257225216`, peer run `51251964522`). Cross-OS metrics are never extrapolated against Windows.

| App | Stack (Detected) | Providers | Phys. Footprint (Med / P95) | RSS (Med) | Idle CPU | Startup CPU | P / T | Archive / Bundle (Files) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Skive (Collapsed Idle)** `v0.4.0` | `SwiftUI + AppKit NSPanel + skive-cli` | `15` | **`14.35 MB`** (`14.83`) | **`47.11 MB`** | `0.005%` | `522.7 ms` | `1 / 4` | **`1.82 MB / 4.30 MB`** (`21`) |
| **Skive (Expanded Active)** `v0.4.0` | `SwiftUI + AppKit NSPanel + skive-cli` | `15` | **`21.27 MB`** (`21.33`) | **`63.28 MB`** | `0.035%` | `762.1 ms` | `1 / 5` | **`1.82 MB / 4.30 MB`** (`21`) |
| [AI Usage Menubar](https://github.com/burakgon/ai-usage-menubar) `v0.7.0` | `SwiftUI + AppKit + Sparkle` | Multi | `15.19 MB` (`34.94`) | `75.70 MB` | `0.005%` | `611.6 ms` | `1 / 3` | `4.65 MB / 12.35 MB` (`62`) |
| [OpenUsage](https://github.com/robinebers/openusage) `v0.8.2` | `SwiftUI + AppKit + Sparkle` | Multi | `20.99 MB` (`23.80`) | `103.58 MB` | **`0.003%`** | **`514.0 ms`** | `1 / 5` | `19.88 MB / 54.85 MB` (`125`) |
| [Claude Usage Tracker](https://github.com/hamed-elfayome/Claude-Usage-Tracker) `v3.5.0` | `SwiftUI + AppKit + Sparkle` | `1` | `23.05 MB` (`23.82`) | `89.53 MB` | `0.025%` | `676.2 ms` | `1 / 4` | `10.72 MB / 45.59 MB` (`98`) |
| [CodexBar](https://github.com/steipete/CodexBar) `v0.88.1` | `SwiftUI + AppKit + Sparkle` | Multi | `23.83 MB` (`26.58`) | `101.08 MB` | `0.005%` | `805.4 ms` | `1 / 3` | `84.53 MB / 202.80 MB` (`1,106`) |

- **Technical Report (PDF):** [`Skive-v0.4.0-Benchmark-Methodology.pdf`](./benchmarks/Skive-v0.4.0-Benchmark-Methodology.pdf) · [hosted copy](https://skive-app.pages.dev/benchmarks/Skive-v0.4.0-Benchmark-Methodology.pdf) (`SKV-TR-2026-04`, US Letter black-and-white Times New Roman).

---

<a id="supported-providers"></a>

## Supported Providers (15)

| Provider | Code | Metrics Tracked | Windows Local Auth Source | macOS Local Auth Source |
| --- | --- | --- | --- | --- |
| **Antigravity** | `AG` | Gemini `5h`, Weekly, Argon Weekly, Claude `5h` & Weekly | `agy` CLI, LS HTTPS/HTTP probe, `accounts.dpapi`, `CredReadW`, `state.vscdb`, T3 | `agy` CLI, LS HTTPS/HTTP probe, Keychain `dev.gariqz.skive.accounts` / `gemini`, `state.vscdb`, T3 |
| **Claude Code** | `CC` | `5h` session, Weekly, Sonnet Weekly, Fable Weekly, Extra usage | `%USERPROFILE%\.claude\.credentials.json`, `$CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_OAUTH_TOKEN` | Keychain `Claude Code-credentials`, `~/.claude/.credentials.json`, `CLAUDE_CODE_OAUTH_TOKEN` |
| **Codex** | `CX` | `5h` session, Weekly, Spark `5h` & Weekly, Credits | `$CODEX_HOME/auth.json`, `%USERPROFILE%\.codex\auth.json`, `~/.config/codex/auth.json` | Keychain `Codex Auth`, `$CODEX_HOME/auth.json`, `~/.codex/auth.json` |
| **GitHub Copilot** | `GH` | Premium credits, Chat & Completions allowance | `%LOCALAPPDATA%\github-copilot\{hosts,apps}.json`, `%APPDATA%\GitHub CLI\hosts.yml`, `gh auth token`, `COPILOT_GITHUB_TOKEN` | Keychain `gh:github.com`, `~/.config/github-copilot/{hosts,apps}.json`, `~/.config/gh/hosts.yml`, `gh auth token` |
| **Cursor** | `CR` | Weekly total / Auto / API usage, On-demand spend | `~/.cursor/{cli-config,auth}.json`, `%APPDATA%\Cursor\User\globalStorage\state.vscdb` (read-only) | Keychain `cursor-access-token`, `~/.cursor/{cli-config,auth}.json`, `~/Library/Application Support/Cursor/.../state.vscdb` |
| **Kiro** | `KR` | Credits, Free trial & overage spend | `~/.aws/sso/cache/kiro-auth-token*.json`, `KIRO_API_KEY` | `~/.aws/sso/cache/kiro-auth-token*.json`, `KIRO_API_KEY` |
| **Z.ai** | `ZA` | GLM `5h` session, Daily, Weekly, Web searches | `ZAI_API_KEY`, `~/.claude/settings.json`, `%LOCALAPPDATA%\opencode\auth.json` | `ZAI_API_KEY`, `~/.claude/settings.json`, `~/.local/share/opencode/auth.json` |
| **Grok** | `GK` | Weekly quota via Grok CLI / xAI billing | `~/.grok/{auth,config}.json`, `GROK_API_KEY` | `~/.grok/{auth,config}.json`, `GROK_API_KEY` |
| **Devin** | `DV` | Daily & Weekly ACU quota | `~/.local/share/devin/credentials.toml`, `%LOCALAPPDATA%\devin\credentials.toml`, `DEVIN_API_KEY` | `~/.local/share/devin/credentials.toml`, `~/Library/Application Support/devin/credentials.toml`, `DEVIN_API_KEY` |
| **Command Code** | `CM` | `5h` session & Weekly limits | `~/.commandcode/auth.json`, `COMMAND_CODE_API_KEY` | `~/.commandcode/auth.json`, `COMMAND_CODE_API_KEY` |
| **Token Harbor** | `TH` | Weekly pass & free-tier models allowance | `~/.tokenharbor/config.json`, `~/.claude/settings.json`, `TOKENHARBOR_API_KEY` | `~/.tokenharbor/config.json`, `~/.claude/settings.json`, `TOKENHARBOR_API_KEY` |
| **OpenRouter** | `OR` | Credit balance, Daily & Weekly API spend | `OPENROUTER_API_KEY`, `%LOCALAPPDATA%\opencode\auth.json` | `OPENROUTER_API_KEY`, `~/.local/share/opencode/auth.json` |
| **Gemini CLI** | `GC` | Gemini CLI OAuth `5h` & Weekly quota | `~/.gemini/oauth_creds.json`, `~/.gemini/google_accounts.json` | `~/.gemini/oauth_creds.json`, `~/.gemini/google_accounts.json` |
| **9Router** | `9R` | Active local model count & provider pools | `http://127.0.0.1:20128/v1/models` (`nine_router_url`), `NINE_ROUTER_API_KEY` | `http://127.0.0.1:20128/v1/models` (`nine_router_url`), `NINE_ROUTER_API_KEY` |
| **Local Activity** | `LA` | 24h local session file counts (offline) | `~/.claude`, `~/.codex`, `%LOCALAPPDATA%\opencode`, `%LOCALAPPDATA%\hermes`, `~/.t3` | `~/.claude`, `~/.codex`, `~/.local/share/opencode`, `~/.hermes`, `~/.t3` |

Full endpoint schemas, backoff rules, and 4-tier discovery details: [`docs/provider-contracts.md`](./docs/provider-contracts.md).

---

<a id="agent-guard"></a>

## Active Agent Guard (`skive-cli`)

```powershell
# Inspect detected auth sources, config path, and status cache path
skive-cli doctor --json

# Ask which provider pool has the healthiest headroom for a heavy task
skive-cli advisor --weight heavy --json

# Check whether starting a heavy session on claude_code should proceed or switch
skive-cli preflight claude_code --weight heavy --json

# Run the zero-dep stdio MCP server (register in Claude Code / OpenCode / T3 Code / Cursor)
skive-cli mcp

# Print or install prompt/statusline integrations
skive-cli hooks install starship --print
skive-cli hooks install oh-my-posh --print
skive-cli hooks install tmux --print
skive-cli hooks install claude-code --print
skive-cli hooks install opencode --print

# Serve zero-latency cached quota snapshots and SSE updates on localhost
skive-cli serve --port 17840 --interval-secs 300

# Export / import encrypted multi-account vault across machines
$env:SKIVE_VAULT_PASS = "replace-with-strong-passphrase"
skive-cli accounts export .\skive-vault.bin --passphrase-env SKIVE_VAULT_PASS
skive-cli accounts import .\skive-vault.bin --passphrase-env SKIVE_VAULT_PASS
```

---

<a id="architecture"></a>

## Architecture

```mermaid
flowchart TB
    Core["skive-core (Rust) — 15 Providers, Native HTTP, RefreshManager, 4-Tier Auth, Ledger, Advisor, MCP, Status Cache"]
    Win["skive-win (Windows) — Zero-WARP Win32 GDI/DIB + DirectWrite Notch"]
    Cli["skive-cli (Cross-Platform) — Headless CLI, MCP, Hooks, SSE & macOS Bridge"]
    Mac["SkiveMac (macOS) — SwiftUI & AppKit Non-Activating NSPanel"]

    Core --> Win
    Core --> Cli
    Cli -->|"JSON over stdout"| Mac
```

| Package / Directory | Stack | Role |
| --- | --- | --- |
| [`crates/skive-core`](./crates/skive-core) | Rust | 15 `UsageProvider` adapters, native HTTP client, `RefreshManager`, DPAPI/Keychain/portable vault, `advisor`, `ledger`, `mcp`, `status_cache` |
| [`crates/skive-win`](./crates/skive-win) | Rust + Win32 GDI/DIB + DirectWrite | Zero-WARP native Windows dynamic notch (`skive.exe`), tray menu, loopback OAuth helper, optional `--features proof` PNG pipeline |
| [`crates/skive-installer`](./crates/skive-installer) | Rust + Win32 / Direct2D | Custom installer & uninstaller (`Skive-Setup-x64.exe`) with SHA-256 verification and graceful legacy Brim takeover |
| [`crates/skive-cli`](./crates/skive-cli) | Rust | CLI, MCP stdio server, routing advisor, preflight verdicts, shell hooks, vault export/import, localhost SSE server |
| [`macos`](./macos) | Swift 5.10 + SwiftUI / AppKit | Native macOS 13+ `NSStatusItem` & notch-aware `NSPanel` (`SkiveMac`), `CoreBridge`, `LaunchAgentManager` |
| [`web`](./web) | Vite + TypeScript + Three.js + GSAP/Lenis | Showcase site, 15-provider explorer, benchmark viewer, and `/docs` reader for Cloudflare Pages |

See [`docs/architecture.md`](./docs/architecture.md) and [`DESIGN.md`](./DESIGN.md).

---

<a id="setup"></a>

## Setup

### Windows (PowerShell)

```powershell
# Build from local clone and install skive.exe + skive-cli.exe to %LOCALAPPDATA%\Skive\bin
git clone https://github.com/Gariqz/skive.git
cd skive
.\scripts\install-windows.ps1 -Startup -Launch

# Or install the prebuilt GitHub Release without Rust
.\scripts\install-windows.ps1 -Release -Launch
```

### macOS 13+ (Apple Silicon & Intel)

```bash
git clone https://github.com/Gariqz/skive.git
cd skive
chmod +x ./scripts/install-macos.sh
./scripts/install-macos.sh
```

### Prebuilt Release Artifacts

Download from [GitHub Releases](https://github.com/Gariqz/skive/releases):
- `Skive-Setup-x64.exe` — Windows x64 interactive installer & uninstaller
- `Skive-Windows-x64.zip` — Windows x64 portable archive (`skive.exe`, `skive-cli.exe`, `README.md`, `LICENSE`, `NOTICE`)
- `Skive-macOS-Universal.dmg` — macOS 13+ Universal (`arm64` + `x86_64`) drag-to-Applications disk image
- `SHA256SUMS.txt` — SHA-256 digests for all release assets

---

<a id="migration-from-brim"></a>

## Migration from Brim (`v0.3.x` -> Skive `v0.4.0`)

Upgrading from Brim preserves your saved configuration and OAuth credentials automatically:
- **Installer takeover (`Skive-Setup-x64.exe` / `install-windows.ps1`):** Gracefully closes running `BrimWindowClass` / `brim.exe`, removes legacy `Brim.lnk`, `Run\Brim`, `Run\AIUsageIsland`, `Uninstall\Brim`, and the old `%LOCALAPPDATA%\Brim\bin` entry from User `PATH`.
- **Data preservation:** `%LOCALAPPDATA%\Brim\{config.json, accounts.dpapi, antigravity-oauth.json}` are left untouched during installation so `skive-core` auto-migrates them into `%LOCALAPPDATA%\Skive\` on first launch.
- **macOS (`install-macos.sh`):** Stops any running `Brim` process before assembling `~/Applications/Skive.app` and linking `~/.local/bin/skive-cli`.

---

<a id="development"></a>

## Development

### Windows

```powershell
cargo test --workspace
cargo build --release --workspace
cargo build --release --bin skive --features proof
.\target\release\skive.exe --render-proof proofs-ci
.\target\release\skive-cli.exe providers --json
```

### macOS

```bash
cargo test -p skive-core -p skive-cli
cargo build --release -p skive-cli

cd macos
swift test
swift build -c release
```

### Packaging & Assets

```bash
./scripts/package-macos-dmg.sh --arch universal --output dist
node ./scripts/generate-dmg-bg.mjs
node ./scripts/generate-logos.mjs
node ./scripts/generate-bench-charts.mjs
```

---

## License & Credits

- **Website & Docs:** [skive-app.pages.dev](https://skive-app.pages.dev) · [skive-app.pages.dev/docs](https://skive-app.pages.dev/docs)
- **License:** [MIT License](./LICENSE) — Copyright (c) 2026 Ghassan Ariq M. (Gariqz).
- **Third-Party Attributions:** See [`NOTICE`](./NOTICE) and [`assets/logos/ATTRIBUTION.md`](./assets/logos/ATTRIBUTION.md).
