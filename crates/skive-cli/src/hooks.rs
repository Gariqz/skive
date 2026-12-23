//! Zero-latency shell prompt and coding-agent hook installer reading `<cache_dir>/status.json`.

use serde_json::{json, Value};
use skive_core::config::AppConfig;
use skive_core::status_cache::status_cache_path;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const MARKER_START: &str = "# skive:start";
const MARKER_END: &str = "# skive:end";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTarget {
    ClaudeCode,
    OpenCode,
    Starship,
    OhMyPosh,
    Tmux,
}

impl HookTarget {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "claude-code" | "claude" => Some(Self::ClaudeCode),
            "opencode" | "open-code" => Some(Self::OpenCode),
            "starship" => Some(Self::Starship),
            "oh-my-posh" | "omp" => Some(Self::OhMyPosh),
            "tmux" => Some(Self::Tmux),
            _ => None,
        }
    }
}

pub fn render_hook_snippet(target: HookTarget) -> String {
    let status_path = resolved_status_path_display();
    let hook_dir = resolved_hook_dir();
    match target {
        HookTarget::ClaudeCode => {
            let script_path = hook_dir.join(if cfg!(windows) {
                "skive-statusline.ps1"
            } else {
                "skive-statusline.sh"
            });
            let cmd = if cfg!(windows) {
                format!("powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\"", script_path.display())
            } else {
                format!("sh \"{}\"", script_path.display())
            };
            json!({
                "statusLine": {
                    "type": "command",
                    "command": cmd,
                    "padding": 1
                },
                "script": status_reader_script(&status_path)
            })
            .to_string()
        }
        HookTarget::OpenCode => opencode_plugin_source(&status_path),
        HookTarget::Starship => starship_block(&status_path),
        HookTarget::OhMyPosh => oh_my_posh_segment(&status_path),
        HookTarget::Tmux => {
            let script_path = hook_dir.join("skive-tmux.sh");
            tmux_block(&script_path)
        }
    }
}

pub fn install_hook(target: HookTarget, print_only: bool) -> Result<String, String> {
    if print_only {
        return Ok(render_hook_snippet(target));
    }

    let status_path = resolved_status_path_display();
    let hook_dir = resolved_hook_dir();
    fs::create_dir_all(&hook_dir).map_err(|e| format!("create hooks dir: {e}"))?;

    match target {
        HookTarget::ClaudeCode => {
            let script_name = if cfg!(windows) {
                "skive-statusline.ps1"
            } else {
                "skive-statusline.sh"
            };
            let script_path = hook_dir.join(script_name);
            write_script_file(&script_path, &status_reader_script(&status_path))?;

            let settings_path = user_home_dir()
                .ok_or_else(|| "could not locate user home directory".to_string())?
                .join(".claude")
                .join("settings.json");
            let command = if cfg!(windows) {
                format!(
                    "powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\"",
                    script_path.display()
                )
            } else {
                format!("sh \"{}\"", script_path.display())
            };
            merge_claude_settings(&settings_path, &command)?;
            Ok(format!(
                "Installed Claude Code statusLine hook:\n  script:   {}\n  settings: {}",
                script_path.display(),
                settings_path.display()
            ))
        }
        HookTarget::OpenCode => {
            let plugin_path = user_home_dir()
                .ok_or_else(|| "could not locate user home directory".to_string())?
                .join(".config")
                .join("opencode")
                .join("plugins")
                .join("skive-quota.ts");
            if let Some(parent) = plugin_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("create opencode plugins dir: {e}"))?;
            }
            backup_if_exists(&plugin_path)?;
            fs::write(&plugin_path, opencode_plugin_source(&status_path))
                .map_err(|e| format!("write opencode plugin: {e}"))?;
            Ok(format!(
                "Installed OpenCode quota plugin:\n  plugin: {}",
                plugin_path.display()
            ))
        }
        HookTarget::Starship => {
            let toml_path = user_home_dir()
                .ok_or_else(|| "could not locate user home directory".to_string())?
                .join(".config")
                .join("starship.toml");
            if let Some(parent) = toml_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("create starship config dir: {e}"))?;
            }
            let block = starship_block(&status_path);
            merge_fenced_block(&toml_path, &block)?;
            Ok(format!(
                "Installed Starship custom module:\n  config: {}",
                toml_path.display()
            ))
        }
        HookTarget::OhMyPosh => {
            let seg_path = hook_dir.join("skive.omp.json");
            backup_if_exists(&seg_path)?;
            fs::write(&seg_path, oh_my_posh_segment(&status_path))
                .map_err(|e| format!("write oh-my-posh segment: {e}"))?;
            Ok(format!(
                "Wrote Oh My Posh segment snippet (include in your theme JSON):\n  segment: {}",
                seg_path.display()
            ))
        }
        HookTarget::Tmux => {
            let script_path = hook_dir.join("skive-tmux.sh");
            write_script_file(&script_path, &posix_status_reader_sh(&status_path))?;

            let tmux_conf = user_home_dir()
                .ok_or_else(|| "could not locate user home directory".to_string())?
                .join(".tmux.conf");
            let block = tmux_block(&script_path);
            merge_fenced_block(&tmux_conf, &block)?;
            Ok(format!(
                "Installed tmux status-right hook:\n  script: {}\n  config: {}",
                script_path.display(),
                tmux_conf.display()
            ))
        }
    }
}

