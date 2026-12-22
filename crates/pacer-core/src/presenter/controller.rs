use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::agent_prompt::{AgentPrompt, TargetPlatform};
use crate::config::PacerConfig;
use crate::diagnostics::{
    DiagnosticBundle, LastStatusReport, build_last_status_report, last_status_path,
    read_redacted_config, render_troubleshooting_markdown, write_last_status,
};
use crate::history::UsageHistoryStore;
use crate::models::{MeterId, UsageSnapshot};
use crate::presenter::menu_spec::{HostEffect, MenuSpec, UiAction, UiSnapshot};
use crate::presenter::status_bar::StatusBarSpec;
use crate::providers::factory::{ProviderFactory, ProviderFactoryContext, default_scripts_dir};
use crate::providers::script_runner::ScriptRunner;
use crate::providers::store::MeterStore;
use crate::providers::{ProviderError, UsageProvider};
use crate::sample_meter::SampleMeterTemplate;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlatformKind {
    MacOSDirect,
    MacOSSandboxed,
    Windows,
    Linux,
}

impl PlatformKind {
    pub fn is_sandboxed(self) -> bool {
        matches!(self, Self::MacOSSandboxed)
    }

    pub fn to_target_platform(self) -> TargetPlatform {
        match self {
            Self::MacOSDirect | Self::MacOSSandboxed => TargetPlatform::MacOS,
            Self::Windows => TargetPlatform::Windows,
            Self::Linux => TargetPlatform::Linux,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ControllerInit {
    pub config_path: PathBuf,
    pub history_path: Option<PathBuf>,
    pub scripts_dir: Option<PathBuf>,
    pub app_binary_path: String,
    pub platform: PlatformKind,
    pub login_item_enabled: bool,
    pub local_offset_secs: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RefreshPlan {
    None,
    All { force: bool },
    Ids { ids: Vec<MeterId>, force: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerOutcome {
    pub snapshot: UiSnapshot,
    pub effects: Vec<HostEffect>,
    pub refresh: RefreshPlan,
}

pub struct AppController {
    config: PacerConfig,
    config_path: PathBuf,
    applied_base_dir: Option<PathBuf>,
    config_load_failed: bool,
    config_error: Option<String>,
    status_banner: Option<String>,
    scripts_dir: Option<PathBuf>,
    app_binary_path: String,
    platform: PlatformKind,
    login_item_enabled: bool,
    local_offset_secs: i32,
    context: ProviderFactoryContext,
    pub store: MeterStore,
}

impl AppController {
    pub fn new(init: ControllerInit) -> Self {
        Self::new_with_script_runner(init, None)
    }

    pub fn new_with_script_runner(
        init: ControllerInit,
        script_runner: Option<Arc<dyn ScriptRunner>>,
    ) -> Self {
        let sandboxed = init.platform.is_sandboxed();
        let (config, config_load_failed, config_error) =
            match PacerConfig::load(&init.config_path, sandboxed) {
                Ok(loaded) => {
                    let issues = loaded.validate(sandboxed);
                    let err = if issues.is_empty() {
                        None
                    } else {
                        Some(issues.join("; "))
                    };
                    (loaded, false, err)
                }
                Err(e) => (
                    PacerConfig::default_config(sandboxed),
                    true,
                    Some(e.to_string()),
                ),
            };

        let base_dir = init.config_path.parent().map(|p| p.to_path_buf());
        let mut context = ProviderFactoryContext::new(
            base_dir.clone(),
            sandboxed,
            config.resolved_thresholds(),
        );
        context.local_offset_secs = init.local_offset_secs;
        if let Some(sr) = script_runner {
            context.script_runner = sr;
        }
        let history = Arc::new(UsageHistoryStore::new(init.history_path));
        let factory = ProviderFactory;
        let store = MeterStore::new(&config, history, factory, &context);

        let ctrl = Self {
            config,
            config_path: init.config_path,
            applied_base_dir: base_dir,
            config_load_failed,
            config_error,
            status_banner: None,
            scripts_dir: init.scripts_dir,
            app_binary_path: init.app_binary_path,
            platform: init.platform,
            login_item_enabled: init.login_item_enabled,
            local_offset_secs: init.local_offset_secs,
            context,
            store,
        };
        ctrl.persist_last_status(Utc::now());
        ctrl
    }

    pub fn last_status_report(&self, now: DateTime<Utc>) -> LastStatusReport {
        let sandboxed = self.platform.is_sandboxed();
        let validation_issues = if self.config_load_failed {
            Vec::new()
        } else {
            self.config.validate(sandboxed)
        };
        let thresholds = self.config.resolved_thresholds();
        let samples = self.store.all_samples();
        build_last_status_report(
            &self.config,
            &self.config_path,
            self.config_load_failed,
            self.config_error.as_deref(),
            validation_issues,
            &self.store.states,
            &samples,
            self.platform,
            env!("CARGO_PKG_VERSION"),
            now,
            &thresholds,
        )
    }

    pub fn diagnostic_bundle(&self, now: DateTime<Utc>) -> DiagnosticBundle {
        let status = self.last_status_report(now);
        let redacted = read_redacted_config(&self.config_path);
        DiagnosticBundle {
            generated_at: now,
            source: "app".to_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            platform: self.platform,
            sandboxed: self.platform.is_sandboxed(),
            config_path: self.config_path.to_string_lossy().to_string(),
            last_status_path: last_status_path(&self.config_path)
                .to_string_lossy()
                .to_string(),
            scripts_dir: self
                .scripts_dir
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            status,
            gui_last_status: None,
            redacted_config: redacted.content,
            config_read_error: redacted.read_error,
        }
    }

    fn persist_last_status(&self, now: DateTime<Utc>) {
        let report = self.last_status_report(now);
        write_last_status(&self.config_path, &report);
    }

    pub fn config(&self) -> &PacerConfig {
        &self.config
    }

    pub fn config_load_failed(&self) -> bool {
        self.config_load_failed
    }

    pub fn config_error(&self) -> Option<&str> {
        self.config_error.as_deref()
    }

    pub fn can_save_config(&mut self) -> bool {
        if !self.config_load_failed {
            return true;
        }
        let detail = self
            .config_error
            .as_deref()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default();
        self.status_banner = Some(format!(
            "config.json has an error{detail} — fix it before using menu toggles; your file was left untouched"
        ));
        false
    }

    pub fn snapshot(&self, now: DateTime<Utc>) -> UiSnapshot {
        let thresholds = self.config.resolved_thresholds();
        let samples = self.store.all_samples();
        let sandboxed = self.platform.is_sandboxed();
        let status_bar = StatusBarSpec::build(
            &self.config,
            &self.store.states,
            sandboxed,
            now,
            &thresholds,
        );
        let menu = MenuSpec::build(
            &self.store.states,
            &samples,
            &self.config,
            self.config_error.as_deref(),
            self.status_banner.as_deref(),
            sandboxed,
            self.login_item_enabled,
            now,
            self.local_offset_secs,
            &thresholds,
        );
        UiSnapshot {
            status_bar,
            menu,
            refresh_interval_seconds: thresholds.refresh_interval,
            config_path: self.config_path.to_string_lossy().to_string(),
            is_demo_mode: self.config.is_demo_mode(),
            widget_enabled: self.config.is_enabled(),
        }
    }

    pub fn handle_action(&mut self, action: UiAction, now: DateTime<Utc>) -> ControllerOutcome {
        let mut effects = Vec::new();
        let mut refresh = RefreshPlan::None;

        match action {
            UiAction::RefreshNow => {
                refresh = RefreshPlan::All { force: true };
            }
            UiAction::CopyAgentSetupPrompt => {
                let scripts_path_str = self
                    .scripts_dir
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string());
                let prompt = AgentPrompt::render(
                    self.platform.is_sandboxed(),
                    &self.config_path.to_string_lossy(),
                    scripts_path_str.as_deref(),
                    &self.app_binary_path,
                    self.platform.to_target_platform(),
                );
                self.status_banner = Some(
                    "Copied Agent Setup Prompt — paste into Claude Code, Codex, or pi".to_string(),
                );
                effects.push(HostEffect::CopyToClipboard { text: prompt });
                effects.push(HostEffect::ScheduleBannerClear { after_seconds: 6.0 });
            }
            UiAction::CopyTroubleshootingInfo => {
                let bundle = self.diagnostic_bundle(now);
                let text = render_troubleshooting_markdown(&bundle);
                self.status_banner = Some(
                    "Troubleshooting info copied — paste into any AI chat".to_string(),
                );
                effects.push(HostEffect::CopyToClipboard { text });
                effects.push(HostEffect::ScheduleBannerClear { after_seconds: 5.0 });
            }
            UiAction::ToggleDemoMode => {
                if self.can_save_config() {
                    let next = self.config.with_demo_mode(!self.config.is_demo_mode());
                    if self.save_and_apply(next, now) {
                        refresh = RefreshPlan::All { force: true };
                    }
                } else {
                    effects.push(HostEffect::ScheduleBannerClear { after_seconds: 6.0 });
                }
            }
            UiAction::ToggleWidgetEnabled => {
                if self.can_save_config() {
                    let will_enable = !self.config.is_enabled();
                    let next = self.config.with_widget_enabled(will_enable);
                    if self.save_and_apply(next, now) && will_enable {
                        refresh = RefreshPlan::All { force: true };
                    }
                } else {
                    effects.push(HostEffect::ScheduleBannerClear { after_seconds: 6.0 });
                }
            }
            UiAction::ToggleMeter { id } => {
                if self.can_save_config() {
                    let current = self
                        .config
                        .meters
                        .iter()
                        .find(|m| m.id == id)
                        .map(|m| m.is_enabled())
                        .unwrap_or(false);
                    let next_enabled = !current;
                    let next = self.config.with_meter_enabled(next_enabled, &id);
                    if self.save_and_apply(next, now) && next_enabled {
                        refresh = RefreshPlan::Ids {
                            ids: vec![id],
                            force: true,
                        };
                    }
                } else {
                    effects.push(HostEffect::ScheduleBannerClear { after_seconds: 6.0 });
                }
            }
            UiAction::CreateSampleFileMeter => {
                if self.can_save_config() {
                    match self.create_sample_meter_files(now) {
                        Ok(()) => {
                            let next = SampleMeterTemplate::upserting_sample_meter(&self.config);
                            if self.save_and_apply(next, now) {
                                self.status_banner = Some(
                                    "Created Sample File Meter (feeds/sample-meter.json)"
                                        .to_string(),
                                );
                                effects.push(HostEffect::ScheduleBannerClear {
                                    after_seconds: 6.0,
                                });
                                refresh = RefreshPlan::Ids {
                                    ids: vec![MeterId::new(SampleMeterTemplate::METER_ID)],
                                    force: true,
                                };
                            }
                        }
                        Err(err) => {
                            self.status_banner =
                                Some(format!("Failed to create sample meter: {err}"));
                            effects.push(HostEffect::ScheduleBannerClear { after_seconds: 6.0 });
                        }
                    }
                } else {
                    effects.push(HostEffect::ScheduleBannerClear { after_seconds: 6.0 });
                }
            }
            UiAction::OpenConfig => {
                effects.push(HostEffect::OpenPath {
                    path: self.config_path.to_string_lossy().to_string(),
                });
            }
            UiAction::ChooseConfigFolder => {
                effects.push(HostEffect::ChooseConfigFolder);
            }
            UiAction::OpenScriptsFolder => {
                let default_path = self
                    .scripts_dir
                    .clone()
                    .unwrap_or_else(default_scripts_dir)
                    .to_string_lossy()
                    .to_string();
                effects.push(HostEffect::OpenScriptsFolder { default_path });
            }
            UiAction::ToggleLoginItem => {
                effects.push(HostEffect::ToggleLoginItem);
            }
            UiAction::OpenGitHub => {
                effects.push(HostEffect::OpenUrl {
                    url: "https://github.com/earv1/secretagentpacer".to_string(),
                });
            }
            UiAction::Quit => {
                effects.push(HostEffect::QuitApp);
            }
        }

        ControllerOutcome {
            snapshot: self.snapshot(now),
            effects,
            refresh,
        }
    }

    pub fn reload_config_from_disk(&mut self, now: DateTime<Utc>) -> ControllerOutcome {
        self.reload_config_from_disk_inner(now, false)
    }

    fn reload_config_from_disk_inner(
        &mut self,
        now: DateTime<Utc>,
        force_persist: bool,
    ) -> ControllerOutcome {
        let prev_load_failed = self.config_load_failed;
        let prev_error = self.config_error.clone();
        let prev_ids: HashSet<MeterId> = self
            .config
            .effective_meters()
            .into_iter()
            .map(|m| m.id)
            .collect();
        let sandboxed = self.platform.is_sandboxed();
        let base_dir = self.config_path.parent().map(|p| p.to_path_buf());

        let mut changed = false;
        let mut refresh = RefreshPlan::None;
        match PacerConfig::load(&self.config_path, sandboxed) {
            Ok(loaded) => {
                let issues = loaded.validate(sandboxed);
                self.config_error = if issues.is_empty() {
                    None
                } else {
                    Some(issues.join("; "))
                };
                self.config_load_failed = false;
                changed = loaded != self.config || base_dir != self.applied_base_dir;
                self.config = loaded;
                if changed {
                    self.applied_base_dir = base_dir.clone();
                    self.context.config_base_dir = base_dir;
                    self.context.thresholds = self.config.resolved_thresholds();
                    self.store.apply_config(&self.config, &self.context);

                    let new_ids: Vec<MeterId> = self
                        .config
                        .effective_meters()
                        .into_iter()
                        .map(|m| m.id)
                        .filter(|id| !prev_ids.contains(id))
                        .collect();
                    if !new_ids.is_empty() {
                        refresh = RefreshPlan::Ids {
                            ids: new_ids,
                            force: true,
                        };
                    }
                }
            }
            Err(e) => {
                self.config_load_failed = true;
                self.config_error = Some(e.to_string());
            }
        }

        if force_persist
            || changed
            || self.config_load_failed != prev_load_failed
            || self.config_error != prev_error
        {
            self.persist_last_status(now);
        }
        ControllerOutcome {
            snapshot: self.snapshot(now),
            effects: Vec::new(),
            refresh,
        }
    }

    pub fn set_config_path(&mut self, path: PathBuf, now: DateTime<Utc>) -> ControllerOutcome {
        let path_changed = self.config_path != path;
        self.config_path = path;
        let outcome = self.reload_config_from_disk_inner(now, path_changed);
        ControllerOutcome {
            snapshot: outcome.snapshot,
            effects: outcome.effects,
            refresh: RefreshPlan::All { force: true },
        }
    }

    pub fn set_login_item_result(
        &mut self,
        enabled: bool,
        error: Option<String>,
        now: DateTime<Utc>,
    ) -> ControllerOutcome {
        self.login_item_enabled = enabled;
        let mut effects = Vec::new();
        if let Some(err) = error {
            self.status_banner = Some(format!("Login item update failed: {err}"));
            effects.push(HostEffect::ScheduleBannerClear { after_seconds: 6.0 });
        }
        ControllerOutcome {
            snapshot: self.snapshot(now),
            effects,
            refresh: RefreshPlan::None,
        }
    }

    pub fn clear_banner(&mut self, now: DateTime<Utc>) -> UiSnapshot {
        self.status_banner = None;
        self.snapshot(now)
    }

    pub fn begin_refresh(
        &mut self,
        plan: RefreshPlan,
        now: DateTime<Utc>,
    ) -> Vec<Arc<dyn UsageProvider>> {
        match plan {
            RefreshPlan::None => Vec::new(),
            RefreshPlan::All { force } => self.store.begin_refresh(None, now, force),
            RefreshPlan::Ids { ids, force } => {
                let set: HashSet<MeterId> = ids.into_iter().collect();
                self.store.begin_refresh(Some(&set), now, force)
            }
        }
    }

    pub fn finish_refresh(
        &mut self,
        results: Vec<(MeterId, Result<UsageSnapshot, ProviderError>)>,
        now: DateTime<Utc>,
    ) -> UiSnapshot {
        self.store.finish_refresh(results, now);
        self.persist_last_status(now);
        self.snapshot(now)
    }

    pub async fn refresh(&mut self, plan: RefreshPlan, now: DateTime<Utc>) -> UiSnapshot {
        let due = self.begin_refresh(plan, now);
        if due.is_empty() {
            self.persist_last_status(now);
            return self.snapshot(now);
        }
        let results = MeterStore::execute_refresh_tasks(due, now).await;
        self.finish_refresh(results, now)
    }

    fn save_and_apply(&mut self, next: PacerConfig, now: DateTime<Utc>) -> bool {
        if let Err(err) = next.save(&self.config_path) {
            self.status_banner = Some(format!("Failed to save config.json: {err}"));
            return false;
        }
        let sandboxed = self.platform.is_sandboxed();
        let issues = next.validate(sandboxed);
        self.config_error = if issues.is_empty() {
            None
        } else {
            Some(issues.join("; "))
        };
        self.config_load_failed = false;
        let base_dir = self.config_path.parent().map(|p| p.to_path_buf());
        self.applied_base_dir = base_dir.clone();
        self.context.config_base_dir = base_dir;
        self.context.thresholds = next.resolved_thresholds();
        self.config = next;
        self.store.apply_config(&self.config, &self.context);
        self.persist_last_status(now);
        true
    }

    fn create_sample_meter_files(&self, now: DateTime<Utc>) -> Result<(), String> {
        let base_dir = self
            .config_path
            .parent()
            .ok_or_else(|| "Invalid config path".to_string())?;
        let feed_path = base_dir.join(SampleMeterTemplate::RELATIVE_FEED_PATH);
        if let Some(parent) = feed_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if !feed_path.exists() {
            let json = SampleMeterTemplate::payload_json(now).map_err(|e| e.to_string())?;
            fs::write(&feed_path, json).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenter::menu_spec::MenuItemSpec;

    fn make_init(config_path: PathBuf) -> ControllerInit {
        ControllerInit {
            config_path,
            history_path: None,
            scripts_dir: None,
            app_binary_path: "/usr/local/bin/pacer".to_string(),
            platform: PlatformKind::Linux,
            login_item_enabled: false,
            local_offset_secs: 0,
        }
    }

    #[test]
    fn broken_config_blocks_toggles_and_recovers_on_reload() {
        let dir = std::env::temp_dir().join(format!("pacer-ctrl-1-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        fs::write(&cfg_path, "{ not valid json").unwrap();

        let now = Utc::now();
        let mut ctrl = AppController::new(make_init(cfg_path.clone()));
        assert!(ctrl.config_load_failed());
        assert!(ctrl.config_error().is_some());

        // ToggleDemoMode must be blocked and leave broken file untouched
        let out = ctrl.handle_action(UiAction::ToggleDemoMode, now);
        assert_eq!(out.refresh, RefreshPlan::None);
        assert!(out
            .effects
            .iter()
            .any(|e| matches!(e, HostEffect::ScheduleBannerClear { .. })));
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), "{ not valid json");

        // Fix config on disk and reload
        let valid = PacerConfig::default_config(false);
        valid.save(&cfg_path).unwrap();
        let reloaded = ctrl.reload_config_from_disk(now);
        assert!(!ctrl.config_load_failed());
        assert!(ctrl.config_error().is_none());
        assert_eq!(reloaded.refresh, RefreshPlan::None);

        // Now ToggleDemoMode works
        let toggled = ctrl.handle_action(UiAction::ToggleDemoMode, now);
        assert_eq!(toggled.refresh, RefreshPlan::All { force: true });
        assert!(toggled.snapshot.is_demo_mode);
    }

    #[test]
    fn copy_agent_prompt_and_create_sample_meter() {
        let dir = std::env::temp_dir().join(format!("pacer-ctrl-2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        PacerConfig::default_config(false).save(&cfg_path).unwrap();

        let now = Utc::now();
        let mut ctrl = AppController::new(make_init(cfg_path.clone()));

        let prompt_out = ctrl.handle_action(UiAction::CopyAgentSetupPrompt, now);
        assert!(prompt_out
            .effects
            .iter()
            .any(|e| matches!(e, HostEffect::CopyToClipboard { .. })));
        assert!(prompt_out.snapshot.menu.items.iter().any(|item| {
            matches!(item, MenuItemSpec::Banner { text, .. } if text.contains("Copied Agent Setup Prompt"))
        }));

        let sample_out = ctrl.handle_action(UiAction::CreateSampleFileMeter, now);
        assert!(dir.join(SampleMeterTemplate::RELATIVE_FEED_PATH).exists());
        assert!(!sample_out.snapshot.is_demo_mode);
        assert_eq!(
            sample_out.refresh,
            RefreshPlan::Ids {
                ids: vec![MeterId::new(SampleMeterTemplate::METER_ID)],
                force: true
            }
        );
    }
    #[test]
    fn reload_config_from_disk_skips_last_status_write_when_unchanged_and_writes_on_changes() {
        let dir = std::env::temp_dir().join(format!("pacer-ctrl-3-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        PacerConfig::default_config(false).save(&cfg_path).unwrap();

        let now = Utc::now();
        let mut ctrl = AppController::new(make_init(cfg_path.clone()));
        let status_path = last_status_path(&cfg_path);
        assert!(status_path.exists());

        // Write a sentinel to last-status.json; unchanged reload must NOT touch it.
        fs::write(&status_path, "sentinel-unchanged").unwrap();
        ctrl.reload_config_from_disk(now);
        assert_eq!(fs::read_to_string(&status_path).unwrap(), "sentinel-unchanged");

        // Changing config.json MUST rewrite last-status.json.
        PacerConfig::default_config(false)
            .with_demo_mode(true)
            .save(&cfg_path)
            .unwrap();
        ctrl.reload_config_from_disk(now);
        let after_change = fs::read_to_string(&status_path).unwrap();
        assert_ne!(after_change, "sentinel-unchanged");
        let parsed: LastStatusReport = serde_json::from_str(&after_change).unwrap();
        assert!(parsed.demo_mode);

        // Reloading again with no further change must NOT touch last-status.json.
        fs::write(&status_path, "sentinel-unchanged-2").unwrap();
        ctrl.reload_config_from_disk(now);
        assert_eq!(fs::read_to_string(&status_path).unwrap(), "sentinel-unchanged-2");

        // Breaking config.json MUST rewrite last-status.json with config_load_failed = true.
        fs::write(&cfg_path, "{ broken json").unwrap();
        ctrl.reload_config_from_disk(now);
        let after_break = fs::read_to_string(&status_path).unwrap();
        assert_ne!(after_break, "sentinel-unchanged-2");
        let parsed: LastStatusReport = serde_json::from_str(&after_break).unwrap();
        assert!(parsed.config_load_failed);

        // Reloading again while still broken with the exact same error must NOT rewrite.
        fs::write(&status_path, "sentinel-still-broken").unwrap();
        ctrl.reload_config_from_disk(now);
        assert_eq!(fs::read_to_string(&status_path).unwrap(), "sentinel-still-broken");

        // Recovering config.json MUST rewrite last-status.json with config_load_failed = false.
        PacerConfig::default_config(false).save(&cfg_path).unwrap();
        ctrl.reload_config_from_disk(now);
        let after_recover = fs::read_to_string(&status_path).unwrap();
        assert_ne!(after_recover, "sentinel-still-broken");
        let parsed: LastStatusReport = serde_json::from_str(&after_recover).unwrap();
        assert!(!parsed.config_load_failed);

        // Switching config path via set_config_path MUST persist last-status.json in the new dir.
        let dir2 = std::env::temp_dir().join(format!("pacer-ctrl-3b-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir2);
        fs::create_dir_all(&dir2).unwrap();
        let cfg_path_2 = dir2.join("config.json");
        PacerConfig::default_config(false).save(&cfg_path_2).unwrap();
        ctrl.set_config_path(cfg_path_2.clone(), now);
        assert!(last_status_path(&cfg_path_2).exists());

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }
}
