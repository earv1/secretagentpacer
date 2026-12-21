import Foundation

public enum ConfigError: Error, Equatable, Sendable, LocalizedError {
    case invalidJSON(String)
    case secretNotAllowed(path: String)
    case unsupportedVersion(Int)
    case validationFailed([String])
    case ioError(String)

    public var errorDescription: String? {
        switch self {
        case .invalidJSON(let detail):
            return "Invalid config JSON: \(detail)"
        case .secretNotAllowed(let path):
            return "Config must not contain raw API keys, tokens, or secrets (found at \(path)). Reference a token file, environment variable, or Keychain item instead."
        case .unsupportedVersion(let v):
            return "Unsupported config version \(v) (expected 1)."
        case .validationFailed(let issues):
            return "Config validation failed: " + issues.joined(separator: "; ")
        case .ioError(let detail):
            return "Config I/O error: \(detail)"
        }
    }
}

public struct ThresholdsConfig: Codable, Equatable, Sendable {
    public var amberProjected: Double?
    public var redProjected: Double?
    public var redUsed: Double?
    public var staleAfterSeconds: TimeInterval?
    public var minElapsedFraction: Double?

    public init(amberProjected: Double? = nil,
                redProjected: Double? = nil,
                redUsed: Double? = nil,
                staleAfterSeconds: TimeInterval? = nil,
                minElapsedFraction: Double? = nil) {
        self.amberProjected = amberProjected
        self.redProjected = redProjected
        self.redUsed = redUsed
        self.staleAfterSeconds = staleAfterSeconds
        self.minElapsedFraction = minElapsedFraction
    }
}

/// Safe indirection for HTTP authentication (never stores raw secrets in config.json).
public struct HTTPAuthConfig: Codable, Equatable, Hashable, Sendable {
    /// Header name to set (default: "Authorization").
    public var header: String?
    /// Prefix prepended to the resolved secret (default: "Bearer "). Use "" for raw header value.
    public var prefix: String?
    /// Path to a local chmod-600 file containing the token (trimmed of whitespace/newlines).
    public var tokenFile: String?
    /// Environment variable name holding the token (Direct build).
    public var env: String?
    /// Account name stored in SecretAgentPacer's own macOS Keychain service (`com.earv1.SecretAgentPacer`).
    public var keychainAccount: String?

    public init(header: String? = nil,
                prefix: String? = nil,
                tokenFile: String? = nil,
                env: String? = nil,
                keychainAccount: String? = nil) {
        self.header = header
        self.prefix = prefix
        self.tokenFile = tokenFile
        self.env = env
        self.keychainAccount = keychainAccount
    }

    public var effectiveHeader: String {
        let trimmed = header?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return trimmed.isEmpty ? "Authorization" : trimmed
    }

    public var effectivePrefix: String {
        prefix ?? "Bearer "
    }
    public func resolveToken(baseDir: URL? = nil,
                             home: URL = FileManager.default.homeDirectoryForCurrentUser,
                             environment: [String: String] = ProcessInfo.processInfo.environment,
                             keychainReader: @Sendable (String) throws -> String = { try KeychainStore.readSecret(account: $0) }) throws -> String? {
        if let tokenFile = tokenFile?.trimmingCharacters(in: .whitespacesAndNewlines), !tokenFile.isEmpty {
            let expanded = PacerConfig.expandPath(tokenFile, relativeTo: baseDir, home: home)
            let token: String
            do {
                token = try String(contentsOfFile: expanded, encoding: .utf8)
                    .trimmingCharacters(in: .whitespacesAndNewlines)
            } catch {
                throw ProviderError("Could not read tokenFile \(expanded): \(error.localizedDescription)")
            }
            guard !token.isEmpty else {
                throw ProviderError("tokenFile \(expanded) is empty")
            }
            return token
        }
        if let keychainAccount = keychainAccount?.trimmingCharacters(in: .whitespacesAndNewlines), !keychainAccount.isEmpty {
            return try keychainReader(keychainAccount)
        }
        if let envName = env?.trimmingCharacters(in: .whitespacesAndNewlines), !envName.isEmpty {
            guard let val = environment[envName]?.trimmingCharacters(in: .whitespacesAndNewlines), !val.isEmpty else {
                throw ProviderError("Environment variable \(envName) is not set")
            }
            return val
        }
        return nil
    }
}

