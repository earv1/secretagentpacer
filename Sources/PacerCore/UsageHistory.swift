import CPacerFFI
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

private struct HistoryInitReq: Encodable {
    let filePath: String?
}

private struct HistoryRecordReq: Encodable {
    let op = "record"
    let snapshot: UsageSnapshot
    let now: Date
}

private struct HistorySamplesReq: Encodable {
    let op = "samples"
    let meterId: MeterID
    let snapshot: UsageSnapshot
}

private struct HistoryFallbackReq: Encodable {
    let op = "fallbackSnapshot"
    let meterId: MeterID
}

/// Persists per-meter quota measurements for the current window (no secrets).
public final class UsageHistoryStore {
    public static let maxSamplesPerMeter = 1000

    private let fileURL: URL?
    private let handle: OpaquePointer?

    /// Uses Application Support (automatically inside the sandbox container when sandboxed).
    public static func defaultURL() -> URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support", isDirectory: true)
        return base
            .appendingPathComponent("SecretAgentPacer", isDirectory: true)
            .appendingPathComponent("history.json")
    }
    /// Resolves the `history.json` URL for a given config URL.
    ///
    /// Sandboxed builds always keep the container's default Application Support path.
    /// Direct builds isolate `history.json` alongside the config file whenever a custom
    /// config path (via `--config` or `SECRETAGENTPACER_CONFIG`) differs from the
    /// standard default config URL.
    public static func url(
        forConfigURL configURL: URL,
        sandboxed: Bool = false,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        defaultHistoryURL: URL = UsageHistoryStore.defaultURL()
    ) -> URL {
        if sandboxed {
            return defaultHistoryURL
        }
        let standardDefault = PacerConfig.standardDefaultURL(sandboxed: false, home: home)
        if configURL.standardizedFileURL == standardDefault.standardizedFileURL {
            return defaultHistoryURL
        }
        return configURL
            .standardizedFileURL
            .deletingLastPathComponent()
            .appendingPathComponent("history.json")
    }

    public init(fileURL: URL? = nil) {
        self.fileURL = fileURL
        let initReq = HistoryInitReq(filePath: fileURL?.path)
        if let data = try? RustBridge.makeEncoder().encode(initReq),
           let str = String(data: data, encoding: .utf8) {
            self.handle = str.withCString { pacer_history_new($0) }
        } else {
            self.handle = pacer_history_new("{\"filePath\":null}")
        }
    }

    deinit {
        if let handle {
            pacer_history_free(handle)
        }
    }

    /// Records a snapshot's measurement for its current quota window.
    public func record(_ snapshot: UsageSnapshot, now: Date = Date()) {
        guard let handle else { return }
        let _: Bool? = try? RustBridge.callHandleJSON(
            handle,
            pacer_history_call,
            req: HistoryRecordReq(snapshot: snapshot, now: now)
        )
    }

    public func samples(for meterID: MeterID, matching snapshot: UsageSnapshot) -> [UsageSample] {
        guard let handle else { return [] }
        return (try? RustBridge.callHandleJSON(
            handle,
            pacer_history_call,
            req: HistorySamplesReq(meterId: meterID, snapshot: snapshot)
        )) ?? []
    }

    public func storedHistory(for meterID: MeterID) -> MeterWindowHistory? {
        if let fileURL,
           let data = try? Data(contentsOf: fileURL),
           let decoded = try? RustBridge.makeDecoder().decode([String: MeterWindowHistory].self, from: data),
           let hit = decoded[meterID.rawValue] {
            return hit
        }
        guard let snap = fallbackSnapshot(for: meterID),
              let window = snap.windowSeconds,
              let resetsAt = snap.resetsAt else {
            return nil
        }
        return MeterWindowHistory(
            windowSeconds: window,
            resetsAt: resetsAt,
            samples: samples(for: meterID, matching: snap),
            detail: snap.detail,
            source: snap.source
        )
    }

    public func fallbackSnapshot(for meterID: MeterID) -> UsageSnapshot? {
        guard let handle else { return nil }
        return try? RustBridge.callHandleJSON(
            handle,
            pacer_history_call,
            req: HistoryFallbackReq(meterId: meterID)
        )
    }
}
