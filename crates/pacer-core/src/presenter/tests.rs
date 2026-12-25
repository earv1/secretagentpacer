use std::collections::HashMap;

use chrono::{Duration, TimeZone, Utc};

use crate::config::{MeterConfig, MeterSourceConfig, MeterSourceType, PacerConfig};
use crate::models::{MeterId, ProviderState, UsageSample, UsageSnapshot, UsageWindow};
use crate::pace::PaceLevel;
use crate::presenter::{
    CardMetrics, MenuItemSpec, MenuSpec, SemanticColor, StatusBarSpec, StatusBarVisual, UiAction,
    UiSnapshot, UsageCardModel,
};
use crate::thresholds::Thresholds;

fn sample_meter(id: &str, name: &str, enabled: bool) -> MeterConfig {
    MeterConfig {
        id: MeterId::new(id),
        name: name.to_string(),
        enabled: Some(enabled),
        source: MeterSourceConfig::new(MeterSourceType::Claude),
    }
}

#[test]
fn card_metrics_exact_dimensions() {
    let m = CardMetrics::default();
    assert_eq!(m.card_width, 624.0);
    assert_eq!(m.horizontal_inset, 16.0);
    assert_eq!(m.dot_outer_diameter, 7.7);
    assert_eq!(m.dot_border_width, 1.1);
    assert_eq!(m.dot_core_diameter, 5.5);
    assert_eq!(m.thin_target_spacing, 9.5);
    assert_eq!(m.thin_min_gap, 7.2);
    assert_eq!(m.break_even_dash, [4.0, 4.0]);
    assert_eq!(m.projection_dash, [4.0, 3.0]);
    assert_eq!(m.line_width, 2.0);
}

#[test]
fn usage_card_stop_at_depletion_and_non_overlapping_badges() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let meter = sample_meter("claude", "Claude", true);
    let thresholds = Thresholds::default();
    // 5h window, started 1h ago, resets in 4h, 60% used -> depletes before reset!
    let snapshot = UsageSnapshot {
        meter_id: MeterId::new("claude"),
        used_percent: 60.0,
        window_seconds: Some(18_000.0),
        resets_at: Some(now + Duration::hours(4)),
        observed_at: now,
        fetched_at: now,
        source: "claude".to_string(),
        detail: Some("plan: Claude 5h".to_string()),
        window_inferred: false,
        note: None,
        others: vec![UsageWindow {
            label: "Weekly".to_string(),
            used_percent: 25.0,
            resets_at: Some(now + Duration::days(3)),
        }],
        historical_samples: vec![],
    };
    let samples = vec![
        UsageSample {
            timestamp: now - Duration::minutes(30),
            used_percent: 30.0,
        },
        UsageSample {
            timestamp: now,
            used_percent: 60.0,
        },
    ];
    let state = ProviderState {
        snapshot: Some(snapshot),
        error: None,
        last_attempt: Some(now),
    };

    let model = UsageCardModel::build(&meter, Some(&state), &samples, now, 0, &thresholds);
    assert_eq!(model.remaining_text, "40% left");
    assert_eq!(model.level, PaceLevel::Red);
    assert_eq!(model.level_color, SemanticColor::Red);
    // "Claude 5h" is redundant with 5h window label
    assert_eq!(model.detail.as_deref(), Some("5h"));
    assert_eq!(model.secondary_rows.len(), 1);
    assert_eq!(model.secondary_rows[0].remaining_text, "75% left (25% used)");

    let chart = model.chart.expect("chart should be present");
    assert!(chart.has_timeline);
    let proj = chart.projection_line.expect("projection line present");
    // Stops at y = 0 (bottom of plot_rect)
    assert!((proj.1.y - chart.plot_rect.max_y()).abs() < 1e-6);
    // Projection X is before reset (plot_rect.max_x)
    assert!(proj.1.x < chart.plot_rect.max_x());

    assert!(chart.projection_badge.is_some());
    assert!(chart.pace_badge.is_none());
    assert_eq!(
        model.pace_badge_text,
        chart.projection_badge.as_ref().map(|b| b.text.clone())
    );
}

fn chart_for_window(
    now: chrono::DateTime<Utc>,
    used_percent: f64,
    elapsed: Duration,
    window: Duration,
) -> (UsageCardModel, crate::presenter::ChartGeometry) {
    let meter = sample_meter("claude", "Claude", true);
    let snapshot = UsageSnapshot {
        meter_id: MeterId::new("claude"),
        used_percent,
        window_seconds: Some(window.num_seconds() as f64),
        resets_at: Some(now + window - elapsed),
        observed_at: now,
        fetched_at: now,
        source: "claude".to_string(),
        detail: None,
        window_inferred: false,
        note: None,
        others: vec![],
        historical_samples: vec![],
    };
    let samples = vec![
        UsageSample {
            timestamp: now - Duration::minutes(30),
            used_percent: used_percent / 2.0,
        },
        UsageSample {
            timestamp: now,
            used_percent,
        },
    ];
    let state = ProviderState {
        snapshot: Some(snapshot),
        error: None,
        last_attempt: Some(now),
    };
    let model = UsageCardModel::build(
        &meter,
        Some(&state),
        &samples,
        now,
        0,
        &Thresholds::default(),
    );
    let chart = model.chart.clone().expect("chart should be present");
    (model, chart)
}

