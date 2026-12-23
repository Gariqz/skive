use crate::renderer::{RenderInput, SkiveEngine, SplashRenderInput};
use chrono::{Local, Utc};
use skive_core::config::{sync_launch_at_login, AppConfig, NotchPlacement};
use skive_core::crypto_store::{AccountsStore, LoadStatus, StoredAntigravityAccount};
use skive_core::ledger::{dispatch_webhook_if_configured, SparklineSummary, UsageLedger};
use skive_core::status_cache::{build_status_cache, write_status_cache};
use skive_core::model::{
    AccountSnapshot, FreshnessState, NumberMode, ProviderId, ProviderSnapshot,
};
use skive_core::providers::RefreshManager;
use skive_core::ui::animation::{ease_out_expo_quint, HoverAction, HoverIntent, MotionState};
use skive_core::ui::layout::{
    compute_host_window_origin, ActivePage, ComputedLayout, DesktopWorkArea, HitAction, RectF,
    EAR_R,
};
use skive_core::ui::theme::system_is_dark;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE,
    TRUE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ReleaseDC,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GetProcessHeap, HeapCompact, SetProcessWorkingSetSizeEx, HEAP_FLAGS,
    SETPROCESSWORKINGSETSIZEEX_FLAGS,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey,
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, TME_LEAVE,
    TRACKMOUSEEVENT, VK_ESCAPE, VK_MENU,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuItem, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW,
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, KillTimer, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, TrackPopupMenu, TranslateMessage, UpdateLayeredWindow,
    EVENT_SYSTEM_FOREGROUND, GWLP_USERDATA, HICON, HTCLIENT, HTTRANSPARENT, HWND_TOPMOST, ICONINFO,
    IDC_ARROW, IDC_HAND, IDI_APPLICATION, MA_NOACTIVATE, MF_BYCOMMAND, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, SPI_GETCLIENTAREAANIMATION, SPI_GETWORKAREA, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, ULW_ALPHA, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
const MONITORINFOF_PRIMARY: u32 = 1;

const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_ANIM: usize = 1;
const TIMER_REFRESH: usize = 3;
const TIMER_TRIM: usize = 5;

const TRIM_DELAY_MS: u32 = 1_500;
const HOTKEY_ID: i32 = 0x51A1;

const WM_APP_TRAY: u32 = WM_APP + 10;
const WM_APP_BG_EVENT: u32 = WM_APP + 11;
const WM_APP_WAKE_EXPAND: u32 = WM_APP + 12;
const WM_APP_REASSERT_ZORDER: u32 = WM_APP + 13;

const MENU_TOGGLE: u32 = 1001;
const MENU_REFRESH: u32 = 1002;
const MENU_SETTINGS: u32 = 1003;
const MENU_POS_NOTCH: u32 = 1010;
const MENU_POS_BELOW: u32 = 1011;
const MENU_POS_RIGHT: u32 = 1012;
const MENU_POS_LEFT: u32 = 1013;
const MENU_QUIT: u32 = 1099;

const HOTKEY_PRESETS: [Option<&str>; 4] = [
    Some("Ctrl+Shift+Space"),
    Some("Ctrl+Alt+S"),
    Some("Ctrl+Alt+Space"),
    None,
];

static MAIN_HWND_RAW: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn win_event_foreground_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    fg_hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    let main_raw = MAIN_HWND_RAW.load(Ordering::Relaxed);
    if main_raw == 0 || fg_hwnd.0 as isize == main_raw {
        return;
    }
    let _ = PostMessageW(
        Some(HWND(main_raw as *mut _)),
        WM_APP_REASSERT_ZORDER,
        WPARAM(0),
        LPARAM(0),
    );
}

#[derive(Clone, Copy)]
struct EnumMonitorEntry {
    hmon: HMONITOR,
    is_primary: bool,
    rc_monitor: RECT,
    rc_work: RECT,
}

unsafe extern "system" fn enum_monitors_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<EnumMonitorEntry>);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        list.push(EnumMonitorEntry {
            hmon,
            is_primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
            rc_monitor: mi.rcMonitor,
            rc_work: mi.rcWork,
        });
    }
    TRUE
}

unsafe fn enumerate_monitors() -> Vec<EnumMonitorEntry> {
    let mut list: Vec<EnumMonitorEntry> = Vec::with_capacity(4);
    let _ = EnumDisplayMonitors(
        None,
        None,
        Some(enum_monitors_proc),
        LPARAM(&mut list as *mut _ as isize),
    );
    list
}

fn debug_log_enabled() -> bool {
    if cfg!(debug_assertions) {
        return true;
    }
    std::env::var_os("SKIVE_DEBUG_LOG").as_deref() == Some(std::ffi::OsStr::new("1"))
}

fn log_runtime(msg: &str) {
    if !debug_log_enabled() {
        return;
    }
    let Some(dir) = AppConfig::app_data_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("runtime.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 65_536 {
            let _ = std::fs::write(&path, b"");
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "{ts} | {msg}");
    }
}

fn parse_hotkey(spec: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;
    for part in spec.split('+') {
        let tok = part.trim().to_ascii_lowercase();
        match tok.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "alt" => mods |= MOD_ALT,
            "win" | "super" | "meta" => mods |= MOD_WIN,
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "enter" => vk = Some(0x0D),
            s if s.len() == 1 => {
                let b = s.as_bytes()[0].to_ascii_uppercase();
                if b.is_ascii_alphanumeric() {
                    vk = Some(b as u32);
                }
            }
            s if s.starts_with('f') && s.len() <= 3 => {
                if let Ok(n) = s[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        vk = Some(0x70 + (n - 1));
                    }
                }
            }
            _ => return None,
        }
    }
    vk.map(|k| (mods, k))
}

unsafe fn trim_process_memory() {
    if let Ok(heap) = GetProcessHeap() {
        let _ = HeapCompact(heap, HEAP_FLAGS(0));
    }
    let _ = SetProcessWorkingSetSizeEx(
        GetCurrentProcess(),
        usize::MAX,
        usize::MAX,
        SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
    );
}

enum BgEvent {
    RefreshDone {
        snapshots: Vec<ProviderSnapshot>,
        store_snapshot: AccountsStore,
        mgr_updated: RefreshManager,
        sparklines: Vec<SparklineSummary>,
    },
    OAuthDone(Result<StoredAntigravityAccount, String>),
}

struct LayeredSurface {
    hdc: HDC,
    hbmp: HBITMAP,
    bits: *mut u8,
    w: u32,
    h: u32,
}

impl LayeredSurface {
    unsafe fn new() -> Self {
        let hdc = CreateCompatibleDC(None);
        Self {
            hdc,
            hbmp: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    unsafe fn ensure(&mut self, w: u32, h: u32) -> Result<(*mut u8, HDC), String> {
        if self.w == w && self.h == h && !self.bits.is_null() {
            return Ok((self.bits, self.hdc));
        }
        if !self.hbmp.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(self.hbmp.0));
            self.hbmp = HBITMAP::default();
            self.bits = std::ptr::null_mut();
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(Some(self.hdc), &bmi, DIB_RGB_COLORS, &mut ptr, None, 0)
            .map_err(|e| format!("CreateDIBSection({w}x{h}): {e}"))?;
        let _ = SelectObject(self.hdc, HGDIOBJ(hbmp.0));
        self.hbmp = hbmp;
        self.bits = ptr as *mut u8;
        self.w = w;
        self.h = h;
        Ok((self.bits, self.hdc))
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.hbmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.hbmp.0));
            }
            if !self.hdc.is_invalid() {
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}

