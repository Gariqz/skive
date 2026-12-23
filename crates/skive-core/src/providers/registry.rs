use crate::config::AppConfig;
use crate::model::{ProviderId, ProviderSnapshot};
use crate::providers::{
    antigravity, claude_code, codex, command_code, copilot, cursor, devin, gemini_cli, grok,
    kiro, local_activity, nine_router, openrouter, token_harbor, zai, RefreshManager,
    UsageProvider,
};
use chrono::{DateTime, Utc};

static ANTIGRAVITY: antigravity::Provider = antigravity::Provider;
static CLAUDE_CODE: claude_code::Provider = claude_code::Provider;
static CODEX: codex::Provider = codex::Provider;
static COPILOT: copilot::Provider = copilot::Provider;
static CURSOR: cursor::Provider = cursor::Provider;
static KIRO: kiro::Provider = kiro::Provider;
static ZAI: zai::Provider = zai::Provider;
static GROK: grok::Provider = grok::Provider;
static DEVIN: devin::Provider = devin::Provider;
static COMMAND_CODE: command_code::Provider = command_code::Provider;
static TOKEN_HARBOR: token_harbor::Provider = token_harbor::Provider;
static NINE_ROUTER: nine_router::Provider = nine_router::Provider;
static LOCAL_ACTIVITY: local_activity::Provider = local_activity::Provider;
static OPENROUTER: openrouter::Provider = openrouter::Provider;
static GEMINI_CLI: gemini_cli::Provider = gemini_cli::Provider;

pub fn provider_for(id: ProviderId) -> &'static dyn UsageProvider {
    match id {
        ProviderId::Antigravity => &ANTIGRAVITY,
        ProviderId::ClaudeCode => &CLAUDE_CODE,
        ProviderId::Codex => &CODEX,
        ProviderId::GitHubCopilot => &COPILOT,
        ProviderId::Cursor => &CURSOR,
        ProviderId::Kiro => &KIRO,
        ProviderId::Zai => &ZAI,
        ProviderId::Grok => &GROK,
        ProviderId::Devin => &DEVIN,
        ProviderId::CommandCode => &COMMAND_CODE,
        ProviderId::TokenHarbor => &TOKEN_HARBOR,
        ProviderId::NineRouter => &NINE_ROUTER,
        ProviderId::LocalActivity => &LOCAL_ACTIVITY,
        ProviderId::OpenRouter => &OPENROUTER,
        ProviderId::GeminiCli => &GEMINI_CLI,
    }
}

pub fn all_providers() -> Vec<&'static dyn UsageProvider> {
    ProviderId::ALL.into_iter().map(provider_for).collect()
}

pub fn detect_all_providers(cfg: &AppConfig) -> Vec<(ProviderId, bool)> {
    ProviderId::ALL
        .into_iter()
        .map(|id| (id, provider_for(id).detect_auth(cfg)))
        .collect()
}

/// Refreshes all enabled providers concurrently in parallel scoped threads while
/// isolating and re-merging per-provider `RefreshManager` state cleanly.
pub fn refresh_all_enabled(
    cfg: &AppConfig,
    mgr: &mut RefreshManager,
    now: DateTime<Utc>,
) -> Vec<ProviderSnapshot> {
    let enabled: Vec<(usize, ProviderId)> = cfg
        .providers
        .iter()
        .enumerate()
        .filter(|(_, p)| p.enabled)
        .map(|(idx, p)| (idx, p.id))
        .collect();

    let mut per_provider: Vec<(usize, ProviderId, RefreshManager)> = enabled
        .into_iter()
        .map(|(idx, id)| (idx, id, mgr.take_provider_state(id)))
        .collect();

    let results: Vec<(usize, RefreshManager, ProviderSnapshot)> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(per_provider.len());
        for (idx, id, mut local_mgr) in per_provider.drain(..) {
            handles.push(s.spawn(move || {
                let provider = provider_for(id);
                let snap = provider.refresh(cfg, &mut local_mgr, now);
                (idx, local_mgr, snap)
            }));
        }
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect()
    });

    let mut ordered: Vec<(usize, ProviderSnapshot)> = Vec::with_capacity(results.len());
    for (idx, local_mgr, snap) in results {
        mgr.merge_provider_state(local_mgr);
        ordered.push((idx, snap));
    }
    ordered.sort_by_key(|(idx, _)| *idx);
    ordered.into_iter().map(|(_, s)| s).collect()
}

/// Kept for compatibility with legacy call sites; returns real refreshed snapshots for enabled providers.
pub fn build_registry_snapshots(
    cfg: &AppConfig,
    mgr: &mut RefreshManager,
    now: DateTime<Utc>,
) -> Vec<ProviderSnapshot> {
    refresh_all_enabled(cfg, mgr, now)
}
