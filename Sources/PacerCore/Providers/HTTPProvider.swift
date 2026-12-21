import Foundation

/// Generic HTTP/HTTPS JSON connector.
/// Supports direct `PacerPayload` responses OR custom API responses via declarative `HTTPExtractConfig` JSONPath mapping.
/// Works in both Direct builds and Mac App Store Sandbox (`com.apple.security.network.client`).
public struct HTTPProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .http
    public let meterID: MeterID

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        let src = meter.source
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
            timeoutSeconds: src.timeoutSeconds ?? 20,
            sourceLabel: src.sourceLabel ?? "http",
            baseDir: context.configBaseDir,
            home: context.home,
            transport: context.transport,
            environment: context.environment,
            keychainReader: context.keychainReader
        )
    }
    public let url: URL
    public let method: String
    public let headers: [String: String]
    public let body: Data?
    public let auth: HTTPAuthConfig?
    public let extract: HTTPExtractConfig?
    public let timeoutSeconds: TimeInterval
    public let sourceLabel: String
    private let baseDir: URL?
    private let home: URL
    private let transport: any HTTPTransport
    private let environment: [String: String]
    private let keychainReader: @Sendable (String) throws -> String

    public init(meterID: MeterID,
                url: URL,
                method: String = "GET",
                headers: [String: String] = [:],
                body: Data? = nil,
                auth: HTTPAuthConfig? = nil,
                extract: HTTPExtractConfig? = nil,
                timeoutSeconds: TimeInterval = 20,
                sourceLabel: String = "http",
                baseDir: URL? = nil,
                home: URL = FileManager.default.homeDirectoryForCurrentUser,
                transport: any HTTPTransport = DefaultHTTPTransport(),
                environment: [String: String] = ProcessInfo.processInfo.environment,
                keychainReader: @escaping @Sendable (String) throws -> String = { try KeychainStore.readSecret(account: $0) }) {
        self.meterID = meterID
        self.url = url
        self.method = method.uppercased()
        self.headers = headers
        self.body = body
        self.auth = auth
        self.extract = extract
        self.timeoutSeconds = timeoutSeconds
        self.sourceLabel = sourceLabel
        self.baseDir = baseDir
        self.home = home
        self.transport = transport
        self.environment = environment
        self.keychainReader = keychainReader
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        var req = URLRequest(url: url, timeoutInterval: timeoutSeconds)
        req.httpMethod = method
        for (k, v) in headers {
            req.setValue(v, forHTTPHeaderField: k)
        }
        if let body {
            req.httpBody = body
            if req.value(forHTTPHeaderField: "Content-Type") == nil {
                req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            }
        }
        if let auth, let token = try resolveAuthToken(auth) {
            req.setValue("\(auth.effectivePrefix)\(token)", forHTTPHeaderField: auth.effectiveHeader)
        }

        let (data, status) = try await transport.send(req)
        guard (200...299).contains(status) else {
            let detail = HTTP.errorSummary(data)
            let suffix = detail.isEmpty ? "" : " (\(detail))"
            throw ProviderError("HTTP \(status) from \(url.host ?? url.absoluteString)\(suffix)")
        }

        if let extract {
            return try Self.parseExtracted(data: data, extract: extract, meterID: meterID, sourceLabel: sourceLabel, now: now)
        }
        return try PacerPayload.parse(data, meterID: meterID, defaultSource: sourceLabel, now: now)
    }

    private func resolveAuthToken(_ auth: HTTPAuthConfig) throws -> String? {
        try auth.resolveToken(
            baseDir: baseDir,
            home: home,
            environment: environment,
            keychainReader: keychainReader
        )
    }

    public static func parseExtracted(data: Data,
                                      extract: HTTPExtractConfig,
                                      meterID: MeterID,
                                      sourceLabel: String,
                                      now: Date) throws -> UsageSnapshot {
        let root = try J.any(data, "HTTP meter \"\(meterID.rawValue)\"")
        let scale = extract.percentScale ?? 1.0

        let usedPercent: Double
        if let path = extract.usedPercent, let v = J.double(JSONPathExtractor.extract(path, from: root)) {
            usedPercent = v * scale
        } else if let path = extract.remainingPercent, let v = J.double(JSONPathExtractor.extract(path, from: root)) {
            usedPercent = 100.0 - (v * scale)
        } else if let usedPath = extract.used, let limitPath = extract.limit,
                  let used = J.double(JSONPathExtractor.extract(usedPath, from: root)),
                  let limit = J.double(JSONPathExtractor.extract(limitPath, from: root)),
                  limit > 0 {
            usedPercent = (used / limit) * 100.0
        } else {
            throw ProviderError("HTTP extract for \"\(meterID.rawValue)\" could not resolve usedPercent, remainingPercent, or used/limit")
        }

        guard usedPercent.isFinite else {
            throw ProviderError("HTTP extract for \"\(meterID.rawValue)\" produced non-finite usedPercent")
        }

        let windowSeconds: TimeInterval?
        if let path = extract.windowSeconds, let v = WindowSecondsLimit.validated(J.double(JSONPathExtractor.extract(path, from: root))) {
            windowSeconds = v
        } else if let fixed = WindowSecondsLimit.validated(extract.fixedWindowSeconds) {
            windowSeconds = fixed
        } else {
            windowSeconds = nil
        }

        let resetsAt = extract.resetsAt.flatMap { DateParsing.epochOrISO(JSONPathExtractor.extract($0, from: root)) }
        let observedAt = extract.observedAt.flatMap { DateParsing.epochOrISO(JSONPathExtractor.extract($0, from: root)) } ?? now
        let detail = extract.detail.flatMap { J.string(JSONPathExtractor.extract($0, from: root)) }
        let note = extract.note.flatMap { J.string(JSONPathExtractor.extract($0, from: root)) }

        var history: [UsageSample] = []
        if let tsPath = extract.historyTimestamps,
           let valPath = extract.historyValues,
           let tsArr = J.array(JSONPathExtractor.extract(tsPath, from: root)),
           let valArr = J.array(JSONPathExtractor.extract(valPath, from: root)) {
            let count = min(tsArr.count, valArr.count)
            let isRemaining = extract.historyValuesAreRemaining ?? false
            history.reserveCapacity(count)
            for i in 0..<count {
                guard let ts = DateParsing.epochOrISO(tsArr[i]),
                      let rawVal = J.double(valArr[i]) else { continue }
                let scaled = rawVal * scale
                let u = isRemaining ? (100.0 - scaled) : scaled
                if u.isFinite {
                    history.append(UsageSample(timestamp: ts, usedPercent: u))
                }
            }
        }

        return UsageSnapshot(
            meterID: meterID,
            usedPercent: usedPercent,
            windowSeconds: windowSeconds,
            resetsAt: resetsAt,
            detail: detail,
            source: sourceLabel,
            note: note,
            observedAt: observedAt,
            fetchedAt: now,
            others: [],
            historicalSamples: history
        )
    }
}
