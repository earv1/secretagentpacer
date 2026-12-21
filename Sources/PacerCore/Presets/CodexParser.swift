import Foundation

public struct CodexAuth: Equatable, Sendable {
    public var accessToken: String
    public var accountId: String?
    public var expiresAt: Date?
}

public enum CodexParser {
    public static let weekSeconds: TimeInterval = 604_800

    public static func parseAuth(_ data: Data) throws -> CodexAuth {
        let root = try J.object(data, "Codex auth")
        guard let tokens = J.dict(root["tokens"]), let access = J.string(tokens["access_token"]) else {
            throw ProviderError("Codex auth.json has no ChatGPT access token — run `codex login`")
        }
        let accountId = J.string(tokens["account_id"])
        return CodexAuth(accessToken: access, accountId: accountId, expiresAt: jwtExpiry(access))
    }

    public static func jwtExpiry(_ jwt: String) -> Date? {
        let parts = jwt.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count >= 2 else { return nil }
        var s = String(parts[1]).replacingOccurrences(of: "-", with: "+")
            .replacingOccurrences(of: "_", with: "/")
        while s.count % 4 != 0 { s += "=" }
        guard let data = Data(base64Encoded: s),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        return DateParsing.epochOrISO(obj["exp"])
    }

    private static func pick(_ windows: [(seconds: Double, used: Double, reset: Date?)])
        -> (chosen: (seconds: Double, used: Double, reset: Date?), others: [(seconds: Double, used: Double, reset: Date?)]) {
        if let i = windows.firstIndex(where: { $0.seconds == 604_800 }) {
            var rest = windows
            let chosen = rest.remove(at: i)
            return (chosen, rest)
        }
        var rest = windows
        let maxIndex = rest.indices.max(by: { rest[$0].seconds < rest[$1].seconds })!
        let chosen = rest.remove(at: maxIndex)
        return (chosen, rest)
    }

    public static func parseWhamUsage(_ data: Data, meterID: MeterID = .codex, now: Date) throws -> UsageSnapshot {
        let root = try J.object(data, "Codex usage")
        let rateLimit = J.dict(root["rate_limit"])
        var windows: [(seconds: Double, used: Double, reset: Date?)] = []
        for key in ["primary_window", "secondary_window"] {
            guard let w = J.dict(rateLimit?[key]), let used = J.double(w["used_percent"]),
                  let seconds = J.double(w["limit_window_seconds"]) else { continue }
            let reset = DateParsing.epochOrISO(w["reset_at"]) ?? J.double(w["reset_after_seconds"]).map { now.addingTimeInterval($0) }
            windows.append((seconds, used, reset))
        }
        guard !windows.isEmpty else {
            throw ProviderError("Codex usage response has no rate-limit windows")
        }
        let (chosen, rest) = pick(windows)
        let others = rest.map { UsageWindow(label: Format.windowLabel($0.seconds), usedPercent: $0.used, resetsAt: $0.reset) }
        return UsageSnapshot(
            meterID: meterID,
            usedPercent: chosen.used,
            windowSeconds: chosen.seconds,
            resetsAt: chosen.reset,
            detail: J.string(root["plan_type"]).map { "plan: \($0)" },
            source: "live",
            observedAt: now,
            fetchedAt: now,
            others: others
        )
    }

    public static func parseSessionLine(_ line: String, meterID: MeterID = .codex, fetchedAt: Date) -> UsageSnapshot? {
        guard line.contains("\"rate_limits\":{") else { return nil }
        guard let data = line.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        guard let payload = J.dict(obj["payload"]), let rateLimits = J.dict(payload["rate_limits"]) else { return nil }
        var windows: [(seconds: Double, used: Double, reset: Date?)] = []
        for key in ["primary", "secondary"] {
            guard let w = J.dict(rateLimits[key]), let used = J.double(w["used_percent"]),
                  let minutes = J.double(w["window_minutes"]) else { continue }
            windows.append((minutes * 60, used, DateParsing.epochOrISO(w["resets_at"])))
        }
        guard !windows.isEmpty else { return nil }
        let (chosen, rest) = pick(windows)
        let others = rest.map { UsageWindow(label: Format.windowLabel($0.seconds), usedPercent: $0.used, resetsAt: $0.reset) }
        let observedAt = DateParsing.iso8601(J.string(obj["timestamp"])) ?? fetchedAt
        let detail = J.string(rateLimits["plan_type"]).map { "plan: \($0)" }
        return UsageSnapshot(
            meterID: meterID,
            usedPercent: chosen.used,
            windowSeconds: chosen.seconds,
            resetsAt: chosen.reset,
            detail: detail,
            source: "session log",
            observedAt: observedAt,
            fetchedAt: fetchedAt,
            others: others
        )
    }

    public static func parseSessionLog(_ text: String, meterID: MeterID = .codex, fetchedAt: Date) -> UsageSnapshot? {
        for line in text.split(separator: "\n", omittingEmptySubsequences: true).reversed() {
            if let s = parseSessionLine(String(line), meterID: meterID, fetchedAt: fetchedAt) { return s }
        }
        return nil
    }

    public static func latestSessionSnapshot(sessionsDir: URL, meterID: MeterID = .codex, fetchedAt: Date, maxFiles: Int = 10) -> UsageSnapshot? {
        guard let enumerator = FileManager.default.enumerator(
            at: sessionsDir,
            includingPropertiesForKeys: [.contentModificationDateKey],
            options: [.skipsHiddenFiles]
        ) else { return nil }
        var files: [(url: URL, date: Date)] = []
        for item in enumerator {
            guard let url = item as? URL, url.pathExtension == "jsonl" else { continue }
            let date = (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast
            files.append((url, date))
        }
        files.sort { $0.date > $1.date }
        for file in files.prefix(maxFiles) {
            guard let text = try? String(contentsOf: file.url, encoding: .utf8) else { continue }
            if let s = parseSessionLog(text, meterID: meterID, fetchedAt: fetchedAt) { return s }
        }
        return nil
    }
}
