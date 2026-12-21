use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};

use crate::models::{MeterId, UsageSample, UsageSnapshot, UsageWindow};

use super::{ProviderError, UsageProvider};

pub struct DemoProvider {
    pub meter_id: MeterId,
    pub profile: String,
}

impl DemoProvider {
    pub fn new(meter_id: impl Into<MeterId>, profile: impl Into<String>) -> Self {
        Self {
            meter_id: meter_id.into(),
            profile: profile.into(),
        }
    }

    pub fn snapshot(meter_id: &MeterId, profile: &str, now: DateTime<Utc>) -> UsageSnapshot {
        let p = Self::new(meter_id.clone(), profile.to_string());
        match profile {
            "ahead" => p.make_sprint_ahead(now),
            "heavy" => p.make_heavy_budget(now),
            _ => p.make_weekly_on_pace(now),
        }
    }

    fn make_weekly_on_pace(&self, now: DateTime<Utc>) -> UsageSnapshot {
        let window = 7.0 * 86_400.0;
        let elapsed = 4.2 * 86_400.0;
        let start = now - Duration::milliseconds((elapsed * 1000.0) as i64);
        let reset = start + Duration::milliseconds((window * 1000.0) as i64);
        let samples = generate_curve(start, now, 3600.0 * 3.0, 56.0, 2.2);
        let used = samples.last().map(|s| s.used_percent).unwrap_or(56.0);
        UsageSnapshot {
            meter_id: self.meter_id.clone(),
            used_percent: used,
            window_seconds: Some(window),
            window_inferred: false,
            resets_at: Some(reset),
            detail: Some("Max plan".to_string()),
            source: "demo".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others: vec![
                UsageWindow::new(
                    "5h",
                    24.0,
                    Some(now + Duration::milliseconds((2.5 * 3600.0 * 1000.0) as i64)),
                ),
                UsageWindow::new("7d Opus", 38.0, Some(reset)),
            ],
            historical_samples: samples,
        }
    }

    fn make_sprint_ahead(&self, now: DateTime<Utc>) -> UsageSnapshot {
        let window = 7.0 * 86_400.0;
        let elapsed = 3.1 * 86_400.0;
        let start = now - Duration::milliseconds((elapsed * 1000.0) as i64);
        let reset = start + Duration::milliseconds((window * 1000.0) as i64);
        let samples = generate_curve(start, now, 3600.0 * 3.0, 26.0, 1.5);
        let used = samples.last().map(|s| s.used_percent).unwrap_or(26.0);
        UsageSnapshot {
            meter_id: self.meter_id.clone(),
            used_percent: used,
            window_seconds: Some(window),
            window_inferred: false,
            resets_at: Some(reset),
            detail: Some("Pro".to_string()),
            source: "demo".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others: vec![UsageWindow::new(
                "5h",
                12.0,
                Some(now + Duration::hours(4)),
            )],
            historical_samples: samples,
        }
    }

    fn make_heavy_budget(&self, now: DateTime<Utc>) -> UsageSnapshot {
        let window = 7.0 * 86_400.0;
        let elapsed = 3.2 * 86_400.0;
        let start = now - Duration::milliseconds((elapsed * 1000.0) as i64);
        let reset = start + Duration::milliseconds((window * 1000.0) as i64);
        let samples = generate_curve(start, now, 3600.0 * 3.0, 72.0, 3.0);
        let used = samples.last().map(|s| s.used_percent).unwrap_or(72.0);
        UsageSnapshot {
            meter_id: self.meter_id.clone(),
            used_percent: used,
            window_seconds: Some(window),
            window_inferred: false,
            resets_at: Some(reset),
            detail: Some("$200/wk cap".to_string()),
            source: "demo".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others: vec![UsageWindow::new(
                "Daily",
                64.0,
                Some(now + Duration::hours(9)),
            )],
            historical_samples: samples,
        }
    }
}

fn generate_curve(
    start: DateTime<Utc>,
    now: DateTime<Utc>,
    step_secs: f64,
    target_used: f64,
    wobble: f64,
) -> Vec<UsageSample> {
    let elapsed_secs = (now - start).num_milliseconds() as f64 / 1000.0;
    let span = elapsed_secs.max(step_secs);
    let count = ((span / step_secs) as usize).max(2);
    let mut samples = Vec::with_capacity(count);
    let mut prev = 0.0_f64;
    for i in 1..=count {
        let frac = (i as f64) / (count as f64);
        let ts = start + Duration::milliseconds((span * frac * 1000.0) as i64);
        let raw = target_used * frac.powf(0.92) + ((i as f64) * 1.3).sin() * wobble * (1.0 - frac);
        let monotonic = raw.min(target_used).max(prev).min(100.0);
        prev = monotonic;
        samples.push(UsageSample::new(ts, (monotonic * 10.0).round() / 10.0));
    }
    if let Some(last) = samples.last_mut() {
        *last = UsageSample::new(now, target_used);
    }
    samples
}

#[async_trait]
impl UsageProvider for DemoProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        Ok(Self::snapshot(&self.meter_id, &self.profile, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn demo_provider_generates_rich_curves() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        for profile in ["onPace", "ahead", "heavy"] {
            let p = DemoProvider::new(format!("demo-{profile}"), profile);
            let snap = p.fetch(now).await.unwrap();
            assert_eq!(snap.source, "demo");
            assert_eq!(snap.window_seconds, Some(604_800.0));
            assert!(snap.historical_samples.len() > 20);
        }
    }
}
