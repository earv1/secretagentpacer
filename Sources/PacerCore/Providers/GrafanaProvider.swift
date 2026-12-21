import Foundation

/// Executes a Grafana datasource query for recent quota snapshot rows.
/// Injected into `GrafanaProvider` so tests never hit the network.
public protocol GrafanaQuerying: Sendable {
    func queryQuotaSnapshots(lookbackDays: Int) async throws -> Data
}

/// Queries Grafana's `/api/ds/query` endpoint against a PostgreSQL / TimescaleDB datasource.
/// Works in both Direct builds and Mac App Store Sandbox (`com.apple.security.network.client`).
public struct HTTPGrafanaClient: GrafanaQuerying {
    public static let defaultDatasourceType = "grafana-postgresql-datasource"
    public static let defaultTable = "quota_snapshots"

    public let baseURL: String
    public let datasourceUid: String
    public let datasourceType: String
    public let table: String
    public let auth: HTTPAuthConfig?
    public let timeoutSeconds: TimeInterval
    private let baseDir: URL?
    private let home: URL
    private let transport: any HTTPTransport
    private let environment: [String: String]
    private let keychainReader: @Sendable (String) throws -> String

    public static func normalizeBaseURL(_ raw: String) -> String {
        var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        while trimmed.hasSuffix("/") { trimmed.removeLast() }
        return trimmed
    }

    public init(baseURL: String,
                datasourceUid: String,
                datasourceType: String = HTTPGrafanaClient.defaultDatasourceType,
                table: String = HTTPGrafanaClient.defaultTable,
                auth: HTTPAuthConfig? = nil,
                timeoutSeconds: TimeInterval = 20,
                baseDir: URL? = nil,
                home: URL = FileManager.default.homeDirectoryForCurrentUser,
                transport: any HTTPTransport = DefaultHTTPTransport(),
                environment: [String: String] = ProcessInfo.processInfo.environment,
                keychainReader: @escaping @Sendable (String) throws -> String = { try KeychainStore.readSecret(account: $0) }) {
        self.baseURL = Self.normalizeBaseURL(baseURL)
        self.datasourceUid = datasourceUid
        self.datasourceType = datasourceType.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? Self.defaultDatasourceType
            : datasourceType.trimmingCharacters(in: .whitespacesAndNewlines)
        self.table = table.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? Self.defaultTable
            : table.trimmingCharacters(in: .whitespacesAndNewlines)
        self.auth = auth
        self.timeoutSeconds = timeoutSeconds
        self.baseDir = baseDir
        self.home = home
        self.transport = transport
        self.environment = environment
        self.keychainReader = keychainReader
    }

    public func queryQuotaSnapshots(lookbackDays: Int) async throws -> Data {
        let days = max(1, min(30, lookbackDays))
        guard GrafanaProvider.isSafeSQLIdentifier(table) else {
            throw ProviderError("Invalid Grafana SQL table identifier: \(table)")
        }
        guard let url = URL(string: "\(baseURL)/api/ds/query") else {
            throw ProviderError("Invalid Grafana URL: \(baseURL)")
        }

        var req = URLRequest(url: url, timeoutInterval: timeoutSeconds)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")

        if let auth, let token = try auth.resolveToken(
            baseDir: baseDir,
            home: home,
            environment: environment,
            keychainReader: keychainReader
        ) {
            req.setValue("\(auth.effectivePrefix)\(token)", forHTTPHeaderField: auth.effectiveHeader)
        }

        let sql = """
        SELECT EXTRACT(EPOCH FROM ts)::double precision AS ts_epoch, \
        bucket_id, group_name, window_kind, remaining_fraction, \
        EXTRACT(EPOCH FROM reset_time)::double precision AS reset_epoch \
        FROM \(table) \
        WHERE ts >= NOW() - INTERVAL '\(days) days' \
        ORDER BY ts ASC
        """
        let body: [String: Any] = [
            "from": "now-\(days)d",
            "to": "now",
            "queries": [
                [
                    "refId": "A",
                    "datasource": [
                        "uid": datasourceUid,
                        "type": datasourceType,
                    ],
                    "rawSql": sql,
                    "format": "table",
                ]
            ],
        ]
        req.httpBody = try JSONSerialization.data(withJSONObject: body)

        let (data, status) = try await transport.send(req)
        if status == 200 {
            return data
        }
        let summary = HTTP.errorSummary(data)
        let suffix = summary.isEmpty ? "" : ": \(summary)"
        if status == 401 || status == 403 {
            throw ProviderError("Grafana auth failed (HTTP \(status))\(suffix)")
        }
        throw ProviderError("Grafana query failed (HTTP \(status))\(suffix)")
    }
}

