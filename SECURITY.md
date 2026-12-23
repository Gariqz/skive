# Security Policy

## Supported Versions

Security fixes are applied to `main` and the active `0.4.x` release line:

| Version | Supported |
| --- | --- |
| `0.4.x` | Yes |
| `< 0.4` | No |

## Security & Privacy Model

Skive is **read-only, local-first, and zero-telemetry**:

1. **Zero Telemetry or External Relays:**
   Skive never transmits usage telemetry, crash reports, prompts, or credentials to any Skive server. All quota requests travel directly from your machine to the provider's official API or to `127.0.0.1` for local probes (Antigravity language server, 9Router, optional `skive-cli serve`).
2. **Read-Only Credential Discovery:**
   Discovery inspects existing CLI/IDE credential files (`~/.claude/.credentials.json`, `~/.codex/auth.json`, Cursor `state.vscdb`, `~/.gemini/oauth_creds.json`, etc.) read-only without mutating third-party databases or requesting elevation. When Claude Code or Codex rotates an OAuth refresh token in a writable file, only that credential entry is replaced atomically.
3. **Encrypted Account Storage & Portable Vault:**
   - **Windows:** Sealed per-user via Windows DPAPI (`CryptProtectData` / `CRYPTPROTECT_UI_FORBIDDEN`) in `%LOCALAPPDATA%\Skive\accounts.dpapi` (auto-migrating legacy `%LOCALAPPDATA%\Brim\accounts.dpapi` on first launch).
   - **macOS:** Stored in Login Keychain under service `dev.gariqz.skive.accounts` (account `antigravity`).
   - **Portable Export/Import:** `skive-cli accounts export/import <file> --passphrase-env <VAR>` reads the passphrase solely from an environment variable (never command-line arguments) so secrets do not leak into shell history or process listings.
4. **Loopback-Only Local Interfaces:**
   - `skive-cli serve` binds strictly to `127.0.0.1` (`--port >= 1024`, default `17840`).
   - `skive-cli mcp` communicates strictly over stdio (no listening socket).
   - Interactive Antigravity OAuth uses RFC 8252 loopback PKCE on `127.0.0.1:0` with cryptographic random `state` and SHA-256 `S256` challenge.
5. **Revocation Hygiene:**
   On HTTP `401` / `403` or revoked refresh tokens, `RefreshManager::record_auth_failure` immediately clears cached `last_good` windows and cooldown timers so revoked sessions never render stale data.
6. **Non-Activating Surfaces:**
   Windows layered popups (`WS_EX_NOACTIVATE`, `MA_NOACTIVATE`) and macOS `NSPanel` (`.nonactivatingPanel`) never steal keyboard focus or capture keystrokes from other applications.
7. **Legacy Brim Takeover Safety:**
   Installing Skive closes old `BrimWindowClass` / `brim.exe` and removes legacy shortcuts, `Run` keys, `Uninstall\Brim`, and the old `%LOCALAPPDATA%\Brim\bin` `PATH` entry while preserving `%LOCALAPPDATA%\Brim\{config.json, accounts.dpapi, antigravity-oauth.json}` untouched for automatic first-launch migration.

## Reporting a Vulnerability

Do **not** open public GitHub issues for security vulnerabilities or credential-handling bugs.

Report privately via [GitHub Security Advisories](https://github.com/Gariqz/skive/security/advisories/new) and include:
- Affected component (`skive-core`, `skive-cli`, `skive-win`, `skive-installer`, `SkiveMac`, or scripts)
- OS and architecture (`Windows 10/11 x64`, `macOS 13+ arm64/x86_64`)
- Minimal reproduction steps
- Potential impact (credential exposure, path traversal, loopback bypass, injection vector)

### Disclosure Timeline

- **Acknowledgement:** Within 72 hours.
- **Triage & Fix Plan:** Within 7 days for confirmed reports.
- **Coordinated Disclosure:** Advisory and patched release published once verified across CI targets.
