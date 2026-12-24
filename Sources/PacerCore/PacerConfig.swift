import CPacerFFI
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
        struct Req: Encodable { let sandboxed: Bool }
        return (try? RustBridge.callJSON(pacer_config_default, req: Req(sandboxed: sandboxed))) ?? PacerConfig(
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
            meters: []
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
        return standardDefaultURL(sandboxed: sandboxed, home: home)
    }

    /// Default config URL ignoring `--config` and `SECRETAGENTPACER_CONFIG` overrides.
    public static func standardDefaultURL(sandboxed: Bool = false,
                                          home: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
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
        struct Req: Encodable {
            let path: String
            let baseDir: String?
            let homeDir: String?
        }
        let req = Req(path: raw, baseDir: baseDir?.path, homeDir: home.path)
        return (try? RustBridge.callJSON(pacer_config_expand_path, req: req)) ?? raw.trimmingCharacters(in: .whitespacesAndNewlines)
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

    public func upsertingMeter(_ meter: MeterConfig) -> PacerConfig {
        var copy = self
        if let idx = copy.meters.firstIndex(where: { $0.id == meter.id }) {
            copy.meters[idx] = meter
        } else {
            copy.meters.append(meter)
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
        struct Req: Encodable { let jsonBase64: String }
        do {
            return try RustBridge.callJSON(pacer_config_parse, req: Req(jsonBase64: data.base64EncodedString()))
        } catch {
            throw RustBridge.mapConfigError(error)
        }
    }

    public func validate(sandboxed: Bool = false) -> [String] {
        struct Req: Encodable {
            let config: PacerConfig
            let sandboxed: Bool
        }
        return (try? RustBridge.callJSON(pacer_config_validate, req: Req(config: self, sandboxed: sandboxed))) ?? []
    }

    public func encodePretty() throws -> Data {
        struct Req: Encodable { let config: PacerConfig }
        do {
            let str: String = try RustBridge.callJSON(pacer_config_encode_pretty, req: Req(config: self))
            return Data(str.utf8)
        } catch {
            throw RustBridge.mapConfigError(error)
        }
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

    /// True for URLs embedding `user:password@host` or secret-looking query parameters.
    public static func urlCarriesCredentials(_ urlString: String) -> Bool {
        struct Req: Encodable { let kind: String; let value: String }
        return (try? RustBridge.callJSON(pacer_config_check_secret, req: Req(kind: "url", value: urlString))) ?? false
    }

    public static func looksLikeInlineSecret(_ value: String) -> Bool {
        struct Req: Encodable { let kind: String; let value: String }
        return (try? RustBridge.callJSON(pacer_config_check_secret, req: Req(kind: "inline", value: value))) ?? false
    }

    // MARK: - JSON Schema Output

    public static func jsonSchema() -> String {
        (try? RustBridge.callVoidJSON(pacer_config_schema)) ?? "{}"
    }
}
