use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    Antigravity,
    NineRouter,
    ClaudeCode,
    Codex,
    Cursor,
    GitHubCopilot,
    Kiro,
    Zai,
    Grok,
    Devin,
    CommandCode,
    TokenHarbor,
    LocalActivity,
    OpenRouter,
    GeminiCli,
}

impl ProviderId {
    pub const ALL: [ProviderId; 15] = [
        ProviderId::Antigravity,
        ProviderId::ClaudeCode,
        ProviderId::Codex,
        ProviderId::GitHubCopilot,
        ProviderId::Cursor,
        ProviderId::Kiro,
        ProviderId::Zai,
        ProviderId::Grok,
        ProviderId::Devin,
        ProviderId::CommandCode,
        ProviderId::TokenHarbor,
        ProviderId::OpenRouter,
        ProviderId::GeminiCli,
        ProviderId::NineRouter,
        ProviderId::LocalActivity,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::NineRouter => "nine_router",
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::GitHubCopilot => "github_copilot",
            Self::Kiro => "kiro",
            Self::Zai => "zai",
            Self::Grok => "grok",
            Self::Devin => "devin",
            Self::CommandCode => "command_code",
            Self::TokenHarbor => "token_harbor",
            Self::LocalActivity => "local_activity",
            Self::OpenRouter => "openrouter",
            Self::GeminiCli => "gemini_cli",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        let norm = slug.trim().to_ascii_lowercase().replace('-', "_");
        Self::ALL.into_iter().find(|p| p.slug() == norm)
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::NineRouter => "9Router",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::GitHubCopilot => "GitHub Copilot",
            Self::Kiro => "Kiro",
            Self::Zai => "Z.ai",
            Self::Grok => "Grok",
            Self::Devin => "Devin",
            Self::CommandCode => "Command Code",
            Self::TokenHarbor => "Token Harbor",
            Self::LocalActivity => "Local Activity",
            Self::OpenRouter => "OpenRouter",
            Self::GeminiCli => "Gemini CLI",
        }
    }

    pub fn short_code(self) -> &'static str {
        match self {
            Self::Antigravity => "AG",
            Self::NineRouter => "9R",
            Self::ClaudeCode => "CC",
            Self::Codex => "CX",
            Self::Cursor => "CR",
            Self::GitHubCopilot => "GH",
            Self::Kiro => "KR",
            Self::Zai => "ZA",
            Self::Grok => "GK",
            Self::Devin => "DV",
            Self::CommandCode => "CM",
            Self::TokenHarbor => "TH",
            Self::LocalActivity => "LA",
            Self::OpenRouter => "OR",
            Self::GeminiCli => "GC",
        }
    }

    pub fn is_live_supported(self) -> bool {
        true
    }

    pub fn supported_windows(self) -> &'static [QuotaKind] {
        match self {
            Self::Antigravity => &[
                QuotaKind::Session5h,
                QuotaKind::Weekly7d,
                QuotaKind::ArgonWeekly,
                QuotaKind::ClaudePool5h,
                QuotaKind::ClaudePoolWeekly,
            ],
            Self::NineRouter => &[QuotaKind::Session5h, QuotaKind::Weekly7d],
            Self::ClaudeCode => &[
                QuotaKind::Session5h,
                QuotaKind::Weekly7d,
                QuotaKind::SonnetWeekly,
                QuotaKind::FableWeekly,
                QuotaKind::ExtraUsage,
            ],
            Self::Codex => &[
                QuotaKind::Session5h,
                QuotaKind::Weekly7d,
                QuotaKind::Spark5h,
                QuotaKind::SparkWeekly,
                QuotaKind::Credits,
            ],
            Self::Cursor => &[QuotaKind::Weekly7d, QuotaKind::ExtraUsage],
            Self::GitHubCopilot => &[QuotaKind::Credits, QuotaKind::Weekly7d],
            Self::Kiro => &[QuotaKind::Credits, QuotaKind::ExtraUsage],
            Self::Zai => &[
                QuotaKind::Session5h,
                QuotaKind::Daily,
                QuotaKind::Weekly7d,
                QuotaKind::WebSearches,
            ],
            Self::Grok => &[QuotaKind::Weekly7d],
            Self::Devin => &[QuotaKind::Daily, QuotaKind::Weekly7d],
            Self::CommandCode => &[QuotaKind::Session5h, QuotaKind::Weekly7d],
            Self::TokenHarbor => &[QuotaKind::Weekly7d],
            Self::LocalActivity => &[QuotaKind::Daily],
            Self::OpenRouter => &[QuotaKind::Balance, QuotaKind::Daily, QuotaKind::Weekly7d],
            Self::GeminiCli => &[QuotaKind::Session5h, QuotaKind::Weekly7d],
        }
    }

    pub fn subtitle_hint(self) -> &'static str {
        match self {
            Self::Antigravity => "Gemini 5h/Weekly, Argon Weekly, Claude pool",
            Self::NineRouter => "Local 9Router proxy pools & model health",
            Self::ClaudeCode => "Session, Weekly, Sonnet, Fable & extra usage",
            Self::Codex => "Session, Weekly, Spark limits & credits",
            Self::Cursor => "Total, Auto, API & personal on-demand spend",
            Self::GitHubCopilot => "Premium credits, chat & completions",
            Self::Kiro => "Credits, free trial & overage spend",
            Self::Zai => "GLM session, weekly & web search limits",
            Self::Grok => "Weekly quota via Grok CLI",
            Self::Devin => "Daily & weekly ACU quota",
            Self::CommandCode => "5h session & weekly limits",
            Self::TokenHarbor => "Weekly pass & free models allowance",
            Self::LocalActivity => "Local Claude, Codex, OpenCode & Hermes activity",
            Self::OpenRouter => "Credit balance, daily & weekly API spend",
            Self::GeminiCli => "Gemini CLI OAuth daily/weekly quota",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaKind {
    Session5h,
    Weekly7d,
    ArgonWeekly,
    ClaudePool5h,
    ClaudePoolWeekly,
    SonnetWeekly,
    FableWeekly,
    Spark5h,
    SparkWeekly,
    Credits,
    ExtraUsage,
    Daily,
    WebSearches,
    Balance,
}

impl QuotaKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Session5h => "Session 5h",
            Self::Weekly7d => "Weekly",
            Self::ArgonWeekly => "Argon Weekly",
            Self::ClaudePool5h => "Claude 5h",
            Self::ClaudePoolWeekly => "Claude Weekly",
            Self::SonnetWeekly => "Sonnet Weekly",
            Self::FableWeekly => "Fable Weekly",
            Self::Spark5h => "Spark 5h",
            Self::SparkWeekly => "Spark Weekly",
            Self::Credits => "Credits",
            Self::ExtraUsage => "Extra usage",
            Self::Daily => "Daily",
            Self::WebSearches => "Web searches",
            Self::Balance => "Credit balance",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Session5h => "5h",
            Self::Weekly7d => "7d",
            Self::ArgonWeekly => "Arg",
            Self::ClaudePool5h => "C5h",
            Self::ClaudePoolWeekly => "C7d",
            Self::SonnetWeekly => "Son",
            Self::FableWeekly => "Fab",
            Self::Spark5h => "S5h",
            Self::SparkWeekly => "S7d",
            Self::Credits => "Cr",
            Self::ExtraUsage => "Ext",
            Self::Daily => "1d",
            Self::WebSearches => "Web",
            Self::Balance => "Bal",
        }
    }

    pub fn window_secs(self) -> u64 {
        match self {
            Self::Session5h | Self::ClaudePool5h | Self::Spark5h => 5 * 3600,
            Self::Daily => 24 * 3600,
            Self::Weekly7d
            | Self::ArgonWeekly
            | Self::ClaudePoolWeekly
            | Self::SonnetWeekly
            | Self::FableWeekly
            | Self::SparkWeekly => 7 * 86400,
            Self::Credits | Self::ExtraUsage | Self::WebSearches | Self::Balance => 30 * 86400,
        }
    }

    pub fn is_session_paced(self) -> bool {
        self.window_secs() <= 24 * 3600
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NumberMode {
    #[default]
    Left,
    Used,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaHealth {
    Healthy,
    Caution,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub kind: QuotaKind,
    pub label: String,
    pub short_label: String,
    pub used_percent: f64,
    pub resets_at: Option<DateTime<Utc>>,
    pub window_secs: u64,
    pub extra_detail: Option<String>,
}

impl QuotaWindow {
    pub fn new(kind: QuotaKind, used_percent: f64, resets_at: Option<DateTime<Utc>>) -> Self {
        Self {
            kind,
            label: kind.label().to_string(),
            short_label: kind.short_label().to_string(),
            used_percent: used_percent.clamp(0.0, 100.0),
            resets_at,
            window_secs: kind.window_secs(),
            extra_detail: None,
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.extra_detail = Some(detail.into());
        self
    }

    pub fn remaining_percent(&self) -> f64 {
        (100.0 - self.used_percent).clamp(0.0, 100.0)
    }

    pub fn display_percent(&self, mode: NumberMode) -> f64 {
        match mode {
            NumberMode::Left => self.remaining_percent(),
            NumberMode::Used => self.used_percent.clamp(0.0, 100.0),
        }
    }

    pub fn health(&self) -> QuotaHealth {
        let left = self.remaining_percent();
        if left > 50.0 {
            QuotaHealth::Healthy
        } else if left > 20.0 {
            QuotaHealth::Caution
        } else {
            QuotaHealth::Critical
        }
    }

    pub fn elapsed_fraction(&self, now: DateTime<Utc>) -> Option<f64> {
        let reset = self.resets_at?;
        if self.window_secs == 0 {
            return None;
        }
        let length = Duration::seconds(self.window_secs as i64);
        let start = reset - length;
        if now < start {
            return Some(0.0);
        }
        if now >= reset {
            return Some(1.0);
        }
        let elapsed_ms = (now - start).num_milliseconds() as f64;
        let total_ms = (self.window_secs as f64) * 1000.0;
        Some((elapsed_ms / total_ms).clamp(0.0, 1.0))
    }

    pub fn pace_tick_fraction(&self, mode: NumberMode, now: DateTime<Utc>) -> Option<f64> {
        let elapsed = self.elapsed_fraction(now)?;
        Some(match mode {
            NumberMode::Left => (1.0 - elapsed).clamp(0.0, 1.0),
            NumberMode::Used => elapsed.clamp(0.0, 1.0),
        })
    }

    pub fn pace_exhaustion(&self, now: DateTime<Utc>) -> Option<Duration> {
        if !self.kind.is_session_paced() || self.window_secs == 0 {
            return None;
        }
        let reset = self.resets_at?;
        if now >= reset {
            return None;
        }
        if self.used_percent < 5.0 || self.used_percent >= 100.0 {
            return None;
        }
        let length = Duration::seconds(self.window_secs as i64);
        let start = reset - length;
        let elapsed_secs = (now - start).num_seconds() as f64;
        if elapsed_secs < 60.0 {
            return None;
        }
        let rate_per_sec = self.used_percent / elapsed_secs;
        if rate_per_sec <= 0.0 {
            return None;
        }
        let secs_to_exhaust = self.remaining_percent() / rate_per_sec;
        let secs_to_reset = (reset - now).num_seconds() as f64;
        if secs_to_exhaust < secs_to_reset && secs_to_exhaust >= 1.0 {
            Some(Duration::seconds(secs_to_exhaust.round() as i64))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum FreshnessState {
    Current,
    Stale { reason: String },
    RateLimited { retry_at: Option<DateTime<Utc>> },
    AuthRequired { message: String },
    Unavailable { reason: String },
    NotConfigured { hint: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountSnapshot {
    pub account_id: String,
    pub account_label: String,
    pub plan_name: Option<String>,
    pub windows: Vec<QuotaWindow>,
    pub fetched_at: Option<DateTime<Utc>>,
    pub freshness: FreshnessState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderSnapshot {
    pub provider: ProviderId,
    pub accounts: Vec<AccountSnapshot>,
    pub active_account_idx: usize,
    pub refreshing: bool,
}

impl ProviderSnapshot {
    pub fn active_account(&self) -> Option<&AccountSnapshot> {
        self.accounts
            .get(self.active_account_idx)
            .or_else(|| self.accounts.first())
    }
}

pub fn format_duration_compact(dur: Duration) -> String {
    let total_secs = dur.num_seconds().max(0);
    if total_secs < 60 {
        return "<1m".to_string();
    }
    let total_mins = total_secs / 60;
    let days = total_mins / (24 * 60);
    let hours = (total_mins % (24 * 60)) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins:02}m")
    } else {
        format!("{mins}m")
    }
}

pub fn format_reset_line(resets_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(reset) = resets_at else {
        return "No reset time".to_string();
    };
    let local_reset = reset.with_timezone(&Local);
    let clock = if (reset - now).num_hours() >= 24 {
        local_reset.format("%a %H:%M").to_string()
    } else {
        local_reset.format("%H:%M").to_string()
    };
    if reset <= now {
        return format!("Resetting ({clock})");
    }
    let delta = format_duration_compact(reset - now);
    format!("Resets in {delta} · {clock}")
}

pub fn format_relative_age(fetched_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(t) = fetched_at else {
        return "Never updated".to_string();
    };
    let secs = (now - t).num_seconds().max(0);
    if secs < 45 {
        "Updated just now".to_string()
    } else if secs < 3600 {
        format!("Updated {}m ago", secs / 60)
    } else {
        format!("Updated {}h ago", secs / 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_count_and_slug_roundtrip() {
        assert_eq!(ProviderId::ALL.len(), 15);
        for p in ProviderId::ALL {
            assert_eq!(ProviderId::from_slug(p.slug()), Some(p));
            assert!(p.is_live_supported());
        }
    }

    #[test]
    fn quota_window_percent_and_health() {
        let w = QuotaWindow::new(QuotaKind::Session5h, 32.0, None);
        assert_eq!(w.remaining_percent(), 68.0);
        assert_eq!(w.display_percent(NumberMode::Left), 68.0);
        assert_eq!(w.display_percent(NumberMode::Used), 32.0);
        assert_eq!(w.health(), QuotaHealth::Healthy);

        let w2 = QuotaWindow::new(QuotaKind::Weekly7d, 65.0, None);
        assert_eq!(w2.remaining_percent(), 35.0);
        assert_eq!(w2.health(), QuotaHealth::Caution);

        let w3 = QuotaWindow::new(QuotaKind::ArgonWeekly, 88.0, None);
        assert_eq!(w3.remaining_percent(), 12.0);
        assert_eq!(w3.health(), QuotaHealth::Critical);
    }

    #[test]
    fn pace_warning_only_for_session_windows_before_reset() {
        let now = Utc::now();
        let reset = now + Duration::hours(4);
        let session = QuotaWindow::new(QuotaKind::Session5h, 50.0, Some(reset));
        let eta = session.pace_exhaustion(now).expect("pace should warn");
        assert!((eta.num_minutes() - 60).abs() <= 1);

        let weekly = QuotaWindow::new(QuotaKind::Weekly7d, 80.0, Some(now + Duration::days(5)));
        assert!(weekly.pace_exhaustion(now).is_none());

        let tiny = QuotaWindow::new(QuotaKind::Session5h, 3.0, Some(reset));
        assert!(tiny.pace_exhaustion(now).is_none());

        let slow = QuotaWindow::new(QuotaKind::Session5h, 10.0, Some(reset));
        assert!(slow.pace_exhaustion(now).is_none());
    }

    #[test]
    fn elapsed_fraction_bounds() {
        let now = Utc::now();
        let w = QuotaWindow::new(QuotaKind::Session5h, 25.0, Some(now + Duration::minutes(150)));
        let frac = w.elapsed_fraction(now).unwrap();
        assert!((frac - 0.5).abs() < 0.01);

        let w2 = QuotaWindow::new(QuotaKind::Session5h, 40.0, Some(now + Duration::minutes(225)));
        assert!((w2.pace_tick_fraction(NumberMode::Used, now).unwrap() - 0.25).abs() < 0.01);
        assert!((w2.pace_tick_fraction(NumberMode::Left, now).unwrap() - 0.75).abs() < 0.01);
    }

    #[test]
    fn duration_formatting_is_clean() {
        assert_eq!(format_duration_compact(Duration::seconds(30)), "<1m");
        assert_eq!(format_duration_compact(Duration::minutes(42)), "42m");
        assert_eq!(format_duration_compact(Duration::minutes(134)), "2h 14m");
        assert_eq!(format_duration_compact(Duration::hours(77)), "3d 5h");
    }

    #[test]
    fn snapshot_json_roundtrip_matches_bridge_schema() {
        let now = Utc::now();
        let snap = ProviderSnapshot {
            provider: ProviderId::OpenRouter,
            accounts: vec![AccountSnapshot {
                account_id: "default".into(),
                account_label: "OpenRouter".into(),
                plan_name: Some("Pay-as-you-go".into()),
                windows: vec![QuotaWindow::new(QuotaKind::Balance, 22.0, None).with_detail("$15.60 left")],
                fetched_at: Some(now),
                freshness: FreshnessState::Current,
            }],
            active_account_idx: 0,
            refreshing: false,
        };
        let raw = serde_json::to_string(&snap).unwrap();
        let decoded: ProviderSnapshot = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, snap);
    }
}
