import CPacerFFI
import Foundation

private struct SampleMeterOpReq: Encodable {
    let op = "meterConfig"
}

private struct SampleMeterUpsertReq: Encodable {
    let op = "upsert"
    let config: PacerConfig
}

private struct SampleMeterPayloadReq: Encodable {
    let op = "payloadJson"
    let now: Date
}

/// Generates a starter local JSON feed (`feeds/sample-meter.json`) and its matching `MeterConfig`
/// so users can test live file-backed pace graphs with one click and no coding agent required.
public enum SampleMeterTemplate {
    public static let meterID: MeterID = "sample"
    public static let meterName = "Sample File Meter"
    public static let relativeFeedPath = "feeds/sample-meter.json"

    public static var meterConfig: MeterConfig {
        (try? RustBridge.callJSON(pacer_sample_meter, req: SampleMeterOpReq())) ?? MeterConfig(
            id: meterID,
            name: meterName,
            enabled: true,
            source: MeterSourceConfig(type: .file, path: relativeFeedPath)
        )
    }

    /// Returns a copy of `config` with the sample file meter upserted (idempotent by `id: "sample"`)
    /// and `demoMode` turned off so the sample file meter is immediately active.
    public static func upsertingSampleMeter(into config: PacerConfig) -> PacerConfig {
        (try? RustBridge.callJSON(pacer_sample_meter, req: SampleMeterUpsertReq(config: config)))
            ?? config.upsertingMeter(meterConfig).withDemoMode(false)
    }

    /// Generates a realistic, editable `PacerPayload` JSON document for `feeds/sample-meter.json`.
    public static func payloadJSON(now: Date = Date()) throws -> Data {
        let jsonStr: String = try RustBridge.callJSON(pacer_sample_meter, req: SampleMeterPayloadReq(now: now))
        return Data(jsonStr.utf8)
    }
}