/// Optional declarative JSONPath extraction map when an HTTP endpoint returns custom JSON
/// instead of the native PacerPayload format.
public struct HTTPExtractConfig: Codable, Equatable, Sendable {
    public var usedPercent: String?
    public var remainingPercent: String?
    public var used: String?
    public var limit: String?
    /// Multiplier applied to `usedPercent` / `remainingPercent` (e.g. 100 if API returns 0.0...1.0).
    public var percentScale: Double?
    public var windowSeconds: String?
    /// Fixed fallback window duration in seconds when the endpoint doesn't include one.
    public var fixedWindowSeconds: TimeInterval?
    public var resetsAt: String?
    public var observedAt: String?
    public var detail: String?
    public var note: String?
    /// Optional parallel arrays of timestamps and usage values for time-series APIs (e.g. Grafana/Prometheus).
    public var historyTimestamps: String?
    public var historyValues: String?
    /// Set true if `historyValues` represent remaining percent instead of used percent.
    public var historyValuesAreRemaining: Bool?

    public init(usedPercent: String? = nil,
                remainingPercent: String? = nil,
                used: String? = nil,
                limit: String? = nil,
                percentScale: Double? = nil,
                windowSeconds: String? = nil,
                fixedWindowSeconds: TimeInterval? = nil,
                resetsAt: String? = nil,
                observedAt: String? = nil,
                detail: String? = nil,
                note: String? = nil,
                historyTimestamps: String? = nil,
                historyValues: String? = nil,
                historyValuesAreRemaining: Bool? = nil) {
        self.usedPercent = usedPercent
        self.remainingPercent = remainingPercent
        self.used = used
        self.limit = limit
        self.percentScale = percentScale
        self.windowSeconds = windowSeconds
        self.fixedWindowSeconds = fixedWindowSeconds
        self.resetsAt = resetsAt
        self.observedAt = observedAt
        self.detail = detail
        self.note = note
        self.historyTimestamps = historyTimestamps
        self.historyValues = historyValues
        self.historyValuesAreRemaining = historyValuesAreRemaining
    }
}

/// How to interpret numeric usage values returned by a Grafana query.
public enum GrafanaValueKind: String, Codable, Equatable, Hashable, Sendable, CaseIterable {
    /// 0.0...1.0 remaining quota (usedPercent = (1 - value) * 100)
    case remainingFraction
    /// 0...100 remaining quota percentage (usedPercent = 100 - value)
    case remainingPercent
    /// 0...100 used quota percentage (usedPercent = value)
    case usedPercent
    /// 0.0...1.0 used quota fraction (usedPercent = value * 100)
    case usedFraction
}

/// Grafana `/api/ds/query` response format.
public enum GrafanaQueryFormat: String, Codable, Equatable, Hashable, Sendable, CaseIterable {
    case table
    case timeSeries = "time_series"
}

/// Optional column / frame mapping for custom Grafana SQL or time-series queries.
public struct GrafanaFieldMapping: Codable, Equatable, Hashable, Sendable {
    /// Column/field name for sample timestamps (ISO-8601, Unix epoch seconds, or epoch ms).
    public var timestampColumn: String?
    /// Column/field name for usage values.
    public var valueColumn: String?
    /// How to interpret values in `valueColumn` (default: `usedPercent` for custom queries, `remainingFraction` in legacy mode).
    public var valueKind: GrafanaValueKind?
    /// Optional column/label name for reset timestamps (ISO-8601, Unix epoch seconds, or epoch ms).
    public var resetTimeColumn: String?
    /// Optional column/label name for series/bucket display label & grouping (enables `detail` + `others`).
    public var labelColumn: String?
    /// Optional column name for human-readable group prefix.
    public var groupColumn: String?
    /// Optional column/label name for window duration/kind (e.g. `"weekly"`, `"5h"`, `"7d"`, `"604800s"`).
    public var windowKindColumn: String?
    /// Optional column (SQL table) or metric label (time-series) used to filter rows/series.
    public var filterColumn: String?
    /// Exact value to match in `filterColumn`.
    public var filterValue: String?
    /// Prefix to match in `filterColumn`.
    public var filterPrefix: String?
    /// Optional metric label key/value pairs to match on Prometheus / time-series frames.
    public var metricLabels: [String: String]?
    /// Static fallback window duration in seconds (e.g. `604800` for 7d) when the query does not return a window column.
    public var fixedWindowSeconds: TimeInterval?

    public init(timestampColumn: String? = nil,
                valueColumn: String? = nil,
                valueKind: GrafanaValueKind? = nil,
                resetTimeColumn: String? = nil,
                labelColumn: String? = nil,
                groupColumn: String? = nil,
                windowKindColumn: String? = nil,
                filterColumn: String? = nil,
                filterValue: String? = nil,
                filterPrefix: String? = nil,
                metricLabels: [String: String]? = nil,
                fixedWindowSeconds: TimeInterval? = nil) {
        self.timestampColumn = timestampColumn
        self.valueColumn = valueColumn
        self.valueKind = valueKind
        self.resetTimeColumn = resetTimeColumn
        self.labelColumn = labelColumn
        self.groupColumn = groupColumn
        self.windowKindColumn = windowKindColumn
        self.filterColumn = filterColumn
        self.filterValue = filterValue
        self.filterPrefix = filterPrefix
        self.metricLabels = metricLabels
        self.fixedWindowSeconds = fixedWindowSeconds
    }
}

