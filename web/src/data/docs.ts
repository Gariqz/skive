import { PROVIDERS } from './providers';
import { RELEASE_INFO } from './releases';

export type DocsSlug =
  | 'quick-start'
  | 'how-it-works'
  | 'agent-guard'
  | 'providers'
  | 'cli'
  | 'privacy-security'
  | 'troubleshooting';

export interface DocsCodeTab {
  id: string;
  label: string;
  command: string;
  output?: string;
  caption?: string;
}

export interface DocsOsTab {
  id: 'windows' | 'macos';
  label: string;
  downloadLabel?: string;
  downloadUrl?: string;
  secondaryLabel?: string;
  secondaryUrl?: string;
  steps: ReadonlyArray<{
    title: string;
    detail: string;
    command?: string;
  }>;
}

export interface DocsFaqItem {
  id: string;
  question: string;
  answer: string[];
  command?: string;
}

export type DocsBlock =
  | { type: 'paragraph'; text: string }
  | { type: 'list'; ordered?: boolean; items: string[] }
  | {
      type: 'callout';
      tone: 'info' | 'security' | 'warning';
      title: string;
      text: string;
      actionLabel?: string;
      actionHref?: string;
    }
  | { type: 'os-tabs'; tabs: DocsOsTab[] }
  | { type: 'code-tabs'; tabs: DocsCodeTab[] }
  | { type: 'provider-ref' }
  | { type: 'faq'; items: DocsFaqItem[] };

export interface DocsSection {
  id: string;
  title: string;
  blocks: DocsBlock[];
}

export interface DocsChapter {
  slug: DocsSlug;
  title: string;
  summary: string;
  sections: DocsSection[];
}

