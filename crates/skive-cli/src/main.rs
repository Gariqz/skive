mod hooks;
mod state;

use chrono::{DateTime, Utc};
use hooks::{install_hook, HookTarget};
use serde::{Deserialize, Serialize};
use skive_core::advisor::{self, BestPoolRecommendation, TaskWeight};
use skive_core::config::{AppConfig, NotchPlacement, ThemeMode};
use skive_core::crypto_store::{export_encrypted_vault, import_encrypted_vault, AccountsStore};
use skive_core::ledger::UsageLedger;
use skive_core::mcp::{self, QuotaDataSource};
use skive_core::model::{
    format_duration_compact, format_relative_age, format_reset_line, FreshnessState, NumberMode,
    ProviderId, ProviderSnapshot, QuotaKind,
};
use skive_core::providers::antigravity::perform_oauth_login;
use skive_core::providers::registry::detect_all_providers;
use skive_core::status_cache::{run_local_server, status_cache_path, FeedState};
use state::{refresh_and_persist, RefreshStateFile};
use std::env;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Snapshot {
        json: bool,
    },
    Providers {
        json: bool,
    },
    ConfigGet {
        key: Option<String>,
        json: bool,
    },
    ConfigSet {
        key: String,
        value: String,
    },
    ConfigToggleProvider {
        slug: String,
        field: ProviderToggleField,
        explicit_value: Option<bool>,
    },
    Doctor {
        json: bool,
    },
    Version {
        json: bool,
    },
    Mcp,
    Advisor {
        weight: TaskWeight,
        json: bool,
    },
    Preflight {
        provider: String,
        weight: TaskWeight,
        json: bool,
    },
    Serve {
        port: u16,
        interval_secs: u64,
    },
    HooksInstall {
        target: HookTarget,
        print_only: bool,
    },
    AuthLogin {
        provider: String,
    },
    AuthList {
        json: bool,
    },
    AuthRemove {
        id: String,
    },
    AccountsExport {
        file: String,
        passphrase_env: String,
    },
    AccountsImport {
        file: String,
        passphrase_env: String,
    },
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProviderToggleField {
    Enabled,
    Notch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnapshotResponse {
    generated_at: DateTime<Utc>,
    config: AppConfig,
    snapshots: Vec<ProviderSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    best_pool: Option<BestPoolRecommendation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ProviderDescriptor {
    id: ProviderId,
    slug: String,
    display_name: String,
    short_code: String,
    subtitle_hint: String,
    enabled: bool,
    show_in_notch: bool,
    pinned_windows: Vec<QuotaKind>,
    auth_detected: bool,
    supported_windows: Vec<QuotaKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct DoctorProviderStatus {
    id: ProviderId,
    slug: String,
    display_name: String,
    enabled: bool,
    show_in_notch: bool,
    auth_detected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct DoctorReport {
    version: String,
    os: String,
    arch: String,
    app_data_dir: Option<String>,
    config_path: Option<String>,
    config_exists: bool,
    status_cache_path: Option<String>,
    ledger_path: Option<String>,
    refresh_state_path: Option<String>,
    refresh_minutes: u32,
    detected_count: usize,
    enabled_count: usize,
    providers: Vec<DoctorProviderStatus>,
}

#[derive(Debug, Clone, Serialize)]
struct StoredAccountSummary {
    id: String,
    provider: &'static str,
    label: String,
    email_display: Option<String>,
    plan_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct VersionOutput {
    name: &'static str,
    version: &'static str,
}

#[derive(Debug, Clone, Serialize)]
struct AdvisorOutput {
    generated_at: DateTime<Utc>,
    task_weight: TaskWeight,
    best_pool: Option<BestPoolRecommendation>,
    ranked: Vec<BestPoolRecommendation>,
}

struct LiveMcpSource;

impl QuotaDataSource for LiveMcpSource {
    fn fetch(&mut self) -> (Vec<ProviderSnapshot>, UsageLedger, AppConfig, DateTime<Utc>) {
        let mut cfg = AppConfig::load_default();
        cfg.normalize();
        let now = Utc::now();
        // Reuse recent snapshot for up to 60s so rapid agent calls avoid upstream hammering.
        let outcome = refresh_and_persist(&cfg, now, Some(60), true);
        (outcome.snapshots, outcome.ledger, cfg, outcome.generated_at)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run_with_args(&args) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_with_args(args: &[String]) -> Result<String, String> {
    let cmd = parse_args(args)?;
    execute_command(cmd)
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    if args.is_empty() {
        return Ok(Command::Help);
    }

    let head = args[0].as_str();
    let tail = &args[1..];

    match head {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "-V" | "--version" | "version" => {
            let json = parse_optional_json_flag(tail, "version")?;
            Ok(Command::Version { json })
        }
        "snapshot" => {
            let json = parse_optional_json_flag(tail, "snapshot")?;
            Ok(Command::Snapshot { json })
        }
        "providers" => {
            let json = parse_optional_json_flag(tail, "providers")?;
            Ok(Command::Providers { json })
        }
        "doctor" => {
            let json = parse_optional_json_flag(tail, "doctor")?;
            Ok(Command::Doctor { json })
        }
        "config" => parse_config_args(tail),
        "mcp" => {
            if !tail.is_empty() {
                return Err("usage: skive-cli mcp".into());
            }
            Ok(Command::Mcp)
        }
        "advisor" => parse_advisor_args(tail),
        "preflight" => parse_preflight_args(tail),
        "serve" => parse_serve_args(tail),
        "hooks" => parse_hooks_args(tail),
        "auth" => parse_auth_args(tail),
        "accounts" => parse_accounts_args(tail),
        other => Err(format!(
            "unknown command '{other}'. Run 'skive-cli --help' for usage."
        )),
    }
}

fn parse_optional_json_flag(args: &[String], cmd_name: &str) -> Result<bool, String> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "-h" | "--help" => return Err(usage_text()),
            other => {
                return Err(format!(
                    "unexpected argument '{other}' for '{cmd_name}'. Run 'skive-cli --help' for usage."
                ))
            }
        }
    }
    Ok(json)
}

fn parse_advisor_args(args: &[String]) -> Result<Command, String> {
    let mut weight = TaskWeight::Medium;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--weight" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value for --weight (light|medium|heavy)".to_string())?;
                weight = TaskWeight::parse(raw).ok_or_else(|| {
                    format!("invalid weight '{raw}' (expected light, medium, or heavy)")
                })?;
                i += 1;
            }
            other => return Err(format!("unexpected argument '{other}' for 'advisor'")),
        }
        i += 1;
    }
    Ok(Command::Advisor { weight, json })
}