/// Coalesces concurrent and closely spaced Grafana queries (same `lookbackDays`) into a single request,
/// so multiple Grafana meters in `config.json` share one HTTP call per refresh cycle or `--dump`.
public actor CoalescingGrafanaClient: GrafanaQuerying {
    private let underlying: any GrafanaQuerying
    private let cacheTTL: TimeInterval
    private let clock: @Sendable () -> Date

    private var inFlight: [Int: Task<Data, Error>] = [:]
    private var cached: [Int: (fetchedAt: Date, data: Data)] = [:]

    public init(underlying: any GrafanaQuerying,
                cacheTTL: TimeInterval = 10,
                clock: (@Sendable () -> Date)? = nil) {
        self.underlying = underlying
        self.cacheTTL = max(0, cacheTTL)
        self.clock = clock ?? { Date() }
    }

    public func queryQuotaSnapshots(lookbackDays: Int) async throws -> Data {
        let now = clock()
        if cacheTTL > 0, let entry = cached[lookbackDays] {
            let age = now.timeIntervalSince(entry.fetchedAt)
            if age >= 0 && age < cacheTTL {
                return entry.data
            }
        }
        if let existing = inFlight[lookbackDays] {
            return try await existing.value
        }

        let underlying = self.underlying
        let task = Task<Data, Error> {
            try await underlying.queryQuotaSnapshots(lookbackDays: lookbackDays)
        }
        inFlight[lookbackDays] = task
        defer {
            if inFlight[lookbackDays] == task {
                inFlight.removeValue(forKey: lookbackDays)
            }
        }
        let data = try await task.value
        if cacheTTL > 0 {
            cached[lookbackDays] = (clock(), data)
        }
        return data
    }
}

/// Parses Grafana `/api/ds/query` table responses from a `quota_snapshots`-compatible table.
public enum GrafanaQuotaParser {
    private struct QuotaRow {
        var timestamp: Date
        var bucketId: String
        var groupName: String?
        var windowKind: String?
        var remainingFraction: Double
        var resetTime: Date?
    }

    private struct Candidate {
        var id: String
        var name: String
        var snapshot: UsageSnapshot
    }

    public static func parse(_ data: Data,
                             now: Date,
                             thresholds: Thresholds,
                             meterID: MeterID,
                             bucketPrefix: String? = nil,
                             bucketId: String? = nil,
                             sourceLabel: String = "grafana") throws -> UsageSnapshot {
        guard let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
            throw ProviderError("Grafana returned invalid JSON")
        }
        guard let results = J.dict(root["results"]),
              let refA = J.dict(results["A"]) else {
            let summary = HTTP.errorSummary(data)
            throw ProviderError("Grafana response missing query result" + (summary.isEmpty ? "" : ": \(summary)"))
        }
        if let err = J.string(refA["error"]), !err.isEmpty {
            throw ProviderError("Grafana query error: \(String(err.prefix(160)))")
        }
        guard let frames = J.array(refA["frames"]),
              let firstFrame = frames.first.flatMap(J.dict),
              let fields = J.array(J.dict(firstFrame["schema"])?["fields"]),
              let values = J.array(J.dict(firstFrame["data"])?["values"]) else {
            throw ProviderError("Grafana returned no quota snapshot frames")
        }

        var colIndex: [String: Int] = [:]
        for (idx, field) in fields.enumerated() {
            if let name = J.string(J.dict(field)?["name"]) {
                colIndex[name] = idx
            }
        }

        func column(_ name: String) -> [Any]? {
            guard let idx = colIndex[name], idx < values.count else { return nil }
            return J.array(values[idx])
        }

        guard let tsCol = column("ts_epoch"),
              let bucketCol = column("bucket_id"),
              let remCol = column("remaining_fraction") else {
            throw ProviderError("Grafana quota frame is missing required columns")
        }

        let groupCol = column("group_name")
        let windowCol = column("window_kind")
        let resetCol = column("reset_epoch")

        let trimmedExact = bucketId?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedPrefix = bucketPrefix?.trimmingCharacters(in: .whitespacesAndNewlines)

        let rowCount = min(tsCol.count, min(bucketCol.count, remCol.count))
        var rowsByBucket: [String: [QuotaRow]] = [:]

