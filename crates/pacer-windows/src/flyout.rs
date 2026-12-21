use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};

use pacer_core::presenter::{UiAction, UiSnapshot};
use pacer_ui::{paint_flyout, HitTarget, ThemeMode};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, SetDIBitsToDevice,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW,
    LoadCursorW, PostMessageW, RegisterClassExW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW,
    GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE,
    WM_ACTIVATE, WM_APP, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT,
    WM_SETCURSOR, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_FLYOUT_ACTION: u32 = WM_APP + 10;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

struct FlyoutInner {
    owner_hwnd: HWND,
    targets: Vec<HitTarget>,
    hovered: Option<UiAction>,
    pending_action: Option<UiAction>,
    visible: bool,
    tracking_leave: bool,
    snapshot: Option<UiSnapshot>,
    theme: ThemeMode,
    scale: f32,
    bgra: Vec<u8>,
    width: u32,
    height: u32,
}

impl FlyoutInner {
    fn render(&mut self) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let (pixmap, targets) =
            paint_flyout(snapshot, self.theme, self.scale, self.hovered.as_ref());
        let width = pixmap.width();
        let height = pixmap.height();
        let pixels = pixmap.pixels();
        let mut bgra = Vec::with_capacity(pixels.len() * 4);
        for p in pixels {
            bgra.push(p.blue());
            bgra.push(p.green());
            bgra.push(p.red());
            bgra.push(p.alpha());
        }
        self.width = width;
        self.height = height;
        self.bgra = bgra;
        self.targets = targets;
    }

    fn hit_test(&self, px: f32, py: f32) -> Option<UiAction> {
        let lx = f64::from(px / self.scale.max(0.5));
        let ly = f64::from(py / self.scale.max(0.5));
        self.targets
            .iter()
            .find(|t| {
                lx >= t.rect.x
                    && lx <= t.rect.x + t.rect.width
                    && ly >= t.rect.y
                    && ly <= t.rect.y + t.rect.height
            })
            .map(|t| t.action.clone())
    }
}

pub struct FlyoutWindow {
    hwnd: HWND,
    inner: Box<FlyoutInner>,
}

impl FlyoutWindow {
    pub fn create(owner_hwnd: HWND) -> Result<Self, String> {
        let class_name = to_wide_null("SecretAgentPacerFlyout");
        let hinstance = unsafe { GetModuleHandleW(null()) };

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(flyout_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };

        unsafe {
            RegisterClassExW(&wc);
        }

        let mut inner = Box::new(FlyoutInner {
            owner_hwnd,
            targets: Vec::new(),
            hovered: None,
            pending_action: None,
            visible: false,
            tracking_leave: false,
            snapshot: None,
            theme: ThemeMode::Dark,
            scale: 1.0,
            bgra: Vec::new(),
            width: 0,
            height: 0,
        });

        let inner_ptr: *mut FlyoutInner = &mut *inner;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                class_name.as_ptr(),
                WS_POPUP,
                0,
                0,
                100,
                100,
                owner_hwnd,
                null_mut(),
                hinstance,
                inner_ptr as *const _,
            )
        };
        if hwnd.is_null() {
            return Err("Failed to create flyout window".to_string());
        }

        let corner_pref = DWMWCP_ROUND;
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner_pref as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
        }

        Ok(Self { hwnd, inner })
    }

    pub fn is_visible(&self) -> bool {
        self.inner.visible
    }

    pub fn take_pending_action(&mut self) -> Option<UiAction> {
        self.inner.pending_action.take()
    }

    pub fn update_if_visible(&mut self, snapshot: &UiSnapshot, theme: ThemeMode) {
        self.inner.snapshot = Some(snapshot.clone());
        self.inner.theme = theme;
        if self.inner.visible {
            let dpi = unsafe { GetDpiForWindow(self.hwnd) };
            self.inner.scale = if dpi == 0 {
                1.0
            } else {
                (dpi as f32 / 96.0).clamp(1.0, 3.0)
            };
            self.inner.render();
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }

    pub fn toggle_near_cursor(&mut self, snapshot: &UiSnapshot, theme: ThemeMode) {
        if self.inner.visible {
            self.hide();
        } else {
            self.show_near_cursor(snapshot, theme);
        }
    }

    pub fn show_near_cursor(&mut self, snapshot: &UiSnapshot, theme: ThemeMode) {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
        }

        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        let scale = if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / 96.0).clamp(1.0, 3.0)
        };

        self.inner.snapshot = Some(snapshot.clone());
        self.inner.theme = theme;
        self.inner.scale = scale;
        self.inner.hovered = None;
        self.inner.render();

        let w = self.inner.width as i32;
        let h = self.inner.height as i32;

        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let work = if unsafe { GetMonitorInfoW(hmon, &mut mi) } != 0 {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        };

        let margin = 8;
        let mut x = pt.x - w / 2;
        let mut y = pt.y - h - 12;
        if y < work.top + margin {
            y = pt.y + 12;
        }
        if x + w > work.right - margin {
            x = work.right - margin - w;
        }
        if x < work.left + margin {
            x = work.left + margin;
        }
        if y + h > work.bottom - margin {
            y = work.bottom - margin - h;
        }
        if y < work.top + margin {
            y = work.top + margin;
        }

        self.inner.visible = true;
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
            SetForegroundWindow(self.hwnd);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn hide(&mut self) {
        self.inner.visible = false;
        self.inner.hovered = None;
        self.inner.tracking_leave = false;
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for FlyoutWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
            }
            self.hwnd = null_mut();
        }
    }
}

unsafe extern "system" fn flyout_wnd_proc(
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut FlyoutInner;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if state.width > 0 && state.height > 0 && !state.bgra.is_empty() {
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: state.width as i32,
                    biHeight: -(state.height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                };
                SetDIBitsToDevice(
                    hdc,
                    0,
                    0,
                    state.width,
                    state.height,
                    0,
                    0,
                    0,
                    state.height,
                    state.bgra.as_ptr() as *const _,
                    &bmi,
                    DIB_RGB_COLORS,
                );
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme) != 0 {
                    state.tracking_leave = true;
                }
            }
            let x = (lparam as i32 & 0xFFFF) as i16 as f32;
            let y = ((lparam as i32 >> 16) & 0xFFFF) as i16 as f32;
            let next_hover = state.hit_test(x, y);
            if next_hover != state.hovered {
                state.hovered = next_hover;
                state.render();
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_SETCURSOR => {
            let cursor_id = if state.hovered.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(null_mut(), cursor_id));
            1
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            if state.hovered.is_some() {
                state.hovered = None;
                state.render();
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam as i32 & 0xFFFF) as i16 as f32;
            let y = ((lparam as i32 >> 16) & 0xFFFF) as i16 as f32;
            let clicked = state.hit_test(x, y);
            state.visible = false;
            state.hovered = None;
            state.tracking_leave = false;
            ShowWindow(hwnd, SW_HIDE);
            if let Some(action) = clicked {
                state.pending_action = Some(action);
                PostMessageW(state.owner_hwnd, WM_FLYOUT_ACTION, 0, 0);
            }
            0
        }
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                state.visible = false;
                state.hovered = None;
                state.tracking_leave = false;
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                state.visible = false;
                state.hovered = None;
                state.tracking_leave = false;
                ShowWindow(hwnd, SW_HIDE);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