fn parse_preflight_args(args: &[String]) -> Result<Command, String> {
    let mut provider: Option<String> = None;
    let mut weight = TaskWeight::Medium;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--weight" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value for --weight (light|medium|heavy)".to_string())?;
                weight = TaskWeight::parse(raw).ok_or_else(|| {
                    format!("invalid weight '{raw}' (expected light, medium, or heavy)")
                })?;
                i += 1;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}' for 'preflight'"));
            }
            pos => {
                if provider.is_none() {
                    provider = Some(pos.to_string());
                } else {
                    return Err(format!("unexpected argument '{pos}' for 'preflight'"));
                }
            }
        }
        i += 1;
    }
    let provider =
        provider.ok_or_else(|| "usage: skive-cli preflight <provider> [--weight light|medium|heavy] [--json]".to_string())?;
    Ok(Command::Preflight {
        provider,
        weight,
        json,
    })
}

fn parse_serve_args(args: &[String]) -> Result<Command, String> {
    let mut port: u16 = 17840;
    let mut interval_secs: u64 = 300;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value for --port".to_string())?;
                port = raw
                    .parse::<u16>()
                    .map_err(|_| format!("invalid port '{raw}'"))?;
                if port < 1024 {
                    return Err("port must be >= 1024".into());
                }
                i += 1;
            }
            "--interval-secs" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value for --interval-secs".to_string())?;
                interval_secs = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid interval_secs '{raw}'"))?;
                if interval_secs < 10 {
                    return Err("interval-secs must be >= 10".into());
                }
                i += 1;
            }
            other => return Err(format!("unexpected argument '{other}' for 'serve'")),
        }
        i += 1;
    }
    Ok(Command::Serve {
        port,
        interval_secs,
    })
}

fn parse_hooks_args(args: &[String]) -> Result<Command, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(
            "usage: skive-cli hooks install <claude-code|opencode|starship|oh-my-posh|tmux> [--print]"
                .into(),
        );
    };
    if sub != "install" {
        return Err(format!(
            "unknown hooks subcommand '{sub}' (expected 'install')"
        ));
    }
    let Some(raw_target) = args.get(1).map(String::as_str) else {
        return Err(
            "missing hook target (expected claude-code, opencode, starship, oh-my-posh, or tmux)"
                .into(),
        );
    };
    let target = HookTarget::parse(raw_target).ok_or_else(|| {
        format!("unknown hook target '{raw_target}' (expected claude-code, opencode, starship, oh-my-posh, or tmux)")
    })?;
    let mut print_only = false;
    for flag in &args[2..] {
        if flag == "--print" {
            print_only = true;
        } else {
            return Err(format!("unexpected argument '{flag}' for 'hooks install'"));
        }
    }
    Ok(Command::HooksInstall { target, print_only })
}

fn parse_auth_args(args: &[String]) -> Result<Command, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("usage: skive-cli auth <login antigravity|list [--json]|remove <id>>".into());
    };
    let rest = &args[1..];
    match sub {
        "login" => {
            if rest.len() != 1 {
                return Err("usage: skive-cli auth login antigravity".into());
            }
            Ok(Command::AuthLogin {
                provider: rest[0].clone(),
            })
        }
        "list" => {
            let json = parse_optional_json_flag(rest, "auth list")?;
            Ok(Command::AuthList { json })
        }
        "remove" => {
            if rest.len() != 1 {
                return Err("usage: skive-cli auth remove <id>".into());
            }
            Ok(Command::AuthRemove {
                id: rest[0].clone(),
            })
        }
        other => Err(format!(
            "unknown auth subcommand '{other}' (expected login, list, or remove)"
        )),
    }
}

fn parse_accounts_args(args: &[String]) -> Result<Command, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(
            "usage: skive-cli accounts <export|import> <file> --passphrase-env <VAR>".into(),
        );
    };
    let rest = &args[1..];
    let mut file: Option<String> = None;
    let mut passphrase_env: Option<String> = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--passphrase-env" => {
                let raw = rest
                    .get(i + 1)
                    .ok_or_else(|| "missing env var name for --passphrase-env".to_string())?;
                passphrase_env = Some(raw.clone());
                i += 1;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}' for 'accounts {sub}'"));
            }
            pos => {
                if file.is_none() {
                    file = Some(pos.to_string());
                } else {
                    return Err(format!("unexpected argument '{pos}' for 'accounts {sub}'"));
                }
            }
        }
        i += 1;
    }

    let file = file.ok_or_else(|| {
        format!("usage: skive-cli accounts {sub} <file> --passphrase-env <VAR>")
    })?;
    let passphrase_env = passphrase_env.ok_or_else(|| {
        format!("--passphrase-env <VAR> is required for 'accounts {sub}'")
    })?;

    match sub {
        "export" => Ok(Command::AccountsExport {
            file,
            passphrase_env,
        }),
        "import" => Ok(Command::AccountsImport {
            file,
            passphrase_env,
        }),
        other => Err(format!(
            "unknown accounts subcommand '{other}' (expected export or import)"
        )),
    }
}

