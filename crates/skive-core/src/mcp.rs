//! Zero-dependency stdio MCP (Model Context Protocol) JSON-RPC 2.0 server for Skive quotas.

use crate::advisor::{self, TaskWeight};
use crate::config::AppConfig;
use crate::ledger::{freshness_key, UsageLedger};
use crate::model::{ProviderId, ProviderSnapshot};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Supplies live or cached quota data to MCP tool handlers.
pub trait QuotaDataSource {
    fn fetch(&mut self) -> (Vec<ProviderSnapshot>, UsageLedger, AppConfig, DateTime<Utc>);
}

/// Runs the stdio MCP loop on process stdin/stdout.
pub fn run_stdio_server<S: QuotaDataSource>(source: &mut S) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_stdio_server_io(stdin.lock(), stdout.lock(), source)
}

/// Runs the line-delimited JSON-RPC 2.0 loop on generic reader/writer handles.
pub fn run_stdio_server_io<R: BufRead, W: Write, S: QuotaDataSource>(
    reader: R,
    mut writer: W,
    source: &mut S,
) -> Result<(), String> {
    for line_res in reader.lines() {
        let line = line_res.map_err(|e| format!("read stdin: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(resp) = handle_rpc_line(&line, source) {
            writer
                .write_all(resp.as_bytes())
                .and_then(|_| writer.write_all(b"\n"))
                .and_then(|_| writer.flush())
                .map_err(|e| format!("write stdout: {e}"))?;
        }
    }
    Ok(())
}

/// Processes a single JSON-RPC 2.0 line. Returns `None` for notifications (no `id`).
pub fn handle_rpc_line<S: QuotaDataSource>(line: &str, source: &mut S) -> Option<String> {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(err) => {
            return Some(rpc_error(Value::Null, -32700, &format!("Parse error: {err}")));
        }
    };

    let Some(obj) = req.as_object() else {
        return Some(rpc_error(Value::Null, -32600, "Invalid Request"));
    };
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        return Some(rpc_error(id, -32600, "Invalid Request: jsonrpc must be '2.0'"));
    }

    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        return Some(rpc_error(id, -32600, "Invalid Request: missing method"));
    };

    let id = match obj.get("id") {
        Some(v) => v.clone(),
        // Notifications have no id and MUST NOT produce a response.
        None => return None,
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);

    let out = match method {
        "initialize" => rpc_ok(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "skive",
                    "version": SERVER_VERSION
                }
            }),
        ),
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(id, json!({ "tools": tool_definitions() })),
        "tools/call" => handle_tools_call(id, &params, source),
        other => rpc_error(id, -32601, &format!("Method not found: {other}")),
    };
    Some(out)
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "quota_status",
            "description": "Return live remaining percentage, reset time, freshness state, and depletion ETA across configured AI coding providers.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "provider": {
                        "type": "string",
                        "description": "Optional provider slug filter (for example: antigravity, claude_code, codex, cursor, openrouter)."
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "recommend_provider",
            "description": "Rank authenticated AI providers by deterministic Headroom Score (0-100) and identify the best pool for the upcoming task weight.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task_weight": {
                        "type": "string",
                        "enum": ["light", "medium", "heavy"],
                        "description": "Estimated task size. Defaults to medium."
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "check_preflight",
            "description": "Evaluate whether starting or continuing work on a provider is safe. Returns allow, soft_brake, or switch_recommended with a concise action hint.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "provider": {
                        "type": "string",
                        "description": "Provider slug to check (for example: claude_code, codex, antigravity)."
                    },
                    "task_weight": {
                        "type": "string",
                        "enum": ["light", "medium", "heavy"],
                        "description": "Estimated task size. Defaults to medium."
                    }
                },
                "required": ["provider"],
                "additionalProperties": false
            }
        }
    ])
}

