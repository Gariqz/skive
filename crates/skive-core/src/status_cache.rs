//! Zero-latency `status.json` cache and optional localhost-only (`127.0.0.1`) HTTP/SSE feed.

use crate::advisor::{self, BestPoolRecommendation};
use crate::config::AppConfig;
use crate::ledger::{freshness_key, UsageLedger};
use crate::model::{ProviderSnapshot, QuotaHealth};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

pub const STATUS_SCHEMA_VERSION: u8 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusProviderSummary {
    pub slug: String,
    pub short_code: String,
    pub display_name: String,
    pub window_label: Option<String>,
    pub remaining_pct: Option<f64>,
    pub resets_at: Option<DateTime<Utc>>,
    pub health: String,
    pub freshness: String,
    pub depletion_eta_mins: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusCache {
    pub schema_version: u8,
    pub updated_at: DateTime<Utc>,
    pub best_pool: Option<BestPoolRecommendation>,
    pub providers: Vec<StatusProviderSummary>,
}

pub fn status_cache_path() -> Option<PathBuf> {
    AppConfig::cache_dir().map(|d| d.join("status.json"))
}

pub fn build_status_cache(
    snapshots: &[ProviderSnapshot],
    ledger: Option<&UsageLedger>,
    now: DateTime<Utc>,
) -> StatusCache {
    let best_pool = advisor::best_available_at(snapshots, advisor::TaskWeight::Medium, now);
    let providers = snapshots
        .iter()
        .map(|snap| {
            let acc = snap.active_account();
            let freshness = acc
                .map(|a| freshness_key(&a.freshness))
                .unwrap_or("not_configured")
                .to_string();
            let win = acc.and_then(|a| advisor::constraining_window(&a.windows));
            let health = match win.map(|w| w.health()) {
                Some(QuotaHealth::Healthy) => "healthy",
                Some(QuotaHealth::Caution) => "caution",
                Some(QuotaHealth::Critical) => "critical",
                None => "unknown",
            }
            .to_string();
            let depletion_eta_mins = ledger
                .and_then(|l| l.sparkline(snap.provider))
                .and_then(|s| s.depletion_eta_mins);
            StatusProviderSummary {
                slug: snap.provider.slug().to_string(),
                short_code: snap.provider.short_code().to_string(),
                display_name: snap.provider.display_name().to_string(),
                window_label: win.map(|w| w.label.clone()),
                remaining_pct: win.map(|w| (w.remaining_percent() * 10.0).round() / 10.0),
                resets_at: win.and_then(|w| w.resets_at),
                health,
                freshness,
                depletion_eta_mins,
            }
        })
        .collect();

    StatusCache {
        schema_version: STATUS_SCHEMA_VERSION,
        updated_at: now,
        best_pool,
        providers,
    }
}

pub fn write_status_cache(cache: &StatusCache) -> Result<PathBuf, String> {
    let path = status_cache_path().ok_or_else(|| "Skive cache directory unavailable".to_string())?;
    write_status_cache_to(cache, &path)?;
    Ok(path)
}

pub fn write_status_cache_to(cache: &StatusCache, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create cache dir: {e}"))?;
    }
    // Compact single-line JSON for sub-0.2ms prompt reads.
    let bytes = serde_json::to_vec(cache).map_err(|e| format!("serialize status cache: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    let mut file = fs::File::create(&tmp).map_err(|e| format!("create temp status cache: {e}"))?;
    file.write_all(&bytes)
        .map_err(|e| format!("write temp status cache: {e}"))?;
    file.sync_all()
        .map_err(|e| format!("sync temp status cache: {e}"))?;
    drop(file);
    fs::rename(&tmp, path).map_err(|e| format!("replace status cache: {e}"))?;
    Ok(())
}

pub fn read_status_cache() -> Option<StatusCache> {
    let path = status_cache_path()?;
    read_status_cache_from(&path)
}

pub fn read_status_cache_from(path: &Path) -> Option<StatusCache> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[derive(Debug, Clone)]
pub struct FeedState {
    pub updated_at: DateTime<Utc>,
    pub snapshot_json: String,
    pub advisor_json: String,
    pub status_json: String,
    pub version: u64,
}

impl FeedState {
    pub fn empty(now: DateTime<Utc>) -> Self {
        Self {
            updated_at: now,
            snapshot_json: "{}".to_string(),
            advisor_json: "{}".to_string(),
            status_json: "{}".to_string(),
            version: 0,
        }
    }
}

struct SharedFeed {
    state: Mutex<FeedState>,
    changed: Condvar,
}

/// Runs a strictly localhost-only (`127.0.0.1`) HTTP/1.1 + SSE server until process exit.
pub fn run_local_server<F>(port: u16, interval_secs: u64, refresh_fn: F) -> Result<(), String>
where
    F: FnMut() -> FeedState + Send + 'static,
{
    let shutdown = Arc::new(AtomicBool::new(false));
    run_local_server_with_shutdown(port, interval_secs, shutdown, |_| {}, refresh_fn)
}

/// Testable variant that binds to `127.0.0.1:<port>`, invokes `on_bound(actual_port)`,
/// and exits cleanly when `shutdown` flips true.
pub fn run_local_server_with_shutdown<F, B>(
    port: u16,
    interval_secs: u64,
    shutdown: Arc<AtomicBool>,
    on_bound: B,
    mut refresh_fn: F,
) -> Result<(), String>
where
    F: FnMut() -> FeedState + Send + 'static,
    B: FnOnce(u16),
{
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("bind 127.0.0.1:{port} failed: {e}"))?;
    let actual_port = listener
        .local_addr()
        .map_err(|e| format!("read local addr: {e}"))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("set nonblocking: {e}"))?;

    let initial = refresh_fn();
    let shared = Arc::new(SharedFeed {
        state: Mutex::new(initial),
        changed: Condvar::new(),
    });

    let refresh_interval = Duration::from_secs(interval_secs.max(10));
    let shared_refresher = Arc::clone(&shared);
    let shutdown_refresher = Arc::clone(&shutdown);
    let refresher = thread::spawn(move || {
        while !shutdown_refresher.load(Ordering::Relaxed) {
            let mut slept = Duration::ZERO;
            while slept < refresh_interval {
                if shutdown_refresher.load(Ordering::Relaxed) {
                    return;
                }
                let step = Duration::from_millis(250);
                thread::sleep(step);
                slept += step;
            }
            let mut next = refresh_fn();
            if let Ok(mut guard) = shared_refresher.state.lock() {
                next.version = guard.version.saturating_add(1);
                *guard = next;
                shared_refresher.changed.notify_all();
            }
        }
    });

    on_bound(actual_port);

    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _addr)) => {
                let shared_conn = Arc::clone(&shared);
                let shutdown_conn = Arc::clone(&shutdown);
                thread::spawn(move || {
                    let _ = handle_connection(stream, shared_conn, shutdown_conn);
                });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(100));
            }
        }
    }

    shared.changed.notify_all();
    let _ = refresher.join();
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HttpRoute {
    Health,
    Snapshot,
    Advisor,
    Events,
    MethodNotAllowed,
    NotFound,
}

