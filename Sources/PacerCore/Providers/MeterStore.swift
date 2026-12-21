import Foundation

/// Placeholder provider used when a meter's source configuration is malformed.
struct InvalidMeterProvider: UsageProvider {
    let meterID: MeterID
    let message: String
    func fetch(now: Date) async throws -> UsageSnapshot {
        throw ProviderError(message)
    }
}

@MainActor
public final class MeterStore {
    public private(set) var meters: [MeterConfig]
    public private(set) var providers: [MeterID: any UsageProvider]
    public private(set) var states: [MeterID: ProviderState] = [:]
    public let history: UsageHistoryStore
    private var inFlight: Set<MeterID> = []
    public var isRefreshing: Bool { !inFlight.isEmpty }

    public static let minFetchGap: TimeInterval = 30

    public init(meters: [MeterConfig],
                providers: [MeterID: any UsageProvider],
                history: UsageHistoryStore = UsageHistoryStore(fileURL: nil)) {
        self.meters = meters
        self.providers = providers
        self.history = history
        hydrateFromHistory()
    }

    public convenience init(config: PacerConfig,
                            configBaseDir: URL? = nil,
                            sandboxed: Bool = false,
                            history: UsageHistoryStore = UsageHistoryStore(fileURL: nil),
                            home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        let activeMeters = config.effectiveMeters
        let built = Self.buildProviders(for: activeMeters, configBaseDir: configBaseDir, sandboxed: sandboxed, home: home)
        self.init(meters: activeMeters, providers: built, history: history)
    }

    public static func buildProviders(for meters: [MeterConfig],
                                      configBaseDir: URL? = nil,
                                      sandboxed: Bool = false,
                                      home: URL = FileManager.default.homeDirectoryForCurrentUser,
                                      runner: any ProcessRunning = CoalescingProcessRunner(),
                                      transport: any HTTPTransport = DefaultHTTPTransport()) -> [MeterID: any UsageProvider] {
        var result: [MeterID: any UsageProvider] = [:]
        for meter in meters {
            result[meter.id] = buildProvider(
                for: meter,
                configBaseDir: configBaseDir,
                sandboxed: sandboxed,
                home: home,
                runner: runner,
                transport: transport
            )
        }
        return result
    }

    public static func buildProvider(for meter: MeterConfig,
                                     configBaseDir: URL? = nil,
                                     sandboxed: Bool = false,
                                     home: URL = FileManager.default.homeDirectoryForCurrentUser,
                                     runner: any ProcessRunning = CoalescingProcessRunner(),
                                     transport: any HTTPTransport = DefaultHTTPTransport()) -> any UsageProvider {
        let src = meter.source
        let timeout = src.timeoutSeconds ?? 20
        switch src.type {
        case .claude:
            return ClaudeProvider(
                meterID: meter.id,
                home: home,
                credentialsPath: src.credentialsPath,
                keychainService: src.keychainService,
                sandboxed: sandboxed
            )
        case .codex:
            return CodexProvider(
                meterID: meter.id,
                home: home,
                authPath: src.authPath,
                sessionsDir: src.sessionsDir,
                sandboxed: sandboxed
            )
        case .file:
            guard let rawPath = src.path?.trimmingCharacters(in: .whitespacesAndNewlines), !rawPath.isEmpty else {
                return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" is missing source.path")
            }
            let expanded = PacerConfig.expandPath(rawPath, relativeTo: configBaseDir, home: home)
            return FileProvider(
                meterID: meter.id,
                fileURL: URL(fileURLWithPath: expanded),
                sourceLabel: src.sourceLabel ?? "file"
            )
        case .http:
            guard let rawURL = src.url?.trimmingCharacters(in: .whitespacesAndNewlines),
                  let url = URL(string: rawURL),
                  let scheme = url.scheme?.lowercased(),
                  (scheme == "https" || scheme == "http"),
                  url.host != nil else {
                return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" has an invalid source.url")
            }
            return HTTPProvider(
                meterID: meter.id,
                url: url,
                method: src.method ?? "GET",
                headers: src.headers ?? [:],
                body: src.body.map { Data($0.utf8) },
                auth: src.auth,
                extract: src.extract,
                timeoutSeconds: timeout,
                sourceLabel: src.sourceLabel ?? "http",
                baseDir: configBaseDir,
                home: home,
                transport: transport
            )
        case .command:
            return CommandProvider(
                meterID: meter.id,
                command: src.command ?? [],
                timeoutSeconds: timeout,
                sourceLabel: src.sourceLabel ?? "command",
                runner: runner,
                baseDir: configBaseDir,
                home: home,
                sandboxed: sandboxed
            )
        case .script:
            return UserScriptProvider(
                meterID: meter.id,
                scriptName: src.script ?? "",
                arguments: src.arguments ?? [],
                timeoutSeconds: timeout,
                sourceLabel: src.sourceLabel ?? "script"
            )
        case .demo:
            return DemoProvider(meterID: meter.id, profile: src.profile ?? "onPace")
        }
    }

    public func apply(config: PacerConfig,
                      configBaseDir: URL? = nil,
                      sandboxed: Bool = false,
                      home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        let activeMeters = config.effectiveMeters
        let activeIDs = Set(activeMeters.map(\.id))
        meters = activeMeters
        providers = Self.buildProviders(for: activeMeters, configBaseDir: configBaseDir, sandboxed: sandboxed, home: home)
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