export const DOCS_CHAPTERS: DocsChapter[] = [
  {
    slug: 'quick-start',
    title: 'Quick start',
    summary: 'Install Skive on Windows or macOS, migrate cleanly from Brim v0.3.x, verify SHA-256 digests, and run skive-cli doctor.',
    sections: [
      {
        id: 'install-skive',
        title: 'Install Skive',
        blocks: [
          {
            type: 'paragraph',
            text: `Release ${RELEASE_INFO.version} ships native binaries for Windows x64 (zero-WARP Win32) and macOS 13+ Universal (arm64 + x86_64). Pick your platform below to install the desktop notch and skive-cli together.`,
          },
          {
            type: 'os-tabs',
            tabs: [
              {
                id: 'windows',
                label: 'Windows',
                downloadLabel: 'Download Skive-Setup-x64.exe',
                downloadUrl: RELEASE_INFO.windowsSetupUrl,
                secondaryLabel: 'Portable ZIP',
                secondaryUrl: RELEASE_INFO.windowsZipUrl,
                steps: [
                  {
                    title: 'Interactive setup (Skive-Setup-x64.exe)',
                    detail:
                      'Installs skive.exe and skive-cli.exe to %LOCALAPPDATA%\\Skive\\bin, adds the Start Menu shortcut and User PATH entry, optionally registers launch at sign-in, and retires legacy Brim shortcuts cleanly while preserving user data.',
                  },
                  {
                    title: 'PowerShell 1-line installer',
                    detail:
                      'Runs scripts/install-windows.ps1, downloading the release archive when Rust is absent or compiling locally inside a cloned repository.',
                    command: RELEASE_INFO.windowsPsCommand,
                  },
                  {
                    title: 'Portable archive (Skive-Windows-x64.zip)',
                    detail:
                      'Extract skive.exe and skive-cli.exe to any directory and launch skive.exe without modifying User PATH or Start Menu shortcuts.',
                  },
                ],
              },
              {
                id: 'macos',
                label: 'macOS',
                downloadLabel: 'Download Skive-macOS-Universal.dmg',
                downloadUrl: RELEASE_INFO.macosDmgUrl,
                secondaryLabel: 'All v0.4.0 assets',
                secondaryUrl: RELEASE_INFO.releaseUrl,
                steps: [
                  {
                    title: 'Universal DMG (macOS 13+ arm64 and x86_64)',
                    detail:
                      'Open Skive-macOS-Universal.dmg and drag Skive.app into Applications. The bundle packs both SkiveMac and skive-cli inside Contents/MacOS.',
                  },
                  {
                    title: 'Shell installer',
                    detail:
                      'Runs scripts/install-macos.sh to build skive-cli and SkiveMac, stop any running legacy Brim process, assemble ~/Applications/Skive.app, link ~/.local/bin/skive-cli, ad-hoc sign, and launch Skive.',
                    command: RELEASE_INFO.macosShCommand,
                  },
                  {
                    title: 'Build from a local clone',
                    detail:
                      'Requires Xcode Command Line Tools (Swift 5.10) and Rust. Supports --prefix <dir>, --no-launch, and --skip-cli-symlink.',
                    command:
                      'git clone https://github.com/Gariqz/skive.git && cd skive && chmod +x ./scripts/install-macos.sh && ./scripts/install-macos.sh',
                  },
                ],
              },
            ],
          },
        ],
      },
      {
        id: 'migrate-from-brim',
        title: 'Migration from Brim v0.3.x',
        blocks: [
          {
            type: 'paragraph',
            text: 'Skive v0.4.0 is the direct successor to Brim. Existing Brim users upgrade without re-authenticating or losing provider preferences.',
          },
          {
            type: 'list',
            items: [
              'Windows takeover: Skive Setup detects BrimWindowClass / brim.exe, closes the old process gracefully, and removes Brim.lnk, Run\\Brim, Run\\AIUsageIsland, Uninstall\\Brim, and the old %LOCALAPPDATA%\\Brim\\bin PATH entry.',
              'Preserved user data: %LOCALAPPDATA%\\Brim\\config.json, accounts.dpapi, and antigravity-oauth.json are never deleted during install. Skive auto-migrates them to %LOCALAPPDATA%\\Skive\\ on first launch.',
              'macOS takeover: scripts/install-macos.sh stops any running Brim instance cleanly before assembling Skive.app and updating ~/.local/bin/skive-cli.',
              'Environment variable compatibility: SKIVE_DATA_DIR is primary; legacy BRIM_DATA_DIR is honored if SKIVE_DATA_DIR is unset.',
            ],
          },
        ],
      },
      {
        id: 'verify-checksums',
        title: 'Verify SHA-256 checksums',
        blocks: [
          {
            type: 'code-tabs',
            tabs: [
              {
                id: 'sha-win',
                label: 'Windows PowerShell',
                command: `Invoke-WebRequest -Uri "${RELEASE_INFO.checksumsUrl}" -OutFile "SHA256SUMS.txt"\nGet-FileHash .\\Skive-Setup-x64.exe -Algorithm SHA256\nGet-Content .\\SHA256SUMS.txt`,
                caption: 'Confirm the computed digest matches Skive-Setup-x64.exe or Skive-Windows-x64.zip in SHA256SUMS.txt.',
              },
              {
                id: 'sha-mac',
                label: 'macOS Terminal',
                command: `curl -fsSLO "${RELEASE_INFO.checksumsUrl}"\nshasum -a 256 -c SHA256SUMS.txt --ignore-missing`,
                caption: 'shasum prints "OK" when Skive-macOS-Universal.dmg matches SHA256SUMS.txt.',
              },
            ],
          },
        ],
      },
      {
        id: 'first-launch',
        title: 'First-launch checklist',
        blocks: [
          {
            type: 'list',
            ordered: true,
            items: [
              'Run skive-cli doctor to inspect detected credentials, config path, and status cache path across all 15 providers.',
              'Hover over the top-edge notch (160 ms Windows / 280 ms macOS) or press Ctrl+Shift+Space to toggle the deck without stealing focus.',
              'Open Settings to configure Track/Notch pins, Left/Used display mode, refresh cadence (1m to 60m), alert_low_pct (default 15%), and alert_pace_multiplier (default 1.5x).',
              'Hold Alt and drag horizontally on Windows (+/-800 px, snaps to 0 within +/-4 px) to align with centered taskbars or ultrawide displays.',
            ],
          },
        ],
      },
    ],
  },
  {
    slug: 'how-it-works',
    title: 'How it works',
    summary: 'Zero-WARP Win32 GDI/DIB + DirectWrite rendering, non-activating NSPanel, parallel refresh engine, local ledger, and pace math.',
    sections: [
      {
        id: 'zero-warp-windows',
        title: 'Zero-WARP Windows and AppKit surfaces',
        blocks: [
          {
            type: 'paragraph',
            text: 'Prior v0.3.0 builds initialized Direct2D, WIC, and D3D11/WARP surfaces for the live notch window. Skive v0.4.0 removes Direct2D/WARP and WebView dependencies from skive-win completely.',
          },
          {
            type: 'list',
            items: [
              'Windows (skive-win): Renders via pure Win32 GDI/DIB + DirectWrite tabular glyphs (DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES) into a tightly sized UpdateLayeredWindow surface with WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE.',
              'Click-through & fullscreen hide: WM_NCHITTEST returns HTTRANSPARENT outside the rendered notch; SHQueryUserNotificationState hides the notch during QUNS_RUNNING_D3D_FULL_SCREEN.',
              'macOS (SkiveMac): Borderless .nonactivatingPanel NSPanel at .statusBar level. Collapsing releases the SwiftUI NSHostingView and stops timers immediately for 0% idle CPU.',
              'PNG-compressed icon: assets/brand/skive.ico stores 7 PNG-encoded frames (16 to 256 px) in 10.3 KB, cutting executable resource bloat vs uncompressed BMP icons.',
            ],
          },
        ],
      },
      {
        id: 'parallel-refresh-and-http',
        title: 'Native HTTP client & parallel refresh',
        blocks: [
          {
            type: 'list',
            items: [
              'Zero-dep native HTTP (skive-core/src/http.rs): Replaces third-party HTTP wrapper overhead with bounded connect, read, and write timeouts.',
              'Scoped parallel threads: registry::refresh_all_enabled executes enabled providers concurrently via std::thread::scope using isolated RefreshManager state slices.',
              'Unconfigured providers return FreshnessState::NotConfigured immediately with zero network traffic.',
            ],
          },
        ],
      },
      {
        id: 'pace-math-and-ledger',
        title: 'Pace math, local ledger & sparklines',
        blocks: [
          {
            type: 'list',
            items: [
              'Elapsed-time tick: (now - (resets_at - window_secs)) / window_secs clamped to [0, 1], inverted in Left mode so tick position tracks remaining time directly.',
              'Local ledger (ledger.rs): Appends compact timestamped quota samples strictly on disk to compute hourly burn rate, depletion ETA, and sparklines.',
              'Threshold alerts: Triggers configurable warnings when remaining quota drops below alert_low_pct (15% default) or burn velocity exceeds alert_pace_multiplier (1.5x default).',
            ],
          },
        ],
      },
      {
        id: 'backoff-and-stale',
        title: 'HTTP 429 backoff and revocation hygiene',
        blocks: [
          {
            type: 'list',
            items: [
              'HTTP 429 RateLimited: Per-account cooldown starts at 300s and doubles up to 3600s, honoring Retry-After clamped to [60s, 3600s] while retaining cached windows as RateLimited.',
              'Transient 5xx or timeout: Preserves last-known-good windows under FreshnessState::Stale { reason }.',
              'Auth rejection (401 / 403 / revoked): Deletes last_good and cooldown timers immediately so revoked sessions never render stale figures.',
            ],
          },
        ],
      },
      {
        id: 'benchmark-methodology',
        title: 'Benchmark methodology & technical report',
        blocks: [
          {
            type: 'paragraph',
            text: 'Windows and macOS kernel memory models differ, so each platform is benchmarked and reported separately with no cross-OS extrapolation.',
          },
          {
            type: 'list',
            items: [
              'Windows x64 (benchmarks/bench-windows.ps1): 3 x 60 s unauthenticated cold-idle runs at 500 ms intervals (15 s warmup), tracking the recursive Win32 process tree for WorkingSetPrivate, PrivateBytes, threads, handles, startup CPU, and idle CPU.',
              'macOS Apple Silicon (benchmarks/bench-macos.sh): Same 3 x 60 s cold-idle protocol using libproc and Mach counters — proc_pid_rusage(RUSAGE_INFO_V2) for ri_phys_footprint and ri_resident_size, mach_timebase_info CPU deltas, PROC_PIDTASKINFO threads, and PROC_PIDLISTFDS open file descriptors.',
            ],
          },
          {
            type: 'callout',
            tone: 'info',
            title: 'Technical Report (PDF) · SKV-TR-2026-04',
            text: 'US Letter · Monochrome Times New Roman. Documents test rig specs, sandbox isolation, recursive process-tree accounting, metric formulas, baseline merge provenance, and local reproduction commands.',
            actionLabel: 'Download PDF report',
            actionHref: '/benchmarks/Skive-v0.4.0-Benchmark-Methodology.pdf',
          },
        ],
      },
    ],
  },
  {
    slug: 'agent-guard',
    title: 'Active Agent Guard',
    summary: 'Stdio MCP server, Best Pool Routing Advisor, preflight checks, shell prompt hooks, and localhost SSE feed.',
    sections: [
      {
        id: 'mcp-setup',
        title: 'Stdio MCP server (skive-cli mcp)',
        blocks: [
          {
            type: 'paragraph',
            text: 'skive-cli mcp runs a zero-dependency JSON-RPC MCP server over stdin/stdout with no listening TCP port. Agents can inspect remaining quotas, query best-pool recommendations, and run preflight checks before launching expensive edits.',
          },
          {
            type: 'code-tabs',
            tabs: [
              {
                id: 'mcp-claude',
                label: 'Claude Code',
                command: 'claude mcp add skive -- skive-cli mcp',
                caption: 'Adds Skive to your Claude Code MCP servers. On Windows, pass the full path to %LOCALAPPDATA%\\Skive\\bin\\skive-cli.exe if not on PATH.',
              },
              {
                id: 'mcp-opencode',
                label: 'OpenCode',
                command: `{\n  "mcp": {\n    "skive": {\n      "type": "local",\n      "command": ["skive-cli", "mcp"],\n      "enabled": true\n    }\n  }\n}`,
                caption: 'Add under the top-level mcp object in opencode.json.',
              },
              {
                id: 'mcp-t3',
                label: 'T3 Code',
                command: `{\n  "mcpServers": {\n    "skive": {\n      "command": "skive-cli",\n      "args": ["mcp"]\n    }\n  }\n}`,
                caption: 'Register skive-cli mcp in your agent MCP configuration.',
              },
              {
                id: 'mcp-cursor',
                label: 'Cursor',
                command: `{\n  "mcpServers": {\n    "skive": {\n      "command": "skive-cli",\n      "args": ["mcp"]\n    }\n  }\n}`,
                caption: 'Save inside ~/.cursor/mcp.json (or project .cursor/mcp.json) and reload MCP tools.',
              },
            ],
          },
        ],
      },
      {
        id: 'advisor-and-preflight',
        title: 'Routing advisor & preflight verdicts',
        blocks: [
          {
            type: 'paragraph',
            text: 'advisor ranks healthy pools by remaining headroom, window duration, and pace velocity. preflight evaluates a specific provider before starting a task of weight light, medium, or heavy.',
          },
          {
            type: 'code-tabs',
            tabs: [
              {
                id: 'cmd-advisor',
                label: 'advisor',
                command: 'skive-cli advisor --weight heavy --json',
                output: `{\n  "weight": "heavy",\n  "recommendation": {\n    "provider": "antigravity",\n    "display_name": "Antigravity",\n    "window_label": "Session 5h",\n    "remaining_percent": 76.0,\n    "score": 82.4,\n    "reason": "Highest headroom with sustainable burn rate",\n    "switch_hint": "Route heavy refactor tasks to Antigravity"\n  }\n}`,
              },
              {
                id: 'cmd-preflight',
                label: 'preflight',
                command: 'skive-cli preflight claude_code --weight heavy --json',
                caption: 'Returns one of three verdicts: allow, soft_brake, or switch_recommended.',
              },
            ],
          },
          {
            type: 'list',
            items: [
              'allow: Sufficient headroom for the requested task weight.',
              'soft_brake: Approaching low-quota threshold or elevated pace burn; prefer smaller prompts or checkpoint frequently.',
              'switch_recommended: Pool is low or depleted; advisor supplies an alternate healthy provider pool.',
            ],
          },
        ],
      },
      {
        id: 'hooks-install',
        title: 'Shell & agent hooks (hooks install)',
        blocks: [
          {
            type: 'paragraph',
            text: 'Use --print to preview generated config snippets before writing to disk.',
          },
          {
            type: 'code-tabs',
            tabs: [
              {
                id: 'hook-starship',
                label: 'Starship',
                command: 'skive-cli hooks install starship --print\n# Write directly:\nskive-cli hooks install starship',
                caption: 'Reads cached status.json with zero network latency on each prompt render.',
              },
              {
                id: 'hook-omp',
                label: 'Oh My Posh',
                command: 'skive-cli hooks install oh-my-posh --print',
                caption: 'Outputs an Oh My Posh custom segment snippet bound to Skive status output.',
              },
              {
                id: 'hook-tmux',
                label: 'tmux',
                command: 'skive-cli hooks install tmux --print',
                caption: 'Adds a compact tabular status-right command for tmux sessions.',
              },
              {
                id: 'hook-claude',
                label: 'Claude statusLine',
                command: 'skive-cli hooks install claude-code --print',
                caption: 'Wires Skive into Claude Code statusLine output.',
              },
              {
                id: 'hook-opencode',
                label: 'OpenCode',
                command: 'skive-cli hooks install opencode --print',
                caption: 'Prints the OpenCode hook snippet.',
              },
            ],
          },
        ],
      },
      {
        id: 'local-sse-feed',
        title: 'Zero-latency status.json & optional SSE feed',
        blocks: [
          {
            type: 'code-tabs',
            tabs: [
              {
                id: 'cmd-serve',
                label: 'serve',
                command: 'skive-cli serve --port 17840 --interval-secs 300',
                caption: 'Binds strictly to 127.0.0.1 (port >= 1024, interval >= 10s). Exposes cached JSON snapshots and Server-Sent Events for dashboards and local tools.',
              },
            ],
          },
        ],
      },
    ],
  },
  {
    slug: 'providers',
    title: '15 providers',
    summary: 'Complete path, quota window, endpoint, and 4-tier discovery reference across all 15 supported tools.',
    sections: [
      {
        id: 'provider-reference-matrix',
        title: 'Provider discovery reference',
        blocks: [
          {
            type: 'paragraph',
            text: 'Toggle Windows or macOS to inspect exact read-only credential files, environment variables, tracked quota buckets, and upstream endpoints.',
          },
          {
            type: 'provider-ref',
          },
        ],
      },
    ],
  },
  {
    slug: 'cli',
    title: 'CLI & portable vault',
    summary: 'Command reference, configuration keys, portable encrypted account export/import, and CoreBridge lookup order.',
    sections: [
      {
        id: 'cli-commands',
        title: 'Core commands',
        blocks: [
          {
            type: 'code-tabs',
            tabs: [
              {
                id: 'cli-snapshot',
                label: 'snapshot',
                command: 'skive-cli snapshot\nskive-cli snapshot --json',
                caption: 'Refreshes enabled providers and prints formatted text or serialized ProviderSnapshot JSON.',
              },
              {
                id: 'cli-providers-json',
                label: 'providers --json',
                command: 'skive-cli providers --json',
                caption: 'Lists all 15 providers, enabled/notch state, supported windows, and auth_detected flags.',
              },
              {
                id: 'cli-config',
                label: 'config',
                command:
                  'skive-cli config get\nskive-cli config set theme dark\nskive-cli config set refresh_minutes 15\nskive-cli config set alert_low_pct 15\nskive-cli config set alert_pace_multiplier 1.5\nskive-cli config toggle-provider openrouter enabled true\nskive-cli config toggle-provider claude_code notch',
              },
              {
                id: 'cli-doctor-json',
                label: 'doctor --json',
                command: 'skive-cli doctor --json',
                caption: 'Reports version, OS/arch, app_data_dir, config_path, status_cache_path, and per-provider auth discovery.',
              },
              {
                id: 'cli-auth',
                label: 'auth',
                command: 'skive-cli auth login antigravity\nskive-cli auth list --json\nskive-cli auth remove <account-id>',
              },
            ],
          },
        ],
      },
      {
        id: 'portable-vault',
        title: 'Portable encrypted vault (accounts export/import)',
        blocks: [
          {
            type: 'paragraph',
            text: 'DPAPI files on Windows and Login Keychain items on macOS are machine-bound. Use accounts export/import to transfer saved Antigravity sessions between machines via a passphrase-encrypted file.',
          },
          {
            type: 'code-tabs',
            tabs: [
              {
                id: 'vault-win',
                label: 'Windows PowerShell',
                command:
                  '$env:SKIVE_VAULT_PASS = "replace-with-strong-passphrase"\nskive-cli accounts export .\\skive-vault.bin --passphrase-env SKIVE_VAULT_PASS\nskive-cli accounts import .\\skive-vault.bin --passphrase-env SKIVE_VAULT_PASS',
                caption: 'Passphrases are read exclusively from the named environment variable to avoid leaking secrets into shell history.',
              },
              {
                id: 'vault-unix',
                label: 'macOS / Shell',
                command:
                  'export SKIVE_VAULT_PASS="replace-with-strong-passphrase"\nskive-cli accounts export ./skive-vault.bin --passphrase-env SKIVE_VAULT_PASS\nskive-cli accounts import ./skive-vault.bin --passphrase-env SKIVE_VAULT_PASS',
              },
            ],
          },
        ],
      },
      {
        id: 'config-keys',
        title: 'Configuration keys & CoreBridge lookup',
        blocks: [
          {
            type: 'list',
            items: [
              'theme: dark | light | system',
              'number_mode: left | used',
              'placement: notch_top_center | below_bar_center | top_right | top_left',
              'refresh_minutes: 1 | 5 | 15 | 30 | 60',
              'alert_low_pct (default 15), alert_pace_multiplier (default 1.5)',
              'global_hotkey (default Ctrl+Shift+Space), monitor_target (default primary), local_api_port (default 17840)',
              'nine_router_url (default http://127.0.0.1:20128)',
              'hover_to_expand, hide_in_fullscreen, launch_at_login: true | false',
            ],
          },
          {
            type: 'callout',
            tone: 'info',
            title: 'macOS CoreBridge binary lookup order',
            text: 'SkiveMac resolves skive-cli in order: SKIVE_CLI_PATH, Skive.app/Contents/MacOS/skive-cli, sibling directory, ~/.local/bin/skive-cli, /usr/local/bin/skive-cli, /opt/homebrew/bin/skive-cli, and target/release or target/debug.',
          },
        ],
      },
    ],
  },
  {
    slug: 'privacy-security',
    title: 'Privacy & security',
    summary: 'DPAPI/Keychain sealing, passphrase-env portable vault, read-only SQLite WAL inspection, loopback-only interfaces, and zero telemetry.',
    sections: [
      {
        id: 'storage-and-vault',
        title: 'Encrypted storage & revocation hygiene',
        blocks: [
          {
            type: 'list',
            items: [
              'Windows: DPAPI CryptProtectData (CRYPTPROTECT_UI_FORBIDDEN) at %LOCALAPPDATA%\\Skive\\accounts.dpapi.',
              'macOS: Login Keychain service dev.gariqz.skive.accounts (account antigravity).',
              'Portable vault: Encrypts/decrypts via --passphrase-env <VAR>; never accepts secrets as CLI positional flags.',
              'Cursor state.vscdb: Read-only pure-Rust SqlitePager with WAL support. Encrypted cursor-safe-storage:v1: payloads are never elevated or scraped.',
              'Loopback-only services: skive-cli serve binds strictly to 127.0.0.1; skive-cli mcp uses stdio only; Antigravity PKCE OAuth listens ephemerally on 127.0.0.1:0.',
              'Zero telemetry: No analytics beacons, crash reporters, or relay servers.',
            ],
          },
        ],
      },
    ],
  },
  {
    slug: 'troubleshooting',
    title: 'Troubleshooting',
    summary: '4-tier Antigravity cross-OS diagnostics, Codex API key vs OAuth, Cursor safeStorage, fullscreen hiding, and Gatekeeper.',
    sections: [
      {
        id: 'antigravity-4tier',
        title: '4-Tier Antigravity troubleshooting',
        blocks: [
          {
            type: 'paragraph',
            text: 'When Antigravity reports AuthRequired or stale data, check each discovery tier in order:',
          },
          {
            type: 'list',
            ordered: true,
            items: [
              'Tier 1 — agy usage --json: Run "agy usage --json" directly in your terminal. If the binary is missing or exits non-zero, Skive falls through to Tier 2.',
              'Tier 2 — Native HTTPS/HTTP LS probe: Launch Antigravity locally so its language_server / agy process exposes a loopback port and --csrf_token. Firewalls or corporate proxies do not affect 127.0.0.1.',
              'Tier 3 — OS store & editor discovery: Verify %APPDATA%\\Antigravity\\ (Windows) or ~/Library/Application Support/Antigravity/ (macOS), state.vscdb readability, T3 state, Windows Credential Manager (CredReadW), or macOS Login Keychain.',
              'Tier 4 — Encrypted vault / PKCE: Run skive-cli auth list --json to inspect stored DPAPI/Keychain accounts, import a portable vault via accounts import --passphrase-env, or sign in via skive-cli auth login antigravity with your own SKIVE_ANTIGRAVITY_CLIENT_ID / SKIVE_ANTIGRAVITY_CLIENT_SECRET.',
            ],
          },
          {
            type: 'callout',
            tone: 'info',
            title: 'Verify active discovery paths in one command',
            text: 'Run skive-cli doctor --json to confirm auth_detected, app_data_dir, and status_cache_path before editing any credentials.',
          },
        ],
      },
      {
        id: 'faq-items',
        title: 'Common issues and fixes',
        blocks: [
          {
            type: 'faq',
            items: [
              {
                id: 'codex-api-key',
                question: 'Why does Codex show "Usage not available for API key"?',
                answer: [
                  'OPENAI_API_KEY authenticates metered API billing rather than ChatGPT subscription quota windows (Session 5h, Weekly, Spark).',
                  'Run codex login with your ChatGPT account so Skive can read OAuth tokens from $CODEX_HOME/auth.json or ~/.codex/auth.json.',
                ],
                command: 'codex login',
              },
              {
                id: 'cursor-safe-storage',
                question: 'Why does Cursor report cursor-safe-storage:v1:?',
                answer: [
                  'Recent Cursor builds encrypt IDE tokens inside state.vscdb with Electron safeStorage. Skive avoids elevation or keyring scraping.',
                  'Run agent login so Skive can read ~/.cursor/auth.json directly.',
                ],
                command: 'agent login',
              },
              {
                id: 'windows-fullscreen',
                question: 'Why does Skive hide during fullscreen apps?',
                answer: [
                  'hide_in_fullscreen is enabled by default on both Windows (QUNS_RUNNING_D3D_FULL_SCREEN) and macOS.',
                  'Toggle it off in Settings or via CLI if you want the notch visible over borderless fullscreen windows.',
                ],
                command: 'skive-cli config set hide_in_fullscreen false',
              },
              {
                id: 'macos-gatekeeper',
                question: 'How do I bypass macOS Gatekeeper warning on first launch?',
                answer: [
                  'Community builds use ad-hoc signing rather than Apple Developer ID notarization.',
                  'Control-click Skive.app in Applications, select Open, and confirm once.',
                ],
              },
              {
                id: 'nine-router-missing',
                question: 'Why is 9Router not detected?',
                answer: [
                  'Discovery runs a 250 ms TCP probe against nine_router_url (default http://127.0.0.1:20128). Ensure 9Router is listening and update nine_router_url if using a custom port.',
                ],
                command: 'skive-cli config set nine_router_url http://127.0.0.1:20128',
              },
            ],
          },
        ],
      },
    ],
  },
];

