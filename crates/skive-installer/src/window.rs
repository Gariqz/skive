#[cfg(target_os = "windows")]
mod win {
    use super::{
        action_for_key, advance_progress_step, is_busy_screen, is_in_drag_header,
        resolve_preferred_dir,
    };
    use crate::installer::{self, InstallReceipt, UninstallOptions};
    use crate::ui::{
        hit_test_layout, point_in_rounded_rect, D2dInstallerRenderer, InstallerAction,
        InstallerFrameLayout, InstallerScreen, InstallerViewState, LIVE_PAD, SHELL_H, SHELL_RADIUS,
        SHELL_W,
    };
    use skive_core::config::AppConfig;
    use skive_core::model::ProviderId;
    use skive_core::ui::theme::system_is_dark;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
        MonitorFromPoint, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
        MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{
        GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        MDT_EFFECTIVE_DPI,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
        GetMessageW, GetWindowLongPtrW, IsIconic, KillTimer, LoadCursorW, LoadIconW, PostMessageW,
        PostQuitMessage, RegisterClassExW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos,
        ShowWindow, SystemParametersInfoW, TranslateMessage, UpdateLayeredWindow, GWLP_USERDATA,
        HTCLIENT, HTTRANSPARENT, IDC_ARROW, IDC_HAND, IDI_APPLICATION, MSG, SIZE_RESTORED,
        SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_MINIMIZE,
        SW_SHOWNORMAL, ULW_ALPHA, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
        WM_DISPLAYCHANGE, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
        WM_NCHITTEST, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW,
        WS_EX_LAYERED, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    };

    const WM_MOUSELEAVE: u32 = 0x02A3;
    const WM_APP_BG_EVENT: u32 = WM_APP + 21;
    const TIMER_ANIM: usize = 1;
    const ANIM_INTERVAL_MS: u32 = 16;

    enum InstallerBgEvent {
        ProvidersScanned(Vec<ProviderId>),
        InstallProgress {
            step_index: usize,
            progress: f32,
            message: String,
        },
        InstallFinished(Result<InstallReceipt, String>),
        UninstallProgress {
            step_index: usize,
            progress: f32,
            message: String,
        },
        UninstallFinished(Result<(), String>),
    }

    enum PostAction {
        None,
        Destroy,
        Minimize,
        SetCapture,
        ReleaseCapture,
        MoveWindow(i32, i32),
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

    struct InstallerWindowState {
        hwnd: HWND,
        alive: Arc<AtomicBool>,
        started_in_uninstall: bool,
        dpi: u32,
        win_x: i32,
        win_y: i32,
        reduce_motion: bool,
        tracking_mouse: bool,
        anim_timer_on: bool,
        drag: Option<(i32, i32, i32, i32)>,
        last_tick: Instant,
        target_progress: f32,
        pending_install_done: Option<InstallReceipt>,
        pending_uninstall_done: bool,
        last_layout: Option<InstallerFrameLayout>,
        view: InstallerViewState,
        bg_queue: Arc<Mutex<VecDeque<InstallerBgEvent>>>,
        renderer: D2dInstallerRenderer,
        surface: LayeredSurface,
    }

    impl InstallerWindowState {
        fn needs_anim_timer(&self) -> bool {
            if !is_busy_screen(&self.view.screen) {
                return false;
            }
            let animating_progress = (self.target_progress - self.view.progress).abs() > 0.001;
            animating_progress
                || self.pending_install_done.is_some()
                || self.pending_uninstall_done
        }

        unsafe fn sync_anim_timer(&mut self) {
            let need = self.needs_anim_timer();
            if need && !self.anim_timer_on {
                self.last_tick = Instant::now();
                SetTimer(Some(self.hwnd), TIMER_ANIM, ANIM_INTERVAL_MS, None);
                self.anim_timer_on = true;
            } else if !need && self.anim_timer_on {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                self.anim_timer_on = false;
            }
        }

