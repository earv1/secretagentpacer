import Foundation

/// A single recorded usage measurement at a point in time.
public struct UsageSample: Codable, Equatable, Sendable {
    public var timestamp: Date
    public var usedPercent: Double

    public init(timestamp: Date, usedPercent: Double) {
        self.timestamp = timestamp
        self.usedPercent = usedPercent
    }
}

/// Recorded measurements for a single meter within its current quota window.
public struct MeterWindowHistory: Codable, Equatable, Sendable {
    public var windowSeconds: TimeInterval
    public var resetsAt: Date
    public var samples: [UsageSample]
    public var detail: String?
    public var source: String?

    public init(windowSeconds: TimeInterval,
                resetsAt: Date,
                samples: [UsageSample] = [],
                detail: String? = nil,
                source: String? = nil) {
        self.windowSeconds = windowSeconds
        self.resetsAt = resetsAt
        self.samples = samples
        self.detail = detail
        self.source = source
    }

    /// Whether a new snapshot belongs to the same quota window as this history.
    public func matches(windowSeconds otherWindow: TimeInterval, resetsAt otherResetsAt: Date) -> Bool {
        let windowTol = max(60, otherWindow * 0.05)
        guard abs(windowSeconds - otherWindow) <= windowTol else { return false }
        let resetTol = min(900, max(300, otherWindow * 0.02))
        return abs(resetsAt.timeIntervalSince(otherResetsAt)) <= resetTol
    }
}

/// Persists per-meter quota measurements for the current window (no secrets).
public final class UsageHistoryStore {
    public static let maxSamplesPerMeter = 1000

    private let fileURL: URL?
    private var histories: [String: MeterWindowHistory]

