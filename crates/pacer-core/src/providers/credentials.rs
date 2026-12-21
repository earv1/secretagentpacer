use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{HTTPAuthConfig, PacerConfig};

use super::ProviderError;

pub const DEFAULT_KEYCHAIN_SERVICE: &str = "com.earv1.SecretAgentPacer";

pub trait CredentialStore: Send + Sync {
    fn read(&self, service: &str, account: &str) -> Result<Option<String>, ProviderError>;
}

pub struct OsCredentialStore;

impl Default for OsCredentialStore {
    fn default() -> Self {
        Self
    }
}

impl CredentialStore for OsCredentialStore {
    fn read(&self, service: &str, account: &str) -> Result<Option<String>, ProviderError> {
        #[cfg(target_os = "macos")]
        {
            const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
            match security_framework::passwords::get_generic_password(service, account) {
                Ok(bytes) => {
                    let s = String::from_utf8_lossy(&bytes).trim().to_string();
                    if s.is_empty() {
                        Ok(None)
                    } else {
                        Ok(Some(s))
                    }
                }
                Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
                Err(e) => Err(ProviderError::AuthMissing(format!(
                    "Keychain read failed for \"{service}/{account}\": {e}"
                ))),
            }
        }

        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::GetLastError;
            use windows_sys::Win32::Security::Credentials::{
                CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW,
            };

            const ERROR_NOT_FOUND: u32 = 1168;

            fn try_read_wincred(target: &str) -> Result<Option<String>, ProviderError> {
                let mut wide: Vec<u16> = target.encode_utf16().collect();
                wide.push(0);
                let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
                let ok = unsafe { CredReadW(wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
                if ok == 0 {
                    let err = unsafe { GetLastError() };
                    if err == ERROR_NOT_FOUND {
                        return Ok(None);
                    }
                    return Err(ProviderError::AuthMissing(format!(
                        "Windows Credential Manager read failed for \"{target}\" (error {err})"
                    )));
                }
                let result = unsafe {
                    let cred = &*cred_ptr;
                    if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
                        Ok(None)
                    } else {
                        let bytes = std::slice::from_raw_parts(
                            cred.CredentialBlob,
                            cred.CredentialBlobSize as usize,
                        );
                        let decoded = decode_wincred_blob(bytes);
                        let trimmed = decoded.trim().to_string();
                        if trimmed.is_empty() {
                            Ok(None)
                        } else {
                            Ok(Some(trimmed))
                        }
                    }
                };
                unsafe {
                    CredFree(cred_ptr as *const _);
                }
                result
            }

            let composite = format!("{service}/{account}");
            if let Some(secret) = try_read_wincred(&composite)? {
                return Ok(Some(secret));
            }
            try_read_wincred(account)
        }

        #[cfg(not(any(target_os = "macos", windows)))]
        {
            let _ = (service, account);
            Ok(None)
        }
    }
}

#[cfg(any(windows, test))]
fn decode_wincred_blob(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes.len() % 2 == 0 {
        let has_null_high_bytes = bytes.chunks_exact(2).any(|c| c[1] == 0);
        if has_null_high_bytes {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            if let Ok(s) = String::from_utf16(&units) {
                return s.trim_end_matches('\0').to_string();
            }
        }
    }
    String::from_utf8_lossy(bytes)
        .trim_end_matches('\0')
        .to_string()
}