        unsafe fn render_and_present(&mut self) {
            if IsIconic(self.hwnd).as_bool() {
                return;
            }
            let (w_px, h_px, layout, pixels) =
                match self.renderer.render_to_bgra(&self.view, self.dpi) {
                    Ok(v) => v,
                    Err(_) => return,
                };
            self.last_layout = Some(layout);

            if let Ok((dst_bits, mem_dc)) = self.surface.ensure(w_px, h_px) {
                std::ptr::copy_nonoverlapping(
                    pixels.as_ptr(),
                    dst_bits,
                    pixels.len().min((w_px * h_px * 4) as usize),
                );
                let dst_pt = POINT {
                    x: self.win_x,
                    y: self.win_y,
                };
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
            }
        }

        fn push_and_notify(
            hwnd_raw: isize,
            alive: &Arc<AtomicBool>,
            queue: &Arc<Mutex<VecDeque<InstallerBgEvent>>>,
            event: InstallerBgEvent,
        ) {
            if !alive.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut guard) = queue.lock() {
                guard.push_back(event);
            }
            if alive.load(Ordering::Acquire) {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_BG_EVENT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }

        fn spawn_provider_scan(&self) {
            let hwnd_raw = self.hwnd.0 as isize;
            let alive = Arc::clone(&self.alive);
            let queue = Arc::clone(&self.bg_queue);
            std::thread::spawn(move || {
                let detected: Vec<ProviderId> =
                    skive_core::providers::registry::detect_all_providers(&AppConfig::default())
                        .into_iter()
                        .filter_map(|(id, found)| found.then_some(id))
                        .collect();
                Self::push_and_notify(
                    hwnd_raw,
                    &alive,
                    &queue,
                    InstallerBgEvent::ProvidersScanned(detected),
                );
            });
        }

        unsafe fn start_install(&mut self) {
            if is_busy_screen(&self.view.screen) {
                return;
            }
            self.view.screen = InstallerScreen::Installing;
            self.view.step_index = 0;
            self.view.progress = 0.0;
            self.target_progress = 0.06;
            self.view.status_message = "Preparing installation".to_string();
            self.view.hover = None;
            self.view.pressed = None;
            self.view.receipt = None;
            self.pending_install_done = None;
            self.pending_uninstall_done = false;

            let opts = self.view.options.clone();
            let hwnd_raw = self.hwnd.0 as isize;
            let alive = Arc::clone(&self.alive);
            let queue = Arc::clone(&self.bg_queue);

            std::thread::spawn(move || {
                let result = installer::run_install(&opts, |step_index, progress, message| {
                    Self::push_and_notify(
                        hwnd_raw,
                        &alive,
                        &queue,
                        InstallerBgEvent::InstallProgress {
                            step_index,
                            progress,
                            message: message.to_string(),
                        },
                    );
                });
                Self::push_and_notify(
                    hwnd_raw,
                    &alive,
                    &queue,
                    InstallerBgEvent::InstallFinished(result),
                );
            });

            self.sync_anim_timer();
        }

        unsafe fn start_uninstall(&mut self) {
            if is_busy_screen(&self.view.screen) {
                return;
            }
            self.view.screen = InstallerScreen::Uninstalling;
            self.view.step_index = 0;
            self.view.progress = 0.0;
            self.target_progress = 0.06;
            self.view.status_message = "Stopping running Skive processes".to_string();
            self.view.hover = None;
            self.view.pressed = None;
            self.pending_install_done = None;
            self.pending_uninstall_done = false;

            let opts = UninstallOptions {
                install_dir: self.view.options.install_dir.clone(),
                remove_shortcuts: true,
                remove_path: true,
                remove_registry: true,
                remove_user_data: self.view.options.remove_user_data_on_uninstall,
            };
            let hwnd_raw = self.hwnd.0 as isize;
            let alive = Arc::clone(&self.alive);
            let queue = Arc::clone(&self.bg_queue);

            std::thread::spawn(move || {
                let result = installer::run_uninstall(&opts, |step_index, progress, message| {
                    Self::push_and_notify(
                        hwnd_raw,
                        &alive,
                        &queue,
                        InstallerBgEvent::UninstallProgress {
                            step_index,
                            progress,
                            message: message.to_string(),
                        },
                    );
                });
                Self::push_and_notify(
                    hwnd_raw,
                    &alive,
                    &queue,
                    InstallerBgEvent::UninstallFinished(result),
                );
            });

            self.sync_anim_timer();
        }