struct SplashState {
    hwnd: HWND,
    surface: LayeredSurface,
    start_ms: u64,
    duration_ms: u64,
    skip_requested: bool,
}

struct AppState {
    hwnd: HWND,
    fg_hook: HWINEVENTHOOK,
    splash: Option<SplashState>,
    tray_icon: Option<HICON>,
    start_instant: Instant,
    cfg: AppConfig,
    store: AccountsStore,
    refresh_mgr: RefreshManager,
    snapshots: Vec<ProviderSnapshot>,
    sparklines: Vec<SparklineSummary>,
    fired_low_alerts: HashSet<String>,
    fired_pace_alerts: HashSet<String>,
    page: ActivePage,
    scroll_y: f32,
    pinned: bool,
    system_dark: bool,
    dpi: u32,
    mon_left: i32,
    mon_top: i32,
    mon_w: i32,
    mon_h: i32,
    work_top: i32,
    origin_x: i32,
    origin_y: i32,
    win_origin_x: i32,
    crop_x_dip: f32,
    last_layout: Option<ComputedLayout>,
    hover_intent: HoverIntent,
    motion: MotionState,
    hover_action: Option<HitAction>,
    pressed_action: Option<HitAction>,
    alt_drag: Option<(i32, i32)>,
    tracking_mouse: bool,
    hidden_by_fullscreen: bool,
    hidden_manually: bool,
    logged_first_present: bool,
    oauth_pending: bool,
    oauth_error: Option<String>,
    oauth_cancel: Option<Arc<AtomicBool>>,
    refresh_in_flight: bool,
    anim_timer_on: bool,
    trim_timer_on: bool,
    hotkey_registered: bool,
    bg_queue: Arc<Mutex<VecDeque<BgEvent>>>,
    engine: SkiveEngine,
    surface: LayeredSurface,
}

impl AppState {
    fn now_ms(&self) -> u64 {
        self.start_instant.elapsed().as_millis() as u64
    }

    fn area(&self) -> DesktopWorkArea {
        let scale = (self.dpi as f32 / 96.0).max(1.0);
        DesktopWorkArea {
            screen_w_dip: self.mon_w as f32 / scale,
            screen_h_dip: self.mon_h as f32 / scale,
            work_top_dip: ((self.work_top - self.mon_top) as f32 / scale).max(0.0),
            work_left_dip: 0.0,
            work_right_dip: self.mon_w as f32 / scale,
        }
    }

    fn placeholder_for_provider(&self, id: ProviderId) -> ProviderSnapshot {
        if id == ProviderId::Antigravity {
            let accs = if self.store.antigravity.is_empty() {
                vec![AccountSnapshot {
                    account_id: "unconfigured".into(),
                    account_label: "Not signed in".into(),
                    plan_name: None,
                    windows: Vec::new(),
                    fetched_at: None,
                    freshness: FreshnessState::NotConfigured {
                        hint: "Connect your Google account (read-only) to load Gemini 5h, Weekly, Argon & Claude quotas.".into(),
                    },
                }]
            } else {
                self.store
                    .antigravity
                    .iter()
                    .map(|a| AccountSnapshot {
                        account_id: a.id.clone(),
                        account_label: a.label.clone(),
                        plan_name: a.cached_plan.clone(),
                        windows: Vec::new(),
                        fetched_at: None,
                        freshness: FreshnessState::Unavailable {
                            reason: "Loading quota...".into(),
                        },
                    })
                    .collect()
            };
            return ProviderSnapshot {
                provider: ProviderId::Antigravity,
                accounts: accs,
                active_account_idx: 0,
                refreshing: self.refresh_in_flight,
            };
        }

        ProviderSnapshot {
            provider: id,
            accounts: vec![AccountSnapshot {
                account_id: "pending".into(),
                account_label: id.display_name().into(),
                plan_name: None,
                windows: Vec::new(),
                fetched_at: None,
                freshness: FreshnessState::Unavailable {
                    reason: "Checking local credentials...".into(),
                },
            }],
            active_account_idx: 0,
            refreshing: self.refresh_in_flight,
        }
    }

    /// Preserves live CLI/LS-discovered Antigravity snapshots when toggling other providers.
    fn rebuild_initial_snapshots(&mut self) {
        let mut next = Vec::new();
        for pref in &self.cfg.providers {
            if !pref.enabled {
                continue;
            }
            if let Some(prev) = self.snapshots.iter().find(|s| s.provider == pref.id) {
                let has_live_ag_data = prev.accounts.iter().any(|a| {
                    !a.windows.is_empty()
                        || !matches!(a.freshness, FreshnessState::NotConfigured { .. })
                });
                if pref.id != ProviderId::Antigravity
                    || !self.store.antigravity.is_empty()
                    || has_live_ag_data
                {
                    let mut cloned = prev.clone();
                    cloned.refreshing = self.refresh_in_flight;
                    next.push(cloned);
                    continue;
                }
            }
            next.push(self.placeholder_for_provider(pref.id));
        }
        self.snapshots = next;
    }

