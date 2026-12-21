import Foundation

/// A point in normalized burn-down coordinates:
/// `x` in `0...1` (0 = window start, 1 = reset),
/// `y` in `0...1` (0 = empty / 0% remaining, 1 = full / 100% remaining).
public struct BreakEvenPoint: Equatable, Sendable {
    public var x: Double
    public var y: Double

    public init(x: Double, y: Double) {
        self.x = x
        self.y = y
    }
}

/// Pure geometry model for a service's break-even burn-down pace graph.
public struct BreakEvenGraph: Equatable, Sendable {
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
        let used = snapshot.usedPercent
        let remaining = clamp(100 - used, min: 0, max: 100)
        let isDepleted = used >= 100

        guard let window = snapshot.windowSeconds, window > 0, let reset = snapshot.resetsAt else {
            return BreakEvenGraph(
                remainingPercent: remaining,
                usedPercent: used,
                elapsedFraction: nil,
                breakEvenRemainingPercent: nil,
                surplusPercent: nil,
                isDepleted: isDepleted,
                isWindowEnded: false,
                isFinished: isDepleted,
                measuredPoints: [],
                currentPoint: nil,
                averageRatePerWindow: nil,
                averageLineStart: nil,
                averageLineEnd: nil,
                projectionStartPoint: nil,
                projectedEndPoint: nil,
                depletesBeforeReset: false,
                projectedRemainingPercent: nil,
                hitsZeroAt: nil
            )
        }

        let windowStart = reset.addingTimeInterval(-window)
        let elapsed = now.timeIntervalSince(windowStart)
        let elapsedFrac = clamp(elapsed / window, min: 0, max: 1)
        let isWindowEnded = elapsedFrac >= 1.0
        let isFinished = isDepleted || isWindowEnded
        let breakEvenRemaining = (1 - elapsedFrac) * 100

        // Build ordered 30-minute interval measured points inside this window.
        let sortedSamples = samples
            .filter { $0.timestamp >= windowStart.addingTimeInterval(-300) && $0.timestamp <= reset.addingTimeInterval(300) }
            .sorted { $0.timestamp < $1.timestamp }
        let bucketInterval: TimeInterval = (window >= Self.measurementIntervalSeconds * 2)
            ? Self.measurementIntervalSeconds
            : 0
        let bucketedSamples = bucketInterval > 0
            ? Self.bucketSamples(sortedSamples, windowStart: windowStart, interval: bucketInterval)
            : sortedSamples

        var points: [BreakEvenPoint] = bucketedSamples.map { sample in
            let x = clamp(sample.timestamp.timeIntervalSince(windowStart) / window, min: 0, max: 1)
            let y = clamp((100 - sample.usedPercent) / 100, min: 0, max: 1)
            return BreakEvenPoint(x: x, y: y)
        }

        if isDepleted {
            // If depleted, stop right at the first measured 0% point — do not keep adding points past finish.
            if let firstZeroIdx = points.firstIndex(where: { $0.y <= 0 }) {
                points = Array(points[...firstZeroIdx])
            } else {
                let finishTime = min(snapshot.observedAt, now)
                let finishX = clamp(finishTime.timeIntervalSince(windowStart) / window, min: 0, max: 1)
                let finishPt = BreakEvenPoint(x: finishX, y: 0)
                if let last = points.last, abs(last.x - finishPt.x) < 1e-4 {
                    points[points.count - 1] = finishPt
                } else {
                    points.append(finishPt)
                }
            }
        } else {
            let currentY = remaining / 100
            let obsTime = min(snapshot.observedAt, now)
            let curX = clamp(obsTime.timeIntervalSince(windowStart) / window, min: 0, max: 1)
            if points.isEmpty {
                points = [BreakEvenPoint(x: curX, y: currentY)]
            } else {
                let latestSampleTime = bucketedSamples.last?.timestamp
                let shouldAppendCurrent: Bool
                if let latestSampleTime {
                    shouldAppendCurrent = obsTime > latestSampleTime.addingTimeInterval(1)
                        || abs(points[points.count - 1].y - currentY) > 1e-3
                } else {
                    shouldAppendCurrent = true
                }
                if shouldAppendCurrent {
                    let curPt = BreakEvenPoint(x: max(curX, points[points.count - 1].x), y: currentY)
                    let sameBucket: Bool
                    if bucketInterval > 0, let latestSampleTime {
                        let curBucket = Int(floor(obsTime.timeIntervalSince(windowStart) / bucketInterval))
                        let lastBucket = Int(floor(latestSampleTime.timeIntervalSince(windowStart) / bucketInterval))
                        sameBucket = (curBucket == lastBucket)
                    } else {
                        sameBucket = false
                    }
                    if sameBucket || abs(points[points.count - 1].x - curPt.x) < 1e-4 {
                        points[points.count - 1] = curPt
                    } else {
                        points.append(curPt)
                    }
                }
            }
        }

