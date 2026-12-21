use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, REG_VALUE_TYPE,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "SecretAgentPacer";

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn is_enabled() -> bool {
    let subkey = to_wide_null(RUN_SUBKEY);
    let value_name = to_wide_null(VALUE_NAME);
    let mut hkey: HKEY = null_mut();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != ERROR_SUCCESS {
        return false;
    }

    let mut reg_type: REG_VALUE_TYPE = 0;
    let mut data_bytes: u32 = 0;
    let query_status = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            null(),
            &mut reg_type,
            null_mut(),
            &mut data_bytes,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }

    query_status == ERROR_SUCCESS && reg_type == REG_SZ && data_bytes > 2
}

pub fn set_enabled(enable: bool) -> Result<bool, String> {
    let subkey = to_wide_null(RUN_SUBKEY);
    let value_name = to_wide_null(VALUE_NAME);

    if enable {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
        let quoted = format!("\"{}\"", exe.display());
        let wide = to_wide_null(&quoted);
        let byte_len = u32::try_from(wide.len() * std::mem::size_of::<u16>())
            .map_err(|_| "executable path too long".to_string())?;

        let mut hkey: HKEY = null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                null(),
                0,
                KEY_WRITE,
                null(),
                &mut hkey,
                null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW failed with error {status}"));
        }

        let set_status = unsafe {
            RegSetValueExW(
                hkey,
                value_name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                byte_len,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        if set_status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW failed with error {set_status}"));
        }
        Ok(true)
    } else {
        let mut hkey: HKEY = null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed with error {status}"));
        }

        let del_status = unsafe { RegDeleteValueW(hkey, value_name.as_ptr()) };
        unsafe {
            RegCloseKey(hkey);
        }
        if del_status != ERROR_SUCCESS && del_status != ERROR_FILE_NOT_FOUND {
            return Err(format!("RegDeleteValueW failed with error {del_status}"));
        }
        Ok(false)
    }
}

pub fn toggle() -> Result<bool, String> {
    set_enabled(!is_enabled())
}
