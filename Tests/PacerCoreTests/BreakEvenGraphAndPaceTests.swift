import XCTest
@testable import PacerCore

final class BreakEvenGraphAndPaceTests: XCTestCase {
    func testPaceThresholdsOrangeUpTo100AndRedAbove100() {
        let t = Thresholds.default
        XCTAssertEqual(t.amberProjected, 60)
        XCTAssertEqual(t.redProjected, 100)
        XCTAssertEqual(PaceCalculator.level(usedPercent: 30, projectedPercent: 55, thresholds: t), .ok)
        XCTAssertEqual(PaceCalculator.level(usedPercent: 40, projectedPercent: 81, thresholds: t), .amber)
        XCTAssertEqual(PaceCalculator.level(usedPercent: 50, projectedPercent: 100, thresholds: t), .amber)
        XCTAssertEqual(PaceCalculator.level(usedPercent: 55, projectedPercent: 112, thresholds: t), .red)
        XCTAssertEqual(PaceCalculator.level(usedPercent: 92, projectedPercent: 95, thresholds: t), .red)
    }

    func testBreakEvenGraphBucketsAt30MinutesAndFitsAverageLine() {
        let week: TimeInterval = 604_800
        let start = Date(timeIntervalSince1970: 1_800_000_000)
        let reset = start.addingTimeInterval(week)
        let now = start.addingTimeInterval(week * 0.5)

        let samples = [
            UsageSample(timestamp: start.addingTimeInterval(1800 * 1), usedPercent: 2),
            UsageSample(timestamp: start.addingTimeInterval(1800 * 1 + 300), usedPercent: 4), // same 30m bucket -> replaces
            UsageSample(timestamp: start.addingTimeInterval(1800 * 10), usedPercent: 18),
            UsageSample(timestamp: start.addingTimeInterval(1800 * 50), usedPercent: 32),
            UsageSample(timestamp: now, usedPercent: 40),
        ]
        let snap = UsageSnapshot(
            meterID: "m1",
            usedPercent: 40,
            windowSeconds: week,
            resetsAt: reset,
            source: "http",
            observedAt: now,
            fetchedAt: now
        )
        let graph = BreakEvenGraph.make(snapshot: snap, samples: samples, now: now, thresholds: .default)
        XCTAssertTrue(graph.hasTimeline)
        XCTAssertFalse(graph.isFinished)
        XCTAssertEqual(graph.measuredPoints.count, 4)
        XCTAssertNotNil(graph.averageLineStart)
        XCTAssertNotNil(graph.averageLineEnd)
        XCTAssertNotNil(graph.projectedEndPoint)
    }

    func testBreakEvenGraphStopsProjectingWhenDepleted() {
        let week: TimeInterval = 604_800
        let start = Date(timeIntervalSince1970: 1_800_000_000)
        let reset = start.addingTimeInterval(week)
        let now = start.addingTimeInterval(week * 0.6)

        let samples = [
            UsageSample(timestamp: start.addingTimeInterval(week * 0.1), usedPercent: 30),
            UsageSample(timestamp: start.addingTimeInterval(week * 0.3), usedPercent: 100),
            UsageSample(timestamp: start.addingTimeInterval(week * 0.5), usedPercent: 100),
        ]
        let snap = UsageSnapshot(
            meterID: "m1",
            usedPercent: 100,
            windowSeconds: week,
            resetsAt: reset,
            source: "http",
            observedAt: now,
            fetchedAt: now
        )
        let graph = BreakEvenGraph.make(snapshot: snap, samples: samples, now: now, thresholds: .default)
        XCTAssertTrue(graph.isDepleted)
        XCTAssertTrue(graph.isFinished)
        XCTAssertNil(graph.projectedEndPoint)
        XCTAssertNil(graph.projectionStartPoint)
    }