        let current = points.last!

        // Fit the average burn-down line y = 1 - m * x anchored at window start (0, 1.0)
        // through the measured points. Skip fabricating a line if the only observation is
        // already depleted (no pre-depletion trajectory was measured).
        let averageRate: Double?
        let averageStart: BreakEvenPoint?
        let averageEnd: BreakEvenPoint?

        if isDepleted && points.count <= 1 {
            averageRate = nil
            averageStart = nil
            averageEnd = nil
        } else {
            let m = fitAverageRate(points: points, minElapsedFraction: thresholds.minElapsedFraction)
            averageRate = m
            averageStart = BreakEvenPoint(x: 0, y: 1)
            let endX = current.x
            if m > 0, (1 - m * endX) < 0 {
                let xZero = clamp(1 / m, min: 0, max: endX)
                averageEnd = BreakEvenPoint(x: xZero, y: 0)
            } else {
                averageEnd = BreakEvenPoint(x: endX, y: clamp(1 - m * endX, min: 0, max: 1))
            }
        }

        // If finished (depleted or window ended), do NOT project or estimate further.
        if isFinished {
            return BreakEvenGraph(
                remainingPercent: remaining,
                usedPercent: used,
                elapsedFraction: elapsedFrac,
                breakEvenRemainingPercent: breakEvenRemaining,
                surplusPercent: nil,
                isDepleted: isDepleted,
                isWindowEnded: isWindowEnded,
                isFinished: true,
                measuredPoints: points,
                currentPoint: current,
                averageRatePerWindow: averageRate,
                averageLineStart: averageStart,
                averageLineEnd: averageEnd,
                projectionStartPoint: nil,
                projectedEndPoint: nil,
                depletesBeforeReset: false,
                projectedRemainingPercent: nil,
                hitsZeroAt: nil,
                sampleIntervalSeconds: bucketInterval > 0 ? bucketInterval : nil
            )
        }

        let surplus = remaining - breakEvenRemaining
        let m = averageRate ?? 0

        let projectionStart: BreakEvenPoint?
        let projectedEnd: BreakEvenPoint?
        let depletes: Bool
        let projectedRemaining: Double?
        let hitsZero: Date?