        for i in 0..<rowCount {
            guard let tsEpoch = J.double(tsCol[i]), tsEpoch.isFinite,
                  let rowBucketID = J.string(bucketCol[i]),
                  let remaining = J.double(remCol[i]), remaining.isFinite else {
                continue
            }
            if let exact = trimmedExact, !exact.isEmpty {
                guard rowBucketID == exact else { continue }
            } else if let prefix = trimmedPrefix, !prefix.isEmpty {
                guard rowBucketID.hasPrefix(prefix) else { continue }
            }

            let resetTime: Date?
            if let resetCol, i < resetCol.count,
               let resetEpoch = J.double(resetCol[i]),
               resetEpoch.isFinite,
               resetEpoch >= 946_684_800 {
                resetTime = Date(timeIntervalSince1970: resetEpoch)
            } else {
                resetTime = nil
            }
            let row = QuotaRow(
                timestamp: Date(timeIntervalSince1970: tsEpoch),
                bucketId: rowBucketID,
                groupName: (groupCol != nil && i < groupCol!.count) ? J.string(groupCol![i]) : nil,
                windowKind: (windowCol != nil && i < windowCol!.count) ? J.string(windowCol![i]) : nil,
                remainingFraction: remaining,
                resetTime: resetTime
            )
            rowsByBucket[rowBucketID, default: []].append(row)
        }

        var candidates: [Candidate] = []
        for (bid, var rows) in rowsByBucket {
            rows.sort { $0.timestamp < $1.timestamp }
            rowsByBucket[bid] = rows
            guard let latest = rows.last else { continue }

            var used = min(100, max(0, (1 - latest.remainingFraction) * 100))
            var reset = latest.resetTime
            var window = parseWindow(latest.windowKind) ?? bucketWindow(bid)
            var inferred = false
            if window == nil, let r = reset {
                window = inferWindow(timeToReset: r.timeIntervalSince(latest.timestamp))
                inferred = window != nil
            }
            if let r = reset, r <= now {
                used = 0
                reset = nil
            }

            let snapshot = UsageSnapshot(
                meterID: meterID,
                usedPercent: used,
                windowSeconds: window,
                windowInferred: inferred,
                resetsAt: reset,
                source: sourceLabel,
                observedAt: latest.timestamp,
                fetchedAt: now
            )
            candidates.append(Candidate(
                id: bid,
                name: bucketName(bid, groupName: latest.groupName),
                snapshot: snapshot
            ))
        }

        let filterLabel = trimmedExact ?? trimmedPrefix ?? "*"
        let (chosen, rest) = try choose(
            candidates,
            now: now,
            thresholds: thresholds,
            emptyMessage: "Grafana reported no usable quota buckets for '\(filterLabel)'"
        )

        var snapshot = chosen.snapshot
        snapshot.detail = chosen.name
        snapshot.others = rest.prefix(4).map {
            UsageWindow(label: $0.name, usedPercent: $0.snapshot.usedPercent, resetsAt: $0.snapshot.resetsAt)
        }

        if let window = snapshot.windowSeconds, window > 0, let resetsAt = snapshot.resetsAt,
           let bucketRows = rowsByBucket[chosen.id] {
            let windowStart = resetsAt.addingTimeInterval(-window)
            let resetTol = min(900, max(300, window * 0.02))
            let upperTime = min(now.addingTimeInterval(60), resetsAt.addingTimeInterval(300))

            var samples: [UsageSample] = []
            samples.reserveCapacity(bucketRows.count)
            for row in bucketRows {
                guard row.timestamp >= windowStart.addingTimeInterval(-300),
                      row.timestamp <= upperTime else {
                    continue
                }
                if let rowReset = row.resetTime {
                    guard abs(rowReset.timeIntervalSince(resetsAt)) <= resetTol else { continue }
                } else {
                    // Untouched 0% bucket rows have NULL reset_time; keep only if still at ~0% used.
                    guard row.remainingFraction >= 0.999 else { continue }
                }
                let used = min(100, max(0, (1 - row.remainingFraction) * 100))
                samples.append(UsageSample(timestamp: min(row.timestamp, now), usedPercent: used))
            }
            snapshot.historicalSamples = samples
        }

