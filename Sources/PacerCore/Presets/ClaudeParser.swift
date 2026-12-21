import Foundation

public struct ClaudeCredentials: Equatable, Sendable {
    public var accessToken: String
    public var expiresAt: Date?
    public var subscriptionType: String?
}

public enum ClaudeParser {
    public static let weekSeconds: TimeInterval = 604_800

    public static func parseCredentials(_ data: Data) throws -> ClaudeCredentials {
        let root = try J.object(data, "Claude credentials")
        guard let o = J.dict(root["claudeAiOauth"]), let tok = J.string(o["accessToken"]) else {
            throw ProviderError("Claude credentials have no claudeAiOauth.accessToken — log in with `claude`")
        }
        return ClaudeCredentials(
            accessToken: tok,
            expiresAt: DateParsing.epochOrISO(o["expiresAt"]),
            subscriptionType: J.string(o["subscriptionType"])
        )
    }

    public static func parseUsage(_ data: Data, meterID: MeterID = .claude, now: Date) throws -> UsageSnapshot {
        let root = try J.object(data, "Claude usage")
        guard let week = J.dict(root["seven_day"]), let used = J.double(week["utilization"]) else {
            throw ProviderError("Claude usage response has no seven_day window")
        }
        let extras: [(String, String)] = [
            ("five_hour", "5h"),
            ("seven_day_opus", "7d Opus"),
            ("seven_day_sonnet", "7d Sonnet"),
            ("seven_day_oauth_apps", "7d OAuth apps"),
        ]
        let others = extras.compactMap { key, label -> UsageWindow? in
            guard let w = J.dict(root[key]), let u = J.double(w["utilization"]) else { return nil }
            return UsageWindow(label: label, usedPercent: u, resetsAt: DateParsing.iso8601(J.string(w["resets_at"])))
        }
        return UsageSnapshot(
            meterID: meterID,
            usedPercent: used,
            windowSeconds: weekSeconds,
            resetsAt: DateParsing.iso8601(J.string(week["resets_at"])),
            source: "live",
            observedAt: now,
            fetchedAt: now,
            others: others
        )
    }
}
