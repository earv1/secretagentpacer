use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

/// Identifier for a configured meter (e.g. "claude", "codex", "openrouter", "team-budget").
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MeterId(pub String);

impl MeterId {
    pub const CLAUDE: &'static str = "claude";
    pub const CODEX: &'static str = "codex";
    pub const DEMO_A: &'static str = "demo-a";
    pub const DEMO_B: &'static str = "demo-b";
    pub const SAMPLE_FILE: &'static str = "sample-file";

    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn claude() -> Self {
        Self(Self::CLAUDE.to_string())
    }

    pub fn codex() -> Self {
        Self(Self::CODEX.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MeterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for MeterId {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl From<String> for MeterId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{0}")]
pub struct SimpleProviderError(pub String);

/// A single recorded usage measurement at a point in time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSample {
    pub timestamp: DateTime<Utc>,
    pub used_percent: f64,
}

impl UsageSample {
    pub fn new(timestamp: DateTime<Utc>, used_percent: f64) -> Self {
        Self {
            timestamp,
            used_percent,
        }
    }
}

/// A secondary window/bucket shown as an extra line under the burn-down graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub label: String,
    pub used_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<DateTime<Utc>>,
}

impl UsageWindow {
    pub fn new(label: impl Into<String>, used_percent: f64, resets_at: Option<DateTime<Utc>>) -> Self {
        Self {
            label: label.into(),
            used_percent,
            resets_at,
        }
    }

    pub fn remaining_percent(&self) -> f64 {
        (100.0 - self.used_percent).clamp(0.0, 100.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSnapshot {
    #[serde(rename = "meterID")]
    pub meter_id: MeterId,
    pub used_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_seconds: Option<f64>,
    #[serde(default)]
    pub window_inferred: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub observed_at: DateTime<Utc>,
    pub fetched_at: DateTime<Utc>,
    #[serde(default)]
    pub others: Vec<UsageWindow>,
    #[serde(default)]
    pub historical_samples: Vec<UsageSample>,
}

impl UsageSnapshot {
    pub fn remaining_percent(&self) -> f64 {
        (100.0 - self.used_percent).clamp(0.0, 100.0)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<UsageSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_attempt: Option<DateTime<Utc>>,
}

/// Bounds for quota window lengths accepted from untrusted payloads, so absurd values
/// (e.g. 1e300) cannot overflow `i64` conversions downstream.
pub struct WindowSecondsLimit;

impl WindowSecondsLimit {
    pub const MAXIMUM: f64 = 366.0 * 86_400.0;

    /// Returns `value` only when it is finite and within `0 < value <= 366 days`.
    pub fn validated(value: Option<f64>) -> Option<f64> {
        let v = value?;
        if v.is_finite() && v > 0.0 && v <= Self::MAXIMUM {
            Some(v)
        } else {
            None
        }
    }
}