fn resolved_status_path_display() -> String {
    status_cache_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "$HOME/.cache/skive/status.json".to_string())
}

fn resolved_hook_dir() -> PathBuf {
    AppConfig::app_data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("hooks")
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(PathBuf::from))
    }
    #[cfg(not(target_os = "windows"))]
    {
        env::var_os("HOME").map(PathBuf::from)
    }
}

fn status_reader_script(status_path: &str) -> String {
    if cfg!(windows) {
        let escaped = status_path.replace('\'', "''");
        format!(
            "$p = '{escaped}'\nif (!(Test-Path $p)) {{ exit 0 }}\ntry {{\n  $s = Get-Content -Raw -LiteralPath $p | ConvertFrom-Json\n  $parts = @()\n  foreach ($item in $s.providers) {{\n    if ($null -ne $item.remaining_pct) {{\n      $parts += \"$($item.short_code) $([int][Math]::Round($item.remaining_pct))%\"\n    }}\n  }}\n  if ($s.best_pool) {{\n    $best = \"$($s.best_pool.display_name) $([int][Math]::Round($s.best_pool.remaining_percent))%\"\n    if ($parts.Count -gt 0) {{ Write-Output (\"$($parts -join ' | ')  best: $best\") }} else {{ Write-Output \"best: $best\" }}\n  }} elseif ($parts.Count -gt 0) {{\n    Write-Output ($parts -join ' | ')\n  }}\n}} catch {{ exit 0 }}\n"
        )
    } else {
        posix_status_reader_sh(status_path)
    }
}

fn posix_status_reader_sh(status_path: &str) -> String {
    let escaped = status_path.replace('\'', "'\\''");
    format!(
        "#!/bin/sh\nSTATUS_FILE='{escaped}'\n[ -r \"$STATUS_FILE\" ] || exit 0\nif command -v jq >/dev/null 2>&1; then\n  jq -r '[.providers[] | select(.remaining_pct != null) | \"\\(.short_code) \\(.remaining_pct | round)%\"] | join(\" | \")' \"$STATUS_FILE\" 2>/dev/null\nelif command -v python3 >/dev/null 2>&1; then\n  python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(\" | \".join(f\"{{p[\"short_code\"]}} {{round(p[\"remaining_pct\"])}}%\" for p in d.get(\"providers\",[]) if p.get(\"remaining_pct\") is not None))' \"$STATUS_FILE\" 2>/dev/null\nfi\n"
    )
}

