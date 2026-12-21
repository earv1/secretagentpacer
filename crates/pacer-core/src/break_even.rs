use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::models::{UsageSample, UsageSnapshot};
use crate::thresholds::Thresholds;

/// A point in normalized burn-down coordinates:
/// `x` in `0..=1` (0 = window start, 1 = reset),
/// `y` in `0..=1` (0 = empty / 0% remaining, 1 = full / 100% remaining).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakEvenPoint {
    pub x: f64,
    pub y: f64,
}

pub type GraphPoint = BreakEvenPoint;

impl BreakEvenPoint {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Pure geometry model for a service's break-even burn-down pace graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakEvenGraph {
    pub remaining_percent: Double,
    pub used_percent: Double,
    pub elapsed_fraction: Option<f64>,
    pub break_even_remaining_percent: Option<f64>,
    pub surplus_percent: Option<f64>,
    pub is_depleted: bool,
    pub is_window_ended: bool,
    pub is_finished: bool,
    pub measured_points: Vec<BreakEvenPoint>,
    pub current_point: Option<BreakEvenPoint>,
    pub average_rate_per_window: Option<f64>,
    pub average_line_start: Option<BreakEvenPoint>,
    pub average_line_end: Option<BreakEvenPoint>,
    pub projection_start_point: Option<BreakEvenPoint>,
    pub projected_end_point: Option<BreakEvenPoint>,
    pub depletes_before_reset: bool,
    pub projected_remaining_percent: Option<f64>,
    pub hits_zero_at: Option<DateTime<Utc>>,
    pub sample_interval_seconds: Option<f64>,
}

type Double = f64;

impl BreakEvenGraph {
    pub const MEASUREMENT_INTERVAL_SECONDS: f64 = 1800.0;

    pub fn has_timeline(&self) -> bool {
        self.current_point.is_some()
    }

