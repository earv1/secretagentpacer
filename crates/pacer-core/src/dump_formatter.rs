use chrono::{DateTime, SecondsFormat, Utc};

use crate::config::MeterConfig;
use crate::format::format_window_label;
use crate::models::{ProviderState, UsageSnapshot};
use crate::pace::{PaceCalculator, PaceLevel};
use crate::thresholds::Thresholds;

pub struct DumpFormatter;

impl DumpFormatter {
    pub fn line(
        meter: &MeterConfig,
        result: Result<&UsageSnapshot, &str>,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
    ) -> String {
        match result {
            Ok(s) => {
                let pace = PaceCalculator::pace_for_snapshot(s, now, thresholds);
                let state = ProviderState {
                    snapshot: Some(s.clone()),
                    error: None,
                    last_attempt: None,
                };
                let level = PaceCalculator::level_for_state(Some(&state), now, thresholds);
                let level_str = match level {
                    PaceLevel::Unknown => "unknown",
                    PaceLevel::Ok => "ok",
                    PaceLevel::Amber => "amber",
                    PaceLevel::Red => "red",
                };
                let resets = s
                    .resets_at
                    .map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true))
                    .unwrap_or_else(|| "-".to_string());
                let projected = pace
                    .projected_percent
                    .map(|p| format!("{p:.1}%"))
                    .unwrap_or_else(|| "-".to_string());
                let hits100 = pace
                    .hits100_at
                    .map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true))
                    .unwrap_or_else(|| "-".to_string());
                let others: String = s
                    .others
                    .iter()
                    .map(|o| format!("{}:{}%", o.label, o.used_percent as i64))
                    .collect::<Vec<_>>()
                    .join(",");
                let inferred = if s.window_inferred { "(inferred)" } else { "" };
                format!(
                    "{}  used={:.1}%  window={}{}  resets={}  projected={}  level={}  hits100={}  detail={}  source={}  note={}  others={}",
                    meter.id.as_str(),
                    s.used_percent,
                    format_window_label(s.window_seconds),
                    inferred,
                    resets,
                    projected,
                    level_str,
                    hits100,
                    s.detail.as_deref().unwrap_or("-"),
                    s.source,
                    s.note.as_deref().unwrap_or("-"),
                    others
                )
            }
            Err(message) => format!("{}  error={}", meter.id.as_str(), message),
        }
    }

    pub fn disabled_line(meter: &MeterConfig) -> String {
        format!("{}  disabled", meter.id.as_str())
    }
}