fn starship_block(status_path: &str) -> String {
    let cmd = if cfg!(windows) {
        let escaped = status_path.replace('\'', "''");
        format!(
            "powershell -NoProfile -Command \"$p='{escaped}'; if (Test-Path $p) {{ $s=Get-Content -Raw $p|ConvertFrom-Json; ($s.providers|?{{$null -ne $_.remaining_pct}}|%{{ \\\"$($_.short_code) $([int][Math]::Round($_.remaining_pct))%\\\" }}) -join ' ' }}\""
        )
    } else {
        let escaped = status_path.replace('\'', "'\\''");
        format!(
            "jq -r '[.providers[] | select(.remaining_pct != null) | \"\\(.short_code) \\(.remaining_pct | round)%\"] | join(\" \")' '{escaped}' 2>/dev/null"
        )
    };
    let when_cmd = if cfg!(windows) {
        format!("powershell -NoProfile -Command \"exit [int](!(Test-Path '{}'))\"", status_path.replace('\'', "''"))
    } else {
        format!("test -r '{}'", status_path.replace('\'', "'\\''"))
    };
    format!(
        "{MARKER_START}\n[custom.skive]\ncommand = '''{cmd}'''\nwhen = '''{when_cmd}'''\nformat = \"[$output]($style) \"\nstyle = \"dimmed cyan\"\n{MARKER_END}\n"
    )
}