fn parse_config_args(args: &[String]) -> Result<Command, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("missing config subcommand (expected 'get', 'set', or 'toggle-provider')".into());
    };
    let rest = &args[1..];

    match sub {
        "get" => {
            let mut json = true;
            let mut key: Option<String> = None;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else if arg.starts_with('-') {
                    return Err(format!("unknown flag '{arg}' for 'config get'"));
                } else if key.is_none() {
                    key = Some(arg.clone());
                } else {
                    return Err(format!("unexpected argument '{arg}' for 'config get'"));
                }
            }
            Ok(Command::ConfigGet { key, json })
        }
        "set" => {
            if rest.len() != 2 {
                return Err("usage: skive-cli config set <key> <value>".into());
            }
            Ok(Command::ConfigSet {
                key: rest[0].clone(),
                value: rest[1].clone(),
            })
        }
        "toggle-provider" => {
            if rest.len() < 2 || rest.len() > 3 {
                return Err(
                    "usage: skive-cli config toggle-provider <slug> <enabled|notch> [true|false]"
                        .into(),
                );
            }
            let field = match rest[1].trim().to_ascii_lowercase().as_str() {
                "enabled" | "track" => ProviderToggleField::Enabled,
                "notch" | "show_in_notch" => ProviderToggleField::Notch,
                other => {
                    return Err(format!(
                        "invalid provider toggle field '{other}' (expected 'enabled' or 'notch')"
                    ))
                }
            };
            let explicit_value = match rest.get(2) {
                Some(raw) => Some(parse_bool(raw)?),
                None => None,
            };
            Ok(Command::ConfigToggleProvider {
                slug: rest[0].clone(),
                field,
                explicit_value,
            })
        }
        other => Err(format!(
            "unknown config subcommand '{other}' (expected 'get', 'set', or 'toggle-provider')"
        )),
    }
}

fn execute_command(cmd: Command) -> Result<String, String> {
    match cmd {
        Command::Help => Ok(usage_text()),
        Command::Version { json } => {
            if json {
                serde_json::to_string_pretty(&VersionOutput {
                    name: "skive-cli",
                    version: VERSION,
                })
                .map_err(|e| format!("serialize version: {e}"))
            } else {
                Ok(format!("skive-cli {VERSION}"))
            }
        }
        Command::Snapshot { json } => {
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            let now = Utc::now();
            let outcome = refresh_and_persist(&cfg, now, None, false);
            let best_pool = advisor::best_available_at(
                &outcome.snapshots,
                TaskWeight::Medium,
                outcome.generated_at,
            );
            let resp = SnapshotResponse {
                generated_at: outcome.generated_at,
                config: cfg,
                snapshots: outcome.snapshots,
                best_pool,
            };
            if json {
                serde_json::to_string_pretty(&resp)
                    .map_err(|e| format!("serialize snapshot: {e}"))
            } else {
                Ok(format_snapshot_summary(&resp))
            }
        }
        Command::Providers { json } => {
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            let list = build_provider_list(&cfg);
            if json {
                serde_json::to_string_pretty(&list)
                    .map_err(|e| format!("serialize providers: {e}"))
            } else {
                Ok(format_providers_summary(&list))
            }
        }
        Command::ConfigGet { key, json } => {
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            if let Some(k) = key {
                get_config_key(&cfg, &k)
            } else if json {
                serde_json::to_string_pretty(&cfg).map_err(|e| format!("serialize config: {e}"))
            } else {
                serde_json::to_string_pretty(&cfg).map_err(|e| format!("serialize config: {e}"))
            }
        }
        Command::ConfigSet { key, value } => {
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            apply_config_set(&mut cfg, &key, &value)?;
            cfg.normalize();
            cfg.save_default()?;
            serde_json::to_string_pretty(&cfg).map_err(|e| format!("serialize config: {e}"))
        }
        Command::ConfigToggleProvider {
            slug,
            field,
            explicit_value,
        } => {
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            apply_toggle_provider(&mut cfg, &slug, field, explicit_value)?;
            cfg.normalize();
            cfg.save_default()?;
            serde_json::to_string_pretty(&cfg).map_err(|e| format!("serialize config: {e}"))
        }
        Command::Doctor { json } => {
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            let report = build_doctor_report(&cfg);
            if json {
                serde_json::to_string_pretty(&report)
                    .map_err(|e| format!("serialize doctor report: {e}"))
            } else {
                Ok(format_doctor_summary(&report))
            }
        }
        Command::Mcp => {
            let mut source = LiveMcpSource;
            mcp::run_stdio_server(&mut source)?;
            Ok(String::new())
        }
        Command::Advisor { weight, json } => {
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            let now = Utc::now();
            let outcome = refresh_and_persist(&cfg, now, Some(60), false);
            let best_pool =
                advisor::best_available_at(&outcome.snapshots, weight, outcome.generated_at);
            let ranked = advisor::rank_providers_at(&outcome.snapshots, weight, outcome.generated_at);
            let out = AdvisorOutput {
                generated_at: outcome.generated_at,
                task_weight: weight,
                best_pool,
                ranked,
            };
            if json {
                serde_json::to_string_pretty(&out)
                    .map_err(|e| format!("serialize advisor: {e}"))
            } else {
                Ok(format_advisor_summary(&out))
            }
        }
        Command::Preflight {
            provider,
            weight,
            json,
        } => {
            let id = parse_provider_identifier(&provider)
                .ok_or_else(|| format!("unknown provider slug '{provider}'"))?;
            let mut cfg = AppConfig::load_default();
            cfg.normalize();
            let now = Utc::now();
            let outcome = refresh_and_persist(&cfg, now, Some(60), false);
            let report = advisor::check_preflight_at(
                &outcome.snapshots,
                id,
                weight,
                cfg.alert_low_threshold_pct,
                outcome.generated_at,
            );
            if json {
                serde_json::to_string_pretty(&report)
                    .map_err(|e| format!("serialize preflight: {e}"))
            } else {
                let mut lines = vec![
                    format!(
                        "{} preflight ({}): {}",
                        report.display_name,
                        report.task_weight.as_str(),
                        report.verdict.as_str()
                    ),
                    format!("  Reason: {}", report.reason),
                    format!("  Action: {}", report.action_hint),
                ];
                if let Some(alt) = &report.recommended_alternative {
                    lines.push(format!(
                        "  Best alt: {} ({:.0}% left on {}, score {:.1})",
                        alt.display_name, alt.remaining_percent, alt.window_label, alt.score
                    ));
                }
                Ok(lines.join("\n"))
            }
        }
        Command::Serve {
            port,
            interval_secs,
        } => {
            eprintln!("Skive local feed listening on http://127.0.0.1:{port} (refresh every {interval_secs}s)");
            run_local_server(port, interval_secs, move || {
                let mut cfg = AppConfig::load_default();
                cfg.normalize();
                let now = Utc::now();
                let outcome = refresh_and_persist(&cfg, now, None, false);
                let best_pool = advisor::best_available_at(
                    &outcome.snapshots,
                    TaskWeight::Medium,
                    outcome.generated_at,
                );
                let ranked = advisor::rank_providers_at(
                    &outcome.snapshots,
                    TaskWeight::Medium,
                    outcome.generated_at,
                );
                let snap_resp = SnapshotResponse {
                    generated_at: outcome.generated_at,
                    config: cfg,
                    snapshots: outcome.snapshots,
                    best_pool: best_pool.clone(),
                };
                let advisor_resp = AdvisorOutput {
                    generated_at: outcome.generated_at,
                    task_weight: TaskWeight::Medium,
                    best_pool,
                    ranked,
                };
                FeedState {
                    updated_at: outcome.generated_at,
                    snapshot_json: serde_json::to_string(&snap_resp)
                        .unwrap_or_else(|_| "{}".to_string()),
                    advisor_json: serde_json::to_string(&advisor_resp)
                        .unwrap_or_else(|_| "{}".to_string()),
                    status_json: serde_json::to_string(&outcome.status_cache)
                        .unwrap_or_else(|_| "{}".to_string()),
                    version: 1,
                }
            })?;
            Ok(String::new())
        }
        Command::HooksInstall { target, print_only } => install_hook(target, print_only),
        Command::AuthLogin { provider } => {
            let norm = provider.trim().to_ascii_lowercase();
            if norm != "antigravity" {
                return Err(format!(
                    "interactive OAuth login is currently supported for 'antigravity' (got '{provider}')"
                ));
            }
            let cancel = Arc::new(AtomicBool::new(false));
            eprintln!("Opening Google sign-in in your browser for Antigravity...");
            let account = perform_oauth_login(cancel)?;
            let mut store = AccountsStore::load_default();
            let id = account.id.clone();
            let label = account.label.clone();
            let email = account.email_display.clone();
            store.upsert_antigravity(account);
            store.save_default()?;
            let email_part = email.map(|e| format!(" ({e})")).unwrap_or_default();
            Ok(format!("Signed in to Antigravity account '{label}'{email_part} [id: {id}]."))
        }
        Command::AuthList { json } => {
            let store = AccountsStore::load_default();
            let list: Vec<StoredAccountSummary> = store
                .antigravity
                .iter()
                .map(|a| StoredAccountSummary {
                    id: a.id.clone(),
                    provider: "antigravity",
                    label: a.label.clone(),
                    email_display: a.email_display.clone(),
                    plan_name: a.cached_plan.clone(),
                })
                .collect();
            if json {
                serde_json::to_string_pretty(&list)
                    .map_err(|e| format!("serialize auth list: {e}"))
            } else if list.is_empty() {
                Ok("No stored OAuth accounts. Run: skive-cli auth login antigravity".into())
            } else {
                let mut lines = vec![format!("Stored accounts ({}):", list.len())];
                for acc in list {
                    let email = acc.email_display.as_deref().unwrap_or("-");
                    let plan = acc.plan_name.as_deref().unwrap_or("-");
                    lines.push(format!(
                        "  {} [{}] {} ({email}) · {plan}",
                        acc.id, acc.provider, acc.label
                    ));
                }
                Ok(lines.join("\n"))
            }
        }
        Command::AuthRemove { id } => {
            let mut store = AccountsStore::load_default();
            let before = store.antigravity.len();
            store.antigravity.retain(|a| a.id != id);
            if store.antigravity.len() == before {
                return Err(format!("account id '{id}' not found"));
            }
            store.save_default()?;
            Ok(format!("Removed account '{id}'."))
        }
        Command::AccountsExport {
            file,
            passphrase_env,
        } => {
            let passphrase = read_passphrase_env(&passphrase_env)?;
            if file.trim().is_empty() {
                return Err("export file path must not be empty".into());
            }
            let store = AccountsStore::load_default();
            let count = store.antigravity.len();
            let blob = export_encrypted_vault(&store, &passphrase)?;
            let target = std::path::Path::new(&file);
            if let Some(parent) = target.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("create export dir: {e}"))?;
                }
            }
            let tmp = target.with_extension("skv.tmp");
            std::fs::write(&tmp, &blob).map_err(|e| format!("write temp vault: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            std::fs::rename(&tmp, target).map_err(|e| format!("replace vault file: {e}"))?;
            Ok(format!("Exported {count} account(s) to encrypted vault '{file}'."))
        }
        Command::AccountsImport {
            file,
            passphrase_env,
        } => {
            let passphrase = read_passphrase_env(&passphrase_env)?;
            if file.trim().is_empty() {
                return Err("import file path must not be empty".into());
            }
            let bytes =
                std::fs::read(&file).map_err(|e| format!("read vault file '{file}': {e}"))?;
            let imported = import_encrypted_vault(&bytes, &passphrase)?;
            let count = imported.antigravity.len();
            let mut store = AccountsStore::load_default();
            for acc in imported.antigravity {
                store.upsert_antigravity(acc);
            }
            store.save_default()?;
            Ok(format!("Imported {count} account(s) from encrypted vault '{file}'."))
        }
    }
}

