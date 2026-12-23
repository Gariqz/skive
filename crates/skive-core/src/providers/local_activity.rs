use crate::auth_discovery::{home_dir, local_data_dir};
use crate::config::AppConfig;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{RefreshManager, UsageProvider};
use chrono::{DateTime, Duration, Utc};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::LocalActivity
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        let tools = default_tool_directories();
        let summary = scan_local_activity(&tools, Utc::now());
        summary.installed_tools > 0
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let tools = default_tool_directories();
        let summary = scan_local_activity(&tools, now);

        if summary.installed_tools == 0 {
            return RefreshManager::not_configured_snapshot(
                ProviderId::LocalActivity,
                "No local AI agent directories detected (~/.claude, ~/.codex, opencode, hermes, ~/.t3)",
            );
        }

        let noun = if summary.active_tools == 1 {
            "tool"
        } else {
            "tools"
        };
        let detail = if summary.recent_files > 0 {
            format!(
                "{} local {} active · {} files (24h)",
                summary.active_tools, noun, summary.recent_files
            )
        } else {
            format!("{} local {} active", summary.active_tools, noun)
        };

        let win = QuotaWindow::new(QuotaKind::Daily, 0.0, None)
            .with_label("Local Activity")
            .with_detail(detail);

        let snap = mgr.record_success(
            ProviderId::LocalActivity,
            AccountSnapshot {
                account_id: "local-activity".into(),
                account_label: "Local Agents".into(),
                plan_name: Some(format!("{} installed", summary.installed_tools)),
                windows: vec![win],
                fetched_at: Some(now),
                freshness: FreshnessState::Current,
            },
        );

        ProviderSnapshot {
            provider: ProviderId::LocalActivity,
            accounts: vec![snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalActivitySummary {
    pub installed_tools: usize,
    pub active_tools: usize,
    pub recent_files: usize,
    pub active_tool_names: Vec<String>,
}

fn default_tool_directories() -> Vec<(&'static str, Vec<PathBuf>)> {
    let home = home_dir();
    let local = local_data_dir();

    let mut claude_paths = Vec::new();
    let mut codex_paths = Vec::new();
    let mut opencode_paths = Vec::new();
    let mut hermes_paths = Vec::new();
    let mut t3_paths = Vec::new();

    if let Some(h) = &home {
        claude_paths.push(h.join(".claude"));
        codex_paths.push(h.join(".codex"));
        opencode_paths.push(h.join(".local").join("share").join("opencode"));
        hermes_paths.push(h.join(".hermes"));
        t3_paths.push(h.join(".t3"));
    }
    if let Some(l) = &local {
        let oc = l.join("opencode");
        if !opencode_paths.contains(&oc) {
            opencode_paths.push(oc);
        }
        let hm = l.join("hermes");
        if !hermes_paths.contains(&hm) {
            hermes_paths.push(hm);
        }
    }

    vec![
        ("Claude", claude_paths),
        ("Codex", codex_paths),
        ("OpenCode", opencode_paths),
        ("Hermes", hermes_paths),
        ("T3", t3_paths),
    ]
}

pub fn scan_local_activity(
    tools: &[(&str, Vec<PathBuf>)],
    now: DateTime<Utc>,
) -> LocalActivitySummary {
    let cutoff = now - Duration::hours(24);
    let mut installed_tools = 0usize;
    let mut active_tools = 0usize;
    let mut recent_files = 0usize;
    let mut active_tool_names = Vec::new();

    for (name, paths) in tools {
        let existing: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
        if existing.is_empty() {
            continue;
        }
        installed_tools += 1;

        let mut tool_recent = 0usize;
        for dir in existing {
            tool_recent += count_recent_entries_bounded(dir, cutoff, 3, 400);
        }

        if tool_recent > 0 {
            active_tools += 1;
            recent_files += tool_recent;
            active_tool_names.push((*name).to_string());
        }
    }

    LocalActivitySummary {
        installed_tools,
        active_tools,
        recent_files,
        active_tool_names,
    }
}

fn count_recent_entries_bounded(
    root: &Path,
    cutoff: DateTime<Utc>,
    max_depth: usize,
    max_entries: usize,
) -> usize {
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut visited = 0usize;
    let mut recent = 0usize;

    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry_res in rd {
            if visited >= max_entries {
                return recent;
            }
            visited += 1;
            let Ok(entry) = entry_res else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                if let Ok(mtime) = meta.modified() {
                    let dt: DateTime<Utc> = mtime.into();
                    if dt >= cutoff {
                        recent += 1;
                    }
                }
            } else if meta.is_dir() && depth < max_depth {
                stack.push((entry.path(), depth + 1));
            }
        }
    }

    recent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_active_tools_across_directories_purely_locally() {
        let base = std::env::temp_dir().join(format!("skive_local_act_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);

        let claude_dir = base.join(".claude").join("projects");
        let codex_dir = base.join(".codex").join("sessions");
        let hermes_dir = base.join("hermes");
        fs::create_dir_all(&claude_dir).unwrap();
        fs::create_dir_all(&codex_dir).unwrap();
        fs::create_dir_all(&hermes_dir).unwrap();

        fs::write(claude_dir.join("session.jsonl"), "{}").unwrap();
        fs::write(codex_dir.join("run.jsonl"), "{}").unwrap();
        // hermes_dir exists (installed) but has no recent files (inactive)

        let now = Utc::now();
        let tools = vec![
            ("Claude", vec![base.join(".claude")]),
            ("Codex", vec![base.join(".codex")]),
            ("Hermes", vec![hermes_dir]),
            ("T3", vec![base.join(".t3_missing")]),
        ];

        let summary = scan_local_activity(&tools, now);
        assert_eq!(summary.installed_tools, 3);
        assert_eq!(summary.active_tools, 2);
        assert_eq!(summary.recent_files, 2);
        assert_eq!(summary.active_tool_names, vec!["Claude", "Codex"]);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn excludes_files_older_than_24_hours() {
        let base = std::env::temp_dir().join(format!("skive_local_old_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir = base.join(".claude");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("old.json"), "{}").unwrap();

        // Simulate "now" being 48 hours in the future so the file appears >24h old
        let future_now = Utc::now() + Duration::hours(48);
        let tools = vec![("Claude", vec![dir])];
        let summary = scan_local_activity(&tools, future_now);
        assert_eq!(summary.installed_tools, 1);
        assert_eq!(summary.active_tools, 0);
        assert_eq!(summary.recent_files, 0);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn missing_directories_report_zero_installed_tools() {
        let base = std::env::temp_dir().join(format!("skive_local_none_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let tools = vec![("Claude", vec![base.join("nope")])];
        let summary = scan_local_activity(&tools, Utc::now());
        assert_eq!(summary.installed_tools, 0);
        assert_eq!(summary.active_tools, 0);
    }
}