        unsafe fn dispatch_action(&mut self, action: InstallerAction) -> PostAction {
            match action {
                InstallerAction::Minimize => return PostAction::Minimize,
                InstallerAction::Close => {
                    if !is_busy_screen(&self.view.screen) {
                        return PostAction::Destroy;
                    }
                }
                InstallerAction::ToggleShortcut => {
                    self.view.options.create_shortcut = !self.view.options.create_shortcut;
                }
                InstallerAction::ToggleAutostart => {
                    self.view.options.launch_at_login = !self.view.options.launch_at_login;
                }
                InstallerAction::TogglePath => {
                    self.view.options.add_to_path = !self.view.options.add_to_path;
                }
                InstallerAction::ToggleLaunchAfter => {
                    self.view.options.launch_after = !self.view.options.launch_after;
                }
                InstallerAction::Install => {
                    self.start_install();
                }
                InstallerAction::GoUninstall => {
                    self.view.hover = None;
                    self.view.pressed = None;
                    self.view.screen = InstallerScreen::UninstallConfirm;
                }
                InstallerAction::LaunchSkive => {
                    let dir = self
                        .view
                        .receipt
                        .as_ref()
                        .map(|r| r.install_dir.clone())
                        .unwrap_or_else(|| self.view.options.install_dir.clone());
                    match installer::launch_skive_binary(&dir) {
                        Ok(()) => return PostAction::Destroy,
                        Err(message) => {
                            self.view.hover = None;
                            self.view.pressed = None;
                            self.view.screen = InstallerScreen::Error {
                                from_uninstall: false,
                                message,
                            };
                        }
                    }
                }
                InstallerAction::Done => {
                    if !is_busy_screen(&self.view.screen) {
                        return PostAction::Destroy;
                    }
                }
                InstallerAction::ToggleRemoveUserData => {
                    self.view.options.remove_user_data_on_uninstall =
                        !self.view.options.remove_user_data_on_uninstall;
                }
                InstallerAction::ConfirmUninstall => {
                    self.start_uninstall();
                }
                InstallerAction::CancelUninstall => {
                    if self.started_in_uninstall {
                        return PostAction::Destroy;
                    }
                    self.view.hover = None;
                    self.view.pressed = None;
                    self.view.screen = InstallerScreen::Welcome;
                }
                InstallerAction::BackFromError => {
                    if let InstallerScreen::Error { from_uninstall, .. } = self.view.screen {
                        self.view.hover = None;
                        self.view.pressed = None;
                        self.view.screen = if from_uninstall {
                            InstallerScreen::UninstallConfirm
                        } else {
                            InstallerScreen::Welcome
                        };
                    }
                }
            }
            self.render_and_present();
            self.sync_anim_timer();
            PostAction::None
        }