fn read_passphrase_env(var_name: &str) -> Result<String, String> {
    let val = env::var(var_name)
        .map_err(|_| format!("environment variable '{var_name}' is not set"))?;
    if val.is_empty() {
        return Err(format!("environment variable '{var_name}' is empty"));
    }
    Ok(val)
}

fn build_provider_list(cfg: &AppConfig) -> Vec<ProviderDescriptor> {
    let detected = detect_all_providers(cfg);
    ProviderId::ALL
        .into_iter()
        .map(|id| {
            let pref = cfg.provider_pref(id);
            let auth_detected = detected
                .iter()
                .find(|(pid, _)| *pid == id)
                .map(|(_, ok)| *ok)
                .unwrap_or(false);
            ProviderDescriptor {
                id,
                slug: id.slug().to_string(),
                display_name: id.display_name().to_string(),
                short_code: id.short_code().to_string(),
                subtitle_hint: id.subtitle_hint().to_string(),
                enabled: pref.enabled,
                show_in_notch: pref.show_in_notch,
                pinned_windows: pref.pinned_windows.clone(),
                auth_detected,
                supported_windows: id.supported_windows().to_vec(),
            }
        })
        .collect()
}

fn build_doctor_report(cfg: &AppConfig) -> DoctorReport {
    let data_dir = AppConfig::app_data_dir();
    let config_path = data_dir.as_ref().map(|d| d.join("config.json"));
    let config_exists = config_path.as_ref().map(|p| p.exists()).unwrap_or(false);
    let detected = detect_all_providers(cfg);

    let providers: Vec<DoctorProviderStatus> = ProviderId::ALL
        .into_iter()
        .map(|id| {
            let pref = cfg.provider_pref(id);
            let auth_detected = detected
                .iter()
                .find(|(pid, _)| *pid == id)
                .map(|(_, ok)| *ok)
                .unwrap_or(false);
            DoctorProviderStatus {
                id,
                slug: id.slug().to_string(),
                display_name: id.display_name().to_string(),
                enabled: pref.enabled,
                show_in_notch: pref.show_in_notch,
                auth_detected,
            }
        })
        .collect();

    let detected_count = providers.iter().filter(|p| p.auth_detected).count();
    let enabled_count = providers.iter().filter(|p| p.enabled).count();

    DoctorReport {
        version: VERSION.to_string(),
        os: env::consts::OS.to_string(),
        arch: env::consts::ARCH.to_string(),
        app_data_dir: data_dir.map(|p| p.display().to_string()),
        config_path: config_path.map(|p| p.display().to_string()),
        config_exists,
        status_cache_path: status_cache_path().map(|p| p.display().to_string()),
        ledger_path: UsageLedger::default_path().map(|p| p.display().to_string()),
        refresh_state_path: RefreshStateFile::default_path().map(|p| p.display().to_string()),
        refresh_minutes: cfg.refresh_minutes,
        detected_count,
        enabled_count,
        providers,
    }
}