public enum MeterSourceType: String, Codable, Equatable, Sendable, CaseIterable {
    case claude
    case codex
    case file
    case http
    case command
    case script
    case grafana
    case demo
}

public struct MeterSourceConfig: Codable, Equatable, Sendable {
    public var type: MeterSourceType

    // Built-in Claude preset options (Direct build)
    public var credentialsPath: String?
    public var keychainService: String?

    // Built-in Codex preset options (Direct build)
    public var authPath: String?
    public var sessionsDir: String?

    // File source options
    public var path: String?

    // HTTP source options
    public var url: String?
    public var method: String?
    public var headers: [String: String]?
    public var body: String?
    public var auth: HTTPAuthConfig?
    public var extract: HTTPExtractConfig?

    // Command source options (Direct build)
    public var command: [String]?

    // User script options (App Store Sandbox + Direct via NSUserUnixTask)
    public var script: String?
    public var arguments: [String]?

    // Grafana datasource options (Works in Direct + App Store Sandbox)
    public var datasourceUid: String?
    public var datasourceType: String?
    public var table: String?
    public var bucketPrefix: String?
    public var bucketId: String?
    public var rawSql: String?
    public var expr: String?
    public var format: GrafanaQueryFormat?
    public var grafanaFields: GrafanaFieldMapping?
    public var lookbackDays: Int?
    public var staleNoteMinutes: Double?

    // Demo source options
    public var profile: String?

    // Shared options
    public var timeoutSeconds: TimeInterval?
    public var sourceLabel: String?

    public init(type: MeterSourceType,
                credentialsPath: String? = nil,
                keychainService: String? = nil,
                authPath: String? = nil,
                sessionsDir: String? = nil,
                path: String? = nil,
                url: String? = nil,
                method: String? = nil,
                headers: [String: String]? = nil,
                body: String? = nil,
                auth: HTTPAuthConfig? = nil,
                extract: HTTPExtractConfig? = nil,
                command: [String]? = nil,
                script: String? = nil,
                arguments: [String]? = nil,
                datasourceUid: String? = nil,
                datasourceType: String? = nil,
                table: String? = nil,
                bucketPrefix: String? = nil,
                bucketId: String? = nil,
                rawSql: String? = nil,
                expr: String? = nil,
                format: GrafanaQueryFormat? = nil,
                grafanaFields: GrafanaFieldMapping? = nil,
                lookbackDays: Int? = nil,
                staleNoteMinutes: Double? = nil,
                profile: String? = nil,
                timeoutSeconds: TimeInterval? = nil,
                sourceLabel: String? = nil) {
        self.type = type
        self.credentialsPath = credentialsPath
        self.keychainService = keychainService
        self.authPath = authPath
        self.sessionsDir = sessionsDir
        self.path = path
        self.url = url
        self.method = method
        self.headers = headers
        self.body = body
        self.auth = auth
        self.extract = extract
        self.command = command
        self.script = script
        self.arguments = arguments
        self.datasourceUid = datasourceUid
        self.datasourceType = datasourceType
        self.table = table
        self.bucketPrefix = bucketPrefix
        self.bucketId = bucketId
        self.rawSql = rawSql
        self.expr = expr
        self.format = format
        self.grafanaFields = grafanaFields
        self.lookbackDays = lookbackDays
        self.staleNoteMinutes = staleNoteMinutes
        self.profile = profile
        self.timeoutSeconds = timeoutSeconds
        self.sourceLabel = sourceLabel
    }
}

public struct MeterConfig: Codable, Equatable, Sendable {
    public var id: MeterID
    public var name: String
    public var enabled: Bool?
    public var source: MeterSourceConfig

    public var isEnabled: Bool { enabled ?? true }

    public init(id: MeterID, name: String, enabled: Bool? = true, source: MeterSourceConfig) {
        self.id = id
        self.name = name
        self.enabled = enabled
        self.source = source
    }
}

public struct PacerConfig: Codable, Equatable, Sendable {
    public static let currentVersion = 1
    public static let configEnvVar = "SECRETAGENTPACER_CONFIG"

    public var version: Int?
    public var enabled: Bool?
    public var demoMode: Bool?
    public var refreshIntervalSeconds: TimeInterval?
    public var thresholds: ThresholdsConfig?
    public var meters: [MeterConfig]

    public var isEnabled: Bool { enabled ?? true }
    public var isDemoMode: Bool { demoMode ?? false }

