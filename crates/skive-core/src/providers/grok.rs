use crate::auth_discovery::{home_dir, nonempty_env, parse_flexible_timestamp, read_json_file};
use crate::config::AppConfig;
use crate::http::HttpRequest;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::{parse_retry_after, RefreshManager, UsageProvider};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::path::Path;
use std::time::Duration as StdDuration;

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::Grok
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_grok_auth().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(creds) = discover_grok_auth() else {
            return RefreshManager::not_configured_snapshot(
                ProviderId::Grok,
                "Sign in with Grok CLI (~/.grok/auth.json) or set GROK_API_KEY",
            );
        };

        let account_id = creds.account_id.clone();
        let account_label = creds.label.clone();

        if let Some(until) = mgr.is_in_cooldown(ProviderId::Grok, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::Grok,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::Grok,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let endpoints = build_billing_endpoints(&creds);
        let mut last_snap: Option<AccountSnapshot> = None;

        for (url, send_cli_hdr) in endpoints {
            match fetch_grok_billing(&url, &creds.token, send_cli_hdr) {
                GrokHttp::Ok(bytes) => {
                    if let Some((plan_name, window)) = parse_grok_billing(&bytes) {
                        let snap = mgr.record_success(
                            ProviderId::Grok,
                            AccountSnapshot {
                                account_id: account_id.clone(),
                                account_label: account_label.clone(),
                                plan_name,
                                windows: vec![window],
                                fetched_at: Some(now),
                                freshness: FreshnessState::Current,
                            },
                        );
                        last_snap = Some(snap);
                        break;
                    }
                }
                GrokHttp::NoPersonalTeam => {
                    last_snap = Some(AccountSnapshot {
                        account_id: account_id.clone(),
                        account_label: account_label.clone(),
                        plan_name: None,
                        windows: Vec::new(),
                        fetched_at: None,
                        freshness: FreshnessState::Unavailable {
                            reason: "No personal team quota exposed for this Grok account (HTTP 412)".into(),
                        },
                    });
                    break;
                }
                GrokHttp::AuthErr => {
                    last_snap = Some(mgr.record_auth_failure(
                        ProviderId::Grok,
                        &account_id,
                        &account_label,
                        "Grok credentials rejected — run `grok login` or check GROK_API_KEY".into(),
                    ));
                    break;
                }
                GrokHttp::RateLimited(retry) => {
                    let secs = parse_retry_after(retry.as_deref(), now);
                    last_snap = Some(mgr.record_rate_limited(
                        ProviderId::Grok,
                        &account_id,
                        &account_label,
                        secs,
                        now,
                    ));
                    break;
                }
                GrokHttp::NotFound => continue,
                GrokHttp::Transient(reason) => {
                    last_snap = Some(mgr.record_transient_failure(
                        ProviderId::Grok,
                        &account_id,
                        &account_label,
                        reason,
                    ));
                }
            }
        }

        let final_snap = last_snap.unwrap_or_else(|| {
            mgr.record_transient_failure(
                ProviderId::Grok,
                &account_id,
                &account_label,
                "Grok billing endpoint unavailable".into(),
            )
        });

        ProviderSnapshot {
            provider: ProviderId::Grok,
            accounts: vec![final_snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GrokCredentials {
    account_id: String,
    label: String,
    token: String,
    from_cli_auth: bool,
    custom_base_url: Option<String>,
}

fn build_billing_endpoints(creds: &GrokCredentials) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    if let Some(base) = &creds.custom_base_url {
        let trimmed = base.trim_end_matches('/');
        out.push((
            format!("{trimmed}/v1/billing?format=credits"),
            creds.from_cli_auth,
        ));
    }
    if creds.from_cli_auth {
        out.push((
            "https://cli-chat-proxy.grok.com/v1/billing?format=credits".to_string(),
            true,
        ));
        out.push(("https://api.x.ai/v1/billing".to_string(), false));
    } else {
        out.push(("https://api.x.ai/v1/billing".to_string(), false));
        out.push((
            "https://cli-chat-proxy.grok.com/v1/billing?format=credits".to_string(),
            true,
        ));
    }
    out
}

fn discover_grok_auth() -> Option<GrokCredentials> {
    let home = home_dir();
    let auth_path = home.as_ref().map(|h| h.join(".grok").join("auth.json"));
    let cfg_path = home.as_ref().map(|h| h.join(".grok").join("config.json"));
    if let Some(creds) = discover_grok_from_paths(auth_path.as_deref(), cfg_path.as_deref()) {
        return Some(creds);
    }
    if let Some(key) = nonempty_env("GROK_API_KEY") {
        return Some(GrokCredentials {
            account_id: "grok-env".into(),
            label: "Grok API".into(),
            token: key,
            from_cli_auth: false,
            custom_base_url: nonempty_env("GROK_BASE_URL"),
        });
    }
    None
}

fn discover_grok_from_paths(
    auth_path: Option<&Path>,
    cfg_path: Option<&Path>,
) -> Option<GrokCredentials> {
    let custom_base_url = cfg_path.and_then(read_json_file).and_then(|v| {
        v.get("baseUrl")
            .or_else(|| v.get("base_url"))
            .or_else(|| v.get("billingUrl"))
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    });

    let val = auth_path.and_then(read_json_file)?;
    let (token, email) = extract_grok_token_and_email(&val)?;

    Some(GrokCredentials {
        account_id: email
            .clone()
            .unwrap_or_else(|| "grok-cli".to_string()),
        label: email.unwrap_or_else(|| "Grok CLI".to_string()),
        token,
        from_cli_auth: true,
        custom_base_url,
    })
}

fn extract_grok_token_and_email(val: &Value) -> Option<(String, Option<String>)> {
    let direct_email = val
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    for k in ["access_token", "token", "key", "apiKey", "api_key", "jwt"] {
        if let Some(s) = val.get(k).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                return Some((t.to_string(), direct_email));
            }
        }
    }

    if let Some(obj) = val.as_object() {
        for (_entry_key, entry_val) in obj {
            if let Some(inner) = entry_val.as_object() {
                let email = inner
                    .get("email")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| direct_email.clone());
                for k in ["key", "access_token", "token", "jwt"] {
                    if let Some(s) = inner.get(k).and_then(|v| v.as_str()) {
                        let t = s.trim();
                        if !t.is_empty() {
                            return Some((t.to_string(), email));
                        }
                    }
                }
            }
        }
    }

    None
}

