use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::config::{MeterConfig, PacerConfig};
use crate::format::format_percent;
use crate::models::{MeterId, ProviderState};
use crate::onboarding::{OnboardingGuidance, OnboardingState};
use crate::pace::{PaceCalculator, PaceLevel};
use crate::presenter::colors::SemanticColor;
use crate::thinning::Rect2D;
use crate::thresholds::Thresholds;

pub const BAR_WIDTH: f64 = 5.0;
pub const BAR_GAP: f64 = 3.0;
pub const BAR_HEIGHT: f64 = 16.0;
pub const BAR_Y0: f64 = 1.0;
pub const MIN_FILL_HEIGHT: f64 = 2.0;
pub const MIN_IMAGE_WIDTH: f64 = 16.0;
pub const IMAGE_HEIGHT: f64 = 18.0;
pub const ITEM_PADDING: f64 = 6.0;
pub const PILL_CORNER_RADIUS: f64 = 8.0;
pub const BAR_CORNER_RADIUS: f64 = 1.5;

pub fn image_width(bar_count: usize) -> f64 {
    if bar_count == 0 {
        return MIN_IMAGE_WIDTH;
    }
    let total = (bar_count as f64) * BAR_WIDTH + ((bar_count - 1) as f64) * BAR_GAP;
    MIN_IMAGE_WIDTH.max(total + 3.0)
}

pub fn status_item_length(bar_count: usize) -> f64 {
    image_width(bar_count) + ITEM_PADDING
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusBarBar {
    pub meter_id: MeterId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<f64>,
    pub level: PaceLevel,
    pub color: SemanticColor,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fill_height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StatusBarVisual {
    SetupPill {
        label: String,
        color: SemanticColor,
        corner_radius: f64,
        height: f64,
    },
    EmptyOutline {
        bar_rect: Rect2D,
        corner_radius: f64,
        image_width: f64,
        item_length: f64,
        height: f64,
    },
    Bars {
        bars: Vec<StatusBarBar>,
        corner_radius: f64,
        image_width: f64,
        item_length: f64,
        height: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusBarSpec {
    pub visual: StatusBarVisual,
    pub worst_level: PaceLevel,
    pub worst_color: SemanticColor,
    pub tooltip: String,
    pub accessibility_label: String,
}

impl StatusBarSpec {
    pub fn build(
        config: &PacerConfig,
        states: &HashMap<MeterId, ProviderState>,
        sandboxed: bool,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
    ) -> Self {
        let active: Vec<MeterConfig> = config.effective_meters();
        let onboarding = OnboardingGuidance::make(OnboardingState::from_config(config), sandboxed);

        if let Some(guidance) = onboarding {
            if guidance.state != OnboardingState::DemoMode {
                let tooltip = format!("SecretAgentPacer: {} — click to get started", guidance.title);
                return Self {
                    visual: StatusBarVisual::SetupPill {
                        label: guidance.menu_bar_label,
                        color: SemanticColor::Accent,
                        corner_radius: PILL_CORNER_RADIUS,
                        height: IMAGE_HEIGHT,
                    },
                    worst_level: PaceLevel::Unknown,
                    worst_color: SemanticColor::Accent,
                    accessibility_label: tooltip.clone(),
                    tooltip,
                };
            }
        }

        if active.is_empty() {
            let img_w = image_width(0);
            let bar_rect = Rect2D::new((img_w - BAR_WIDTH) / 2.0, BAR_Y0, BAR_WIDTH, BAR_HEIGHT);
            let tooltip = "SecretAgentPacer: widget disabled".to_string();
            return Self {
                visual: StatusBarVisual::EmptyOutline {
                    bar_rect,
                    corner_radius: BAR_CORNER_RADIUS,
                    image_width: img_w,
                    item_length: status_item_length(0),
                    height: IMAGE_HEIGHT,
                },
                worst_level: PaceLevel::Unknown,
                worst_color: SemanticColor::Unknown,
                accessibility_label: tooltip.clone(),
                tooltip,
            };
        }

        let img_w = image_width(active.len());
        let total = (active.len() as f64) * BAR_WIDTH + ((active.len().saturating_sub(1)) as f64) * BAR_GAP;
        let mut x = (img_w - total) / 2.0;

        let mut bars = Vec::with_capacity(active.len());
        let mut worst_level = PaceLevel::Unknown;
        let mut tooltip_parts = Vec::with_capacity(active.len());

        for meter in &active {
            let st = states.get(&meter.id);
            let fill = st
                .and_then(|s| s.snapshot.as_ref())
                .map(|snap| snap.used_percent / 100.0);
            let level = PaceCalculator::level_for_state(st, now, thresholds);
            if level.severity() > worst_level.severity() {
                worst_level = level;
            }
            let f = fill.unwrap_or(0.0).clamp(0.0, 1.0);
            let fill_height = if fill.is_none() {
                MIN_FILL_HEIGHT
            } else {
                MIN_FILL_HEIGHT.max(BAR_HEIGHT * f)
            };

            bars.push(StatusBarBar {
                meter_id: meter.id.clone(),
                fill,
                level,
                color: level.semantic_color(),
                x,
                y: BAR_Y0,
                width: BAR_WIDTH,
                height: BAR_HEIGHT,
                fill_height,
            });
            x += BAR_WIDTH + BAR_GAP;

            let pct = format_percent(st.and_then(|s| s.snapshot.as_ref()).map(|snap| snap.used_percent));
            tooltip_parts.push(format!("{}: {}", meter.name, pct));
        }

        let tooltip = tooltip_parts.join(" · ");
        Self {
            visual: StatusBarVisual::Bars {
                bars,
                corner_radius: BAR_CORNER_RADIUS,
                image_width: img_w,
                item_length: status_item_length(active.len()),
                height: IMAGE_HEIGHT,
            },
            worst_level,
            worst_color: worst_level.semantic_color(),
            accessibility_label: tooltip.clone(),
            tooltip,
        }
    }
}
