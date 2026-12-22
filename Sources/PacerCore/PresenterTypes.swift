import CoreGraphics
import CPacerFFI
import Foundation

// MARK: - Shared Presenter Projections

public enum SemanticColor: String, Codable, Sendable {
    case accent
    case ok
    case amber
    case red
    case unknown
    case labelPrimary
    case labelSecondary
    case bannerSuccess
    case bannerError
}

public enum PlatformKind: String, Codable, Sendable {
    case macOSDirect
    case macOSSandboxed
    case windows
    case linux
}

public struct Point2D: Codable, Equatable, Sendable {
    public var x: Double
    public var y: Double

    public init(x: Double, y: Double) {
        self.x = x
        self.y = y
    }

    public var cgPoint: CGPoint { CGPoint(x: x, y: y) }
}

public struct Rect2D: Codable, Equatable, Sendable {
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double

    public init(x: Double, y: Double, width: Double, height: Double) {
        self.x = x
        self.y = y
        self.width = width
        self.height = height
    }

    public var cgRect: CGRect { CGRect(x: x, y: y, width: width, height: height) }
}

public struct LineSegment2D: Decodable, Equatable, Sendable {
    public var start: Point2D
    public var end: Point2D

    public init(from decoder: Decoder) throws {
        var container = try decoder.unkeyedContainer()
        start = try container.decode(Point2D.self)
        end = try container.decode(Point2D.self)
    }
}

public struct YTick: Decodable, Equatable, Sendable {
    public var y: Double
    public var label: String

    public init(from decoder: Decoder) throws {
        var container = try decoder.unkeyedContainer()
        y = try container.decode(Double.self)
        label = try container.decode(String.self)
    }
}

// MARK: - StatusBarSpec

public struct StatusBarBar: Decodable, Equatable, Sendable {
    public let meterId: MeterID
    public let fill: Double?
    public let level: PaceLevel
    public let color: SemanticColor
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
    public let fillHeight: Double
}

public enum StatusBarVisual: Decodable, Equatable, Sendable {
    case setupPill(label: String, color: SemanticColor, cornerRadius: Double, height: Double)
    case emptyOutline(barRect: Rect2D, cornerRadius: Double, imageWidth: Double, itemLength: Double, height: Double)
    case bars(bars: [StatusBarBar], cornerRadius: Double, imageWidth: Double, itemLength: Double, height: Double)

    private enum CodingKeys: String, CodingKey {
        case kind
        case label, color, height, bars
        case cornerRadius = "corner_radius"
        case barRect = "bar_rect"
        case imageWidth = "image_width"
        case itemLength = "item_length"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "setupPill":
            self = .setupPill(
                label: try c.decode(String.self, forKey: .label),
                color: try c.decode(SemanticColor.self, forKey: .color),
                cornerRadius: try c.decode(Double.self, forKey: .cornerRadius),
                height: try c.decode(Double.self, forKey: .height)
            )
        case "emptyOutline":
            self = .emptyOutline(
                barRect: try c.decode(Rect2D.self, forKey: .barRect),
                cornerRadius: try c.decode(Double.self, forKey: .cornerRadius),
                imageWidth: try c.decode(Double.self, forKey: .imageWidth),
                itemLength: try c.decode(Double.self, forKey: .itemLength),
                height: try c.decode(Double.self, forKey: .height)
            )
        case "bars":
            self = .bars(
                bars: try c.decode([StatusBarBar].self, forKey: .bars),
                cornerRadius: try c.decode(Double.self, forKey: .cornerRadius),
                imageWidth: try c.decode(Double.self, forKey: .imageWidth),
                itemLength: try c.decode(Double.self, forKey: .itemLength),
                height: try c.decode(Double.self, forKey: .height)
            )
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown StatusBarVisual kind: \(kind)")
        }
    }
}

public struct StatusBarSpec: Decodable, Equatable, Sendable {
    public let visual: StatusBarVisual
    public let worstLevel: PaceLevel
    public let worstColor: SemanticColor
    public let tooltip: String
    public let accessibilityLabel: String
}

// MARK: - Card Models

public struct CardMetrics: Decodable, Equatable, Sendable {
    public let cardWidth: Double
    public let horizontalInset: Double
    public let topPadding: Double
    public let bottomPadding: Double
    public let headerHeight: Double
    public let timelineBoxHeight: Double
    public let fallbackBoxHeight: Double
    public let chartBoxRect: Rect2D
    public let plotRect: Rect2D
    public let dotOuterDiameter: Double
    public let dotBorderWidth: Double
    public let dotCoreDiameter: Double
    public let thinTargetSpacing: Double
    public let thinMinGap: Double
    public let breakEvenDash: [Double]
    public let projectionDash: [Double]
    public let lineWidth: Double
}

