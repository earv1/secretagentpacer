use std::collections::HashMap;
use std::path::Path;

use chrono::{Duration, TimeZone, Utc};
use pacer_core::config::PacerConfig;
use pacer_core::models::{MeterId, ProviderState, UsageSample, UsageSnapshot, UsageWindow};
use pacer_core::presenter::{MenuItemSpec, MenuSpec, StatusBarSpec, UiAction, UiSnapshot};
use pacer_core::Rect2D;
use tiny_skia::Pixmap;

use crate::canvas::{Canvas, FontWeight};
use crate::paint_card::{onboarding_card_height, paint_onboarding_card, paint_usage_card};
use crate::theme::{with_alpha, ThemeMode, ThemePalette};

pub const FLYOUT_WIDTH: f32 = 624.0;

#[derive(Debug, Clone, PartialEq)]
pub struct HitTarget {
    pub rect: Rect2D,
    pub action: UiAction,
}

pub fn paint_flyout(
    snapshot: &UiSnapshot,
    mode: ThemeMode,
    scale: f32,
    hovered_action: Option<&UiAction>,
) -> (Pixmap, Vec<HitTarget>) {
    let theme = ThemePalette::for_mode(mode);
    let measure_canvas = Canvas::new(FLYOUT_WIDTH, 64.0, 1.0).expect("measure canvas");

    // Pass 1: compute total height and hit targets
    let mut y = 6.0f32;
    let mut hit_targets = Vec::new();
    let content_x = 16.0f32;
    let content_w = FLYOUT_WIDTH - 32.0;

    for item in &snapshot.menu.items {
        match item {
            MenuItemSpec::Banner { text, .. } => {
                let (_, lh) = measure_canvas.measure_text("Ag", 12.0, FontWeight::SemiBold);
                let lines =
                    measure_canvas.wrap_text(text, 12.0, FontWeight::SemiBold, content_w);
                y += 6.0 + (lines.len().max(1) as f32) * lh + 6.0;
            }
            MenuItemSpec::Info { text, .. } => {
                let (_, lh) = measure_canvas.measure_text("Ag", 12.0, FontWeight::Regular);
                let lines = measure_canvas.wrap_text(text, 12.0, FontWeight::Regular, content_w);
                y += 4.0 + (lines.len().max(1) as f32) * lh + 4.0;
            }
            MenuItemSpec::OnboardingCard { model } => {
                y += onboarding_card_height(&measure_canvas, model);
            }
            MenuItemSpec::UsageCard { model } => {
                y += model.height as f32;
            }
            MenuItemSpec::Separator => {
                y += 9.0;
            }
            MenuItemSpec::Action {
                action, enabled, ..
            } => {
                let row_h = 26.0f32;
                if *enabled {
                    hit_targets.push(HitTarget {
                        rect: Rect2D::new(8.0, y as f64, (FLYOUT_WIDTH - 16.0) as f64, row_h as f64),
                        action: action.clone(),
                    });
                }
                y += row_h;
            }
            MenuItemSpec::Submenu { .. } => {
                y += 26.0;
            }
        }
    }
    let total_height = (y + 6.0).ceil();

    // Pass 2: paint
    let mut canvas =
        Canvas::new(FLYOUT_WIDTH, total_height, scale).expect("flyout canvas allocation");
    canvas.clear(theme.window_bg);
    canvas.stroke_rounded_rect(
        0.5,
        0.5,
        FLYOUT_WIDTH - 1.0,
        total_height - 1.0,
        10.0,
        1.0,
        theme.window_border,
    );

    let mut cur_y = 6.0f32;
    for item in &snapshot.menu.items {
        match item {
            MenuItemSpec::Banner { text, color } => {
                let c = theme.color_for(*color);
                let (_, lh) = canvas.measure_text("Ag", 12.0, FontWeight::SemiBold);
                let lines = canvas.wrap_text(text, 12.0, FontWeight::SemiBold, content_w);
                let box_h = (lines.len().max(1) as f32) * lh + 8.0;
                canvas.fill_rounded_rect(
                    content_x - 4.0,
                    cur_y + 2.0,
                    content_w + 8.0,
                    box_h,
                    6.0,
                    with_alpha(c, 0.14),
                );
                let mut ty = cur_y + 6.0;
                for line in lines {
                    canvas.draw_text(&line, content_x + 4.0, ty, 12.0, FontWeight::SemiBold, c);
                    ty += lh;
                }
                cur_y += box_h + 4.0;
            }
            MenuItemSpec::Info { text, color } => {
                let c = color
                    .map(|sc| theme.color_for(sc))
                    .unwrap_or(theme.label_secondary);
                let (_, lh) = canvas.measure_text("Ag", 12.0, FontWeight::Regular);
                let lines = canvas.wrap_text(text, 12.0, FontWeight::Regular, content_w);
                let mut ty = cur_y + 4.0;
                for line in lines {
                    canvas.draw_text(&line, content_x, ty, 12.0, FontWeight::Regular, c);
                    ty += lh;
                }
                cur_y = ty + 4.0;
            }
            MenuItemSpec::OnboardingCard { model } => {
                let h = paint_onboarding_card(&mut canvas, model, cur_y, &theme);
                cur_y += h;
            }
            MenuItemSpec::UsageCard { model } => {
                paint_usage_card(&mut canvas, model, cur_y, &theme);
                cur_y += model.height as f32;
            }
            MenuItemSpec::Separator => {
                let line_y = cur_y + 4.5;
                canvas.draw_line(
                    content_x,
                    line_y,
                    FLYOUT_WIDTH - content_x,
                    line_y,
                    1.0,
                    theme.separator,
                );
                cur_y += 9.0;
            }
            MenuItemSpec::Action {
                action,
                title,
                key_equivalent,
                emphasized,
                enabled,
                checked,
                ..
            } => {
                let row_h = 26.0f32;
                let is_hovered = *enabled && hovered_action == Some(action);
                if is_hovered {
                    canvas.fill_rounded_rect(
                        8.0,
                        cur_y + 1.0,
                        FLYOUT_WIDTH - 16.0,
                        row_h - 2.0,
                        6.0,
                        theme.hover_bg,
                    );
                }

                let text_color = if !*enabled {
                    theme.label_tertiary
                } else if is_hovered {
                    theme.hover_text
                } else if *emphasized {
                    theme.accent
                } else {
                    theme.label_primary
                };

                let weight = if *emphasized {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                };
                let (_, lh) = canvas.measure_text("Ag", 13.0, weight);
                let text_y = cur_y + (row_h - lh) * 0.5;

                if *checked == Some(true) {
                    let cy = cur_y + row_h * 0.5;
                    canvas.draw_line(16.5, cy + 0.5, 19.5, cy + 3.5, 1.6, text_color);
                    canvas.draw_line(19.5, cy + 3.5, 25.0, cy - 3.5, 1.6, text_color);
                }

                let title_x = 34.0f32;
                let right_edge = FLYOUT_WIDTH - 18.0;
                let shortcut_reserved = if let Some(key) = key_equivalent {
                    let shortcut = key.to_uppercase();
                    let (kw, klh) = canvas.measure_text(&shortcut, 11.5, FontWeight::Regular);
                    let k_color = if is_hovered {
                        theme.hover_text
                    } else {
                        theme.label_tertiary
                    };
                    canvas.draw_text(
                        &shortcut,
                        right_edge - kw,
                        cur_y + (row_h - klh) * 0.5,
                        11.5,
                        FontWeight::Regular,
                        k_color,
                    );
                    kw + 12.0
                } else {
                    0.0
                };

                canvas.draw_text_truncated(
                    title,
                    title_x,
                    text_y,
                    (right_edge - title_x - shortcut_reserved).max(40.0),
                    13.0,
                    weight,
                    text_color,
                );
                cur_y += row_h;
            }
            MenuItemSpec::Submenu { title, enabled, .. } => {
                let row_h = 26.0f32;
                let text_color = if *enabled {
                    theme.label_primary
                } else {
                    theme.label_tertiary
                };
                let (_, lh) = canvas.measure_text("Ag", 13.0, FontWeight::Regular);
                let text_y = cur_y + (row_h - lh) * 0.5;
                canvas.draw_text_truncated(
                    title,
                    34.0,
                    text_y,
                    FLYOUT_WIDTH - 64.0,
                    13.0,
                    FontWeight::Regular,
                    text_color,
                );
                let chevron_x = FLYOUT_WIDTH - 22.0;
                let chevron_cy = cur_y + row_h * 0.5;
                canvas.draw_line(
                    chevron_x,
                    chevron_cy - 3.5,
                    chevron_x + 4.0,
                    chevron_cy,
                    1.4,
                    theme.label_secondary,
                );
                canvas.draw_line(
                    chevron_x + 4.0,
                    chevron_cy,
                    chevron_x,
                    chevron_cy + 3.5,
                    1.4,
                    theme.label_secondary,
                );
                cur_y += row_h;
            }
        }
    }

    (canvas.into_pixmap(), hit_targets)
}