fn oh_my_posh_segment(status_path: &str) -> String {
    serde_json::to_string_pretty(&json!({
        "type": "command",
        "style": "plain",
        "foreground": "#2AC4D6",
        "template": "{{ if .Output }} {{ .Output }} {{ end }}",
        "properties": {
            "shell": if cfg!(windows) { "pwsh" } else { "sh" },
            "command": if cfg!(windows) {
                let escaped = status_path.replace('\'', "''");
                format!("$p='{escaped}'; if(Test-Path $p){{$s=Get-Content -Raw $p|ConvertFrom-Json; ($s.providers|?{{$null -ne $_.remaining_pct}}|%{{ \"$($_.short_code) $([int][Math]::Round($_.remaining_pct))%\" }}) -join ' '}}")
            } else {
                let escaped = status_path.replace('\'', "'\\''");
                format!("jq -r '[.providers[] | select(.remaining_pct != null) | \"\\(.short_code) \\(.remaining_pct | round)%\"] | join(\" \")' '{escaped}' 2>/dev/null")
            }
        }
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

fn tmux_block(script_path: &Path) -> String {
    format!(
        "{MARKER_START}\nset -g status-right-length 80\nset -ag status-right \" #(\\\"{}\\\") \"\n{MARKER_END}\n",
        script_path.display()
    )
}

fn opencode_plugin_source(status_path: &str) -> String {
    let escaped = status_path.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "// Skive zero-latency quota status helper for OpenCode (reads status.json directly).\nimport {{ readFileSync }} from \"node:fs\";\n\nconst STATUS_PATH = \"{escaped}\";\n\nexport function readSkiveStatus() {{\n  try {{\n    return JSON.parse(readFileSync(STATUS_PATH, \"utf8\"));\n  }} catch {{\n    return null;\n  }}\n}}\n\nexport default async function SkiveQuotaPlugin() {{\n  return {{\n    \"session.created\": async () => {{\n      const status = readSkiveStatus();\n      if (!status?.best_pool) return;\n      const best = status.best_pool;\n      if (process.env.SKIVE_VERBOSE === \"1\") {{\n        console.error(`[skive] best pool: ${{best.display_name}} (${{Math.round(best.remaining_percent)}}% left on ${{best.window_label}})`);\n      }}\n    }},\n  }};\n}}\n"
    )
}

fn write_script_file(path: &Path, content: &str) -> Result<(), String> {
    fs::write(path, content).map_err(|e| format!("write hook script {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

fn backup_if_exists(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let bak_name = format!(
        "{}.bak",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("config")
    );
    let bak_path = path.with_file_name(bak_name);
    fs::copy(path, &bak_path).map_err(|e| format!("backup {}: {e}", path.display()))?;
    Ok(())
}

fn merge_claude_settings(path: &Path, command: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create .claude dir: {e}"))?;
    }
    backup_if_exists(path)?;
    let mut root: Value = if path.exists() {
        let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("existing {} is invalid JSON (aborting merge): {e}", path.display()))?
    } else {
        json!({})
    };

    let obj = root
        .as_object_mut()
        .ok_or_else(|| format!("{} root must be a JSON object", path.display()))?;
    obj.insert(
        "statusLine".to_string(),
        json!({
            "type": "command",
            "command": command,
            "padding": 1
        }),
    );

    let encoded = serde_json::to_vec_pretty(&root).map_err(|e| format!("serialize settings: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &encoded).map_err(|e| format!("write temp settings: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("replace settings: {e}"))?;
    Ok(())
}

fn merge_fenced_block(path: &Path, block: &str) -> Result<(), String> {
    backup_if_exists(path)?;
    let existing = fs::read_to_string(path).unwrap_or_default();
    let updated = replace_or_append_fenced(&existing, block);
    fs::write(path, updated).map_err(|e| format!("write {}: {e}", path.display()))
}

fn replace_or_append_fenced(existing: &str, block: &str) -> String {
    if let Some(start) = existing.find(MARKER_START) {
        if let Some(rel_end) = existing[start..].find(MARKER_END) {
            let end = start + rel_end + MARKER_END.len();
            let after = existing[end..].strip_prefix('\n').unwrap_or(&existing[end..]);
            return format!("{}{}{}", &existing[..start], block, after);
        }
    }
    if existing.is_empty() {
        block.to_string()
    } else if existing.ends_with('\n') {
        format!("{existing}\n{block}")
    } else {
        format!("{existing}\n\n{block}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_hook_targets() {
        assert_eq!(HookTarget::parse("claude-code"), Some(HookTarget::ClaudeCode));
        assert_eq!(HookTarget::parse("opencode"), Some(HookTarget::OpenCode));
        assert_eq!(HookTarget::parse("starship"), Some(HookTarget::Starship));
        assert_eq!(HookTarget::parse("oh-my-posh"), Some(HookTarget::OhMyPosh));
        assert_eq!(HookTarget::parse("tmux"), Some(HookTarget::Tmux));
        assert_eq!(HookTarget::parse("invalid"), None);
    }

    #[test]
    fn print_snippets_reference_status_json_without_cli_spawn() {
        for target in [
            HookTarget::ClaudeCode,
            HookTarget::OpenCode,
            HookTarget::Starship,
            HookTarget::OhMyPosh,
            HookTarget::Tmux,
        ] {
            let out = render_hook_snippet(target);
            assert!(!out.trim().is_empty());
            assert!(!out.contains("skive-cli snapshot"), "hook should avoid spawning snapshot CLI");
        }
    }

    #[test]
    fn fenced_merge_is_idempotent() {
        let initial = "add_newline = false\n";
        let block_v1 = format!("{MARKER_START}\n[custom.skive]\ncommand = 'v1'\n{MARKER_END}\n");
        let block_v2 = format!("{MARKER_START}\n[custom.skive]\ncommand = 'v2'\n{MARKER_END}\n");

        let once = replace_or_append_fenced(initial, &block_v1);
        let twice = replace_or_append_fenced(&once, &block_v2);
        assert_eq!(twice.matches(MARKER_START).count(), 1);
        assert!(twice.contains("command = 'v2'"));
        assert!(!twice.contains("command = 'v1'"));
        assert!(twice.contains("add_newline = false"));
    }

    #[test]
    fn claude_settings_merge_preserves_existing_keys_and_backs_up() {
        let tmp = std::env::temp_dir().join("skive_claude_settings_merge_test.json");
        let bak = tmp.with_file_name("skive_claude_settings_merge_test.json.bak");
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&bak);

        fs::write(&tmp, r#"{"model":"claude-sonnet-4","permissions":{"allow":[]}}"#).unwrap();
        merge_claude_settings(&tmp, "sh /tmp/skive-statusline.sh").unwrap();

        assert!(bak.exists());
        let val: Value = serde_json::from_str(&fs::read_to_string(&tmp).unwrap()).unwrap();
        assert_eq!(val["model"], "claude-sonnet-4");
        assert_eq!(val["statusLine"]["command"], "sh /tmp/skive-statusline.sh");

        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&bak);
    }
}