enum GrokHttp {
    Ok(Vec<u8>),
    NoPersonalTeam,
    AuthErr,
    RateLimited(Option<String>),
    NotFound,
    Transient(String),
}

fn fetch_grok_billing(url: &str, token: &str, send_cli_hdr: bool) -> GrokHttp {
    let mut req = HttpRequest::get(url)
        .timeout(StdDuration::from_secs(10))
        .max_body_bytes(1024 * 512)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/json");
    if send_cli_hdr {
        req = req.header("X-XAI-Token-Auth", "xai-grok-cli");
    }

    match req.send() {
        Ok(resp) if (200..300).contains(&resp.status) => GrokHttp::Ok(resp.body),
        Ok(resp) if resp.status == 412 => GrokHttp::NoPersonalTeam,
        Ok(resp) if matches!(resp.status, 401 | 403) => GrokHttp::AuthErr,
        Ok(resp) if resp.status == 404 => GrokHttp::NotFound,
        Ok(resp) if resp.status == 429 => {
            GrokHttp::RateLimited(resp.header("Retry-After").map(str::to_string))
        }
        Ok(resp) => {
            let code = resp.status;
            let body = resp.text_lossy();
            if body.to_ascii_lowercase().contains("no personal team") {
                GrokHttp::NoPersonalTeam
            } else {
                GrokHttp::Transient(format!("Grok billing HTTP {code}"))
            }
        }
        Err(_) => GrokHttp::Transient("Grok billing endpoint unreachable".into()),
    }
}

fn read_wrapped_num(val: Option<&Value>) -> Option<f64> {
    let v = val?;
    v.as_f64()
        .or_else(|| v.get("val").and_then(|x| x.as_f64()))
        .filter(|n| n.is_finite())
}