public struct CalloutBadge: Decodable, Equatable, Sendable {
    public let text: String
    public let color: SemanticColor
    public let rect: Rect2D
    public let anchor: Point2D
}

public struct ChartGeometry: Decodable, Equatable, Sendable {
    public let hasTimeline: Bool
    public let plotRect: Rect2D
    public let breakEvenLine: LineSegment2D
    public let actualPolyline: [Point2D]
    public let averageLine: LineSegment2D?
    public let currentPoint: Point2D?
    public let thinnedDots: [Point2D]
    public let projectionLine: LineSegment2D?
    public let yTicks: [YTick]
    public let verticalDividers: [Double]
    public let xStartLabel: String
    public let xEndLabel: String
    public let sampleIntervalLabel: String?
    public let paceBadge: CalloutBadge?
    public let projectionBadge: CalloutBadge?
    public let fallbackCaption: String?
    public let remainingPercent: Double
    public let surplusPercent: Double?
    public let isDepleted: Bool
    public let isWindowEnded: Bool
    public let isFinished: Bool

    private enum CodingKeys: String, CodingKey {
        case hasTimeline, plotRect, breakEvenLine, actualPolyline, averageLine
        case currentPoint, thinnedDots, projectionLine, yTicks, verticalDividers
        case xStartLabel, xEndLabel, sampleIntervalLabel, paceBadge, projectionBadge
        case fallbackCaption, remainingPercent, surplusPercent
        case isDepleted, isWindowEnded, isFinished
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        hasTimeline = try c.decode(Bool.self, forKey: .hasTimeline)
        plotRect = try c.decode(Rect2D.self, forKey: .plotRect)
        breakEvenLine = try c.decode(LineSegment2D.self, forKey: .breakEvenLine)
        actualPolyline = try c.decode([Point2D].self, forKey: .actualPolyline)
        averageLine = try c.decodeIfPresent(LineSegment2D.self, forKey: .averageLine)
        currentPoint = try c.decodeIfPresent(Point2D.self, forKey: .currentPoint)
        thinnedDots = try c.decode([Point2D].self, forKey: .thinnedDots)
        projectionLine = try c.decodeIfPresent(LineSegment2D.self, forKey: .projectionLine)
        yTicks = try c.decode([YTick].self, forKey: .yTicks)
        verticalDividers = try c.decodeIfPresent([Double].self, forKey: .verticalDividers) ?? []
        xStartLabel = try c.decode(String.self, forKey: .xStartLabel)
        xEndLabel = try c.decode(String.self, forKey: .xEndLabel)
        sampleIntervalLabel = try c.decodeIfPresent(String.self, forKey: .sampleIntervalLabel)
        paceBadge = try c.decodeIfPresent(CalloutBadge.self, forKey: .paceBadge)
        projectionBadge = try c.decodeIfPresent(CalloutBadge.self, forKey: .projectionBadge)
        fallbackCaption = try c.decodeIfPresent(String.self, forKey: .fallbackCaption)
        remainingPercent = try c.decode(Double.self, forKey: .remainingPercent)
        surplusPercent = try c.decodeIfPresent(Double.self, forKey: .surplusPercent)
        isDepleted = try c.decode(Bool.self, forKey: .isDepleted)
        isWindowEnded = try c.decode(Bool.self, forKey: .isWindowEnded)
        isFinished = try c.decode(Bool.self, forKey: .isFinished)
    }
}

public struct SecondaryWindowRow: Decodable, Equatable, Sendable {
    public let label: String
    public let remainingText: String
    public let resetsText: String?
    public let level: PaceLevel
    public let color: SemanticColor
}

public struct UsageCardModel: Decodable, Equatable, Sendable {
    public let meterId: MeterID
    public let title: String
    public let detail: String?
    public let remainingText: String
    public let paceBadgeText: String?
    public let level: PaceLevel
    public let levelColor: SemanticColor
    public let isStale: Bool
    public let metrics: CardMetrics
    public let chart: ChartGeometry?
    public let metadataLine: String?
    public let secondaryRows: [SecondaryWindowRow]
    public let note: String?
    public let error: String?
    public let height: Double
}

