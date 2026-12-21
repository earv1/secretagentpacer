import Foundation

/// Built-in ChatGPT / Codex CLI usage preset (Direct build).
public struct CodexProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .codex
    public let meterID: MeterID

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        CodexProvider(
            meterID: meter.id,
            home: context.home,
            authPath: meter.source.authPath,
            sessionsDir: meter.source.sessionsDir,
            sandboxed: context.sandboxed
        )
    }
    private let home: URL
    private let authPath: String?
    private let sessionsDir: String?
    private let sandboxed: Bool

    public init(meterID: MeterID = .codex,
                home: URL = FileManager.default.homeDirectoryForCurrentUser,
                authPath: String? = nil,
                sessionsDir: String? = nil,
                sandboxed: Bool = false) {
        self.meterID = meterID
        self.home = home
        self.authPath = authPath
        self.sessionsDir = sessionsDir
        self.sandboxed = sandboxed
    }

    public var resolvedAuthURL: URL? {
        guard let authPath else {
            return home.appendingPathComponent(".codex/auth.json")
        }
        let trimmed = authPath.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return nil }
        return URL(fileURLWithPath: PacerConfig.expandPath(trimmed, home: home))
    }

    public var resolvedSessionsDirURL: URL? {
        guard let sessionsDir else {
            return home.appendingPathComponent(".codex/sessions")
        }
        let trimmed = sessionsDir.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return nil }
        return URL(fileURLWithPath: PacerConfig.expandPath(trimmed, home: home))
    }

    public static func selectFreshest(_ candidates: [CodexAuth?], now: Date) -> CodexAuth? {
        for case let c? in candidates {
            if c.expiresAt == nil || c.expiresAt! > now.addingTimeInterval(60) { return c }
        }
        return nil
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        guard !sandboxed else {
            throw ProviderError("Built-in Codex preset requires the Direct build; in App Store mode use a script or file feed")
        }

        var liveError: String
        let fileCandidate = resolvedAuthURL
            .flatMap { try? Data(contentsOf: $0) }
            .flatMap { try? CodexParser.parseAuth($0) }

        if let auth = Self.selectFreshest([fileCandidate], now: now) {
            var req = URLRequest(url: URL(string: "https://chatgpt.com/backend-api/wham/usage")!)
            req.httpMethod = "GET"
            req.setValue("Bearer \(auth.accessToken)", forHTTPHeaderField: "Authorization")
            if let accountId = auth.accountId {
                req.setValue(accountId, forHTTPHeaderField: "ChatGPT-Account-Id")
            }
            do {
                let (d, code) = try await HTTP.send(req)
                switch code {
                case 200:
                    return try CodexParser.parseWhamUsage(d, meterID: meterID, now: now)
                case 401, 403:
                    liveError = "Codex rejected the token (HTTP \(code)) — run `codex` to refresh login"
                default:
                    liveError = "Codex usage HTTP \(code) \(HTTP.errorSummary(d))"
                }
            } catch {
                liveError = (error as? ProviderError)?.message ?? error.localizedDescription
            }
        } else if fileCandidate == nil {
            if let resolvedAuthURL {
                liveError = "Not logged in to Codex (\(resolvedAuthURL.path) missing)"
            } else {
                liveError = "Not logged in to Codex (no auth file configured)"
            }
        } else {
            let exp = fileCandidate?.expiresAt
            liveError = exp.map { "Codex login expired \(Format.relative($0, now: now)) — run `codex` once to refresh it" }
                ?? "Codex login expired — run `codex` once to refresh it"
        }

        guard let dir = resolvedSessionsDirURL,
              let s = CodexParser.latestSessionSnapshot(sessionsDir: dir, meterID: meterID, fetchedAt: now) else {
            throw ProviderError(liveError)
        }
        if s.resetsAt == nil || s.resetsAt! > now {
            var fallbackSnapshot = s
            fallbackSnapshot.note = liveError + " (showing last session log)"
            return fallbackSnapshot
        }
        throw ProviderError(liveError + ". Last session log (\(Format.clock(s.observedAt, now: now))) is from a window that has already reset.")
    }
}
