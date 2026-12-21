import Foundation

/// Identifier for a configured meter (e.g. "claude", "codex", "openrouter", "team-budget").
public struct MeterID: RawRepresentable, Hashable, Codable, Sendable, ExpressibleByStringLiteral, CustomStringConvertible {
    public let rawValue: String

    public init(rawValue: String) {
        self.rawValue = rawValue
    }

    public init(_ rawValue: String) {
        self.rawValue = rawValue
    }

    public init(stringLiteral value: String) {
        self.rawValue = value
    }

    public var description: String { rawValue }

    public static let claude = MeterID("claude")
    public static let codex = MeterID("codex")
}

public struct ProviderError: Error, Equatable, Sendable, CustomStringConvertible, LocalizedError {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var description: String { message }
    public var errorDescription: String? { message }
}

/// A secondary window/bucket shown as an extra line under the burn-down graph.
public struct UsageWindow: Equatable, Codable, Sendable {
    public var label: String
    public var usedPercent: Double
    public var resetsAt: Date?

    public init(label: String, usedPercent: Double, resetsAt: Date?) {
        self.label = label
        self.usedPercent = usedPercent
        self.resetsAt = resetsAt
    }
}

public struct UsageSnapshot: Equatable, Codable, Sendable {
    public var meterID: MeterID
    public var usedPercent: Double          // 0...100 (may exceed 100 if API says so)
    public var windowSeconds: TimeInterval? // nil = unknown
    public var windowInferred: Bool
    public var resetsAt: Date?
    public var detail: String?              // plan name / bucket name
    public var source: String               // "live", "http", "file", "command", "script", "demo", "session log", "cached"
    public var note: String?                // non-fatal warning
    public var observedAt: Date             // when the data was true
    public var fetchedAt: Date              // when we produced this snapshot
    public var others: [UsageWindow]
    public var historicalSamples: [UsageSample]

    public init(meterID: MeterID,
                usedPercent: Double,
                windowSeconds: TimeInterval?,
                windowInferred: Bool = false,
                resetsAt: Date?,
                detail: String? = nil,
                source: String = "live",
                note: String? = nil,
                observedAt: Date,
                fetchedAt: Date,
                others: [UsageWindow] = [],
                historicalSamples: [UsageSample] = []) {
        self.meterID = meterID
        self.usedPercent = usedPercent
        self.windowSeconds = windowSeconds
        self.windowInferred = windowInferred
        self.resetsAt = resetsAt
        self.detail = detail
        self.source = source
        self.note = note
        self.observedAt = observedAt
        self.fetchedAt = fetchedAt
        self.others = others
        self.historicalSamples = historicalSamples
    }

    enum CodingKeys: String, CodingKey {
        case meterID, usedPercent, windowSeconds, windowInferred, resetsAt, detail, source, note, observedAt, fetchedAt, others, historicalSamples
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        meterID = try c.decode(MeterID.self, forKey: .meterID)
        usedPercent = try c.decode(Double.self, forKey: .usedPercent)
        windowSeconds = try c.decodeIfPresent(TimeInterval.self, forKey: .windowSeconds)
        windowInferred = try c.decodeIfPresent(Bool.self, forKey: .windowInferred) ?? false
        resetsAt = try c.decodeIfPresent(Date.self, forKey: .resetsAt)
        detail = try c.decodeIfPresent(String.self, forKey: .detail)
        source = try c.decode(String.self, forKey: .source)
        note = try c.decodeIfPresent(String.self, forKey: .note)
        observedAt = try c.decode(Date.self, forKey: .observedAt)
        fetchedAt = try c.decode(Date.self, forKey: .fetchedAt)
        others = try c.decodeIfPresent([UsageWindow].self, forKey: .others) ?? []
        historicalSamples = try c.decodeIfPresent([UsageSample].self, forKey: .historicalSamples) ?? []
    }
}

public struct ProviderState: Equatable, Codable, Sendable {
    public var snapshot: UsageSnapshot?
    public var error: String?
    public var lastAttempt: Date?

    public init(snapshot: UsageSnapshot? = nil, error: String? = nil, lastAttempt: Date? = nil) {
        self.snapshot = snapshot
        self.error = error
        self.lastAttempt = lastAttempt
    }
}

/// Bounds for quota window lengths accepted from untrusted payloads, so absurd values
/// (e.g. 1e300) cannot overflow `Int` conversions downstream.
public enum WindowSecondsLimit {
    public static let maximum: TimeInterval = 366 * 86_400

    /// Returns `value` only when it is finite and within `0 < value <= 366 days`.
    public static func validated(_ value: TimeInterval?) -> TimeInterval? {
        guard let value, value.isFinite, value > 0, value <= maximum else { return nil }
        return value
    }
}