export function getDocsChapter(slug: string | undefined): DocsChapter {
  return DOCS_CHAPTERS.find((chapter) => chapter.slug === slug) ?? DOCS_CHAPTERS[0];
}

export function getChapterSearchText(chapter: DocsChapter): string {
  const parts: string[] = [chapter.title, chapter.summary];
  for (const section of chapter.sections) {
    parts.push(section.title);
    for (const block of section.blocks) {
      if (block.type === 'paragraph') {
        parts.push(block.text);
      } else if (block.type === 'list') {
        parts.push(...block.items);
      } else if (block.type === 'callout') {
        parts.push(block.title, block.text, block.actionLabel ?? '');
      } else if (block.type === 'os-tabs') {
        for (const tab of block.tabs) {
          parts.push(tab.label);
          for (const step of tab.steps) {
            parts.push(step.title, step.detail, step.command ?? '');
          }
        }
      } else if (block.type === 'code-tabs') {
        for (const tab of block.tabs) {
          parts.push(tab.label, tab.command, tab.output ?? '', tab.caption ?? '');
        }
      } else if (block.type === 'faq') {
        for (const item of block.items) {
          parts.push(item.question, ...item.answer, item.command ?? '');
        }
      } else if (block.type === 'provider-ref') {
        for (const provider of PROVIDERS) {
          parts.push(
            provider.id,
            provider.shortCode,
            provider.name,
            ...provider.windowsTracked,
            ...provider.windowsSources,
            ...provider.macosSources,
            provider.endpointSummary,
            provider.notes,
          );
        }
      }
    }
  }
  return parts.join(' ').toLowerCase();
}