fn parse_provider_identifier(raw: &str) -> Option<ProviderId> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
    if let Some(id) = ProviderId::from_slug(&norm) {
        return Some(id);
    }
    match norm.as_str() {
        "git_hub_copilot" => Some(ProviderId::GitHubCopilot),
        "open_router" => Some(ProviderId::OpenRouter),
        "9router" => Some(ProviderId::NineRouter),
        _ => None,
    }
}

fn apply_toggle_provider(
    cfg: &mut AppConfig,
    slug: &str,
    field: ProviderToggleField,
    explicit_value: Option<bool>,
) -> Result<(), String> {
    let id = parse_provider_identifier(slug)
        .ok_or_else(|| format!("unknown provider slug '{slug}'"))?;
    let pref = cfg.provider_pref_mut(id);
    match field {
        ProviderToggleField::Enabled => {
            pref.enabled = explicit_value.unwrap_or(!pref.enabled);
        }
        ProviderToggleField::Notch => {
            pref.show_in_notch = explicit_value.unwrap_or(!pref.show_in_notch);
        }
    }
    Ok(())
}

fn apply_config_set(cfg: &mut AppConfig, key: &str, value: &str) -> Result<(), String> {
    let norm_key = key.trim().to_ascii_lowercase().replace('-', "_");
    let val = value.trim();
    match norm_key.as_str() {
        "theme" => {
            cfg.theme = match val.to_ascii_lowercase().as_str() {
                "dark" => ThemeMode::Dark,
                "light" => ThemeMode::Light,
                "system" => ThemeMode::System,
                other => {
                    return Err(format!(
                        "invalid theme '{other}' (expected 'dark', 'light', or 'system')"
                    ))
                }
            };
        }
        "number_mode" => {
            cfg.number_mode = match val.to_ascii_lowercase().as_str() {
                "left" => NumberMode::Left,
                "used" => NumberMode::Used,
                other => {
                    return Err(format!(
                        "invalid number_mode '{other}' (expected 'left' or 'used')"
                    ))
                }
            };
        }
        "placement" => {
            cfg.placement = match val.to_ascii_lowercase().replace('-', "_").as_str() {
                "notch_top_center" | "notch" => NotchPlacement::NotchTopCenter,
                "below_bar_center" | "below_bar" => NotchPlacement::BelowBarCenter,
                "top_right" => NotchPlacement::TopRight,
                "top_left" => NotchPlacement::TopLeft,
                other => {
                    return Err(format!(
                        "invalid placement '{other}' (expected 'notch_top_center', 'below_bar_center', 'top_right', or 'top_left')"
                    ))
                }
            };
        }
        "offset_x" => {
            cfg.offset_x = val
                .parse::<i32>()
                .map_err(|_| format!("invalid integer for offset_x: '{val}'"))?;
        }
        "offset_y" => {
            cfg.offset_y = val
                .parse::<i32>()
                .map_err(|_| format!("invalid integer for offset_y: '{val}'"))?;
        }
        "refresh_minutes" => {
            let mins = val
                .parse::<u32>()
                .map_err(|_| format!("invalid integer for refresh_minutes: '{val}'"))?;
            if !matches!(mins, 1 | 5 | 15 | 30 | 60) {
                return Err(format!(
                    "invalid refresh_minutes '{mins}' (expected 1, 5, 15, 30, or 60)"
                ));
            }
            cfg.refresh_minutes = mins;
        }
        "hover_to_expand" => {
            cfg.hover_to_expand = parse_bool(val)?;
        }
        "hide_in_fullscreen" => {
            cfg.hide_in_fullscreen = parse_bool(val)?;
        }
        "launch_at_login" => {
            cfg.launch_at_login = parse_bool(val)?;
        }
        "nine_router_url" => {
            if !(val.starts_with("http://") || val.starts_with("https://")) {
                return Err(format!(
                    "invalid nine_router_url '{val}' (must start with http:// or https://)"
                ));
            }
            cfg.nine_router_url = val.to_string();
        }
        "alerts_enabled" => {
            cfg.alerts_enabled = parse_bool(val)?;
        }
        "alert_low_threshold_pct" => {
            let pct = val
                .parse::<u8>()
                .map_err(|_| format!("invalid integer for alert_low_threshold_pct: '{val}'"))?;
            if pct == 0 || pct > 50 {
                return Err("alert_low_threshold_pct must be between 1 and 50".into());
            }
            cfg.alert_low_threshold_pct = pct;
        }
        "alert_pace_multiplier" => {
            let mult = val
                .parse::<f32>()
                .map_err(|_| format!("invalid number for alert_pace_multiplier: '{val}'"))?;
            if !mult.is_finite() || mult < 1.05 {
                return Err("alert_pace_multiplier must be >= 1.05".into());
            }
            cfg.alert_pace_multiplier = mult;
        }
        "alert_on_reset" => {
            cfg.alert_on_reset = parse_bool(val)?;
        }
        "webhook_url" => {
            if val.is_empty() || val.eq_ignore_ascii_case("none") {
                cfg.webhook_url = None;
            } else if val.starts_with("http://") || val.starts_with("https://") {
                cfg.webhook_url = Some(val.to_string());
            } else {
                return Err("webhook_url must start with http:// or https:// (or 'none')".into());
            }
        }
        "global_hotkey" => {
            if val.is_empty() || val.eq_ignore_ascii_case("none") {
                cfg.global_hotkey = None;
            } else {
                cfg.global_hotkey = Some(val.to_string());
            }
        }
        "monitor_target" => {
            if val.is_empty() {
                return Err("monitor_target cannot be empty".into());
            }
            cfg.monitor_target = val.to_string();
        }
        "local_api_enabled" => {
            cfg.local_api_enabled = parse_bool(val)?;
        }
        "local_api_port" => {
            let port = val
                .parse::<u16>()
                .map_err(|_| format!("invalid port for local_api_port: '{val}'"))?;
            if port < 1024 {
                return Err("local_api_port must be >= 1024".into());
            }
            cfg.local_api_port = port;
        }
        "skip_splash" => {
            cfg.skip_splash = parse_bool(val)?;
        }
        other => {
            return Err(format!(
                "unknown config key '{other}' (supported: theme, number_mode, placement, refresh_minutes, hover_to_expand, hide_in_fullscreen, launch_at_login, nine_router_url, offset_x, offset_y, alerts_enabled, alert_low_threshold_pct, alert_pace_multiplier, alert_on_reset, webhook_url, global_hotkey, monitor_target, local_api_enabled, local_api_port, skip_splash)"
            ))
        }
    }
    Ok(())
}