fn handle_tools_call<S: QuotaDataSource>(id: Value, params: &Value, source: &mut S) -> String {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return rpc_error(id, -32602, "Invalid params: missing tool name");
    };
    let args = params
        .get("arguments")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    match name {
        "quota_status" => {
            let filter = match args.get("provider").and_then(Value::as_str) {
                Some(raw) if !raw.trim().is_empty() => match parse_provider_slug(raw) {
                    Some(pid) => Some(pid),
                    None => {
                        return rpc_error(
                            id,
                            -32602,
                            &format!("Invalid params: unknown provider '{raw}'"),
                        );
                    }
                },
                _ => None,
            };
            let (snapshots, ledger, _cfg, now) = source.fetch();
            let items: Vec<Value> = snapshots
                .iter()
                .filter(|s| filter.is_none_or(|f| s.provider == f))
                .map(|s| summarize_snapshot(s, &ledger, now))
                .collect();
            let payload = json!({
                "generated_at": now.to_rfc3339(),
                "count": items.len(),
                "providers": items
            });
            tool_result(id, payload)
        }
        "recommend_provider" => {
            let weight = match parse_task_weight_arg(&args) {
                Ok(w) => w,
                Err(msg) => return rpc_error(id, -32602, &msg),
            };
            let (snapshots, _ledger, _cfg, now) = source.fetch();
            let best_pool = advisor::best_available_at(&snapshots, weight, now);
            let ranked = advisor::rank_providers_at(&snapshots, weight, now);
            let payload = json!({
                "generated_at": now.to_rfc3339(),
                "task_weight": weight.as_str(),
                "best_pool": best_pool,
                "ranked": ranked
            });
            tool_result(id, payload)
        }
        "check_preflight" => {
            let Some(raw_provider) = args.get("provider").and_then(Value::as_str) else {
                return rpc_error(id, -32602, "Invalid params: 'provider' is required");
            };
            let Some(provider) = parse_provider_slug(raw_provider) else {
                return rpc_error(
                    id,
                    -32602,
                    &format!("Invalid params: unknown provider '{raw_provider}'"),
                );
            };
            let weight = match parse_task_weight_arg(&args) {
                Ok(w) => w,
                Err(msg) => return rpc_error(id, -32602, &msg),
            };
            let (snapshots, _ledger, cfg, now) = source.fetch();
            let report = advisor::check_preflight_at(
                &snapshots,
                provider,
                weight,
                cfg.alert_low_threshold_pct,
                now,
            );
            tool_result(id, serde_json::to_value(&report).unwrap_or(Value::Null))
        }
        other => rpc_error(id, -32601, &format!("Unknown tool: {other}")),
    }
}