public struct OnboardingCardModel: Decodable, Equatable, Sendable {
    public let title: String
    public let subtitle: String
    public let steps: [String]
    public let primaryActionLabel: String
    public let demoActionLabel: String
    public let showChooseFolder: Bool
    public let cardWidth: Double
}

// MARK: - MenuSpec, UiAction, HostEffect, ControllerOutcome

public enum UiAction: Codable, Equatable, Sendable {
    case refreshNow
    case copyAgentSetupPrompt
    case copyTroubleshootingInfo
    case toggleDemoMode
    case createSampleFileMeter
    case toggleWidgetEnabled
    case toggleMeter(id: MeterID)
    case openConfig
    case chooseConfigFolder
    case openScriptsFolder
    case toggleLoginItem
    case openGitHub
    case quit

    private enum CodingKeys: String, CodingKey {
        case kind, id
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "refreshNow": self = .refreshNow
        case "copyAgentSetupPrompt": self = .copyAgentSetupPrompt
        case "copyTroubleshootingInfo": self = .copyTroubleshootingInfo
        case "toggleDemoMode": self = .toggleDemoMode
        case "createSampleFileMeter": self = .createSampleFileMeter
        case "toggleWidgetEnabled": self = .toggleWidgetEnabled
        case "toggleMeter": self = .toggleMeter(id: try c.decode(MeterID.self, forKey: .id))
        case "openConfig": self = .openConfig
        case "chooseConfigFolder": self = .chooseConfigFolder
        case "openScriptsFolder": self = .openScriptsFolder
        case "toggleLoginItem": self = .toggleLoginItem
        case "openGitHub": self = .openGitHub
        case "quit": self = .quit
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown UiAction kind: \(kind)")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .refreshNow: try c.encode("refreshNow", forKey: .kind)
        case .copyAgentSetupPrompt: try c.encode("copyAgentSetupPrompt", forKey: .kind)
        case .copyTroubleshootingInfo: try c.encode("copyTroubleshootingInfo", forKey: .kind)
        case .toggleDemoMode: try c.encode("toggleDemoMode", forKey: .kind)
        case .createSampleFileMeter: try c.encode("createSampleFileMeter", forKey: .kind)
        case .toggleWidgetEnabled: try c.encode("toggleWidgetEnabled", forKey: .kind)
        case .toggleMeter(let id):
            try c.encode("toggleMeter", forKey: .kind)
            try c.encode(id, forKey: .id)
        case .openConfig: try c.encode("openConfig", forKey: .kind)
        case .chooseConfigFolder: try c.encode("chooseConfigFolder", forKey: .kind)
        case .openScriptsFolder: try c.encode("openScriptsFolder", forKey: .kind)
        case .toggleLoginItem: try c.encode("toggleLoginItem", forKey: .kind)
        case .openGitHub: try c.encode("openGitHub", forKey: .kind)
        case .quit: try c.encode("quit", forKey: .kind)
        }
    }
}

public enum HostEffect: Decodable, Equatable, Sendable {
    case copyToClipboard(text: String)
    case openPath(path: String)
    case openUrl(url: String)
    case chooseConfigFolder
    case openScriptsFolder(defaultPath: String)
    case toggleLoginItem
    case scheduleBannerClear(afterSeconds: Double)
    case quitApp

    private enum CodingKeys: String, CodingKey {
        case kind, text, path, url
        case defaultPath = "default_path"
        case afterSeconds = "after_seconds"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "copyToClipboard": self = .copyToClipboard(text: try c.decode(String.self, forKey: .text))
        case "openPath": self = .openPath(path: try c.decode(String.self, forKey: .path))
        case "openUrl": self = .openUrl(url: try c.decode(String.self, forKey: .url))
        case "chooseConfigFolder": self = .chooseConfigFolder
        case "openScriptsFolder": self = .openScriptsFolder(defaultPath: try c.decode(String.self, forKey: .defaultPath))
        case "toggleLoginItem": self = .toggleLoginItem
        case "scheduleBannerClear": self = .scheduleBannerClear(afterSeconds: try c.decode(Double.self, forKey: .afterSeconds))
        case "quitApp": self = .quitApp
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown HostEffect kind: \(kind)")
        }
    }
}

