import CPacerFFI
import Foundation

private struct OnboardingReq: Encodable {
    let config: PacerConfig
    let sandboxed: Bool
}

private struct OnboardingResp: Decodable {
    let state: OnboardingState
    let guidance: OnboardingGuidance?
}

/// Classifies whether the user still needs to set up real meters, and supplies the guidance copy
/// shown in the menu's onboarding card.
public enum OnboardingState: Equatable, Decodable, Sendable {
    case noMetersConfigured
    case allMetersDisabled(disabledCount: Int)
    case demoMode
    case configured

    private enum CodingKeys: String, CodingKey {
        case allMetersDisabled
    }

    private enum AllMetersDisabledKeys: String, CodingKey {
        case disabledCount
        case disabled_count
    }

    public init(from decoder: Decoder) throws {
        if let single = try? decoder.singleValueContainer(), let str = try? single.decode(String.self) {
            switch str {
            case "noMetersConfigured": self = .noMetersConfigured
            case "demoMode": self = .demoMode
            case "configured": self = .configured
            default:
                throw DecodingError.dataCorruptedError(in: single, debugDescription: "Unknown OnboardingState: \(str)")
            }
            return
        }
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let inner = try c.nestedContainer(keyedBy: AllMetersDisabledKeys.self, forKey: .allMetersDisabled)
        if let count = try? inner.decode(Int.self, forKey: .disabledCount) {
            self = .allMetersDisabled(disabledCount: count)
        } else {
            let count = try inner.decode(Int.self, forKey: .disabled_count)
            self = .allMetersDisabled(disabledCount: count)
        }
    }

    public init(config: PacerConfig) {
        let resp: OnboardingResp? = try? RustBridge.callJSON(
            pacer_onboarding_guidance,
            req: OnboardingReq(config: config, sandboxed: false)
        )
        self = resp?.state ?? .configured
    }

    public var needsOnboarding: Bool { self != .configured }
}

public struct OnboardingGuidance: Equatable, Decodable, Sendable {
    public var state: OnboardingState
    public var title: String
    public var subtitle: String
    public var steps: [String]
    public var primaryActionLabel: String
    /// Short text for the menu bar item when no real meters are active.
    public var menuBarLabel: String

    public static func make(for state: OnboardingState, sandboxed: Bool) -> OnboardingGuidance? {
        let cfg: PacerConfig
        switch state {
        case .configured:
            return nil
        case .noMetersConfigured:
            cfg = PacerConfig(version: 1, enabled: true, demoMode: false, meters: [])
        case .allMetersDisabled(let count):
            let disabled = (0..<max(1, count)).map { i in
                MeterConfig(id: MeterID("m\(i)"), name: "m\(i)", enabled: false, source: MeterSourceConfig(type: .demo))
            }
            cfg = PacerConfig(version: 1, enabled: true, demoMode: false, meters: disabled)
        case .demoMode:
            cfg = PacerConfig(version: 1, enabled: true, demoMode: true, meters: [])
        }
        let resp: OnboardingResp? = try? RustBridge.callJSON(
            pacer_onboarding_guidance,
            req: OnboardingReq(config: cfg, sandboxed: sandboxed)
        )
        return resp?.guidance
    }
}