#[test]
fn active_under_budget_chart_shows_only_projection_badge() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let (model, chart) = chart_for_window(now, 10.0, Duration::hours(3), Duration::hours(5));
    let projection = chart.projection_badge.as_ref().expect("projection badge");
    assert!(projection.text.starts_with('~') && projection.text.ends_with("% left"));
    assert!(chart.pace_badge.is_none());
    assert!(chart.surplus_percent.is_some());
    assert_eq!(model.pace_badge_text.as_deref(), Some(projection.text.as_str()));
}

#[test]
fn active_depleting_chart_shows_only_zero_projection_badge() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let (model, chart) = chart_for_window(now, 60.0, Duration::hours(1), Duration::hours(5));
    let projection = chart.projection_badge.as_ref().expect("projection badge");
    assert!(projection.text.starts_with("0% "));
    assert!(chart.pace_badge.is_none());
    assert_eq!(model.pace_badge_text.as_deref(), Some(projection.text.as_str()));
}

#[test]
fn depleted_chart_shows_finished_badge_only() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let (model, chart) = chart_for_window(now, 100.0, Duration::hours(1), Duration::hours(5));
    assert_eq!(chart.pace_badge.as_ref().map(|b| b.text.as_str()), Some("Finished"));
    assert!(chart.projection_badge.is_none());
    assert_eq!(model.pace_badge_text.as_deref(), Some("Finished"));
}

#[test]
fn window_ended_chart_shows_window_ended_badge_only() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let (model, chart) = chart_for_window(now, 40.0, Duration::hours(5), Duration::hours(5));
    assert_eq!(chart.pace_badge.as_ref().map(|b| b.text.as_str()), Some("Window ended"));
    assert!(chart.projection_badge.is_none());
    assert_eq!(model.pace_badge_text.as_deref(), Some("Window ended"));
}

#[test]
fn status_bar_setup_pill_empty_outline_and_bars() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let thresholds = Thresholds::default();
    let states = HashMap::new();

    // 1. Onboarding -> SetupPill
    let empty_cfg = PacerConfig::default_config(false);
    let setup = StatusBarSpec::build(&empty_cfg, &states, false, now, &thresholds);
    match setup.visual {
        StatusBarVisual::SetupPill { label, color, .. } => {
            assert_eq!(label, "Setup");
            assert_eq!(color, SemanticColor::Accent);
        }
        other => panic!("expected SetupPill, got {other:?}"),
    }

    // 2. Widget disabled -> EmptyOutline
    let disabled_cfg = empty_cfg.with_widget_enabled(false);
    let outline = StatusBarSpec::build(&disabled_cfg, &states, false, now, &thresholds);
    match outline.visual {
        StatusBarVisual::EmptyOutline {
            image_width,
            item_length,
            ..
        } => {
            assert_eq!(image_width, 16.0);
            assert_eq!(item_length, 22.0);
        }
        other => panic!("expected EmptyOutline, got {other:?}"),
    }

    // 3. Multi-bar -> Bars with worst level
    let mut active_cfg = PacerConfig::default_config(false);
    active_cfg.meters = vec![
        sample_meter("m1", "Meter 1", true),
        sample_meter("m2", "Meter 2", true),
    ];
    let mut active_states = HashMap::new();
    active_states.insert(
        MeterId::new("m1"),
        ProviderState {
            snapshot: Some(UsageSnapshot {
                meter_id: MeterId::new("m1"),
                used_percent: 20.0,
                window_seconds: None,
                resets_at: None,
                observed_at: now,
                fetched_at: now,
                source: "m1".to_string(),
                detail: None,
                window_inferred: false,
                note: None,
                others: vec![],
                historical_samples: vec![],
            }),
            error: None,
            last_attempt: Some(now),
        },
    );
    active_states.insert(
        MeterId::new("m2"),
        ProviderState {
            snapshot: Some(UsageSnapshot {
                meter_id: MeterId::new("m2"),
                used_percent: 95.0,
                window_seconds: None,
                resets_at: None,
                observed_at: now,
                fetched_at: now,
                source: "m2".to_string(),
                detail: None,
                window_inferred: false,
                note: None,
                others: vec![],
                historical_samples: vec![],
            }),
            error: None,
            last_attempt: Some(now),
        },
    );
    let bars_spec = StatusBarSpec::build(&active_cfg, &active_states, false, now, &thresholds);
    assert_eq!(bars_spec.worst_level, PaceLevel::Red);
    assert_eq!(bars_spec.worst_color, SemanticColor::Red);
    match bars_spec.visual {
        StatusBarVisual::Bars {
            bars,
            image_width,
            item_length,
            ..
        } => {
            assert_eq!(bars.len(), 2);
            assert_eq!(image_width, 16.0);
            assert_eq!(item_length, 22.0);
            assert_eq!(bars[0].level, PaceLevel::Ok);
            assert_eq!(bars[1].level, PaceLevel::Red);
        }
        other => panic!("expected Bars, got {other:?}"),
    }
}