    /// Uses Application Support (automatically inside the sandbox container when sandboxed).
    public static func defaultURL() -> URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support", isDirectory: true)
        return base
            .appendingPathComponent("SecretAgentPacer", isDirectory: true)
            .appendingPathComponent("history.json")
    }

    public init(fileURL: URL? = nil) {
        self.fileURL = fileURL
        if let fileURL {
            self.histories = Self.load(from: fileURL)
        } else {
            self.histories = [:]
        }
    }

    /// Records a snapshot's measurement for its current quota window.
    public func record(_ snapshot: UsageSnapshot, now: Date = Date()) {
        guard let window = WindowSecondsLimit.validated(snapshot.windowSeconds), let resetsAt = snapshot.resetsAt else {
            return
        }

        let key = snapshot.meterID.rawValue
        let sampleTime = min(snapshot.observedAt, now)
        let used = min(100, max(0, snapshot.usedPercent))
        let windowStart = resetsAt.addingTimeInterval(-window)

        // Skip readings far outside the window bounds.
        if sampleTime < windowStart.addingTimeInterval(-300) || sampleTime > resetsAt.addingTimeInterval(300) {
            return
        }

        var history: MeterWindowHistory
        var metadataChanged = false
        if let existing = histories[key], existing.matches(windowSeconds: window, resetsAt: resetsAt) {
            history = existing
            if history.resetsAt != resetsAt || history.windowSeconds != window ||
                history.detail != snapshot.detail || history.source != snapshot.source {
                history.resetsAt = resetsAt
                history.windowSeconds = window
                history.detail = snapshot.detail
                history.source = snapshot.source
                metadataChanged = true
            }
        } else {
            history = MeterWindowHistory(
                windowSeconds: window,
                resetsAt: resetsAt,
                samples: [],
                detail: snapshot.detail,
                source: snapshot.source
            )
            metadataChanged = true
        }

        // If the meter provides historical samples (e.g. from a time-series API or script),
        // merge them cleanly with existing samples.
        if !snapshot.historicalSamples.isEmpty {
            let minSampleTime = windowStart.addingTimeInterval(-300)
            let maxSampleTime = min(resetsAt.addingTimeInterval(300), now.addingTimeInterval(60))
            var combined = history.samples
            combined.append(contentsOf: snapshot.historicalSamples)
            combined.append(UsageSample(timestamp: sampleTime, usedPercent: used))

            let filtered = combined
                .filter { $0.timestamp >= minSampleTime && $0.timestamp <= maxSampleTime }
                .map { UsageSample(timestamp: $0.timestamp, usedPercent: min(100, max(0, $0.usedPercent))) }
                .sorted { $0.timestamp < $1.timestamp }

            let unchangedInterval = max(300, min(1800, window / 200))
            var merged: [UsageSample] = []
            merged.reserveCapacity(filtered.count)
            for candidate in filtered {
                if let last = merged.last {
                    if last.usedPercent >= 25 && candidate.usedPercent < last.usedPercent - 20 {
                        merged = [candidate]
                        continue
                    }
                    if last.usedPercent >= 100 && candidate.usedPercent >= 100 {
                        continue
                    }
                    if candidate.timestamp <= last.timestamp {
                        continue
                    }
                    let delta = abs(candidate.usedPercent - last.usedPercent)
                    let shouldKeep = (candidate.usedPercent >= 100) || (delta >= 0.1) || (candidate.timestamp.timeIntervalSince(last.timestamp) >= unchangedInterval)
                    guard shouldKeep else { continue }
                }
                merged.append(candidate)
            }
            if merged.count > Self.maxSamplesPerMeter {
                merged = Self.compactSamples(merged, limit: Self.maxSamplesPerMeter)
            }
            if merged != history.samples || metadataChanged {
                history.samples = merged
                histories[key] = history
                saveIfNeeded()
            }
            return
        }

        // Detect an unexpected quota reset within a matching window (sharp drop in usage).
        if let last = history.samples.last, last.usedPercent >= 25 && used < last.usedPercent - 20 {
            history.samples = []
        }

        if let last = history.samples.last {
            if last.usedPercent >= 100 && used >= 100 {
                histories[key] = history
                if metadataChanged { saveIfNeeded() }
                return
            }
            if sampleTime <= last.timestamp {
                histories[key] = history
                if metadataChanged { saveIfNeeded() }
                return
            }
            let delta = abs(used - last.usedPercent)
            let unchangedInterval = max(300, min(1800, window / 200))
            let shouldRecord = (used >= 100) || (delta >= 0.1) || (sampleTime.timeIntervalSince(last.timestamp) >= unchangedInterval)
            guard shouldRecord else {
                histories[key] = history
                if metadataChanged { saveIfNeeded() }
                return
            }
        }

        history.samples.append(UsageSample(timestamp: sampleTime, usedPercent: used))
        if history.samples.count > Self.maxSamplesPerMeter {
            history.samples = Self.compactSamples(history.samples, limit: Self.maxSamplesPerMeter)
        }
        histories[key] = history
        saveIfNeeded()
    }

    public func samples(for meterID: MeterID, matching snapshot: UsageSnapshot) -> [UsageSample] {
        guard let window = WindowSecondsLimit.validated(snapshot.windowSeconds), let resetsAt = snapshot.resetsAt else {
            return []
        }
        guard let history = histories[meterID.rawValue],
              history.matches(windowSeconds: window, resetsAt: resetsAt) else {
            return []
        }
        return history.samples
    }

    public func storedHistory(for meterID: MeterID) -> MeterWindowHistory? {
        histories[meterID.rawValue]
    }

    public func fallbackSnapshot(for meterID: MeterID) -> UsageSnapshot? {
        guard let history = histories[meterID.rawValue],
              WindowSecondsLimit.validated(history.windowSeconds) != nil,
              let last = history.samples.last else {
            return nil
        }
        return UsageSnapshot(
            meterID: meterID,
            usedPercent: last.usedPercent,
            windowSeconds: history.windowSeconds,
            resetsAt: history.resetsAt,
            detail: history.detail,
            source: history.source ?? "cached",
            observedAt: last.timestamp,
            fetchedAt: last.timestamp,
            others: []
        )
    }

    private static func compactSamples(_ samples: [UsageSample], limit: Int) -> [UsageSample] {
        guard samples.count > limit, limit >= 2 else { return samples }
        let innerCount = limit - 2
        let sourceInner = samples.count - 2
        var result: [UsageSample] = [samples[0]]
        result.reserveCapacity(limit)
        for i in 0..<innerCount {
            let idx = 1 + Int((Double(i) / Double(max(1, innerCount - 1))) * Double(sourceInner - 1))
            result.append(samples[idx])
        }
        result.append(samples[samples.count - 1])
        return result
    }

    private static func load(from url: URL) -> [String: MeterWindowHistory] {
        guard let data = try? Data(contentsOf: url) else { return [:] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let decoded = (try? decoder.decode([String: MeterWindowHistory].self, from: data)) ?? [:]
        return decoded.filter { WindowSecondsLimit.validated($0.value.windowSeconds) != nil }
    }

    private func saveIfNeeded() {
        guard let fileURL else { return }
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard var data = try? encoder.encode(histories) else { return }
        if data.last != UInt8(ascii: "\n") {
            data.append(UInt8(ascii: "\n"))
        }
        do {
            try FileManager.default.createDirectory(
                at: fileURL.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            try data.write(to: fileURL, options: .atomic)
        } catch {
            // Non-fatal: history persistence should never disrupt menu bar refreshes.
        }
    }
}