    func testBreakEvenGraphFitsLast24hTrendAndFallsBackWhenShort() {
        let week: TimeInterval = 604_800
        let start = Date(timeIntervalSince1970: 1_800_000_000)
        let reset = start.addingTimeInterval(week)
        let now = start.addingTimeInterval(4 * 86_400)

        // Slow burn days 0..3, steep burn day 3..4 (30%/day)
        let steepSamples = [
            UsageSample(timestamp: start.addingTimeInterval(1 * 86_400), usedPercent: 3),
            UsageSample(timestamp: start.addingTimeInterval(3 * 86_400), usedPercent: 10),
            UsageSample(timestamp: start.addingTimeInterval(3.5 * 86_400), usedPercent: 25),
            UsageSample(timestamp: now, usedPercent: 40),
        ]
        let steepSnap = UsageSnapshot(
            meterID: "m1",
            usedPercent: 40,
            windowSeconds: week,
            resetsAt: reset,
            source: "http",
            observedAt: now,
            fetchedAt: now
        )
        let steepGraph = BreakEvenGraph.make(snapshot: steepSnap, samples: steepSamples, now: now, thresholds: .default)
        XCTAssertEqual(steepGraph.averageLineStart?.x ?? -1, 3.0 / 7.0, accuracy: 1e-4)
        XCTAssertEqual(steepGraph.averageLineEnd?.x ?? -1, 4.0 / 7.0, accuracy: 1e-4)
        XCTAssertEqual(steepGraph.averageRatePerWindow ?? -1, 2.1, accuracy: 1e-4)
        XCTAssertTrue(steepGraph.depletesBeforeReset)

        // Heavy burn days 0..3, flat last 24h -> horizontal projection preserving 40% remaining
        let flatSamples = [
            UsageSample(timestamp: start.addingTimeInterval(1 * 86_400), usedPercent: 25),
            UsageSample(timestamp: start.addingTimeInterval(3 * 86_400), usedPercent: 60),
            UsageSample(timestamp: now, usedPercent: 60),
        ]
        let flatSnap = UsageSnapshot(
            meterID: "m1",
            usedPercent: 60,
            windowSeconds: week,
            resetsAt: reset,
            source: "http",
            observedAt: now,
            fetchedAt: now
        )
        let flatGraph = BreakEvenGraph.make(snapshot: flatSnap, samples: flatSamples, now: now, thresholds: .default)
        XCTAssertEqual(flatGraph.averageLineStart?.x ?? -1, 3.0 / 7.0, accuracy: 1e-4)
        XCTAssertEqual(flatGraph.averageRatePerWindow ?? -1, 0.0, accuracy: 1e-6)
        XCTAssertFalse(flatGraph.depletesBeforeReset)
        XCTAssertEqual(flatGraph.projectedRemainingPercent ?? -1, 40.0, accuracy: 1e-4)

        // 5h window falls back to full elapsed time from (0, 1)
        let fiveH: TimeInterval = 5 * 3600
        let now3h = start.addingTimeInterval(3 * 3600)
        let shortSamples = [
            UsageSample(timestamp: start.addingTimeInterval(1 * 3600), usedPercent: 15),
            UsageSample(timestamp: now3h, usedPercent: 45),
        ]
        let shortSnap = UsageSnapshot(
            meterID: "m1",
            usedPercent: 45,
            windowSeconds: fiveH,
            resetsAt: start.addingTimeInterval(fiveH),
            source: "http",
            observedAt: now3h,
            fetchedAt: now3h
        )
        let shortGraph = BreakEvenGraph.make(snapshot: shortSnap, samples: shortSamples, now: now3h, thresholds: .default)
        XCTAssertEqual(shortGraph.averageLineStart?.x ?? -1, 0.0, accuracy: 1e-6)
        XCTAssertEqual(shortGraph.averageLineStart?.y ?? -1, 1.0, accuracy: 1e-6)
    }

    func testPresetsParsersClaudeAndCodex() throws {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let claudeJSON = """
        {
          "five_hour": { "utilization": 15.0, "resets_at": "2027-01-15T15:00:00Z" },
          "seven_day": { "utilization": 42.0, "resets_at": "2027-01-20T00:00:00Z" }
        }
        """
        let claudeSnap = try ClaudeParser.parseUsage(Data(claudeJSON.utf8), meterID: .claude, now: now)
        XCTAssertEqual(claudeSnap.usedPercent, 42.0, accuracy: 0.01)
        XCTAssertEqual(claudeSnap.windowSeconds, 604_800)
        XCTAssertEqual(claudeSnap.others.first?.label, "5h")

        let codexJSON = """
        {
          "plan_type": "plus",
          "rate_limit": {
            "primary_window": { "used_percent": 12, "limit_window_seconds": 18000, "reset_at": 1800010000 },
            "secondary_window": { "used_percent": 58, "limit_window_seconds": 604800, "reset_at": 1800300000 }
          }
        }
        """
        let codexSnap = try CodexParser.parseWhamUsage(Data(codexJSON.utf8), meterID: .codex, now: now)
        XCTAssertEqual(codexSnap.usedPercent, 58.0, accuracy: 0.01)
        XCTAssertEqual(codexSnap.detail, "plan: plus")
        XCTAssertEqual(codexSnap.others.first?.label, "5h")
    }
}