fn get_config_key(cfg: &AppConfig, key: &str) -> Result<String, String> {
    let norm_key = key.trim().to_ascii_lowercase().replace('-', "_");
    match norm_key.as_str() {
        "theme" => serde_json::to_string(&cfg.theme).map_err(|e| e.to_string()),
        "number_mode" => serde_json::to_string(&cfg.number_mode).map_err(|e| e.to_string()),
        "placement" => serde_json::to_string(&cfg.placement).map_err(|e| e.to_string()),
        "offset_x" => Ok(cfg.offset_x.to_string()),
        "offset_y" => Ok(cfg.offset_y.to_string()),
        "refresh_minutes" => Ok(cfg.refresh_minutes.to_string()),
        "hover_to_expand" => Ok(cfg.hover_to_expand.to_string()),
        "hide_in_fullscreen" => Ok(cfg.hide_in_fullscreen.to_string()),
        "launch_at_login" => Ok(cfg.launch_at_login.to_string()),
        "nine_router_url" => Ok(cfg.nine_router_url.clone()),
        "alerts_enabled" => Ok(cfg.alerts_enabled.to_string()),
        "alert_low_threshold_pct" => Ok(cfg.alert_low_threshold_pct.to_string()),
        "alert_pace_multiplier" => Ok(cfg.alert_pace_multiplier.to_string()),
        "alert_on_reset" => Ok(cfg.alert_on_reset.to_string()),
        "webhook_url" => Ok(cfg.webhook_url.clone().unwrap_or_default()),
        "global_hotkey" => Ok(cfg.global_hotkey.clone().unwrap_or_default()),
        "monitor_target" => Ok(cfg.monitor_target.clone()),
        "local_api_enabled" => Ok(cfg.local_api_enabled.to_string()),
        "local_api_port" => Ok(cfg.local_api_port.to_string()),
        "skip_splash" => Ok(cfg.skip_splash.to_string()),
        other => Err(format!("unknown config key '{other}'")),
    }
}

fn parse_bool(raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        other => Err(format!("invalid boolean '{other}' (expected true/false)")),
    }
}

fn format_snapshot_summary(resp: &SnapshotResponse) -> String {
    let mut lines = Vec::new();
    let mode_label = match resp.config.number_mode {
        NumberMode::Left => "left",
        NumberMode::Used => "used",
    };
    lines.push(format!(
        "Skive snapshot ({}, mode: {mode_label}, {} active providers)",
        resp.generated_at.format("%Y-%m-%d %H:%M:%S UTC"),
        resp.snapshots.len()
    ));

    if let Some(best) = &resp.best_pool {
        lines.push(format!(
            "  Best pool: {} ({:.0}% left on {}, score {:.1})",
            best.display_name, best.remaining_percent, best.window_label, best.score
        ));
    }

    if resp.snapshots.is_empty() {
        lines.push(
            "  No providers enabled. Enable one via: skive-cli config toggle-provider <slug> enabled"
                .into(),
        );
        return lines.join("\n");
    }

    for snap in &resp.snapshots {
        let header = if let Some(acc) = snap.active_account() {
            let plan = acc
                .plan_name
                .as_deref()
                .map(|p| format!(" [{p}]"))
                .unwrap_or_default();
            let freshness = format_freshness(&acc.freshness);
            let age = format_relative_age(acc.fetched_at, resp.generated_at);
            format!(
                "- {} ({}){plan}: {freshness} ({age})",
                snap.provider.display_name(),
                snap.provider.short_code()
            )
        } else {
            format!(
                "- {} ({}): no accounts",
                snap.provider.display_name(),
                snap.provider.short_code()
            )
        };
        lines.push(header);

        if let Some(acc) = snap.active_account() {
            for win in &acc.windows {
                let pct = win.display_percent(resp.config.number_mode).round() as u32;
                let reset = format_reset_line(win.resets_at, resp.generated_at);
                let detail = win
                    .extra_detail
                    .as_deref()
                    .map(|d| format!(" · {d}"))
                    .unwrap_or_default();
                let pace = win
                    .pace_exhaustion(resp.generated_at)
                    .map(|d| format!(" · Pace: ~{} left", format_duration_compact(d)))
                    .unwrap_or_default();
                lines.push(format!(
                    "    {:14} {:>3}% {mode_label}{detail} ({reset}{pace})",
                    win.label, pct
                ));
            }
        }
    }

    lines.join("\n")
}

