# Skive Provider Contracts (15 Providers)

All 15 providers implement the `UsageProvider` trait in `crates/skive-core/src/providers/` and normalize into `ProviderSnapshot` / `AccountSnapshot` / `QuotaWindow` models consumed identically by `skive-win` (zero-WARP Win32), `skive-cli` (`--json`, `mcp`, `advisor`, `serve`), and `SkiveMac` (SwiftUI).

## Shared Refresh, Backoff & Freshness Policy

| Rule | Implementation (`crates/skive-core/src/providers/mod.rs`) |
| --- | --- |
| **Parallelism** | `registry::refresh_all_enabled` runs enabled providers concurrently via `std::thread::scope` with isolated per-provider `RefreshManager` state slices. |
| **HTTP Timeouts** | Native HTTP client (`crates/skive-core/src/http.rs`) enforces bounded connect, read, and write timeouts (`1.5 s` for localhost probes and `gh` CLI calls). |
| **HTTP `429` Rate Limit** | `RefreshManager::record_rate_limited` enters per-account cooldown starting at `300 s` (5 min), doubling per consecutive `429` up to `3600 s` (60 min). Honors `Retry-After` clamped to `[60 s, 3600 s]`. Retains last-known-good `windows` as `FreshnessState::RateLimited`. |
| **Transient Outage (`5xx` / Timeout)** | `RefreshManager::record_transient_failure` keeps cached `windows` visible as `FreshnessState::Stale { reason }`, or yields `FreshnessState::Unavailable { reason }` when no prior snapshot exists. |
| **Auth Rejection (`401` / `403` / Revoked)** | `RefreshManager::record_auth_failure` deletes `last_good` and cooldowns for `(ProviderId, account_id)` immediately, returning `FreshnessState::AuthRequired { message }`. |
| **Unconfigured** | `RefreshManager::not_configured_snapshot` returns `FreshnessState::NotConfigured { hint }` with zero network traffic. |

---

## Provider Inventory & Contracts

### 1. Antigravity (`antigravity` · `AG`)
- **Quota Windows:** `Session 5h` (`gemini-5h`), `Weekly` (`gemini-weekly`), `Argon Weekly` (`gemini-argon-weekly` / `gemini-argon-wtu-weekly`), `Claude 5h` (`3p-5h`), `Claude Weekly` (`3p-weekly`).
- **4-Tier Zero-Config Cross-OS Auth:**
  1. **`agy usage --json` CLI Probe:** Invokes local `agy` CLI with bounded timeout (`4 s`) when present on `PATH`.
  2. **Native HTTPS/HTTP Language Server Probe:** Detects running `language_server` / `agy` process (`--csrf_token` + listening loopback port) and calls `GetUserStatus` with `X-Codeium-Csrf-Token`.
  3. **Read-Only OS Store & Editor Discovery:** Inspects `~/.antigravity/`, `%APPDATA%\Antigravity\` / `~/Library/Application Support/Antigravity/`, `state.vscdb` (via pure-Rust read-only `SqlitePager` with WAL support), T3 state, macOS Login Keychain (`dev.gariqz.skive.accounts` / `gemini`), and Windows Credential Manager (`CredReadW`).
  4. **Encrypted Vault & Optional Loopback PKCE:** Windows DPAPI `%LOCALAPPDATA%\Skive\accounts.dpapi` (auto-migrated from `%LOCALAPPDATA%\Brim\accounts.dpapi`), macOS Keychain, portable export/import via `skive-cli accounts export/import <file> --passphrase-env <VAR>`, and optional `SKIVE_ANTIGRAVITY_CLIENT_ID` / `SKIVE_ANTIGRAVITY_CLIENT_SECRET` (or `antigravity-oauth.json`).
- **Endpoints & Failover Guard:**
  - `POST https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary` (falls back to `https://cloudcode-pa.googleapis.com` only for incomplete responses, never on a daily host `5xx`/timeout).
  - `POST .../v1internal:loadCodeAssist` (plan tier & `cloudaicompanionProject`, cached hourly).

