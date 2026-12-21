import CPacerFFI
import Foundation

private struct PayloadParseReq: Encodable {
    let dataBase64: String
    let meterId: MeterID
    let defaultSource: String
    let now: Date
}

/// Universal JSON payload contract accepted by `file`, `command`, `script`, and direct `http` meters.
public enum PacerPayload {
    public static func parse(_ data: Data,
                             meterID: MeterID,
                             defaultSource: String,
                             now: Date = Date()) throws -> UsageSnapshot {
        let req = PayloadParseReq(
            dataBase64: data.base64EncodedString(),
            meterId: meterID,
            defaultSource: defaultSource,
            now: now
        )
        do {
            return try RustBridge.callJSON(pacer_payload_parse, req: req)
        } catch {
            throw RustBridge.mapProviderError(error)
        }
    }

    public static func parseObject(_ root: [String: Any],
                                   meterID: MeterID,
                                   defaultSource: String,
                                   now: Date = Date()) throws -> UsageSnapshot {
        guard JSONSerialization.isValidJSONObject(root) else {
            throw ProviderError("Meter \"\(meterID.rawValue)\": invalid JSON object")
        }
        let data = try JSONSerialization.data(withJSONObject: root)
        return try parse(data, meterID: meterID, defaultSource: defaultSource, now: now)
    }
}
