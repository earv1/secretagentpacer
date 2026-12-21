use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::models::{ProviderState, UsageSnapshot};
use crate::thresholds::Thresholds;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaceLevel {
    Unknown,
    Ok,
    Amber,
    Red,
}

impl PaceLevel {
    pub fn severity(self) -> u8 {
        match self {
            PaceLevel::Unknown => 0,
            PaceLevel::Ok => 1,
            PaceLevel::Amber => 2,
            PaceLevel::Red => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_fraction: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hits100_at: Option<DateTime<Utc>>,
}

pub struct PaceCalculator;

impl PaceCalculator {
    pub fn pace(
        used_percent: f64,
        window_seconds: Option<f64>,
        resets_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
    ) -> Pace {
        let Some(w) = window_seconds.filter(|w| w.is_finite() && *w > 0.0) else {
            return Pace::default();
        };
        let Some(reset) = resets_at else {
            return Pace::default();
        };

        let window_start = reset - Duration::milliseconds((w * 1000.0).round() as i64);
        let elapsed = (now - window_start).num_milliseconds() as f64 / 1000.0;
        let frac = 1.0_f64.min(thresholds.min_elapsed_fraction.max(elapsed / w));
        let projected = used_percent / frac;

        let mut hits = None;
        if used_percent > 0.0 && used_percent < 100.0 && elapsed > 0.0 {
            let extra_seconds = (100.0 - used_percent) * elapsed / used_percent;
            if extra_seconds.is_finite() && extra_seconds <= 366.0 * 86_400.0 {
                let d = now + Duration::milliseconds((extra_seconds * 1000.0).round() as i64);
                if d < reset {
                    hits = Some(d);
                }
            }
        }

        Pace {
            elapsed_fraction: Some(frac),
            projected_percent: Some(projected),
            hits100_at: hits,
        }
    }

    pub fn pace_for_snapshot(
        snapshot: &UsageSnapshot,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
    ) -> Pace {
        Self::pace(
            snapshot.used_percent,
            snapshot.window_seconds,
            snapshot.resets_at,
            now,
            thresholds,
        )
    }

    pub fn level(used_percent: f64, projected_percent: Option<f64>, thresholds: &Thresholds) -> PaceLevel {
        if used_percent >= thresholds.red_used {
            return PaceLevel::Red;
        }
        let p = projected_percent.unwrap_or(used_percent);
        if p > thresholds.red_projected && projected_percent.is_some() {
            return PaceLevel::Red;
        }
        if p >= thresholds.amber_projected {
            return PaceLevel::Amber;
        }
        PaceLevel::Ok
    }

    /// Grey (`Unknown`) if there is no data, the last fetch failed, the data is stale, or the window has already reset.
    pub fn level_for_state(
        state: Option<&ProviderState>,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
    ) -> PaceLevel {
        let Some(state) = state else {
            return PaceLevel::Unknown;
        };
        let Some(s) = state.snapshot.as_ref() else {
            return PaceLevel::Unknown;
        };
        if state.error.is_some() {
            return PaceLevel::Unknown;
        }
        let age_seconds = (now - s.fetched_at).num_milliseconds() as f64 / 1000.0;
        if age_seconds > thresholds.stale_after {
            return PaceLevel::Unknown;
        }
        if let Some(r) = s.resets_at {
            if r <= now {
                return PaceLevel::Unknown;
            }
        }
        let p = Self::pace_for_snapshot(s, now, thresholds);
        Self::level(s.used_percent, p.projected_percent, thresholds)
    }

    pub fn severity(snapshot: &UsageSnapshot, now: DateTime<Utc>, thresholds: &Thresholds) -> f64 {
        let p = Self::pace_for_snapshot(snapshot, now, thresholds);
        snapshot
            .used_percent
            .max(p.projected_percent.unwrap_or(snapshot.used_percent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_thresholds_amber_up_to_100_and_red_above_100() {
        let t = Thresholds::default();
        assert_eq!(t.amber_projected, 60.0);
        assert_eq!(t.red_projected, 100.0);
        assert_eq!(PaceCalculator::level(30.0, Some(55.0), &t), PaceLevel::Ok);
        assert_eq!(PaceCalculator::level(40.0, Some(81.0), &t), PaceLevel::Amber);
        assert_eq!(PaceCalculator::level(50.0, Some(100.0), &t), PaceLevel::Amber);
        assert_eq!(PaceCalculator::level(55.0, Some(112.0), &t), PaceLevel::Red);
        assert_eq!(PaceCalculator::level(92.0, Some(95.0), &t), PaceLevel::Red);
    }

    #[test]
    fn level_for_state_handles_missing_error_stale_and_reset() {
        let t = Thresholds::default();
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        assert_eq!(PaceCalculator::level_for_state(None, now, &t), PaceLevel::Unknown);

        let snap = UsageSnapshot {
            meter_id: "claude".into(),
            used_percent: 25.0,
            window_seconds: Some(18_000.0),
            window_inferred: false,
            resets_at: Some(now + Duration::seconds(9_000)),
            detail: None,
            source: "http".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others: vec![],
            historical_samples: vec![],
        };

        let ok_state = ProviderState {
            snapshot: Some(snap.clone()),
            error: None,
            last_attempt: Some(now),
        };
        assert_eq!(PaceCalculator::level_for_state(Some(&ok_state), now, &t), PaceLevel::Ok);

        let err_state = ProviderState {
            snapshot: Some(snap.clone()),
            error: Some("boom".to_string()),
            last_attempt: Some(now),
        };
        assert_eq!(PaceCalculator::level_for_state(Some(&err_state), now, &t), PaceLevel::Unknown);

        let stale_state = ProviderState {
            snapshot: Some(UsageSnapshot {
                fetched_at: now - Duration::seconds(1801),
                ..snap.clone()
            }),
            error: None,
            last_attempt: Some(now),
        };
        assert_eq!(PaceCalculator::level_for_state(Some(&stale_state), now, &t), PaceLevel::Unknown);

        let reset_state = ProviderState {
            snapshot: Some(UsageSnapshot {
                resets_at: Some(now),
                ..snap
            }),
            error: None,
            last_attempt: Some(now),
        };
        assert_eq!(PaceCalculator::level_for_state(Some(&reset_state), now, &t), PaceLevel::Unknown);
    }
}
