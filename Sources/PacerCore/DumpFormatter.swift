import Foundation

public enum DumpFormatter {
    public static func line(meter: MeterConfig, result: Result<UsageSnapshot, Error>, now: Date, thresholds: Thresholds) -> String {
        switch result {
        case .success(let s):
            let pace = PaceCalculator.pace(for: s, now: now, thresholds: thresholds)
            let level = PaceCalculator.level(for: ProviderState(snapshot: s), now: now, thresholds: thresholds)
            let resets = s.resetsAt.map { ISO8601DateFormatter().string(from: $0) } ?? "-"
            let projected = pace.projectedPercent.map { String(format: "%.1f", $0) + "%" } ?? "-"
            let hits100 = pace.hits100At.map { ISO8601DateFormatter().string(from: $0) } ?? "-"
            let others = s.others.map { "\($0.label):\(Int($0.usedPercent))%" }.joined(separator: ",")
            return "\(meter.id.rawValue)  used=\(String(format: "%.1f", s.usedPercent))%  window=\(Format.windowLabel(s.windowSeconds))\(s.windowInferred ? "(inferred)" : "")  resets=\(resets)  projected=\(projected)  level=\(level.rawValue)  hits100=\(hits100)  detail=\(s.detail ?? "-")  source=\(s.source)  note=\(s.note ?? "-")  others=\(others)"
        case .failure(let error):
            let message = (error as? ProviderError)?.message ?? error.localizedDescription
            return "\(meter.id.rawValue)  error=\(message)"
        }
    }

    public static func disabledLine(meter: MeterConfig) -> String {
        "\(meter.id.rawValue)  disabled"
    }
}
