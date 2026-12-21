import Foundation

@MainActor
public final class MeterStore {
    public private(set) var meters: [MeterConfig]
    public private(set) var providers: [MeterID: any UsageProvider]
    public private(set) var states: [MeterID: ProviderState] = [:]
    public let history: UsageHistoryStore
    public let factory: ProviderFactory
    private var inFlight: Set<MeterID> = []
    public var isRefreshing: Bool { !inFlight.isEmpty }

    public static let minFetchGap: TimeInterval = 30

    public init(meters: [MeterConfig],
                providers: [MeterID: any UsageProvider],
                history: UsageHistoryStore = UsageHistoryStore(fileURL: nil),
                factory: ProviderFactory = .default) {
        self.meters = meters
        self.providers = providers
        self.history = history
        self.factory = factory
        hydrateFromHistory()
    }

    public convenience init(config: PacerConfig,
                            configBaseDir: URL? = nil,
                            sandboxed: Bool = false,
                            history: UsageHistoryStore = UsageHistoryStore(fileURL: nil),
                            home: URL = FileManager.default.homeDirectoryForCurrentUser,
                            factory: ProviderFactory = .default) {
        let activeMeters = config.effectiveMeters
        let built = Self.buildProviders(
            for: activeMeters,
            configBaseDir: configBaseDir,
            sandboxed: sandboxed,
            home: home,
            thresholds: config.resolvedThresholds,
            factory: factory
        )
        self.init(meters: activeMeters, providers: built, history: history, factory: factory)
    }

    public static func buildProviders(for meters: [MeterConfig],
                                      configBaseDir: URL? = nil,
                                      sandboxed: Bool = false,
                                      home: URL = FileManager.default.homeDirectoryForCurrentUser,
                                      thresholds: Thresholds = .default,
                                      runner: any ProcessRunning = CoalescingProcessRunner(),
                                      transport: any HTTPTransport = DefaultHTTPTransport(),
                                      factory: ProviderFactory = .default) -> [MeterID: any UsageProvider] {
        let context = ProviderFactoryContext(
            configBaseDir: configBaseDir,
            sandboxed: sandboxed,
            home: home,
            thresholds: thresholds,
            runner: runner,
            transport: transport
        )
        return factory.makeProviders(for: meters, context: context)
    }

    public static func buildProvider(for meter: MeterConfig,
                                     configBaseDir: URL? = nil,
                                     sandboxed: Bool = false,
                                     home: URL = FileManager.default.homeDirectoryForCurrentUser,
                                     thresholds: Thresholds = .default,
                                     runner: any ProcessRunning = CoalescingProcessRunner(),
                                     transport: any HTTPTransport = DefaultHTTPTransport(),
                                     factory: ProviderFactory = .default) -> any UsageProvider {
        let context = ProviderFactoryContext(
            configBaseDir: configBaseDir,
            sandboxed: sandboxed,
            home: home,
            thresholds: thresholds,
            runner: runner,
            transport: transport
        )
        return factory.makeProvider(for: meter, context: context)
    }

    public func apply(config: PacerConfig,
                      configBaseDir: URL? = nil,
                      sandboxed: Bool = false,
                      home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        let activeMeters = config.effectiveMeters
        let activeIDs = Set(activeMeters.map(\.id))
        meters = activeMeters
        providers = Self.buildProviders(
            for: activeMeters,
            configBaseDir: configBaseDir,
            sandboxed: sandboxed,
            home: home,
            thresholds: config.resolvedThresholds,
            factory: factory
        )
        for existingID in Array(states.keys) where !activeIDs.contains(existingID) {
            states.removeValue(forKey: existingID)
        }
        hydrateFromHistory()
    }

    public func samples(for meterID: MeterID) -> [UsageSample] {
        guard let snapshot = states[meterID]?.snapshot else { return [] }
        if snapshot.source == "demo" { return snapshot.historicalSamples }
        return history.samples(for: meterID, matching: snapshot)
    }

    public func allSamples() -> [MeterID: [UsageSample]] {
        var result: [MeterID: [UsageSample]] = [:]
        for (id, state) in states {
            if let snapshot = state.snapshot {
                result[id] = (snapshot.source == "demo")
                    ? snapshot.historicalSamples
                    : history.samples(for: id, matching: snapshot)
            }
        }
        return result
    }

    private func hydrateFromHistory() {
        for meter in meters {
            guard meter.source.type != .demo else { continue }
            guard states[meter.id]?.snapshot == nil else { continue }
            if let cached = history.fallbackSnapshot(for: meter.id) {
                var st = states[meter.id] ?? ProviderState()
                st.snapshot = cached
                states[meter.id] = st
            }
        }
    }

    public func refreshAll(now: Date = Date(), force: Bool = false) async {
        await refresh(meterIDs: nil, now: now, force: force)
    }

    public func refresh(meterIDs: Set<MeterID>? = nil, now: Date = Date(), force: Bool = false) async {
        let due: [any UsageProvider] = meters.compactMap { meter in
            let id = meter.id
            if let meterIDs, !meterIDs.contains(id) { return nil }
            guard let provider = providers[id] else { return nil }
            guard !inFlight.contains(id) else { return nil }
            guard !force, let last = states[id]?.lastAttempt else { return provider }
            let age = now.timeIntervalSince(last)
            return (age < 0 || age >= Self.minFetchGap) ? provider : nil
        }
        guard !due.isEmpty else { return }

        let dueIDs = Set(due.map(\.meterID))
        inFlight.formUnion(dueIDs)
        defer { inFlight.subtract(dueIDs) }

        let results = await withTaskGroup(of: (MeterID, Result<UsageSnapshot, Error>).self) { group in
            for p in due {
                group.addTask {
                    do { return (p.meterID, .success(try await p.fetch(now: now))) }
                    catch { return (p.meterID, .failure(error)) }
                }
            }
            var out: [(MeterID, Result<UsageSnapshot, Error>)] = []
            for await r in group { out.append(r) }
            return out
        }

        let currentActiveIDs = Set(meters.map(\.id))
        for (id, r) in results {
            guard currentActiveIDs.contains(id) else { continue }
            var st = states[id] ?? ProviderState()
            st.lastAttempt = now
            switch r {
            case .success(let s):
                st.snapshot = s
                st.error = nil
                if s.source != "demo" {
                    history.record(s, now: now)
                }
            case .failure(let e):
                st.error = (e as? ProviderError)?.message ?? e.localizedDescription
                if st.snapshot == nil {
                    st.snapshot = history.fallbackSnapshot(for: id)
                }
            }
            states[id] = st
        }
    }
}
