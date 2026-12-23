use crate::auth_discovery::{
    home_dir, nonempty_env, parse_flexible_timestamp, read_json_file,
};
use crate::config::AppConfig;
use crate::model::{
    AccountSnapshot, FreshnessState, ProviderId, ProviderSnapshot, QuotaKind, QuotaWindow,
};
use crate::providers::antigravity::{
    self, QuotaReadResult, RefreshOutcome,
};
use crate::providers::{RefreshManager, UsageProvider};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct Provider;

impl UsageProvider for Provider {
    fn id(&self) -> ProviderId {
        ProviderId::GeminiCli
    }

    fn detect_auth(&self, _cfg: &AppConfig) -> bool {
        discover_gemini_cli_creds().is_some()
    }

    fn refresh(
        &self,
        _cfg: &AppConfig,
        mgr: &mut RefreshManager,
        now: DateTime<Utc>,
    ) -> ProviderSnapshot {
        let Some(mut creds) = discover_gemini_cli_creds() else {
            return RefreshManager::not_configured_snapshot(
                ProviderId::GeminiCli,
                "Sign in with Gemini CLI (~/.gemini/oauth_creds.json)",
            );
        };

        let account_id = creds.account_id.clone();
        let account_label = creds.label.clone();

        if let Some(until) = mgr.is_in_cooldown(ProviderId::GeminiCli, &account_id, now) {
            let mut prior = mgr.record_transient_failure(
                ProviderId::GeminiCli,
                &account_id,
                &account_label,
                "Rate-limit cooldown active".into(),
            );
            prior.freshness = FreshnessState::RateLimited {
                retry_at: Some(until),
            };
            return ProviderSnapshot {
                provider: ProviderId::GeminiCli,
                accounts: vec![prior],
                active_account_idx: 0,
                refreshing: false,
            };
        }

        let needs_refresh = match (&creds.access_token, creds.expiry) {
            (Some(tok), Some(exp)) if !tok.is_empty() => (exp - now).num_seconds() <= 60,
            (Some(tok), None) if !tok.is_empty() => false,
            _ => true,
        };

        if needs_refresh {
            match try_refresh_gemini_token(&creds) {
                Ok((tok, exp_secs)) => {
                    creds.access_token = Some(tok);
                    creds.expiry = Some(now + Duration::seconds(exp_secs));
                }
                Err(GeminiRefreshErr::Auth(msg)) => {
                    let snap = mgr.record_auth_failure(
                        ProviderId::GeminiCli,
                        &account_id,
                        &account_label,
                        msg,
                    );
                    return ProviderSnapshot {
                        provider: ProviderId::GeminiCli,
                        accounts: vec![snap],
                        active_account_idx: 0,
                        refreshing: false,
                    };
                }
                Err(GeminiRefreshErr::Transient(msg)) => {
                    let snap = mgr.record_transient_failure(
                        ProviderId::GeminiCli,
                        &account_id,
                        &account_label,
                        msg,
                    );
                    return ProviderSnapshot {
                        provider: ProviderId::GeminiCli,
                        accounts: vec![snap],
                        active_account_idx: 0,
                        refreshing: false,
                    };
                }
            }
        }

        let Some(mut access_token) = creds.access_token.clone() else {
            let snap = mgr.record_auth_failure(
                ProviderId::GeminiCli,
                &account_id,
                &account_label,
                "Missing access_token in Gemini CLI oauth_creds.json".into(),
            );
            return ProviderSnapshot {
                provider: ProviderId::GeminiCli,
                accounts: vec![snap],
                active_account_idx: 0,
                refreshing: false,
            };
        };

        let mut ca = antigravity::fetch_code_assist(&access_token).ok();
        let mut plan_name = ca.as_ref().and_then(|c| c.plan_name.clone());
        let mut project = ca.as_ref().and_then(|c| c.project.clone());

        let mut res = antigravity::read_quota_once(&access_token, project.as_deref(), now);
        if matches!(res, QuotaReadResult::TokenRefused) {
            match try_refresh_gemini_token(&creds) {
                Ok((tok, _exp_secs)) => {
                    access_token = tok;
                    if ca.is_none() {
                        ca = antigravity::fetch_code_assist(&access_token).ok();
                        plan_name = ca.as_ref().and_then(|c| c.plan_name.clone());
                        project = ca.as_ref().and_then(|c| c.project.clone());
                    }
                    res = antigravity::read_quota_once(&access_token, project.as_deref(), now);
                }
                Err(GeminiRefreshErr::Auth(msg)) => {
                    let snap = mgr.record_auth_failure(
                        ProviderId::GeminiCli,
                        &account_id,
                        &account_label,
                        msg,
                    );
                    return ProviderSnapshot {
                        provider: ProviderId::GeminiCli,
                        accounts: vec![snap],
                        active_account_idx: 0,
                        refreshing: false,
                    };
                }
                Err(GeminiRefreshErr::Transient(msg)) => {
                    res = QuotaReadResult::Unavailable(msg);
                }
            }
        }

        let snap = match res {
            QuotaReadResult::Success(windows) => {
                let filtered = filter_gemini_cli_windows(windows);
                mgr.record_success(
                    ProviderId::GeminiCli,
                    AccountSnapshot {
                        account_id,
                        account_label,
                        plan_name,
                        windows: filtered,
                        fetched_at: Some(now),
                        freshness: FreshnessState::Current,
                    },
                )
            }
            QuotaReadResult::TokenRefused => mgr.record_auth_failure(
                ProviderId::GeminiCli,
                &account_id,
                &account_label,
                "Gemini CLI OAuth token rejected — re-run `gemini` to sign in".into(),
            ),
            QuotaReadResult::Denied => mgr.record_transient_failure(
                ProviderId::GeminiCli,
                &account_id,
                &account_label,
                "Cloud Code denied Gemini CLI quota request (403)".into(),
            ),
            QuotaReadResult::RateLimited(secs) => mgr.record_rate_limited(
                ProviderId::GeminiCli,
                &account_id,
                &account_label,
                secs,
                now,
            ),
            QuotaReadResult::Unavailable(reason) => mgr.record_transient_failure(
                ProviderId::GeminiCli,
                &account_id,
                &account_label,
                reason,
            ),
        };

        ProviderSnapshot {
            provider: ProviderId::GeminiCli,
            accounts: vec![snap],
            active_account_idx: 0,
            refreshing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct GeminiCliCreds {
    account_id: String,
    label: String,
    access_token: Option<String>,
    refresh_token: Option<String>,
    expiry: Option<DateTime<Utc>>,
    client_id: Option<String>,
    client_secret: Option<String>,
}

fn gemini_dir() -> Option<PathBuf> {
    if let Some(custom) = nonempty_env("GEMINI_HOME") {
        return Some(PathBuf::from(custom));
    }
    home_dir().map(|h| h.join(".gemini"))
}

fn discover_gemini_cli_creds() -> Option<GeminiCliCreds> {
    let dir = gemini_dir()?;
    let creds_path = dir.join("oauth_creds.json");
    let accounts_path = dir.join("google_accounts.json");
    parse_gemini_cli_files(&creds_path, Some(&accounts_path))
}

fn parse_gemini_cli_files(
    oauth_creds_path: &Path,
    google_accounts_path: Option<&Path>,
) -> Option<GeminiCliCreds> {
    let val = read_json_file(oauth_creds_path)?;
    let obj = val.as_object()?;

    let non_empty = |k: &str| -> Option<String> {
        obj.get(k)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };

    let access_token = non_empty("access_token");
    let refresh_token = non_empty("refresh_token");
    if access_token.is_none() && refresh_token.is_none() {
        return None;
    }

    let expiry = obj
        .get("expiry_date")
        .or_else(|| obj.get("expiry"))
        .and_then(parse_flexible_timestamp);
    let client_id = non_empty("client_id");
    let client_secret = non_empty("client_secret");

    let (jwt_email, jwt_name) = non_empty("id_token")
        .map(|jwt| antigravity::decode_jwt_identity(&jwt))
        .unwrap_or((None, None));

    let active_email = google_accounts_path
        .and_then(read_json_file)
        .and_then(|v: Value| {
            v.get("active")
                .and_then(|x| x.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });

    let email = jwt_email.or(active_email);
    let account_id = email
        .clone()
        .unwrap_or_else(|| "gemini-cli".to_string());
    let label = email
        .or(jwt_name)
        .unwrap_or_else(|| "Gemini CLI".to_string());

    Some(GeminiCliCreds {
        account_id,
        label,
        access_token,
        refresh_token,
        expiry,
        client_id,
        client_secret,
    })
}

enum GeminiRefreshErr {
    Auth(String),
    Transient(String),
}

fn try_refresh_gemini_token(creds: &GeminiCliCreds) -> Result<(String, i64), GeminiRefreshErr> {
    let Some(rt) = creds.refresh_token.as_deref() else {
        return Err(GeminiRefreshErr::Auth(
            "Gemini CLI access_token expired and no refresh_token present".into(),
        ));
    };

    let env_id = nonempty_env("SKIVE_GEMINI_CLIENT_ID");
    let env_secret = nonempty_env("SKIVE_GEMINI_CLIENT_SECRET");
    let client_id = creds.client_id.as_deref().or(env_id.as_deref());
    let client_secret = creds.client_secret.as_deref().or(env_secret.as_deref());

    let Some(cid) = client_id else {
        return Err(GeminiRefreshErr::Auth(
            "Gemini CLI token expired — set SKIVE_GEMINI_CLIENT_ID and SKIVE_GEMINI_CLIENT_SECRET or run `gemini`".into(),
        ));
    };
    if client_secret.is_none() {
        return Err(GeminiRefreshErr::Auth(
            "Gemini CLI token expired — set SKIVE_GEMINI_CLIENT_SECRET (or include client_secret in oauth_creds.json) or run `gemini`".into(),
        ));
    }

    match antigravity::refresh_google_token_with_oauth(cid, client_secret, rt) {
        RefreshOutcome::Refreshed { token, expires_in } => Ok((token, expires_in)),
        RefreshOutcome::MissingSecret => Err(GeminiRefreshErr::Auth(
            "Gemini CLI token expired — set SKIVE_GEMINI_CLIENT_SECRET or run `gemini`".into(),
        )),
        RefreshOutcome::Rejected => Err(GeminiRefreshErr::Auth(
            "Gemini CLI OAuth session expired — run `gemini` to sign in again".into(),
        )),
        RefreshOutcome::Unavailable => Err(GeminiRefreshErr::Transient(
            "Google OAuth token endpoint unreachable".into(),
        )),
    }
}

fn filter_gemini_cli_windows(windows: Vec<QuotaWindow>) -> Vec<QuotaWindow> {
    let primary: Vec<QuotaWindow> = windows
        .iter()
        .filter(|w| matches!(w.kind, QuotaKind::Session5h | QuotaKind::Weekly7d))
        .cloned()
        .collect();
    if primary.is_empty() {
        windows
    } else {
        primary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use std::fs;

    #[test]
    fn parses_gemini_cli_oauth_creds_with_epoch_ms_and_jwt_email() {
        let dir = std::env::temp_dir().join(format!("skive_geminicli_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let payload_b64 = URL_SAFE_NO_PAD.encode(br#"{"email":"cli@example.com","name":"CLI User"}"#);
        let fake_jwt = format!("hdr.{payload_b64}.sig");
        let creds_path = dir.join("oauth_creds.json");
        fs::write(
            &creds_path,
            format!(
                r#"{{
                  "access_token": "ya29.sample_gemini",
                  "refresh_token": "1//sample_rt",
                  "client_id": "cli-id.apps.googleusercontent.com",
                  "client_secret": "sample-secret",
                  "id_token": "{fake_jwt}",
                  "expiry_date": 1760000000000
                }}"#
            ),
        )
        .unwrap();

        let creds = parse_gemini_cli_files(&creds_path, None).unwrap();
        assert_eq!(creds.label, "cli@example.com");
        assert_eq!(creds.access_token.as_deref(), Some("ya29.sample_gemini"));
        assert_eq!(creds.refresh_token.as_deref(), Some("1//sample_rt"));
        assert_eq!(
            creds.client_id.as_deref(),
            Some("cli-id.apps.googleusercontent.com")
        );
        assert_eq!(creds.expiry.unwrap().timestamp(), 1_760_000_000);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn maps_cloudcode_summary_to_gemini_cli_windows() {
        let summary = br#"{
          "groups": [
            {
              "displayName": "Gemini",
              "buckets": [
                {"bucketId": "gemini-5h", "remainingFraction": 0.80, "resetTime": "2026-12-08T12:00:00Z"},
                {"bucketId": "gemini-weekly", "remainingFraction": 0.65, "resetTime": "2026-12-14T00:00:00Z"}
              ]
            },
            {
              "displayName": "Claude Pool",
              "buckets": [
                {"bucketId": "3p-5h", "remainingFraction": 0.50}
              ]
            }
          ]
        }"#;

        let all = antigravity::parse_quota_summary(&[summary]).unwrap();
        let filtered = filter_gemini_cli_windows(all);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].kind, QuotaKind::Session5h);
        assert_eq!(filtered[0].used_percent, 20.0);
        assert_eq!(filtered[1].kind, QuotaKind::Weekly7d);
        assert_eq!(filtered[1].used_percent, 35.0);
    }

    #[test]
    fn expired_token_without_refresh_token_yields_auth_error() {
        let creds = GeminiCliCreds {
            account_id: "gemini-cli".into(),
            label: "Gemini CLI".into(),
            access_token: None,
            refresh_token: None,
            expiry: None,
            client_id: None,
            client_secret: None,
        };
        let res = try_refresh_gemini_token(&creds);
        assert!(matches!(res, Err(GeminiRefreshErr::Auth(_))));
    }

    #[test]
    fn missing_client_secret_yields_decoupled_auth_hint() {
        let creds = GeminiCliCreds {
            account_id: "gemini-cli".into(),
            label: "Gemini CLI".into(),
            access_token: None,
            refresh_token: Some("1//sample_rt".into()),
            expiry: None,
            client_id: Some("custom-gemini-id".into()),
            client_secret: None,
        };
        match try_refresh_gemini_token(&creds) {
            Err(GeminiRefreshErr::Auth(msg)) => {
                assert!(msg.contains("SKIVE_GEMINI_CLIENT_SECRET"));
            }
            _ => panic!("expected Auth error mentioning SKIVE_GEMINI_CLIENT_SECRET"),
        }
    }
}