fn format_advisor_summary(out: &AdvisorOutput) -> String {
    let mut lines = vec![format!(
        "Skive routing advisor (weight: {}, {} candidates):",
        out.task_weight.as_str(),
        out.ranked.len()
    )];
    if let Some(best) = &out.best_pool {
        lines.push(format!(
            "  Best now: {} ({:.0}% left on {}, score {:.1}) — {}",
            best.display_name, best.remaining_percent, best.window_label, best.score, best.switch_hint
        ));
    } else {
        lines.push("  Best now: none available".into());
    }
    for (idx, item) in out.ranked.iter().enumerate() {
        lines.push(format!(
            "  {}. {:<15} {:>5.1}  {:>3.0}% left  {}",
            idx + 1,
            item.display_name,
            item.score,
            item.remaining_percent,
            item.reason
        ));
    }
    lines.join("\n")
}

fn format_freshness(state: &FreshnessState) -> String {
    match state {
        FreshnessState::Current => "Current".to_string(),
        FreshnessState::Stale { reason } => format!("Stale ({reason})"),
        FreshnessState::RateLimited { retry_at } => match retry_at {
            Some(t) => format!("Rate limited until {}", t.format("%H:%M UTC")),
            None => "Rate limited".to_string(),
        },
        FreshnessState::AuthRequired { message } => format!("Auth required ({message})"),
        FreshnessState::Unavailable { reason } => format!("Unavailable ({reason})"),
        FreshnessState::NotConfigured { hint } => format!("Not configured ({hint})"),
    }
}

fn format_providers_summary(list: &[ProviderDescriptor]) -> String {
    let mut lines = vec![format!("Skive providers ({}):", list.len())];
    for item in list {
        let track = if item.enabled { "track" } else { "off" };
        let notch = if item.show_in_notch { "notch" } else { "-" };
        let auth = if item.auth_detected {
            "auth:detected"
        } else {
            "auth:none"
        };
        lines.push(format!(
            "  {:<15} [{:<2}] {:<15} {:<5} {:<5} {:<13} {}",
            item.slug,
            item.short_code,
            item.display_name,
            track,
            notch,
            auth,
            item.subtitle_hint
        ));
    }
    lines.join("\n")
}

fn format_doctor_summary(report: &DoctorReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "Skive Doctor v{} ({}/{})",
        report.version, report.os, report.arch
    ));
    lines.push(format!(
        "  Data dir:      {}",
        report.app_data_dir.as_deref().unwrap_or("(unavailable)")
    ));
    lines.push(format!(
        "  Config file:   {} ({})",
        report.config_path.as_deref().unwrap_or("(unavailable)"),
        if report.config_exists { "present" } else { "defaults" }
    ));
    lines.push(format!(
        "  Status cache:  {}",
        report.status_cache_path.as_deref().unwrap_or("(unavailable)")
    ));
    lines.push(format!(
        "  Usage ledger:  {}",
        report.ledger_path.as_deref().unwrap_or("(unavailable)")
    ));
    lines.push(format!(
        "  Refresh state: {}",
        report.refresh_state_path.as_deref().unwrap_or("(unavailable)")
    ));
    lines.push(format!("  Refresh rate:  {}m", report.refresh_minutes));
    lines.push(format!(
        "  Providers:     {}/{} enabled, {}/{} auth detected",
        report.enabled_count,
        report.providers.len(),
        report.detected_count,
        report.providers.len()
    ));
    for p in &report.providers {
        let auth = if p.auth_detected { "detected" } else { "not found" };
        let state = if p.enabled { "enabled" } else { "disabled" };
        lines.push(format!(
            "    {:<15} {:<15} {:<8} auth: {}",
            p.slug, p.display_name, state, auth
        ));
    }
    lines.join("\n")
}