    public init(version: Int? = PacerConfig.currentVersion,
                enabled: Bool? = true,
                demoMode: Bool? = false,
                refreshIntervalSeconds: TimeInterval? = nil,
                thresholds: ThresholdsConfig? = nil,
                meters: [MeterConfig] = []) {
        self.version = version
        self.enabled = enabled
        self.demoMode = demoMode
        self.refreshIntervalSeconds = refreshIntervalSeconds
        self.thresholds = thresholds
        self.meters = meters
    }

    public var resolvedThresholds: Thresholds {
        var t = Thresholds.default
        if let v = thresholds?.amberProjected, v > 0 { t.amberProjected = v }
        if let v = thresholds?.redProjected, v > 0 { t.redProjected = v }
        if let v = thresholds?.redUsed, v > 0 { t.redUsed = v }
        if let v = thresholds?.staleAfterSeconds, v > 0 { t.staleAfter = v }
        if let v = thresholds?.minElapsedFraction, v > 0, v <= 1 { t.minElapsedFraction = v }
        if let v = refreshIntervalSeconds, v >= 15 { t.refreshInterval = v }
        return t
    }

    /// Active meters to display and poll. When `demoMode` is true, returns the built-in demo meters.
    public var effectiveMeters: [MeterConfig] {
        guard isEnabled else { return [] }
        if isDemoMode {
            return Self.demoMeters
        }
        return meters.filter(\.isEnabled)
    }

    /// All configured meters (or demo meters when in demo mode).
    public var displayedAllMeters: [MeterConfig] {
        isDemoMode ? Self.demoMeters : meters
    }

    public static let demoMeters: [MeterConfig] = [
        MeterConfig(
            id: "demo-weekly",
            name: "Claude Weekly (Demo)",
            enabled: true,
            source: MeterSourceConfig(type: .demo, profile: "onPace")
        ),
        MeterConfig(
            id: "demo-sprint",
            name: "Codex Sprint (Demo)",
            enabled: true,
            source: MeterSourceConfig(type: .demo, profile: "ahead")
        ),
        MeterConfig(
            id: "demo-budget",
            name: "API Budget (Demo)",
            enabled: true,
            source: MeterSourceConfig(type: .demo, profile: "heavy")
        ),
    ]

    public static func defaultConfig(sandboxed: Bool) -> PacerConfig {
        if sandboxed {
            return PacerConfig(
                version: currentVersion,
                enabled: true,
                demoMode: true,
                refreshIntervalSeconds: Thresholds.default.refreshInterval,
                thresholds: ThresholdsConfig(
                    amberProjected: Thresholds.default.amberProjected,
                    redProjected: Thresholds.default.redProjected,
                    redUsed: Thresholds.default.redUsed,
                    staleAfterSeconds: Thresholds.default.staleAfter,
                    minElapsedFraction: Thresholds.default.minElapsedFraction
                ),
                meters: []
            )
        }
        return PacerConfig(
            version: currentVersion,
            enabled: true,
            demoMode: false,
            refreshIntervalSeconds: Thresholds.default.refreshInterval,
            thresholds: ThresholdsConfig(
                amberProjected: Thresholds.default.amberProjected,
                redProjected: Thresholds.default.redProjected,
                redUsed: Thresholds.default.redUsed,
                staleAfterSeconds: Thresholds.default.staleAfter,
                minElapsedFraction: Thresholds.default.minElapsedFraction
            ),
            meters: [
                MeterConfig(id: .claude, name: "Claude", enabled: true, source: MeterSourceConfig(type: .claude)),
                MeterConfig(id: .codex, name: "ChatGPT (Codex)", enabled: true, source: MeterSourceConfig(type: .codex)),
            ]
        )
    }

    public static func cliConfigURL(arguments: [String],
                                    sandboxed: Bool = false,
                                    environment: [String: String] = ProcessInfo.processInfo.environment,
                                    home: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
        if let idx = arguments.firstIndex(of: "--config"), idx + 1 < arguments.count {
            let raw = arguments[idx + 1]
            return URL(fileURLWithPath: expandPath(raw, home: home))
        }
        return defaultURL(sandboxed: sandboxed, environment: environment, home: home)
    }

    public static func defaultURL(sandboxed: Bool = false,
                                  environment: [String: String] = ProcessInfo.processInfo.environment,
                                  home: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
        if let override = environment[configEnvVar]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !override.isEmpty {
            return URL(fileURLWithPath: expandPath(override, home: home))
        }
        if sandboxed {
            let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
                ?? home.appendingPathComponent("Library/Application Support", isDirectory: true)
            return appSupport
                .appendingPathComponent("SecretAgentPacer", isDirectory: true)
                .appendingPathComponent("config.json")
        }
        return home
            .appendingPathComponent(".config/secretagentpacer", isDirectory: true)
            .appendingPathComponent("config.json")
    }

