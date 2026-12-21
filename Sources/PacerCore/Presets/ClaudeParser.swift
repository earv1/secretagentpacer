import CPacerFFI
import Foundation

public struct ClaudeCredentials: Equatable, Decodable, Sendable {
    public var accessToken: String
    public var expiresAt: Date?
    public var subscriptionType: String?
}

private struct ClaudeCredentialsReq: Encodable {
    let op = "claudeCredentials"
    let dataBase64: String
}

private struct ClaudeUsageReq: Encodable {
    let op = "claudeUsage"
    let dataBase64: String
    let meterId: MeterID
    let now: Date
}

public enum ClaudeParser {
    public static let weekSeconds: TimeInterval = 604_800

    public static func parseCredentials(_ data: Data) throws -> ClaudeCredentials {
        do {
            return try RustBridge.callJSON(
                pacer_preset_parse,
                req: ClaudeCredentialsReq(dataBase64: data.base64EncodedString())
            )
        } catch {
            throw RustBridge.mapProviderError(error)
        }
    }

    public static func parseUsage(_ data: Data, meterID: MeterID = .claude, now: Date) throws -> UsageSnapshot {
        do {
            return try RustBridge.callJSON(
                pacer_preset_parse,
                req: ClaudeUsageReq(dataBase64: data.base64EncodedString(), meterId: meterID, now: now)
            )
        } catch {
            throw RustBridge.mapProviderError(error)
        }
    }
}
