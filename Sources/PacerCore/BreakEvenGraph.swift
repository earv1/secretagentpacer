import CPacerFFI
import Foundation

/// A point in normalized burn-down coordinates:
/// `x` in `0...1` (0 = window start, 1 = reset),
/// `y` in `0...1` (0 = empty / 0% remaining, 1 = full / 100% remaining).
public struct BreakEvenPoint: Equatable, Codable, Sendable {
    public var x: Double
    public var y: Double

    public init(x: Double, y: Double) {
        self.x = x
        self.y = y
    }
}

private struct BreakEvenGraphReq: Encodable {
    let snapshot: UsageSnapshot
    let samples: [UsageSample]
    let now: Date
    let thresholds: Thresholds?
}

private struct BucketSamplesReq: Encodable {
    let samples: [UsageSample]
    let windowStart: Date
    let intervalSeconds: Double
}

/// Pure geometry model for a service's break-even burn-down pace graph.
public struct BreakEvenGraph: Equatable, Decodable, Sendable {
    public var remainingPercent: Double
    public var usedPercent: Double
    public var elapsedFraction: Double?
    public var breakEvenRemainingPercent: Double?
    public var surplusPercent: Double?
    public var isDepleted: Bool
    public var isWindowEnded: Bool
    public var isFinished: Bool
    public var measuredPoints: [BreakEvenPoint]
    public var currentPoint: BreakEvenPoint?
    public var averageRatePerWindow: Double?
    public var averageLineStart: BreakEvenPoint?
    public var averageLineEnd: BreakEvenPoint?
    public var projectionStartPoint: BreakEvenPoint?
    public var projectedEndPoint: BreakEvenPoint?
    public var depletesBeforeReset: Bool
    public var projectedRemainingPercent: Double?
    public var hitsZeroAt: Date?
    public var sampleIntervalSeconds: TimeInterval?

    public var hasTimeline: Bool { currentPoint != nil }

    public init(
        remainingPercent: Double,
        usedPercent: Double,
        elapsedFraction: Double?,
        breakEvenRemainingPercent: Double?,
        surplusPercent: Double?,
        isDepleted: Bool = false,
        isWindowEnded: Bool = false,
        isFinished: Bool = false,
        measuredPoints: [BreakEvenPoint] = [],
        currentPoint: BreakEvenPoint?,
        averageRatePerWindow: Double? = nil,
        averageLineStart: BreakEvenPoint? = nil,
        averageLineEnd: BreakEvenPoint? = nil,
        projectionStartPoint: BreakEvenPoint? = nil,
        projectedEndPoint: BreakEvenPoint?,
        depletesBeforeReset: Bool,
        projectedRemainingPercent: Double?,
        hitsZeroAt: Date?,
        sampleIntervalSeconds: TimeInterval? = nil
    ) {
        self.remainingPercent = remainingPercent
        self.usedPercent = usedPercent
        self.elapsedFraction = elapsedFraction
        self.breakEvenRemainingPercent = breakEvenRemainingPercent
        self.surplusPercent = surplusPercent
        self.isDepleted = isDepleted
        self.isWindowEnded = isWindowEnded
        self.isFinished = isFinished
        self.measuredPoints = measuredPoints
        self.currentPoint = currentPoint
        self.averageRatePerWindow = averageRatePerWindow
        self.averageLineStart = averageLineStart
        self.averageLineEnd = averageLineEnd
        self.projectionStartPoint = projectionStartPoint
        self.projectedEndPoint = projectedEndPoint
        self.depletesBeforeReset = depletesBeforeReset
        self.projectedRemainingPercent = projectedRemainingPercent
        self.hitsZeroAt = hitsZeroAt
        self.sampleIntervalSeconds = sampleIntervalSeconds
    }

    public static func make(snapshot: UsageSnapshot, now: Date, thresholds: Thresholds) -> BreakEvenGraph {
        make(snapshot: snapshot, samples: [], now: now, thresholds: thresholds)
    }

    public static func make(
        snapshot: UsageSnapshot,
        samples: [UsageSample],
        now: Date,
        thresholds: Thresholds
    ) -> BreakEvenGraph {
        let req = BreakEvenGraphReq(snapshot: snapshot, samples: samples, now: now, thresholds: thresholds)
        if let graph: BreakEvenGraph = try? RustBridge.callJSON(pacer_break_even_graph, req: req) {
            return graph
        }
        return BreakEvenGraph(
            remainingPercent: max(0, min(100, 100 - snapshot.usedPercent)),
            usedPercent: snapshot.usedPercent,
            elapsedFraction: nil,
            breakEvenRemainingPercent: nil,
            surplusPercent: nil,
            isDepleted: snapshot.usedPercent >= 100,
            isWindowEnded: false,
            isFinished: snapshot.usedPercent >= 100,
            measuredPoints: [],
            currentPoint: nil,
            projectedEndPoint: nil,
            depletesBeforeReset: false,
            projectedRemainingPercent: nil,
            hitsZeroAt: nil
        )
    }

    /// Standard 30-minute sampling interval used to bucket sub-30m polls into even measurements.
    public static let measurementIntervalSeconds: TimeInterval = 1800

    /// Buckets chronologically ordered samples into fixed intervals aligned to `windowStart`,
    /// keeping the latest reading in each interval while preserving the first depletion point.
    public static func bucketSamples(
        _ sortedSamples: [UsageSample],
        windowStart: Date,
        interval: TimeInterval = measurementIntervalSeconds
    ) -> [UsageSample] {
        let req = BucketSamplesReq(samples: sortedSamples, windowStart: windowStart, intervalSeconds: interval)
        return (try? RustBridge.callJSON(pacer_break_even_bucket_samples, req: req)) ?? sortedSamples
    }
}
