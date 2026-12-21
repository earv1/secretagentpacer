use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};

use pacer_core::presenter::{MenuItemSpec, MenuSpec, StatusBarSpec, UiAction};
use pacer_ui::{paint_status_icon_bgra, ThemeMode, STATUS_ICON_SIZE};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, HMENU, ICONINFO, MF_CHECKED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_TRAY_ICON: u32 = WM_APP + 1;
const TRAY_ICON_ID: u32 = 1;
const MENU_CMD_BASE: usize = 1000;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn fill_sz_tip(buf: &mut [u16; 128], tip: &str) {
    buf.fill(0);
    for (dst, ch) in buf.iter_mut().take(127).zip(tip.encode_utf16()) {
        *dst = ch;
    }
}

fn create_hicon_from_bgra(bgra: &[u8], width: u32, height: u32) -> Option<HICON> {
    if bgra.len() != (width * height * 4) as usize {
        return None;
    }
    let mask_stride = ((width + 15) / 16) * 2;
    let mask = vec![0u8; (mask_stride * height) as usize];

    unsafe {
        let hbm_color: HBITMAP = CreateBitmap(
            width as i32,
            height as i32,
            1,
            32,
            bgra.as_ptr() as *const _,
        );
        if hbm_color.is_null() {
            return None;
        }
        let hbm_mask: HBITMAP = CreateBitmap(
            width as i32,
            height as i32,
            1,
            1,
            mask.as_ptr() as *const _,
        );
        if hbm_mask.is_null() {
            DeleteObject(hbm_color);
            return None;
        }

        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&icon_info);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        if hicon.is_null() {
            None
        } else {
            Some(hicon)
        }
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    current_hicon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            current_hicon: null_mut(),
            added: false,
        }
    }

    pub fn update(&mut self, spec: &StatusBarSpec, theme: ThemeMode) {
        let bgra = paint_status_icon_bgra(spec, theme);
        let new_hicon = create_hicon_from_bgra(&bgra, STATUS_ICON_SIZE, STATUS_ICON_SIZE)
            .unwrap_or(self.current_hicon);

        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = new_hicon;
        fill_sz_tip(&mut nid.szTip, &spec.tooltip);

        let msg = if self.added { NIM_MODIFY } else { NIM_ADD };
        let ok = unsafe { Shell_NotifyIconW(msg, &nid) };
        if ok != 0 {
            self.added = true;
        }

        if !self.current_hicon.is_null() && self.current_hicon != new_hicon {
            unsafe {
                DestroyIcon(self.current_hicon);
            }
        }
        self.current_hicon = new_hicon;
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ICON_ID;
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
        if !self.current_hicon.is_null() {
            unsafe {
                DestroyIcon(self.current_hicon);
            }
            self.current_hicon = null_mut();
        }
    }
}

fn append_menu_items(hmenu: HMENU, items: &[MenuItemSpec], actions: &mut Vec<UiAction>) {
    for item in items {
        match item {
            MenuItemSpec::OnboardingCard { .. } | MenuItemSpec::UsageCard { .. } => {
                // Cards are shown in the left-click flyout.
            }
            MenuItemSpec::Banner { text, .. } | MenuItemSpec::Info { text, .. } => {
                let wide = to_wide_null(text);
                unsafe {
                    AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, wide.as_ptr());
                }
            }
            MenuItemSpec::Separator => unsafe {
                AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
            },
            MenuItemSpec::Action {
                action,
                title,
                enabled,
                checked,
                ..
            } => {
                let cmd_id = MENU_CMD_BASE + actions.len();
                actions.push(action.clone());
                let mut flags = MF_STRING;
                if !*enabled {
                    flags |= MF_GRAYED;
                }
                if *checked == Some(true) {
                    flags |= MF_CHECKED;
                }
                let wide = to_wide_null(title);
                unsafe {
                    AppendMenuW(hmenu, flags, cmd_id, wide.as_ptr());
                }
            }
            MenuItemSpec::Submenu {
                title,
                enabled,
                items: sub_items,
            } => {
                let sub = unsafe { CreatePopupMenu() };
                if sub.is_null() {
                    continue;
                }
                append_menu_items(sub, sub_items, actions);
                let mut flags = MF_POPUP;
                if !*enabled {
                    flags |= MF_GRAYED;
                }
                let wide = to_wide_null(title);
                unsafe {
                    AppendMenuW(hmenu, flags, sub as usize, wide.as_ptr());
                }
            }
        }
    }
}

pub fn show_context_menu(hwnd: HWND, menu_spec: &MenuSpec) -> Option<UiAction> {
    let hmenu = unsafe { CreatePopupMenu() };
    if hmenu.is_null() {
        return None;
    }

    let mut actions = Vec::new();
    append_menu_items(hmenu, &menu_spec.items, &mut actions);

    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
    }

    let cmd = unsafe {
        TrackPopupMenu(
            hmenu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        )
    };

    unsafe {
        DestroyMenu(hmenu);
    }

    if cmd <= 0 {
        return None;
    }
    let idx = (cmd as usize).checked_sub(MENU_CMD_BASE)?;
    actions.get(idx).cloned()
}
