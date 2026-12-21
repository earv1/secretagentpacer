use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::break_even::{BreakEvenGraph, BreakEvenPoint};
use crate::config::MeterConfig;
use crate::format::{format_clock, format_percent, format_relative, format_window_label};
use crate::models::{MeterId, ProviderState, UsageSample, UsageSnapshot};
use crate::pace::{PaceCalculator, PaceLevel};
use crate::presenter::colors::SemanticColor;
use crate::thinning::{segment_intersects_rect, thin_points, Point2D, Rect2D};
use crate::thresholds::Thresholds;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardMetrics {
    pub card_width: f64,
    pub horizontal_inset: f64,
    pub top_padding: f64,
    pub bottom_padding: f64,
    pub header_height: f64,
    pub timeline_box_height: f64,
    pub fallback_box_height: f64,
    pub chart_box_rect: Rect2D,
    pub plot_rect: Rect2D,
    pub dot_outer_diameter: f64,
    pub dot_border_width: f64,
    pub dot_core_diameter: f64,
    pub thin_target_spacing: f64,
    pub thin_min_gap: f64,
    pub break_even_dash: [f64; 2],
    pub projection_dash: [f64; 2],
    pub line_width: f64,
}

impl Default for CardMetrics {
    fn default() -> Self {
        let card_width = 624.0;
        let horizontal_inset = 16.0;
        let top_padding = 9.0;
        let bottom_padding = 9.0;
        let header_height = 20.0;
        let timeline_box_height = 144.0;
        let fallback_box_height = 50.0;
        let content_width = card_width - horizontal_inset * 2.0;
        let chart_y = top_padding + header_height + 7.0;
        let chart_box_rect = Rect2D::new(horizontal_inset, chart_y, content_width, timeline_box_height);
        let plot_rect = Rect2D::new(
            chart_box_rect.min_x() + 38.0,
            chart_box_rect.min_y() + 14.0,
            chart_box_rect.width - 38.0 - 14.0,
            chart_box_rect.height - 14.0 - 24.0,
        );
        Self {
            card_width,
            horizontal_inset,
            top_padding,
            bottom_padding,
            header_height,
            timeline_box_height,
            fallback_box_height,
            chart_box_rect,
            plot_rect,
            dot_outer_diameter: 7.7,
            dot_border_width: 1.1,
            dot_core_diameter: 5.5,
            thin_target_spacing: 9.5,
            thin_min_gap: 7.2,
            break_even_dash: [4.0, 4.0],
            projection_dash: [4.0, 3.0],
            line_width: 2.0,
        }
    }
}

