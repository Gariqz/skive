use crate::payload::{self, has_embedded_payload};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOptions {
    pub install_dir: PathBuf,
    pub create_shortcut: bool,
    pub launch_at_login: bool,
    pub add_to_path: bool,
    pub write_registry: bool,
    pub launch_after: bool,
    pub remove_user_data_on_uninstall: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            install_dir: default_install_dir(),
            create_shortcut: true,
            launch_at_login: true,
            add_to_path: true,
            write_registry: true,
            launch_after: true,
            remove_user_data_on_uninstall: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallOptions {
    pub install_dir: PathBuf,
    pub remove_shortcuts: bool,
    pub remove_path: bool,
    pub remove_registry: bool,
    pub remove_user_data: bool,
}

impl Default for UninstallOptions {
    fn default() -> Self {
        Self {
            install_dir: default_install_dir(),
            remove_shortcuts: true,
            remove_path: true,
            remove_registry: true,
            remove_user_data: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReceipt {
    pub install_dir: PathBuf,
    pub skive_sha256: String,
    pub skive_cli_sha256: String,
    pub shortcut_created: bool,
    pub launch_at_login: bool,
    pub path_updated: bool,
    pub registry_written: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExistingInstall {
    pub install_dir: PathBuf,
    pub installed_version: Option<String>,
    pub has_skive_exe: bool,
    pub has_skive_cli: bool,
    pub is_legacy_brim: bool,
}

pub fn default_install_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let pb = PathBuf::from(local);
            if !pb.as_os_str().is_empty() {
                return pb.join("Skive").join("bin");
            }
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return PathBuf::from(home)
            .join("AppData")
            .join("Local")
            .join("Skive")
            .join("bin");
    }
    PathBuf::from("Skive").join("bin")
}

pub fn legacy_brim_bin_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let pb = PathBuf::from(local);
            if !pb.as_os_str().is_empty() {
                return Some(pb.join("Brim").join("bin"));
            }
        }
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| {
            PathBuf::from(home)
                .join("AppData")
                .join("Local")
                .join("Brim")
                .join("bin")
        })
}

#[cfg(target_os = "windows")]
pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| {
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Skive.lnk")
    })
}

#[cfg(target_os = "windows")]
pub fn legacy_start_menu_shortcut_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| {
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Brim.lnk")
    })
}

fn normalize_path_segment(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = s[1..s.len() - 1].trim().to_string();
    }
    let mut normalized = s.replace('/', "\\");
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    if normalized.len() == 2 && normalized.ends_with(':') {
        normalized.push('\\');
    }
    normalized.to_ascii_lowercase()
}

pub fn add_dir_to_path_str(existing: &str, dir: &str) -> String {
    let target_clean = dir.trim();
    if target_clean.is_empty() {
        return existing
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(";");
    }

    let target_norm = normalize_path_segment(target_clean);
    let mut entries: Vec<String> = Vec::new();
    let mut inserted = false;

    for seg in existing.split(';') {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        if normalize_path_segment(trimmed) == target_norm {
            if !inserted {
                entries.push(target_clean.to_string());
                inserted = true;
            }
        } else {
            entries.push(trimmed.to_string());
        }
    }

    if !inserted {
        entries.push(target_clean.to_string());
    }

    entries.join(";")
}

pub fn remove_dir_from_path_str(existing: &str, dir: &str) -> String {
    let target_clean = dir.trim();
    if target_clean.is_empty() {
        return existing
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(";");
    }

    let target_norm = normalize_path_segment(target_clean);
    let mut entries: Vec<String> = Vec::new();
    for seg in existing.split(';') {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        if normalize_path_segment(trimmed) != target_norm {
            entries.push(trimmed.to_string());
        }
    }
    entries.join(";")
}

pub fn escape_ps_single_quoted(input: &str) -> String {
    input.replace('\'', "''")
}

pub fn middle_elide_path(path: &Path, max_chars: usize) -> String {
    let full = path.display().to_string();
    let chars: Vec<char> = full.chars().collect();
    if chars.len() <= max_chars || max_chars < 12 {
        return full;
    }
    let keep = (max_chars - 3) / 2;
    let head: String = chars[..keep].iter().collect();
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("{head}...{tail}")
}

