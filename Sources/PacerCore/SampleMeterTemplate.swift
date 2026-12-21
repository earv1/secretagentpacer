import Foundation

/// Generates a starter local JSON feed (`feeds/sample-meter.json`) and its matching `MeterConfig`
/// so users can test live file-backed pace graphs with one click and no coding agent required.
public enum SampleMeterTemplate {
    public static let meterID: MeterID = "sample"
    public static let meterName = "Sample File Meter"
    public static let relativeFeedPath = "feeds/sample-meter.json"

    public static var meterConfig: MeterConfig {
        MeterConfig(
            id: meterID,
            name: meterName,
            enabled: true,
            source: MeterSourceConfig(type: .file, path: relativeFeedPath)
        )
    }

    /// Returns a copy of `config` with the sample file meter upserted (idempotent by `id: "sample"`)
    /// and `demoMode` turned off so the sample file meter is immediately active.
    public static func upsertingSampleMeter(into config: PacerConfig) -> PacerConfig {
        config
            .upsertingMeter(meterConfig)
            .withDemoMode(false)
    }

    /// Generates a realistic, editable `PacerPayload` JSON document for `feeds/sample-meter.json`.
    public static func payloadJSON(now: Date = Date()) throws -> Data {
        let iso = ISO8601DateFormatter()
        iso.formatOptions = [.withInternetDateTime]

        let windowSeconds = 7 * 86_400 // 604800 (7d)
        let resetsAt = now.addingTimeInterval(3.5 * 86_400)
        let fiveHourReset = now.addingTimeInterval(3.2 * 3600)

        // 10 realistic history points spanning the past 36 hours (every 4 hours) ending at 42%.
        let historyPoints: [(hoursAgo: Double, usedPercent: Double)] = [
            (36, 14.0),
            (32, 17.5),
            (28, 20.0),
            (24, 23.5),
            (20, 26.0),
            (16, 29.5),
            (12, 33.0),
            (8, 36.0),
            (4, 39.5),
            (0, 42.0),
        ]

        let history: [[String: Any]] = historyPoints.map { point in
            [
                "timestamp": iso.string(from: now.addingTimeInterval(-point.hoursAgo * 3600)),
                "usedPercent": point.usedPercent,
            ]
        }

        let payload: [String: Any] = [
            "usedPercent": 42.0,
            "windowSeconds": windowSeconds,
            "resetsAt": iso.string(from: resetsAt),
            "detail": "Edit usedPercent in feeds/sample-meter.json and save to see live updates",
            "source": "sample-file",
            "others": [
                [
                    "label": "5h",
                    "usedPercent": 28.0,
                    "resetsAt": iso.string(from: fiveHourReset),
                ],
            ],
            "history": history,
        ]

        var data = try JSONSerialization.data(
            withJSONObject: payload,
            options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        )
        if data.last != UInt8(ascii: "\n") {
            data.append(UInt8(ascii: "\n"))
        }
        return data
    }
}