        return snapshot
    }

    // MARK: - Window & Bucket Helpers

    private static func captures(_ pattern: String, _ s: String) -> [String?]? {
        guard let re = try? NSRegularExpression(pattern: pattern) else { return nil }
        let range = NSRange(s.startIndex..<s.endIndex, in: s)
        guard let m = re.firstMatch(in: s, range: range) else { return nil }
        var out: [String?] = []
        for i in 1..<m.numberOfRanges {
            let r = m.range(at: i)
            if r.location == NSNotFound { out.append(nil) }
            else { out.append(String(s[Range(r, in: s)!])) }
        }
        return out
    }

    public static func parseWindow(_ s: String?) -> TimeInterval? {
        guard let str = s?.lowercased().trimmingCharacters(in: .whitespacesAndNewlines), !str.isEmpty else { return nil }

        if let caps = captures(#"^([0-9]+(?:\.[0-9]+)?)s$"#, str), let n = caps[0].flatMap(Double.init) {
            return n
        }
        if let caps = captures(#"^p(?:([0-9]+)w)?(?:([0-9]+)d)?(?:t(?:([0-9]+)h)?(?:([0-9]+)m)?(?:([0-9]+)s)?)?$"#, str) {
            let w = caps[0].flatMap(Double.init) ?? 0
            let d = caps[1].flatMap(Double.init) ?? 0
            let h = caps[2].flatMap(Double.init) ?? 0
            let m = caps[3].flatMap(Double.init) ?? 0
            let sec = caps[4].flatMap(Double.init) ?? 0
            let sum = w * 604_800 + d * 86_400 + h * 3_600 + m * 60 + sec
            if sum > 0 { return sum }
        }
        if let caps = captures(#"([0-9]+)\s*(h|hr|hrs|hour|hours)\b"#, str), let n = caps[0].flatMap(Double.init) {
            return n * 3_600
        }
        if let caps = captures(#"([0-9]+)\s*(d|day|days)\b"#, str), let n = caps[0].flatMap(Double.init) {
            return n * 86_400
        }
        if let caps = captures(#"([0-9]+)\s*(w|wk|week|weeks)\b"#, str), let n = caps[0].flatMap(Double.init) {
            return n * 604_800
        }
        if let caps = captures(#"([0-9]+)\s*(m|min|mins|minute|minutes)\b"#, str), let n = caps[0].flatMap(Double.init) {
            return n * 60
        }
        if str.contains("hourly") { return 3_600 }
        if str.contains("daily") || str.contains("day") { return 86_400 }
        if str.contains("weekly") || str.contains("week") { return 604_800 }
        if str.contains("monthly") || str.contains("month") { return 2_592_000 }
        return nil
    }

    public static func inferWindow(timeToReset ttr: TimeInterval) -> TimeInterval? {
        guard ttr > 0, ttr <= 2_592_000 else { return nil }
        return [18_000, 86_400, 604_800, 2_592_000].first { $0 >= ttr }
    }

    public static func bucketWindow(_ id: String) -> TimeInterval? {
        if id.hasSuffix("-weekly") { return 604_800 }
        if id.hasSuffix("-5h") { return 18_000 }
        return parseWindow(id)
    }

    static func bucketName(_ id: String, groupName: String? = nil) -> String {
        let knownGroups = [("gemini-", "Gemini"), ("3p-", "Claude/GPT"), ("codex-", "Codex")]
        for (prefix, group) in knownGroups where id.hasPrefix(prefix) {
            return "\(group) \(id.dropFirst(prefix.count))"
        }
        if let g = groupName?.trimmingCharacters(in: .whitespacesAndNewlines), !g.isEmpty,
           let dashIdx = id.lastIndex(of: "-") {
            let suffix = String(id[id.index(after: dashIdx)...])
            if !suffix.isEmpty {
                return "\(g) \(suffix)"
            }
        }
        return id
    }

    private static func choose(_ candidates: [Candidate],
                               now: Date,
                               thresholds: Thresholds,
                               emptyMessage: String) throws -> (Candidate, [Candidate]) {
        guard !candidates.isEmpty else {
            throw ProviderError(emptyMessage)
        }
        let weekly = candidates.filter { ($0.snapshot.windowSeconds ?? 0) >= 604_800 }
        let pool = weekly.isEmpty ? candidates : weekly
        let sorted = pool.sorted { a, b in
            let sa = PaceCalculator.severity(a.snapshot, now: now, thresholds: thresholds)
            let sb = PaceCalculator.severity(b.snapshot, now: now, thresholds: thresholds)
            if sa != sb { return sa > sb }
            switch (a.snapshot.resetsAt, b.snapshot.resetsAt) {
            case (nil, nil): return a.id < b.id
            case (nil, _): return false
            case (_, nil): return true
            case let (x?, y?): return x != y ? x < y : a.id < b.id
            }
        }
        let rest = Array(sorted.dropFirst()) + candidates.filter { c in !pool.contains { $0.id == c.id } }
        return (sorted[0], rest)
    }
}

