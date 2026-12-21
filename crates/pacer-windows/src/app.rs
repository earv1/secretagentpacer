use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use chrono::{Local, Utc};
use pacer_core::presenter::{
    AppController, ControllerInit, ControllerOutcome, HostEffect, PlatformKind, RefreshPlan,
    UiAction, UiSnapshot,
};
use pacer_ui::ThemeMode;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetWindowLongPtrW, SetTimer, TranslateMessage, CREATESTRUCTW, GWLP_USERDATA, MSG,
    SW_SHOWNORMAL, WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_NCCREATE, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW,
};

use crate::autostart;
use crate::clipboard;
use crate::flyout::{FlyoutWindow, WM_FLYOUT_ACTION};
use crate::paths::WindowsPaths;
use crate::theme;
use crate::tray::{self, TrayIcon, WM_TRAY_ICON};

const WM_APP_EVENT: u32 = WM_APP + 2;
const TIMER_REFRESH: usize = 1;
const TIMER_CONFIG_WATCH: usize = 2;
const TIMER_BANNER_CLEAR: usize = 3;

enum AppCommand {
    Action(UiAction),
    RefreshAll { force: bool },
    ReloadConfig,
    SetLoginItemResult { enabled: bool, error: Option<String> },
    ClearBanner,
    Shutdown,
}

enum AppEvent {
    Snapshot {
        snapshot: UiSnapshot,
        effects: Vec<HostEffect>,
    },
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn shell_open(target: &str) {
    let op = to_wide_null("open");
    let file = to_wide_null(target);
    unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

fn file_mtime(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

struct HostState {
    cmd_tx: Sender<AppCommand>,
    event_rx: Receiver<AppEvent>,
    tray: TrayIcon,
    flyout: FlyoutWindow,
    snapshot: Option<UiSnapshot>,
    theme: ThemeMode,
    config_path: PathBuf,
    last_config_mtime: Option<SystemTime>,
    refresh_interval_ms: u32,
}

impl HostState {
    fn drain_events(&mut self, hwnd: HWND) {
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                AppEvent::Snapshot { snapshot, effects } => {
                    let next_ms =
                        ((snapshot.refresh_interval_seconds.max(10.0) * 1000.0) as u32).max(10_000);
                    if next_ms != self.refresh_interval_ms {
                        self.refresh_interval_ms = next_ms;
                        unsafe {
                            SetTimer(hwnd, TIMER_REFRESH, next_ms, None);
                        }
                    }

                    self.tray.update(&snapshot.status_bar, self.theme);
                    self.flyout.update_if_visible(&snapshot, self.theme);
                    self.snapshot = Some(snapshot);

                    for effect in effects {
                        self.execute_effect(hwnd, effect);
                    }
                }
            }
        }
    }

    fn execute_effect(&self, hwnd: HWND, effect: HostEffect) {
        match effect {
            HostEffect::CopyToClipboard { text } => {
                let _ = clipboard::set_text(&text);
            }
            HostEffect::OpenPath { path } | HostEffect::OpenUrl { url: path } => {
                shell_open(&path);
            }
            HostEffect::ChooseConfigFolder => {}
            HostEffect::OpenScriptsFolder { default_path } => {
                let _ = std::fs::create_dir_all(&default_path);
                shell_open(&default_path);
            }
            HostEffect::ToggleLoginItem => {
                let res = autostart::toggle();
                let (enabled, error) = match res {
                    Ok(v) => (v, None),
                    Err(e) => (autostart::is_enabled(), Some(e)),
                };
                let _ = self
                    .cmd_tx
                    .send(AppCommand::SetLoginItemResult { enabled, error });
            }
            HostEffect::ScheduleBannerClear { after_seconds } => {
                let ms = ((after_seconds.max(1.0) * 1000.0) as u32).max(1000);
                unsafe {
                    SetTimer(hwnd, TIMER_BANNER_CLEAR, ms, None);
                }
            }
            HostEffect::QuitApp => {
                let _ = self.cmd_tx.send(AppCommand::Shutdown);
                unsafe {
                    PostQuitMessage(0);
                }
            }
        }
    }
}

pub fn run_tray_app(paths: WindowsPaths) -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let class_name = to_wide_null("SecretAgentPacerHost");
    let hinstance = unsafe { GetModuleHandleW(null()) };

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(host_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: null_mut(),
    };

    unsafe {
        RegisterClassExW(&wc);
    }

    let (cmd_tx, cmd_rx) = mpsc::channel::<AppCommand>();
    let (event_tx, event_rx) = mpsc::channel::<AppEvent>();

