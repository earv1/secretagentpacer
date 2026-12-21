import Foundation

/// Classifies whether the user still needs to set up real meters, and supplies the guidance copy
/// shown in the menu's onboarding card.
public enum OnboardingState: Equatable, Sendable {
    case noMetersConfigured
    case allMetersDisabled(disabledCount: Int)
    case demoMode
    case configured

    public init(config: PacerConfig) {
        if !config.isEnabled {
            // The user deliberately switched the whole widget off; nothing to onboard.
            self = .configured
        } else if config.isDemoMode {
            self = .demoMode
        } else if config.meters.isEmpty {
            self = .noMetersConfigured
        } else if config.meters.allSatisfy({ !$0.isEnabled }) {
            self = .allMetersDisabled(disabledCount: config.meters.count)
        } else {
            self = .configured
        }
    }

    public var needsOnboarding: Bool { self != .configured }
}

public struct OnboardingGuidance: Equatable, Sendable {
    public var state: OnboardingState
    public var title: String
    public var subtitle: String
    public var steps: [String]
    public var primaryActionLabel: String
    /// Short text for the menu bar item when no real meters are active.
    public var menuBarLabel: String

    public static func make(for state: OnboardingState, sandboxed: Bool) -> OnboardingGuidance? {
        let copyStep = "Copy the Agent Setup Prompt and paste it into Claude Code, Codex, or your coding agent."
        let editStep = sandboxed
            ? "Or choose a config folder and edit config.json yourself."
            : "Or open config.json and add your meters yourself."
        let finishStep = "Your meters appear here within seconds."

        switch state {
        case .configured:
            return nil
        case .noMetersConfigured:
            return OnboardingGuidance(
                state: state,
                title: "Set up your first meter",
                subtitle: "No accounts are connected yet. Three quick steps:",
                steps: [copyStep, editStep, finishStep],
                primaryActionLabel: "Copy Agent Setup Prompt",
                menuBarLabel: "Setup")
        case .allMetersDisabled(let count):
            let noun = count == 1 ? "meter is" : "meters are"
            return OnboardingGuidance(
                state: state,
                title: "Turn on a meter",
                subtitle: "\(count) \(noun) configured but switched off.",
                steps: [
                    "Open Meters below and tick one to enable it.",
                    copyStep,
                    editStep,
                ],
                primaryActionLabel: "Copy Agent Setup Prompt",
                menuBarLabel: "Setup")
        case .demoMode:
            return OnboardingGuidance(
                state: state,
                title: "Demo Mode — sample data shown",
                subtitle: "Connect your real accounts to replace these samples.",
                steps: [
                    copyStep,
                    sandboxed
                        ? "Then turn off Demo Mode under Meters."
                        : "Or open config.json, then turn off Demo Mode under Meters.",
                ],
                primaryActionLabel: "Copy Agent Setup Prompt",
                menuBarLabel: "Demo")
        }
    }
}