pub fn build_demo_preview_snapshot() -> UiSnapshot {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 19, 50, 19).unwrap();
    let cfg = PacerConfig::default_config(false).with_demo_mode(true);
    let thresholds = cfg.resolved_thresholds();

    let mut states = HashMap::new();
    let mut samples = HashMap::new();

    // 1. demo-weekly (healthy / Ok)
    let weekly_id = MeterId::new("demo-weekly");
    let weekly_window = 5.0 * 86_400.0;
    let weekly_start = now - Duration::hours(60);
    let mut weekly_samples = Vec::new();
    for i in 0..=20 {
        let frac = i as f64 / 20.0;
        let ts = weekly_start + Duration::seconds((frac * 60.0 * 3600.0) as i64);
        let used = 2.0 + frac * 13.0 + (frac * 6.0).sin() * 1.2;
        weekly_samples.push(UsageSample {
            timestamp: ts,
            used_percent: used.clamp(0.0, 100.0),
        });
    }
    states.insert(
        weekly_id.clone(),
        ProviderState {
            snapshot: Some(UsageSnapshot {
                meter_id: weekly_id.clone(),
                used_percent: 15.0,
                window_seconds: Some(weekly_window),
                resets_at: Some(weekly_start + Duration::days(5)),
                observed_at: now,
                fetched_at: now,
                source: "demo".to_string(),
                detail: Some("5d window".to_string()),
                window_inferred: false,
                note: None,
                others: vec![UsageWindow {
                    label: "Session".to_string(),
                    used_percent: 22.0,
                    resets_at: Some(now + Duration::hours(3)),
                }],
                historical_samples: vec![],
            }),
            error: None,
            last_attempt: Some(now),
        },
    );
    samples.insert(weekly_id, weekly_samples);

    // 2. demo-sprint (Amber / warning pace)
    let sprint_id = MeterId::new("demo-sprint");
    let sprint_window = 5.0 * 3600.0;
    let sprint_start = now - Duration::minutes(135);
    let mut sprint_samples = Vec::new();
    for i in 0..=12 {
        let frac = i as f64 / 12.0;
        let ts = sprint_start + Duration::seconds((frac * 135.0 * 60.0) as i64);
        let used = 5.0 + frac * 47.0;
        sprint_samples.push(UsageSample {
            timestamp: ts,
            used_percent: used,
        });
    }
    states.insert(
        sprint_id.clone(),
        ProviderState {
            snapshot: Some(UsageSnapshot {
                meter_id: sprint_id.clone(),
                used_percent: 52.0,
                window_seconds: Some(sprint_window),
                resets_at: Some(sprint_start + Duration::hours(5)),
                observed_at: now,
                fetched_at: now,
                source: "demo".to_string(),
                detail: Some("5h window".to_string()),
                window_inferred: false,
                note: None,
                others: vec![],
                historical_samples: vec![],
            }),
            error: None,
            last_attempt: Some(now),
        },
    );
    samples.insert(sprint_id, sprint_samples);

    // 3. demo-budget (Red / high burn)
    let budget_id = MeterId::new("demo-budget");
    let budget_window = 7.0 * 86_400.0;
    let budget_start = now - Duration::hours(48);
    let mut budget_samples = Vec::new();
    for i in 0..=10 {
        let frac = i as f64 / 10.0;
        let ts = budget_start + Duration::seconds((frac * 48.0 * 3600.0) as i64);
        let used = 10.0 + frac * 62.0;
        budget_samples.push(UsageSample {
            timestamp: ts,
            used_percent: used,
        });
    }
    states.insert(
        budget_id.clone(),
        ProviderState {
            snapshot: Some(UsageSnapshot {
                meter_id: budget_id.clone(),
                used_percent: 72.0,
                window_seconds: Some(budget_window),
                resets_at: Some(budget_start + Duration::days(7)),
                observed_at: now,
                fetched_at: now,
                source: "demo".to_string(),
                detail: Some("7d budget".to_string()),
                window_inferred: false,
                note: None,
                others: vec![],
                historical_samples: vec![],
            }),
            error: None,
            last_attempt: Some(now),
        },
    );
    samples.insert(budget_id, budget_samples);

    let status_bar = StatusBarSpec::build(&cfg, &states, false, now, &thresholds);
    let menu = MenuSpec::build(
        &states,
        &samples,
        &cfg,
        None,
        None,
        false,
        false,
        now,
        0,
        &thresholds,
    );

    UiSnapshot {
        status_bar,
        menu,
        refresh_interval_seconds: thresholds.refresh_interval,
        config_path: "~/.config/secretagentpacer/config.json".to_string(),
        is_demo_mode: true,
        widget_enabled: true,
    }
}

