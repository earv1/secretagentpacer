use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::format::format_window_label;
use crate::json_helpers::{epoch_or_iso, parse_iso8601, value_as_f64, value_as_string};
use crate::models::{MeterId, UsageSnapshot, UsageWindow};
use crate::providers::ProviderError;

pub const CODEX_WEEK_SECONDS: f64 = 604_800.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexAuth {
    pub access_token: String,
    pub account_id: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy)]
struct ParsedWindow {
    seconds: f64,
    used: f64,
    reset: Option<DateTime<Utc>>,
}

pub struct CodexParser;

impl CodexParser {
    pub fn parse_auth(data: &[u8]) -> Result<CodexAuth, ProviderError> {
        let root: Value = serde_json::from_slice(data)
            .map_err(|e| ProviderError::ParseError(format!("Codex auth: invalid JSON ({e})")))?;
        let obj = root
            .as_object()
            .ok_or_else(|| ProviderError::ParseError("Codex auth: expected JSON object".to_string()))?;
        let tokens = obj
            .get("tokens")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                ProviderError::AuthMissing(
                    "Codex auth.json has no ChatGPT access token — run `codex login`".to_string(),
                )
            })?;
        let access_token = value_as_string(tokens.get("access_token")).ok_or_else(|| {
            ProviderError::AuthMissing(
                "Codex auth.json has no ChatGPT access token — run `codex login`".to_string(),
            )
        })?;
        let account_id = value_as_string(tokens.get("account_id"));
        let expires_at = Self::jwt_expiry(&access_token);
        Ok(CodexAuth {
            access_token,
            account_id,
            expires_at,
        })
    }

    pub fn jwt_expiry(jwt: &str) -> Option<DateTime<Utc>> {
        let parts: Vec<&str> = jwt.split('.').collect();
        if parts.len() < 2 {
            return None;
        }
        let payload_b64 = parts[1].trim_end_matches('=');
        let decoded = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
        let obj: Value = serde_json::from_slice(&decoded).ok()?;
        epoch_or_iso(obj.get("exp"))
    }

    fn pick_window(mut windows: Vec<ParsedWindow>) -> (ParsedWindow, Vec<ParsedWindow>) {
        if let Some(idx) = windows
            .iter()
            .position(|w| (w.seconds - CODEX_WEEK_SECONDS).abs() < f64::EPSILON)
        {
            let chosen = windows.remove(idx);
            return (chosen, windows);
        }
        let max_idx = windows
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.seconds.total_cmp(&b.seconds))
            .map(|(i, _)| i)
            .unwrap_or(0);
        let chosen = windows.remove(max_idx);
        (chosen, windows)
    }

    pub fn parse_wham_usage(
        data: &[u8],
        meter_id: &MeterId,
        now: DateTime<Utc>,
    ) -> Result<UsageSnapshot, ProviderError> {
        let root: Value = serde_json::from_slice(data)
            .map_err(|e| ProviderError::ParseError(format!("Codex usage: invalid JSON ({e})")))?;
        let obj = root
            .as_object()
            .ok_or_else(|| ProviderError::ParseError("Codex usage: expected JSON object".to_string()))?;
        let rate_limit = obj.get("rate_limit").and_then(Value::as_object);

        let mut windows = Vec::new();
        for key in ["primary_window", "secondary_window"] {
            let Some(w) = rate_limit.and_then(|rl| rl.get(key)).and_then(Value::as_object) else {
                continue;
            };
            let Some(used) = value_as_f64(w.get("used_percent")) else {
                continue;
            };
            let Some(seconds) = value_as_f64(w.get("limit_window_seconds")) else {
                continue;
            };
            let reset = epoch_or_iso(w.get("reset_at")).or_else(|| {
                value_as_f64(w.get("reset_after_seconds"))
                    .map(|secs| now + Duration::milliseconds((secs * 1000.0) as i64))
            });
            windows.push(ParsedWindow {
                seconds,
                used,
                reset,
            });
        }

        if windows.is_empty() {
            return Err(ProviderError::ParseError(
                "Codex usage response has no rate-limit windows".to_string(),
            ));
        }

        let (chosen, rest) = Self::pick_window(windows);
        let others = rest
            .into_iter()
            .map(|w| UsageWindow::new(format_window_label(Some(w.seconds)), w.used, w.reset))
            .collect();
        let detail = value_as_string(obj.get("plan_type")).map(|p| format!("plan: {p}"));

        Ok(UsageSnapshot {
            meter_id: meter_id.clone(),
            used_percent: chosen.used,
            window_seconds: Some(chosen.seconds),
            window_inferred: false,
            resets_at: chosen.reset,
            detail,
            source: "live".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others,
            historical_samples: Vec::new(),
        })
    }

    pub fn parse_session_line(
        line: &str,
        meter_id: &MeterId,
        fetched_at: DateTime<Utc>,
    ) -> Option<UsageSnapshot> {
        if !line.contains("\"rate_limits\":{") {
            return None;
        }
        let obj: Value = serde_json::from_str(line).ok()?;
        let payload = obj.get("payload")?.as_object()?;
        let rate_limits = payload.get("rate_limits")?.as_object()?;

        let mut windows = Vec::new();
        for key in ["primary", "secondary"] {
            let Some(w) = rate_limits.get(key).and_then(Value::as_object) else {
                continue;
            };
            let Some(used) = value_as_f64(w.get("used_percent")) else {
                continue;
            };
            let Some(minutes) = value_as_f64(w.get("window_minutes")) else {
                continue;
            };
            windows.push(ParsedWindow {
                seconds: minutes * 60.0,
                used,
                reset: epoch_or_iso(w.get("resets_at")),
            });
        }

        if windows.is_empty() {
            return None;
        }

        let (chosen, rest) = Self::pick_window(windows);
        let others = rest
            .into_iter()
            .map(|w| UsageWindow::new(format_window_label(Some(w.seconds)), w.used, w.reset))
            .collect();
        let observed_at = value_as_string(obj.get("timestamp"))
            .and_then(|s| parse_iso8601(&s))
            .unwrap_or(fetched_at);
        let detail = value_as_string(rate_limits.get("plan_type")).map(|p| format!("plan: {p}"));

        Some(UsageSnapshot {
            meter_id: meter_id.clone(),
            used_percent: chosen.used,
            window_seconds: Some(chosen.seconds),
            window_inferred: false,
            resets_at: chosen.reset,
            detail,
            source: "session log".to_string(),
            note: None,
            observed_at,
            fetched_at,
            others,
            historical_samples: Vec::new(),
        })
    }

    pub fn parse_session_log(
        text: &str,
        meter_id: &MeterId,
        fetched_at: DateTime<Utc>,
    ) -> Option<UsageSnapshot> {
        for line in text.lines().rev() {
            if line.is_empty() {
                continue;
            }
            if let Some(snap) = Self::parse_session_line(line, meter_id, fetched_at) {
                return Some(snap);
            }
        }
        None
    }

    pub fn latest_session_snapshot(
        sessions_dir: &Path,
        meter_id: &MeterId,
        fetched_at: DateTime<Utc>,
        max_files: usize,
    ) -> Option<UsageSnapshot> {
        let mut files = Vec::new();
        collect_jsonl_files(sessions_dir, &mut files);
        files.sort_by(|a, b| b.1.cmp(&a.1));
        for (path, _) in files.into_iter().take(max_files) {
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(snap) = Self::parse_session_log(&text, meter_id, fetched_at) {
                return Some(snap);
            }
        }
        None
    }
}

