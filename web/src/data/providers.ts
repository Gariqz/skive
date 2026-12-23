export interface ProviderDoc {
  id: string;
  shortCode: string;
  name: string;
  logoPath: string;
  category: 'agent' | 'ide' | 'router' | 'local';
  platforms: ('windows' | 'macos')[];
  authMethods: string[];
  windowsSources: string[];
  macosSources: string[];
  windowsTracked: string[];
  endpointSummary: string;
  notes: string;
}

export const PROVIDERS: ProviderDoc[] = [
  {
    id: 'antigravity',
    shortCode: 'AG',
    name: 'Antigravity',
    logoPath: '/assets/logos/antigravity.png',
    category: 'agent',
    platforms: ['windows', 'macos'],
    authMethods: [
      'Tier 1: agy usage --json CLI probe',
      'Tier 2: Native HTTPS/HTTP LS probe',
      'Tier 3: state.vscdb, T3, Keychain & CredReadW',
      'Tier 4: DPAPI / Keychain / portable vault',
    ],
    windowsSources: [
      'agy usage --json (local Antigravity CLI, 4s timeout)',
      'Running language_server / agy process (native HTTPS/HTTP loopback + --csrf_token)',
      '%LOCALAPPDATA%\\Skive\\accounts.dpapi (auto-migrates legacy %LOCALAPPDATA%\\Brim\\accounts.dpapi)',
      'Windows Credential Manager (CredReadW), state.vscdb (read-only SqlitePager), and T3 state',
      '~/.antigravity/, %APPDATA%\\Antigravity\\, %LOCALAPPDATA%\\Antigravity\\',
      'SKIVE_ANTIGRAVITY_CLIENT_ID / SKIVE_ANTIGRAVITY_CLIENT_SECRET or antigravity-oauth.json',
    ],
    macosSources: [
      'agy usage --json (local Antigravity CLI, 4s timeout)',
      'Running language_server / agy process (ps -ax + lsof HTTPS/HTTP loopback)',
      'Login Keychain: dev.gariqz.skive.accounts (account antigravity)',
      'Login Keychain: gemini (antigravity, supports go-keyring-base64:)',
      '~/Library/Application Support/Antigravity/, state.vscdb (read-only), and T3 state',
      'SKIVE_ANTIGRAVITY_CLIENT_ID / SKIVE_ANTIGRAVITY_CLIENT_SECRET',
    ],
    windowsTracked: ['Session 5h', 'Weekly', 'Argon Weekly', 'Claude 5h', 'Claude Weekly'],
    endpointSummary:
      'POST https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary and loadCodeAssist, with local agy CLI and LS GetUserStatus probes.',
    notes:
      'Skive probes four tiers in order before reporting AuthRequired. It never fails over a daily host 5xx or timeout onto production, and accounts export/import moves DPAPI or Keychain tokens portably with --passphrase-env.',
  },
  {
    id: 'claude_code',
    shortCode: 'CC',
    name: 'Claude Code',
    logoPath: '/assets/logos/claude_code.png',
    category: 'agent',
    platforms: ['windows', 'macos'],
    authMethods: ['OAuth credentials file', 'Environment variable', 'macOS Login Keychain'],
    windowsSources: [
      '$CLAUDE_CONFIG_DIR/.credentials.json',
      '%USERPROFILE%\\.claude\\.credentials.json',
      'CLAUDE_CODE_OAUTH_TOKEN (raw token or JSON payload)',
    ],
    macosSources: [
      'Login Keychain: Claude Code-credentials (plus hashed $CLAUDE_CONFIG_DIR suffix when set)',
      '$CLAUDE_CONFIG_DIR/.credentials.json',
      '~/.claude/.credentials.json',
      'CLAUDE_CODE_OAUTH_TOKEN (raw token or JSON payload)',
    ],
    windowsTracked: ['Session 5h', 'Weekly', 'Sonnet Weekly', 'Fable Weekly', 'Extra usage'],
    endpointSummary:
      'GET https://api.anthropic.com/api/oauth/usage (header anthropic-beta: oauth-2025-04-20); rotates via POST https://platform.claude.com/v1/oauth/token.',
    notes:
      'Requires the user:profile scope when a scopes array is present. When an OAuth token is within 300 seconds of expiry, Skive rotates it proactively and updates writable file-backed credentials atomically.',
  },
  {
    id: 'codex',
    shortCode: 'CX',
    name: 'Codex',
    logoPath: '/assets/logos/codex.png',
    category: 'agent',
    platforms: ['windows', 'macos'],
    authMethods: ['ChatGPT OAuth tokens', 'macOS Login Keychain', 'OPENAI_API_KEY detection'],
    windowsSources: [
      '$CODEX_HOME/auth.json',
      '~/.config/codex/auth.json',
      '%USERPROFILE%\\.codex\\auth.json',
      'OPENAI_API_KEY (detected, prompts for codex login)',
    ],
    macosSources: [
      'Login Keychain: Codex Auth',
      '$CODEX_HOME/auth.json',
      '~/.config/codex/auth.json',
      '~/.codex/auth.json',
      'OPENAI_API_KEY (detected, prompts for codex login)',
    ],
    windowsTracked: ['Session 5h', 'Weekly', 'Spark 5h', 'Spark Weekly', 'Credits'],
    endpointSummary:
      'GET https://chatgpt.com/backend-api/wham/usage (ChatGPT-Account-Id header when available); refreshes via POST https://auth.openai.com/oauth/token.',
    notes:
      'Subscription quota windows apply strictly to ChatGPT OAuth sessions created by codex login. If only OPENAI_API_KEY is present without ChatGPT OAuth tokens, Skive reports AuthRequired ("Usage not available for API key"). Proactive OAuth refresh runs 300 seconds before expiry or after 8 days since last_refresh.',
  },
  {
    id: 'github_copilot',
    shortCode: 'GH',
    name: 'GitHub Copilot',
    logoPath: '/assets/logos/github_copilot.png',
    category: 'ide',
    platforms: ['windows', 'macos'],
    authMethods: [
      'Environment variable',
      'Copilot hosts.json / apps.json',
      'GitHub CLI hosts.yml or gh auth token',
      'macOS Login Keychain',
    ],
    windowsSources: [
      'COPILOT_GITHUB_TOKEN',
      '%LOCALAPPDATA%\\github-copilot\\hosts.json and apps.json',
      '%APPDATA%\\github-copilot\\hosts.json and apps.json',
      '~/.config/github-copilot/hosts.json and apps.json',
      '%APPDATA%\\GitHub CLI\\hosts.yml and %APPDATA%\\gh\\hosts.yml',
      '~/.config/gh/hosts.yml',
      'gh auth token (1.5s timeout fallback)',
    ],
    macosSources: [
      'COPILOT_GITHUB_TOKEN',
      'Login Keychain: gh:github.com (supports go-keyring-base64:)',
      '~/.config/github-copilot/hosts.json and apps.json',
      '~/.config/gh/hosts.yml',
      'gh auth token (1.5s timeout fallback)',
    ],
    windowsTracked: ['Credits', 'Weekly'],
    endpointSummary: 'GET https://api.github.com/copilot_internal/user.',
    notes:
      'Tracks premium interaction credits alongside chat and completions allowance using your existing Copilot IDE files or GitHub CLI token.',
  },
  {
    id: 'cursor',
    shortCode: 'CR',
    name: 'Cursor',
    logoPath: '/assets/logos/cursor.png',
    category: 'ide',
    platforms: ['windows', 'macos'],
    authMethods: ['Cursor CLI auth files', 'Read-only SQLite + WAL inspection', 'macOS Login Keychain'],
    windowsSources: [
      '~/.cursor/cli-config.json',
      '~/.cursor/auth.json',
      '%APPDATA%\\Cursor\\User\\globalStorage\\state.vscdb (read-only SqlitePager)',
    ],
    macosSources: [
      'Login Keychain: cursor-access-token and cursor-refresh-token',
      '~/.cursor/cli-config.json',
      '~/.cursor/auth.json',
      '~/Library/Application Support/Cursor/User/globalStorage/state.vscdb (read-only SqlitePager)',
    ],
    windowsTracked: ['Weekly', 'Extra usage'],
    endpointSummary:
      'Connect-RPC POST https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage and GetPlanInfo (Connect-Protocol-Version: 1).',
    notes:
      'Inspects state.vscdb read-only with a pure-Rust SqlitePager without locking the editor. When Cursor stores an OS-encrypted token starting with cursor-safe-storage:v1:, Skive does not attempt OS keychain decryption or elevation; it shows AuthRequired and points you to agent login.',
  },
  {
    id: 'kiro',
    shortCode: 'KR',
    name: 'Kiro',
    logoPath: '/assets/logos/kiro.png',
    category: 'ide',
    platforms: ['windows', 'macos'],
    authMethods: ['AWS SSO token cache', 'Environment variable'],
    windowsSources: [
      '~/.aws/sso/cache/kiro-auth-token.json',
      '~/.aws/sso/cache/kiro-auth-token-cli.json',
      '~/.aws/sso/cache/<clientIdHash>.json',
      'KIRO_API_KEY (with KIRO_REGION or AWS_REGION, default us-east-1)',
    ],
    macosSources: [
      '~/.aws/sso/cache/kiro-auth-token.json',
      '~/.aws/sso/cache/kiro-auth-token-cli.json',
      '~/.aws/sso/cache/<clientIdHash>.json',
      'KIRO_API_KEY (with KIRO_REGION or AWS_REGION, default us-east-1)',
    ],
    windowsTracked: ['Credits', 'Extra usage'],
    endpointSummary:
      'GET https://q.<region>.amazonaws.com/getUsageLimits?origin=AI_EDITOR&resourceType=AGENTIC_REQUEST; refreshes via POST https://oidc.<region>.amazonaws.com/token.',
    notes:
      'Validates AWS region syntax strictly against ^[a-z]{2}(-[a-z]+)+-\\d+$ and refreshes AWS SSO OIDC tokens 300 seconds before expiry.',
  },
  {
    id: 'zai',
    shortCode: 'ZA',
    name: 'Z.ai',
    logoPath: '/assets/logos/zai.png',
    category: 'router',
    platforms: ['windows', 'macos'],
    authMethods: ['Environment variable', 'Claude settings base URL match', 'OpenCode auth.json'],
    windowsSources: [
      'ZAI_API_KEY (and optional ZAI_BASE_URL)',
      '~/.claude/settings.json (when ANTHROPIC_BASE_URL points to api.z.ai or open.bigmodel.cn)',
      '%LOCALAPPDATA%\\opencode\\auth.json (keys: zai-coding-plan, zai, zhipuai-coding-plan, zhipuai)',
      '~/.local/share/opencode/auth.json',
    ],
    macosSources: [
      'ZAI_API_KEY (and optional ZAI_BASE_URL)',
      '~/.claude/settings.json (when ANTHROPIC_BASE_URL points to api.z.ai or open.bigmodel.cn)',
      '~/.local/share/opencode/auth.json (keys: zai-coding-plan, zai, zhipuai-coding-plan, zhipuai)',
    ],
    windowsTracked: ['Session 5h', 'Daily', 'Weekly', 'Web searches'],
    endpointSummary:
      'GET https://api.z.ai/api/monitor/usage/quota/limit or https://open.bigmodel.cn/api/monitor/usage/quota/limit.',
    notes:
      'Retries once without the Bearer prefix when authenticating legacy Zhipu API keys.',
  },
  {
    id: 'grok',
    shortCode: 'GK',
    name: 'Grok',
    logoPath: '/assets/logos/grok.png',
    category: 'agent',
    platforms: ['windows', 'macos'],
    authMethods: ['Grok CLI auth/config files', 'Environment variable'],
    windowsSources: [
      '~/.grok/auth.json',
      '~/.grok/config.json (optional custom baseUrl or billingUrl)',
      'GROK_API_KEY (and optional GROK_BASE_URL)',
    ],
    macosSources: [
      '~/.grok/auth.json',
      '~/.grok/config.json (optional custom baseUrl or billingUrl)',
      'GROK_API_KEY (and optional GROK_BASE_URL)',
    ],
    windowsTracked: ['Weekly'],
    endpointSummary:
      'GET https://cli-chat-proxy.grok.com/v1/billing?format=credits and https://api.x.ai/v1/billing.',
    notes:
      'Handles HTTP 412 gracefully when an account does not expose a personal team quota.',
  },
  {
    id: 'devin',
    shortCode: 'DV',
    name: 'Devin',
    logoPath: '/assets/logos/devin.png',
    category: 'agent',
    platforms: ['windows', 'macos'],
    authMethods: ['Devin credentials.toml', 'Environment variable'],
    windowsSources: [
      '~/.local/share/devin/credentials.toml',
      '%LOCALAPPDATA%\\devin\\credentials.toml',
      'DEVIN_API_KEY',
    ],
    macosSources: [
      '~/.local/share/devin/credentials.toml',
      '~/Library/Application Support/devin/credentials.toml',
      'DEVIN_API_KEY',
    ],
    windowsTracked: ['Daily', 'Weekly'],
    endpointSummary:
      'Connect-RPC POST https://server.codeium.com/exa.seat_management_pb.SeatManagementService/GetUserStatus (or custom serverUrl from credentials.toml).',
    notes: 'Tracks daily and weekly ACU consumption and supports custom serverUrl overrides in credentials.toml.',
  },
  {
    id: 'command_code',
    shortCode: 'CM',
    name: 'Command Code',
    logoPath: '/assets/logos/command_code.png',
    category: 'agent',
    platforms: ['windows', 'macos'],
    authMethods: ['Environment variable', 'Local auth JSON'],
    windowsSources: ['COMMAND_CODE_API_KEY', '~/.commandcode/auth.json'],
    macosSources: ['COMMAND_CODE_API_KEY', '~/.commandcode/auth.json'],
    windowsTracked: ['Session 5h', 'Weekly'],
    endpointSummary:
      'GET https://api.commandcode.ai/alpha/whoami?limits=1 and GET https://api.commandcode.ai/alpha/billing/credits.',
    notes: 'Reads session and weekly rate limits alongside remaining billing credits.',
  },
  {
    id: 'token_harbor',
    shortCode: 'TH',
    name: 'Token Harbor',
    logoPath: '/assets/logos/token_harbor.png',
    category: 'router',
    platforms: ['windows', 'macos'],
    authMethods: ['Environment variable', 'Token Harbor config JSON', 'Claude settings base URL match'],
    windowsSources: [
      'TOKENHARBOR_API_KEY or TOKEN_HARBOR_API_KEY',
      '~/.tokenharbor/config.json',
      '~/.claude/settings.json (when ANTHROPIC_BASE_URL targets tokenharbor.ai)',
    ],
    macosSources: [
      'TOKENHARBOR_API_KEY or TOKEN_HARBOR_API_KEY',
      '~/.tokenharbor/config.json',
      '~/.claude/settings.json (when ANTHROPIC_BASE_URL targets tokenharbor.ai)',
    ],
    windowsTracked: ['Weekly'],
    endpointSummary: 'GET https://tokenharbor.ai/api/cli/free-tier.',
    notes:
      'Tracks weekly pass and free-tier model allowance, surfacing an email-verification hint when the API returns HTTP 403 email_verification_required.',
  },
  {
    id: 'openrouter',
    shortCode: 'OR',
    name: 'OpenRouter',
    logoPath: '/assets/logos/openrouter.png',
    category: 'router',
    platforms: ['windows', 'macos'],
    authMethods: ['Environment variable', 'OpenCode auth.json'],
    windowsSources: [
      'OPENROUTER_API_KEY',
      'OPENROUTER_MANAGEMENT_KEY (optional, enables /credits)',
      '%LOCALAPPDATA%\\opencode\\auth.json (openrouter key)',
      '~/.local/share/opencode/auth.json (openrouter key)',
    ],
    macosSources: [
      'OPENROUTER_API_KEY',
      'OPENROUTER_MANAGEMENT_KEY (optional, enables /credits)',
      '~/.local/share/opencode/auth.json (openrouter key)',
    ],
    windowsTracked: ['Credit balance', 'Daily', 'Weekly'],
    endpointSummary: 'GET https://openrouter.ai/api/v1/auth/key and GET https://openrouter.ai/api/v1/credits.',
    notes:
      'Reads daily and weekly spend limits from /auth/key and retrieves account credit balances when a management key is configured.',
  },
  {
    id: 'gemini_cli',
    shortCode: 'GC',
    name: 'Gemini CLI',
    logoPath: '/assets/logos/gemini_cli.png',
    category: 'agent',
    platforms: ['windows', 'macos'],
    authMethods: ['Gemini OAuth credentials JSON'],
    windowsSources: ['~/.gemini/oauth_creds.json', '~/.gemini/google_accounts.json'],
    macosSources: ['~/.gemini/oauth_creds.json', '~/.gemini/google_accounts.json'],
    windowsTracked: ['Session 5h', 'Weekly'],
    endpointSummary:
      'Google OAuth refresh (https://oauth2.googleapis.com/token) plus Code Assist loadCodeAssist and retrieveUserQuotaSummary.',
    notes:
      'Reads the active email from google_accounts.json or the JWT id_token and filters Code Assist quota buckets down to Session 5h and Weekly.',
  },
  {
    id: 'nine_router',
    shortCode: '9R',
    name: '9Router',
    logoPath: '/assets/logos/nine_router.png',
    category: 'router',
    platforms: ['windows', 'macos'],
    authMethods: ['Loopback TCP probe (250 ms)', 'Config nine_router_url', 'Optional API key'],
    windowsSources: [
      '%LOCALAPPDATA%\\Skive\\config.json (nine_router_url, defaults to http://127.0.0.1:20128)',
      'NINE_ROUTER_API_KEY (optional)',
    ],
    macosSources: [
      '~/Library/Application Support/Skive/config.json (nine_router_url, defaults to http://127.0.0.1:20128)',
      'NINE_ROUTER_API_KEY (optional)',
    ],
    windowsTracked: ['Session 5h', 'Weekly'],
    endpointSummary: 'GET <nine_router_url>/v1/models (1.5s timeout, zero cloud transmission).',
    notes:
      'Discovery performs a bounded 250 ms TCP handshake against 127.0.0.1, localhost, or ::1 and maps active models and provider pools into Session 5h and Weekly windows.',
  },
  {
    id: 'local_activity',
    shortCode: 'LA',
    name: 'Local Activity',
    logoPath: '/assets/logos/local_activity.png',
    category: 'local',
    platforms: ['windows', 'macos'],
    authMethods: ['100% offline directory metadata scan'],
    windowsSources: [
      '~/.claude',
      '~/.codex',
      '%LOCALAPPDATA%\\opencode and ~/.local/share/opencode',
      '%LOCALAPPDATA%\\hermes and ~/.hermes',
      '~/.t3',
    ],
    macosSources: [
      '~/.claude',
      '~/.codex',
      '~/.local/share/opencode',
      '~/.hermes',
      '~/.t3',
    ],
    windowsTracked: ['Daily'],
    endpointSummary: 'Offline metadata scan only; makes zero network requests.',
    notes:
      'Walks local tool directories read-only (max depth 3, max 400 entries per root) and counts files modified within the last 24 hours without reading or uploading transcript contents.',
  },
];