        unsafe fn process_bg_events(&mut self) {
            let mut events = Vec::new();
            if let Ok(mut guard) = self.bg_queue.lock() {
                while let Some(ev) = guard.pop_front() {
                    events.push(ev);
                }
            }
            if events.is_empty() {
                return;
            }
            for ev in events {
                match ev {
                    InstallerBgEvent::ProvidersScanned(detected) => {
                        self.view.scanning = false;
                        self.view.detected_providers = detected;
                    }
                    InstallerBgEvent::InstallProgress {
                        step_index,
                        progress,
                        message,
                    } => {
                        if matches!(self.view.screen, InstallerScreen::Installing) {
                            self.view.step_index = step_index;
                            self.target_progress = progress.clamp(0.0, 1.0).max(self.target_progress);
                            self.view.status_message = message;
                            if self.reduce_motion {
                                self.view.progress = self.target_progress;
                            }
                        }
                    }
                    InstallerBgEvent::InstallFinished(res) => {
                        if matches!(self.view.screen, InstallerScreen::Installing) {
                            match res {
                                Ok(receipt) => {
                                    self.target_progress = 1.0;
                                    self.view.step_index = 3;
                                    self.view.status_message = "Installation complete".to_string();
                                    if self.reduce_motion || self.view.progress >= 0.995 {
                                        self.view.progress = 1.0;
                                        self.view.receipt = Some(receipt);
                                        self.view.screen = InstallerScreen::Complete;
                                        self.pending_install_done = None;
                                    } else {
                                        self.pending_install_done = Some(receipt);
                                    }
                                }
                                Err(message) => {
                                    self.pending_install_done = None;
                                    self.view.hover = None;
                                    self.view.pressed = None;
                                    self.view.screen = InstallerScreen::Error {
                                        from_uninstall: false,
                                        message,
                                    };
                                }
                            }
                        }
                    }
                    InstallerBgEvent::UninstallProgress {
                        step_index,
                        progress,
                        message,
                    } => {
                        if matches!(self.view.screen, InstallerScreen::Uninstalling) {
                            self.view.step_index = step_index;
                            self.target_progress = progress.clamp(0.0, 1.0).max(self.target_progress);
                            self.view.status_message = message;
                            if self.reduce_motion {
                                self.view.progress = self.target_progress;
                            }
                        }
                    }
                    InstallerBgEvent::UninstallFinished(res) => {
                        if matches!(self.view.screen, InstallerScreen::Uninstalling) {
                            match res {
                                Ok(()) => {
                                    self.target_progress = 1.0;
                                    self.view.step_index = 3;
                                    self.view.status_message =
                                        "Skive has been uninstalled".to_string();
                                    if self.reduce_motion || self.view.progress >= 0.995 {
                                        self.view.progress = 1.0;
                                        self.view.screen = InstallerScreen::UninstallComplete;
                                        self.pending_uninstall_done = false;
                                    } else {
                                        self.pending_uninstall_done = true;
                                    }
                                }
                                Err(message) => {
                                    self.pending_uninstall_done = false;
                                    self.view.hover = None;
                                    self.view.pressed = None;
                                    self.view.screen = InstallerScreen::Error {
                                        from_uninstall: true,
                                        message,
                                    };
                                }
                            }
                        }
                    }
                }
            }
            self.render_and_present();
            self.sync_anim_timer();
        }

        unsafe fn tick_animation(&mut self) {
            let dt = self.last_tick.elapsed().as_secs_f32();
            self.last_tick = Instant::now();
            self.view.progress = advance_progress_step(
                self.view.progress,
                self.target_progress,
                dt,
                self.reduce_motion,
            );
            if self.view.progress >= 0.995 {
                if let Some(receipt) = self.pending_install_done.take() {
                    self.view.progress = 1.0;
                    self.view.receipt = Some(receipt);
                    self.view.screen = InstallerScreen::Complete;
                } else if self.pending_uninstall_done {
                    self.pending_uninstall_done = false;
                    self.view.progress = 1.0;
                    self.view.screen = InstallerScreen::UninstallComplete;
                }
            }
            self.render_and_present();
            self.sync_anim_timer();
        }

        fn hit_filtered(&self, dx: f32, dy: f32) -> Option<InstallerAction> {
            let layout = self.last_layout.as_ref()?;
            let hit = hit_test_layout(layout, dx, dy)?;
            if is_busy_screen(&self.view.screen) && hit == InstallerAction::Close {
                return None;
            }
            Some(hit)
        }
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

    unsafe fn monitor_work_area_and_dpi() -> (RECT, u32) {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        };
        let mut dx = 96u32;
        let mut dy = 96u32;
        let dpi = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 96
        {
            dx
        } else {
            96
        };
        (work, dpi)
    }

