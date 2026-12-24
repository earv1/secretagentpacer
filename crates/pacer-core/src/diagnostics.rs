use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use url::Url;

use crate::config::PacerConfig;
use crate::format::format_window_label;
use crate::models::{MeterId, ProviderState, UsageSample};
use crate::pace::{PaceCalculator, PaceLevel};
use crate::presenter::controller::PlatformKind;
use crate::thresholds::Thresholds;

pub const LAST_STATUS_SCHEMA_VERSION: u32 = 1;
pub const MAX_REDACTED_CONFIG_BYTES: usize = 32 * 1024;

const SAFE_INDIRECT_KEYS: &[&str] = &[
    "tokenfile",
    "tokenenv",
    "keychainservice",
    "keychainaccount",
    "header",
    "prefix",
    "auth",
    "credential",
    "credentialspath",
    "authpath",
    "sessionsdir",
    "env",
];

const SECRET_EXACT_KEYS: &[&str] = &[
    "authorization",
    "proxyauthorization",
    "cookie",
    "setcookie",
    "token",
    "apikey",
    "secret",
    "password",
    "passwd",
    "clientsecret",
    "accesstoken",
    "refreshtoken",
    "bearer",
    "xapikey",
    "privatekey",
    "sessionkey",
];

const SECRET_QUERY_PARAMS: &[&str] = &[
    "api_key",
    "apikey",
    "token",
    "access_token",
    "auth",
    "secret",
    "password",
    "client_secret",
    "key",
];

const SECRET_KEY_PREFIXES: &[&str] = &[
    "github_pat_",
    "sk-ant-",
    "sk_live_",
    "sk_test_",
    "pk_live_",
    "glsa_",
    "xoxb-",
    "xoxp-",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "AIza",
    "AKIA",
    "sk-",
];

const SECRET_HEADER_NAMES: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "x-auth-token",
    "x-auth",
    "x-token",
];

fn normalize_key(key: &str) -> String {
    key.to_lowercase().replace(['-', '_'], "")
}

pub fn is_safe_indirection_key(key: &str) -> bool {
    let norm = normalize_key(key);
    SAFE_INDIRECT_KEYS.contains(&norm.as_str())
}

pub fn is_secret_key_name(key: &str) -> bool {
    if is_safe_indirection_key(key) {
        return false;
    }
    let lower = key.to_lowercase();
    if lower.starts_with("x-auth")
        || lower.starts_with("x-token")
        || lower.starts_with("x-api-key")
    {
        return true;
    }
    let norm = normalize_key(key);
    if SECRET_EXACT_KEYS.contains(&norm.as_str()) {
        return true;
    }
    norm.ends_with("apikey")
        || norm.ends_with("secret")
        || norm.ends_with("password")
        || norm.ends_with("passwd")
        || norm.ends_with("token")
        || norm.ends_with("cookie")
}

fn is_secret_header_name(key: &str) -> bool {
    let lower = key.to_lowercase();
    ["key", "auth", "token", "secret", "cookie"]
        .iter()
        .any(|frag| lower.contains(frag))
}

fn is_url_stop_byte(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'"' | b'\'' | b'<' | b'>' | b')' | b']' | b'}' | b',' | b';'
        )
}

fn redact_single_url(raw: &str) -> String {
    let Ok(parsed) = Url::parse(raw) else {
        return raw.to_string();
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return raw.to_string();
    }

    let mut out = raw.to_string();

    // 1. Redact URL userinfo (https://user:pass@host -> https://[REDACTED]@host)
    if !parsed.username().is_empty() || parsed.password().is_some() {
        if let Some(scheme_end) = out.find("://") {
            let auth_start = scheme_end + 3;
            let rest = &out[auth_start..];
            let auth_end = rest
                .find(['/', '?', '#'])
                .map(|idx| auth_start + idx)
                .unwrap_or(out.len());
            if let Some(at_rel) = out[auth_start..auth_end].rfind('@') {
                let at_pos = auth_start + at_rel;
                out.replace_range(auth_start..at_pos, "[REDACTED]");
            }
        }
    }

    // 2. Redact secret query parameters while preserving non-secret params
    if let Some(q_idx) = out.find('?') {
        let frag_idx = out[q_idx + 1..]
            .find('#')
            .map(|i| q_idx + 1 + i)
            .unwrap_or(out.len());
        let query = &out[q_idx + 1..frag_idx];
        let mut changed = false;
        let mut rebuilt = String::with_capacity(query.len());
        for (idx, part) in query.split('&').enumerate() {
            if idx > 0 {
                rebuilt.push('&');
            }
            if let Some(eq) = part.find('=') {
                let name = &part[..eq];
                let lower = name.to_lowercase();
                if SECRET_QUERY_PARAMS.contains(&lower.as_str()) {
                    rebuilt.push_str(name);
                    rebuilt.push_str("=[REDACTED]");
                    changed = true;
                } else {
                    rebuilt.push_str(part);
                }
            } else {
                rebuilt.push_str(part);
            }
        }
        if changed {
            out.replace_range(q_idx + 1..frag_idx, &rebuilt);
        }
    }

    out
}

