use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::json_helpers::{epoch_or_iso, parse_iso8601, value_as_f64, value_as_string};
use crate::models::{MeterId, UsageSnapshot, UsageWindow};
use crate::providers::ProviderError;

pub const CLAUDE_WEEK_SECONDS: f64 = 604_800.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeCredentials {
    pub access_token: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub subscription_type: Option<String>,
}

pub struct ClaudeParser;

impl ClaudeParser {
    pub fn parse_credentials(data: &[u8]) -> Result<ClaudeCredentials, ProviderError> {
        let root: Value = serde_json::from_slice(data)
            .map_err(|e| ProviderError::ParseError(format!("Claude credentials: invalid JSON ({e})")))?;
        let obj = root
            .as_object()
            .ok_or_else(|| ProviderError::ParseError("Claude credentials: expected JSON object".to_string()))?;
        let oauth = obj
            .get("claudeAiOauth")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                ProviderError::AuthMissing(
                    "Claude credentials have no claudeAiOauth.accessToken — log in with `claude`".to_string(),
                )
            })?;
        let access_token = value_as_string(oauth.get("accessToken")).ok_or_else(|| {
            ProviderError::AuthMissing(
                "Claude credentials have no claudeAiOauth.accessToken — log in with `claude`".to_string(),
            )
        })?;
        Ok(ClaudeCredentials {
            access_token,
            expires_at: epoch_or_iso(oauth.get("expiresAt")),
            subscription_type: value_as_string(oauth.get("subscriptionType")),
        })
    }

    pub fn parse_usage(
        data: &[u8],
        meter_id: &MeterId,
        now: DateTime<Utc>,
    ) -> Result<UsageSnapshot, ProviderError> {
        let root: Value = serde_json::from_slice(data)
            .map_err(|e| ProviderError::ParseError(format!("Claude usage: invalid JSON ({e})")))?;
        let obj = root
            .as_object()
            .ok_or_else(|| ProviderError::ParseError("Claude usage: expected JSON object".to_string()))?;

        let week = obj
            .get("seven_day")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                ProviderError::ParseError("Claude usage response has no seven_day window".to_string())
            })?;
        let used = value_as_f64(week.get("utilization")).ok_or_else(|| {
            ProviderError::ParseError("Claude usage response has no seven_day window".to_string())
        })?;
        let resets_at = value_as_string(week.get("resets_at")).and_then(|s| parse_iso8601(&s));

        let extras = [
            ("five_hour", "5h"),
            ("seven_day_opus", "7d Opus"),
            ("seven_day_sonnet", "7d Sonnet"),
            ("seven_day_oauth_apps", "7d OAuth apps"),
        ];
        let mut others = Vec::new();
        for (key, label) in extras {
            let Some(w) = obj.get(key).and_then(Value::as_object) else {
                continue;
            };
            let Some(u) = value_as_f64(w.get("utilization")) else {
                continue;
            };
            let reset = value_as_string(w.get("resets_at")).and_then(|s| parse_iso8601(&s));
            others.push(UsageWindow::new(label, u, reset));
        }

        Ok(UsageSnapshot {
            meter_id: meter_id.clone(),
            used_percent: used,
            window_seconds: Some(CLAUDE_WEEK_SECONDS),
            window_inferred: false,
            resets_at,
            detail: None,
            source: "live".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others,
            historical_samples: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_parser_parses_credentials_and_usage() {
        let cred_json = br#"{
            "claudeAiOauth": {
                "accessToken": "tok-abc",
                "expiresAt": 1800000000000,
                "subscriptionType": "max"
            }
        }"#;
        let creds = ClaudeParser::parse_credentials(cred_json).unwrap();
        assert_eq!(creds.access_token, "tok-abc");
        assert_eq!(creds.subscription_type.as_deref(), Some("max"));
        assert!(creds.expires_at.is_some());

        let usage_json = br#"{
            "five_hour": { "utilization": 18.0, "resets_at": "2027-01-20T05:00:00Z" },
            "seven_day": { "utilization": 42.5, "resets_at": "2027-01-25T00:00:00Z" },
            "seven_day_sonnet": { "utilization": 11.0, "resets_at": "2027-01-25T00:00:00Z" }
        }"#;
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let snap = ClaudeParser::parse_usage(usage_json, &MeterId::claude(), now).unwrap();
        assert!((snap.used_percent - 42.5).abs() < 0.01);
        assert_eq!(snap.window_seconds, Some(604_800.0));
        assert_eq!(snap.others.len(), 2);
        assert_eq!(snap.others[0].label, "5h");
        assert_eq!(snap.others[1].label, "7d Sonnet");
    }
}