    public static func expandPath(_ raw: String,
                                  relativeTo baseDir: URL? = nil,
                                  home: URL = FileManager.default.homeDirectoryForCurrentUser) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed == "~" { return home.path }
        if trimmed.hasPrefix("~/") {
            return home.appendingPathComponent(String(trimmed.dropFirst(2))).path
        }
        if !trimmed.hasPrefix("/"), let baseDir {
            return baseDir.appendingPathComponent(trimmed).standardizedFileURL.path
        }
        return trimmed
    }

    public func withWidgetEnabled(_ flag: Bool) -> PacerConfig {
        var copy = self
        copy.enabled = flag
        return copy
    }

    public func withDemoMode(_ flag: Bool) -> PacerConfig {
        var copy = self
        copy.demoMode = flag
        return copy
    }

    public func withMeterEnabled(_ flag: Bool, id: MeterID) -> PacerConfig {
        var copy = self
        if let idx = copy.meters.firstIndex(where: { $0.id == id }) {
            copy.meters[idx].enabled = flag
        }
        return copy
    }

    public static func load(from url: URL, sandboxed: Bool = false) throws -> PacerConfig {
        guard FileManager.default.fileExists(atPath: url.path) else {
            return defaultConfig(sandboxed: sandboxed)
        }
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch {
            throw ConfigError.ioError(error.localizedDescription)
        }
        return try parse(data: data)
    }

    public static func parse(data: Data) throws -> PacerConfig {
        let rawObj: Any
        do {
            rawObj = try JSONSerialization.jsonObject(with: data)
        } catch {
            throw ConfigError.invalidJSON(error.localizedDescription)
        }
        guard let root = rawObj as? [String: Any] else {
            throw ConfigError.invalidJSON("Root value must be a JSON object")
        }

        // Strict zero-inline-secrets scan BEFORE decoding.
        try rejectSecrets(in: root, path: "$")

        let config: PacerConfig
        do {
            config = try JSONDecoder().decode(PacerConfig.self, from: data)
        } catch {
            throw ConfigError.invalidJSON(error.localizedDescription)
        }

        if let v = config.version, v != currentVersion {
            throw ConfigError.unsupportedVersion(v)
        }
        return config
    }

    public func validate(sandboxed: Bool = false) -> [String] {
        var issues: [String] = []
        if let v = version, v != Self.currentVersion {
            issues.append("Unsupported version \(v) (expected \(Self.currentVersion))")
        }
        if let r = refreshIntervalSeconds, r < 15 {
            issues.append("refreshIntervalSeconds must be >= 15")
        }
        var seenIDs: Set<String> = []
        for (idx, meter) in meters.enumerated() {
            let rawID = meter.id.rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
            if rawID.isEmpty {
                issues.append("meters[\(idx)].id must not be empty")
            } else if !seenIDs.insert(rawID).inserted {
                issues.append("Duplicate meter id \"\(rawID)\"")
            }
            if meter.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                issues.append("meters[\(idx)].name must not be empty")
            }

            let src = meter.source
            switch src.type {
            case .claude, .codex:
                if sandboxed {
                    issues.append("Meter \"\(rawID)\" uses preset \"\(src.type.rawValue)\" which requires the Direct build; in the Mac App Store sandbox use \"http\", \"file\", or \"script\"")
                }
            case .command:
                if sandboxed {
                    issues.append("Meter \"\(rawID)\" uses \"command\" which requires the Direct build; in the Mac App Store sandbox use \"script\" (Application Scripts) instead")
                } else if (src.command ?? []).isEmpty {
                    issues.append("Meter \"\(rawID)\" source.command must be a non-empty array")
                }
            case .file:
                let p = src.path?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if p.isEmpty {
                    issues.append("Meter \"\(rawID)\" source.path must not be empty")
                }
            case .http:
                let u = src.url?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                guard let parsed = URL(string: u), let scheme = parsed.scheme?.lowercased(),
                      (scheme == "https" || scheme == "http"), parsed.host != nil else {
                    issues.append("Meter \"\(rawID)\" source.url must be a valid http(s) URL")
                    break
                }
                if let m = src.method?.uppercased(), !["GET", "POST"].contains(m) {
                    issues.append("Meter \"\(rawID)\" source.method must be GET or POST")
                }
            case .script:
                let s = src.script?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if s.isEmpty || s.contains("/") || s.contains("..") {
                    issues.append("Meter \"\(rawID)\" source.script must be a filename inside Application Scripts (no path separators)")
                }
            case .grafana:
                let u = src.url?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                guard let parsed = URL(string: u), let scheme = parsed.scheme?.lowercased(),
                      (scheme == "https" || scheme == "http"), parsed.host != nil else {
                    issues.append("Meter \"\(rawID)\" source.url must be a valid http(s) URL")
                    break
                }
                let uid = src.datasourceUid?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if uid.isEmpty {
                    issues.append("Meter \"\(rawID)\" source.datasourceUid must not be empty")
                }
                let rawSql = src.rawSql?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                let expr = src.expr?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if !rawSql.isEmpty && !expr.isEmpty {
                    issues.append("Meter \"\(rawID)\" cannot set both source.rawSql and source.expr")
                }
                let isCustomQuery = !rawSql.isEmpty || !expr.isEmpty
                if !isCustomQuery {
                    let prefix = src.bucketPrefix?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    let exactID = src.bucketId?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    if prefix.isEmpty && exactID.isEmpty {
                        issues.append("Meter \"\(rawID)\" must set source.rawSql, source.expr, source.bucketPrefix, or source.bucketId")
                    }
                    if let rawTable = src.table?.trimmingCharacters(in: .whitespacesAndNewlines), !rawTable.isEmpty,
                       !GrafanaProvider.isSafeSQLIdentifier(rawTable) {
                        issues.append("Meter \"\(rawID)\" source.table must be a valid SQL identifier (letters, digits, underscores, dots)")
                    }
                }
                if let fixedWindow = src.grafanaFields?.fixedWindowSeconds, fixedWindow <= 0 {
                    issues.append("Meter \"\(rawID)\" source.grafanaFields.fixedWindowSeconds must be > 0")
                }
                if let days = src.lookbackDays, (days < 1 || days > 30) {
                    issues.append("Meter \"\(rawID)\" source.lookbackDays must be between 1 and 30")
                }
                if let staleMins = src.staleNoteMinutes, staleMins < 0 {
                    issues.append("Meter \"\(rawID)\" source.staleNoteMinutes must be >= 0")
                }
            case .demo:
                break
            }
        }
        return issues
    }

    public func encodePretty() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        var data = try encoder.encode(self)
        if data.last != UInt8(ascii: "\n") {
            data.append(UInt8(ascii: "\n"))
        }
        return data
    }

    public func save(to url: URL) throws {
        let data = try encodePretty()
        // Double-check our own serialization passes the secret guard.
        _ = try Self.parse(data: data)
        do {
            try FileManager.default.createDirectory(
                at: url.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            try data.write(to: url, options: .atomic)
        } catch {
            throw ConfigError.ioError(error.localizedDescription)
        }
    }

    // MARK: - Strict Secret Rejection

    private static let allowedIndirectKeyNames: Set<String> = [
        "tokenfile", "keychainservice", "keychainaccount",
        "authpath", "credentialspath", "sessionsdir",
        "header", "prefix", "env",
    ]

    private static let forbiddenKeyNames: Set<String> = [
        "apikey", "api_key", "token", "accesstoken", "access_token",
        "refreshtoken", "refresh_token", "secret", "clientsecret", "client_secret",
        "password", "passwd", "bearer", "authorization", "cookie",
        "privatekey", "private_key", "sessionkey", "session_key",
    ]

    private static func rejectSecrets(in value: Any, path: String) throws {
        if let dict = value as? [String: Any] {
            for (rawKey, child) in dict {
                let norm = rawKey.lowercased().replacingOccurrences(of: "-", with: "")
                let childPath = "\(path).\(rawKey)"
                if !allowedIndirectKeyNames.contains(norm) {
                    if forbiddenKeyNames.contains(norm) ||
                        norm.hasSuffix("apikey") ||
                        norm.hasSuffix("secret") ||
                        norm.hasSuffix("password") ||
                        norm.hasSuffix("token") {
                        // Allow "auth" object itself (which holds tokenFile/env/keychainAccount).
                        throw ConfigError.secretNotAllowed(path: childPath)
                    }
                }
                if norm == "headers", let headers = child as? [String: Any] {
                    try rejectSecretHeaders(headers, path: childPath)
                }
                if norm.hasSuffix("url"), let urlString = child as? String, urlCarriesCredentials(urlString) {
                    throw ConfigError.secretNotAllowed(path: childPath)
                }
                try rejectSecrets(in: child, path: childPath)
            }
        } else if let arr = value as? [Any] {
            for (idx, child) in arr.enumerated() {
                try rejectSecrets(in: child, path: "\(path)[\(idx)]")
            }
        } else if let str = value as? String {
            if looksLikeInlineSecret(str) {
                throw ConfigError.secretNotAllowed(path: path)
            }
        }
    }

    private static let secretHeaderNameFragments = ["key", "auth", "token", "secret"]

    /// Custom headers carrying auth must come from `auth: { tokenFile / env / keychainAccount }`.
    private static func rejectSecretHeaders(_ headers: [String: Any], path: String) throws {
        for (name, value) in headers {
            let lower = name.lowercased()
            guard secretHeaderNameFragments.contains(where: { lower.contains($0) }) else { continue }
            if let str = value as? String, str.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { continue }
            throw ConfigError.secretNotAllowed(path: "\(path).\(name)")
        }
    }

    private static let secretQueryParameterNames: Set<String> = [
        "api_key", "apikey", "token", "access_token", "secret", "auth", "key", "password", "client_secret",
    ]

    /// True for URLs embedding `user:password@host` or secret-looking query parameters.
    public static func urlCarriesCredentials(_ urlString: String) -> Bool {
        guard let comps = URLComponents(string: urlString.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            return false
        }
        if comps.user != nil || comps.password != nil { return true }
        for item in comps.queryItems ?? [] where secretQueryParameterNames.contains(item.name.lowercased()) {
            return true
        }
        return false
    }

    public static func looksLikeInlineSecret(_ value: String) -> Bool {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.count >= 8 else { return false }

        let prefixes = [
            "sk-", "sk_live_", "sk_test_", "pk_live_", "ghp_", "gho_", "ghu_", "ghs_",
            "glsa_", "xoxb-", "xoxp-", "AIza", "AKIA",
        ]
        for p in prefixes where trimmed.hasPrefix(p) {
            return true
        }
        // "Bearer "/"Basic " are common English words ("Basic plan"): only treat them as secrets
        // when followed by a single token-like payload (no spaces; >= 12 chars for Bearer, >= 16 for Basic).
        for (p, minPayload) in [("Bearer ", 12), ("Basic ", 16)] where trimmed.hasPrefix(p) {
            let payload = trimmed.dropFirst(p.count)
            if payload.count >= minPayload, !payload.contains(where: { $0.isWhitespace }) {
                return true
            }
        }
        // Detect JWTs (three base64url segments starting with eyJ)
        if trimmed.hasPrefix("eyJ") {
            let parts = trimmed.split(separator: ".")
            if parts.count == 3, parts[0].count >= 10, parts[1].count >= 10 {
                return true
            }
        }
        return false
    }

    // MARK: - JSON Schema Output

    public static func jsonSchema() -> String {
        """
        {
          "$schema": "https://json-schema.org/draft/2020-12/schema",
          "$id": "https://github.com/earv1/secretagentpacer/schemas/config.v1.json",
          "title": "SecretAgentPacer Config",
          "description": "Configuration for SecretAgentPacer menu bar burn-down graphs. Raw secrets/tokens are strictly rejected; use tokenFile, env, or keychainAccount.",
          "type": "object",
          "properties": {
            "version": { "type": "integer", "const": 1 },
            "enabled": { "type": "boolean", "default": true },
            "demoMode": { "type": "boolean", "default": false },
            "refreshIntervalSeconds": { "type": "number", "minimum": 15, "default": 300 },
            "thresholds": {
              "type": "object",
              "properties": {
                "amberProjected": { "type": "number", "default": 60 },
                "redProjected": { "type": "number", "default": 100 },
                "redUsed": { "type": "number", "default": 90 },
                "staleAfterSeconds": { "type": "number", "default": 1800 },
                "minElapsedFraction": { "type": "number", "minimum": 0.001, "maximum": 1, "default": 0.05 }
              }
            },
            "meters": {
              "type": "array",
              "items": {
                "type": "object",
                "required": ["id", "name", "source"],
                "properties": {
                  "id": { "type": "string", "minLength": 1 },
                  "name": { "type": "string", "minLength": 1 },
                  "enabled": { "type": "boolean", "default": true },
                  "source": {
                    "type": "object",
                    "required": ["type"],
                    "properties": {
                      "type": { "enum": ["claude", "codex", "file", "http", "command", "script", "grafana", "demo"] },
                      "credentialsPath": { "type": "string" },
                      "keychainService": { "type": "string" },
                      "authPath": { "type": "string" },
                      "sessionsDir": { "type": "string" },
                      "path": { "type": "string", "description": "JSON file path emitting a PacerPayload" },
                      "url": { "type": "string", "format": "uri" },
                      "method": { "enum": ["GET", "POST"], "default": "GET" },
                      "headers": { "type": "object", "additionalProperties": { "type": "string" } },
                      "body": { "type": "string" },
                      "auth": {
                        "type": "object",
                        "properties": {
                          "header": { "type": "string", "default": "Authorization" },
                          "prefix": { "type": "string", "default": "Bearer " },
                          "tokenFile": { "type": "string", "description": "Path to chmod 600 file holding the token" },
                          "env": { "type": "string", "description": "Environment variable name (Direct build)" },
                          "keychainAccount": { "type": "string", "description": "Account in SecretAgentPacer Keychain service" }
                        }
                      },
                      "extract": {
                        "type": "object",
                        "description": "JSONPath dot/bracket paths when HTTP response is not already a PacerPayload",
                        "properties": {
                          "usedPercent": { "type": "string" },
                          "remainingPercent": { "type": "string" },
                          "used": { "type": "string" },
                          "limit": { "type": "string" },
                          "percentScale": { "type": "number", "default": 1 },
                          "windowSeconds": { "type": "string" },
                          "fixedWindowSeconds": { "type": "number" },
                          "resetsAt": { "type": "string" },
                          "observedAt": { "type": "string" },
                          "detail": { "type": "string" },
                          "note": { "type": "string" },
                          "historyTimestamps": { "type": "string" },
                          "historyValues": { "type": "string" },
                          "historyValuesAreRemaining": { "type": "boolean" }
                        }
                      },
                      "command": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                      "script": { "type": "string", "description": "Filename inside ~/Library/Application Scripts/com.earv1.SecretAgentPacer/" },
                      "arguments": { "type": "array", "items": { "type": "string" } },
                      "datasourceUid": { "type": "string", "description": "Grafana datasource UID for type=grafana" },
                      "datasourceType": { "type": "string", "description": "Grafana datasource type (e.g. 'postgres', 'prometheus', 'influxdb', 'grafana-postgresql-datasource')" },
                      "rawSql": { "type": "string", "description": "Custom SQL query template for SQL datasources (supports ${from}, ${to}, ${fromEpoch}, ${toEpoch}, ${lookbackDays}, and Grafana $__timeFilter macros)" },
                      "expr": { "type": "string", "description": "PromQL, Flux, or generic query expression for time-series datasources" },
                      "format": { "enum": ["table", "time_series"], "description": "Grafana query response format (defaults to 'table' for SQL and 'time_series' for expr)" },
                      "grafanaFields": {
                        "type": "object",
                        "description": "Column and frame field mapping for custom Grafana queries",
                        "properties": {
                          "timestampColumn": { "type": "string" },
                          "valueColumn": { "type": "string" },
                          "valueKind": { "enum": ["remainingFraction", "remainingPercent", "usedPercent", "usedFraction"] },
                          "resetTimeColumn": { "type": "string" },
                          "labelColumn": { "type": "string" },
                          "groupColumn": { "type": "string" },
                          "windowKindColumn": { "type": "string" },
                          "filterColumn": { "type": "string" },
                          "filterValue": { "type": "string" },
                          "filterPrefix": { "type": "string" },
                          "metricLabels": { "type": "object", "additionalProperties": { "type": "string" } },
                          "fixedWindowSeconds": { "type": "number", "exclusiveMinimum": 0 }
                        }
                      },
                      "table": { "type": "string", "description": "SQL table name for default table query mode" },
                      "bucketPrefix": { "type": "string", "description": "Filter rows/series by bucket/label prefix" },
                      "bucketId": { "type": "string", "description": "Exact bucket/label ID to match" },
                      "lookbackDays": { "type": "integer", "minimum": 1, "maximum": 30, "default": 8 },
                      "staleNoteMinutes": { "type": "number", "minimum": 0, "default": 45 },
                      "profile": { "enum": ["onPace", "ahead", "heavy"] },
                      "timeoutSeconds": { "type": "number", "default": 20 },
                      "sourceLabel": { "type": "string" }
                    }
                  }
                }
              }
            }
          },
          "$defs": {
            "PacerPayload": {
              "title": "Universal PacerPayload JSON",
              "description": "JSON printed by command/script or stored in file/http response",
              "type": "object",
              "properties": {
                "usedPercent": { "type": "number", "description": "0..100 (or provide remainingPercent, or used + limit)" },
                "remainingPercent": { "type": "number" },
                "used": { "type": "number" },
                "limit": { "type": "number" },
                "windowSeconds": { "type": "number", "description": "e.g. 604800 for 7d, 18000 for 5h" },
                "resetsAt": { "type": ["string", "number"], "description": "ISO-8601 timestamp or Unix epoch seconds/ms" },
                "observedAt": { "type": ["string", "number"] },
                "detail": { "type": "string" },
                "source": { "type": "string" },
                "note": { "type": "string" },
                "others": {
                  "type": "array",
                  "items": {
                    "type": "object",
                    "required": ["label"],
                    "properties": {
                      "label": { "type": "string" },
                      "usedPercent": { "type": "number" },
                      "remainingPercent": { "type": "number" },
                      "resetsAt": { "type": ["string", "number"] }
                    }
                  }
                },
                "history": {
                  "type": "array",
                  "items": {
                    "type": "object",
                    "required": ["timestamp"],
                    "properties": {
                      "timestamp": { "type": ["string", "number"] },
                      "usedPercent": { "type": "number" },
                      "remainingPercent": { "type": "number" }
                    }
                  }
                }
              }
            }
          }
        }
        """
    }
}
