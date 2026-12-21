import CPacerFFI
import Foundation

public enum PaceLevel: String, Codable, Sendable { case unknown, ok, amber, red }

public struct Pace: Equatable, Codable, Sendable {
    public var elapsedFraction: Double?   // clamped to [minElapsedFraction, 1]
    public var projectedPercent: Double?  // used / elapsedFraction
    public var hits100At: Date?           // only if before reset

    public init(elapsedFraction: Double? = nil, projectedPercent: Double? = nil, hits100At: Date? = nil) {
        self.elapsedFraction = elapsedFraction
        self.projectedPercent = projectedPercent
        self.hits100At = hits100At
    }
}

private struct PaceReq: Encodable {
    let op = "pace"
    let usedPercent: Double
    let windowSeconds: Double?
    let resetsAt: Date?
    let now: Date
    let thresholds: Thresholds?
}

private struct PaceForSnapshotReq: Encodable {
    let op = "paceForSnapshot"
    let snapshot: UsageSnapshot
    let now: Date
    let thresholds: Thresholds?
}

private struct LevelForStateReq: Encodable {
    let op = "levelForState"
    let state: ProviderState?
    let now: Date
    let thresholds: Thresholds?
}

private struct PaceLevelResp: Decodable {
    let level: PaceLevel
}

public enum PaceCalculator {
    public static func pace(usedPercent: Double, windowSeconds: TimeInterval?, resetsAt: Date?,
                            now: Date, thresholds: Thresholds) -> Pace {
        let req = PaceReq(usedPercent: usedPercent, windowSeconds: windowSeconds, resetsAt: resetsAt, now: now, thresholds: thresholds)
        return (try? RustBridge.callJSON(pacer_pace_eval, req: req)) ?? Pace()
    }

    public static func pace(for s: UsageSnapshot, now: Date, thresholds: Thresholds) -> Pace {
        let req = PaceForSnapshotReq(snapshot: s, now: now, thresholds: thresholds)
        return (try? RustBridge.callJSON(pacer_pace_eval, req: req)) ?? Pace()
    }

    public static func level(usedPercent: Double, projectedPercent: Double?, thresholds t: Thresholds) -> PaceLevel {
        if usedPercent >= t.redUsed { return .red }
        let p = projectedPercent ?? usedPercent
        if p > t.redProjected && projectedPercent != nil { return .red }
        if p >= t.amberProjected { return .amber }
        return .ok
    }

    /// Grey (.unknown) if there is no data, the last fetch failed, the data is stale, or the window has already reset.
    public static func level(for state: ProviderState?, now: Date, thresholds t: Thresholds) -> PaceLevel {
        let req = LevelForStateReq(state: state, now: now, thresholds: t)
        let resp: PaceLevelResp? = try? RustBridge.callJSON(pacer_pace_eval, req: req)
        return resp?.level ?? .unknown
    }

    public static func severity(_ s: UsageSnapshot, now: Date, thresholds: Thresholds) -> Double {
        max(s.usedPercent, pace(for: s, now: now, thresholds: thresholds).projectedPercent ?? s.usedPercent)
    }
}