pub fn parse_grok_billing(raw: &[u8]) -> Option<(Option<String>, QuotaWindow)> {
    let root: Value = serde_json::from_slice(raw).ok()?;
    let cfg = root.get("config").unwrap_or(&root);

    let plan_name = if cfg.get("isUnifiedBillingUser").and_then(|v| v.as_bool()) == Some(true) {
        Some("SuperGrok".to_string())
    } else {
        None
    };

    let resets_at = cfg
        .get("currentPeriod")
        .and_then(|p| p.get("end"))
        .or_else(|| cfg.get("billingPeriodEnd"))
        .and_then(parse_flexible_timestamp);

    let has_period = cfg.get("currentPeriod").is_some()
        || cfg.get("billingPeriodEnd").is_some()
        || cfg.get("isUnifiedBillingUser").is_some();

    let used_percent = if let Some(pct) = cfg
        .get("creditUsagePercent")
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite())
    {
        pct.clamp(0.0, 100.0)
    } else if let (Some(limit), Some(used)) = (
        read_wrapped_num(cfg.get("monthlyLimit")),
        read_wrapped_num(cfg.get("used")),
    ) {
        if limit > 0.0 {
            ((used / limit) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        }
    } else if has_period {
        // Protobuf omits zero percent fields right after quota reset
        0.0
    } else {
        return None;
    };

    let mut window = QuotaWindow::new(QuotaKind::Weekly7d, used_percent, resets_at);

    if let Some(products) = cfg.get("productUsage").and_then(|v| v.as_array()) {
        let parts: Vec<String> = products
            .iter()
            .filter_map(|p| {
                let name = p.get("product").and_then(|v| v.as_str())?;
                let pct = p.get("usagePercent").and_then(|v| v.as_f64()).unwrap_or(0.0);
                Some(format!("{name} {pct:.0}%"))
            })
            .collect();
        if !parts.is_empty() {
            window = window.with_detail(parts.join(" · "));
        }
    }

    Some((plan_name, window))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_unified_weekly_credit_usage_and_product_breakdown() {
        let raw = br#"{
          "config": {
            "creditUsagePercent": 51.0,
            "isUnifiedBillingUser": true,
            "currentPeriod": {
              "type": "USAGE_PERIOD_TYPE_WEEKLY",
              "start": "2026-08-26T23:45:03+00:00",
              "end": "2026-09-02T23:45:03+00:00"
            },
            "productUsage": [
              { "product": "GrokBuild", "usagePercent": 49.0 },
              { "product": "GrokChat", "usagePercent": 2.0 }
            ]
          }
        }"#;

        let (plan, win) = parse_grok_billing(raw).unwrap();
        assert_eq!(plan.as_deref(), Some("SuperGrok"));
        assert_eq!(win.kind, QuotaKind::Weekly7d);
        assert_eq!(win.used_percent, 51.0);
        assert!(win.resets_at.is_some());
        assert_eq!(
            win.extra_detail.as_deref(),
            Some("GrokBuild 49% · GrokChat 2%")
        );
    }

    #[test]
    fn handles_proto3_omitted_zero_and_nested_grok_auth_json() {
        let raw = br#"{
          "config": {
            "isUnifiedBillingUser": true,
            "currentPeriod": {
              "type": "USAGE_PERIOD_TYPE_WEEKLY",
              "end": "2026-09-02T23:45:03Z"
            }
          }
        }"#;
        let (_plan, win) = parse_grok_billing(raw).unwrap();
        assert_eq!(win.used_percent, 0.0);

        let dir = std::env::temp_dir().join(format!("skive_grok_auth_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let auth_file = dir.join("auth.json");
        fs::write(
            &auth_file,
            r#"{"https://auth.x.ai::uuid-1":{"key":"jwt_sample_token","email":"user@example.com"}}"#,
        )
        .unwrap();

        let creds = discover_grok_from_paths(Some(&auth_file), None).unwrap();
        assert_eq!(creds.token, "jwt_sample_token");
        assert_eq!(creds.label, "user@example.com");
        assert!(creds.from_cli_auth);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_legacy_monthly_limit_val_format() {
        let raw = br#"{
          "config": {
            "monthlyLimit": { "val": 100000 },
            "used": { "val": 25000 },
            "billingPeriodEnd": "2026-12-31T00:00:00Z"
          }
        }"#;
        let (_plan, win) = parse_grok_billing(raw).unwrap();
        assert_eq!(win.used_percent, 25.0);
        assert!(win.resets_at.is_some());
    }

    #[test]
    fn maps_http_412_no_personal_team_to_unavailable() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 2048];
                let _ = stream.read(&mut req_buf);
                let body = r#"{"error":"no personal team"}"#;
                let resp = format!(
                    "HTTP/1.1 412 Precondition Failed\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        let url = format!("http://127.0.0.1:{port}/v1/billing?format=credits");
        let res = fetch_grok_billing(&url, "tok_test", true);
        let _ = handle.join();
        assert!(matches!(res, GrokHttp::NoPersonalTeam));
    }
}
