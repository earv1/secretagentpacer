import Foundation

/// Consumer protocol for meter types that can be constructed from JSON `MeterConfig` by `ProviderFactory`.
public protocol ConfigurableProvider: UsageProvider {
    static var sourceType: MeterSourceType { get }
    static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider
}

/// Placeholder consumer used when a meter's JSON source configuration is invalid or missing a required field.
public struct InvalidMeterProvider: UsageProvider {
    public let meterID: MeterID
    public let message: String

    public init(meterID: MeterID, message: String) {
        self.meterID = meterID
        self.message = message
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        throw ProviderError(message)
    }
}

/// Thread-safe cache of `CoalescingGrafanaClient` instances shared across Grafana meters that point
/// at the same Grafana endpoint, datasource, table, and auth settings within one refresh/build cycle.
final class GrafanaClientPool: @unchecked Sendable {
    struct Key: Hashable {
        var baseURL: String
        var datasourceUid: String
        var datasourceType: String
        var table: String
        var rawSql: String?
        var expr: String?
        var format: GrafanaQueryFormat?
        var auth: HTTPAuthConfig?
        var timeoutSeconds: TimeInterval
    }

    private let lock = NSLock()
    private var clients: [Key: CoalescingGrafanaClient] = [:]

    func client(for key: Key, create: () -> any GrafanaQuerying) -> CoalescingGrafanaClient {
        lock.lock()
        defer { lock.unlock() }
        if let existing = clients[key] {
            return existing
        }
        let coalesced = CoalescingGrafanaClient(underlying: create())
        clients[key] = coalesced
        return coalesced
    }
}

/// Shared dependencies and runtime context passed to each consumer builder in `ProviderFactory`.
public struct ProviderFactoryContext: Sendable {
    public let configBaseDir: URL?
    public let sandboxed: Bool
    public let home: URL
    public let thresholds: Thresholds
    public let runner: any ProcessRunning
    public let transport: any HTTPTransport
    public let environment: [String: String]
    public let keychainReader: @Sendable (String) throws -> String
    let grafanaClients: GrafanaClientPool

    public init(configBaseDir: URL? = nil,
                sandboxed: Bool = false,
                home: URL = FileManager.default.homeDirectoryForCurrentUser,
                thresholds: Thresholds = .default,
                runner: any ProcessRunning = CoalescingProcessRunner(),
                transport: any HTTPTransport = DefaultHTTPTransport(),
                environment: [String: String] = ProcessInfo.processInfo.environment,
                keychainReader: @escaping @Sendable (String) throws -> String = { try KeychainStore.readSecret(account: $0) }) {
        self.configBaseDir = configBaseDir
        self.sandboxed = sandboxed
        self.home = home
        self.thresholds = thresholds
        self.runner = runner
        self.transport = transport
        self.environment = environment
        self.keychainReader = keychainReader
        self.grafanaClients = GrafanaClientPool()
    }

    func coalescedGrafanaClient(baseURL: String,
                                datasourceUid: String,
                                datasourceType: String,
                                table: String,
                                rawSql: String? = nil,
                                expr: String? = nil,
                                format: GrafanaQueryFormat? = nil,
                                auth: HTTPAuthConfig?,
                                timeoutSeconds: TimeInterval) -> CoalescingGrafanaClient {
        let normalizedURL = HTTPGrafanaClient.normalizeBaseURL(baseURL)
        let key = GrafanaClientPool.Key(
            baseURL: normalizedURL,
            datasourceUid: datasourceUid,
            datasourceType: datasourceType,
            table: table,
            rawSql: rawSql,
            expr: expr,
            format: format,
            auth: auth,
            timeoutSeconds: timeoutSeconds
        )
        return grafanaClients.client(for: key) {
            HTTPGrafanaClient(
                baseURL: normalizedURL,
                datasourceUid: datasourceUid,
                datasourceType: datasourceType,
                table: table,
                rawSql: rawSql,
                expr: expr,
                format: format,
                auth: auth,
                timeoutSeconds: timeoutSeconds,
                baseDir: configBaseDir,
                home: home,
                transport: transport,
                environment: environment,
                keychainReader: keychainReader
            )
        }
    }
}

/// Registry-based factory that selects and instantiates the right meter consumer (`UsageProvider`)
/// based on each meter's JSON `source.type`.
public struct ProviderFactory: Sendable {
    public typealias Builder = @Sendable (MeterConfig, ProviderFactoryContext) -> any UsageProvider

    private var builders: [MeterSourceType: Builder]

    public init(builders: [MeterSourceType: Builder] = [:]) {
        self.builders = builders
    }

    /// Standard factory pre-registered with every built-in SecretAgentPacer consumer type.
    public static let `default`: ProviderFactory = {
        var factory = ProviderFactory()
        factory.register(ClaudeProvider.self)
        factory.register(CodexProvider.self)
        factory.register(FileProvider.self)
        factory.register(HTTPProvider.self)
        factory.register(CommandProvider.self)
        factory.register(UserScriptProvider.self)
        factory.register(GrafanaProvider.self)
        factory.register(DemoProvider.self)
        return factory
    }()

    /// Registers a `ConfigurableProvider` consumer class/struct for its `sourceType`.
    public mutating func register<P: ConfigurableProvider>(_ providerType: P.Type) {
        builders[P.sourceType] = { meter, context in
            P.make(for: meter, context: context)
        }
    }

    /// Registers a custom builder closure for a `MeterSourceType`.
    public mutating func register(_ sourceType: MeterSourceType, builder: @escaping Builder) {
        builders[sourceType] = builder
    }

    public func registeredTypes() -> Set<MeterSourceType> {
        Set(builders.keys)
    }

    /// Chooses and instantiates the consumer for a single JSON `MeterConfig`.
    public func makeProvider(for meter: MeterConfig,
                             context: ProviderFactoryContext = ProviderFactoryContext()) -> any UsageProvider {
        guard let builder = builders[meter.source.type] else {
            return InvalidMeterProvider(
                meterID: meter.id,
                message: "No consumer registered for source type \"\(meter.source.type.rawValue)\""
            )
        }
        return builder(meter, context)
    }

    /// Instantiates consumers for all meters using a shared `ProviderFactoryContext` so
    /// coalesced clients (such as Grafana endpoints and command runners) are shared across meters.
    public func makeProviders(for meters: [MeterConfig],
                              context: ProviderFactoryContext = ProviderFactoryContext()) -> [MeterID: any UsageProvider] {
        var result: [MeterID: any UsageProvider] = [:]
        result.reserveCapacity(meters.count)
        for meter in meters {
            result[meter.id] = makeProvider(for: meter, context: context)
        }
        return result
    }
}
