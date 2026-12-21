import CPacerFFI
import Foundation

private struct DumpFormatReq: Encodable {
    let meter: MeterConfig
    let snapshot: UsageSnapshot?
    let error: String?
    let now: Date
    let thresholds: Thresholds?
}

public enum DumpFormatter {
    public static func line(meter: MeterConfig, result: Result<UsageSnapshot, Error>, now: Date, thresholds: Thresholds) -> String {
        switch result {
        case .success(let s):
            let req = DumpFormatReq(meter: meter, snapshot: s, error: nil, now: now, thresholds: thresholds)
            return (try? RustBridge.callJSON(pacer_dump_format, req: req)) ?? "\(meter.id.rawValue)  error=ffi failed"
        case .failure(let error):
            let message = (error as? ProviderError)?.message ?? error.localizedDescription
            let req = DumpFormatReq(meter: meter, snapshot: nil, error: message, now: now, thresholds: thresholds)
            return (try? RustBridge.callJSON(pacer_dump_format, req: req)) ?? "\(meter.id.rawValue)  error=\(message)"
        }
    }

    public static func disabledLine(meter: MeterConfig) -> String {
        "\(meter.id.rawValue)  disabled"
    }
}
