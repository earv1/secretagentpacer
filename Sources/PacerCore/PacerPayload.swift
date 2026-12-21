import Foundation

/// Universal JSON payload contract accepted by `file`, `command`, `script`, and direct `http` meters.
///
/// Minimum valid JSON:
/// ```json
/// { "usedPercent": 42.5 }
/// ```
/// Or with `remainingPercent` (`usedPercent = 100 - remainingPercent`),
/// or with `used` + `limit` (`usedPercent = (used / limit) * 100`).
public enum PacerPayload {
    public static func parse(_ data: Data,
                             meterID: MeterID,
                             defaultSource: String,
                             now: Date = Date()) throws -> UsageSnapshot {
        let root = try J.object(data, "Meter \"\(meterID.rawValue)\"")
        return try parseObject(root, meterID: meterID, defaultSource: defaultSource, now: now)
    }

    public static func parseObject(_ root: [String: Any],
                                   meterID: MeterID,
                                   defaultSource: String,
                                   now: Date = Date()) throws -> UsageSnapshot {
        let usedPercent: Double
        if let u = J.double(root["usedPercent"]) ?? J.double(root["used_percent"]) {
            usedPercent = u
        } else if let rem = J.double(root["remainingPercent"]) ?? J.double(root["remaining_percent"]) {
            usedPercent = 100.0 - rem
        } else if let used = J.double(root["used"]), let limit = J.double(root["limit"]), limit > 0 {
            usedPercent = (used / limit) * 100.0
        } else {
            throw ProviderError("Payload for \"\(meterID.rawValue)\" must include usedPercent, remainingPercent, or used + limit")
        }

        guard usedPercent.isFinite else {
            throw ProviderError("Payload for \"\(meterID.rawValue)\" has non-finite usedPercent")
        }

        let windowSeconds = J.double(root["windowSeconds"]) ?? J.double(root["window_seconds"])
        let resetsAt = DateParsing.epochOrISO(root["resetsAt"] ?? root["resets_at"])
        let observedAt = DateParsing.epochOrISO(root["observedAt"] ?? root["observed_at"]) ?? now
        let detail = J.string(root["detail"])
        let source = J.string(root["source"]) ?? defaultSource
        let note = J.string(root["note"])

        var others: [UsageWindow] = []
        if let rawOthers = J.array(root["others"]) {
            for entry in rawOthers {
                guard let obj = J.dict(entry),
                      let label = J.string(obj["label"]) else { continue }
                let otherUsed: Double?
                if let u = J.double(obj["usedPercent"]) ?? J.double(obj["used_percent"]) {
                    otherUsed = u
                } else if let rem = J.double(obj["remainingPercent"]) ?? J.double(obj["remaining_percent"]) {
                    otherUsed = 100.0 - rem
                } else if let used = J.double(obj["used"]), let limit = J.double(obj["limit"]), limit > 0 {
                    otherUsed = (used / limit) * 100.0
                } else {
                    otherUsed = nil
                }
                guard let otherUsed, otherUsed.isFinite else { continue }
                let otherReset = DateParsing.epochOrISO(obj["resetsAt"] ?? obj["resets_at"])
                others.append(UsageWindow(label: label, usedPercent: otherUsed, resetsAt: otherReset))
            }
        }

        var history: [UsageSample] = []
        if let rawHistory = J.array(root["history"]) {
            for entry in rawHistory {
                guard let obj = J.dict(entry),
                      let ts = DateParsing.epochOrISO(obj["timestamp"] ?? obj["ts"] ?? obj["time"]) else { continue }
                let sampleUsed: Double?
                if let u = J.double(obj["usedPercent"]) ?? J.double(obj["used_percent"]) {
                    sampleUsed = u
                } else if let rem = J.double(obj["remainingPercent"]) ?? J.double(obj["remaining_percent"]) {
                    sampleUsed = 100.0 - rem
                } else if let used = J.double(obj["used"]), let limit = J.double(obj["limit"]), limit > 0 {
                    sampleUsed = (used / limit) * 100.0
                } else {
                    sampleUsed = nil
                }
                guard let sampleUsed, sampleUsed.isFinite else { continue }
                history.append(UsageSample(timestamp: ts, usedPercent: sampleUsed))
            }
        }

        return UsageSnapshot(
            meterID: meterID,
            usedPercent: usedPercent,
            windowSeconds: windowSeconds.flatMap { $0 > 0 ? $0 : nil },
            resetsAt: resetsAt,
            detail: detail,
            source: source,
            note: note,
            observedAt: observedAt,
            fetchedAt: now,
            others: others,
            historicalSamples: history
        )
    }
}