fn redact_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let rest_bytes = &bytes[i..];
        let is_http = rest_bytes
            .get(..7)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"http://"));
        let is_https = rest_bytes
            .get(..8)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"));
        if is_http || is_https {
            let mut end = i + if is_https { 8 } else { 7 };
            while end < bytes.len() && !is_url_stop_byte(bytes[end]) {
                end += 1;
            }
            let raw_url = &input[i..end];
            out.push_str(&redact_single_url(raw_url));
            i = end;
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

fn redact_headers_in_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let at_boundary = i == 0 || matches!(bytes[i - 1], b'\n' | b'\r' | b' ' | b'\t' | b';');
        let mut matched = false;
        if at_boundary {
            let rest_bytes = &bytes[i..];
            for header in SECRET_HEADER_NAMES {
                let hlen = header.len();
                if rest_bytes.len() > hlen
                    && rest_bytes[..hlen].eq_ignore_ascii_case(header.as_bytes())
                    && rest_bytes[hlen] == b':'
                {
                    let mut val_start = i + header.len() + 1;
                    while val_start < bytes.len() && matches!(bytes[val_start], b' ' | b'\t') {
                        val_start += 1;
                    }
                    let mut val_end = val_start;
                    while val_end < bytes.len() && !matches!(bytes[val_end], b'\r' | b'\n') {
                        val_end += 1;
                    }
                    out.push_str(&input[i..val_start]);
                    if val_end > val_start {
                        out.push_str("[REDACTED]");
                    }
                    i = val_end;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

/// Redacts `"secretKey": "value"` JSON-like pairs in raw/invalid JSON text.
fn redact_json_like_key_values(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'"' {
            if let Some(key_end) = find_closing_quote(bytes, i + 1) {
                let key = &input[i + 1..key_end];
                if is_secret_key_name(key) {
                    let mut j = key_end + 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b':' {
                        j += 1;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if j < bytes.len() && bytes[j] == b'"' {
                            if let Some(val_end) = find_closing_quote(bytes, j + 1) {
                                out.push_str(&input[i..=j]);
                                out.push_str("[REDACTED]\"");
                                i = val_end + 1;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn find_closing_quote(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i = i.saturating_add(2),
            b'"' => return Some(i),
            b'\n' | b'\r' => return None,
            _ => i += 1,
        }
    }
    None
}

fn is_token_stop_byte(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}' | b'<' | b'>'
        )
}

fn redact_auth_schemes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if boundary {
            let rest_bytes = &bytes[i..];
            let scheme = if rest_bytes
                .get(..7)
                .is_some_and(|b| b.eq_ignore_ascii_case(b"Bearer "))
            {
                Some((7usize, true))
            } else if rest_bytes
                .get(..6)
                .is_some_and(|b| b.eq_ignore_ascii_case(b"Basic "))
            {
                Some((6usize, false))
            } else {
                None
            };

            if let Some((prefix_len, is_bearer)) = scheme {
                let tok_start = i + prefix_len;
                let mut tok_end = tok_start;
                while tok_end < bytes.len() && !is_token_stop_byte(bytes[tok_end]) {
                    tok_end += 1;
                }
                let token = &input[tok_start..tok_end];
                let should_redact = if token == "[REDACTED]" {
                    false
                } else if is_bearer {
                    token.len() >= 6
                } else {
                    token.len() >= 8
                        && token
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-'))
                };
                if should_redact {
                    out.push_str(&input[i..tok_start]);
                    out.push_str("[REDACTED]");
                    i = tok_end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn is_key_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

fn redact_prefixes_and_jwts(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let boundary =
            i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_' || bytes[i - 1] == b'-');
        if boundary {
            let rest = &input[i..];

            // JWT: eyJ<part0>.<part1>.<part2>
            if rest.starts_with("eyJ") {
                let mut end = i;
                while end < bytes.len() && is_key_token_byte(bytes[end]) {
                    end += 1;
                }
                while end > i && bytes[end - 1] == b'.' {
                    end -= 1;
                }
                let candidate = &input[i..end];
                let parts: Vec<&str> = candidate.split('.').collect();
                if parts.len() == 3
                    && parts[0].len() >= 8
                    && parts[1].len() >= 8
                    && parts[2].len() >= 4
                {
                    out.push_str("[REDACTED]");
                    i = end;
                    continue;
                }
            }

            // Known key prefixes
            let mut matched_prefix = false;
            for prefix in SECRET_KEY_PREFIXES {
                if rest.starts_with(prefix) {
                    let mut end = i + prefix.len();
                    while end < bytes.len() && is_key_token_byte(bytes[end]) {
                        end += 1;
                    }
                    while end > i && bytes[end - 1] == b'.' {
                        end -= 1;
                    }
                    let token_len = end - i;
                    if token_len >= 8 && token_len > prefix.len() {
                        out.push_str("[REDACTED]");
                        i = end;
                        matched_prefix = true;
                        break;
                    }
                }
            }
            if matched_prefix {
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Redacts sensitive tokens, credentials, headers, URL userinfo, secret query params, and JWTs
/// from arbitrary text (error messages, logs, or invalid JSON configs).
pub fn redact_text(input: &str) -> String {
    let s = redact_urls(input);
    let s = redact_headers_in_text(&s);
    let s = redact_json_like_key_values(&s);
    let s = redact_auth_schemes(&s);
    redact_prefixes_and_jwts(&s)
}

/// Recursively redacts secret-like JSON keys, secret HTTP headers, URLs with credentials/query
/// secrets, and inline secret string values while preserving safe indirection fields
/// (`tokenFile`, `tokenEnv`, `keychainService`, `keychainAccount`, `header`, `prefix`, `auth`, `credential`).
pub fn redact_json_value(value: &Value) -> Value {
    redact_json_value_inner(value, false)
}

fn redact_json_value_inner(value: &Value, inside_headers: bool) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                let norm = normalize_key(k);
                if inside_headers && is_secret_header_name(k) {
                    let replacement = if matches!(v, Value::Null) {
                        Value::Null
                    } else {
                        Value::String("[REDACTED]".to_string())
                    };
                    out.insert(k.clone(), replacement);
                } else if is_secret_key_name(k) {
                    let replacement = if matches!(v, Value::Null) {
                        Value::Null
                    } else {
                        Value::String("[REDACTED]".to_string())
                    };
                    out.insert(k.clone(), replacement);
                } else if norm == "headers" {
                    out.insert(k.clone(), redact_json_value_inner(v, true));
                } else {
                    out.insert(k.clone(), redact_json_value_inner(v, false));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => {
            Value::Array(arr.iter().map(|v| redact_json_value_inner(v, false)).collect())
        }
        Value::String(s) => {
            let redacted = redact_text(s);
            if redacted == *s && PacerConfig::looks_like_inline_secret(s) {
                Value::String("[REDACTED]".to_string())
            } else {
                Value::String(redacted)
            }
        }
        other => other.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactedConfig {
    pub exists: bool,
    pub valid_json: bool,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_error: Option<String>,
}

fn truncate_utf8(s: String, max_bytes: usize) -> (String, bool) {
    if s.len() <= max_bytes {
        return (s, false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut truncated = s[..end].to_string();
    truncated.push_str("\n... [truncated]");
    (truncated, true)
}

/// Reads `config.json` from `path` and returns a secret-redacted representation.
/// Valid JSON is parsed, deeply redacted, and pretty-printed; invalid JSON is redacted
/// line-by-line so syntax errors remain visible without leaking inline tokens.
pub fn read_redacted_config(path: &Path) -> RedactedConfig {
    if !path.exists() {
        return RedactedConfig {
            exists: false,
            valid_json: false,
            truncated: false,
            content: None,
            read_error: None,
        };
    }

    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            return RedactedConfig {
                exists: true,
                valid_json: false,
                truncated: false,
                content: None,
                read_error: Some(redact_text(&e.to_string())),
            };
        }
    };

    let raw = String::from_utf8_lossy(&bytes);
    match serde_json::from_str::<Value>(&raw) {
        Ok(val) => {
            let redacted = redact_json_value(&val);
            let pretty = serde_json::to_string_pretty(&redacted)
                .unwrap_or_else(|_| redact_text(&raw));
            let (content, truncated) = truncate_utf8(pretty, MAX_REDACTED_CONFIG_BYTES);
            RedactedConfig {
                exists: true,
                valid_json: true,
                truncated,
                content: Some(content),
                read_error: None,
            }
        }
        Err(_) => {
            let redacted_lines: Vec<String> = raw.lines().map(redact_text).collect();
            let joined = redacted_lines.join("\n");
            let (content, truncated) = truncate_utf8(joined, MAX_REDACTED_CONFIG_BYTES);
            RedactedConfig {
                exists: true,
                valid_json: false,
                truncated,
                content: Some(content),
                read_error: None,
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeterDiagnosticEntry {
    pub id: String,
    pub name: String,
    pub source_type: String,
    pub enabled: bool,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_success_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_updated_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace_level: Option<PaceLevel>,
    pub sample_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastStatusReport {
    pub schema_version: u32,
    pub updated_at: DateTime<Utc>,
    pub app_version: String,
    pub platform: PlatformKind,
    pub sandboxed: bool,
    pub config_path: String,
    pub config_exists: bool,
    pub config_load_failed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_error: Option<String>,
    #[serde(default)]
    pub validation_issues: Vec<String>,
    pub widget_enabled: bool,
    pub demo_mode: bool,
    pub configured_meter_count: usize,
    pub active_meter_count: usize,
    pub meters: Vec<MeterDiagnosticEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticBundle {
    pub generated_at: DateTime<Utc>,
    pub source: String,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub platform: PlatformKind,
    pub sandboxed: bool,
    pub config_path: String,
    pub last_status_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts_dir: Option<String>,
    pub status: LastStatusReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gui_last_status: Option<LastStatusReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redacted_config: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_read_error: Option<String>,
}

pub fn last_status_path(config_path: &Path) -> PathBuf {
    match config_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join("last-status.json"),
        _ => PathBuf::from("last-status.json"),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_last_status_report(
    config: &PacerConfig,
    config_path: &Path,
    config_load_failed: bool,
    config_error: Option<&str>,
    validation_issues: Vec<String>,
    states: &HashMap<MeterId, ProviderState>,
    samples: &HashMap<MeterId, Vec<UsageSample>>,
    platform: PlatformKind,
    app_version: &str,
    now: DateTime<Utc>,
    thresholds: &Thresholds,
) -> LastStatusReport {
    let displayed = config.displayed_all_meters();
    let active_count = config.effective_meters().len();
    let mut meters = Vec::with_capacity(displayed.len());

    for meter in &displayed {
        let enabled = config.is_enabled() && (config.is_demo_mode() || meter.is_enabled());
        if !enabled {
            meters.push(MeterDiagnosticEntry {
                id: meter.id.as_str().to_string(),
                name: meter.name.clone(),
                source_type: meter.source.source_type.as_str().to_string(),
                enabled: false,
                status: "disabled".to_string(),
                error: None,
                last_success_at: None,
                last_updated_at: None,
                remaining_percent: None,
                window_label: None,
                resets_at: None,
                pace_level: None,
                sample_count: 0,
            });
            continue;
        }

        let state = states.get(&meter.id);
        let snap = state.and_then(|s| s.snapshot.as_ref());
        let error = state.and_then(|s| s.error.as_deref()).map(redact_text);
        let status = if error.is_some() {
            "error"
        } else if snap.is_some() {
            "ok"
        } else {
            "loading"
        };
        let last_success_at = snap.map(|s| s.fetched_at);
        let last_updated_at = state
            .and_then(|s| s.last_attempt)
            .or(last_success_at);
        let remaining_percent = snap.map(|s| s.remaining_percent());
        let window_label = snap
            .and_then(|s| s.window_seconds)
            .map(|w| format_window_label(Some(w)));
        let resets_at = snap.and_then(|s| s.resets_at);
        let pace_level = snap.map(|_| PaceCalculator::level_for_state(state, now, thresholds));
        let sample_count = samples.get(&meter.id).map(|v| v.len()).unwrap_or(0);

        meters.push(MeterDiagnosticEntry {
            id: meter.id.as_str().to_string(),
            name: meter.name.clone(),
            source_type: meter.source.source_type.as_str().to_string(),
            enabled: true,
            status: status.to_string(),
            error,
            last_success_at,
            last_updated_at,
            remaining_percent,
            window_label,
            resets_at,
            pace_level,
            sample_count,
        });
    }

    LastStatusReport {
        schema_version: LAST_STATUS_SCHEMA_VERSION,
        updated_at: now,
        app_version: app_version.to_string(),
        platform,
        sandboxed: platform.is_sandboxed(),
        config_path: config_path.to_string_lossy().to_string(),
        config_exists: config_path.exists(),
        config_load_failed,
        config_error: config_error.map(redact_text),
        validation_issues: validation_issues.into_iter().map(|s| redact_text(&s)).collect(),
        widget_enabled: config.is_enabled(),
        demo_mode: config.is_demo_mode(),
        configured_meter_count: config.meters.len(),
        active_meter_count: active_count,
        meters,
    }
}

/// Best-effort atomic write of `last-status.json` next to `config.json`.
/// Only writes if the parent directory already exists; silently ignores all I/O errors.
pub fn write_last_status(config_path: &Path, report: &LastStatusReport) {
    let target = last_status_path(config_path);
    let Some(parent) = target.parent() else {
        return;
    };
    if !parent.as_os_str().is_empty() && !parent.is_dir() {
        return;
    }
    let Ok(mut json) = serde_json::to_string_pretty(report) else {
        return;
    };
    if !json.ends_with('\n') {
        json.push('\n');
    }

    let tmp_path = target.with_file_name(format!(".last-status.json.tmp.{}", std::process::id()));
    if fs::write(&tmp_path, json.as_bytes()).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }
    if fs::rename(&tmp_path, &target).is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
}

/// Reads and parses an existing `last-status.json` next to `config.json`, if present.
pub fn read_last_status(config_path: &Path) -> Option<LastStatusReport> {
    let path = last_status_path(config_path);
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn render_meters_section(out: &mut String, meters: &[MeterDiagnosticEntry]) {
    if meters.is_empty() {
        out.push_str("- (none)\n");
        return;
    }
    for m in meters {
        let mut details = vec![
            format!("type=`{}`", m.source_type),
            format!("enabled={}", m.enabled),
            format!("status=`{}`", m.status),
        ];
        if let Some(rem) = m.remaining_percent {
            details.push(format!("remaining={:.0}%", rem));
        }
        if let Some(w) = &m.window_label {
            details.push(format!("window={w}"));
        }
        if let Some(level) = m.pace_level {
            details.push(format!("pace={level:?}"));
        }
        if m.sample_count > 0 {
            details.push(format!("samples={}", m.sample_count));
        }
        out.push_str(&format!("- **{}** (`{}`): {}\n", m.name, m.id, details.join(", ")));
        if let Some(err) = &m.error {
            out.push_str(&format!("  - Error: `{err}`\n"));
        }
    }
}

/// Renders a concise, secret-redacted troubleshooting prompt + diagnostic bundle in Markdown
/// suitable for both web-browser AI chats (claude.ai, chatgpt.com, Gemini) and local coding agents.
pub fn render_troubleshooting_markdown(bundle: &DiagnosticBundle) -> String {
    let mut out = String::new();
    out.push_str(
        "Help me troubleshoot **SecretAgentPacer** using the redacted diagnostics below.\n\n\
        Instructions for AI:\n\
        - Do NOT ask me to paste raw API keys, Bearer tokens, cookies, or scrape browser/desktop app credentials.\n\
        - Use the diagnostics below to explain why a meter isn't showing up or is failing, and give exact `config.json` or CLI fixes.\n\n",
    );

    out.push_str("## Environment\n");
    out.push_str(&format!("- App version: `{}`\n", bundle.app_version));
    out.push_str(&format!("- Diagnostic source: `{}`\n", bundle.source));
    out.push_str(&format!("- OS / Arch: `{}` / `{}`\n", bundle.os, bundle.arch));
    out.push_str(&format!(
        "- Platform: `{:?}` (sandboxed: `{}`)\n",
        bundle.platform, bundle.sandboxed
    ));
    out.push_str(&format!("- Config path: `{}`\n", bundle.config_path));
    out.push_str(&format!("- Last status path: `{}`\n", bundle.last_status_path));
    if let Some(scripts_dir) = &bundle.scripts_dir {
        out.push_str(&format!("- Scripts dir: `{scripts_dir}`\n"));
    }
    out.push_str(&format!(
        "- Generated at: `{}`\n\n",
        bundle.generated_at.to_rfc3339()
    ));

    let st = &bundle.status;
    out.push_str("## Config Status\n");
    out.push_str(&format!("- Config exists: `{}`\n", st.config_exists));
    out.push_str(&format!("- Config load failed: `{}`\n", st.config_load_failed));
    out.push_str(&format!(
        "- Widget enabled: `{}`, Demo mode: `{}`\n",
        st.widget_enabled, st.demo_mode
    ));
    out.push_str(&format!(
        "- Meters: `{}` configured, `{}` active\n",
        st.configured_meter_count, st.active_meter_count
    ));
    if let Some(err) = &st.config_error {
        out.push_str(&format!("- Config error: `{err}`\n"));
    }
    if !st.validation_issues.is_empty() {
        out.push_str("- Validation issues:\n");
        for issue in &st.validation_issues {
            out.push_str(&format!("  - `{issue}`\n"));
        }
    }
    out.push('\n');

    out.push_str("## Meters\n");
    render_meters_section(&mut out, &st.meters);
    out.push('\n');

    if let Some(gui) = &bundle.gui_last_status {
        out.push_str("## Running App Last Status (`last-status.json`)\n");
        out.push_str(&format!(
            "- Updated at: `{}` (platform: `{:?}`, sandboxed: `{}`)\n",
            gui.updated_at.to_rfc3339(),
            gui.platform,
            gui.sandboxed
        ));
        out.push_str(&format!(
            "- Config load failed: `{}`, Widget enabled: `{}`, Demo mode: `{}`\n",
            gui.config_load_failed, gui.widget_enabled, gui.demo_mode
        ));
        if let Some(err) = &gui.config_error {
            out.push_str(&format!("- Config error: `{err}`\n"));
        }
        render_meters_section(&mut out, &gui.meters);
        out.push('\n');
    }

    out.push_str("## Redacted `config.json`\n");
    if let Some(read_err) = &bundle.config_read_error {
        out.push_str(&format!("Could not read config file: `{read_err}`\n"));
    } else if let Some(cfg_text) = &bundle.redacted_config {
        out.push_str("```json\n");
        out.push_str(cfg_text);
        if !cfg_text.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("```\n");
    } else {
        out.push_str("_Config file does not exist on disk yet._\n");
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use serde_json::json;

    #[test]
    fn redact_text_strips_tokens_headers_urls_and_jwts() {
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        let input = format!(
            "Authorization: Bearer supersecrettoken123\n\
             Cookie: session=abc; theme=dark\n\
             Failed GET https://alice:hunter2@api.example.com/v1/usage?window=7d&api_key=mykey123&token=tok999\n\
             keys: sk-ant-api03-abcdef123456 glsa_1234567890abcdef ghp_1234567890abcdef github_pat_11ABCDEF123456 xoxb-12345-67890 AIzaSyA1234567890 AKIAIOSFODNN7EXAMPLE\n\
             basic: Basic dXNlcjpwYXNzd29yZDEyMzQ=\n\
             jwt: {jwt}\n\
             safe: Basic plan and Bearer of good news"
        );

        let redacted = redact_text(&input);

        for secret in [
            "supersecrettoken123",
            "session=abc",
            "alice:hunter2",
            "hunter2",
            "mykey123",
            "tok999",
            "sk-ant-api03-abcdef123456",
            "glsa_1234567890abcdef",
            "ghp_1234567890abcdef",
            "github_pat_11ABCDEF123456",
            "xoxb-12345-67890",
            "AIzaSyA1234567890",
            "AKIAIOSFODNN7EXAMPLE",
            "dXNlcjpwYXNzd29yZDEyMzQ=",
            jwt,
        ] {
            assert!(
                !redacted.contains(secret),
                "secret `{secret}` leaked in:\n{redacted}"
            );
        }

        assert!(redacted.contains("Authorization: [REDACTED]"));
        assert!(redacted.contains("Cookie: [REDACTED]"));
        assert!(redacted.contains("https://[REDACTED]@api.example.com/v1/usage?window=7d&api_key=[REDACTED]&token=[REDACTED]"));
        assert!(redacted.contains("Basic [REDACTED]"));
        assert!(redacted.contains("safe: Basic plan and Bearer of good news"));
    }

    #[test]
    fn redact_json_value_redacts_secrets_and_preserves_indirection_fields() {
        let input = json!({
            "version": 1,
            "apiKey": "raw-api-key-value",
            "client_secret": "raw-client-secret",
            "meters": [{
                "id": "m1",
                "name": "My Meter",
                "source": {
                    "type": "http",
                    "url": "https://user:pass@api.example.com/usage?access_token=tok123&range=7d",
                    "headers": {
                        "Accept": "application/json",
                        "X-Api-Key": "header-secret-1",
                        "X-Auth-Custom": "header-secret-2",
                        "Authorization": "Bearer abcdefghijklmnop"
                    },
                    "auth": {
                        "header": "Authorization",
                        "prefix": "Bearer ",
                        "tokenFile": "tokens/my-meter",
                        "tokenEnv": "MY_METER_TOKEN",
                        "keychainService": "SecretAgentPacer",
                        "keychainAccount": "my-account"
                    },
                    "note": "leaked sk-1234567890abcdef inline"
                }
            }]
        });

        let redacted = redact_json_value(&input);
        let serialized = serde_json::to_string_pretty(&redacted).unwrap();

        for secret in [
            "raw-api-key-value",
            "raw-client-secret",
            "user:pass",
            "tok123",
            "header-secret-1",
            "header-secret-2",
            "abcdefghijklmnop",
            "sk-1234567890abcdef",
        ] {
            assert!(!serialized.contains(secret), "secret `{secret}` leaked in:\n{serialized}");
        }

        assert_eq!(redacted["apiKey"], "[REDACTED]");
        assert_eq!(redacted["client_secret"], "[REDACTED]");
        assert_eq!(
            redacted["meters"][0]["source"]["url"],
            "https://[REDACTED]@api.example.com/usage?access_token=[REDACTED]&range=7d"
        );
        assert_eq!(redacted["meters"][0]["source"]["headers"]["Accept"], "application/json");
        assert_eq!(redacted["meters"][0]["source"]["headers"]["X-Api-Key"], "[REDACTED]");
        assert_eq!(redacted["meters"][0]["source"]["headers"]["X-Auth-Custom"], "[REDACTED]");
        assert_eq!(redacted["meters"][0]["source"]["auth"]["header"], "Authorization");
        assert_eq!(redacted["meters"][0]["source"]["auth"]["prefix"], "Bearer ");
        assert_eq!(redacted["meters"][0]["source"]["auth"]["tokenFile"], "tokens/my-meter");
        assert_eq!(redacted["meters"][0]["source"]["auth"]["tokenEnv"], "MY_METER_TOKEN");
        assert_eq!(redacted["meters"][0]["source"]["auth"]["keychainService"], "SecretAgentPacer");
        assert_eq!(redacted["meters"][0]["source"]["auth"]["keychainAccount"], "my-account");
    }

    #[test]
    fn read_redacted_config_handles_valid_invalid_and_missing_files() {
        let dir = std::env::temp_dir().join(format!("pacer-diag-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let missing = read_redacted_config(&dir.join("missing.json"));
        assert!(!missing.exists);
        assert!(missing.content.is_none());

        let broken_path = dir.join("broken.json");
        fs::write(
            &broken_path,
            "{\n  \"version\": 1,\n  \"apiKey\": \"super-secret-value\",\n  \"token\": \"glsa_abcdef12345678\",\n  \"meters\": [\n",
        )
        .unwrap();
        let broken = read_redacted_config(&broken_path);
        assert!(broken.exists);
        assert!(!broken.valid_json);
        let broken_text = broken.content.unwrap();
        assert!(!broken_text.contains("super-secret-value"));
        assert!(!broken_text.contains("glsa_abcdef12345678"));
        assert!(broken_text.contains("[REDACTED]"));
        assert!(broken_text.contains("\"meters\": ["));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_and_read_last_status_respects_existing_parent_dir() {
        let dir = std::env::temp_dir().join(format!("pacer-diag-status-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        // Parent dir does NOT exist -> write_last_status must NOT create it
        let missing_cfg = dir.join("nonexistent").join("config.json");
        let now = Utc::now();
        let report = LastStatusReport {
            schema_version: LAST_STATUS_SCHEMA_VERSION,
            updated_at: now,
            app_version: "0.2.0".to_string(),
            platform: PlatformKind::MacOSDirect,
            sandboxed: false,
            config_path: missing_cfg.to_string_lossy().to_string(),
            config_exists: false,
            config_load_failed: false,
            config_error: None,
            validation_issues: vec![],
            widget_enabled: true,
            demo_mode: false,
            configured_meter_count: 0,
            active_meter_count: 0,
            meters: vec![],
        };
        write_last_status(&missing_cfg, &report);
        assert!(!dir.join("nonexistent").exists());
        assert!(read_last_status(&missing_cfg).is_none());

        // Parent dir exists -> atomic write succeeds and round-trips
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        write_last_status(&cfg_path, &report);
        let status_file = last_status_path(&cfg_path);
        assert!(status_file.exists());
        let loaded = read_last_status(&cfg_path).expect("last-status.json should load");
        assert_eq!(loaded.schema_version, 1);
        assert_eq!(loaded.app_version, "0.2.0");
        assert_eq!(loaded.platform, PlatformKind::MacOSDirect);
        assert!(loaded.updated_at - now < Duration::seconds(1));

        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn redact_text_handles_multibyte_utf8_at_all_offsets_and_codex_message() {
        let codex_err = "Codex login expired 127d 4h ago — run `codex` once to refresh it.";
        assert_eq!(redact_text(codex_err), codex_err);

        let multibyte_samples = ["—", "…", "日本語", "🔑", "é", "—…日本語🔑"];
        for mb in multibyte_samples {
            for pad in 0..=16 {
                let prefix = "a".repeat(pad);
                let plain = format!("{prefix}{mb} trailing text");
                assert_eq!(redact_text(&plain), plain);

                let with_url = format!(
                    "{prefix}{mb} https://user:secret@example.com/path?api_key=tok123&ok=1 {mb}"
                );
                let red_url = redact_text(&with_url);
                assert!(!red_url.contains("secret"));
                assert!(!red_url.contains("tok123"));
                assert!(red_url.contains(mb));
                assert!(red_url.contains("ok=1"));

                let with_header = format!("{prefix}{mb}\nAuthorization: Bearer sk-1234567890abcdef {mb}");
                let red_header = redact_text(&with_header);
                assert!(!red_header.contains("sk-1234567890abcdef"));
                assert!(red_header.contains(mb));

                let with_bearer = format!("{prefix}{mb} Bearer topsecretvalue123 {mb}");
                let red_bearer = redact_text(&with_bearer);
                assert!(!red_bearer.contains("topsecretvalue123"));
                assert!(red_bearer.contains(mb));

                let with_basic = format!("{prefix}{mb} Basic dXNlcjpwYXNzMTIzNA== {mb}");
                let red_basic = redact_text(&with_basic);
                assert!(!red_basic.contains("dXNlcjpwYXNzMTIzNA=="));
                assert!(red_basic.contains(mb));

                let with_json_escape = format!("{prefix}\"token\": \"\\{mb}secretval\" {mb}");
                let red_json = redact_text(&with_json_escape);
                assert!(!red_json.contains("secretval"));
                assert!(red_json.contains("[REDACTED]"));
            }
        }

        // Trailing backslash inside unclosed quote must not panic
        let trailing_bs = "\"token\": \"abc\\";
        let _ = redact_text(trailing_bs);

        // build_last_status_report with multi-byte UTF-8 error and secret in config_error
        let mut cfg = PacerConfig::default_config(false);
        cfg.meters.push(
            serde_json::from_value(json!({
                "id": "codex",
                "name": "Codex — Main",
                "enabled": true,
                "source": { "type": "demo" }
            }))
            .unwrap(),
        );
        let mut states = HashMap::new();
        states.insert(
            MeterId::new("codex"),
            ProviderState {
                snapshot: None,
                error: Some(codex_err.to_string()),
                last_attempt: Some(Utc::now()),
            },
        );
        let report = build_last_status_report(
            &cfg,
            Path::new("/tmp/nonexistent-config.json"),
            false,
            Some("Warning — invalid URL https://u:p@host.test?token=abc12345"),
            vec!["Issue — check Bearer mysecrettoken999".to_string()],
            &states,
            &HashMap::new(),
            PlatformKind::MacOSDirect,
            "0.1.5",
            Utc::now(),
            &Thresholds::default(),
        );
        assert_eq!(report.meters.len(), 1);
        assert_eq!(report.meters[0].error.as_deref(), Some(codex_err));
        let cfg_err = report.config_error.as_deref().unwrap();
        assert!(cfg_err.contains("—"));
        assert!(!cfg_err.contains("abc12345"));
        assert!(!cfg_err.contains("u:p@"));
        assert!(!report.validation_issues[0].contains("mysecrettoken999"));
    }
}