    unsafe fn apply_cursor(hover: Option<InstallerAction>) {
        let cursor_id = if hover.is_some() { IDC_HAND } else { IDC_ARROW };
        if let Ok(cur) = LoadCursorW(None, cursor_id) {
            SetCursor(Some(cur));
        }
    }

    unsafe fn execute_post_action(hwnd: HWND, action: PostAction) {
        match action {
            PostAction::None => {}
            PostAction::Destroy => {
                let _ = DestroyWindow(hwnd);
            }
            PostAction::Minimize => {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            PostAction::SetCapture => {
                SetCapture(hwnd);
            }
            PostAction::ReleaseCapture => {
                let _ = ReleaseCapture();
            }
            PostAction::MoveWindow(nx, ny) => {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<InstallerWindowState>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let cell = &*ptr;

        match msg {
            WM_NCHITTEST => {
                let Ok(state) = cell.try_borrow() else {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                };
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let scale = state.dpi as f32 / 96.0;
                let dx = (sx - state.win_x) as f32 / scale;
                let dy = (sy - state.win_y) as f32 / scale;
                if let Some(layout) = &state.last_layout {
                    if point_in_rounded_rect(layout.shell_rect, SHELL_RADIUS, dx, dy) {
                        return LRESULT(HTCLIENT as isize);
                    }
                }
                LRESULT(HTTRANSPARENT as isize)
            }
            WM_SETCURSOR => {
                let hit_code = (lparam.0 & 0xFFFF) as u32;
                if hit_code == HTCLIENT {
                    if let Ok(state) = cell.try_borrow() {
                        apply_cursor(state.view.hover);
                        return LRESULT(1);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_MOUSEMOVE => {
                let mut post = PostAction::None;
                let mut hover_for_cursor = None;
                {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if let Some((cx0, cy0, wx0, wy0)) = state.drag {
                        let mut pt = POINT::default();
                        if GetCursorPos(&mut pt).is_ok() {
                            let nx = wx0 + (pt.x - cx0);
                            let ny = wy0 + (pt.y - cy0);
                            if nx != state.win_x || ny != state.win_y {
                                state.win_x = nx;
                                state.win_y = ny;
                                post = PostAction::MoveWindow(nx, ny);
                            }
                        }
                    } else {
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
                        let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                        let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                        let scale = state.dpi as f32 / 96.0;
                        let dx = lx as f32 / scale;
                        let dy = ly as f32 / scale;
                        let next_hover = state.hit_filtered(dx, dy);
                        hover_for_cursor = next_hover;
                        if next_hover != state.view.hover {
                            state.view.hover = next_hover;
                            state.render_and_present();
                        }
                    }
                }
                apply_cursor(hover_for_cursor);
                execute_post_action(hwnd, post);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    state.tracking_mouse = false;
                    if state.drag.is_none() {
                        let mut changed = false;
                        if state.view.hover.is_some() {
                            state.view.hover = None;
                            changed = true;
                        }
                        if changed {
                            state.render_and_present();
                        }
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let mut post = PostAction::None;
                {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let scale = state.dpi as f32 / 96.0;
                    let dx = lx as f32 / scale;
                    let dy = ly as f32 / scale;

                    if let Some(hit) = state.hit_filtered(dx, dy) {
                        state.view.pressed = Some(hit);
                        state.render_and_present();
                        post = PostAction::SetCapture;
                    } else if let Some(layout) = &state.last_layout {
                        if is_in_drag_header(layout.shell_rect, dx, dy) {
                            let mut pt = POINT::default();
                            if GetCursorPos(&mut pt).is_ok() {
                                state.drag = Some((pt.x, pt.y, state.win_x, state.win_y));
                                post = PostAction::SetCapture;
                            }
                        }
                    }
                }
                execute_post_action(hwnd, post);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let mut post = PostAction::None;
                let mut need_release = false;
                {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if state.drag.take().is_some() {
                        need_release = true;
                    } else if let Some(pressed) = state.view.pressed.take() {
                        need_release = true;
                        let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                        let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                        let scale = state.dpi as f32 / 96.0;
                        let dx = lx as f32 / scale;
                        let dy = ly as f32 / scale;
                        let hit = state.hit_filtered(dx, dy);
                        if hit == Some(pressed) {
                            post = state.dispatch_action(pressed);
                        } else {
                            state.render_and_present();
                        }
                    }
                }
                if need_release {
                    execute_post_action(hwnd, PostAction::ReleaseCapture);
                }
                execute_post_action(hwnd, post);
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    state.drag = None;
                    if state.view.pressed.take().is_some() {
                        state.render_and_present();
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let mut post = PostAction::None;
                {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    let vk = wparam.0 as u16;
                    if let Some(act) = action_for_key(
                        vk,
                        &state.view.screen,
                        state.view.options.launch_after,
                        state.started_in_uninstall,
                    ) {
                        post = state.dispatch_action(act);
                    }
                }
                execute_post_action(hwnd, post);
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_ANIM {
                    if let Ok(mut state) = cell.try_borrow_mut() {
                        state.tick_animation();
                    }
                }
                LRESULT(0)
            }
            WM_APP_BG_EVENT => {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    state.process_bg_events();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
                    let suggested = &*(lparam.0 as *const RECT);
                    state.dpi = new_dpi;
                    state.win_x = suggested.left;
                    state.win_y = suggested.top;
                    if state.drag.is_some() {
                        let mut pt = POINT::default();
                        if GetCursorPos(&mut pt).is_ok() {
                            state.drag = Some((pt.x, pt.y, state.win_x, state.win_y));
                        }
                    }
                    state.render_and_present();
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    state.view.system_dark = system_is_dark();
                    state.reduce_motion = !query_animations_enabled();
                    state.render_and_present();
                }
                LRESULT(0)
            }
            WM_SIZE => {
                if wparam.0 as u32 == SIZE_RESTORED {
                    if let Ok(mut state) = cell.try_borrow_mut() {
                        state.render_and_present();
                    }
                }
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) != 0 {
                    if let Ok(mut state) = cell.try_borrow_mut() {
                        state.render_and_present();
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let allow_close = cell
                    .try_borrow()
                    .map(|s| !is_busy_screen(&s.view.screen))
                    .unwrap_or(true);
                if allow_close {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                if let Ok(mut state) = cell.try_borrow_mut() {
                    state.alive.store(false, Ordering::Release);
                    if state.anim_timer_on {
                        let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                        state.anim_timer_on = false;
                    }
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn run_installer_gui(
        start_uninstall: bool,
        dir_override: Option<PathBuf>,
    ) -> Result<(), String> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
            let cls_name: Vec<u16> = "SkiveInstallerClass\0".encode_utf16().collect();
            let title: Vec<u16> = "Skive Setup\0".encode_utf16().collect();

            // `assets/brand/skive.rc` declares `1 ICON "skive.ico"`.
            let app_ico = LoadIconW(Some(hinst.into()), PCWSTR(1usize as *const u16))
                .ok()
                .or_else(|| LoadIconW(None, IDI_APPLICATION).ok());
            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                hIcon: app_ico.unwrap_or_default(),
                hIconSm: app_ico.unwrap_or_default(),
                hCursor: arrow,
                lpszClassName: PCWSTR(cls_name.as_ptr()),
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                return Err("RegisterClassExW failed".to_string());
            }

            let (work, dpi) = monitor_work_area_and_dpi();
            let scale = dpi as f32 / 96.0;
            let host_w_px = ((SHELL_W + LIVE_PAD * 2.0) * scale).ceil() as i32;
            let host_h_px = ((SHELL_H + LIVE_PAD * 2.0) * scale).ceil() as i32;
            let win_x = work.left + ((work.right - work.left) - host_w_px) / 2;
            let win_y = work.top + ((work.bottom - work.top) - host_h_px) / 2;

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED,
                PCWSTR(cls_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
                win_x,
                win_y,
                host_w_px,
                host_h_px,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .map_err(|e| format!("CreateWindowExW: {e}"))?;

            let current_exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(PathBuf::from));
            let preferred_dir = resolve_preferred_dir(
                start_uninstall,
                dir_override.as_deref(),
                current_exe_dir.as_deref(),
            );
            let existing = installer::detect_existing_install(preferred_dir.as_deref());

            let mut options = installer::InstallOptions::default();
            if let Some(dir) = preferred_dir {
                options.install_dir = dir;
            } else if let Some(ex) = &existing {
                options.install_dir = ex.install_dir.clone();
            }

            let renderer = D2dInstallerRenderer::new()?;
            let view = InstallerViewState::new(start_uninstall, options, existing, system_is_dark());
            let alive = Arc::new(AtomicBool::new(true));

            let boxed = Box::new(RefCell::new(InstallerWindowState {
                hwnd,
                alive,
                started_in_uninstall: start_uninstall,
                dpi,
                win_x,
                win_y,
                reduce_motion: !query_animations_enabled(),
                tracking_mouse: false,
                anim_timer_on: false,
                drag: None,
                last_tick: Instant::now(),
                target_progress: 0.0,
                pending_install_done: None,
                pending_uninstall_done: false,
                last_layout: None,
                view,
                bg_queue: Arc::new(Mutex::new(VecDeque::new())),
                renderer,
                surface: LayeredSurface::new(),
            }));

            let raw_ptr = Box::into_raw(boxed);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);

            {
                let cell = &*raw_ptr;
                let mut state = cell.borrow_mut();
                state.render_and_present();
                if !start_uninstall {
                    state.spawn_provider_scan();
                }
            }

            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = Box::from_raw(raw_ptr);
            Ok(())
        }
    }
}

#[cfg(target_os = "windows")]
use crate::ui::{InstallerAction, InstallerScreen, HEADER_H};
#[cfg(target_os = "windows")]
use skive_core::ui::layout::RectF;
#[cfg(target_os = "windows")]
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
pub use win::run_installer_gui;

#[cfg(target_os = "windows")]
const VK_RETURN_CODE: u16 = 0x0D;
#[cfg(target_os = "windows")]
const VK_ESCAPE_CODE: u16 = 0x1B;

#[cfg(target_os = "windows")]
pub(crate) fn is_busy_screen(screen: &InstallerScreen) -> bool {
    matches!(
        screen,
        InstallerScreen::Installing | InstallerScreen::Uninstalling
    )
}

#[cfg(target_os = "windows")]
pub(crate) fn is_in_drag_header(shell_rect: RectF, dx: f32, dy: f32) -> bool {
    dx >= shell_rect.x
        && dx <= shell_rect.right()
        && dy >= shell_rect.y
        && dy < shell_rect.y + HEADER_H
}

#[cfg(target_os = "windows")]
pub(crate) fn advance_progress_step(
    current: f32,
    target: f32,
    dt_secs: f32,
    reduce_motion: bool,
) -> f32 {
    let target = target.clamp(0.0, 1.0);
    let current = current.clamp(0.0, 1.0);
    if reduce_motion || (target - current).abs() <= 0.004 {
        return target;
    }
    let dt = dt_secs.clamp(0.001, 0.05);
    let blend = 1.0 - (-dt * 14.0).exp();
    let next = current + (target - current) * blend;
    if (target - next).abs() <= 0.004 {
        target
    } else {
        next
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn action_for_key(
    vk: u16,
    screen: &InstallerScreen,
    launch_after: bool,
    started_in_uninstall: bool,
) -> Option<InstallerAction> {
    match vk {
        VK_RETURN_CODE => match screen {
            InstallerScreen::Welcome => Some(InstallerAction::Install),
            InstallerScreen::Complete => Some(if launch_after {
                InstallerAction::LaunchSkive
            } else {
                InstallerAction::Done
            }),
            InstallerScreen::UninstallConfirm => Some(InstallerAction::ConfirmUninstall),
            InstallerScreen::UninstallComplete | InstallerScreen::Error { .. } => {
                Some(InstallerAction::Done)
            }
            InstallerScreen::Installing | InstallerScreen::Uninstalling => None,
        },
        VK_ESCAPE_CODE => match screen {
            InstallerScreen::Welcome
            | InstallerScreen::Complete
            | InstallerScreen::UninstallComplete
            | InstallerScreen::Error { .. } => Some(InstallerAction::Done),
            InstallerScreen::UninstallConfirm => Some(if started_in_uninstall {
                InstallerAction::Done
            } else {
                InstallerAction::CancelUninstall
            }),
            InstallerScreen::Installing | InstallerScreen::Uninstalling => None,
        },
        _ => None,
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn resolve_preferred_dir(
    start_uninstall: bool,
    dir_override: Option<&Path>,
    current_exe_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(dir) = dir_override {
        return Some(dir.to_path_buf());
    }
    if start_uninstall {
        if let Some(dir) = current_exe_dir {
            if dir.join("skive.exe").is_file() || dir.join("skive-cli.exe").is_file() {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::ui::{LIVE_PAD, SHELL_H, SHELL_W};
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};

    #[test]
    fn key_codes_match_win32_virtual_keys() {
        assert_eq!(VK_RETURN_CODE, VK_RETURN.0);
        assert_eq!(VK_ESCAPE_CODE, VK_ESCAPE.0);
    }

    #[test]
    fn keyboard_navigation_respects_busy_and_screen_state() {
        assert_eq!(
            action_for_key(VK_RETURN_CODE, &InstallerScreen::Welcome, true, false),
            Some(InstallerAction::Install)
        );
        assert_eq!(
            action_for_key(VK_ESCAPE_CODE, &InstallerScreen::Welcome, true, false),
            Some(InstallerAction::Done)
        );
        assert_eq!(
            action_for_key(VK_RETURN_CODE, &InstallerScreen::Installing, true, false),
            None
        );
        assert_eq!(
            action_for_key(VK_ESCAPE_CODE, &InstallerScreen::Installing, true, false),
            None
        );
        assert_eq!(
            action_for_key(VK_ESCAPE_CODE, &InstallerScreen::Uninstalling, true, true),
            None
        );
        assert_eq!(
            action_for_key(VK_RETURN_CODE, &InstallerScreen::Complete, true, false),
            Some(InstallerAction::LaunchSkive)
        );
        assert_eq!(
            action_for_key(VK_RETURN_CODE, &InstallerScreen::Complete, false, false),
            Some(InstallerAction::Done)
        );
        assert_eq!(
            action_for_key(
                VK_ESCAPE_CODE,
                &InstallerScreen::UninstallConfirm,
                true,
                false
            ),
            Some(InstallerAction::CancelUninstall)
        );
        assert_eq!(
            action_for_key(
                VK_ESCAPE_CODE,
                &InstallerScreen::UninstallConfirm,
                true,
                true
            ),
            Some(InstallerAction::Done)
        );
    }

    #[test]
    fn drag_header_covers_only_top_52_dips_of_shell() {
        let shell = RectF::new(LIVE_PAD, LIVE_PAD, SHELL_W, SHELL_H);
        assert!(is_in_drag_header(shell, LIVE_PAD + 80.0, LIVE_PAD + 20.0));
        assert!(!is_in_drag_header(shell, LIVE_PAD + 80.0, LIVE_PAD + HEADER_H));
        assert!(!is_in_drag_header(shell, 4.0, LIVE_PAD + 20.0));
    }

    #[test]
    fn progress_smoothing_advances_monotonically_and_snaps_when_reduced() {
        let mut p = 0.0;
        for _ in 0..40 {
            let next = advance_progress_step(p, 0.75, 0.016, false);
            assert!(next >= p && next <= 0.75);
            p = next;
        }
        assert!((p - 0.75).abs() < 0.01);
        assert_eq!(advance_progress_step(0.12, 0.88, 0.016, true), 0.88);
    }
}