pub fn same_windows_path(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (fs::canonicalize(a), fs::canonicalize(b)) {
        return normalize_path_segment(&ca.to_string_lossy())
            == normalize_path_segment(&cb.to_string_lossy());
    }
    normalize_path_segment(&a.to_string_lossy()) == normalize_path_segment(&b.to_string_lossy())
}

pub fn atomic_write_bytes(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("payload");
    let tmp_path = dest.with_file_name(format!("{file_name}.tmp.{}", std::process::id()));

    {
        let mut file = fs::File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temp file {}: {e}", tmp_path.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write {}: {e}", tmp_path.display()))?;
        file.sync_all()
            .map_err(|e| format!("Failed to flush {}: {e}", tmp_path.display()))?;
    }

    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to replace {}: {err}", dest.display()));
    }
    Ok(())
}

pub fn detect_existing_install_at(
    dir: &Path,
    reg_dir: Option<&Path>,
    reg_ver: Option<String>,
) -> Option<ExistingInstall> {
    let candidate_dir = if dir.join("skive.exe").exists() || dir.join("Skive-Setup.exe").exists() {
        dir.to_path_buf()
    } else if let Some(rd) = reg_dir {
        if rd.exists() {
            rd.to_path_buf()
        } else {
            return None;
        }
    } else {
        return None;
    };

    let has_skive_exe = candidate_dir.join("skive.exe").is_file();
    let has_skive_cli = candidate_dir.join("skive-cli.exe").is_file();
    if !has_skive_exe
        && !has_skive_cli
        && !candidate_dir.join("Skive-Setup.exe").is_file()
        && reg_ver.is_none()
    {
        return None;
    }

    Some(ExistingInstall {
        install_dir: candidate_dir,
        installed_version: reg_ver,
        has_skive_exe,
        has_skive_cli,
        is_legacy_brim: false,
    })
}

pub fn detect_legacy_brim_at(
    legacy_dir: &Path,
    legacy_reg_dir: Option<&Path>,
    legacy_reg_ver: Option<String>,
) -> Option<ExistingInstall> {
    let candidate_dir = if legacy_dir.join("brim.exe").exists()
        || legacy_dir.join("Brim-Setup.exe").exists()
    {
        legacy_dir.to_path_buf()
    } else if let Some(rd) = legacy_reg_dir {
        if rd.exists() {
            rd.to_path_buf()
        } else {
            return None;
        }
    } else {
        return None;
    };

    let has_legacy_exe = candidate_dir.join("brim.exe").is_file();
    let has_legacy_cli = candidate_dir.join("brim-cli.exe").is_file();
    if !has_legacy_exe
        && !has_legacy_cli
        && !candidate_dir.join("Brim-Setup.exe").is_file()
        && legacy_reg_ver.is_none()
    {
        return None;
    }

    Some(ExistingInstall {
        install_dir: candidate_dir,
        installed_version: legacy_reg_ver,
        has_skive_exe: has_legacy_exe,
        has_skive_cli: has_legacy_cli,
        is_legacy_brim: true,
    })
}

pub fn check_payload_ready() -> Result<(), String> {
    if has_embedded_payload() {
        Ok(())
    } else {
        Err(
            "No embedded release binaries found in this setup build. Build skive and skive-cli in release mode first."
                .to_string(),
        )
    }
}

