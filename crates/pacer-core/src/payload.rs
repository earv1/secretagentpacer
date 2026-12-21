use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::json_helpers::{epoch_or_iso, value_as_f64, value_as_string};
use crate::models::{MeterId, UsageSample, UsageSnapshot, UsageWindow, WindowSecondsLimit};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{0}")]
pub struct PayloadError(pub String);

pub struct PacerPayload;

impl PacerPayload {
    pub fn parse(
        data: &[u8],
        meter_id: &MeterId,
        default_source: &str,
        now: DateTime<Utc>,
    ) -> Result<UsageSnapshot, PayloadError> {
        let root: Value = serde_json::from_slice(data)
            .map_err(|e| PayloadError(format!("Meter \"{}\": invalid JSON ({e})", meter_id.as_str())))?;
        let obj = root.as_object().ok_or_else(|| {
            PayloadError(format!("Meter \"{}\": response is not a JSON object", meter_id.as_str()))
        })?;
        Self::parse_object(obj, meter_id, default_source, now)
    }

    pub fn parse_object(
        root: &Map<String, Value>,
        meter_id: &MeterId,
        default_source: &str,
        now: DateTime<Utc>,
    ) -> Result<UsageSnapshot, PayloadError> {
        let used_percent = extract_used_percent(root).ok_or_else(|| {
            PayloadError(format!(
                "Payload for \"{}\" must include usedPercent, remainingPercent, or used + limit",
                meter_id.as_str()
            ))
        })?;

        if !used_percent.is_finite() {
            return Err(PayloadError(format!(
                "Payload for \"{}\" has non-finite usedPercent",
                meter_id.as_str()
            )));
        }

        let window_seconds = value_as_f64(root.get("windowSeconds").or_else(|| root.get("window_seconds")));
        let resets_at = epoch_or_iso(root.get("resetsAt").or_else(|| root.get("resets_at")));
        let observed_at = epoch_or_iso(root.get("observedAt").or_else(|| root.get("observed_at"))).unwrap_or(now);
        let detail = value_as_string(root.get("detail"));
        let source = value_as_string(root.get("source")).unwrap_or_else(|| default_source.to_string());
        let note = value_as_string(root.get("note"));

        let mut others = Vec::new();
        if let Some(raw_others) = root.get("others").and_then(|v| v.as_array()) {
            for entry in raw_others {
                let Some(obj) = entry.as_object() else { continue };
                let Some(label) = value_as_string(obj.get("label")) else { continue };
                let Some(other_used) = extract_used_percent(obj) else { continue };
                if !other_used.is_finite() {
                    continue;
                }
                let other_reset = epoch_or_iso(obj.get("resetsAt").or_else(|| obj.get("resets_at")));
                others.push(UsageWindow::new(label, other_used, other_reset));
            }
        }

        let mut history = Vec::new();
        if let Some(raw_history) = root.get("history").and_then(|v| v.as_array()) {
            for entry in raw_history {
                let Some(obj) = entry.as_object() else { continue };
                let Some(ts) = epoch_or_iso(
                    obj.get("timestamp")
                        .or_else(|| obj.get("ts"))
                        .or_else(|| obj.get("time")),
                ) else {
                    continue;
                };
                let Some(sample_used) = extract_used_percent(obj) else { continue };
                if !sample_used.is_finite() {
                    continue;
                }
                history.push(UsageSample::new(ts, sample_used));
            }
        }

        Ok(UsageSnapshot {
            meter_id: meter_id.clone(),
            used_percent,
            window_seconds: WindowSecondsLimit::validated(window_seconds),
            window_inferred: false,
            resets_at,
            detail,
            source,
            note,
            observed_at,
            fetched_at: now,
            others,
            historical_samples: history,
        })
    }
}

fn extract_used_percent(obj: &Map<String, Value>) -> Option<f64> {
    if let Some(u) = value_as_f64(obj.get("usedPercent").or_else(|| obj.get("used_percent"))) {
        return Some(u);
    }
    if let Some(rem) = value_as_f64(
        obj.get("remainingPercent")
            .or_else(|| obj.get("remaining_percent")),
    ) {
        return Some(100.0 - rem);
    }
    if let (Some(used), Some(limit)) = (value_as_f64(obj.get("used")), value_as_f64(obj.get("limit"))) {
        if limit > 0.0 {
            return Some((used / limit) * 100.0);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universal_payload_parses_used_remaining_and_ratio() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();

        let direct_json = br#"{
          "usedPercent": 42.5,
          "windowSeconds": 604800,
          "resetsAt": "2027-01-20T00:00:00Z",
          "detail": "Pro Weekly",
          "others": [
            { "label": "5h", "remainingPercent": 80 }
          ],
          "history": [
            { "timestamp": 1799990000, "usedPercent": 35.0 },
            { "timestamp": 1799995000, "remainingPercent": 60.0 }
          ]
        }"#;
        let snap1 = PacerPayload::parse(direct_json, &MeterId::from("m1"), "file", now).unwrap();
        assert!((snap1.used_percent - 42.5).abs() < 0.001);
        assert_eq!(snap1.window_seconds, Some(604_800.0));
        assert_eq!(snap1.others[0].used_percent, 20.0);
        assert_eq!(snap1.historical_samples.len(), 2);
        assert!((snap1.historical_samples[1].used_percent - 40.0).abs() < 0.001);

        let ratio_json = br#"{"used": 37.5, "limit": 150, "windowSeconds": 86400}"#;
        let snap2 = PacerPayload::parse(ratio_json, &MeterId::from("m2"), "http", now).unwrap();
        assert!((snap2.used_percent - 25.0).abs() < 0.001);

        let rem_json = br#"{"remainingPercent": 65}"#;
        let snap3 = PacerPayload::parse(rem_json, &MeterId::from("m3"), "cmd", now).unwrap();
        assert!((snap3.used_percent - 35.0).abs() < 0.001);
    }

    #[test]
    fn drops_huge_and_overlong_window_seconds() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        for window in ["1e300", "999999999999", "31622401"] {
            let json = format!("{{\"usedPercent\": 10, \"windowSeconds\": {window}}}");
            let snap = PacerPayload::parse(json.as_bytes(), &MeterId::from("m"), "file", now).unwrap();
            assert_eq!(snap.window_seconds, None, "windowSeconds {window} should be dropped");
        }
        let ok = PacerPayload::parse(
            br#"{"usedPercent": 10, "windowSeconds": 604800}"#,
            &MeterId::from("m"),
            "file",
            now,
        )
        .unwrap();
        assert_eq!(ok.window_seconds, Some(604_800.0));
    }
}
