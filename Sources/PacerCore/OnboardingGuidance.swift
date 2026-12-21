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
        let promptChoice = "Copy Agent Setup Prompt — paste into your AI coding agent to connect real meters automatically."
        let sampleFileChoice = sandboxed
            ? "Create Sample File Meter (or choose a config folder) — creates an editable local JSON feed, no coding agent needed."
            : "Create Sample File Meter (or open config.json) — creates an editable local JSON feed, no coding agent needed."
        let demoChoice = "Try Demo Mode — preview sample burn-down pace graphs immediately."

        switch state {
        case .configured:
            return nil
        case .noMetersConfigured:
            return OnboardingGuidance(
                state: state,
                title: "Set up your first meter",
                subtitle: "No accounts are connected yet. Pick a way to start:",
                steps: [promptChoice, sampleFileChoice, demoChoice],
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
                    promptChoice,
                    sampleFileChoice,
                ],
                primaryActionLabel: "Copy Agent Setup Prompt",
                menuBarLabel: "Setup")
        case .demoMode:
            return OnboardingGuidance(
                state: state,
                title: "Demo Mode — sample data shown",
                subtitle: "Sample burn-down graphs are shown below. Ready to connect your real accounts?",
                steps: [
                    "Click Copy Agent Setup Prompt right below and paste it into your AI coding agent to connect your real accounts.",
                    sandboxed
                        ? "Or click Create Sample File Meter / Choose Config Folder… to track your own JSON feed."
                        : "Or click Create Sample File Meter / Open Config File… to add meters yourself.",
                    "Click Exit Demo Mode below anytime to switch back to your own meters.",
                ],
                primaryActionLabel: "Copy Agent Setup Prompt",
                menuBarLabel: "Demo")
        }
    }
}