/// Consumer for `"type": "grafana"` meters reading quota snapshots from Grafana `/api/ds/query`.
public struct GrafanaProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .grafana
    public static let defaultLookbackDays = 8
    public static let defaultStaleNoteAge: TimeInterval = 2700 // 45 minutes

    public let meterID: MeterID
    private let client: any GrafanaQuerying
    private let thresholds: Thresholds
    private let bucketPrefix: String?
    private let bucketId: String?
    private let lookbackDays: Int
    private let staleNoteAge: TimeInterval
    private let sourceLabel: String

    public init(meterID: MeterID,
                client: any GrafanaQuerying,
                thresholds: Thresholds = .default,
                bucketPrefix: String? = nil,
                bucketId: String? = nil,
                lookbackDays: Int = GrafanaProvider.defaultLookbackDays,
                staleNoteAge: TimeInterval = GrafanaProvider.defaultStaleNoteAge,
                sourceLabel: String = "grafana") {
        self.meterID = meterID
        self.client = client
        self.thresholds = thresholds
        self.bucketPrefix = bucketPrefix
        self.bucketId = bucketId
        self.lookbackDays = max(1, min(30, lookbackDays))
        self.staleNoteAge = max(0, staleNoteAge)
        self.sourceLabel = sourceLabel
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        let data = try await client.queryQuotaSnapshots(lookbackDays: lookbackDays)
        var snapshot = try GrafanaQuotaParser.parse(
            data,
            now: now,
            thresholds: thresholds,
            meterID: meterID,
            bucketPrefix: bucketPrefix,
            bucketId: bucketId,
            sourceLabel: sourceLabel
        )
        let age = now.timeIntervalSince(snapshot.observedAt)
        if staleNoteAge > 0 && age > staleNoteAge {
            snapshot.note = "Grafana data from \(Format.relative(snapshot.observedAt, now: now))"
        }
        return snapshot
    }

    public static func isSafeSQLIdentifier(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= 128 else { return false }
        let parts = trimmed.split(separator: ".", omittingEmptySubsequences: false)
        guard !parts.isEmpty, parts.count <= 3 else { return false }
        for part in parts {
            guard let first = part.first, first.isASCII, (first.isLetter || first == "_") else {
                return false
            }
            guard part.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_") }) else {
                return false
            }
        }
        return true
    }

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        let src = meter.source
        guard let rawURL = src.url?.trimmingCharacters(in: .whitespacesAndNewlines),
              let parsed = URL(string: rawURL),
              let scheme = parsed.scheme?.lowercased(),
              (scheme == "https" || scheme == "http"),
              parsed.host != nil else {
            return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" has an invalid Grafana source.url")
        }
        guard let uid = src.datasourceUid?.trimmingCharacters(in: .whitespacesAndNewlines), !uid.isEmpty else {
            return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" is missing Grafana source.datasourceUid")
        }
        let prefix = src.bucketPrefix?.trimmingCharacters(in: .whitespacesAndNewlines)
        let exactID = src.bucketId?.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !(prefix ?? "").isEmpty || !(exactID ?? "").isEmpty else {
            return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" must set Grafana source.bucketPrefix or source.bucketId")
        }
        let table = src.table?.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedTable = (table?.isEmpty == false) ? table! : HTTPGrafanaClient.defaultTable
        guard isSafeSQLIdentifier(resolvedTable) else {
            return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" has an invalid Grafana source.table")
        }
        let dsType = src.datasourceType?.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedType = (dsType?.isEmpty == false) ? dsType! : HTTPGrafanaClient.defaultDatasourceType
        let timeout = src.timeoutSeconds ?? 20
        let client = context.coalescedGrafanaClient(
            baseURL: rawURL,
            datasourceUid: uid,
            datasourceType: resolvedType,
            table: resolvedTable,
            auth: src.auth,
            timeoutSeconds: timeout
        )
        let staleAge = src.staleNoteMinutes.map { max(0, $0 * 60) } ?? Self.defaultStaleNoteAge
        return GrafanaProvider(
            meterID: meter.id,
            client: client,
            thresholds: context.thresholds,
            bucketPrefix: prefix,
            bucketId: exactID,
            lookbackDays: src.lookbackDays ?? Self.defaultLookbackDays,
            staleNoteAge: staleAge,
            sourceLabel: src.sourceLabel ?? "grafana"
        )
    }
}
