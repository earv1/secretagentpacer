import CPacerFFI
import Foundation

public struct CodexAuth: Equatable, Decodable, Sendable {
    public var accessToken: String
    public var accountId: String?
    public var expiresAt: Date?
}

private struct CodexAuthReq: Encodable {
    let op = "codexAuth"
    let dataBase64: String
}

private struct CodexJwtExpiryReq: Encodable {
    let op = "codexJwtExpiry"
    let jwt: String
}

private struct CodexWhamUsageReq: Encodable {
    let op = "codexWhamUsage"
    let dataBase64: String
    let meterId: MeterID
    let now: Date
}

private struct CodexSessionLineReq: Encodable {
    let op = "codexSessionLine"
    let line: String
    let meterId: MeterID
    let now: Date
}

private struct CodexSessionLogReq: Encodable {
    let op = "codexSessionLog"
    let dataBase64: String
    let meterId: MeterID
    let now: Date
}

public enum CodexParser {
    public static let weekSeconds: TimeInterval = 604_800

    public static func parseAuth(_ data: Data) throws -> CodexAuth {
        do {
            return try RustBridge.callJSON(
                pacer_preset_parse,
                req: CodexAuthReq(dataBase64: data.base64EncodedString())
            )
        } catch {
            throw RustBridge.mapProviderError(error)
        }
    }

    public static func jwtExpiry(_ jwt: String) -> Date? {
        try? RustBridge.callJSON(pacer_preset_parse, req: CodexJwtExpiryReq(jwt: jwt))
    }

    public static func parseWhamUsage(_ data: Data, meterID: MeterID = .codex, now: Date) throws -> UsageSnapshot {
        do {
            return try RustBridge.callJSON(
                pacer_preset_parse,
                req: CodexWhamUsageReq(dataBase64: data.base64EncodedString(), meterId: meterID, now: now)
            )
        } catch {
            throw RustBridge.mapProviderError(error)
        }
    }

    public static func parseSessionLine(_ line: String, meterID: MeterID = .codex, fetchedAt: Date) -> UsageSnapshot? {
        try? RustBridge.callJSON(
            pacer_preset_parse,
            req: CodexSessionLineReq(line: line, meterId: meterID, now: fetchedAt)
        )
    }

    public static func parseSessionLog(_ text: String, meterID: MeterID = .codex, fetchedAt: Date) -> UsageSnapshot? {
        try? RustBridge.callJSON(
            pacer_preset_parse,
            req: CodexSessionLogReq(dataBase64: Data(text.utf8).base64EncodedString(), meterId: meterID, now: fetchedAt)
        )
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
