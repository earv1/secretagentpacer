use crate::config::PacerConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnboardingState {
    NoMetersConfigured,
    AllMetersDisabled { disabled_count: usize },
    DemoMode,
    Configured,
}

impl OnboardingState {
    pub fn from_config(config: &PacerConfig) -> Self {
        if !config.is_enabled() {
            Self::Configured
        } else if config.is_demo_mode() {
            Self::DemoMode
        } else if config.meters.is_empty() {
            Self::NoMetersConfigured
        } else if config.meters.iter().all(|m| !m.is_enabled()) {
            Self::AllMetersDisabled {
                disabled_count: config.meters.len(),
            }
        } else {
            Self::Configured
        }
    }

    pub fn needs_onboarding(self) -> bool {
        self != Self::Configured
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingGuidance {
    pub state: OnboardingState,
    pub title: String,
    pub subtitle: String,
    pub steps: Vec<String>,
    pub primary_action_label: String,
    pub menu_bar_label: String,
}

impl OnboardingGuidance {
    pub fn make(state: OnboardingState, sandboxed: bool) -> Option<Self> {
        let prompt_choice = "Copy Agent Setup Prompt — paste into your AI coding agent to connect real meters automatically.".to_string();
        let sample_file_choice = if sandboxed {
            "Create Sample File Meter (or choose a config folder) — creates an editable local JSON feed, no coding agent needed.".to_string()
        } else {
            "Create Sample File Meter (or open config.json) — creates an editable local JSON feed, no coding agent needed.".to_string()
        };
        let demo_choice = "Try Demo Mode — preview sample burn-down pace graphs immediately.".to_string();

        match state {
            OnboardingState::Configured => None,
            OnboardingState::NoMetersConfigured => Some(Self {
                state,
                title: "Set up your first meter".to_string(),
                subtitle: "No accounts are connected yet. Pick a way to start:".to_string(),
                steps: vec![prompt_choice, sample_file_choice, demo_choice],
                primary_action_label: "Copy Agent Setup Prompt".to_string(),
                menu_bar_label: "Setup".to_string(),
            }),
            OnboardingState::AllMetersDisabled { disabled_count } => {
                let noun = if disabled_count == 1 {
                    "meter is"
                } else {
                    "meters are"
                };
                Some(Self {
                    state,
                    title: "Turn on a meter".to_string(),
                    subtitle: format!("{disabled_count} {noun} configured but switched off."),
                    steps: vec![
                        "Open Meters below and tick one to enable it.".to_string(),
                        prompt_choice,
                        sample_file_choice,
                    ],
                    primary_action_label: "Copy Agent Setup Prompt".to_string(),
                    menu_bar_label: "Setup".to_string(),
                })
            }
            OnboardingState::DemoMode => Some(Self {
                state,
                title: "Demo Mode — sample data shown".to_string(),
                subtitle: "Sample burn-down graphs are shown below. Ready to connect your real accounts?".to_string(),
                steps: vec![
                    "Click Copy Agent Setup Prompt right below and paste it into your AI coding agent to connect your real accounts.".to_string(),
                    if sandboxed {
                        "Or click Create Sample File Meter / Choose Config Folder… to track your own JSON feed.".to_string()
                    } else {
                        "Or click Create Sample File Meter / Open Config File… to add meters yourself.".to_string()
                    },
                    "Click Exit Demo Mode below anytime to switch back to your own meters.".to_string(),
                ],
                primary_action_label: "Copy Agent Setup Prompt".to_string(),
                menu_bar_label: "Demo".to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{MeterConfig, MeterSourceConfig, MeterSourceType};
    use crate::models::MeterId;

    fn meter(id: &str, enabled: bool) -> MeterConfig {
        MeterConfig {
            id: MeterId::new(id),
            name: id.to_string(),
            enabled: Some(enabled),
            source: MeterSourceConfig::new(MeterSourceType::Claude),
        }
    }

    #[test]
    fn onboarding_states_and_copy() {
        assert_eq!(
            OnboardingState::from_config(&PacerConfig::default_config(false)),
            OnboardingState::NoMetersConfigured
        );
        let all_off = PacerConfig {
            meters: vec![meter("a", false), meter("b", false)],
            ..PacerConfig::default_config(false)
        };
        assert_eq!(
            OnboardingState::from_config(&all_off),
            OnboardingState::AllMetersDisabled { disabled_count: 2 }
        );
        let demo = PacerConfig::default_config(false).with_demo_mode(true);
        assert_eq!(OnboardingState::from_config(&demo), OnboardingState::DemoMode);

        let direct = OnboardingGuidance::make(OnboardingState::NoMetersConfigured, false).unwrap();
        let sandbox = OnboardingGuidance::make(OnboardingState::NoMetersConfigured, true).unwrap();
        assert_eq!(direct.menu_bar_label, "Setup");
        assert_ne!(direct.steps, sandbox.steps);
    }
}
