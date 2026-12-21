use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value};

use crate::config::{MeterConfig, MeterSourceConfig, MeterSourceType, PacerConfig};
use crate::models::MeterId;

pub struct SampleMeterTemplate;

impl SampleMeterTemplate {
    pub const METER_ID: &'static str = "sample";
    pub const METER_NAME: &'static str = "Sample File Meter";
    pub const RELATIVE_FEED_PATH: &'static str = "feeds/sample-meter.json";

    pub fn meter_config() -> MeterConfig {
        let mut src = MeterSourceConfig::new(MeterSourceType::File);
        src.path = Some(Self::RELATIVE_FEED_PATH.to_string());
        MeterConfig {
            id: MeterId::new(Self::METER_ID),
            name: Self::METER_NAME.to_string(),
            enabled: Some(true),
            source: src,
        }
    }

    pub fn upserting_sample_meter(config: &PacerConfig) -> PacerConfig {
        config
            .upserting_meter(Self::meter_config())
            .with_demo_mode(false)
    }

    pub fn payload_json(now: DateTime<Utc>) -> Result<String, serde_json::Error> {
        let window_seconds: i64 = 7 * 86_400; // 604800 (7d)
        let resets_at = now + Duration::seconds((3.5 * 86_400.0) as i64);
        let five_hour_reset = now + Duration::seconds((3.2 * 3600.0) as i64);

        let history_points: &[(i64, f64)] = &[
            (36, 14.0),
            (32, 17.5),
            (28, 20.0),
            (24, 23.5),
            (20, 26.0),
            (16, 29.5),
            (12, 33.0),
            (8, 36.0),
            (4, 39.5),
            (0, 42.0),
        ];

        let history: Vec<Value> = history_points
            .iter()
            .map(|(hours_ago, used_percent)| {
                let ts = now - Duration::hours(*hours_ago);
                json!({
                    "timestamp": ts.to_rfc3339_opts(SecondsFormat::Secs, true),
                    "usedPercent": used_percent
                })
            })
            .collect();

        let payload = json!({
            "usedPercent": 42.0,
            "windowSeconds": window_seconds,
            "resetsAt": resets_at.to_rfc3339_opts(SecondsFormat::Secs, true),
            "detail": "Edit usedPercent in feeds/sample-meter.json and save to see live updates",
            "source": "sample-file",
            "others": [
                {
                    "label": "5h",
                    "usedPercent": 28.0,
                    "resetsAt": five_hour_reset.to_rfc3339_opts(SecondsFormat::Secs, true)
                }
            ],
            "history": history
        });

        let mut out = serde_json::to_string_pretty(&payload)?;
        if !out.ends_with('\n') {
            out.push('\n');
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboarding::OnboardingState;

    #[test]
    fn upsert_validates_and_is_idempotent() {
        let base = PacerConfig::default_config(true).with_demo_mode(true);
        let once = SampleMeterTemplate::upserting_sample_meter(&base);
        assert!(!once.is_demo_mode());
        assert_eq!(once.meters.len(), 1);
        assert_eq!(once.meters[0].id.as_str(), "sample");
        assert!(once.validate(false).is_empty());
        assert!(once.validate(true).is_empty());
        assert_eq!(OnboardingState::from_config(&once), OnboardingState::Configured);

        let modified = once.with_meter_enabled(false, &MeterId::new(SampleMeterTemplate::METER_ID));
        let twice = SampleMeterTemplate::upserting_sample_meter(&modified);
        assert_eq!(twice, once);
    }

    #[test]
    fn payload_json_contains_expected_fields() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let json_str = SampleMeterTemplate::payload_json(now).unwrap();
        let val: Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(val["usedPercent"], 42.0);
        assert_eq!(val["windowSeconds"], 604_800);
        assert_eq!(val["history"].as_array().unwrap().len(), 10);
        assert_eq!(val["others"][0]["label"], "5h");
    }
}
