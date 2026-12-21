import Foundation

/// Built-in synthetic burn-down curves with 30-minute historical samples.
/// Used for instant first-run onboarding and Apple App Review with zero credentials required.
public struct DemoProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .demo
    public let meterID: MeterID
    public let profile: String

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        DemoProvider(meterID: meter.id, profile: meter.source.profile ?? "onPace")
    }

    public init(meterID: MeterID, profile: String = "onPace") {
        self.meterID = meterID
        self.profile = profile
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        Self.snapshot(meterID: meterID, profile: profile, now: now)
    }

    public static func snapshot(meterID: MeterID, profile: String = "onPace", now: Date = Date()) -> UsageSnapshot {
        let p = DemoProvider(meterID: meterID, profile: profile)
        switch profile {
        case "ahead":
            return p.makeSprintAhead(now: now)
        case "heavy":
            return p.makeHeavyBudget(now: now)
        default:
            return p.makeWeeklyOnPace(now: now)
        }
    }

    private func makeWeeklyOnPace(now: Date) -> UsageSnapshot {
        let window: TimeInterval = 7 * 86_400
        let elapsed: TimeInterval = 4.2 * 86_400
        let start = now.addingTimeInterval(-elapsed)
        let reset = start.addingTimeInterval(window)
        let samples = generateCurve(start: start, now: now, step: 3600 * 3, targetUsed: 56.0, wobble: 2.2)
        let used = samples.last?.usedPercent ?? 56.0
        return UsageSnapshot(
            meterID: meterID,
            usedPercent: used,
            windowSeconds: window,
            resetsAt: reset,
            detail: "Max plan",
            source: "demo",
            observedAt: now,
            fetchedAt: now,
            others: [
                UsageWindow(label: "5h", usedPercent: 24, resetsAt: now.addingTimeInterval(2.5 * 3600)),
                UsageWindow(label: "7d Opus", usedPercent: 38, resetsAt: reset),
            ],
            historicalSamples: samples
        )
    }

    private func makeSprintAhead(now: Date) -> UsageSnapshot {
        let window: TimeInterval = 7 * 86_400
        let elapsed: TimeInterval = 3.1 * 86_400
        let start = now.addingTimeInterval(-elapsed)
        let reset = start.addingTimeInterval(window)
        let samples = generateCurve(start: start, now: now, step: 3600 * 3, targetUsed: 26.0, wobble: 1.5)
        let used = samples.last?.usedPercent ?? 26.0
        return UsageSnapshot(
            meterID: meterID,
            usedPercent: used,
            windowSeconds: window,
            resetsAt: reset,
            detail: "Pro",
            source: "demo",
            observedAt: now,
            fetchedAt: now,
            others: [
                UsageWindow(label: "5h", usedPercent: 12, resetsAt: now.addingTimeInterval(4 * 3600)),
            ],
            historicalSamples: samples
        )
    }

    private func makeHeavyBudget(now: Date) -> UsageSnapshot {
        let window: TimeInterval = 7 * 86_400
        let elapsed: TimeInterval = 3.2 * 86_400
        let start = now.addingTimeInterval(-elapsed)
        let reset = start.addingTimeInterval(window)
        let samples = generateCurve(start: start, now: now, step: 3600 * 3, targetUsed: 72.0, wobble: 3.0)
        let used = samples.last?.usedPercent ?? 72.0
        return UsageSnapshot(
            meterID: meterID,
            usedPercent: used,
            windowSeconds: window,
            resetsAt: reset,
            detail: "$200/wk cap",
            source: "demo",
            observedAt: now,
            fetchedAt: now,
            others: [
                UsageWindow(label: "Daily", usedPercent: 64, resetsAt: now.addingTimeInterval(9 * 3600)),
            ],
            historicalSamples: samples
        )
    }

    private func generateCurve(start: Date, now: Date, step: TimeInterval, targetUsed: Double, wobble: Double) -> [UsageSample] {
        let span = max(step, now.timeIntervalSince(start))
        let count = max(2, Int(span / step))
        var samples: [UsageSample] = []
        var prev: Double = 0
        for i in 1...count {
            let frac = Double(i) / Double(count)
            let ts = start.addingTimeInterval(span * frac)
            // Deterministic gentle stair-step usage curve.
            let raw = targetUsed * pow(frac, 0.92) + sin(Double(i) * 1.3) * wobble * (1 - frac)
            let monotonic = min(100, max(prev, min(targetUsed, raw)))
            prev = monotonic
            samples.append(UsageSample(timestamp: ts, usedPercent: (monotonic * 10).rounded() / 10))
        }
        if !samples.isEmpty {
            samples[samples.count - 1] = UsageSample(timestamp: now, usedPercent: targetUsed)
        }
        return samples
    }
}