pub fn resolve_auth_token(
    auth: &HTTPAuthConfig,
    creds: &dyn CredentialStore,
    base_dir: Option<&Path>,
    home: Option<&Path>,
    env_lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<String>, ProviderError> {
    if let Some(ref raw_path) = auth.token_file {
        let trimmed = raw_path.trim();
        if !trimmed.is_empty() {
            let home_buf = home
                .map(Path::to_path_buf)
                .unwrap_or_else(default_home_dir);
            let expanded = PacerConfig::expand_path(trimmed, base_dir, Some(&home_buf), &env_lookup);
            let contents = fs::read_to_string(&expanded).map_err(|e| {
                ProviderError::AuthMissing(format!(
                    "Could not read tokenFile \"{}\": {e}",
                    expanded.display()
                ))
            })?;
            let token = contents.trim().to_string();
            if token.is_empty() {
                return Err(ProviderError::AuthMissing(format!(
                    "tokenFile \"{}\" is empty",
                    expanded.display()
                )));
            }
            return Ok(Some(token));
        }
    }

    if let Some(ref env_name) = auth.env {
        let trimmed = env_name.trim();
        if !trimmed.is_empty() {
            let val = env_lookup(trimmed).ok_or_else(|| {
                ProviderError::AuthMissing(format!(
                    "Environment variable \"{trimmed}\" is not set"
                ))
            })?;
            let token = val.trim().to_string();
            if token.is_empty() {
                return Err(ProviderError::AuthMissing(format!(
                    "Environment variable \"{trimmed}\" is empty"
                )));
            }
            return Ok(Some(token));
        }
    }

    if let Some(ref account) = auth.keychain_account {
        let trimmed = account.trim();
        if !trimmed.is_empty() {
            let secret = creds
                .read(DEFAULT_KEYCHAIN_SERVICE, trimmed)?
                .ok_or_else(|| {
                    ProviderError::AuthMissing(format!(
                        "Credential \"{DEFAULT_KEYCHAIN_SERVICE}/{trimmed}\" not found"
                    ))
                })?;
            let token = secret.trim().to_string();
            if token.is_empty() {
                return Err(ProviderError::AuthMissing(format!(
                    "Credential \"{DEFAULT_KEYCHAIN_SERVICE}/{trimmed}\" is empty"
                )));
            }
            return Ok(Some(token));
        }
    }

    Ok(None)
}

pub fn default_home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct MockCreds(HashMap<(String, String), String>);

    impl CredentialStore for MockCreds {
        fn read(&self, service: &str, account: &str) -> Result<Option<String>, ProviderError> {
            Ok(self
                .0
                .get(&(service.to_string(), account.to_string()))
                .cloned())
        }
    }

    #[test]
    fn resolve_auth_token_reads_token_file_env_and_keychain() {
        let tmp = std::env::temp_dir().join(format!(
            "pacer-cred-test-{}.txt",
            std::process::id()
        ));
        fs::write(&tmp, "  file-secret-123 \n").unwrap();

        let empty_creds = MockCreds(HashMap::new());
        let no_env = |_: &str| None;

        let auth_file = HTTPAuthConfig {
            token_file: Some(tmp.to_string_lossy().into_owned()),
            ..Default::default()
        };
        assert_eq!(
            resolve_auth_token(&auth_file, &empty_creds, None, None, &no_env).unwrap(),
            Some("file-secret-123".to_string())
        );
        let _ = fs::remove_file(&tmp);

        let auth_env = HTTPAuthConfig {
            env: Some("MY_TOKEN".to_string()),
            ..Default::default()
        };
        let env_fn = |k: &str| {
            if k == "MY_TOKEN" {
                Some("env-secret-456\n".to_string())
            } else {
                None
            }
        };
        assert_eq!(
            resolve_auth_token(&auth_env, &empty_creds, None, None, &env_fn).unwrap(),
            Some("env-secret-456".to_string())
        );

        let mut map = HashMap::new();
        map.insert(
            (DEFAULT_KEYCHAIN_SERVICE.to_string(), "grafana".to_string()),
            "kc-secret-789".to_string(),
        );
        let kc = MockCreds(map);
        let auth_kc = HTTPAuthConfig {
            keychain_account: Some("grafana".to_string()),
            ..Default::default()
        };
        assert_eq!(
            resolve_auth_token(&auth_kc, &kc, None, None, &no_env).unwrap(),
            Some("kc-secret-789".to_string())
        );
    }

    #[test]
    fn decode_wincred_blob_handles_utf16le_and_utf8() {
        let utf16: Vec<u8> = "tok-123\0"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(decode_wincred_blob(&utf16), "tok-123");
        assert_eq!(decode_wincred_blob(b"utf8-tok\0"), "utf8-tok");
    }
}