    let host_hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        )
    };
    if host_hwnd.is_null() {
        return Err("Failed to create hidden host window".to_string());
    }

    let flyout = FlyoutWindow::create(host_hwnd)?;
    let tray = TrayIcon::new(host_hwnd);
    let initial_theme = theme::current_theme();
    let initial_mtime = file_mtime(&paths.config_path);

    let mut host_state = Box::new(HostState {
        cmd_tx: cmd_tx.clone(),
        event_rx,
        tray,
        flyout,
        snapshot: None,
        theme: initial_theme,
        config_path: paths.config_path.clone(),
        last_config_mtime: initial_mtime,
        refresh_interval_ms: 60_000,
    });

    let state_ptr: *mut HostState = &mut *host_state;
    unsafe {
        SetWindowLongPtrW(host_hwnd, GWLP_USERDATA, state_ptr as isize);
        SetTimer(host_hwnd, TIMER_REFRESH, 60_000, None);
        SetTimer(host_hwnd, TIMER_CONFIG_WATCH, 2_000, None);
    }

    let app_binary_path = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "SecretAgentPacer.exe".to_string());
    let local_offset_secs = Local::now().offset().local_minus_utc();
    let login_item_enabled = autostart::is_enabled();

    let host_hwnd_raw = host_hwnd as isize;
    let controller_thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");

        rt.block_on(async move {
            let mut ctrl = AppController::new(ControllerInit {
                config_path: paths.config_path,
                history_path: Some(paths.history_path),
                scripts_dir: Some(paths.scripts_dir),
                app_binary_path,
                platform: PlatformKind::Windows,
                login_item_enabled,
                local_offset_secs,
            });

            let send_snapshot = |snapshot: UiSnapshot, effects: Vec<HostEffect>| {
                let _ = event_tx.send(AppEvent::Snapshot { snapshot, effects });
                unsafe {
                    PostMessageW(host_hwnd_raw as HWND, WM_APP_EVENT, 0, 0);
                }
            };

            let initial = ctrl.snapshot(Utc::now());
            send_snapshot(initial, Vec::new());

            let refreshed = ctrl.refresh(RefreshPlan::All { force: false }, Utc::now()).await;
            send_snapshot(refreshed, Vec::new());

            while let Ok(cmd) = cmd_rx.recv() {
                let now = Utc::now();
                let outcome: Option<ControllerOutcome> = match cmd {
                    AppCommand::Action(action) => Some(ctrl.handle_action(action, now)),
                    AppCommand::RefreshAll { force } => {
                        let snap = ctrl.refresh(RefreshPlan::All { force }, now).await;
                        send_snapshot(snap, Vec::new());
                        None
                    }
                    AppCommand::ReloadConfig => Some(ctrl.reload_config_from_disk(now)),
                    AppCommand::SetLoginItemResult { enabled, error } => {
                        Some(ctrl.set_login_item_result(enabled, error, now))
                    }
                    AppCommand::ClearBanner => {
                        let snap = ctrl.clear_banner(now);
                        send_snapshot(snap, Vec::new());
                        None
                    }
                    AppCommand::Shutdown => break,
                };

                if let Some(out) = outcome {
                    let refresh = out.refresh.clone();
                    send_snapshot(out.snapshot, out.effects);
                    if refresh != RefreshPlan::None {
                        let snap = ctrl.refresh(refresh, Utc::now()).await;
                        send_snapshot(snap, Vec::new());
                    }
                }
            }
        });
    });

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let ret = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let _ = cmd_tx.send(AppCommand::Shutdown);
    unsafe {
        SetWindowLongPtrW(host_hwnd, GWLP_USERDATA, 0);
        DestroyWindow(host_hwnd);
    }
    drop(host_state);
    let _ = controller_thread.join();

    Ok(())
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 1;
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_APP_EVENT => {
            state.drain_events(hwnd);
            0
        }
        WM_FLYOUT_ACTION => {
            if let Some(action) = state.flyout.take_pending_action() {
                let _ = state.cmd_tx.send(AppCommand::Action(action));
            }
            0
        }
        WM_TRAY_ICON => {
            let mouse_msg = (lparam as u32) & 0xFFFF;
            match mouse_msg {
                WM_LBUTTONUP => {
                    if let Some(snapshot) = state.snapshot.as_ref() {
                        state.flyout.toggle_near_cursor(snapshot, state.theme);
                    }
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    if state.flyout.is_visible() {
                        state.flyout.hide();
                    }
                    if let Some(snapshot) = state.snapshot.as_ref() {
                        if let Some(action) = tray::show_context_menu(hwnd, &snapshot.menu) {
                            let _ = state.cmd_tx.send(AppCommand::Action(action));
                        }
                    }
                }
                _ => {}
            }
            0
        }
        WM_TIMER => {
            match wparam {
                TIMER_REFRESH => {
                    let _ = state.cmd_tx.send(AppCommand::RefreshAll { force: false });
                }
                TIMER_CONFIG_WATCH => {
                    let mtime = file_mtime(&state.config_path);
                    if mtime != state.last_config_mtime {
                        state.last_config_mtime = mtime;
                        let _ = state.cmd_tx.send(AppCommand::ReloadConfig);
                    }
                }
                TIMER_BANNER_CLEAR => {
                    KillTimer(hwnd, TIMER_BANNER_CLEAR);
                    let _ = state.cmd_tx.send(AppCommand::ClearBanner);
                }
                _ => {}
            }
            0
        }
        WM_SETTINGCHANGE => {
            let next_theme = theme::current_theme();
            if next_theme != state.theme {
                state.theme = next_theme;
                if let Some(snapshot) = state.snapshot.as_ref() {
                    state.tray.update(&snapshot.status_bar, state.theme);
                    state.flyout.update_if_visible(snapshot, state.theme);
                }
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