    pub fn make(
        snapshot: &UsageSnapshot,
        samples: &[UsageSample],
        now: DateTime<Utc>,
        thresholds: &Thresholds,
    ) -> Self {
        let used = snapshot.used_percent;
        let remaining = (100.0 - used).clamp(0.0, 100.0);
        let is_depleted = used >= 100.0;

        let (Some(window), Some(reset)) = (snapshot.window_seconds.filter(|w| *w > 0.0), snapshot.resets_at) else {
            return Self {
                remaining_percent: remaining,
                used_percent: used,
                elapsed_fraction: None,
                break_even_remaining_percent: None,
                surplus_percent: None,
                is_depleted,
                is_window_ended: false,
                is_finished: is_depleted,
                measured_points: Vec::new(),
                current_point: None,
                average_rate_per_window: None,
                average_line_start: None,
                average_line_end: None,
                projection_start_point: None,
                projected_end_point: None,
                depletes_before_reset: false,
                projected_remaining_percent: None,
                hits_zero_at: None,
                sample_interval_seconds: None,
            };
        };

        let window_start = reset - Duration::milliseconds((window * 1000.0).round() as i64);
        let elapsed = (now - window_start).num_milliseconds() as f64 / 1000.0;
        let elapsed_frac = (elapsed / window).clamp(0.0, 1.0);
        let is_window_ended = elapsed_frac >= 1.0;
        let is_finished = is_depleted || is_window_ended;
        let break_even_remaining = (1.0 - elapsed_frac) * 100.0;

        let min_ts = window_start - Duration::seconds(300);
        let max_ts = reset + Duration::seconds(300);
        let mut sorted_samples: Vec<UsageSample> = samples
            .iter()
            .filter(|s| s.timestamp >= min_ts && s.timestamp <= max_ts)
            .cloned()
            .collect();
        sorted_samples.sort_by_key(|s| s.timestamp);

        let bucket_interval = if window >= Self::MEASUREMENT_INTERVAL_SECONDS * 2.0 {
            Self::MEASUREMENT_INTERVAL_SECONDS
        } else {
            0.0
        };
        let bucketed_samples = if bucket_interval > 0.0 {
            Self::bucket_samples(&sorted_samples, window_start, bucket_interval)
        } else {
            sorted_samples
        };

        let mut points: Vec<BreakEvenPoint> = bucketed_samples
            .iter()
            .map(|sample| {
                let x = (secs_since(sample.timestamp, window_start) / window).clamp(0.0, 1.0);
                let y = ((100.0 - sample.used_percent) / 100.0).clamp(0.0, 1.0);
                BreakEvenPoint::new(x, y)
            })
            .collect();

        if is_depleted {
            if let Some(first_zero_idx) = points.iter().position(|p| p.y <= 0.0) {
                points.truncate(first_zero_idx + 1);
            } else {
                let finish_time = snapshot.observed_at.min(now);
                let finish_x = (secs_since(finish_time, window_start) / window).clamp(0.0, 1.0);
                let finish_pt = BreakEvenPoint::new(finish_x, 0.0);
                if let Some(last) = points.last_mut() {
                    if (last.x - finish_pt.x).abs() < 1e-4 {
                        *last = finish_pt;
                    } else {
                        points.push(finish_pt);
                    }
                } else {
                    points.push(finish_pt);
                }
            }
        } else {
            let current_y = remaining / 100.0;
            let obs_time = snapshot.observed_at.min(now);
            let cur_x = (secs_since(obs_time, window_start) / window).clamp(0.0, 1.0);
            if points.is_empty() {
                points.push(BreakEvenPoint::new(cur_x, current_y));
            } else {
                let last_pt = *points.last().unwrap();
                let latest_sample_time = bucketed_samples.last().map(|s| s.timestamp);
                let should_append_current = if let Some(latest) = latest_sample_time {
                    obs_time > latest + Duration::seconds(1) || (last_pt.y - current_y).abs() > 1e-3
                } else {
                    true
                };
                if should_append_current {
                    let cur_pt = BreakEvenPoint::new(cur_x.max(last_pt.x), current_y);
                    let same_bucket = if bucket_interval > 0.0 {
                        if let Some(latest) = latest_sample_time {
                            let cur_bucket = (secs_since(obs_time, window_start) / bucket_interval).floor() as i64;
                            let last_bucket = (secs_since(latest, window_start) / bucket_interval).floor() as i64;
                            cur_bucket == last_bucket
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if same_bucket || (last_pt.x - cur_pt.x).abs() < 1e-4 {
                        *points.last_mut().unwrap() = cur_pt;
                    } else {
                        points.push(cur_pt);
                    }
                }
            }
        }

        let current = *points.last().unwrap();

        let (average_rate, average_start, average_end) = if is_depleted && points.len() <= 1 {
            (None, None, None)
        } else {
            let m = fit_average_rate(&points, thresholds.min_elapsed_fraction);
            let end_x = current.x;
            let avg_end = if m > 0.0 && (1.0 - m * end_x) < 0.0 {
                let x_zero = (1.0 / m).clamp(0.0, end_x);
                BreakEvenPoint::new(x_zero, 0.0)
            } else {
                BreakEvenPoint::new(end_x, (1.0 - m * end_x).clamp(0.0, 1.0))
            };
            (Some(m), Some(BreakEvenPoint::new(0.0, 1.0)), Some(avg_end))
        };

        let sample_interval_seconds = if bucket_interval > 0.0 {
            Some(bucket_interval)
        } else {
            None
        };

        if is_finished {
            return Self {
                remaining_percent: remaining,
                used_percent: used,
                elapsed_fraction: Some(elapsed_frac),
                break_even_remaining_percent: Some(break_even_remaining),
                surplus_percent: None,
                is_depleted,
                is_window_ended,
                is_finished: true,
                measured_points: points,
                current_point: Some(current),
                average_rate_per_window: average_rate,
                average_line_start: average_start,
                average_line_end: average_end,
                projection_start_point: None,
                projected_end_point: None,
                depletes_before_reset: false,
                projected_remaining_percent: None,
                hits_zero_at: None,
                sample_interval_seconds,
            };
        }

        let surplus = remaining - break_even_remaining;
        let m = average_rate.unwrap_or(0.0);

        let projection_start: Option<BreakEvenPoint>;
        let projected_end: Option<BreakEvenPoint>;
        let depletes: bool;
        let projected_remaining: Option<f64>;
        let hits_zero: Option<DateTime<Utc>>;

        if m <= 1.0 {
            projection_start = Some(average_end.unwrap_or(current));
            let proj_rem = ((1.0 - m) * 100.0).clamp(0.0, 100.0);
            projected_end = Some(BreakEvenPoint::new(1.0, proj_rem / 100.0));
            depletes = false;
            projected_remaining = Some(proj_rem);
            hits_zero = None;
        } else {
            let raw_x_zero = 1.0 / m;
            if raw_x_zero > current.x {
                projection_start = Some(average_end.unwrap_or(current));
                let x_zero = raw_x_zero.clamp(current.x, 1.0);
                projected_end = Some(BreakEvenPoint::new(x_zero, 0.0));
                depletes = true;
                projected_remaining = Some(0.0);
                let hit_date = window_start + Duration::milliseconds((x_zero * window * 1000.0).round() as i64);
                hits_zero = if hit_date > now && hit_date < reset {
                    Some(hit_date)
                } else {
                    None
                };
            } else {
                projection_start = Some(current);
                let fallback_m = (1.0 - current.y) / current.x.max(thresholds.min_elapsed_fraction);
                if fallback_m <= 1.0 {
                    let proj_rem = ((1.0 - fallback_m) * 100.0).clamp(0.0, 100.0);
                    projected_end = Some(BreakEvenPoint::new(1.0, proj_rem / 100.0));
                    depletes = false;
                    projected_remaining = Some(proj_rem);
                    hits_zero = None;
                } else {
                    let x_zero = (1.0 / fallback_m).clamp(current.x, 1.0);
                    projected_end = Some(BreakEvenPoint::new(x_zero, 0.0));
                    depletes = true;
                    projected_remaining = Some(0.0);
                    let hit_date = window_start + Duration::milliseconds((x_zero * window * 1000.0).round() as i64);
                    hits_zero = if hit_date > now && hit_date < reset {
                        Some(hit_date)
                    } else {
                        None
                    };
                }
            }
        }

        Self {
            remaining_percent: remaining,
            used_percent: used,
            elapsed_fraction: Some(elapsed_frac),
            break_even_remaining_percent: Some(break_even_remaining),
            surplus_percent: Some(surplus),
            is_depleted: false,
            is_window_ended: false,
            is_finished: false,
            measured_points: points,
            current_point: Some(current),
            average_rate_per_window: average_rate,
            average_line_start: average_start,
            average_line_end: average_end,
            projection_start_point: projection_start,
            projected_end_point: projected_end,
            depletes_before_reset: depletes,
            projected_remaining_percent: projected_remaining,
            hits_zero_at: hits_zero,
            sample_interval_seconds,
        }
    }

    pub fn bucket_samples(
        sorted_samples: &[UsageSample],
        window_start: DateTime<Utc>,
        interval: f64,
    ) -> Vec<UsageSample> {
        if interval <= 0.0 || sorted_samples.len() <= 1 {
            return sorted_samples.to_vec();
        }
        let mut result: Vec<(i64, UsageSample)> = Vec::with_capacity(sorted_samples.len());
        for sample in sorted_samples {
            let bucket = (secs_since(sample.timestamp, window_start) / interval).floor() as i64;
            let len = result.len();
            if let Some(last) = result.last_mut() {
                if last.1.used_percent >= 100.0 && sample.used_percent >= 100.0 {
                    continue;
                }
                if sample.used_percent >= 100.0 {
                    if last.0 == bucket && last.1.used_percent < 100.0 && len > 1 {
                        *last = (bucket, sample.clone());
                    } else {
                        result.push((bucket, sample.clone()));
                    }
                    continue;
                }
                if bucket == last.0 {
                    *last = (bucket, sample.clone());
                } else {
                    result.push((bucket, sample.clone()));
                }
            } else {
                result.push((bucket, sample.clone()));
            }
        }
        result.into_iter().map(|(_, s)| s).collect()
    }
}

fn fit_average_rate(points: &[BreakEvenPoint], min_elapsed_fraction: f64) -> f64 {
    if points.is_empty() {
        return 0.0;
    }
    let min_frac = min_elapsed_fraction.max(1e-6);
    if points.len() == 1 {
        let p = points[0];
        return (1.0 - p.y) / p.x.max(min_frac);
    }

    let max_x = points.iter().map(|p| p.x).fold(0.0_f64, f64::max);
    let clamp_x = max_x < min_frac;

    let mut num = 0.0;
    let mut den = 0.0;
    for p in points {
        let x = if clamp_x { p.x.max(min_frac) } else { p.x };
        num += x * (1.0 - p.y);
        den += x * x;
    }
    if den <= 0.0 {
        return 0.0;
    }
    (num / den).max(0.0)
}

fn secs_since(ts: DateTime<Utc>, base: DateTime<Utc>) -> f64 {
    (ts - base).num_milliseconds() as f64 / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MeterId;

    #[test]
    fn break_even_on_pace_and_depletion_projection() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let window = 7.0 * 86_400.0;
        let reset = now + Duration::seconds((window * 0.5) as i64);

        // On pace: 50% used at 50% elapsed
        let snap_on_pace = UsageSnapshot {
            meter_id: MeterId::claude(),
            used_percent: 50.0,
            window_seconds: Some(window),
            window_inferred: false,
            resets_at: Some(reset),
            detail: None,
            source: "test".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others: Vec::new(),
            historical_samples: Vec::new(),
        };
        let g = BreakEvenGraph::make(&snap_on_pace, &[], now, &Thresholds::default());
        assert!(!g.is_finished);
        assert!(!g.depletes_before_reset);
        assert!((g.projected_remaining_percent.unwrap() - 0.0).abs() < 0.01);

        // Heavy burn: 80% used at 50% elapsed -> depletes before reset
        let mut snap_heavy = snap_on_pace;
        snap_heavy.used_percent = 80.0;
        let g2 = BreakEvenGraph::make(&snap_heavy, &[], now, &Thresholds::default());
        assert!(g2.depletes_before_reset);
        assert_eq!(g2.projected_end_point.unwrap().y, 0.0);
        assert!(g2.projected_end_point.unwrap().x < 1.0);
        assert!(g2.hits_zero_at.is_some());
    }

    #[test]
    fn buckets_samples_into_30_minute_intervals_keeping_latest_and_first_depletion() {
        let start = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let samples = vec![
            UsageSample::new(start + Duration::seconds(60), 10.0),
            UsageSample::new(start + Duration::seconds(600), 15.0),
            UsageSample::new(start + Duration::seconds(1900), 30.0),
            UsageSample::new(start + Duration::seconds(3700), 100.0),
            UsageSample::new(start + Duration::seconds(5500), 100.0),
        ];
        let bucketed = BreakEvenGraph::bucket_samples(&samples, start, 1800.0);
        assert_eq!(bucketed.len(), 3);
        assert_eq!(bucketed[0].used_percent, 15.0);
        assert_eq!(bucketed[1].used_percent, 30.0);
        assert_eq!(bucketed[2].used_percent, 100.0);
    }
}