fn collect_jsonl_files(dir: &Path, out: &mut Vec<(PathBuf, SystemTime)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.starts_with('.') {
                continue;
            }
        }
        if path.is_dir() {
            collect_jsonl_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((path, mtime));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_parser_parses_wham_and_session_log() {
        let wham = br#"{
            "plan_type": "pro",
            "rate_limit": {
                "primary_window": {
                    "used_percent": 14.0,
                    "limit_window_seconds": 18000,
                    "reset_after_seconds": 3600
                },
                "secondary_window": {
                    "used_percent": 39.5,
                    "limit_window_seconds": 604800,
                    "reset_at": 1800500000
                }
            }
        }"#;
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let snap = CodexParser::parse_wham_usage(wham, &MeterId::codex(), now).unwrap();
        assert!((snap.used_percent - 39.5).abs() < 0.01);
        assert_eq!(snap.window_seconds, Some(604_800.0));
        assert_eq!(snap.detail.as_deref(), Some("plan: pro"));
        assert_eq!(snap.others.len(), 1);
        assert_eq!(snap.others[0].label, "5h");

        let log = r#"{"type":"event_msg","payload":{"type":"agent_message"}}
{"timestamp":"2027-01-15T12:00:00Z","payload":{"rate_limits":{"plan_type":"plus","primary":{"used_percent":22.0,"window_minutes":300,"resets_at":1800010000},"secondary":{"used_percent":51.0,"window_minutes":10080,"resets_at":1800500000}}}}"#;
        let session_snap = CodexParser::parse_session_log(log, &MeterId::codex(), now).unwrap();
        assert!((session_snap.used_percent - 51.0).abs() < 0.01);
        assert_eq!(session_snap.source, "session log");
        assert_eq!(session_snap.detail.as_deref(), Some("plan: plus"));
    }

    #[test]
    fn codex_parser_decodes_jwt_expiry() {
        let payload = URL_SAFE_NO_PAD.encode(br#"{"sub":"u1","exp":1800000000}"#);
        let jwt = format!("header.{payload}.sig");
        let auth_json = format!(
            r#"{{"tokens":{{"access_token":"{jwt}","account_id":"acct-1"}}}}"#
        );
        let auth = CodexParser::parse_auth(auth_json.as_bytes()).unwrap();
        assert_eq!(auth.account_id.as_deref(), Some("acct-1"));
        assert_eq!(
            auth.expires_at,
            Some(DateTime::from_timestamp(1_800_000_000, 0).unwrap())
        );
    }
}