public enum MenuItemSpec: Decodable, Equatable, Sendable {
    case banner(text: String, color: SemanticColor)
    case info(text: String, color: SemanticColor?)
    case onboardingCard(model: OnboardingCardModel)
    case usageCard(model: UsageCardModel)
    case action(action: UiAction, title: String, keyEquivalent: String?, iconHint: String?, emphasized: Bool, enabled: Bool, checked: Bool?)
    case submenu(title: String, enabled: Bool, items: [MenuItemSpec])
    case separator

    private enum CodingKeys: String, CodingKey {
        case kind, text, color, model, action, title, emphasized, enabled, checked, items
        case keyEquivalent = "key_equivalent"
        case iconHint = "icon_hint"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "banner":
            self = .banner(
                text: try c.decode(String.self, forKey: .text),
                color: try c.decode(SemanticColor.self, forKey: .color)
            )
        case "info":
            self = .info(
                text: try c.decode(String.self, forKey: .text),
                color: try c.decodeIfPresent(SemanticColor.self, forKey: .color)
            )
        case "onboardingCard":
            self = .onboardingCard(model: try c.decode(OnboardingCardModel.self, forKey: .model))
        case "usageCard":
            self = .usageCard(model: try c.decode(UsageCardModel.self, forKey: .model))
        case "action":
            self = .action(
                action: try c.decode(UiAction.self, forKey: .action),
                title: try c.decode(String.self, forKey: .title),
                keyEquivalent: try c.decodeIfPresent(String.self, forKey: .keyEquivalent),
                iconHint: try c.decodeIfPresent(String.self, forKey: .iconHint),
                emphasized: try c.decode(Bool.self, forKey: .emphasized),
                enabled: try c.decode(Bool.self, forKey: .enabled),
                checked: try c.decodeIfPresent(Bool.self, forKey: .checked)
            )
        case "submenu":
            self = .submenu(
                title: try c.decode(String.self, forKey: .title),
                enabled: try c.decode(Bool.self, forKey: .enabled),
                items: try c.decode([MenuItemSpec].self, forKey: .items)
            )
        case "separator":
            self = .separator
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown MenuItemSpec kind: \(kind)")
        }
    }
}

public struct MenuSpec: Decodable, Equatable, Sendable {
    public let items: [MenuItemSpec]
}

public struct UiSnapshot: Decodable, Equatable, Sendable {
    public let statusBar: StatusBarSpec
    public let menu: MenuSpec
    public let refreshIntervalSeconds: Double
    public let configPath: String
    public let isDemoMode: Bool
    public let widgetEnabled: Bool
}

public enum RefreshPlan: Codable, Equatable, Sendable {
    case none
    case all(force: Bool)
    case ids(ids: [MeterID], force: Bool)

    private enum CodingKeys: String, CodingKey {
        case kind, force, ids
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "none": self = .none
        case "all": self = .all(force: try c.decode(Bool.self, forKey: .force))
        case "ids": self = .ids(ids: try c.decode([MeterID].self, forKey: .ids), force: try c.decode(Bool.self, forKey: .force))
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown RefreshPlan kind: \(kind)")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .none:
            try c.encode("none", forKey: .kind)
        case .all(let force):
            try c.encode("all", forKey: .kind)
            try c.encode(force, forKey: .force)
        case .ids(let ids, let force):
            try c.encode("ids", forKey: .kind)
            try c.encode(ids, forKey: .ids)
            try c.encode(force, forKey: .force)
        }
    }
}

public struct ControllerOutcome: Decodable, Equatable, Sendable {
    public let snapshot: UiSnapshot
    public let effects: [HostEffect]
    public let refresh: RefreshPlan
}

// MARK: - RustAppController & RustCLI

public final class RustAppController: @unchecked Sendable {
    private let handle: OpaquePointer
    private let scriptCtx: ScriptHostContext

    public init(
        configPath: URL,
        historyPath: URL?,
        scriptsDir: URL?,
        appBinaryPath: String,
        platform: PlatformKind,
        loginItemEnabled: Bool,
        localOffsetSecs: Int = TimeZone.current.secondsFromGMT()
    ) throws {
        struct InitReq: Encodable {
            let configPath: String
            let historyPath: String?
            let scriptsDir: String?
            let appBinaryPath: String
            let platform: PlatformKind
            let loginItemEnabled: Bool
            let localOffsetSecs: Int
        }
        let ctx = ScriptHostContext(scriptsDirectoryOverride: scriptsDir)
        let req = InitReq(
            configPath: configPath.path,
            historyPath: historyPath?.path,
            scriptsDir: scriptsDir?.path,
            appBinaryPath: appBinaryPath,
            platform: platform,
            loginItemEnabled: loginItemEnabled,
            localOffsetSecs: localOffsetSecs
        )
        let data = try RustBridge.makeEncoder().encode(req)
        guard let initStr = String(data: data, encoding: .utf8) else {
            throw RustFFIError(kind: "encode", message: "Failed to encode ControllerInitReq")
        }
        let userData = Unmanaged.passUnretained(ctx).toOpaque()
        guard let ptr = initStr.withCString({ cStr in
            pacer_controller_new(cStr, pacerHostRunUserScript, pacerHostFreeString, userData)
        }) else {
            throw RustFFIError(kind: "init", message: "pacer_controller_new returned null")
        }
        self.handle = ptr
        self.scriptCtx = ctx
    }

