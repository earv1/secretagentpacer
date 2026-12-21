import Foundation

public enum Format {
    public static func percent(_ v: Double?) -> String { v.map { "\(Int($0.rounded()))%" } ?? "—" }

    public static func windowLabel(_ seconds: TimeInterval?) -> String {
        guard let s = seconds, s > 0 else { return "unknown window" }
        let i = Int(s.rounded())
        if i % 86_400 == 0 { return "\(i / 86_400)d" }
        if i % 3_600 == 0 { return "\(i / 3_600)h" }
        return "\(max(1, i / 60))m"
    }

    /// "in 2d 3h", "in 3h 20m", "in 12m", "now", "5m ago", "2h 1m ago"
    public static func relative(_ date: Date, now: Date) -> String {
        let delta = date.timeIntervalSince(now)
        let a = Int(abs(delta)) / 60
        if a == 0 { return "now" }
        let d = a / 1440, h = (a % 1440) / 60, m = a % 60
        let body = d > 0 ? "\(d)d \(h)h" : (h > 0 ? "\(h)h \(m)m" : "\(m)m")
        return delta > 0 ? "in \(body)" : "\(body) ago"
    }

    /// "14:05" if same day as now, else "Thu 3 Dec 14:05" (local time zone).
    public static func clock(_ date: Date, now: Date, calendar: Calendar = .current) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_GB")
        f.timeZone = calendar.timeZone
        f.dateFormat = calendar.isDate(date, inSameDayAs: now) ? "HH:mm" : "EEE d MMM HH:mm"
        return f.string(from: date)
    }
}