fn summarize_snapshot(
    snap: &ProviderSnapshot,
    ledger: &UsageLedger,
    _now: DateTime<Utc>,
) -> Value {
    let acc = snap.active_account();
    let freshness = acc
        .map(|a| freshness_key(&a.freshness))
        .unwrap_or("not_configured");
    let windows: Vec<Value> = acc
        .map(|a| {
            a.windows
                .iter()
                .map(|w| {
                    json!({
                        "kind": w.kind,
                        "label": w.label,
                        "remaining_percent": (w.remaining_percent() * 10.0).round() / 10.0,
                        "resets_at": w.resets_at.map(|t| t.to_rfc3339())
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let sparkline = ledger.sparkline(snap.provider);

    json!({
        "provider": snap.provider.slug(),
        "display_name": snap.provider.display_name(),
        "freshness": freshness,
        "plan_name": acc.and_then(|a| a.plan_name.clone()),
        "windows": windows,
        "burn_rate_per_hour": sparkline.as_ref().and_then(|s| s.burn_rate_per_hour),
        "depletion_eta_mins": sparkline.as_ref().and_then(|s| s.depletion_eta_mins),
        "deficit_mins": sparkline.as_ref().and_then(|s| s.deficit_mins)
    })
}

fn parse_task_weight_arg(args: &serde_json::Map<String, Value>) -> Result<TaskWeight, String> {
    match args.get("task_weight") {
        None | Some(Value::Null) => Ok(TaskWeight::Medium),
        Some(Value::String(raw)) => TaskWeight::parse(raw)
            .ok_or_else(|| format!("Invalid params: unknown task_weight '{raw}' (expected light, medium, or heavy)")),
        Some(_) => Err("Invalid params: task_weight must be a string".to_string()),
    }
}

fn parse_provider_slug(raw: &str) -> Option<ProviderId> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
    ProviderId::from_slug(&norm).or_else(|| match norm.as_str() {
        "git_hub_copilot" => Some(ProviderId::GitHubCopilot),
        "open_router" => Some(ProviderId::OpenRouter),
        "9router" => Some(ProviderId::NineRouter),
        _ => None,
    })
}

fn tool_result(id: Value, structured: Value) -> String {
    let text = serde_json::to_string(&structured).unwrap_or_else(|_| "{}".to_string());
    rpc_ok(
        id,
        json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": structured,
            "isError": false
        }),
    )
}

fn rpc_ok(id: Value, result: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
    .to_string()
}

fn rpc_error(id: Value, code: i32, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountSnapshot, FreshnessState, QuotaKind, QuotaWindow};
    use chrono::Duration;
    use std::io::Cursor;

    struct FakeSource {
        snapshots: Vec<ProviderSnapshot>,
        ledger: UsageLedger,
        cfg: AppConfig,
        now: DateTime<Utc>,
    }

    impl QuotaDataSource for FakeSource {
        fn fetch(&mut self) -> (Vec<ProviderSnapshot>, UsageLedger, AppConfig, DateTime<Utc>) {
            (
                self.snapshots.clone(),
                self.ledger.clone(),
                self.cfg.clone(),
                self.now,
            )
        }
    }

    fn sample_source() -> FakeSource {
        let now = Utc::now();
        let cfg = AppConfig::default();
        let snapshots = vec![
            ProviderSnapshot {
                provider: ProviderId::ClaudeCode,
                accounts: vec![AccountSnapshot {
                    account_id: "cc".into(),
                    account_label: "Claude".into(),
                    plan_name: Some("Max".into()),
                    windows: vec![QuotaWindow::new(
                        QuotaKind::Session5h,
                        90.0,
                        Some(now + Duration::hours(3)),
                    )],
                    fetched_at: Some(now),
                    freshness: FreshnessState::Current,
                }],
                active_account_idx: 0,
                refreshing: false,
            },
            ProviderSnapshot {
                provider: ProviderId::Codex,
                accounts: vec![AccountSnapshot {
                    account_id: "cx".into(),
                    account_label: "Codex".into(),
                    plan_name: Some("Pro".into()),
                    windows: vec![QuotaWindow::new(
                        QuotaKind::Session5h,
                        20.0,
                        Some(now + Duration::hours(2)),
                    )],
                    fetched_at: Some(now),
                    freshness: FreshnessState::Current,
                }],
                active_account_idx: 0,
                refreshing: false,
            },
        ];
        FakeSource {
            snapshots,
            ledger: UsageLedger::default(),
            cfg,
            now,
        }
    }

    #[test]
    fn mcp_framing_handles_lifecycle_notifications_and_errors() {
        let mut src = sample_source();

        let init: Value = serde_json::from_str(
            &handle_rpc_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
                &mut src,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "skive");
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);

        // Notification must emit no response
        assert!(handle_rpc_line(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &mut src
        )
        .is_none());

        let ping: Value = serde_json::from_str(
            &handle_rpc_line(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#, &mut src).unwrap(),
        )
        .unwrap();
        assert!(ping["result"].is_object());

        let list: Value = serde_json::from_str(
            &handle_rpc_line(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#, &mut src).unwrap(),
        )
        .unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 3);

        let missing_method: Value = serde_json::from_str(
            &handle_rpc_line(r#"{"jsonrpc":"2.0","id":4,"method":"nope"}"#, &mut src).unwrap(),
        )
        .unwrap();
        assert_eq!(missing_method["error"]["code"], -32601);

        let bad_params: Value = serde_json::from_str(
            &handle_rpc_line(
                r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"check_preflight","arguments":{}}}"#,
                &mut src,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(bad_params["error"]["code"], -32602);
    }

    #[test]
    fn mcp_tools_call_executes_all_three_tools_over_stdio() {
        let mut src = sample_source();
        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"quota_status","arguments":{"provider":"codex"}}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"recommend_provider","arguments":{"task_weight":"heavy"}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"check_preflight","arguments":{"provider":"claude_code","task_weight":"heavy"}}}"#,
        ]
        .join("\n");

        let mut output = Vec::new();
        run_stdio_server_io(Cursor::new(input), &mut output, &mut src).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 3);

        assert_eq!(lines[0]["result"]["structuredContent"]["count"], 1);
        assert_eq!(
            lines[0]["result"]["structuredContent"]["providers"][0]["provider"],
            "codex"
        );
        assert_eq!(
            lines[1]["result"]["structuredContent"]["best_pool"]["provider"],
            "codex"
        );
        assert_eq!(
            lines[2]["result"]["structuredContent"]["verdict"],
            "switch_recommended"
        );
    }
}