#[test]
fn menu_spec_onboarding_demo_disabled_and_json_roundtrip() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let thresholds = Thresholds::default();
    let states = HashMap::new();
    let samples = HashMap::new();

    // Sandboxed onboarding with config error > 76 chars
    let cfg = PacerConfig::default_config(true);
    let long_err = "something went terribly wrong in the configuration file and it needs to wrap cleanly across lines at seventy six characters";
    let menu = MenuSpec::build(
        &states,
        &samples,
        &cfg,
        Some(long_err),
        Some("Prompt copied"),
        true,
        true,
        now,
        0,
        &thresholds,
    );

    assert!(matches!(
        &menu.items[0],
        MenuItemSpec::Banner { text, color: SemanticColor::BannerSuccess } if text == "Prompt copied"
    ));
    let error_lines: Vec<&str> = menu
        .items
        .iter()
        .filter_map(|item| match item {
            MenuItemSpec::Info {
                text,
                color: Some(SemanticColor::BannerError),
            } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(error_lines.len() >= 2);
    assert!(error_lines.iter().all(|l| l.len() <= 76));

    // Has onboarding card + Choose Config Folder (sandboxed) + Open Scripts Folder
    assert!(menu
        .items
        .iter()
        .any(|i| matches!(i, MenuItemSpec::OnboardingCard { .. })));
    assert!(menu.items.iter().any(|i| matches!(
        i,
        MenuItemSpec::Action {
            action: UiAction::OpenScriptsFolder,
            ..
        }
    )));

    // Demo mode disables per-meter toggles in Meters submenu
    let mut demo_cfg = PacerConfig::default_config(false).with_demo_mode(true);
    demo_cfg.meters = vec![sample_meter("m1", "Real Meter", true)];
    let demo_menu = MenuSpec::build(
        &states,
        &samples,
        &demo_cfg,
        None,
        None,
        false,
        false,
        now,
        0,
        &thresholds,
    );
    let meters_sub = demo_menu
        .items
        .iter()
        .find_map(|i| match i {
            MenuItemSpec::Submenu { title, items, .. } if title == "Meters" => Some(items),
            _ => None,
        })
        .expect("Meters submenu present");
    let per_meter = meters_sub
        .iter()
        .find(|i| matches!(i, MenuItemSpec::Action { action: UiAction::ToggleMeter { .. }, .. }))
        .expect("per-meter toggle present");
    assert!(matches!(
        per_meter,
        MenuItemSpec::Action { enabled: false, .. }
    ));

    // Widget disabled without onboarding -> "Widget disabled in config"
    let disabled_cfg = PacerConfig::default_config(false).with_widget_enabled(false);
    let disabled_menu = MenuSpec::build(
        &states,
        &samples,
        &disabled_cfg,
        None,
        None,
        false,
        false,
        now,
        0,
        &thresholds,
    );
    assert!(disabled_menu.items.iter().any(|i| matches!(
        i,
        MenuItemSpec::Info { text, color: None } if text == "Widget disabled in config"
    )));

    // UiSnapshot JSON round-trip
    let snapshot = UiSnapshot {
        status_bar: StatusBarSpec::build(&demo_cfg, &states, false, now, &thresholds),
        menu: demo_menu,
        refresh_interval_seconds: demo_cfg.resolved_thresholds().refresh_interval,
        config_path: "/tmp/config.json".to_string(),
        is_demo_mode: demo_cfg.is_demo_mode(),
        widget_enabled: demo_cfg.is_enabled(),
    };
    let json = serde_json::to_string(&snapshot).expect("serialize UiSnapshot");
    let decoded: UiSnapshot = serde_json::from_str(&json).expect("deserialize UiSnapshot");
    assert_eq!(snapshot, decoded);
}

#[test]
fn chart_geometry_vertical_dividers_for_multi_day_windows() {
    let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
    let meter = sample_meter("claude", "Claude", true);
    let thresholds = Thresholds::default();

    let make_chart = |window_secs: f64| {
        let snap = UsageSnapshot {
            meter_id: MeterId::new("claude"),
            used_percent: 40.0,
            window_seconds: Some(window_secs),
            resets_at: Some(now + Duration::seconds((window_secs * 0.5) as i64)),
            observed_at: now,
            fetched_at: now,
            source: "demo".to_string(),
            detail: None,
            window_inferred: false,
            note: None,
            others: vec![],
            historical_samples: vec![],
        };
        let state = ProviderState {
            snapshot: Some(snap),
            error: None,
            last_attempt: Some(now),
        };
        UsageCardModel::build(&meter, Some(&state), &[], now, 0, &thresholds)
            .chart
            .expect("chart present")
    };

    let chart_7d = make_chart(7.0 * 86_400.0);
    assert_eq!(chart_7d.vertical_dividers.len(), 6);
    for x in &chart_7d.vertical_dividers {
        assert!(*x > chart_7d.plot_rect.min_x() && *x < chart_7d.plot_rect.max_x());
    }

    let chart_5h = make_chart(5.0 * 3600.0);
    assert!(chart_5h.vertical_dividers.is_empty());

    let chart_14d = make_chart(14.0 * 86_400.0);
    assert_eq!(chart_14d.vertical_dividers.len(), 13);

    let chart_30d = make_chart(30.0 * 86_400.0);
    assert!(chart_30d.vertical_dividers.is_empty());
}

#[test]
fn menu_includes_copy_troubleshooting_info_and_controller_handles_it_with_last_status() {
    use crate::diagnostics::{last_status_path, read_last_status};
    use crate::presenter::{AppController, ControllerInit, HostEffect, PlatformKind};

    let dir = std::env::temp_dir().join(format!(
        "pacer-presenter-diag-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let config_path = dir.join("config.json");
    let raw_secret = "sk-ant-api03-supersecretvalue1234567890";
    // Write a config containing an inline secret to verify redaction + error capture.
    std::fs::write(
        &config_path,
        format!(
            r#"{{
  "version": 1,
  "enabled": true,
  "demoMode": false,
  "meters": [
    {{
      "id": "secret-http",
      "name": "Secret HTTP",
      "source": {{
        "type": "http",
        "url": "https://api.example.com/usage?api_key={raw_secret}",
        "headers": {{ "Authorization": "Bearer {raw_secret}" }}
      }}
    }}
  ]
}}"#
        ),
    )
    .expect("write config");

    let now = Utc.with_ymd_and_hms(2026, 12, 22, 10, 0, 0).unwrap();
    let mut ctrl = AppController::new(ControllerInit {
        config_path: config_path.clone(),
        history_path: None,
        scripts_dir: None,
        app_binary_path: "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer"
            .to_string(),
        platform: PlatformKind::MacOSDirect,
        login_item_enabled: false,
        local_offset_secs: 0,
    });

    // Menu includes Copy Troubleshooting Info
    let snap = ctrl.snapshot(now);
    assert!(snap.menu.items.iter().any(|item| matches!(
        item,
        MenuItemSpec::Action {
            action: UiAction::CopyTroubleshootingInfo,
            title,
            enabled: true,
            ..
        } if title == "Copy Troubleshooting Info"
    )));

    // last-status.json was auto-written on init and redacted
    let status_path = last_status_path(&config_path);
    assert!(status_path.exists(), "last-status.json should exist");
    let raw_status = std::fs::read_to_string(&status_path).expect("read last-status.json");
    assert!(
        !raw_status.contains(raw_secret),
        "last-status.json must not contain raw secret"
    );
    let parsed_status = read_last_status(&config_path).expect("parse last-status.json");
    assert!(parsed_status.config_load_failed);
    assert!(parsed_status.config_error.is_some());

    // Handle CopyTroubleshootingInfo action
    let outcome = ctrl.handle_action(UiAction::CopyTroubleshootingInfo, now);
    let copied = outcome
        .effects
        .iter()
        .find_map(|eff| match eff {
            HostEffect::CopyToClipboard { text } => Some(text.as_str()),
            _ => None,
        })
        .expect("CopyToClipboard effect");
    assert!(copied.contains("## Environment"));
    assert!(copied.contains("## Redacted `config.json`"));
    assert!(copied.contains("[REDACTED]"));
    assert!(
        !copied.contains(raw_secret),
        "copied troubleshooting markdown must never contain raw secret"
    );
    assert!(outcome.effects.iter().any(|eff| matches!(
        eff,
        HostEffect::ScheduleBannerClear { after_seconds } if (*after_seconds - 5.0).abs() < 1e-6
    )));
    assert!(outcome.snapshot.menu.items.iter().any(|item| matches!(
        item,
        MenuItemSpec::Banner { text, .. } if text.contains("Troubleshooting info copied")
    )));

    let _ = std::fs::remove_dir_all(&dir);
}
