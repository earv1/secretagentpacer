import Foundation

/// Built-in Claude Code OAuth usage preset (Direct build).
public struct ClaudeProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .claude
    public let meterID: MeterID
    public static let defaultKeychainService = "Claude Code-credentials"

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        ClaudeProvider(
            meterID: meter.id,
            home: context.home,
            credentialsPath: meter.source.credentialsPath,
            keychainService: meter.source.keychainService,
            sandboxed: context.sandboxed
        )
    }

    private let home: URL
    private let credentialsPath: String?
    private let keychainService: String?
    private let sandboxed: Bool

    public init(meterID: MeterID = .claude,
                home: URL = FileManager.default.homeDirectoryForCurrentUser,
                credentialsPath: String? = nil,
                keychainService: String? = nil,
                sandboxed: Bool = false) {
        self.meterID = meterID
        self.home = home
        self.credentialsPath = credentialsPath
        self.keychainService = keychainService
        self.sandboxed = sandboxed
    }

    public var resolvedCredentialsURL: URL? {
        guard let credentialsPath else {
            return home.appendingPathComponent(".claude/.credentials.json")
        }
        let trimmed = credentialsPath.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return nil }
        return URL(fileURLWithPath: PacerConfig.expandPath(trimmed, home: home))
    }

    public var resolvedKeychainService: String? {
        guard let keychainService else { return Self.defaultKeychainService }
        let trimmed = keychainService.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    public static func selectFreshest(_ candidates: [ClaudeCredentials?], now: Date) -> ClaudeCredentials? {
        for case let c? in candidates {
            if c.expiresAt == nil || c.expiresAt! > now.addingTimeInterval(60) { return c }
        }
        return nil
    }

    static func claudeCodeUserAgent(home: URL) -> String {
        let dir = home.appendingPathComponent(".local/share/claude/versions")
        let versions = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        let newest = versions.filter { $0.first?.isNumber == true }
            .max { $0.compare($1, options: .numeric) == .orderedAscending }
        return "claude-code/\(newest ?? "2.1.328")"
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        guard !sandboxed else {
            throw ProviderError("Built-in Claude preset requires the Direct build; in App Store mode use a script or file feed")
        }

        let fileCandidate = resolvedCredentialsURL
            .flatMap { try? Data(contentsOf: $0) }
            .flatMap { try? ClaudeParser.parseCredentials($0) }

        var keychainWithAccount: ClaudeCredentials?
        var keychainNoAccount: ClaudeCredentials?
        if let service = resolvedKeychainService {
            keychainWithAccount = (try? KeychainCLI.readGenericPassword(service: service, account: NSUserName()))
                .flatMap { try? ClaudeParser.parseCredentials(Data($0.utf8)) }
            keychainNoAccount = (try? KeychainCLI.readGenericPassword(service: service))
                .flatMap { try? ClaudeParser.parseCredentials(Data($0.utf8)) }
        }

        let candidates = [keychainWithAccount, keychainNoAccount, fileCandidate]
        guard let c = Self.selectFreshest(candidates, now: now) else {
            if candidates.allSatisfy({ $0 == nil }) {
                if let service = resolvedKeychainService {
                    throw ProviderError("Not logged in to Claude Code (no Keychain item \"\(service)\")")
                }
                throw ProviderError("Not logged in to Claude Code (no credentials found)")
            }
            let expiresAt = candidates.compactMap { $0 }.first?.expiresAt
            let relative = expiresAt.map { Format.relative($0, now: now) } ?? "already"
            throw ProviderError("Claude token expired \(relative) — run `claude` to refresh")
        }

        let subscriptionType = c.subscriptionType
            ?? keychainWithAccount?.subscriptionType
            ?? keychainNoAccount?.subscriptionType
            ?? fileCandidate?.subscriptionType

        var req = URLRequest(url: URL(string: "https://api.anthropic.com/api/oauth/usage")!)
        req.httpMethod = "GET"
        req.setValue("Bearer \(c.accessToken)", forHTTPHeaderField: "Authorization")
        req.setValue("oauth-2025-04-20", forHTTPHeaderField: "anthropic-beta")
        req.setValue(Self.claudeCodeUserAgent(home: home), forHTTPHeaderField: "User-Agent")
        let (d, code) = try await HTTP.send(req)

        switch code {
        case 200:
            var s = try ClaudeParser.parseUsage(d, meterID: meterID, now: now)
            s.detail = subscriptionType.map { "plan: \($0)" }
            return s
        case 401, 403:
            throw ProviderError("Claude rejected the token (HTTP \(code)) — run `claude` to refresh it")
        case 429:
            throw ProviderError("Anthropic rate-limited the usage query (HTTP 429); will retry")
        default:
            throw ProviderError("Claude usage HTTP \(code) \(HTTP.errorSummary(d))")
        }
    }
}