fn usage_text() -> String {
    [
        "skive-cli — Cross-platform Skive AI quota engine, MCP server, and routing advisor",
        "",
        "USAGE:",
        "  skive-cli snapshot [--json]                        Refresh enabled providers and update cache/ledger",
        "  skive-cli providers [--json]                       List all 15 providers, config flags, and auth detection",
        "  skive-cli advisor [--weight light|medium|heavy] [--json]",
        "                                                     Rank providers by deterministic Headroom Score (0-100)",
        "  skive-cli preflight <provider> [--weight light|medium|heavy] [--json]",
        "                                                     Check allow / soft_brake / switch_recommended verdict",
        "  skive-cli mcp                                      Run stdio JSON-RPC 2.0 MCP quota server",
        "  skive-cli serve [--port 17840] [--interval-secs 300]",
        "                                                     Run localhost-only (127.0.0.1) HTTP/SSE feed",
        "  skive-cli hooks install <claude-code|opencode|starship|oh-my-posh|tmux> [--print]",
        "                                                     Install zero-latency prompt/agent hook reading status.json",
        "  skive-cli auth login antigravity                   Sign in via Google OAuth (PKCE) for Antigravity",
        "  skive-cli auth list [--json]                       List stored OAuth accounts (no secrets printed)",
        "  skive-cli auth remove <id>                         Remove a stored account by id",
        "  skive-cli accounts export <file> --passphrase-env <VAR>",
        "  skive-cli accounts import <file> --passphrase-env <VAR>",
        "  skive-cli config get [key]                         Print active AppConfig (or single key)",
        "  skive-cli config set <key> <val>                   Update config key",
        "  skive-cli config toggle-provider <slug> <enabled|notch> [true|false]",
        "                                                     Toggle or set provider tracking / notch pin",
        "  skive-cli doctor [--json]                          Environment, paths & credential discovery check",
        "  skive-cli version [--json]                         Print skive-cli version",
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use skive_core::model::{AccountSnapshot, QuotaWindow};

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_all_cli_commands() {
        assert_eq!(parse_args(&args(&[])).unwrap(), Command::Help);
        assert_eq!(
            parse_args(&args(&["snapshot"])).unwrap(),
            Command::Snapshot { json: false }
        );
        assert_eq!(
            parse_args(&args(&["snapshot", "--json"])).unwrap(),
            Command::Snapshot { json: true }
        );
        assert_eq!(
            parse_args(&args(&["providers", "--json"])).unwrap(),
            Command::Providers { json: true }
        );
        assert_eq!(parse_args(&args(&["mcp"])).unwrap(), Command::Mcp);
        assert_eq!(
            parse_args(&args(&["advisor", "--weight", "heavy", "--json"])).unwrap(),
            Command::Advisor {
                weight: TaskWeight::Heavy,
                json: true
            }
        );
        assert_eq!(
            parse_args(&args(&["preflight", "claude_code", "--weight", "light"])).unwrap(),
            Command::Preflight {
                provider: "claude_code".into(),
                weight: TaskWeight::Light,
                json: false
            }
        );
        assert_eq!(
            parse_args(&args(&["serve", "--port", "18080", "--interval-secs", "120"])).unwrap(),
            Command::Serve {
                port: 18080,
                interval_secs: 120
            }
        );
        assert_eq!(
            parse_args(&args(&["hooks", "install", "starship", "--print"])).unwrap(),
            Command::HooksInstall {
                target: HookTarget::Starship,
                print_only: true
            }
        );
        assert_eq!(
            parse_args(&args(&["auth", "login", "antigravity"])).unwrap(),
            Command::AuthLogin {
                provider: "antigravity".into()
            }
        );
        assert_eq!(
            parse_args(&args(&["auth", "list", "--json"])).unwrap(),
            Command::AuthList { json: true }
        );
        assert_eq!(
            parse_args(&args(&["auth", "remove", "acc-1"])).unwrap(),
            Command::AuthRemove { id: "acc-1".into() }
        );
        assert_eq!(
            parse_args(&args(&[
                "accounts",
                "export",
                "vault.skv",
                "--passphrase-env",
                "SKIVE_PASS"
            ]))
            .unwrap(),
            Command::AccountsExport {
                file: "vault.skv".into(),
                passphrase_env: "SKIVE_PASS".into()
            }
        );
        assert!(parse_args(&args(&["accounts", "export", "vault.skv"])).is_err());
        assert!(parse_args(&args(&["serve", "--port", "80"])).is_err());
        assert!(parse_args(&args(&["unknown_cmd"])).is_err());
        assert!(parse_args(&args(&["config", "set", "theme"])).is_err());
    }

    #[test]
    fn apply_config_set_validates_and_updates_keys() {
        let mut cfg = AppConfig::default();

        apply_config_set(&mut cfg, "theme", "light").unwrap();
        assert_eq!(cfg.theme, ThemeMode::Light);

        apply_config_set(&mut cfg, "number_mode", "used").unwrap();
        assert_eq!(cfg.number_mode, NumberMode::Used);

        apply_config_set(&mut cfg, "placement", "top_right").unwrap();
        assert_eq!(cfg.placement, NotchPlacement::TopRight);

        apply_config_set(&mut cfg, "refresh_minutes", "15").unwrap();
        assert_eq!(cfg.refresh_minutes, 15);

        apply_config_set(&mut cfg, "alerts_enabled", "false").unwrap();
        assert!(!cfg.alerts_enabled);

        apply_config_set(&mut cfg, "alert_low_threshold_pct", "20").unwrap();
        assert_eq!(cfg.alert_low_threshold_pct, 20);

        apply_config_set(&mut cfg, "local_api_port", "18080").unwrap();
        assert_eq!(cfg.local_api_port, 18080);

        apply_config_set(&mut cfg, "nine_router_url", "http://127.0.0.1:21000").unwrap();
        assert_eq!(cfg.nine_router_url, "http://127.0.0.1:21000");

        assert!(apply_config_set(&mut cfg, "refresh_minutes", "7").is_err());
        assert!(apply_config_set(&mut cfg, "theme", "neon").is_err());
        assert!(apply_config_set(&mut cfg, "nine_router_url", "ftp://bad").is_err());
        assert!(apply_config_set(&mut cfg, "local_api_port", "80").is_err());
    }

    #[test]
    fn toggle_provider_flips_and_sets_explicit_flags() {
        let mut cfg = AppConfig::default();
        let initial = cfg.provider_pref(ProviderId::OpenRouter).enabled;
        apply_toggle_provider(&mut cfg, "openrouter", ProviderToggleField::Enabled, None).unwrap();
        assert_eq!(cfg.provider_pref(ProviderId::OpenRouter).enabled, !initial);

        apply_toggle_provider(
            &mut cfg,
            "git_hub_copilot",
            ProviderToggleField::Notch,
            Some(true),
        )
        .unwrap();
        assert!(cfg.provider_pref(ProviderId::GitHubCopilot).show_in_notch);

        assert!(
            apply_toggle_provider(&mut cfg, "nonexistent", ProviderToggleField::Enabled, None)
                .is_err()
        );
    }

    #[test]
    fn snapshot_response_serializes_expected_json_shape() {
        let now = Utc::now();
        let resp = SnapshotResponse {
            generated_at: now,
            config: AppConfig::default(),
            snapshots: vec![ProviderSnapshot {
                provider: ProviderId::Antigravity,
                accounts: vec![AccountSnapshot {
                    account_id: "default".into(),
                    account_label: "Personal".into(),
                    plan_name: Some("Google AI Pro".into()),
                    windows: vec![QuotaWindow::new(QuotaKind::Session5h, 24.0, None)],
                    fetched_at: Some(now),
                    freshness: FreshnessState::Current,
                }],
                active_account_idx: 0,
                refreshing: false,
            }],
            best_pool: None,
        };

        let val = serde_json::to_value(&resp).unwrap();
        assert!(val.get("generated_at").and_then(|v| v.as_str()).is_some());
        assert!(val.get("config").and_then(|v| v.as_object()).is_some());
        let snaps = val.get("snapshots").and_then(|v| v.as_array()).unwrap();
        assert_eq!(snaps.len(), 1);
        assert_eq!(
            snaps[0]["accounts"][0]["freshness"]["state"].as_str(),
            Some("current")
        );
    }

    #[test]
    fn provider_list_has_all_15_entries() {
        let cfg = AppConfig::default();
        let list = build_provider_list(&cfg);
        assert_eq!(list.len(), 15);
        let ag = list.iter().find(|p| p.slug == "antigravity").unwrap();
        assert_eq!(ag.display_name, "Antigravity");
        assert_eq!(ag.short_code, "AG");
        assert!(ag.enabled);
        assert!(ag.show_in_notch);
        assert!(!ag.supported_windows.is_empty());
    }
}