#[cfg(target_os = "windows")]
mod win {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::time::Duration;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HWND, LPARAM, WPARAM};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD,
        REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PostMessageW, SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG,
        WM_CLOSE, WM_SETTINGCHANGE,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Skive";
    const LEGACY_UNINSTALL_SUBKEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Brim";
    const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const ENV_SUBKEY: &str = "Environment";

    fn wide_z(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn utf16_bytes_z(s: &str) -> Vec<u8> {
        let w = wide_z(s);
        let mut out = Vec::with_capacity(w.len() * 2);
        for u in w {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out
    }

    unsafe fn reg_read_string(hkey: HKEY, value_name: &str) -> Option<(String, REG_VALUE_TYPE)> {
        let val_w = wide_z(value_name);
        let mut reg_type = REG_VALUE_TYPE(0);
        let mut byte_len: u32 = 0;
        let st = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut byte_len),
        );
        if st.is_err() || byte_len == 0 {
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let st2 = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        );
        if st2.is_err() {
            return None;
        }
        let words = (byte_len as usize) / 2;
        let slice = &buf[..words.min(buf.len())];
        let trimmed_end = slice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(slice.len());
        Some((String::from_utf16_lossy(&slice[..trimmed_end]), reg_type))
    }

    unsafe fn reg_set_string(
        hkey: HKEY,
        value_name: &str,
        value: &str,
        reg_type: REG_VALUE_TYPE,
    ) -> Result<(), String> {
        let val_w = wide_z(value_name);
        let bytes = utf16_bytes_z(value);
        let st = RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), Some(0), reg_type, Some(&bytes));
        if st.is_err() {
            Err(format!("Failed to write registry value {value_name}: {st:?}"))
        } else {
            Ok(())
        }
    }

    unsafe fn reg_set_dword(hkey: HKEY, value_name: &str, value: u32) -> Result<(), String> {
        let val_w = wide_z(value_name);
        let bytes = value.to_le_bytes();
        let st = RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), Some(0), REG_DWORD, Some(&bytes));
        if st.is_err() {
            Err(format!("Failed to write DWORD {value_name}: {st:?}"))
        } else {
            Ok(())
        }
    }

    fn broadcast_environment_change() {
        let env_w = wide_z("Environment");
        unsafe {
            let mut result: usize = 0;
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(env_w.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                1000,
                Some(&mut result),
            );
        }
    }

    fn read_uninstall_reg_info(subkey: &str) -> (Option<PathBuf>, Option<String>) {
        let sub_w = wide_z(subkey);
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_w.as_ptr()),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return (None, None);
            }
            let loc = reg_read_string(hkey, "InstallLocation").map(|(s, _)| PathBuf::from(s));
            let ver = reg_read_string(hkey, "DisplayVersion").map(|(s, _)| s);
            let _ = RegCloseKey(hkey);
            (loc, ver)
        }
    }

    pub fn detect_existing_install(preferred_dir: Option<&Path>) -> Option<ExistingInstall> {
        let dir = preferred_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(default_install_dir);
        let (reg_dir, reg_ver) = read_uninstall_reg_info(UNINSTALL_SUBKEY);
        if let Some(found) = detect_existing_install_at(&dir, reg_dir.as_deref(), reg_ver) {
            return Some(found);
        }

        let (legacy_reg_dir, legacy_reg_ver) = read_uninstall_reg_info(LEGACY_UNINSTALL_SUBKEY);
        if let Some(legacy_dir) = legacy_brim_bin_dir() {
            return detect_legacy_brim_at(&legacy_dir, legacy_reg_dir.as_deref(), legacy_reg_ver);
        }
        None
    }

    fn find_window_by_class(class_name: &str) -> Option<HWND> {
        let cls_w = wide_z(class_name);
        unsafe {
            FindWindowW(PCWSTR(cls_w.as_ptr()), None)
                .ok()
                .filter(|h| !h.is_invalid())
        }
    }

    fn close_window_or_kill(class_name: &str, image_name: &str) {
        if let Some(hwnd) = find_window_by_class(class_name) {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            for _ in 0..8 {
                std::thread::sleep(Duration::from_millis(50));
                if find_window_by_class(class_name).is_none() {
                    break;
                }
            }
        }

        if let Ok(out) = Command::new("taskkill")
            .args(["/IM", image_name, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                std::thread::sleep(Duration::from_millis(160));
            }
        }
    }

    pub fn stop_running_skive() {
        close_window_or_kill("SkiveWindowClass", "skive.exe");
    }

    pub fn stop_running_legacy_brim() {
        close_window_or_kill("BrimWindowClass", "brim.exe");
    }

    fn create_start_menu_shortcut(target_exe: &Path, working_dir: &Path) -> Result<(), String> {
        let Some(lnk_path) = start_menu_shortcut_path() else {
            return Err("APPDATA environment variable is unavailable".to_string());
        };
        if let Some(parent) = lnk_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create Start Menu folder: {e}"))?;
        }

        let lnk = escape_ps_single_quoted(&lnk_path.display().to_string());
        let target = escape_ps_single_quoted(&target_exe.display().to_string());
        let work = escape_ps_single_quoted(&working_dir.display().to_string());
        let script = format!(
            "$ws = New-Object -ComObject WScript.Shell; \
             $s = $ws.CreateShortcut('{lnk}'); \
             $s.TargetPath = '{target}'; \
             $s.WorkingDirectory = '{work}'; \
             $s.IconLocation = '{target},0'; \
             $s.Description = 'Skive AI Quota Monitor'; \
             $s.Save()"
        );

        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to run PowerShell for shortcut: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "Failed to create Start Menu shortcut: {}",
                stderr.trim()
            ));
        }
        Ok(())
    }

    fn remove_start_menu_shortcut() -> Result<(), String> {
        let Some(lnk_path) = start_menu_shortcut_path() else {
            return Ok(());
        };
        if lnk_path.exists() {
            fs::remove_file(&lnk_path)
                .map_err(|e| format!("Failed to remove Start Menu shortcut: {e}"))?;
        }
        Ok(())
    }

    fn remove_legacy_brim_shortcut() {
        if let Some(lnk_path) = legacy_start_menu_shortcut_path() {
            if lnk_path.exists() {
                let _ = fs::remove_file(&lnk_path);
            }
        }
    }

    fn update_user_path(dir: &Path, add: bool, legacy_dir_to_remove: Option<&Path>) -> Result<(), String> {
        let sub_w = wide_z(ENV_SUBKEY);
        let dir_str = dir.display().to_string();
        unsafe {
            let mut hkey = HKEY::default();
            let st = RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), &mut hkey);
            if st.is_err() {
                return Err(format!("Failed to open HKCU\\Environment: {st:?}"));
            }

            let existing = reg_read_string(hkey, "Path");
            let (old_val, reg_type) = match existing {
                Some((s, ty)) => {
                    let keep_ty = if ty == REG_EXPAND_SZ || ty == REG_SZ {
                        ty
                    } else {
                        REG_EXPAND_SZ
                    };
                    (s, keep_ty)
                }
                None => (String::new(), REG_EXPAND_SZ),
            };

            let mut updated = if add {
                add_dir_to_path_str(&old_val, &dir_str)
            } else {
                remove_dir_from_path_str(&old_val, &dir_str)
            };

            if let Some(legacy_dir) = legacy_dir_to_remove {
                updated = remove_dir_from_path_str(&updated, &legacy_dir.display().to_string());
            }

            let res = if updated != old_val || (add && existing_lacks_path(&old_val, &dir_str)) {
                if updated.is_empty() && !add {
                    let val_w = wide_z("Path");
                    let _ = RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr()));
                    broadcast_environment_change();
                    Ok(())
                } else {
                    let write_res = reg_set_string(hkey, "Path", &updated, reg_type);
                    if write_res.is_ok() {
                        broadcast_environment_change();
                    }
                    write_res
                }
            } else {
                Ok(())
            };

            let _ = RegCloseKey(hkey);
            res
        }
    }

    fn existing_lacks_path(existing: &str, dir: &str) -> bool {
        remove_dir_from_path_str(existing, dir) == existing
    }

    fn sync_autostart_target(target_exe: Option<&Path>) -> Result<(), String> {
        let sub_w = wide_z(RUN_SUBKEY);
        let val_w = wide_z("Skive");
        let legacy_brim_w = wide_z("Brim");
        let legacy_island_w = wide_z("AIUsageIsland");
        unsafe {
            let mut hkey = HKEY::default();
            let st = RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), &mut hkey);
            if st.is_err() {
                return Err(format!("Failed to open Run key: {st:?}"));
            }

            // Always remove legacy autostart entries cleanly
            let _ = RegDeleteValueW(hkey, PCWSTR(legacy_brim_w.as_ptr()));
            let _ = RegDeleteValueW(hkey, PCWSTR(legacy_island_w.as_ptr()));
            let res = match target_exe {
                Some(exe) => {
                    let cmd = format!("\"{}\"", exe.display());
                    reg_set_string(hkey, "Skive", &cmd, REG_SZ)
                }
                None => {
                    let del_st = RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr()));
                    if del_st.is_err() && del_st != ERROR_FILE_NOT_FOUND {
                        Err(format!("Failed to remove Run\\Skive: {del_st:?}"))
                    } else {
                        Ok(())
                    }
                }
            };
            let _ = RegCloseKey(hkey);
            res
        }
    }

    fn remove_legacy_uninstall_registry() {
        let legacy_sub_w = wide_z(LEGACY_UNINSTALL_SUBKEY);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(legacy_sub_w.as_ptr()));
        }
    }

    fn write_uninstall_registry(
        install_dir: &Path,
        skive_exe: &Path,
        setup_exe: &Path,
        estimated_kb: u32,
    ) -> Result<(), String> {
        let sub_w = wide_z(UNINSTALL_SUBKEY);
        unsafe {
            let mut hkey = HKEY::default();
            let st = RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), &mut hkey);
            if st.is_err() {
                return Err(format!("Failed to create Uninstall registry key: {st:?}"));
            }

            let result = (|| {
                reg_set_string(hkey, "DisplayName", "Skive", REG_SZ)?;
                reg_set_string(hkey, "DisplayVersion", env!("CARGO_PKG_VERSION"), REG_SZ)?;
                reg_set_string(hkey, "Publisher", "Skive", REG_SZ)?;
                reg_set_string(
                    hkey,
                    "InstallLocation",
                    &install_dir.display().to_string(),
                    REG_SZ,
                )?;
                reg_set_string(
                    hkey,
                    "DisplayIcon",
                    &format!("{},0", skive_exe.display()),
                    REG_SZ,
                )?;
                reg_set_string(
                    hkey,
                    "UninstallString",
                    &format!("\"{}\" --uninstall", setup_exe.display()),
                    REG_SZ,
                )?;
                reg_set_string(
                    hkey,
                    "QuietUninstallString",
                    &format!("\"{}\" --uninstall --silent", setup_exe.display()),
                    REG_SZ,
                )?;
                reg_set_string(
                    hkey,
                    "URLInfoAbout",
                    "https://github.com/Gariqz/skive",
                    REG_SZ,
                )?;
                reg_set_dword(hkey, "NoModify", 1)?;
                reg_set_dword(hkey, "NoRepair", 1)?;
                reg_set_dword(hkey, "EstimatedSize", estimated_kb.max(1))?;
                Ok(())
            })();

            let _ = RegCloseKey(hkey);
            result
        }
    }

    fn remove_uninstall_registry() -> Result<(), String> {
        let sub_w = wide_z(UNINSTALL_SUBKEY);
        unsafe {
            let st = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()));
            if st.is_err() && st != ERROR_FILE_NOT_FOUND {
                return Err(format!("Failed to delete Uninstall key: {st:?}"));
            }
        }
        Ok(())
    }

    pub fn launch_skive_binary(install_dir: &Path) -> Result<(), String> {
        let exe = install_dir.join("skive.exe");
        if !exe.is_file() {
            return Err(format!("Cannot find {}", exe.display()));
        }
        Command::new(&exe)
            .current_dir(install_dir)
            .spawn()
            .map_err(|e| format!("Failed to launch Skive: {e}"))?;
        Ok(())
    }

    pub fn run_install<F>(opts: &InstallOptions, on_progress: F) -> Result<InstallReceipt, String>
    where
        F: FnMut(usize, f32, &str),
    {
        check_payload_ready()?;
        let skive_payload = payload::extract_skive_exe()?;
        let cli_payload = payload::extract_skive_cli()?;
        run_install_with_binaries(
            opts,
            &skive_payload.bytes,
            &cli_payload.bytes,
            true,
            on_progress,
        )
    }

    pub(crate) fn run_install_with_binaries<F>(
        opts: &InstallOptions,
        skive_bytes: &[u8],
        cli_bytes: &[u8],
        allow_process_stop: bool,
        mut on_progress: F,
    ) -> Result<InstallReceipt, String>
    where
        F: FnMut(usize, f32, &str),
    {
        let skive_dest = opts.install_dir.join("skive.exe");
        let cli_dest = opts.install_dir.join("skive-cli.exe");
        let setup_dest = opts.install_dir.join("Skive-Setup.exe");

        on_progress(0, 0.08, "Checking for running Skive or legacy Brim processes");
        let need_stop_skive =
            skive_dest.exists() || cli_dest.exists() || find_window_by_class("SkiveWindowClass").is_some();
        let need_stop_brim = find_window_by_class("BrimWindowClass").is_some()
            || legacy_brim_bin_dir()
                .map(|d| d.join("brim.exe").is_file())
                .unwrap_or(false);
        if allow_process_stop {
            if need_stop_skive {
                stop_running_skive();
            }
            if need_stop_brim {
                stop_running_legacy_brim();
            }
        }
        on_progress(0, 0.22, "Ready to write application binaries");

        on_progress(1, 0.34, "Verifying SHA-256 and writing skive.exe");
        let skive_sha256 = payload::sha256_hex(skive_bytes);
        atomic_write_bytes(&skive_dest, skive_bytes)?;

        on_progress(1, 0.48, "Verifying SHA-256 and writing skive-cli.exe");
        let cli_sha256 = payload::sha256_hex(cli_bytes);
        atomic_write_bytes(&cli_dest, cli_bytes)?;

        if let Ok(cur_exe) = std::env::current_exe() {
            if !same_windows_path(&cur_exe, &setup_dest) {
                if let Ok(setup_bytes) = fs::read(&cur_exe) {
                    let _ = atomic_write_bytes(&setup_dest, &setup_bytes);
                }
            }
        }
        on_progress(1, 0.58, "Binaries verified and written");

        // Graceful takeover preserves %LOCALAPPDATA%\Brim\{config.json, accounts.dpapi, antigravity-oauth.json}
        // so Skive auto-migrates user data on first launch.
        on_progress(2, 0.65, "Configuring Windows shortcuts, PATH, and legacy cleanup");
        if opts.create_shortcut {
            remove_legacy_brim_shortcut();
            create_start_menu_shortcut(&skive_dest, &opts.install_dir)?;
        }
        if opts.add_to_path {
            let legacy_bin = legacy_brim_bin_dir();
            update_user_path(&opts.install_dir, true, legacy_bin.as_deref())?;
        }
        if opts.launch_at_login {
            sync_autostart_target(Some(&skive_dest))?;
        } else if opts.write_registry {
            // Still remove obsolete Run\Brim & Run\AIUsageIsland entries when updating system integration
            let _ = sync_autostart_target(None);
        }
        on_progress(2, 0.84, "Shortcuts and PATH updated");

        on_progress(3, 0.90, "Registering Skive in Windows Apps");
        if opts.write_registry {
            remove_legacy_uninstall_registry();
            let total_kb = ((skive_bytes.len() + cli_bytes.len()) / 1024) as u32;
            write_uninstall_registry(&opts.install_dir, &skive_dest, &setup_dest, total_kb)?;
        }
        on_progress(3, 1.0, "Installation complete");

        Ok(InstallReceipt {
            install_dir: opts.install_dir.clone(),
            skive_sha256,
            skive_cli_sha256: cli_sha256,
            shortcut_created: opts.create_shortcut,
            launch_at_login: opts.launch_at_login,
            path_updated: opts.add_to_path,
            registry_written: opts.write_registry,
        })
    }

    fn remove_user_data_dir(install_dir: &Path) {
        let Some(data_dir) = skive_core::config::AppConfig::app_data_dir() else {
            return;
        };
        if !data_dir.exists() {
            return;
        }
        if let Ok(entries) = fs::read_dir(&data_dir) {
            for ent in entries.flatten() {
                let p = ent.path();
                if same_windows_path(&p, install_dir) {
                    continue;
                }
                if p.is_dir() {
                    let _ = fs::remove_dir_all(&p);
                } else {
                    let _ = fs::remove_file(&p);
                }
            }
        }
        let _ = fs::remove_dir(&data_dir);
    }

    pub fn run_uninstall<F>(opts: &UninstallOptions, on_progress: F) -> Result<(), String>
    where
        F: FnMut(usize, f32, &str),
    {
        run_uninstall_with_options(opts, true, on_progress)
    }

    pub(crate) fn run_uninstall_with_options<F>(
        opts: &UninstallOptions,
        allow_process_stop: bool,
        mut on_progress: F,
    ) -> Result<(), String>
    where
        F: FnMut(usize, f32, &str),
    {
        on_progress(0, 0.12, "Stopping running Skive processes");
        if allow_process_stop {
            stop_running_skive();
        }

        on_progress(1, 0.35, "Removing Start Menu shortcut");
        if opts.remove_shortcuts {
            remove_start_menu_shortcut()?;
        }

        on_progress(2, 0.62, "Cleaning startup, PATH, and Apps registration");
        if opts.remove_registry {
            sync_autostart_target(None)?;
            remove_uninstall_registry()?;
        }
        if opts.remove_path {
            update_user_path(&opts.install_dir, false, None)?;
        }

        on_progress(3, 0.86, "Removing installed binaries");
        for bin in ["skive.exe", "skive-cli.exe"] {
            let p = opts.install_dir.join(bin);
            if p.exists() {
                fs::remove_file(&p).map_err(|e| format!("Failed to delete {}: {e}", p.display()))?;
            }
        }

        if opts.remove_user_data {
            remove_user_data_dir(&opts.install_dir);
        }

        let setup_exe = opts.install_dir.join("Skive-Setup.exe");
        let running_from_setup = std::env::current_exe()
            .map(|cur| same_windows_path(&cur, &setup_exe))
            .unwrap_or(false);

        if running_from_setup {
            let setup_s = setup_exe.display().to_string();
            let dir_s = opts.install_dir.display().to_string();
            let cmd = format!(
                "ping -n 3 127.0.0.1 >nul & del /f /q \"{setup_s}\" & rmdir \"{dir_s}\""
            );
            let _ = Command::new("cmd.exe")
                .args(["/C", &cmd])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        } else {
            if setup_exe.exists() {
                let _ = fs::remove_file(&setup_exe);
            }
            let _ = fs::remove_dir(&opts.install_dir);
            if opts.remove_user_data {
                if let Some(parent) = opts.install_dir.parent() {
                    let _ = fs::remove_dir(parent);
                }
            }
        }

        on_progress(3, 1.0, "Skive has been uninstalled");
        Ok(())
    }
}

