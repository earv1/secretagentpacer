use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct Thresholds {
    pub amber_projected: f64,
    pub red_projected: f64,
    pub red_used: f64,
    pub stale_after: f64,
    pub min_elapsed_fraction: f64,
    pub refresh_interval: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            amber_projected: 60.0,
            red_projected: 100.0,
            red_used: 90.0,
            stale_after: 1800.0,
            min_elapsed_fraction: 0.05,
            refresh_interval: 300.0,
        }
    }
}
