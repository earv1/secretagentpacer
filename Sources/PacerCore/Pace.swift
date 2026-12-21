import Foundation

public enum PaceLevel: String, Sendable { case unknown, ok, amber, red }

public struct Pace: Equatable, Sendable {
    public var elapsedFraction: Double?   // clamped to [minElapsedFraction, 1]
    public var projectedPercent: Double?  // used / elapsedFraction
    public var hits100At: Date?           // only if before reset

    public init(elapsedFraction: Double? = nil, projectedPercent: Double? = nil, hits100At: Date? = nil) {
        self.elapsedFraction = elapsedFraction
        self.projectedPercent = projectedPercent
        self.hits100At = hits100At
    }
}

public enum PaceCalculator {
    public static func pace(usedPercent: Double, windowSeconds: TimeInterval?, resetsAt: Date?,
                            now: Date, thresholds: Thresholds) -> Pace {
        guard let w = windowSeconds, w > 0, let reset = resetsAt else { return Pace() }
        let elapsed = now.timeIntervalSince(reset.addingTimeInterval(-w))
        let frac = min(1, max(thresholds.minElapsedFraction, elapsed / w))
        let projected = usedPercent / frac
        var hits: Date? = nil
        if usedPercent > 0, usedPercent < 100, elapsed > 0 {
            let d = now.addingTimeInterval((100 - usedPercent) * elapsed / usedPercent)
            if d < reset { hits = d }
        }
        return Pace(elapsedFraction: frac, projectedPercent: projected, hits100At: hits)
    }

    public static func pace(for s: UsageSnapshot, now: Date, thresholds: Thresholds) -> Pace {
        pace(usedPercent: s.usedPercent, windowSeconds: s.windowSeconds, resetsAt: s.resetsAt, now: now, thresholds: thresholds)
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
        guard let state, let s = state.snapshot else { return .unknown }
        if state.error != nil { return .unknown }
        if now.timeIntervalSince(s.fetchedAt) > t.staleAfter { return .unknown }
        if let r = s.resetsAt, r <= now { return .unknown }
        let p = pace(for: s, now: now, thresholds: t)
        return level(usedPercent: s.usedPercent, projectedPercent: p.projectedPercent, thresholds: t)
    }

    public static func severity(_ s: UsageSnapshot, now: Date, thresholds: Thresholds) -> Double {
        max(s.usedPercent, pace(for: s, now: now, thresholds: thresholds).projectedPercent ?? s.usedPercent)
    }
}