### 2. Claude Code (`claude_code` · `CC`)
- **Quota Windows:** `Session 5h` (`five_hour`), `Weekly` (`seven_day`), `Sonnet Weekly` (`seven_day_sonnet`), `Fable Weekly` (`seven_day_fable` / `limits`), `Extra usage` (`extra_usage`).
- **Windows Auth Sources:** `$CLAUDE_CONFIG_DIR/.credentials.json`, `%USERPROFILE%\.claude\.credentials.json`, `CLAUDE_CODE_OAUTH_TOKEN`.
- **macOS Auth Sources:** Keychain `Claude Code-credentials` (plus hashed `$CLAUDE_CONFIG_DIR` suffix), `$CLAUDE_CONFIG_DIR/.credentials.json`, `~/.claude/.credentials.json`, `CLAUDE_CODE_OAUTH_TOKEN`.
- **Endpoints:** `GET https://api.anthropic.com/api/oauth/usage` (`anthropic-beta: oauth-2025-04-20`); rotates proactively `300 s` before expiry via `POST https://platform.claude.com/v1/oauth/token`.

### 3. Codex (`codex` · `CX`)
- **Quota Windows:** `Session 5h`, `Weekly`, `Spark 5h`, `Spark Weekly`, `Credits`.
- **Windows Auth Sources:** `$CODEX_HOME/auth.json`, `~/.config/codex/auth.json`, `%USERPROFILE%\.codex\auth.json`, `OPENAI_API_KEY` (detection only).
- **macOS Auth Sources:** Keychain `Codex Auth`, `$CODEX_HOME/auth.json`, `~/.config/codex/auth.json`, `~/.codex/auth.json`, `OPENAI_API_KEY` (detection only).
- **Endpoints & Policy:** `GET https://chatgpt.com/backend-api/wham/usage`; refreshes via `POST https://auth.openai.com/oauth/token`. API keys without ChatGPT OAuth tokens return `AuthRequired("Usage not available for API key")`.

### 4. GitHub Copilot (`github_copilot` · `GH`)
- **Quota Windows:** `Credits` (premium interactions), `Weekly` (chat & completions allowance).
- **Windows Auth Sources:** `COPILOT_GITHUB_TOKEN`, `%LOCALAPPDATA%\github-copilot\{hosts,apps}.json`, `%APPDATA%\github-copilot\{hosts,apps}.json`, `%APPDATA%\GitHub CLI\hosts.yml`, `gh auth token`.
- **macOS Auth Sources:** `COPILOT_GITHUB_TOKEN`, Keychain `gh:github.com`, `~/.config/github-copilot/{hosts,apps}.json`, `~/.config/gh/hosts.yml`, `gh auth token`.
- **Endpoints:** `GET https://api.github.com/copilot_internal/user`.

### 5. Cursor (`cursor` · `CR`)
- **Quota Windows:** `Weekly` (total / Auto / API usage), `Extra usage` (on-demand spend).
- **Windows Auth Sources:** `~/.cursor/{cli-config,auth}.json`, read-only `SqlitePager` on `%APPDATA%\Cursor\User\globalStorage\state.vscdb`.
- **macOS Auth Sources:** Keychain `cursor-access-token` / `cursor-refresh-token`, `~/.cursor/{cli-config,auth}.json`, read-only `SqlitePager` on `~/Library/Application Support/Cursor/User/globalStorage/state.vscdb`.
- **Endpoints & Encrypted Token Policy:** Connect-RPC `POST https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage` and `GetPlanInfo`. Tokens prefixed with `cursor-safe-storage:v1:` are never decrypted with elevation; Skive prompts for `agent login`.

### 6. Kiro (`kiro` · `KR`)
- **Quota Windows:** `Credits`, `Extra usage`.
- **Auth Sources:** `~/.aws/sso/cache/kiro-auth-token*.json` (plus `<clientIdHash>.json`), `KIRO_API_KEY` (with validated `KIRO_REGION` / `AWS_REGION`, default `us-east-1`).
- **Endpoints:** `GET https://q.<region>.amazonaws.com/getUsageLimits?origin=AI_EDITOR&resourceType=AGENTIC_REQUEST`; refreshes via `POST https://oidc.<region>.amazonaws.com/token`.