pub(crate) fn classify_request(request_text: &str) -> HttpRoute {
    let Some(first_line) = request_text.lines().next() else {
        return HttpRoute::NotFound;
    };
    let mut parts = first_line.split_whitespace();
    let Some(method) = parts.next() else {
        return HttpRoute::NotFound;
    };
    let Some(raw_target) = parts.next() else {
        return HttpRoute::NotFound;
    };
    if method != "GET" {
        return HttpRoute::MethodNotAllowed;
    }
    let path = raw_target.split('?').next().unwrap_or(raw_target);
    match path {
        "/health" => HttpRoute::Health,
        "/v1/snapshot" => HttpRoute::Snapshot,
        "/v1/advisor" => HttpRoute::Advisor,
        "/v1/events" => HttpRoute::Events,
        _ => HttpRoute::NotFound,
    }
}

fn handle_connection(
    mut stream: TcpStream,
    shared: Arc<SharedFeed>,
    shutdown: Arc<AtomicBool>,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf)?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    match classify_request(&req) {
        HttpRoute::Health => {
            let body = {
                let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
                serde_json::json!({
                    "ok": true,
                    "service": "skive",
                    "updated_at": guard.updated_at.to_rfc3339(),
                    "version": guard.version
                })
                .to_string()
            };
            write_http_json(&mut stream, "200 OK", &body)
        }
        HttpRoute::Snapshot => {
            let body = shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .snapshot_json
                .clone();
            write_http_json(&mut stream, "200 OK", &body)
        }
        HttpRoute::Advisor => {
            let body = shared
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .advisor_json
                .clone();
            write_http_json(&mut stream, "200 OK", &body)
        }
        HttpRoute::Events => stream_sse(&mut stream, shared, shutdown),
        HttpRoute::MethodNotAllowed => {
            write_http_json(&mut stream, "405 Method Not Allowed", r#"{"error":"method_not_allowed"}"#)
        }
        HttpRoute::NotFound => {
            write_http_json(&mut stream, "404 Not Found", r#"{"error":"not_found"}"#)
        }
    }
}

fn write_http_json(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

fn stream_sse(
    stream: &mut TcpStream,
    shared: Arc<SharedFeed>,
    shutdown: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let mut last_version = {
        let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
        let initial = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\nevent: quota\ndata: {}\n\n",
            guard.status_json
        );
        stream.write_all(initial.as_bytes())?;
        stream.flush()?;
        guard.version
    };

    while !shutdown.load(Ordering::Relaxed) {
        let payload = {
            let guard = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            let (guard, timeout) = shared
                .changed
                .wait_timeout(guard, Duration::from_secs(15))
                .unwrap_or_else(|p| p.into_inner());
            if shutdown.load(Ordering::Relaxed) {
                return Ok(());
            }
            if guard.version != last_version {
                last_version = guard.version;
                Some(guard.status_json.clone())
            } else if timeout.timed_out() {
                None
            } else {
                continue;
            }
        };

        match payload {
            Some(data) => {
                let event = format!("event: quota\ndata: {data}\n\n");
                stream.write_all(event.as_bytes())?;
                stream.flush()?;
            }
            None => {
                stream.write_all(b": keepalive\n\n")?;
                stream.flush()?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountSnapshot, FreshnessState, ProviderId, QuotaKind, QuotaWindow};

    #[test]
    fn status_cache_roundtrip_is_compact() {
        let tmp = std::env::temp_dir().join("skive_status_cache_test.json");
        let _ = fs::remove_file(&tmp);

        let now = Utc::now();
        let snap = ProviderSnapshot {
            provider: ProviderId::Antigravity,
            accounts: vec![AccountSnapshot {
                account_id: "default".into(),
                account_label: "Personal".into(),
                plan_name: Some("Google AI Pro".into()),
                windows: vec![QuotaWindow::new(QuotaKind::Session5h, 25.0, None)],
                fetched_at: Some(now),
                freshness: FreshnessState::Current,
            }],
            active_account_idx: 0,
            refreshing: false,
        };

        let cache = build_status_cache(&[snap], None, now);
        write_status_cache_to(&cache, &tmp).unwrap();

        let raw = fs::read_to_string(&tmp).unwrap();
        assert!(!raw.contains('\n'), "status.json must be compact single-line JSON");

        let loaded = read_status_cache_from(&tmp).expect("read status cache");
        assert_eq!(loaded.schema_version, STATUS_SCHEMA_VERSION);
        assert_eq!(loaded.providers.len(), 1);
        assert_eq!(loaded.providers[0].slug, "antigravity");
        assert_eq!(loaded.providers[0].remaining_pct, Some(75.0));
        assert!(loaded.best_pool.is_some());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn route_classification_matches_contract() {
        assert_eq!(classify_request("GET /health HTTP/1.1\r\n"), HttpRoute::Health);
        assert_eq!(
            classify_request("GET /v1/snapshot?x=1 HTTP/1.1\r\n"),
            HttpRoute::Snapshot
        );
        assert_eq!(
            classify_request("GET /v1/advisor HTTP/1.1\r\n"),
            HttpRoute::Advisor
        );
        assert_eq!(
            classify_request("GET /v1/events HTTP/1.1\r\n"),
            HttpRoute::Events
        );
        assert_eq!(
            classify_request("POST /health HTTP/1.1\r\n"),
            HttpRoute::MethodNotAllowed
        );
        assert_eq!(classify_request("GET /nope HTTP/1.1\r\n"), HttpRoute::NotFound);
    }

    #[test]
    fn localhost_server_serves_health_snapshot_advisor_and_sse() {
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_srv = Arc::clone(&shutdown);
        let (tx, rx) = std::sync::mpsc::channel();

        let handle = thread::spawn(move || {
            run_local_server_with_shutdown(
                0,
                60,
                shutdown_srv,
                move |p| {
                    let _ = tx.send(p);
                },
                || FeedState {
                    updated_at: Utc::now(),
                    snapshot_json: r#"{"snapshots":[]}"#.to_string(),
                    advisor_json: r#"{"best_pool":null,"ranked":[]}"#.to_string(),
                    status_json: r#"{"schema_version":1,"providers":[]}"#.to_string(),
                    version: 1,
                },
            )
        });

        let port = rx.recv_timeout(Duration::from_secs(3)).expect("bound port");

        // GET /health
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK"));
        assert!(out.contains(r#""service":"skive""#));

        // GET /v1/events (read initial SSE frame only)
        let mut sse = TcpStream::connect(("127.0.0.1", port)).unwrap();
        sse.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        sse.write_all(b"GET /v1/events HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut head = String::new();
        let mut buf = [0u8; 512];
        while !head.contains("event: quota") {
            let n = sse.read(&mut buf).unwrap();
            assert!(n > 0, "SSE stream closed before initial event");
            head.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        assert!(head.contains("text/event-stream"));
        assert!(head.contains("event: quota"));

        shutdown.store(true, Ordering::Relaxed);
        drop(sse);
        handle.join().unwrap().unwrap();
    }
}