    deinit {
        pacer_controller_free(handle)
    }

    public func snapshot(now: Date = Date()) throws -> UiSnapshot {
        struct Req: Encodable { let now: Date }
        return try RustBridge.callHandleJSON(handle, pacer_controller_snapshot, req: Req(now: now))
    }

    public func handle(action: UiAction, now: Date = Date()) throws -> ControllerOutcome {
        struct Req: Encodable { let action: UiAction; let now: Date }
        return try RustBridge.callHandleJSON(handle, pacer_controller_handle_action, req: Req(action: action, now: now))
    }

    public func refresh(plan: RefreshPlan, now: Date = Date()) throws -> UiSnapshot {
        struct Req: Encodable { let plan: RefreshPlan; let now: Date }
        return try RustBridge.callHandleJSON(handle, pacer_controller_refresh, req: Req(plan: plan, now: now))
    }

    public func reloadConfig(now: Date = Date()) throws -> ControllerOutcome {
        struct Req: Encodable { let now: Date }
        return try RustBridge.callHandleJSON(handle, pacer_controller_reload_config, req: Req(now: now))
    }

    public func setConfigPath(_ path: URL, now: Date = Date()) throws -> ControllerOutcome {
        struct Req: Encodable { let configPath: String; let now: Date }
        return try RustBridge.callHandleJSON(handle, pacer_controller_set_config_path, req: Req(configPath: path.path, now: now))
    }

    public func setLoginResult(enabled: Bool, error: String?, now: Date = Date()) throws -> ControllerOutcome {
        struct Req: Encodable { let enabled: Bool; let error: String?; let now: Date }
        return try RustBridge.callHandleJSON(handle, pacer_controller_set_login_result, req: Req(enabled: enabled, error: error, now: now))
    }

    public func clearBanner(now: Date = Date()) throws -> UiSnapshot {
        struct Req: Encodable { let now: Date }
        return try RustBridge.callHandleJSON(handle, pacer_controller_clear_banner, req: Req(now: now))
    }

    public static func demoPreviewSnapshot(
        includeOnboarding: Bool,
        sandboxed: Bool = false,
        now: Date = Date(),
        localOffsetSecs: Int = TimeZone.current.secondsFromGMT()
    ) throws -> UiSnapshot {
        struct Req: Encodable {
            let now: Date
            let localOffsetSecs: Int
            let includeOnboarding: Bool
            let sandboxed: Bool
        }
        return try RustBridge.callJSON(
            pacer_demo_preview_snapshot,
            req: Req(
                now: now,
                localOffsetSecs: localOffsetSecs,
                includeOnboarding: includeOnboarding,
                sandboxed: sandboxed
            )
        )
    }
}

public struct RustCLIOutcome: Decodable, Equatable, Sendable {
    public let handled: Bool
    public let exitCode: Int32
    public let stdout: String
    public let stderr: String
}

public enum RustCLI {
    public static func run(
        args: [String],
        appVersion: String? = nil,
        appBinaryPath: String? = nil,
        scriptsDirPath: String? = nil,
        defaultSandboxed: Bool,
        platform: PlatformKind = .macOSDirect
    ) throws -> RustCLIOutcome {
        struct Req: Encodable {
            let args: [String]
            let appVersion: String?
            let appBinaryPath: String?
            let scriptsDirPath: String?
            let defaultSandboxed: Bool
            let platform: PlatformKind?
        }
        return try RustBridge.callJSON(
            pacer_cli_run,
            req: Req(
                args: args,
                appVersion: appVersion,
                appBinaryPath: appBinaryPath,
                scriptsDirPath: scriptsDirPath,
                defaultSandboxed: defaultSandboxed,
                platform: platform
            )
        )
    }
}
