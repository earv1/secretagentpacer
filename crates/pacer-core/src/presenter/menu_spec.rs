use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::config::PacerConfig;
use crate::models::{MeterId, ProviderState, UsageSample};
use crate::onboarding::{OnboardingGuidance, OnboardingState};
use crate::presenter::card_model::{OnboardingCardModel, UsageCardModel};
use crate::presenter::colors::SemanticColor;
use crate::presenter::status_bar::StatusBarSpec;
use crate::thresholds::Thresholds;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UiAction {
    RefreshNow,
    CopyAgentSetupPrompt,
    CopyTroubleshootingInfo,
    ToggleDemoMode,
    CreateSampleFileMeter,
    ToggleWidgetEnabled,
    ToggleMeter { id: MeterId },
    OpenConfig,
    ChooseConfigFolder,
    OpenScriptsFolder,
    ToggleLoginItem,
    OpenGitHub,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HostEffect {
    CopyToClipboard { text: String },
    OpenPath { path: String },
    OpenUrl { url: String },
    ChooseConfigFolder,
    OpenScriptsFolder { default_path: String },
    ToggleLoginItem,
    ScheduleBannerClear { after_seconds: f64 },
    QuitApp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MenuItemSpec {
    Banner {
        text: String,
        color: SemanticColor,
    },
    Info {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<SemanticColor>,
    },
    OnboardingCard {
        model: OnboardingCardModel,
    },
    UsageCard {
        model: UsageCardModel,
    },
    Action {
        action: UiAction,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key_equivalent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon_hint: Option<String>,
        emphasized: bool,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<bool>,
    },
    Submenu {
        title: String,
        enabled: bool,
        items: Vec<MenuItemSpec>,
    },
    Separator,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuSpec {
    pub items: Vec<MenuItemSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSnapshot {
    pub status_bar: StatusBarSpec,
    pub menu: MenuSpec,
    pub refresh_interval_seconds: f64,
    pub config_path: String,
    pub is_demo_mode: bool,
    pub widget_enabled: bool,
}

fn wrapped_lines(s: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in s.split_whitespace() {
        let candidate_len = if current.is_empty() {
            word.len()
        } else {
            current.len() + 1 + word.len()
        };
        if candidate_len > width && !current.is_empty() {
            lines.push(current);
            current = word.to_string();
        } else if current.is_empty() {
            current = word.to_string();
        } else {
            current.push(' ');
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

impl MenuSpec {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        states: &HashMap<MeterId, ProviderState>,
        samples: &HashMap<MeterId, Vec<UsageSample>>,
        config: &PacerConfig,
        config_error: Option<&str>,
        status_banner: Option<&str>,
        sandboxed: bool,
        launch_at_login: bool,
        now: DateTime<Utc>,
        local_offset_secs: i32,
        thresholds: &Thresholds,
    ) -> Self {
        let mut items = Vec::new();

        if let Some(banner) = status_banner {
            items.push(MenuItemSpec::Banner {
                text: banner.to_string(),
                color: SemanticColor::BannerSuccess,
            });
            items.push(MenuItemSpec::Separator);
        }

        if let Some(err) = config_error {
            for line in wrapped_lines(&format!("Config error: {err}"), 76) {
                items.push(MenuItemSpec::Info {
                    text: line,
                    color: Some(SemanticColor::BannerError),
                });
            }
            items.push(MenuItemSpec::Separator);
        }

        let onboarding = OnboardingGuidance::make(OnboardingState::from_config(config), sandboxed);
        let has_onboarding = onboarding.is_some();

        if let Some(guidance) = onboarding {
            let demo_title = if config.is_demo_mode() {
                "Exit Demo Mode".to_string()
            } else {
                "Try Demo Mode".to_string()
            };
            items.push(MenuItemSpec::OnboardingCard {
                model: OnboardingCardModel {
                    title: guidance.title,
                    subtitle: guidance.subtitle,
                    steps: guidance.steps,
                    primary_action_label: guidance.primary_action_label.clone(),
                    demo_action_label: demo_title.clone(),
                    show_choose_folder: sandboxed,
                    card_width: 624.0,
                },
            });

            items.push(MenuItemSpec::Action {
                action: UiAction::CopyAgentSetupPrompt,
                title: guidance.primary_action_label,
                key_equivalent: Some("p".to_string()),
                icon_hint: Some("doc.on.clipboard.fill".to_string()),
                emphasized: true,
                enabled: true,
                checked: None,
            });
            items.push(MenuItemSpec::Action {
                action: UiAction::ToggleDemoMode,
                title: demo_title,
                key_equivalent: None,
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: None,
            });
            items.push(MenuItemSpec::Action {
                action: UiAction::CreateSampleFileMeter,
                title: "Create Sample File Meter".to_string(),
                key_equivalent: None,
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: None,
            });
            if sandboxed {
                items.push(MenuItemSpec::Action {
                    action: UiAction::ChooseConfigFolder,
                    title: "Choose Config Folder…".to_string(),
                    key_equivalent: None,
                    icon_hint: None,
                    emphasized: false,
                    enabled: true,
                    checked: None,
                });
            }
            items.push(MenuItemSpec::Action {
                action: UiAction::OpenConfig,
                title: "Open Config File…".to_string(),
                key_equivalent: None,
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: None,
            });
            items.push(MenuItemSpec::Separator);
        }

        let active = config.effective_meters();
        if active.is_empty() && !has_onboarding {
            items.push(MenuItemSpec::Info {
                text: "Widget disabled in config".to_string(),
                color: None,
            });
            items.push(MenuItemSpec::Separator);
        }

        for meter in &active {
            let meter_samples = samples
                .get(&meter.id)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            items.push(MenuItemSpec::UsageCard {
                model: UsageCardModel::build(
                    meter,
                    states.get(&meter.id),
                    meter_samples,
                    now,
                    local_offset_secs,
                    thresholds,
                ),
            });
            items.push(MenuItemSpec::Separator);
        }

        items.push(MenuItemSpec::Action {
            action: UiAction::RefreshNow,
            title: "Refresh now".to_string(),
            key_equivalent: Some("r".to_string()),
            icon_hint: None,
            emphasized: false,
            enabled: !active.is_empty(),
            checked: None,
        });

        if !has_onboarding {
            items.push(MenuItemSpec::Action {
                action: UiAction::CopyAgentSetupPrompt,
                title: "Copy Agent Setup Prompt".to_string(),
                key_equivalent: Some("p".to_string()),
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: None,
            });
        }

        let has_troubleshooting_issue = config_error.is_some()
            || active.iter().any(|m| {
                states
                    .get(&m.id)
                    .and_then(|s| s.error.as_ref())
                    .is_some()
            });
        items.push(MenuItemSpec::Action {
            action: UiAction::CopyTroubleshootingInfo,
            title: "Copy Troubleshooting Info".to_string(),
            key_equivalent: None,
            icon_hint: if has_troubleshooting_issue {
                Some("doc.on.clipboard".to_string())
            } else {
                None
            },
            emphasized: has_troubleshooting_issue,
            enabled: true,
            checked: None,
        });

        let mut meters_submenu = vec![
            MenuItemSpec::Action {
                action: UiAction::ToggleWidgetEnabled,
                title: "Widget Enabled".to_string(),
                key_equivalent: None,
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: Some(config.is_enabled()),
            },
            MenuItemSpec::Action {
                action: UiAction::ToggleDemoMode,
                title: "Demo Mode".to_string(),
                key_equivalent: None,
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: Some(config.is_demo_mode()),
            },
        ];

        if !config.meters.is_empty() {
            meters_submenu.push(MenuItemSpec::Separator);
            for meter in &config.meters {
                meters_submenu.push(MenuItemSpec::Action {
                    action: UiAction::ToggleMeter {
                        id: meter.id.clone(),
                    },
                    title: meter.name.clone(),
                    key_equivalent: None,
                    icon_hint: None,
                    emphasized: false,
                    enabled: !config.is_demo_mode(),
                    checked: Some(meter.is_enabled()),
                });
            }
        }

        items.push(MenuItemSpec::Submenu {
            title: "Meters".to_string(),
            enabled: true,
            items: meters_submenu,
        });

        items.push(MenuItemSpec::Action {
            action: UiAction::OpenConfig,
            title: "Open Config…".to_string(),
            key_equivalent: None,
            icon_hint: None,
            emphasized: false,
            enabled: true,
            checked: None,
        });

        if sandboxed {
            items.push(MenuItemSpec::Action {
                action: UiAction::ChooseConfigFolder,
                title: "Choose Config Folder…".to_string(),
                key_equivalent: None,
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: None,
            });
            items.push(MenuItemSpec::Action {
                action: UiAction::OpenScriptsFolder,
                title: "Open Scripts Folder…".to_string(),
                key_equivalent: None,
                icon_hint: None,
                emphasized: false,
                enabled: true,
                checked: None,
            });
        }

        items.push(MenuItemSpec::Action {
            action: UiAction::ToggleLoginItem,
            title: "Launch at login".to_string(),
            key_equivalent: None,
            icon_hint: None,
            emphasized: false,
            enabled: true,
            checked: Some(launch_at_login),
        });

        items.push(MenuItemSpec::Separator);

        items.push(MenuItemSpec::Action {
            action: UiAction::OpenGitHub,
            title: "View on GitHub…".to_string(),
            key_equivalent: None,
            icon_hint: None,
            emphasized: false,
            enabled: true,
            checked: None,
        });

        items.push(MenuItemSpec::Action {
            action: UiAction::Quit,
            title: "Quit SecretAgentPacer".to_string(),
            key_equivalent: Some("q".to_string()),
            icon_hint: None,
            emphasized: false,
            enabled: true,
            checked: None,
        });

        Self { items }
    }
}