### 7. Z.ai (`zai` · `ZA`)
- **Quota Windows:** `Session 5h`, `Daily`, `Weekly`, `Web searches`.
- **Auth Sources:** `ZAI_API_KEY`, `~/.claude/settings.json` (`ANTHROPIC_BASE_URL` matching `api.z.ai` / `open.bigmodel.cn`), OpenCode `auth.json`.
- **Endpoints:** `GET https://api.z.ai/api/monitor/usage/quota/limit` or `https://open.bigmodel.cn/api/monitor/usage/quota/limit` (retries once without `Bearer ` prefix on legacy Zhipu keys).

### 8. Grok (`grok` · `GK`)
- **Quota Windows:** `Weekly`.
- **Auth Sources:** `~/.grok/auth.json`, `~/.grok/config.json`, `GROK_API_KEY`.
- **Endpoints:** `https://cli-chat-proxy.grok.com/v1/billing?format=credits` and `https://api.x.ai/v1/billing` (handles HTTP `412`).

### 9. Devin (`devin` · `DV`)
- **Quota Windows:** `Daily`, `Weekly` (ACU consumption).
- **Auth Sources:** `~/.local/share/devin/credentials.toml`, `%LOCALAPPDATA%\devin\credentials.toml` (Windows), `~/Library/Application Support/devin/credentials.toml` (macOS), `DEVIN_API_KEY`.
- **Endpoints:** Connect-RPC `POST https://server.codeium.com/exa.seat_management_pb.SeatManagementService/GetUserStatus`.

### 10. Command Code (`command_code` · `CM`)
- **Quota Windows:** `Session 5h`, `Weekly`.
- **Auth Sources:** `COMMAND_CODE_API_KEY`, `~/.commandcode/auth.json`.
- **Endpoints:** `GET https://api.commandcode.ai/alpha/whoami?limits=1` and `GET https://api.commandcode.ai/alpha/billing/credits`.

### 11. Token Harbor (`token_harbor` · `TH`)
- **Quota Windows:** `Weekly`.
- **Auth Sources:** `TOKENHARBOR_API_KEY` / `TOKEN_HARBOR_API_KEY`, `~/.tokenharbor/config.json`, `~/.claude/settings.json` (`tokenharbor.ai`).
- **Endpoints:** `GET https://tokenharbor.ai/api/cli/free-tier`.

### 12. OpenRouter (`openrouter` · `OR`)
- **Quota Windows:** `Credit balance`, `Daily`, `Weekly`.
- **Auth Sources:** `OPENROUTER_API_KEY` (+ optional `OPENROUTER_MANAGEMENT_KEY`), OpenCode `auth.json`.
- **Endpoints:** `GET https://openrouter.ai/api/v1/auth/key` and `GET https://openrouter.ai/api/v1/credits`.

### 13. Gemini CLI (`gemini_cli` · `GC`)
- **Quota Windows:** `Session 5h`, `Weekly`.
- **Auth Sources:** `~/.gemini/oauth_creds.json`, `~/.gemini/google_accounts.json`.
- **Endpoints:** `https://oauth2.googleapis.com/token` plus Code Assist `loadCodeAssist` / `retrieveUserQuotaSummary`.

### 14. 9Router (`nine_router` · `9R`)
- **Quota Windows:** `Session 5h` (`Active Models`), `Weekly` (`Provider Pools`).
- **Auth Sources:** `nine_router_url` (`http://127.0.0.1:20128` default), optional `NINE_ROUTER_API_KEY`; bounded `250 ms` TCP loopback probe.
- **Endpoints:** `GET <nine_router_url>/v1/models` (`1.5 s` timeout).

### 15. Local Activity (`local_activity` · `LA`)
- **Quota Windows:** `Daily` (`Local Activity`).
- **Sources (Offline, Read-Only):** `~/.claude`, `~/.codex`, OpenCode, Hermes, `~/.t3` (max depth `3`, max `400` entries per root; modification timestamps only).
