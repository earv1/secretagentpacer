pub mod canvas;
pub mod paint_card;
pub mod paint_flyout;
pub mod paint_status_icon;
pub mod theme;

pub use canvas::{Canvas, FontSet, FontWeight};
pub use paint_flyout::{
    build_demo_preview_snapshot, build_onboarding_preview_snapshot, paint_flyout,
    render_preview_pngs, save_pixmap_png, HitTarget, FLYOUT_WIDTH,
};
pub use paint_status_icon::{paint_status_icon, paint_status_icon_bgra, STATUS_ICON_SIZE};
pub use theme::{ThemeMode, ThemePalette};

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use chrono::{TimeZone, Utc};
    use pacer_core::config::{MeterConfig, MeterSourceConfig, MeterSourceType, PacerConfig};
    use pacer_core::models::{MeterId, ProviderState, UsageSnapshot};
    use pacer_core::presenter::{StatusBarSpec, StatusBarVisual, UiAction};
    use pacer_core::thresholds::Thresholds;

    use super::*;

    #[test]
    fn bundled_inter_fonts_load_and_measure() {
        let fonts = FontSet::global();
        let canvas = Canvas::new(100.0, 40.0, 2.0).expect("canvas");
        for weight in [FontWeight::Regular, FontWeight::SemiBold, FontWeight::Bold] {
            let _ = fonts.get(weight);
            let (w, h) = canvas.measure_text("SecretAgentPacer 42%", 13.0, weight);
            assert!(w > 20.0);
            assert!(h > 10.0);
        }
    }

    #[test]
    fn status_icon_renders_32x32_for_all_three_visual_states() {
        let now = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
        let thresholds = Thresholds::default();
        let states = HashMap::new();

        // 1. SetupPill
        let empty_cfg = PacerConfig::default_config(false);
        let setup_spec = StatusBarSpec::build(&empty_cfg, &states, false, now, &thresholds);
        assert!(matches!(setup_spec.visual, StatusBarVisual::SetupPill { .. }));
        let setup_pix = paint_status_icon(&setup_spec, ThemeMode::Dark);
        assert_eq!(setup_pix.width(), 32);
        assert_eq!(setup_pix.height(), 32);
        assert!(setup_pix.pixels().iter().any(|p| p.alpha() > 0));
        assert_eq!(paint_status_icon_bgra(&setup_spec, ThemeMode::Light).len(), 32 * 32 * 4);

        // 2. EmptyOutline
        let disabled_cfg = empty_cfg.with_widget_enabled(false);
        let outline_spec = StatusBarSpec::build(&disabled_cfg, &states, false, now, &thresholds);
        assert!(matches!(
            outline_spec.visual,
            StatusBarVisual::EmptyOutline { .. }
        ));
        let outline_pix = paint_status_icon(&outline_spec, ThemeMode::Light);
        assert_eq!(outline_pix.width(), 32);
        assert_eq!(outline_pix.height(), 32);
        assert!(outline_pix.pixels().iter().any(|p| p.alpha() > 0));

        // 3. Bars
        let mut active_cfg = PacerConfig::default_config(false);
        active_cfg.meters = vec![
            MeterConfig {
                id: MeterId::new("m1"),
                name: "M1".to_string(),
                enabled: Some(true),
                source: MeterSourceConfig::new(MeterSourceType::Claude),
            },
            MeterConfig {
                id: MeterId::new("m2"),
                name: "M2".to_string(),
                enabled: Some(true),
                source: MeterSourceConfig::new(MeterSourceType::Codex),
            },
        ];
        let mut active_states = HashMap::new();
        active_states.insert(
            MeterId::new("m1"),
            ProviderState {
                snapshot: Some(UsageSnapshot {
                    meter_id: MeterId::new("m1"),
                    used_percent: 35.0,
                    window_seconds: None,
                    resets_at: None,
                    observed_at: now,
                    fetched_at: now,
                    source: "claude".to_string(),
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
        assert!(matches!(bars_spec.visual, StatusBarVisual::Bars { .. }));
        let bars_pix = paint_status_icon(&bars_spec, ThemeMode::Dark);
        assert_eq!(bars_pix.width(), 32);
        assert_eq!(bars_pix.height(), 32);
        assert!(bars_pix.pixels().iter().any(|p| p.alpha() > 0));
    }

    #[test]
    fn flyout_hit_targets_are_non_overlapping_and_hover_renders() {
        let demo = build_demo_preview_snapshot();
        let (pix, targets) =
            paint_flyout(&demo, ThemeMode::Dark, 2.0, Some(&UiAction::RefreshNow));
        assert!(pix.width() == 1248);
        assert!(pix.height() > 400);
        assert!(!targets.is_empty());

        for i in 0..targets.len() {
            for j in (i + 1)..targets.len() {
                assert!(
                    !targets[i].rect.intersects(&targets[j].rect),
                    "overlapping hit targets: {:?} and {:?}",
                    targets[i],
                    targets[j]
                );
            }
        }
    }

    #[test]
    fn render_preview_pngs_writes_all_four_non_empty_files() {
        let out_dir = PathBuf::from("/tmp/pacer-ui-preview");
        render_preview_pngs(&out_dir).expect("render_preview_pngs");
        for name in [
            "preview-dark.png",
            "preview-light.png",
            "onboarding-dark.png",
            "onboarding-light.png",
        ] {
            let p = out_dir.join(name);
            let meta = std::fs::metadata(&p).expect("preview png metadata");
            assert!(meta.len() > 5_000, "{} was unexpectedly small: {} bytes", name, meta.len());
        }
    }
}