#[cfg(target_os = "windows")]
pub use win::{detect_existing_install, launch_skive_binary, run_install, run_uninstall};
#[cfg(all(target_os = "windows", test))]
pub(crate) use win::{run_install_with_binaries, run_uninstall_with_options};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_dir_to_path_deduplicates_case_insensitively() {
        let dir = r"C:\Users\Demo\AppData\Local\Skive\bin";
        assert_eq!(add_dir_to_path_str("", dir), dir);
        assert_eq!(
            add_dir_to_path_str(r"C:\Windows\System32;C:\Tools\", dir),
            r"C:\Windows\System32;C:\Tools\;C:\Users\Demo\AppData\Local\Skive\bin"
        );
        assert_eq!(
            add_dir_to_path_str(
                r";C:\Windows\System32;;c:\users\demo\appdata\local\skive\bin\;C:\Users\Demo\AppData\Local\Skive\bin;",
                dir
            ),
            r"C:\Windows\System32;C:\Users\Demo\AppData\Local\Skive\bin"
        );
    }

    #[test]
    fn remove_dir_from_path_cleans_semicolons_and_legacy_brim_bin() {
        let dir = r"C:\Users\Demo\AppData\Local\Skive\bin";
        let legacy = r"C:\Users\Demo\AppData\Local\Brim\bin";
        let existing =
            r";c:\users\demo\appdata\local\brim\bin\;C:\Windows\System32;;C:\Users\Demo\AppData\Local\Skive\bin;C:\Tools;";
        let after_skive = remove_dir_from_path_str(existing, dir);
        assert_eq!(
            remove_dir_from_path_str(&after_skive, legacy),
            r"C:\Windows\System32;C:\Tools"
        );
        assert_eq!(remove_dir_from_path_str(dir, dir), "");
    }

    #[test]
    fn powershell_single_quote_escaping_doubles_quotes() {
        assert_eq!(
            escape_ps_single_quoted(r"C:\Users\O'Connor\Skive.lnk"),
            r"C:\Users\O''Connor\Skive.lnk"
        );
    }

    #[test]
    fn atomic_write_creates_and_replaces_file_cleanly() {
        let temp_root = std::env::temp_dir().join(format!(
            "skive-installer-atomic-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_root);
        let target = temp_root.join("sub").join("test.bin");
        atomic_write_bytes(&target, b"first-version").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first-version");

        atomic_write_bytes(&target, b"second-version").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second-version");
        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn path_elision_keeps_head_and_tail() {
        let p = Path::new(r"C:\Users\Developer\AppData\Local\Programs\Skive\bin");
        let elided = middle_elide_path(p, 28);
        assert!(elided.contains("..."));
        assert!(elided.len() <= 29);
    }

    #[test]
    fn detects_legacy_brim_install_without_touching_data() {
        let temp_root = std::env::temp_dir().join(format!(
            "skive-installer-legacy-detect-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_root);
        let brim_data = temp_root.join("Brim");
        let brim_bin = brim_data.join("bin");
        fs::create_dir_all(&brim_bin).unwrap();
        fs::write(brim_data.join("config.json"), b"{}").unwrap();
        fs::write(brim_bin.join("brim.exe"), b"old-brim").unwrap();

        let detected =
            detect_legacy_brim_at(&brim_bin, None, Some("0.3.0".to_string())).unwrap();
        assert!(detected.is_legacy_brim);
        assert!(detected.has_skive_exe);
        assert_eq!(detected.installed_version.as_deref(), Some("0.3.0"));
        assert!(brim_data.join("config.json").is_file());

        let _ = fs::remove_dir_all(&temp_root);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn isolated_temp_dir_install_and_uninstall_roundtrip() {
        let temp_root = std::env::temp_dir().join(format!(
            "skive-installer-isolated-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_root);
        let install_dir = temp_root.join("bin");

        let install_opts = InstallOptions {
            install_dir: install_dir.clone(),
            create_shortcut: false,
            launch_at_login: false,
            add_to_path: false,
            write_registry: false,
            launch_after: false,
            remove_user_data_on_uninstall: false,
        };

        let skive_fake = b"MZ-test-skive-gui-payload";
        let cli_fake = b"MZ-test-skive-cli-payload";
        let mut steps = Vec::new();
        let receipt = win::run_install_with_binaries(
            &install_opts,
            skive_fake,
            cli_fake,
            false,
            |step, progress, msg| steps.push((step, progress, msg.to_string())),
        )
        .unwrap();

        assert_eq!(receipt.install_dir, install_dir);
        assert_eq!(receipt.skive_sha256, payload::sha256_hex(skive_fake));
        assert_eq!(receipt.skive_cli_sha256, payload::sha256_hex(cli_fake));
        assert!(!receipt.shortcut_created);
        assert!(!receipt.launch_at_login);
        assert!(!receipt.path_updated);
        assert!(!receipt.registry_written);
        assert_eq!(fs::read(install_dir.join("skive.exe")).unwrap(), skive_fake);
        assert_eq!(fs::read(install_dir.join("skive-cli.exe")).unwrap(), cli_fake);
        assert!(steps.iter().any(|(_, p, _)| (*p - 1.0).abs() < 1e-4));

        let detected = detect_existing_install_at(&install_dir, None, None).unwrap();
        assert!(detected.has_skive_exe);
        assert!(detected.has_skive_cli);
        assert!(!detected.is_legacy_brim);

        let uninstall_opts = UninstallOptions {
            install_dir: install_dir.clone(),
            remove_shortcuts: false,
            remove_path: false,
            remove_registry: false,
            remove_user_data: false,
        };
        let mut un_steps = Vec::new();
        win::run_uninstall_with_options(&uninstall_opts, false, |step, progress, msg| {
            un_steps.push((step, progress, msg.to_string()));
        })
        .unwrap();

        assert!(!install_dir.join("skive.exe").exists());
        assert!(!install_dir.join("skive-cli.exe").exists());
        assert!(!install_dir.exists());
        assert!(un_steps.iter().any(|(_, p, _)| (*p - 1.0).abs() < 1e-4));

        let _ = fs::remove_dir_all(&temp_root);
    }
}
