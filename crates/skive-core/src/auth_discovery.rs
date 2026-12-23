use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration as StdDuration, Instant};

pub fn home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    }
}

pub fn roaming_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join("AppData").join("Roaming")))
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|h| h.join("Library").join("Application Support"))
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".config")))
    }
}

pub fn local_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join("AppData").join("Local")))
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|h| h.join("Library").join("Application Support"))
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".local").join("share")))
    }
}

pub fn nonempty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn read_json_file(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn write_json_atomic(path: &Path, val: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(val).map_err(|e| format!("serialize json: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &bytes).map_err(|e| format!("write tmp json: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, path).map_err(|e| format!("replace json: {e}"))?;
    Ok(())
}

/// Reads simple `key = "value"` pairs from flat/sectioned TOML without external parser overhead.
pub fn parse_simple_toml_strings(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut section = String::new();
    for line in raw.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_string();
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let mut val = v.trim();
            if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
                || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
            {
                val = &val[1..val.len() - 1];
            }
            if !key.is_empty() && !val.is_empty() {
                map.insert(key.to_string(), val.to_string());
                if !section.is_empty() {
                    map.insert(format!("{section}.{key}"), val.to_string());
                }
            }
        }
    }
    map
}

/// Runs a subprocess with `CREATE_NO_WINDOW` on Windows, bounded stdout/stderr pipes, and a hard timeout.
pub fn run_command_with_timeout(cmd: &mut Command, timeout: StdDuration) -> Option<Output> {
    const MAX_PIPE_BYTES: u64 = 512 * 1024;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().ok()?;
    let stdout_handle = child.stdout.take().map(|pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.take(MAX_PIPE_BYTES).read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.take(MAX_PIPE_BYTES).read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.map(|h| h.join());
                    let _ = stderr_handle.map(|h| h.join());
                    return None;
                }
                std::thread::sleep(StdDuration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.map(|h| h.join());
                let _ = stderr_handle.map(|h| h.join());
                return None;
            }
        }
    };

    let stdout = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    Some(Output {
        status,
        stdout,
        stderr,
    })
}

/// Reads a generic credential blob from Windows Credential Manager (`CredReadW`).
#[cfg(target_os = "windows")]
pub fn read_windows_credential(target: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Security::Credentials::{
        CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC,
    };

    let target_w: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe {
        if CredReadW(PCWSTR(target_w.as_ptr()), CRED_TYPE_GENERIC, None, &mut cred_ptr).is_err()
            || cred_ptr.is_null()
        {
            return None;
        }
        let cred = &*cred_ptr;
        let result = if !cred.CredentialBlob.is_null() && cred.CredentialBlobSize > 0 {
            let bytes = std::slice::from_raw_parts(
                cred.CredentialBlob,
                cred.CredentialBlobSize as usize,
            );
            decode_credential_blob(bytes)
        } else {
            None
        };
        CredFree(cred_ptr.cast());
        result
    }
}

#[cfg(not(target_os = "windows"))]
pub fn read_windows_credential(_target: &str) -> Option<String> {
    None
}

#[cfg(target_os = "windows")]
fn decode_credential_blob(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    // Windows Credential Manager stores UTF-8 for Go/Rust CLIs (e.g. `gh`) and UTF-16LE for Win32 UI apps.
    let decoded = if bytes.len() >= 2 && bytes.len() % 2 == 0 && bytes.iter().skip(1).step_by(2).any(|&b| b == 0) {
        let u16s: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let clean = decoded.trim_matches('\0').trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_string())
    }
}

#[cfg(target_os = "macos")]
const MACOS_SECURITY_TIMEOUT: StdDuration = StdDuration::from_millis(1500);

#[cfg(target_os = "macos")]
pub fn read_macos_keychain_secret(service: &str, account: Option<&str>) -> Option<String> {
    let mut cmd = Command::new("/usr/bin/security");
    cmd.arg("find-generic-password").arg("-s").arg(service);
    if let Some(acc) = account {
        cmd.arg("-a").arg(acc);
    }
    cmd.arg("-w");
    let out = run_command_with_timeout(&mut cmd, MACOS_SECURITY_TIMEOUT)?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_macos_keychain_secret(_service: &str, _account: Option<&str>) -> Option<String> {
    None
}

/// Discovers the `acct` attribute for an existing macOS generic-password item.
#[cfg(target_os = "macos")]
pub fn find_macos_keychain_account(service: &str) -> Option<String> {
    let mut cmd = Command::new("/usr/bin/security");
    cmd.args(["find-generic-password", "-s", service]);
    let out = run_command_with_timeout(&mut cmd, MACOS_SECURITY_TIMEOUT)?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("\"acct\"<blob>=\"") {
            if let Some(acc) = rest.strip_suffix('"') {
                return Some(acc.to_string());
            }
        }
    }
    None
}