impl CardMetrics {
    pub fn for_timeline(has_timeline: bool) -> Self {
        let mut m = Self::default();
        if !has_timeline {
            m.chart_box_rect.height = m.fallback_box_height;
        }
        m
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalloutBadge {
    pub text: String,
    pub color: SemanticColor,
    pub rect: Rect2D,
    pub anchor: Point2D,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartGeometry {
    pub has_timeline: bool,
    pub plot_rect: Rect2D,
    pub break_even_line: (Point2D, Point2D),
    pub actual_polyline: Vec<Point2D>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average_line: Option<(Point2D, Point2D)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_point: Option<Point2D>,
    pub thinned_dots: Vec<Point2D>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection_line: Option<(Point2D, Point2D)>,
    pub y_ticks: Vec<(f64, String)>,
    #[serde(default)]
    pub vertical_dividers: Vec<f64>,
    pub x_start_label: String,
    pub x_end_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_interval_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace_badge: Option<CalloutBadge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection_badge: Option<CalloutBadge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_caption: Option<String>,
    pub remaining_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surplus_percent: Option<f64>,
    pub is_depleted: bool,
    pub is_window_ended: bool,
    pub is_finished: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondaryWindowRow {
    pub label: String,
    pub remaining_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_text: Option<String>,
    pub level: PaceLevel,
    pub color: SemanticColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageCardModel {
    pub meter_id: MeterId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub remaining_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace_badge_text: Option<String>,
    pub level: PaceLevel,
    pub level_color: SemanticColor,
    pub is_stale: bool,
    pub metrics: CardMetrics,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<ChartGeometry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_line: Option<String>,
    pub secondary_rows: Vec<SecondaryWindowRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingCardModel {
    pub title: String,
    pub subtitle: String,
    pub steps: Vec<String>,
    pub primary_action_label: String,
    pub demo_action_label: String,
    pub show_choose_folder: bool,
    pub card_width: f64,
}

impl UsageCardModel {
    pub fn build(
        meter: &MeterConfig,
        state: Option<&ProviderState>,
        samples: &[UsageSample],
        now: DateTime<Utc>,
        local_offset_secs: i32,
        thresholds: &Thresholds,
    ) -> Self {
        let level = PaceCalculator::level_for_state(state, now, thresholds);
        let level_color = level.semantic_color();
        let snapshot = state.and_then(|s| s.snapshot.as_ref());
        let graph = snapshot.map(|s| BreakEvenGraph::make(s, samples, now, thresholds));
        let metrics = CardMetrics::for_timeline(graph.as_ref().is_some_and(|g| g.has_timeline()));

        let remaining_text = if let Some(ref g) = graph {
            format!("{}% left", g.remaining_percent.round() as i64)
        } else {
            "No data".to_string()
        };

        let detail = snapshot.and_then(header_tag);
        let is_stale = snapshot.is_some_and(|s| {
            (now - s.fetched_at).num_milliseconds() as f64 / 1000.0 > thresholds.stale_after
        });

        let chart = match (snapshot, graph.as_ref()) {
            (Some(s), Some(g)) => Some(build_chart_geometry(
                s,
                g,
                level,
                &metrics,
                now,
                local_offset_secs,
            )),
            _ => None,
        };

        let pace_badge_text = chart
            .as_ref()
            .and_then(|c| c.pace_badge.as_ref().map(|b| b.text.clone()));

        let mut y = metrics.top_padding + metrics.header_height;
        if let Some(ref g) = graph {
            y += 7.0 + if g.has_timeline() {
                metrics.timeline_box_height
            } else {
                metrics.fallback_box_height
            };
        }

        let mut metadata_line = None;
        let mut secondary_rows = Vec::new();
        let mut note = None;
        let mut has_footer = false;

        if let Some(s) = snapshot {
            y += 6.0;
            let mut updated = format!(
                "Updated {} · {}",
                format_clock(s.fetched_at, now, local_offset_secs),
                s.source
            );
            if s.observed_at != s.fetched_at {
                updated.push_str(&format!(
                    " (data from {})",
                    format_clock(s.observed_at, now, local_offset_secs)
                ));
            }
            if is_stale {
                updated.push_str(" · stale");
            }
            metadata_line = Some(updated);
            y += 14.0;
            has_footer = true;

            if !s.others.is_empty() {
                y += 5.0;
                for (idx, other) in s.others.iter().enumerate() {
                    if idx > 0 {
                        y += 3.0;
                    }
                    let rem = (100.0 - other.used_percent).clamp(0.0, 100.0);
                    let other_level = if level == PaceLevel::Unknown {
                        PaceLevel::Unknown
                    } else {
                        PaceCalculator::level(other.used_percent, None, thresholds)
                    };
                    let remaining_text = format!(
                        "{} left ({} used)",
                        format_percent(Some(rem)),
                        format_percent(Some(other.used_percent))
                    );
                    let resets_text = other
                        .resets_at
                        .map(|r| format!("resets {}", format_relative(r, now)));
                    secondary_rows.push(SecondaryWindowRow {
                        label: other.label.clone(),
                        remaining_text,
                        resets_text,
                        level: other_level,
                        color: other_level.semantic_color(),
                    });
                    y += 15.0;
                }
            }

            if let Some(ref raw_note) = s.note {
                if !raw_note.is_empty() {
                    y += 4.0;
                    note = Some(format!("Note: {raw_note}"));
                    y += 14.0;
                }
            }
        }

        let mut error = None;
        if let Some(raw_err) = state.and_then(|s| s.error.as_deref()) {
            if !raw_err.is_empty() {
                y += if !has_footer && graph.is_none() { 5.0 } else { 4.0 };
                error = Some(format!("Error: {raw_err}"));
                y += 15.0;
            }
        }

        let height = (y + metrics.bottom_padding).ceil();

        Self {
            meter_id: meter.id.clone(),
            title: meter.name.clone(),
            detail,
            remaining_text,
            pace_badge_text,
            level,
            level_color,
            is_stale,
            metrics,
            chart,
            metadata_line,
            secondary_rows,
            note,
            error,
            height,
        }
    }
}

fn build_chart_geometry(
    snapshot: &UsageSnapshot,
    graph: &BreakEvenGraph,
    level: PaceLevel,
    metrics: &CardMetrics,
    now: DateTime<Utc>,
    local_offset_secs: i32,
) -> ChartGeometry {
    let plot_rect = metrics.plot_rect;
    let pt = |p: BreakEvenPoint| -> Point2D {
        Point2D::new(
            plot_rect.min_x() + p.x * plot_rect.width,
            plot_rect.max_y() - p.y * plot_rect.height,
        )
    };

    let start_pt = pt(BreakEvenPoint::new(0.0, 1.0));
    let break_even_end_pt = pt(BreakEvenPoint::new(1.0, 0.0));
    let break_even_line = (start_pt, break_even_end_pt);
    let y_ticks = vec![
        (1.0, "100%".to_string()),
        (0.5, "50%".to_string()),
        (0.0, "0%".to_string()),
    ];

    if !graph.has_timeline() {
        let fallback_caption = if let Some(reset) = snapshot.resets_at {
            format!(
                "Window length unknown — resets {} ({})",
                format_clock(reset, now, local_offset_secs),
                format_relative(reset, now)
            )
        } else {
            "Reset time unknown — starts on first use".to_string()
        };
        return ChartGeometry {
            has_timeline: false,
            plot_rect,
            break_even_line,
            actual_polyline: Vec::new(),
            average_line: None,
            current_point: None,
            thinned_dots: Vec::new(),
            projection_line: None,
            y_ticks,
            vertical_dividers: Vec::new(),
            x_start_label: "Start".to_string(),
            x_end_label: String::new(),
            sample_interval_label: None,
            pace_badge: None,
            projection_badge: None,
            fallback_caption: Some(fallback_caption),
            remaining_percent: graph.remaining_percent,
            surplus_percent: graph.surplus_percent,
            is_depleted: graph.is_depleted,
            is_window_ended: graph.is_window_ended,
            is_finished: graph.is_finished,
        };
    }

    let current = graph.current_point.expect("has_timeline guarantees current_point");
    let cur_pt = pt(current);
    let avg_start_pt = graph.average_line_start.map(pt);
    let avg_end_pt = graph.average_line_end.map(pt);
    let average_line = match (avg_start_pt, avg_end_pt) {
        (Some(a), Some(b)) => Some((a, b)),
        _ => None,
    };

    let measured_px: Vec<Point2D> = graph.measured_points.iter().copied().map(pt).collect();
    let thinned_dots = thin_points(
        &measured_px,
        metrics.thin_target_spacing,
        metrics.thin_min_gap,
    );

    let proj_anchor_pt = if graph.is_finished {
        None
    } else {
        graph.projection_start_point.map(pt).or(Some(cur_pt))
    };
    let proj_pt = if graph.is_finished {
        None
    } else {
        graph.projected_end_point.map(pt)
    };
    let projection_line = match (proj_anchor_pt, proj_pt) {
        (Some(a), Some(b)) if (b.x - a.x).hypot(b.y - a.y) > 2.0 => Some((a, b)),
        _ => None,
    };

    let mut occupied: Vec<Rect2D> = vec![Rect2D::new(cur_pt.x - 7.0, cur_pt.y - 7.0, 14.0, 14.0)];
    if !thinned_dots.is_empty() {
        for p in &thinned_dots[..thinned_dots.len() - 1] {
            occupied.push(Rect2D::new(p.x - 6.0, p.y - 6.0, 12.0, 12.0));
        }
    }
    if let Some(pp) = proj_pt {
        occupied.push(Rect2D::new(pp.x - 6.0, pp.y - 6.0, 12.0, 12.0));
    }

    let actual_seg = average_line;
    let proj_seg = projection_line;
    let diag_seg = Some(break_even_line);

    let accent_color = level.semantic_color();
    let mut pace_badge: Option<CalloutBadge> = None;
    let mut projection_badge: Option<CalloutBadge> = None;

    if graph.is_depleted {
        let text = "Finished".to_string();
        let (pw, ph) = pill_size(&text, 5.0, 1.5);
        let clamped_x = (cur_pt.x - pw * 0.5).clamp(plot_rect.min_x() + 2.0, plot_rect.max_x() - pw - 2.0);
        let above_dot_y = plot_rect.max_y() - ph - 9.0;
        let candidates = [
            Rect2D::new(clamped_x, above_dot_y, pw, ph),
            Rect2D::new(
                (cur_pt.x + 8.0).clamp(plot_rect.min_x() + 2.0, plot_rect.max_x() - pw - 2.0),
                plot_rect.max_y() - ph - 4.0,
                pw,
                ph,
            ),
            Rect2D::new(
                (cur_pt.x - pw - 8.0).clamp(plot_rect.min_x() + 2.0, plot_rect.max_x() - pw - 2.0),
                plot_rect.max_y() - ph - 4.0,
                pw,
                ph,
            ),
            Rect2D::new(plot_rect.max_x() - pw - 2.0, plot_rect.min_y() + 2.0, pw, ph),
        ];
        let chosen = best_rect(&candidates, &occupied, actual_seg, None, diag_seg);
        occupied.push(chosen.inset_by(-3.0, -2.0));
        pace_badge = Some(CalloutBadge {
            text,
            color: accent_color,
            rect: chosen,
            anchor: cur_pt,
        });
    } else if graph.is_window_ended {
        let text = "Window ended".to_string();
        let (pw, ph) = pill_size(&text, 5.0, 1.5);
        let badge_color = if level == PaceLevel::Unknown {
            SemanticColor::LabelSecondary
        } else {
            accent_color
        };
        let candidates = [
            Rect2D::new(plot_rect.max_x() - pw - 2.0, plot_rect.min_y() + 2.0, pw, ph),
            Rect2D::new(plot_rect.min_x() + 3.0, plot_rect.max_y() - ph - 4.0, pw, ph),
        ];
        let chosen = best_rect(&candidates, &occupied, actual_seg, None, diag_seg);
        occupied.push(chosen.inset_by(-3.0, -2.0));
        pace_badge = Some(CalloutBadge {
            text,
            color: badge_color,
            rect: chosen,
            anchor: cur_pt,
        });
    } else {
        if let Some(pp) = proj_pt {
            if !graph.depletes_before_reset {
                if let Some(proj_rem) = graph.projected_remaining_percent {
                    if current.x < 0.995 {
                        let text = format!("~{}% left", proj_rem.round() as i64);
                        let (pw, ph) = pill_size(&text, 4.0, 1.0);
                        let x = (plot_rect.min_x() + 2.0).max(pp.x - pw - 7.0);
                        let candidates = [
                            Rect2D::new(
                                x,
                                (pp.y - ph - 5.0).clamp(plot_rect.min_y() + 1.0, plot_rect.max_y() - ph - 1.0),
                                pw,
                                ph,
                            ),
                            Rect2D::new(
                                x,
                                (pp.y + 5.0).clamp(plot_rect.min_y() + 1.0, plot_rect.max_y() - ph - 1.0),
                                pw,
                                ph,
                            ),
                            Rect2D::new(
                                x,
                                (pp.y - ph * 0.5).clamp(plot_rect.min_y() + 1.0, plot_rect.max_y() - ph - 1.0),
                                pw,
                                ph,
                            ),
                            Rect2D::new(
                                (plot_rect.min_x() + 2.0).max(pp.x - pw - 14.0),
                                (pp.y - ph - 6.0).clamp(plot_rect.min_y() + 1.0, plot_rect.max_y() - ph - 1.0),
                                pw,
                                ph,
                            ),
                        ];
                        let chosen = best_rect(&candidates, &occupied, actual_seg, proj_seg, diag_seg);
                        occupied.push(chosen.inset_by(-3.0, -2.0));
                        projection_badge = Some(CalloutBadge {
                            text,
                            color: accent_color,
                            rect: chosen,
                            anchor: pp,
                        });
                    }
                }
            } else {
                let text = if let Some(hits) = graph.hits_zero_at {
                    format!("0% {}", format_relative(hits, now))
                } else {
                    "0% before reset".to_string()
                };
                let (pw, ph) = pill_size(&text, 4.5, 1.5);
                let clamped_x = (pp.x - pw * 0.5).clamp(plot_rect.min_x() + 2.0, plot_rect.max_x() - pw - 2.0);
                let above_dot_y = plot_rect.max_y() - ph - 8.0;
                let candidates = [
                    Rect2D::new(clamped_x, above_dot_y, pw, ph),
                    Rect2D::new(
                        (pp.x + 6.0).clamp(plot_rect.min_x() + 2.0, plot_rect.max_x() - pw - 2.0),
                        plot_rect.max_y() - ph - 4.0,
                        pw,
                        ph,
                    ),
                    Rect2D::new(
                        (pp.x - pw - 6.0).clamp(plot_rect.min_x() + 2.0, plot_rect.max_x() - pw - 2.0),
                        plot_rect.max_y() - ph - 4.0,
                        pw,
                        ph,
                    ),
                    Rect2D::new(clamped_x, (plot_rect.min_y() + 2.0).max(above_dot_y - ph - 4.0), pw, ph),
                ];
                let chosen = best_rect(&candidates, &occupied, actual_seg, None, None);
                occupied.push(chosen.inset_by(-3.0, -2.0));
                projection_badge = Some(CalloutBadge {
                    text,
                    color: accent_color,
                    rect: chosen,
                    anchor: pp,
                });
            }
        }

        if let Some(surplus) = graph.surplus_percent {
            let rounded = surplus.round() as i64;
            let (text, badge_color) = if surplus >= 1.5 {
                let c = if level == PaceLevel::Unknown {
                    SemanticColor::Unknown
                } else {
                    accent_color
                };
                (format!("+{rounded}% ahead"), c)
            } else if surplus <= -1.5 {
                let c = match level {
                    PaceLevel::Unknown => SemanticColor::Unknown,
                    PaceLevel::Red => SemanticColor::Red,
                    _ => SemanticColor::Amber,
                };
                (format!("{rounded}% over pace"), c)
            } else {
                let c = if level == PaceLevel::Unknown {
                    SemanticColor::Unknown
                } else {
                    accent_color
                };
                ("On pace".to_string(), c)
            };

            let (pw, ph) = pill_size(&text, 5.0, 1.5);
            let candidates = [
                Rect2D::new(plot_rect.max_x() - pw - 2.0, plot_rect.min_y() + 2.0, pw, ph),
                Rect2D::new(plot_rect.min_x() + 3.0, plot_rect.max_y() - ph - 4.0, pw, ph),
                Rect2D::new(plot_rect.min_x() + 3.0, plot_rect.min_y() + 2.0, pw, ph),
                Rect2D::new(plot_rect.max_x() - pw - 2.0, plot_rect.max_y() - ph - 4.0, pw, ph),
            ];
            let chosen = best_rect(&candidates, &occupied, actual_seg, proj_seg, diag_seg);
            pace_badge = Some(CalloutBadge {
                text,
                color: badge_color,
                rect: chosen,
                anchor: cur_pt,
            });
        }
    }

    let x_end_label = if let Some(reset) = snapshot.resets_at {
        format!(
            "Resets {} ({})",
            format_clock(reset, now, local_offset_secs),
            format_relative(reset, now)
        )
    } else {
        String::new()
    };

    let sample_interval_label = graph
        .sample_interval_seconds
        .filter(|i| *i > 0.0)
        .map(|i| format!("{}m intervals", (i / 60.0).round() as i64));

    let mut vertical_dividers = Vec::new();
    if let Some(window) = snapshot.window_seconds {
        if window.is_finite() && window > 0.0 && window <= 366.0 * 86_400.0 {
            let day_seconds = 86_400.0;
            let day_count = (window / day_seconds).round() as i64;
            if (2..=14).contains(&day_count)
                && (window - (day_count as f64) * day_seconds).abs() < 3600.0
            {
                for day in 1..day_count {
                    let x = ((plot_rect.min_x()
                        + (day as f64) / (day_count as f64) * plot_rect.width)
                        * 2.0)
                        .floor()
                        / 2.0;
                    vertical_dividers.push(x);
                }
            }
        }
    }

    ChartGeometry {
        has_timeline: true,
        plot_rect,
        break_even_line,
        actual_polyline: measured_px,
        average_line,
        current_point: Some(cur_pt),
        thinned_dots,
        projection_line,
        y_ticks,
        vertical_dividers,
        x_start_label: "Start".to_string(),
        x_end_label,
        sample_interval_label,
        pace_badge,
        projection_badge,
        fallback_caption: None,
        remaining_percent: graph.remaining_percent,
        surplus_percent: graph.surplus_percent,
        is_depleted: graph.is_depleted,
        is_window_ended: graph.is_window_ended,
        is_finished: graph.is_finished,
    }
}

pub fn header_tag(snapshot: &UsageSnapshot) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let window_str = snapshot
        .window_seconds
        .map(|w| format_window_label(Some(w)));
    if let Some(ref w) = window_str {
        parts.push(w.clone());
    }
    if let Some(ref raw) = snapshot.detail {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let cleaned = trimmed.strip_prefix("plan: ").unwrap_or(trimmed);
            if !is_redundant_detail(cleaned, window_str.as_deref()) {
                parts.push(cleaned.to_string());
            }
        }
    }
    if snapshot.window_inferred {
        parts.push("inferred".to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

fn is_redundant_detail(detail: &str, window_label: Option<&str>) -> bool {
    let Some(wl) = window_label else {
        return false;
    };
    let lower = detail.to_lowercase();
    let prefixes = ["gemini ", "claude/gpt ", "claude ", "codex "];
    if !prefixes.iter().any(|p| lower.starts_with(p)) {
        return false;
    }
    match wl {
        "7d" => lower.ends_with(" weekly") || lower.ends_with(" 7d"),
        "5h" => lower.ends_with(" 5h"),
        "1d" => lower.ends_with(" daily") || lower.ends_with(" 1d"),
        "30d" => lower.ends_with(" monthly") || lower.ends_with(" 30d"),
        _ => false,
    }
}

fn pill_size(text: &str, pad_x: f64, pad_y: f64) -> (f64, f64) {
    let text_w = (text.chars().count() as f64 * 6.4).ceil();
    let text_h = 13.0;
    (text_w + pad_x * 2.0, text_h + pad_y * 2.0)
}

fn best_rect(
    candidates: &[Rect2D],
    occupied: &[Rect2D],
    actual_seg: Option<(Point2D, Point2D)>,
    proj_seg: Option<(Point2D, Point2D)>,
    diag_seg: Option<(Point2D, Point2D)>,
) -> Rect2D {
    let mut best = candidates[0];
    let mut best_score = i64::MAX;

    for (idx, rect) in candidates.iter().enumerate() {
        let mut score = idx as i64;
        for occ in occupied {
            if occ.intersects(rect) {
                score += 1000;
            }
        }
        if let Some((a0, a1)) = actual_seg {
            if segment_intersects_rect(a0, a1, rect.inset_by(-1.0, -1.0)) {
                score += 60;
            }
        }
        if let Some((p0, p1)) = proj_seg {
            if segment_intersects_rect(p0, p1, rect.inset_by(-1.0, -1.0)) {
                score += 35;
            }
        }
        if let Some((d0, d1)) = diag_seg {
            if segment_intersects_rect(d0, d1, *rect) {
                score += 12;
            }
        }
        if score < best_score {
            best_score = score;
            best = *rect;
        }
    }
    best
}