pub fn build_onboarding_preview_snapshot() -> UiSnapshot {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 19, 50, 19).unwrap();
    let cfg = PacerConfig::default_config(false);
    let thresholds = cfg.resolved_thresholds();
    let states = HashMap::new();
    let samples = HashMap::new();

    let status_bar = StatusBarSpec::build(&cfg, &states, false, now, &thresholds);
    let menu = MenuSpec::build(
        &states,
        &samples,
        &cfg,
        None,
        None,
        false,
        false,
        now,
        0,
        &thresholds,
    );

    UiSnapshot {
        status_bar,
        menu,
        refresh_interval_seconds: thresholds.refresh_interval,
        config_path: "~/.config/secretagentpacer/config.json".to_string(),
        is_demo_mode: false,
        widget_enabled: true,
    }
}

pub fn save_pixmap_png(pixmap: &Pixmap, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }
    let file = std::fs::File::create(path)
        .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, pixmap.width(), pixmap.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder
        .write_header()
        .map_err(|e| format!("failed to write PNG header: {e}"))?;

    let pixels = pixmap.pixels();
    let mut rgba = Vec::with_capacity(pixels.len() * 4);
    for p in pixels {
        let a = p.alpha();
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(&[p.red(), p.green(), p.blue(), 255]);
        } else {
            let af = f32::from(a) / 255.0;
            rgba.push((f32::from(p.red()) / af).round().min(255.0) as u8);
            rgba.push((f32::from(p.green()) / af).round().min(255.0) as u8);
            rgba.push((f32::from(p.blue()) / af).round().min(255.0) as u8);
            rgba.push(a);
        }
    }
    png_writer
        .write_image_data(&rgba)
        .map_err(|e| format!("failed to write PNG data: {e}"))?;
    Ok(())
}

pub fn render_preview_pngs(out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create {}: {e}", out_dir.display()))?;

    let demo = build_demo_preview_snapshot();
    let onboarding = build_onboarding_preview_snapshot();

    let (demo_dark, _) = paint_flyout(&demo, ThemeMode::Dark, 2.0, None);
    save_pixmap_png(&demo_dark, &out_dir.join("preview-dark.png"))?;

    let (demo_light, _) = paint_flyout(&demo, ThemeMode::Light, 2.0, None);
    save_pixmap_png(&demo_light, &out_dir.join("preview-light.png"))?;

    let (onb_dark, _) = paint_flyout(&onboarding, ThemeMode::Dark, 2.0, None);
    save_pixmap_png(&onb_dark, &out_dir.join("onboarding-dark.png"))?;

    let (onb_light, _) = paint_flyout(&onboarding, ThemeMode::Light, 2.0, None);
    save_pixmap_png(&onb_light, &out_dir.join("onboarding-light.png"))?;

    Ok(())
}