        if m <= 1.0 {
            projectionStart = averageEnd ?? current
            let projRem = clamp((1 - m) * 100, min: 0, max: 100)
            projectedEnd = BreakEvenPoint(x: 1.0, y: projRem / 100)
            depletes = false
            projectedRemaining = projRem
            hitsZero = nil
        } else {
            let rawXZero = 1.0 / m
            if rawXZero > current.x {
                projectionStart = averageEnd ?? current
                let xZero = clamp(rawXZero, min: current.x, max: 1.0)
                projectedEnd = BreakEvenPoint(x: xZero, y: 0.0)
                depletes = true
                projectedRemaining = 0
                let hitDate = windowStart.addingTimeInterval(xZero * window)
                hitsZero = (hitDate > now && hitDate < reset) ? hitDate : nil
            } else {
                // Rare case: an early burst made the fitted average cross 0 before `now`,
                // even though quota still remains. Fall back to current cumulative rate so
                // projection never points backwards in time.
                projectionStart = current
                let fallbackM = (1 - current.y) / max(current.x, thresholds.minElapsedFraction)
                if fallbackM <= 1.0 {
                    let projRem = clamp((1 - fallbackM) * 100, min: 0, max: 100)
                    projectedEnd = BreakEvenPoint(x: 1.0, y: projRem / 100)
                    depletes = false
                    projectedRemaining = projRem
                    hitsZero = nil
                } else {
                    let xZero = clamp(1.0 / fallbackM, min: current.x, max: 1.0)
                    projectedEnd = BreakEvenPoint(x: xZero, y: 0.0)
                    depletes = true
                    projectedRemaining = 0
                    let hitDate = windowStart.addingTimeInterval(xZero * window)
                    hitsZero = (hitDate > now && hitDate < reset) ? hitDate : nil
                }
            }
        }

        return BreakEvenGraph(
            remainingPercent: remaining,
            usedPercent: used,
            elapsedFraction: elapsedFrac,
            breakEvenRemainingPercent: breakEvenRemaining,
            surplusPercent: surplus,
            isDepleted: false,
            isWindowEnded: false,
            isFinished: false,
            measuredPoints: points,
            currentPoint: current,
            averageRatePerWindow: averageRate,
            averageLineStart: averageStart,
            averageLineEnd: averageEnd,
            projectionStartPoint: projectionStart,
            projectedEndPoint: projectedEnd,
            depletesBeforeReset: depletes,
            projectedRemainingPercent: projectedRemaining,
            hitsZeroAt: hitsZero,
            sampleIntervalSeconds: bucketInterval > 0 ? bucketInterval : nil
        )
    }

    /// Fits the origin-anchored average burn-down slope `m` in `y = 1 - m * x`
    /// minimizing squared vertical error across the measured points.
    private static func fitAverageRate(points: [BreakEvenPoint], minElapsedFraction: Double) -> Double {
        guard !points.isEmpty else { return 0 }
        let minFrac = max(1e-6, minElapsedFraction)

        if points.count == 1 {
            let p = points[0]
            return (1 - p.y) / max(p.x, minFrac)
        }

        let maxX = points.map(\.x).max() ?? 0
        let clampX = maxX < minFrac

        var num: Double = 0
        var den: Double = 0
        for p in points {
            let x = clampX ? max(p.x, minFrac) : p.x
            num += x * (1 - p.y)
            den += x * x
        }
        guard den > 0 else { return 0 }
        return max(0, num / den)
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
        guard interval > 0, sortedSamples.count > 1 else { return sortedSamples }
        var result: [(bucket: Int, sample: UsageSample)] = []
        result.reserveCapacity(sortedSamples.count)
        for sample in sortedSamples {
            let bucket = Int(floor(sample.timestamp.timeIntervalSince(windowStart) / interval))
            if let last = result.last {
                if last.sample.usedPercent >= 100 && sample.usedPercent >= 100 {
                    continue
                }
                if sample.usedPercent >= 100 {
                    if last.bucket == bucket && last.sample.usedPercent < 100 && result.count > 1 {
                        result[result.count - 1] = (bucket, sample)
                    } else {
                        result.append((bucket, sample))
                    }
                    continue
                }
                if bucket == last.bucket {
                    result[result.count - 1] = (bucket, sample)
                } else {
                    result.append((bucket, sample))
                }
            } else {
                result.append((bucket, sample))
            }
        }
        return result.map(\.sample)
    }

    private static func clamp(_ value: Double, min lo: Double, max hi: Double) -> Double {
        Swift.min(hi, Swift.max(lo, value))
    }
}