    unsafe fn refresh_monitor_geometry(&mut self, dpi_override: Option<u32>) {
        let monitors = enumerate_monitors();
        let target = self.cfg.monitor_target.trim().to_ascii_lowercase();
        let chosen = match target.as_str() {
            "cursor" => {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let h = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                monitors.iter().find(|m| m.hmon == h).copied()
            }
            idx_str if idx_str.chars().all(|c| c.is_ascii_digit()) && !idx_str.is_empty() => {
                idx_str.parse::<usize>().ok().and_then(|i| monitors.get(i).copied())
            }
            _ => monitors.iter().find(|m| m.is_primary).copied(),
        };
        let entry = chosen.or_else(|| monitors.first().copied());
        let hmon = if let Some(m) = entry {
            self.mon_left = m.rc_monitor.left;
            self.mon_top = m.rc_monitor.top;
            self.mon_w = m.rc_monitor.right - m.rc_monitor.left;
            self.mon_h = m.rc_monitor.bottom - m.rc_monitor.top;
            self.work_top = m.rc_work.top;
            m.hmon
        } else {
            let h = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(h, &mut mi).as_bool() {
                self.mon_left = mi.rcMonitor.left;
                self.mon_top = mi.rcMonitor.top;
                self.mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
                self.mon_h = mi.rcMonitor.bottom - mi.rcMonitor.top;
                self.work_top = mi.rcWork.top;
            }
            h
        };

        if let Some(d) = dpi_override.filter(|&d| d >= 96) {
            self.dpi = d;
        } else {
            let mut dx = 96u32;
            let mut dy = 96u32;
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 96 {
                self.dpi = dx;
            }
        }
        if target == "primary" || target.is_empty() {
            let mut work_rect = RECT::default();
            if SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work_rect as *mut _ as *mut _),
                Default::default(),
            )
            .is_ok()
                && work_rect.left >= self.mon_left
                && work_rect.right <= self.mon_left + self.mon_w
                && work_rect.top >= self.mon_top
                && work_rect.bottom <= self.mon_top + self.mon_h
            {
                self.work_top = work_rect.top;
            }
        }
        self.system_dark = system_is_dark();
        self.motion.reduce_motion = !query_animations_enabled();
        self.motion.snap_if_reduced();
    }

    unsafe fn register_configured_hotkey(&mut self) {
        if self.hotkey_registered {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_ID);
            self.hotkey_registered = false;
        }
        if let Some(spec) = self.cfg.global_hotkey.as_deref() {
            if let Some((mods, vk)) = parse_hotkey(spec) {
                if RegisterHotKey(Some(self.hwnd), HOTKEY_ID, mods, vk).is_ok() {
                    self.hotkey_registered = true;
                } else {
                    log_runtime(&format!("RegisterHotKey({spec}) unavailable (held by another app)"));
                }
            }
        }
    }

    unsafe fn assert_topmost(&self, show: bool) {
        if self.hidden_by_fullscreen || self.hidden_manually || self.splash.is_some() {
            return;
        }
        let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if show {
            flags |= SWP_SHOWWINDOW;
        }
        let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
    }

    unsafe fn send_balloon_alert(&self, title: &str, body: &str) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        let t_w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let t_len = t_w.len().min(nid.szInfoTitle.len());
        nid.szInfoTitle[..t_len].copy_from_slice(&t_w[..t_len]);

        let b_w: Vec<u16> = body.encode_utf16().chain(Some(0)).collect();
        let b_len = b_w.len().min(nid.szInfo.len());
        nid.szInfo[..b_len].copy_from_slice(&b_w[..b_len]);

        let _ = Shell_NotifyIconW(NIM_MODIFY, &mut nid);
    }

    unsafe fn maybe_send_alerts(&mut self, prev: &[ProviderSnapshot], next: &[ProviderSnapshot]) {
        if !self.cfg.alerts_enabled {
            return;
        }
        let now = Utc::now();
        let low_thresh = self.cfg.alert_low_threshold_pct as f64;
        let pace_mult = self.cfg.alert_pace_multiplier as f64;

        for snap in next {
            if !self.cfg.provider_pref(snap.provider).enabled {
                continue;
            }
            let Some(acc) = snap.active_account() else {
                continue;
            };
            let prev_acc = prev
                .iter()
                .find(|s| s.provider == snap.provider)
                .and_then(|s| s.active_account());

            for w in &acc.windows {
                let key = format!("{}:{}:{:?}", snap.provider.slug(), acc.account_id, w.kind);
                let left = w.remaining_percent();

                // Low quota transition.
                if left < low_thresh {
                    if self.fired_low_alerts.insert(key.clone()) {
                        let title = format!("Skive · {} low", snap.provider.display_name());
                        let body = format!("{} is down to {:.0}% remaining.", w.label, left);
                        self.send_balloon_alert(&title, &body);
                    }
                } else if left >= low_thresh + 5.0 {
                    self.fired_low_alerts.remove(&key);
                }

                // Pace overrun alert (session-paced windows).
                if let (Some(elapsed), Some(_)) = (w.elapsed_fraction(now), w.pace_exhaustion(now))
                {
                    if elapsed > 0.05 && (w.used_percent / 100.0) >= elapsed * pace_mult {
                        if self.fired_pace_alerts.insert(key.clone()) {
                            let title = format!("Skive · {} pace alert", snap.provider.display_name());
                            let body = format!(
                                "{} is burning faster than {:.1}x target pace ({:.0}% used).",
                                w.label, pace_mult, w.used_percent
                            );
                            self.send_balloon_alert(&title, &body);
                        }
                    }
                } else {
                    self.fired_pace_alerts.remove(&key);
                }

                // Refill/reset notification.
                if self.cfg.alert_on_reset {
                    if let Some(pa) = prev_acc {
                        if let Some(pw) = pa.windows.iter().find(|x| x.kind == w.kind) {
                            if pw.used_percent >= 15.0 && w.used_percent <= 1.0 {
                                let title = format!("Skive · {} refilled", snap.provider.display_name());
                                let body = format!("{} reset back to 100% available.", w.label);
                                self.send_balloon_alert(&title, &body);
                                self.fired_low_alerts.remove(&key);
                                self.fired_pace_alerts.remove(&key);
                            }
                        }
                    }
                }
            }
        }
    }

    unsafe fn arm_trim_timer(&mut self) {
        if !self.trim_timer_on {
            SetTimer(Some(self.hwnd), TIMER_TRIM, TRIM_DELAY_MS, None);
            self.trim_timer_on = true;
        }
    }

    unsafe fn cancel_trim_timer(&mut self) {
        if self.trim_timer_on {
            let _ = KillTimer(Some(self.hwnd), TIMER_TRIM);
            self.trim_timer_on = false;
        }
    }

    unsafe fn present_splash(&mut self, now_ms: u64) -> bool {
        let Some(sp) = self.splash.as_mut() else {
            return false;
        };
        let elapsed = now_ms.saturating_sub(sp.start_ms);
        if sp.skip_requested || elapsed >= sp.duration_ms {
            return false;
        }

        let total = (sp.duration_ms as f32).max(120.0);
        let t = (elapsed as f32 / total).clamp(0.0, 1.0);
        let eased = ease_out_expo_quint(t);
        let alpha = (0.28 + 0.72 * eased).clamp(0.0, 1.0);
        let scale = 0.94 + 0.06 * eased;
        let splash_in = SplashRenderInput {
            progress: (0.18 + 0.82 * eased).clamp(0.08, 1.0),
            alpha,
            scale,
            status: "AI Quota Meter",
            theme: self.cfg.theme,
            system_dark: self.system_dark,
        };
        let (w_px, h_px, pad_dip) = SkiveEngine::plan_splash(self.dpi);
        let ox = self.mon_left + (self.mon_w - w_px as i32) / 2;
        let oy = self.mon_top + (self.mon_h - h_px as i32) / 2;

        if let Ok((dst_bits, mem_dc)) = sp.surface.ensure(w_px, h_px) {
            let slice = std::slice::from_raw_parts_mut(dst_bits, (w_px as usize) * (h_px as usize) * 4);
            self.engine
                .render_splash_into_surface(slice, w_px, h_px, pad_dip, &splash_in, self.dpi);
            let dst_pt = POINT { x: ox, y: oy };
            let size = SIZE {
                cx: w_px as i32,
                cy: h_px as i32,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let screen_dc = GetDC(None);
            let _ = UpdateLayeredWindow(
                sp.hwnd,
                Some(screen_dc),
                Some(&dst_pt),
                Some(&size),
                Some(mem_dc),
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(None, screen_dc);
        }
        true
    }

    unsafe fn finish_splash(&mut self) {
        if let Some(sp) = self.splash.take() {
            let _ = DestroyWindow(sp.hwnd);
        }
        self.hidden_manually = false;
        self.hidden_by_fullscreen = false;
        self.page = ActivePage::Overview;
        // Start settled in compact collapsed mode so dwrite.dll never loads at idle startup.
        self.render_and_present();
        let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        self.assert_topmost(true);
        self.sync_anim_timer();
        trim_process_memory();
        log_runtime("Splash finished -> collapsed Skive notch active");
    }

    unsafe fn render_and_present(&mut self) {
        if self.splash.is_some() || self.hidden_by_fullscreen || self.hidden_manually {
            return;
        }
        let refreshing = self.snapshots.iter().any(|s| s.refreshing);
        let compact_idle = self.motion.expand_phase <= 0.0001
            && !self.motion.is_animating(refreshing)
            && !self.hover_intent.has_pending()
            && self.hover_action.is_none()
            && self.pressed_action.is_none();

        let now = Utc::now();
        let input = RenderInput {
            cfg: &self.cfg,
            snapshots: &self.snapshots,
            sparklines: &self.sparklines,
            page: self.page,
            expand_phase: self.motion.expand_phase,
            mode_thumb: self.motion.mode_thumb,
            spin_rad: self.motion.spin_rad,
            scroll_y: self.scroll_y,
            pinned: self.pinned,
            oauth_pending: self.oauth_pending,
            oauth_error: self.oauth_error.as_deref(),
            hover_action: self.hover_action.as_ref(),
            pressed_action: self.pressed_action.as_ref(),
            system_dark: self.system_dark,
            now,
            area: self.area(),
        };

        let plan = SkiveEngine::plan_frame(&input, self.dpi, compact_idle);
        self.scroll_y = self.scroll_y.clamp(0.0, plan.layout.max_scroll);

        let scale = (self.dpi as f32 / 96.0).max(1.0);
        let full_host_w_px = (plan.layout.host_w * scale).ceil().max(1.0) as i32;
        let (ox, oy) = compute_host_window_origin(
            &self.cfg,
            full_host_w_px,
            self.mon_left,
            self.mon_top,
            self.mon_w,
            self.work_top,
            self.dpi,
        );
        let win_ox = ox + plan.crop_x_px;
        self.origin_x = ox;
        self.origin_y = oy;
        self.win_origin_x = win_ox;
        self.crop_x_dip = plan.crop_x_dip;

        let prefer_dwrite = !compact_idle && self.motion.expand_phase > 0.01;
        let should_arm_trim =
            !prefer_dwrite && self.motion.expand_phase <= 0.0001 && self.engine.text.is_dwrite_loaded();

        match self.surface.ensure(plan.w_px, plan.h_px) {
            Ok((dst_bits, mem_dc)) => {
                let slice = std::slice::from_raw_parts_mut(
                    dst_bits,
                    (plan.w_px as usize) * (plan.h_px as usize) * 4,
                );
                self.engine
                    .render_into_surface(slice, &plan, &input, self.dpi, prefer_dwrite);

                let dst_pt = POINT { x: win_ox, y: oy };
                let size = SIZE {
                    cx: plan.w_px as i32,
                    cy: plan.h_px as i32,
                };
                let src_pt = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let screen_dc = GetDC(None);
                let res = UpdateLayeredWindow(
                    self.hwnd,
                    Some(screen_dc),
                    Some(&dst_pt),
                    Some(&size),
                    Some(mem_dc),
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let _ = ReleaseDC(None, screen_dc);
                if let Err(e) = res {
                    log_runtime(&format!(
                        "UpdateLayeredWindow({}x{} @ {win_ox},{oy}) failed: {e}",
                        plan.w_px, plan.h_px
                    ));
                } else if !self.logged_first_present {
                    self.logged_first_present = true;
                    log_runtime(&format!(
                        "First present OK: {}x{} at ({win_ox},{oy}) dpi={} compact_idle={compact_idle}",
                        plan.w_px, plan.h_px, self.dpi
                    ));
                }
            }
            Err(e) => {
                log_runtime(&format!("LayeredSurface ensure failed: {e}"));
            }
        }
        self.last_layout = Some(plan.layout);
        if prefer_dwrite {
            self.cancel_trim_timer();
        } else if should_arm_trim {
            self.arm_trim_timer();
        }
    }

    unsafe fn sync_anim_timer(&mut self) {
        let refreshing = self.snapshots.iter().any(|s| s.refreshing);
        let need = self.splash.is_some()
            || self.motion.is_animating(refreshing && self.motion.expand_phase > 0.01)
            || self.hover_intent.has_pending();
        if need && !self.anim_timer_on {
            SetTimer(Some(self.hwnd), TIMER_ANIM, 16, None);
            self.anim_timer_on = true;
        } else if !need && self.anim_timer_on {
            let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
            self.anim_timer_on = false;
        }
    }

    unsafe fn reset_refresh_timer(&self) {
        let ms = (self.cfg.refresh_minutes)
            .saturating_mul(60_000)
            .max(60_000);
        SetTimer(Some(self.hwnd), TIMER_REFRESH, ms, None);
    }

    fn trigger_background_refresh(&mut self) {
        if self.refresh_in_flight {
            return;
        }
        if !self.cfg.providers.iter().any(|p| p.enabled) {
            self.snapshots.clear();
            return;
        }
        self.refresh_in_flight = true;
        for s in &mut self.snapshots {
            s.refreshing = true;
        }

        let cfg_clone = self.cfg.clone();
        let mut mgr_clone = RefreshManager::default();
        std::mem::swap(&mut mgr_clone, &mut self.refresh_mgr);
        let hwnd_raw = self.hwnd.0 as isize;
        let q = Arc::clone(&self.bg_queue);

        std::thread::spawn(move || {
            let now = Utc::now();
            let snapshots = skive_core::providers::registry::refresh_all_enabled(
                &cfg_clone,
                &mut mgr_clone,
                now,
            );
            let store_snapshot = AccountsStore::load_default();
            let mut ledger = UsageLedger::load_default();
            let alerts = ledger.record_snapshots(&snapshots, &cfg_clone, now);
            let _ = ledger.save_default();
            for alert in &alerts {
                let _ = dispatch_webhook_if_configured(&cfg_clone, alert);
            }
            let sparklines: Vec<SparklineSummary> = ProviderId::ALL
                .iter()
                .filter_map(|&pid| ledger.sparkline(pid))
                .collect();
            let cache = build_status_cache(&snapshots, Some(&ledger), now);
            let _ = write_status_cache(&cache);
            if let Ok(mut guard) = q.lock() {
                guard.push_back(BgEvent::RefreshDone {
                    snapshots,
                    store_snapshot,
                    mgr_updated: mgr_clone,
                    sparklines,
                });
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_BG_EVENT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn start_oauth(&mut self) {
        if self.oauth_pending {
            return;
        }
        self.oauth_pending = true;
        self.oauth_error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        self.oauth_cancel = Some(Arc::clone(&cancel));
        let hwnd_raw = self.hwnd.0 as isize;
        let q = Arc::clone(&self.bg_queue);

        std::thread::spawn(move || {
            let res = skive_core::providers::antigravity::perform_oauth_login(cancel);
            if let Ok(mut guard) = q.lock() {
                guard.push_back(BgEvent::OAuthDone(res));
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_BG_EVENT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    unsafe fn dispatch_action(&mut self, act: HitAction) {
        let now_ms = self.now_ms();
        let mut cfg_dirty = false;
        match act {
            HitAction::CollapsedNotch => {
                let next = !self.motion.target_expanded;
                self.page = ActivePage::Overview;
                self.scroll_y = 0.0;
                self.motion.set_expanded(next, now_ms);
            }
            HitAction::ModeLeft => {
                self.cfg.number_mode = NumberMode::Left;
                self.motion.set_number_mode(NumberMode::Left, now_ms);
                cfg_dirty = true;
            }
            HitAction::ModeUsed => {
                self.cfg.number_mode = NumberMode::Used;
                self.motion.set_number_mode(NumberMode::Used, now_ms);
                cfg_dirty = true;
            }
            HitAction::Refresh => {
                self.trigger_background_refresh();
            }
            HitAction::OpenSettings => {
                self.page = ActivePage::Settings;
                self.scroll_y = 0.0;
                self.motion.set_expanded(true, now_ms);
            }
            HitAction::BackToOverview => {
                self.page = ActivePage::Overview;
                self.scroll_y = 0.0;
            }
            HitAction::TogglePin => {
                self.pinned = !self.pinned;
            }
            HitAction::QuitApp => {
                let _ = DestroyWindow(self.hwnd);
                return;
            }
            HitAction::SignInGoogle => {
                self.start_oauth();
            }
            HitAction::CancelSignIn => {
                if let Some(c) = &self.oauth_cancel {
                    c.store(true, Ordering::Relaxed);
                }
                self.oauth_pending = false;
            }
            HitAction::SelectAccount(provider, idx) => {
                if let Some(snap) = self.snapshots.iter_mut().find(|s| s.provider == provider) {
                    if idx < snap.accounts.len() {
                        snap.active_account_idx = idx;
                    }
                }
            }
            HitAction::RemoveAccount(idx) => {
                let mut removed_any = false;
                if idx < self.store.antigravity.len() {
                    self.store.antigravity.remove(idx);
                    let _ = self.store.save_default();
                    removed_any = true;
                }
                if let Some(ag) = self
                    .snapshots
                    .iter_mut()
                    .find(|s| s.provider == ProviderId::Antigravity)
                {
                    if idx < ag.accounts.len() && (removed_any || ag.accounts.len() > 1) {
                        ag.accounts.remove(idx);
                    }
                    if ag.active_account_idx >= ag.accounts.len() {
                        ag.active_account_idx = 0;
                    }
                }
                if removed_any && self.store.antigravity.is_empty() {
                    self.snapshots.retain(|s| s.provider != ProviderId::Antigravity);
                    self.rebuild_initial_snapshots();
                }
            }
            HitAction::ToggleProviderEnabled(id) => {
                let p = self.cfg.provider_pref_mut(id);
                p.enabled = !p.enabled;
                let now_enabled = p.enabled;
                cfg_dirty = true;
                if now_enabled {
                    self.rebuild_initial_snapshots();
                    self.trigger_background_refresh();
                } else {
                    self.snapshots.retain(|s| s.provider != id);
                }
            }
            HitAction::ToggleProviderInNotch(id) => {
                let p = self.cfg.provider_pref_mut(id);
                p.show_in_notch = !p.show_in_notch;
                cfg_dirty = true;
            }
            HitAction::TogglePinnedWindow(id, kind) => {
                let p = self.cfg.provider_pref_mut(id);
                if let Some(pos) = p.pinned_windows.iter().position(|k| *k == kind) {
                    if p.pinned_windows.len() > 1 {
                        p.pinned_windows.remove(pos);
                    }
                } else {
                    if p.pinned_windows.len() >= 3 {
                        p.pinned_windows.remove(0);
                    }
                    p.pinned_windows.push(kind);
                }
                cfg_dirty = true;
            }
            HitAction::SetPlacement(pl) => {
                self.cfg.placement = pl;
                cfg_dirty = true;
            }
            HitAction::SetTheme(tm) => {
                self.cfg.theme = tm;
                cfg_dirty = true;
            }
            HitAction::CycleRefreshMinutes => {
                self.cfg.refresh_minutes = match self.cfg.refresh_minutes {
                    1 => 5,
                    5 => 15,
                    15 => 30,
                    30 => 60,
                    _ => 1,
                };
                cfg_dirty = true;
                self.reset_refresh_timer();
            }
            HitAction::ToggleHoverExpand => {
                self.cfg.hover_to_expand = !self.cfg.hover_to_expand;
                cfg_dirty = true;
            }
            HitAction::ToggleHideFullscreen => {
                self.cfg.hide_in_fullscreen = !self.cfg.hide_in_fullscreen;
                cfg_dirty = true;
            }
            HitAction::ToggleLaunchLogin => {
                let next = !self.cfg.launch_at_login;
                if sync_launch_at_login(next).is_ok() {
                    self.cfg.launch_at_login = next;
                    cfg_dirty = true;
                }
            }
            HitAction::ToggleAlerts => {
                self.cfg.alerts_enabled = !self.cfg.alerts_enabled;
                cfg_dirty = true;
            }
            HitAction::ToggleSkipSplash => {
                self.cfg.skip_splash = !self.cfg.skip_splash;
                cfg_dirty = true;
            }
            HitAction::CycleMonitorTarget => {
                let mon_count = enumerate_monitors().len().max(1);
                let mut opts = vec!["primary".to_string(), "cursor".to_string()];
                for i in 0..mon_count {
                    opts.push(i.to_string());
                }
                let cur = self.cfg.monitor_target.trim().to_ascii_lowercase();
                let pos = opts.iter().position(|o| *o == cur).unwrap_or(0);
                self.cfg.monitor_target = opts[(pos + 1) % opts.len()].clone();
                self.refresh_monitor_geometry(None);
                cfg_dirty = true;
            }
            HitAction::CycleGlobalHotkey => {
                let cur = self.cfg.global_hotkey.as_deref();
                let pos = HOTKEY_PRESETS.iter().position(|p| *p == cur).unwrap_or(0);
                self.cfg.global_hotkey = HOTKEY_PRESETS[(pos + 1) % HOTKEY_PRESETS.len()].map(String::from);
                self.register_configured_hotkey();
                cfg_dirty = true;
            }
        }
        if cfg_dirty {
            let _ = self.cfg.save_default();
        }
        self.render_and_present();
        self.assert_topmost(false);
        self.sync_anim_timer();
    }

    /// Event-driven fullscreen check (0 idle timers/sec). Triggered on EVENT_SYSTEM_FOREGROUND.
    unsafe fn check_fullscreen(&mut self) {
        if self.splash.is_some() {
            return;
        }
        if !self.cfg.hide_in_fullscreen {
            if self.hidden_by_fullscreen {
                self.hidden_by_fullscreen = false;
                if !self.hidden_manually {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    self.render_and_present();
                    self.assert_topmost(true);
                }
            }
            return;
        }

        let is_fs = is_foreground_fullscreen_on_monitor(self.hwnd, self.mon_left, self.mon_top, self.mon_w, self.mon_h);
        if is_fs != self.hidden_by_fullscreen {
            self.hidden_by_fullscreen = is_fs;
            log_runtime(&format!("Fullscreen transition: is_fs={is_fs}"));
            if is_fs {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            } else if !self.hidden_manually {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.render_and_present();
                self.assert_topmost(true);
            }
        }
    }
}

unsafe fn is_foreground_fullscreen_on_monitor(
    self_hwnd: HWND,
    mon_left: i32,
    mon_top: i32,
    mon_w: i32,
    mon_h: i32,
) -> bool {
    let fg = GetForegroundWindow();
    if fg.is_invalid() || fg == self_hwnd {
        return false;
    }
    let mut cls = [0u16; 64];
    let len = GetClassNameW(fg, &mut cls);
    if len > 0 {
        let name = String::from_utf16_lossy(&cls[..len as usize]);
        if matches!(
            name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
    }
    let mut rc = RECT::default();
    if GetWindowRect(fg, &mut rc).is_err() {
        return false;
    }
    let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(fg_mon, &mut mi).as_bool() {
        return false;
    }
    let same_mon = mi.rcMonitor.left == mon_left
        && mi.rcMonitor.top == mon_top
        && (mi.rcMonitor.right - mi.rcMonitor.left) == mon_w
        && (mi.rcMonitor.bottom - mi.rcMonitor.top) == mon_h;
    if !same_mon {
        return false;
    }
    rc.left <= mi.rcMonitor.left
        && rc.top <= mi.rcMonitor.top
        && rc.right >= mi.rcMonitor.right
        && rc.bottom >= mi.rcMonitor.bottom
}

unsafe fn query_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    let _ = SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        Some(&mut enabled as *mut _ as *mut _),
        Default::default(),
    );
    enabled != 0
}

unsafe fn create_fallback_tray_icon() -> Option<HICON> {
    let mut pixels = [0u32; 16 * 16];
    // Crisp Skive stacked diagonal-bevel gauge bars matching `skive-mark.svg`.
    let bars: [(usize, usize, usize, u32); 4] = [
        (2, 5, 14, 0xFF22D3EE),
        (6, 8, 12, 0xFFF3F6FA),
        (9, 11, 10, 0xB8F3F6FA),
        (12, 14, 9, 0x66F3F6FA),
    ];
    for (y0, y1, xr_top, col) in bars {
        for y in y0..y1 {
            let xr = xr_top.saturating_sub((y - y0) / 2);
            for x in 3..xr.min(16) {
                pixels[y * 16 + x] = col;
            }
        }
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 16,
            biHeight: -16,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(None);
    let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let Ok(hcolor) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut ptr, None, 0) else {
        let _ = DeleteDC(dc);
        return None;
    };
    std::ptr::copy_nonoverlapping(pixels.as_ptr() as *const u8, ptr as *mut u8, 16 * 16 * 4);
    let hmask = CreateBitmap(16, 16, 1, 1, None);
    let info = ICONINFO {
        fIcon: TRUE,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hmask,
        hbmColor: hcolor,
    };
    let icon = CreateIconIndirect(&info).ok();
    let _ = DeleteObject(HGDIOBJ(hcolor.0));
    let _ = DeleteObject(HGDIOBJ(hmask.0));
    let _ = DeleteDC(dc);
    icon
}

unsafe fn show_tray_menu(state: &mut AppState) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let add = |id: u32, text: &str, checked: bool| {
        let w: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
        let flag = if checked { MF_CHECKED } else { MF_UNCHECKED };
        let _ = CheckMenuItem(menu, id, MF_BYCOMMAND.0 | flag.0);
    };

    let toggle_lbl = if state.hidden_manually {
        "Show Skive"
    } else if state.motion.target_expanded {
        "Collapse Notch"
    } else {
        "Expand Skive"
    };
    add(MENU_TOGGLE, toggle_lbl, false);
    add(MENU_REFRESH, "Refresh Now", false);
    add(MENU_SETTINGS, "Settings...", false);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    add(
        MENU_POS_NOTCH,
        "Position: Notch (Top Center)",
        state.cfg.placement == NotchPlacement::NotchTopCenter,
    );
    add(
        MENU_POS_BELOW,
        "Position: Below Bar",
        state.cfg.placement == NotchPlacement::BelowBarCenter,
    );
    add(
        MENU_POS_RIGHT,
        "Position: Top Right",
        state.cfg.placement == NotchPlacement::TopRight,
    );
    add(
        MENU_POS_LEFT,
        "Position: Top Left",
        state.cfg.placement == NotchPlacement::TopLeft,
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    add(MENU_QUIT, "Quit Skive", false);

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(state.hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
        pt.x,
        pt.y,
        None,
        state.hwnd,
        None,
    );
    let _ = DestroyMenu(menu);

    match cmd.0 as u32 {
        MENU_TOGGLE => {
            if state.splash.is_some() {
                state.finish_splash();
                return;
            }
            if state.hidden_manually {
                state.hidden_manually = false;
                let _ = ShowWindow(state.hwnd, SW_SHOWNOACTIVATE);
                state.render_and_present();
                state.assert_topmost(true);
            } else {
                let next = !state.motion.target_expanded;
                state.motion.set_expanded(next, state.now_ms());
                state.render_and_present();
                state.assert_topmost(true);
                state.sync_anim_timer();
            }
        }
        MENU_REFRESH => state.dispatch_action(HitAction::Refresh),
        MENU_SETTINGS => {
            if state.splash.is_some() {
                state.finish_splash();
            }
            state.hidden_manually = false;
            let _ = ShowWindow(state.hwnd, SW_SHOWNOACTIVATE);
            state.dispatch_action(HitAction::OpenSettings);
            state.assert_topmost(true);
        }
        MENU_POS_NOTCH => {
            state.dispatch_action(HitAction::SetPlacement(NotchPlacement::NotchTopCenter))
        }
        MENU_POS_BELOW => {
            state.dispatch_action(HitAction::SetPlacement(NotchPlacement::BelowBarCenter))
        }
        MENU_POS_RIGHT => state.dispatch_action(HitAction::SetPlacement(NotchPlacement::TopRight)),
        MENU_POS_LEFT => state.dispatch_action(HitAction::SetPlacement(NotchPlacement::TopLeft)),
        MENU_QUIT => {
            let _ = DestroyWindow(state.hwnd);
        }
        _ => {}
    }
}

fn hit_test_at(state: &AppState, lx: i32, ly: i32) -> Option<HitAction> {
    let scale = (state.dpi as f32 / 96.0).max(1.0);
    let dx = lx as f32 / scale + state.crop_x_dip;
    let dy = ly as f32 / scale;
    let layout = state.last_layout.as_ref()?;
    for h in layout.hits.iter().rev() {
        if h.rect.contains(dx, dy) {
            return Some(h.action.clone());
        }
    }
    None
}

unsafe extern "system" fn splash_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN | WM_RBUTTONUP => {
            if let Some(sp) = state.splash.as_mut() {
                sp.skip_requested = true;
            }
            state.finish_splash();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let scale = (state.dpi as f32 / 96.0).max(1.0);
            let dx = (sx - state.origin_x) as f32 / scale;
            let dy = (sy - state.origin_y) as f32 / scale;
            if let Some(layout) = &state.last_layout {
                let r = if layout.is_notch_attached {
                    RectF::new(
                        layout.current_rect.x - EAR_R * 0.5,
                        layout.current_rect.y,
                        layout.current_rect.w + EAR_R,
                        layout.current_rect.h,
                    )
                } else {
                    layout.current_rect
                };
                if r.contains(dx, dy) {
                    return LRESULT(HTCLIENT as isize);
                }
            }
            LRESULT(HTTRANSPARENT as isize)
        }
        WM_MOUSEMOVE => {
            if let Some((start_cursor_x, start_off_x)) = state.alt_drag {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() {
                    let scale = (state.dpi as f32 / 96.0).max(1.0);
                    let dx_dip = ((pt.x - start_cursor_x) as f32 / scale).round() as i32;
                    let mut next_x = (start_off_x + dx_dip).clamp(-800, 800);
                    if next_x.abs() <= 4 {
                        next_x = 0;
                    }
                    if next_x != state.cfg.offset_x {
                        state.cfg.offset_x = next_x;
                        state.render_and_present();
                    }
                }
                return LRESULT(0);
            }
            if !state.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                state.tracking_mouse = true;
            }
            let now_ms = state.now_ms();
            state
                .hover_intent
                .on_enter(now_ms, state.cfg.hover_to_expand && !state.motion.target_expanded);
            let lx = (lparam.0 & 0xFFFF) as i16 as i32;
            let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let next_hover = hit_test_at(state, lx, ly);
            let cursor_id = if next_hover.is_some() { IDC_HAND } else { IDC_ARROW };
            if let Ok(cur) = LoadCursorW(None, cursor_id) {
                SetCursor(Some(cur));
            }
            if next_hover != state.hover_action {
                state.hover_action = next_hover;
                state.render_and_present();
            }
            state.sync_anim_timer();
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse = false;
            let now_ms = state.now_ms();
            let keep_open =
                state.pinned || state.page == ActivePage::Settings || state.oauth_pending;
            state.hover_intent.on_leave(
                now_ms,
                state.cfg.hover_to_expand && state.motion.target_expanded,
                keep_open,
            );
            let mut changed = false;
            if state.hover_action.is_some() {
                state.hover_action = None;
                changed = true;
            }
            if state.pressed_action.is_some() {
                state.pressed_action = None;
                changed = true;
            }
            if changed {
                state.render_and_present();
            }
            state.sync_anim_timer();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if GetKeyState(VK_MENU.0 as i32) < 0 {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() {
                    state.alt_drag = Some((pt.x, state.cfg.offset_x));
                    SetCapture(hwnd);
                    return LRESULT(0);
                }
            }
            let lx = (lparam.0 & 0xFFFF) as i16 as i32;
            let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            state.pressed_action = hit_test_at(state, lx, ly);
            state.render_and_present();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state.alt_drag.take().is_some() {
                let _ = ReleaseCapture();
                let _ = state.cfg.save_default();
                state.render_and_present();
                return LRESULT(0);
            }
            let lx = (lparam.0 & 0xFFFF) as i16 as i32;
            let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let hit = hit_test_at(state, lx, ly);
            let matched = state.pressed_action.take().filter(|p| hit.as_ref() == Some(p));
            if let Some(act) = matched {
                state.dispatch_action(act);
            } else {
                state.render_and_present();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if state.alt_drag.take().is_some() {
                let _ = state.cfg.save_default();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            if let Some(layout) = &state.last_layout {
                if layout.max_scroll > 0.0 {
                    state.scroll_y =
                        (state.scroll_y - (delta / 120.0) * 36.0).clamp(0.0, layout.max_scroll);
                    state.render_and_present();
                }
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                if state.splash.is_some() {
                    state.finish_splash();
                }
                state.hidden_manually = false;
                let next = !state.motion.target_expanded;
                state.page = ActivePage::Overview;
                state.scroll_y = 0.0;
                state.motion.set_expanded(next, state.now_ms());
                state.render_and_present();
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                state.assert_topmost(true);
                state.sync_anim_timer();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 && state.motion.target_expanded {
                state.pinned = false;
                state.page = ActivePage::Overview;
                state.scroll_y = 0.0;
                state.motion.set_expanded(false, state.now_ms());
                state.render_and_present();
                state.sync_anim_timer();
            } else if vk == b'R' as u16 {
                state.dispatch_action(HitAction::Refresh);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_ANIM => {
                    let now_ms = state.now_ms();
                    if state.splash.is_some() {
                        if !state.present_splash(now_ms) {
                            state.finish_splash();
                        }
                        return LRESULT(0);
                    }
                    let mut redraw = false;
                    match state.hover_intent.poll(now_ms) {
                        HoverAction::Expand => {
                            state.motion.set_expanded(true, now_ms);
                            redraw = true;
                        }
                        HoverAction::Collapse => {
                            if !state.pinned
                                && state.page == ActivePage::Overview
                                && !state.oauth_pending
                            {
                                state.motion.set_expanded(false, now_ms);
                                redraw = true;
                            }
                        }
                        HoverAction::None => {}
                    }
                    let refreshing = state.snapshots.iter().any(|s| s.refreshing);
                    if state.motion.tick(now_ms, refreshing && state.motion.expand_phase > 0.01)
                        || redraw
                    {
                        state.render_and_present();
                    }
                    state.sync_anim_timer();
                }
                TIMER_REFRESH => state.trigger_background_refresh(),
                TIMER_TRIM => {
                    state.cancel_trim_timer();
                    if state.motion.expand_phase <= 0.0001 {
                        state.engine.trim_expanded();
                        trim_process_memory();
                        log_runtime("Post-collapse trim completed");
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_APP_REASSERT_ZORDER => {
            state.check_fullscreen();
            state.assert_topmost(false);
            LRESULT(0)
        }
        WM_APP_BG_EVENT => {
            let mut events = Vec::new();
            if let Ok(mut guard) = state.bg_queue.lock() {
                while let Some(ev) = guard.pop_front() {
                    events.push(ev);
                }
            }
            let mut refresh_finished = false;
            for ev in events {
                match ev {
                    BgEvent::RefreshDone {
                        snapshots,
                        store_snapshot,
                        mgr_updated,
                        sparklines,
                    } => {
                        state.refresh_in_flight = false;
                        state.store = store_snapshot;
                        state.refresh_mgr = mgr_updated;
                        state.sparklines = sparklines;

                        let prev_snaps = std::mem::take(&mut state.snapshots);
                        let prev_idx: HashMap<ProviderId, usize> = prev_snaps
                            .iter()
                            .map(|s| (s.provider, s.active_account_idx))
                            .collect();
                        let mut next = Vec::new();
                        for mut snap in snapshots {
                            if !state.cfg.provider_pref(snap.provider).enabled {
                                continue;
                            }
                            if let Some(&idx) = prev_idx.get(&snap.provider) {
                                if idx < snap.accounts.len() {
                                    snap.active_account_idx = idx;
                                }
                            }
                            next.push(snap);
                        }
                        state.maybe_send_alerts(&prev_snaps, &next);
                        state.snapshots = next;
                        refresh_finished = true;
                    }
                    BgEvent::OAuthDone(res) => {
                        state.oauth_pending = false;
                        state.oauth_cancel = None;
                        match res {
                            Ok(acc) => {
                                state.oauth_error = None;
                                state.store.upsert_antigravity(acc);
                                let _ = state.store.save_default();
                                state.rebuild_initial_snapshots();
                                state.trigger_background_refresh();
                            }
                            Err(e) => {
                                state.oauth_error = Some(e);
                            }
                        }
                    }
                }
            }
            state.render_and_present();
            state.sync_anim_timer();
            if refresh_finished && state.motion.expand_phase <= 0.0001 {
                trim_process_memory();
            }
            LRESULT(0)
        }
        WM_APP_WAKE_EXPAND => {
            log_runtime("Received WM_APP_WAKE_EXPAND from relaunch");
            if state.splash.is_some() {
                state.finish_splash();
            }
            state.refresh_monitor_geometry(None);
            state.hidden_manually = false;
            state.hidden_by_fullscreen = false;
            state.page = ActivePage::Overview;
            state.scroll_y = 0.0;
            state.motion.set_expanded(true, state.now_ms());
            state.render_and_present();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            state.assert_topmost(true);
            state.sync_anim_timer();
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_LBUTTONUP => {
                    if state.splash.is_some() {
                        state.finish_splash();
                        return LRESULT(0);
                    }
                    state.hidden_manually = false;
                    let next = !state.motion.target_expanded;
                    state.page = ActivePage::Overview;
                    state.scroll_y = 0.0;
                    state.motion.set_expanded(next, state.now_ms());
                    state.render_and_present();
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    state.assert_topmost(true);
                    state.sync_anim_timer();
                }
                WM_RBUTTONUP => show_tray_menu(state),
                _ => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            state.refresh_monitor_geometry(Some(new_dpi));
            state.render_and_present();
            state.assert_topmost(false);
            state.sync_anim_timer();
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            state.refresh_monitor_geometry(None);
            state.render_and_present();
            state.assert_topmost(false);
            state.sync_anim_timer();
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            log_runtime("WM_DESTROY received, shutting down Skive");
            MAIN_HWND_RAW.store(0, Ordering::SeqCst);
            if state.hotkey_registered {
                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                state.hotkey_registered = false;
            }
            if !state.fg_hook.is_invalid() {
                let _ = UnhookWinEvent(state.fg_hook);
                state.fg_hook = HWINEVENTHOOK::default();
            }
            if state.anim_timer_on {
                let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                state.anim_timer_on = false;
            }
            state.cancel_trim_timer();
            let _ = KillTimer(Some(hwnd), TIMER_REFRESH);
            if let Some(sp) = state.splash.take() {
                let _ = DestroyWindow(sp.hwnd);
            }
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &mut nid);
            if let Some(ico) = state.tray_icon.take() {
                let _ = DestroyIcon(ico);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_app(no_splash: bool) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mutex_name: Vec<u16> = "Local\\Skive_SingleInstance\0".encode_utf16().collect();
        let _mutex: HANDLE = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr()))
            .map_err(|e| format!("CreateMutexW: {e}"))?;

        let cls_name: Vec<u16> = "SkiveWindowClass\0".encode_utf16().collect();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing) = FindWindowW(PCWSTR(cls_name.as_ptr()), None) {
                if !existing.is_invalid() {
                    let _ = PostMessageW(Some(existing), WM_APP_WAKE_EXPAND, WPARAM(0), LPARAM(0));
                    log_runtime("Duplicate launch woke existing Skive instance");
                }
            }
            return Ok(());
        }

        log_runtime("Starting Skive session (zero-WARP SDF engine)");
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;

        let app_ico = LoadIconW(Some(hinst.into()), PCWSTR(1 as *const u16))
            .ok()
            .or_else(|| create_fallback_tray_icon())
            .or_else(|| LoadIconW(None, IDI_APPLICATION).ok());

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hIcon: app_ico.unwrap_or_default(),
            hIconSm: app_ico.unwrap_or_default(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err("RegisterClassExW failed".to_string());
        }

        let cfg = AppConfig::load_default();
        let skip_splash = no_splash || cfg.skip_splash;
        let title: Vec<u16> = "Skive\0".encode_utf16().collect();

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?;

        let splash = if skip_splash {
            None
        } else {
            let splash_cls: Vec<u16> = "SkiveSplashClass\0".encode_utf16().collect();
            let sp_wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(splash_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(splash_cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&sp_wc);
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(splash_cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .ok()
            .map(|sh| SplashState {
                hwnd: sh,
                surface: LayeredSurface::new(),
                start_ms: 0,
                duration_ms: 220,
                skip_requested: false,
            })
        };

        let (store, load_status) = AccountsStore::load_default_checked();
        let initial_oauth_error = match load_status {
            LoadStatus::DpapiMachineMismatch(msg) | LoadStatus::Error(msg) => {
                log_runtime(&format!("AccountsStore load warning: {msg}"));
                Some(msg)
            }
            LoadStatus::Ok | LoadStatus::NotFound => None,
        };
        let reduce = !query_animations_enabled();
        let motion = MotionState::new(false, cfg.number_mode, reduce);
        let engine = SkiveEngine::new();

        MAIN_HWND_RAW.store(hwnd.0 as isize, Ordering::SeqCst);
        let fg_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_foreground_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let mut boxed = Box::new(AppState {
            hwnd,
            fg_hook,
            splash,
            tray_icon: app_ico,
            start_instant: Instant::now(),
            cfg,
            store,
            refresh_mgr: RefreshManager::default(),
            snapshots: Vec::new(),
            sparklines: Vec::new(),
            fired_low_alerts: HashSet::new(),
            fired_pace_alerts: HashSet::new(),
            page: ActivePage::Overview,
            scroll_y: 0.0,
            pinned: false,
            system_dark: system_is_dark(),
            dpi: 96,
            mon_left: 0,
            mon_top: 0,
            mon_w: 1920,
            mon_h: 1080,
            work_top: 28,
            origin_x: 754,
            origin_y: 0,
            win_origin_x: 754,
            crop_x_dip: 0.0,
            last_layout: None,
            hover_intent: HoverIntent::default(),
            motion,
            hover_action: None,
            pressed_action: None,
            alt_drag: None,
            tracking_mouse: false,
            hidden_by_fullscreen: false,
            hidden_manually: false,
            logged_first_present: false,
            oauth_pending: false,
            oauth_error: initial_oauth_error,
            oauth_cancel: None,
            refresh_in_flight: false,
            anim_timer_on: false,
            trim_timer_on: false,
            hotkey_registered: false,
            bg_queue: Arc::new(Mutex::new(VecDeque::new())),
            engine,
            surface: LayeredSurface::new(),
        });

        boxed.refresh_monitor_geometry(None);
        boxed.rebuild_initial_snapshots();

        let raw_ptr = Box::into_raw(boxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
        let state = &mut *raw_ptr;
        if let Some(sp) = &state.splash {
            SetWindowLongPtrW(sp.hwnd, GWLP_USERDATA, raw_ptr as isize);
        }

        state.register_configured_hotkey();

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: state.tray_icon.unwrap_or_default(),
            ..Default::default()
        };
        let tip: Vec<u16> = "Skive — AI Quota Meter\0".encode_utf16().collect();
        let copy_len = tip.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        let _ = Shell_NotifyIconW(NIM_ADD, &mut nid);

        state.trigger_background_refresh();

        if let Some(sp) = state.splash.as_ref() {
            let sp_hwnd = sp.hwnd;
            let now_ms = state.now_ms();
            if let Some(sp_mut) = state.splash.as_mut() {
                sp_mut.start_ms = now_ms;
            }
            if state.present_splash(now_ms) {
                let _ = ShowWindow(sp_hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    sp_hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                state.finish_splash();
            }
        } else {
            state.finish_splash();
        }

        state.reset_refresh_timer();
        state.sync_anim_timer();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Box::from_raw(raw_ptr);
        Ok(())
    }
}