#[cfg(not(target_os = "macos"))]
pub fn find_macos_keychain_account(_service: &str) -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
pub fn write_macos_keychain_secret(service: &str, account: &str, secret: &str) -> bool {
    let mut cmd = Command::new("/usr/bin/security");
    cmd.args([
        "add-generic-password",
        "-U",
        "-s",
        service,
        "-a",
        account,
        "-w",
        secret,
    ]);
    run_command_with_timeout(&mut cmd, MACOS_SECURITY_TIMEOUT)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
pub fn write_macos_keychain_secret(_service: &str, _account: &str, _secret: &str) -> bool {
    false
}

#[cfg(target_os = "macos")]
pub fn delete_macos_keychain_secret(service: &str, account: Option<&str>) -> bool {
    let mut cmd = Command::new("/usr/bin/security");
    cmd.arg("delete-generic-password").arg("-s").arg(service);
    if let Some(acc) = account {
        cmd.arg("-a").arg(acc);
    }
    run_command_with_timeout(&mut cmd, MACOS_SECURITY_TIMEOUT)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
pub fn delete_macos_keychain_secret(_service: &str, _account: Option<&str>) -> bool {
    false
}

/// Parses ISO-8601/RFC-3339 strings (with or without trailing Z/offset) or epoch sec/ms values.
pub fn parse_flexible_timestamp(val: &Value) -> Option<DateTime<Utc>> {
    if let Some(n) = val.as_i64() {
        return epoch_num_to_utc(n);
    }
    if let Some(f) = val.as_f64() {
        if f.is_finite() {
            return epoch_num_to_utc(f.round() as i64);
        }
    }
    let s = val.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<i64>() {
        return epoch_num_to_utc(n);
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    let with_z = format!("{s}Z");
    if let Ok(dt) = DateTime::parse_from_rfc3339(&with_z) {
        return Some(dt.with_timezone(&Utc));
    }
    None
}

fn epoch_num_to_utc(n: i64) -> Option<DateTime<Utc>> {
    if n <= 0 {
        return None;
    }
    if n > 10_000_000_000 {
        Utc.timestamp_millis_opt(n).single()
    } else {
        Utc.timestamp_opt(n, 0).single()
    }
}

pub fn open_url_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
        let h = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (h.0 as isize) <= 32 {
            return Err(format!("ShellExecuteW failed ({:?})", h.0));
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let st = std::process::Command::new("/usr/bin/open")
            .arg(url)
            .status()
            .map_err(|e| format!("open browser: {e}"))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("open exited with {st}"))
        }
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let st = std::process::Command::new("xdg-open")
            .arg(url)
            .status()
            .map_err(|e| format!("xdg-open: {e}"))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("xdg-open exited with {st}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_flexible_timestamps() {
        assert!(parse_flexible_timestamp(&json!("2026-12-08T10:00:00Z")).is_some());
        assert!(parse_flexible_timestamp(&json!("2026-12-08T10:00:00.123456")).is_some());
        assert_eq!(
            parse_flexible_timestamp(&json!(1_760_000_000)).unwrap().timestamp(),
            1_760_000_000
        );
        assert_eq!(
            parse_flexible_timestamp(&json!(1_760_000_000_000i64)).unwrap().timestamp(),
            1_760_000_000
        );
    }

    #[test]
    fn parses_simple_toml_kv() {
        let m = parse_simple_toml_strings("[auth]\ntoken = \"abc123\"\n");
        assert_eq!(m.get("token").map(String::as_str), Some("abc123"));
        assert_eq!(m.get("auth.token").map(String::as_str), Some("abc123"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn decodes_utf8_and_utf16_credential_blobs() {
        assert_eq!(decode_credential_blob(b"gho_sample").as_deref(), Some("gho_sample"));
        let wide: Vec<u8> = "tok123"
            .encode_utf16()
            .flat_map(|c| c.to_le_bytes())
            .collect();
        assert_eq!(decode_credential_blob(&wide).as_deref(), Some("tok123"));
    }
}
