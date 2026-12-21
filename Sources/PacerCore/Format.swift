import CPacerFFI
import Foundation

private struct FormatPercentReq: Encodable {
    let op = "percent"
    let value: Double?
}

private struct FormatWindowLabelReq: Encodable {
    let op = "windowLabel"
    let seconds: Double?
}

private struct FormatRelativeReq: Encodable {
    let op = "relative"
    let date: Date
    let now: Date
}

private struct FormatClockReq: Encodable {
    let op = "clock"
    let date: Date
    let now: Date
    let localOffsetSecs: Int32
}

public enum Format {
    public static func percent(_ v: Double?) -> String {
        (try? RustBridge.callJSON(pacer_format, req: FormatPercentReq(value: v))) ?? "—"
    }

    public static func windowLabel(_ seconds: TimeInterval?) -> String {
        (try? RustBridge.callJSON(pacer_format, req: FormatWindowLabelReq(seconds: seconds))) ?? "unknown window"
    }

    /// "in 2d 3h", "in 3h 20m", "in 12m", "now", "5m ago", "2h 1m ago"
    public static func relative(_ date: Date, now: Date) -> String {
        (try? RustBridge.callJSON(pacer_format, req: FormatRelativeReq(date: date, now: now))) ?? "now"
    }

    /// "14:05" if same day as now, else "Thu 3 Dec 14:05" (local time zone).
    public static func clock(_ date: Date, now: Date, calendar: Calendar = .current) -> String {
        let offset = Int32(calendar.timeZone.secondsFromGMT(for: date))
        return (try? RustBridge.callJSON(pacer_format, req: FormatClockReq(date: date, now: now, localOffsetSecs: offset))) ?? ""
    }
}
