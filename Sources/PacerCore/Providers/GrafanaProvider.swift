import Foundation

/// Executes a Grafana datasource query for recent quota/usage data.
/// Injected into `GrafanaProvider` so tests never hit the network.
public protocol GrafanaQuerying: Sendable {
    func queryQuotaSnapshots(lookbackDays: Int) async throws -> Data
}

/// Queries Grafana's `/api/ds/query` endpoint against any Grafana datasource
/// (PostgreSQL/TimescaleDB, Prometheus, InfluxDB, MySQL, etc.).
/// Works in both Direct builds and Mac App Store Sandbox (`com.apple.security.network.client`).
public struct HTTPGrafanaClient: GrafanaQuerying {
    public static let defaultDatasourceType = "grafana-postgresql-datasource"
    public static let defaultTable = "quota_snapshots"

    public let baseURL: String
    public let datasourceUid: String
    public let datasourceType: String
    public let table: String
    public let rawSql: String?
    public let expr: String?
    public let format: GrafanaQueryFormat?
    public let auth: HTTPAuthConfig?
    public let timeoutSeconds: TimeInterval
    private let baseDir: URL?
    private let home: URL
    private let transport: any HTTPTransport
    private let environment: [String: String]
    private let keychainReader: @Sendable (String) throws -> String
    private let clock: @Sendable () -> Date

    public static func normalizeBaseURL(_ raw: String) -> String {
        var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        while trimmed.hasSuffix("/") { trimmed.removeLast() }
        return trimmed
    }

    /// Maps friendly datasource aliases (`postgres`, `prometheus`, `influxdb`, etc.) to Grafana plugin IDs.
    public static func resolveDatasourceType(_ raw: String?, isExpr: Bool = false) -> String {
        let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if trimmed.isEmpty {
            return isExpr ? "prometheus" : Self.defaultDatasourceType
        }
        switch trimmed.lowercased() {
        case "postgres", "postgresql":
            return Self.defaultDatasourceType
        case "prometheus":
            return "prometheus"
        case "influxdb":
            return "influxdb"
        case "mysql":
            return "mysql"
        case "mssql":
            return "mssql"
        case "loki":
            return "loki"
        default:
            return trimmed
        }
    }

    public init(baseURL: String,
                datasourceUid: String,
                datasourceType: String = HTTPGrafanaClient.defaultDatasourceType,
                table: String = HTTPGrafanaClient.defaultTable,
                rawSql: String? = nil,
                expr: String? = nil,
                format: GrafanaQueryFormat? = nil,
                auth: HTTPAuthConfig? = nil,
                timeoutSeconds: TimeInterval = 20,
                baseDir: URL? = nil,
                home: URL = FileManager.default.homeDirectoryForCurrentUser,
                transport: any HTTPTransport = DefaultHTTPTransport(),
                environment: [String: String] = ProcessInfo.processInfo.environment,
                keychainReader: @escaping @Sendable (String) throws -> String = { try KeychainStore.readSecret(account: $0) },
                clock: @escaping @Sendable () -> Date = { Date() }) {
        let trimmedSql = rawSql?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedExpr = expr?.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveSql = (trimmedSql?.isEmpty == false) ? trimmedSql : nil
        let effectiveExpr = (trimmedExpr?.isEmpty == false) ? trimmedExpr : nil

        self.baseURL = Self.normalizeBaseURL(baseURL)
        self.datasourceUid = datasourceUid
        self.datasourceType = Self.resolveDatasourceType(datasourceType, isExpr: effectiveExpr != nil && effectiveSql == nil)
        self.table = table.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? Self.defaultTable
            : table.trimmingCharacters(in: .whitespacesAndNewlines)
        self.rawSql = effectiveSql
        self.expr = effectiveExpr
        self.format = format
        self.auth = auth
        self.timeoutSeconds = timeoutSeconds
        self.baseDir = baseDir
        self.home = home
        self.transport = transport
        self.environment = environment
        self.keychainReader = keychainReader
        self.clock = clock
    }

    static func expandQueryTemplate(_ template: String, lookbackDays: Int, now: Date) -> String {
        let fromDate = now.addingTimeInterval(-Double(lookbackDays) * 86_400)
        let fmt = ISO8601DateFormatter()
        fmt.formatOptions = [.withInternetDateTime]
        let fromISO = fmt.string(from: fromDate)
        let toISO = fmt.string(from: now)
        let fromEpoch = String(Int(fromDate.timeIntervalSince1970))
        let toEpoch = String(Int(now.timeIntervalSince1970))

        return template
            .replacingOccurrences(of: "${lookbackDays}", with: String(lookbackDays))
            .replacingOccurrences(of: "${from}", with: fromISO)
            .replacingOccurrences(of: "${to}", with: toISO)
            .replacingOccurrences(of: "${fromEpoch}", with: fromEpoch)
            .replacingOccurrences(of: "${toEpoch}", with: toEpoch)
    }

    public func queryQuotaSnapshots(lookbackDays: Int) async throws -> Data {
        let days = max(1, min(30, lookbackDays))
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

        let now = clock()
        var query: [String: Any] = [
            "refId": "A",
            "datasource": [
                "uid": datasourceUid,
                "type": datasourceType,
            ],
        ]

        if let rawSql {
            query["rawSql"] = Self.expandQueryTemplate(rawSql, lookbackDays: days, now: now)
            query["format"] = (format ?? .table).rawValue
        } else if let expr {
            let expanded = Self.expandQueryTemplate(expr, lookbackDays: days, now: now)
            if datasourceType.lowercased() == "influxdb" {
                query["query"] = expanded
            } else {
                query["expr"] = expanded
            }
            if datasourceType.lowercased() == "prometheus" {
                query["range"] = true
                query["instant"] = false
            }
            query["format"] = (format ?? .timeSeries).rawValue
        } else {
            guard GrafanaProvider.isSafeSQLIdentifier(table) else {
                throw ProviderError("Invalid Grafana SQL table identifier: \(table)")
            }
            let sql = """
            SELECT EXTRACT(EPOCH FROM ts)::double precision AS ts_epoch, \
            bucket_id, group_name, window_kind, remaining_fraction, \
            EXTRACT(EPOCH FROM reset_time)::double precision AS reset_epoch \
            FROM \(table) \
            WHERE ts >= NOW() - INTERVAL '\(days) days' \
            ORDER BY ts ASC
            """
            query["rawSql"] = sql
            query["format"] = (format ?? .table).rawValue
        }

        let body: [String: Any] = [
            "from": "now-\(days)d",
            "to": "now",
            "queries": [query],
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

/// Parses Grafana `/api/ds/query` responses from legacy `quota_snapshots` tables,
/// custom SQL table schemas, and Prometheus/time-series frames.
public enum GrafanaQuotaParser {
    private struct SeriesRow {
        var timestamp: Date
        var seriesId: String
        var displayName: String?
        var groupName: String?
        var windowSeconds: TimeInterval?
        var usedPercent: Double
        var isUntouchedZero: Bool
        var resetTime: Date?
    }

    private struct Candidate {
        var id: String
        var name: String
        var snapshot: UsageSnapshot
        var rows: [SeriesRow]
    }

    public static func toUsedPercent(_ raw: Double, kind: GrafanaValueKind) -> Double {
        let pct: Double
        switch kind {
        case .remainingFraction:
            pct = (1.0 - raw) * 100.0
        case .remainingPercent:
            pct = 100.0 - raw
        case .usedPercent:
            pct = raw
        case .usedFraction:
            pct = raw * 100.0
        }
        return min(100.0, max(0.0, pct))
    }

    public static func parse(_ data: Data,
                             now: Date,
                             thresholds: Thresholds,
                             meterID: MeterID,
                             bucketPrefix: String? = nil,
                             bucketId: String? = nil,
                             format: GrafanaQueryFormat? = nil,
                             fields: GrafanaFieldMapping? = nil,
                             isCustomQuery: Bool = false,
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
        guard let frames = J.array(refA["frames"]), !frames.isEmpty else {
            throw ProviderError("Grafana returned no frames")
        }

        let frameDicts = frames.compactMap(J.dict)
        guard !frameDicts.isEmpty else {
            throw ProviderError("Grafana returned no usable frames")
        }

        // Legacy quota_snapshots mode when no custom query/mapping/time_series format is configured.
        if !isCustomQuery && fields == nil && format != .timeSeries {
            return try parseLegacyTable(
                firstFrame: frameDicts[0],
                now: now,
                thresholds: thresholds,
                meterID: meterID,
                bucketPrefix: bucketPrefix,
                bucketId: bucketId,
                sourceLabel: sourceLabel
            )
        }

        let useTimeSeries: Bool
        if let format {
            useTimeSeries = (format == .timeSeries)
        } else {
            useTimeSeries = looksLikeTimeSeriesFrame(frameDicts[0], fields: fields)
        }

        if useTimeSeries {
            return try parseTimeSeriesFrames(
                frameDicts,
                now: now,
                thresholds: thresholds,
                meterID: meterID,
                bucketPrefix: bucketPrefix,
                bucketId: bucketId,
                fields: fields,
                sourceLabel: sourceLabel
            )
        } else {
            return try parseCustomTableFrames(
                frameDicts,
                now: now,
                thresholds: thresholds,
                meterID: meterID,
                bucketPrefix: bucketPrefix,
                bucketId: bucketId,
                fields: fields,
                sourceLabel: sourceLabel
            )
        }
    }

    // MARK: - Legacy quota_snapshots Table Parser

    private static func parseLegacyTable(firstFrame: [String: Any],
                                         now: Date,
                                         thresholds: Thresholds,
                                         meterID: MeterID,
                                         bucketPrefix: String?,
                                         bucketId: String?,
                                         sourceLabel: String) throws -> UsageSnapshot {
        guard let schemaFields = J.array(J.dict(firstFrame["schema"])?["fields"]),
              let values = J.array(J.dict(firstFrame["data"])?["values"]) else {
            throw ProviderError("Grafana returned no quota snapshot frames")
        }

        var colIndex: [String: Int] = [:]
        for (idx, field) in schemaFields.enumerated() {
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
        var rowsByBucket: [String: [SeriesRow]] = [:]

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
            let groupName = (groupCol != nil && i < groupCol!.count) ? J.string(groupCol![i]) : nil
            let windowKind = (windowCol != nil && i < windowCol!.count) ? J.string(windowCol![i]) : nil
            let row = SeriesRow(
                timestamp: Date(timeIntervalSince1970: tsEpoch),
                seriesId: rowBucketID,
                displayName: bucketName(rowBucketID, groupName: groupName),
                groupName: groupName,
                windowSeconds: parseWindow(windowKind) ?? bucketWindow(rowBucketID),
                usedPercent: toUsedPercent(remaining, kind: .remainingFraction),
                isUntouchedZero: remaining >= 0.999,
                resetTime: resetTime
            )
            rowsByBucket[rowBucketID, default: []].append(row)
        }

        let filterLabel = trimmedExact ?? trimmedPrefix ?? "*"
        return try finalizeCandidates(
            rowsBySeries: rowsByBucket,
            now: now,
            thresholds: thresholds,
            meterID: meterID,
            fixedWindowSeconds: nil,
            sourceLabel: sourceLabel,
            emptyMessage: "Grafana reported no usable quota buckets for '\(filterLabel)'"
        )
    }

    // MARK: - Custom SQL Table Frame Parser

    private static func parseCustomTableFrames(_ frames: [[String: Any]],
                                               now: Date,
                                               thresholds: Thresholds,
                                               meterID: MeterID,
                                               bucketPrefix: String?,
                                               bucketId: String?,
                                               fields: GrafanaFieldMapping?,
                                               sourceLabel: String) throws -> UsageSnapshot {
        let valueKind = fields?.valueKind ?? .usedPercent
        let trimmedFilterVal = fields?.filterValue?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedFilterPrefix = fields?.filterPrefix?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedBucketId = bucketId?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedBucketPrefix = bucketPrefix?.trimmingCharacters(in: .whitespacesAndNewlines)

        var rowsBySeries: [String: [SeriesRow]] = [:]
        var foundValidSchema = false

        for frame in frames {
            guard let schemaFields = J.array(J.dict(frame["schema"])?["fields"]),
                  let values = J.array(J.dict(frame["data"])?["values"]) else {
                continue
            }

            let parsedFields = schemaFields.compactMap(J.dict)
            var colIndex: [String: Int] = [:]
            for (idx, f) in parsedFields.enumerated() {
                if let name = J.string(f["name"]) {
                    colIndex[name] = idx
                }
            }

            func column(_ name: String?) -> [Any]? {
                guard let name = name?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty,
                      let idx = colIndex[name], idx < values.count else { return nil }
                return J.array(values[idx])
            }

            // Resolve timestamp column
            let tsIdx: Int? = {
                if let explicit = fields?.timestampColumn?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
                    return colIndex[explicit]
                }
                if let typed = parsedFields.firstIndex(where: { J.string($0["type"]) == "time" }) {
                    return typed
                }
                for candidate in ["ts_epoch", "time", "ts", "timestamp", "observed_at", "created_at"] {
                    if let idx = colIndex[candidate] { return idx }
                }
                return nil
            }()

            // Resolve reset column index (so auto-detection doesn't mistake reset column for value column)
            let resetIdx = fields?.resetTimeColumn
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .flatMap { colIndex[$0] }

            // Resolve value column
            let valIdx: Int? = {
                if let explicit = fields?.valueColumn?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
                    return colIndex[explicit]
                }
                for candidate in ["value", "used_percent", "remaining_percent", "remaining_fraction", "used_fraction"] {
                    if let idx = colIndex[candidate], idx != tsIdx, idx != resetIdx { return idx }
                }
                if let typed = parsedFields.enumerated().first(where: { idx, f in
                    idx != tsIdx && idx != resetIdx && J.string(f["type"]) == "number"
                })?.offset {
                    return typed
                }
                return nil
            }()

            guard let tsIdx, tsIdx < values.count, let tsCol = J.array(values[tsIdx]),
                  let valIdx, valIdx < values.count, let valCol = J.array(values[valIdx]) else {
                continue
            }
            foundValidSchema = true

            let resetCol = resetIdx.flatMap { $0 < values.count ? J.array(values[$0]) : nil }
            let labelCol = column(fields?.labelColumn)
            let groupCol = column(fields?.groupColumn)
            let windowCol = column(fields?.windowKindColumn)
            let filterCol = column(fields?.filterColumn) ?? labelCol ?? column("bucket_id")

            let rowCount = min(tsCol.count, valCol.count)
            for i in 0..<rowCount {
                guard let timestamp = DateParsing.epochOrISO(tsCol[i]),
                      let rawVal = J.double(valCol[i]), rawVal.isFinite else {
                    continue
                }

                // Filter by filterColumn / filterValue / filterPrefix
                let filterText: String? = (filterCol != nil && i < filterCol!.count) ? stringValue(filterCol![i]) : nil
                if let fv = trimmedFilterVal, !fv.isEmpty {
                    guard filterText == fv else { continue }
                } else if let fp = trimmedFilterPrefix, !fp.isEmpty {
                    guard let filterText, filterText.hasPrefix(fp) else { continue }
                }

                // Also support bucketId / bucketPrefix if provided
                let rowLabel = (labelCol != nil && i < labelCol!.count) ? stringValue(labelCol![i]) : nil
                let bucketTarget = rowLabel ?? filterText
                if let exact = trimmedBucketId, !exact.isEmpty {
                    guard bucketTarget == exact else { continue }
                } else if let prefix = trimmedBucketPrefix, !prefix.isEmpty {
                    guard let bucketTarget, bucketTarget.hasPrefix(prefix) else { continue }
                }

                let rowGroup = (groupCol != nil && i < groupCol!.count) ? stringValue(groupCol![i]) : nil
                let rowWindow: TimeInterval? = {
                    if let windowCol, i < windowCol.count {
                        return parseWindowValue(windowCol[i])
                    }
                    return nil
                }()
                let resetTime: Date? = (resetCol != nil && i < resetCol!.count) ? parseResetDate(resetCol![i]) : nil

                let seriesId = rowLabel ?? meterID.rawValue
                let displayName: String? = {
                    if let rowLabel {
                        return bucketName(rowLabel, groupName: rowGroup)
                    }
                    return rowGroup
                }()
                let used = toUsedPercent(rawVal, kind: valueKind)

                let row = SeriesRow(
                    timestamp: timestamp,
                    seriesId: seriesId,
                    displayName: displayName,
                    groupName: rowGroup,
                    windowSeconds: rowWindow ?? rowLabel.flatMap(bucketWindow),
                    usedPercent: used,
                    isUntouchedZero: used <= 0.1,
                    resetTime: resetTime
                )
                rowsBySeries[seriesId, default: []].append(row)
            }
        }

        if !foundValidSchema {
            throw ProviderError("Grafana table frame is missing required timestamp/value columns")
        }

        let filterLabel = trimmedFilterVal ?? trimmedFilterPrefix ?? trimmedBucketId ?? trimmedBucketPrefix ?? meterID.rawValue
        return try finalizeCandidates(
            rowsBySeries: rowsBySeries,
            now: now,
            thresholds: thresholds,
            meterID: meterID,
            fixedWindowSeconds: fields?.fixedWindowSeconds,
            sourceLabel: sourceLabel,
            emptyMessage: "Grafana query returned no matching rows for '\(filterLabel)'"
        )
    }

    // MARK: - Prometheus / Time-Series Frame Parser

    private static func looksLikeTimeSeriesFrame(_ frame: [String: Any], fields: GrafanaFieldMapping?) -> Bool {
        guard let schemaFields = J.array(J.dict(frame["schema"])?["fields"])?.compactMap(J.dict) else {
            return false
        }
        // If explicit table-only columns are mapped and exist in schema, treat as table.
        let names = Set(schemaFields.compactMap { J.string($0["name"]) })
        if let fc = fields?.filterColumn, names.contains(fc) { return false }
        if let lc = fields?.labelColumn, names.contains(lc) { return false }
        if let rc = fields?.resetTimeColumn, names.contains(rc) { return false }
        if fields?.metricLabels?.isEmpty == false { return true }

        // Standard Grafana time-series frame: a time field + numeric value field(s), often with labels.
        let hasTime = schemaFields.contains { J.string($0["type"]) == "time" || J.string($0["name"])?.lowercased() == "time" }
        let hasLabels = schemaFields.contains { J.dict($0["labels"]) != nil }
        return hasTime && (hasLabels || schemaFields.count == 2)
    }

    private static func parseTimeSeriesFrames(_ frames: [[String: Any]],
                                              now: Date,
                                              thresholds: Thresholds,
                                              meterID: MeterID,
                                              bucketPrefix: String?,
                                              bucketId: String?,
                                              fields: GrafanaFieldMapping?,
                                              sourceLabel: String) throws -> UsageSnapshot {
        let valueKind = fields?.valueKind ?? .usedPercent
        let trimmedFilterVal = fields?.filterValue?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedFilterPrefix = fields?.filterPrefix?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedBucketId = bucketId?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedBucketPrefix = bucketPrefix?.trimmingCharacters(in: .whitespacesAndNewlines)
        let requiredLabels = fields?.metricLabels ?? [:]

        var rowsBySeries: [String: [SeriesRow]] = [:]
        var foundValidSchema = false

        for (frameIdx, frame) in frames.enumerated() {
            guard let schema = J.dict(frame["schema"]),
                  let schemaFields = J.array(schema["fields"])?.compactMap(J.dict),
                  let values = J.array(J.dict(frame["data"])?["values"]),
                  !schemaFields.isEmpty else {
                continue
            }

            let frameName = J.string(schema["name"])

            // Find time field
            let timeIdx: Int? = {
                if let explicit = fields?.timestampColumn?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
                    return schemaFields.firstIndex { J.string($0["name"]) == explicit }
                }
                if let typed = schemaFields.firstIndex(where: { J.string($0["type"]) == "time" }) {
                    return typed
                }
                if let named = schemaFields.firstIndex(where: {
                    let n = J.string($0["name"])?.lowercased() ?? ""
                    return n == "time" || n == "ts" || n == "timestamp"
                }) {
                    return named
                }
                return schemaFields.count >= 2 ? 0 : nil
            }()

            guard let timeIdx, timeIdx < values.count, let timeCol = J.array(values[timeIdx]) else {
                continue
            }

            // Find value fields
            let valueIndices: [Int] = {
                if let explicit = fields?.valueColumn?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
                    return schemaFields.enumerated().compactMap { idx, f in
                        (idx != timeIdx && J.string(f["name"]) == explicit) ? idx : nil
                    }
                }
                let numeric = schemaFields.enumerated().compactMap { idx, f in
                    (idx != timeIdx && J.string(f["type"]) == "number") ? idx : nil
                }
                if !numeric.isEmpty { return numeric }
                return schemaFields.indices.filter { $0 != timeIdx }
            }()

            guard !valueIndices.isEmpty else { continue }
            foundValidSchema = true

            for valIdx in valueIndices {
                guard valIdx < values.count, let valCol = J.array(values[valIdx]) else { continue }
                let fieldDef = schemaFields[valIdx]
                let labels = extractLabels(from: fieldDef["labels"])

                // Match required metricLabels
                if !requiredLabels.isEmpty {
                    let matches = requiredLabels.allSatisfy { k, v in labels[k] == v }
                    guard matches else { continue }
                }

                // Match filterColumn / filterValue / filterPrefix against metric labels
                if let filterCol = fields?.filterColumn?.trimmingCharacters(in: .whitespacesAndNewlines), !filterCol.isEmpty {
                    let labelVal = labels[filterCol]
                    if let fv = trimmedFilterVal, !fv.isEmpty {
                        guard labelVal == fv else { continue }
                    } else if let fp = trimmedFilterPrefix, !fp.isEmpty {
                        guard let labelVal, labelVal.hasPrefix(fp) else { continue }
                    }
                }

                let displayName = resolveTimeSeriesName(
                    fieldDef: fieldDef,
                    frameName: frameName,
                    labels: labels,
                    labelColumn: fields?.labelColumn,
                    fallback: meterID.rawValue
                )

                // Support bucketId / bucketPrefix filtering against bucket_id label or display name
                let bucketTarget = labels["bucket_id"] ?? displayName
                if let exact = trimmedBucketId, !exact.isEmpty {
                    guard bucketTarget == exact else { continue }
                } else if let prefix = trimmedBucketPrefix, !prefix.isEmpty {
                    guard bucketTarget.hasPrefix(prefix) else { continue }
                }

                let seriesId: String = {
                    if let labelCol = fields?.labelColumn?.trimmingCharacters(in: .whitespacesAndNewlines),
                       !labelCol.isEmpty, let lv = labels[labelCol], !lv.isEmpty {
                        return lv
                    }
                    if !labels.isEmpty {
                        let sorted = labels.keys.sorted().map { "\($0)=\(labels[$0] ?? "")" }.joined(separator: ",")
                        return "\(displayName){\(sorted)}"
                    }
                    return frames.count == 1 && valueIndices.count == 1 ? meterID.rawValue : "\(displayName)#\(frameIdx)-\(valIdx)"
                }()

                let labelWindow: TimeInterval? = {
                    if let wc = fields?.windowKindColumn?.trimmingCharacters(in: .whitespacesAndNewlines),
                       !wc.isEmpty, let raw = labels[wc] {
                        return parseWindow(raw) ?? Double(raw)
                    }
                    return nil
                }()
                let labelReset: Date? = {
                    if let rc = fields?.resetTimeColumn?.trimmingCharacters(in: .whitespacesAndNewlines),
                       !rc.isEmpty, let raw = labels[rc] {
                        return parseResetDate(raw)
                    }
                    return nil
                }()

                let pointCount = min(timeCol.count, valCol.count)
                var rows: [SeriesRow] = []
                rows.reserveCapacity(pointCount)
                for i in 0..<pointCount {
                    guard let ts = DateParsing.epochOrISO(timeCol[i]),
                          let rawVal = J.double(valCol[i]), rawVal.isFinite else {
                        continue
                    }
                    let used = toUsedPercent(rawVal, kind: valueKind)
                    rows.append(SeriesRow(
                        timestamp: ts,
                        seriesId: seriesId,
                        displayName: displayName,
                        groupName: nil,
                        windowSeconds: labelWindow ?? bucketWindow(displayName),
                        usedPercent: used,
                        isUntouchedZero: used <= 0.1,
                        resetTime: labelReset
                    ))
                }
                if !rows.isEmpty {
                    rowsBySeries[seriesId, default: []].append(contentsOf: rows)
                }
            }
        }

        if !foundValidSchema {
            throw ProviderError("Grafana time-series frame is missing required time/value fields")
        }

        let filterLabel = trimmedFilterVal ?? trimmedFilterPrefix ?? trimmedBucketId ?? trimmedBucketPrefix ?? meterID.rawValue
        return try finalizeCandidates(
            rowsBySeries: rowsBySeries,
            now: now,
            thresholds: thresholds,
            meterID: meterID,
            fixedWindowSeconds: fields?.fixedWindowSeconds,
            sourceLabel: sourceLabel,
            emptyMessage: "Grafana time-series query returned no matching series for '\(filterLabel)'"
        )
    }

    // MARK: - Candidate Finalization

    private static func finalizeCandidates(rowsBySeries: [String: [SeriesRow]],
                                           now: Date,
                                           thresholds: Thresholds,
                                           meterID: MeterID,
                                           fixedWindowSeconds: TimeInterval?,
                                           sourceLabel: String,
                                           emptyMessage: String) throws -> UsageSnapshot {
        var candidates: [Candidate] = []
        for (seriesId, var rows) in rowsBySeries {
            rows.sort { $0.timestamp < $1.timestamp }
            guard let latest = rows.last else { continue }

            var used = latest.usedPercent
            var reset = latest.resetTime
            var window = latest.windowSeconds ?? fixedWindowSeconds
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
            let name = latest.displayName ?? bucketName(seriesId, groupName: latest.groupName)
            candidates.append(Candidate(id: seriesId, name: name, snapshot: snapshot, rows: rows))
        }

        let (chosen, rest) = try choose(
            candidates,
            now: now,
            thresholds: thresholds,
            emptyMessage: emptyMessage
        )

        var snapshot = chosen.snapshot
        snapshot.detail = chosen.name
        snapshot.others = rest.prefix(4).map {
            UsageWindow(label: $0.name, usedPercent: $0.snapshot.usedPercent, resetsAt: $0.snapshot.resetsAt)
        }

        let bucketRows = chosen.rows
        if let window = snapshot.windowSeconds, window > 0, let resetsAt = snapshot.resetsAt {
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
                    guard row.isUntouchedZero else { continue }
                }
                samples.append(UsageSample(timestamp: min(row.timestamp, now), usedPercent: row.usedPercent))
            }
            snapshot.historicalSamples = samples
        } else if !bucketRows.isEmpty {
            let upperTime = now.addingTimeInterval(60)
            snapshot.historicalSamples = bucketRows
                .filter { $0.timestamp <= upperTime }
                .map { UsageSample(timestamp: min($0.timestamp, now), usedPercent: $0.usedPercent) }
        }

        return snapshot
    }

    // MARK: - Field & Date Helpers

    private static func stringValue(_ v: Any) -> String? {
        if let s = J.string(v) { return s }
        if let d = J.double(v), d.isFinite {
            if d.rounded() == d { return String(Int64(d)) }
            return String(d)
        }
        return nil
    }

    private static func parseResetDate(_ v: Any) -> Date? {
        guard let date = DateParsing.epochOrISO(v) else { return nil }
        // Ignore sentinel epoch 0 / pre-2000 timestamps.
        guard date.timeIntervalSince1970 >= 946_684_800 else { return nil }
        return date
    }

    private static func parseWindowValue(_ v: Any) -> TimeInterval? {
        if let d = J.double(v), d.isFinite, d > 0 { return d }
        if let s = J.string(v) { return parseWindow(s) }
        return nil
    }

    private static func extractLabels(from raw: Any?) -> [String: String] {
        guard let dict = J.dict(raw) else { return [:] }
        var out: [String: String] = [:]
        for (k, v) in dict {
            if let s = stringValue(v) {
                out[k] = s
            }
        }
        return out
    }

    private static func resolveTimeSeriesName(fieldDef: [String: Any],
                                              frameName: String?,
                                              labels: [String: String],
                                              labelColumn: String?,
                                              fallback: String) -> String {
        if let lc = labelColumn?.trimmingCharacters(in: .whitespacesAndNewlines),
           !lc.isEmpty, let lv = labels[lc], !lv.isEmpty {
            return lv
        }
        if let cfg = J.dict(fieldDef["config"]) {
            if let dn = J.string(cfg["displayName"]), !dn.isEmpty { return dn }
            if let ds = J.string(cfg["displayNameFromDS"]), !ds.isEmpty { return ds }
        }
        if let frameName, !frameName.isEmpty, frameName.lowercased() != "value" {
            return frameName
        }
        if let fieldName = J.string(fieldDef["name"]), !fieldName.isEmpty, fieldName.lowercased() != "value" {
            return fieldName
        }
        if !labels.isEmpty {
            return labels.keys.sorted().map { "\($0)=\(labels[$0] ?? "")" }.joined(separator: ", ")
        }
        return fallback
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

/// Consumer for `"type": "grafana"` meters reading usage/quota data from Grafana `/api/ds/query`.
public struct GrafanaProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .grafana
    public static let defaultLookbackDays = 8
    public static let defaultStaleNoteAge: TimeInterval = 2700 // 45 minutes

    public let meterID: MeterID
    private let client: any GrafanaQuerying
    private let thresholds: Thresholds
    private let bucketPrefix: String?
    private let bucketId: String?
    private let format: GrafanaQueryFormat?
    private let fields: GrafanaFieldMapping?
    private let isCustomQuery: Bool
    private let lookbackDays: Int
    private let staleNoteAge: TimeInterval
    private let sourceLabel: String

    public init(meterID: MeterID,
                client: any GrafanaQuerying,
                thresholds: Thresholds = .default,
                bucketPrefix: String? = nil,
                bucketId: String? = nil,
                format: GrafanaQueryFormat? = nil,
                fields: GrafanaFieldMapping? = nil,
                isCustomQuery: Bool = false,
                lookbackDays: Int = GrafanaProvider.defaultLookbackDays,
                staleNoteAge: TimeInterval = GrafanaProvider.defaultStaleNoteAge,
                sourceLabel: String = "grafana") {
        self.meterID = meterID
        self.client = client
        self.thresholds = thresholds
        self.bucketPrefix = bucketPrefix
        self.bucketId = bucketId
        self.format = format
        self.fields = fields
        self.isCustomQuery = isCustomQuery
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
            format: format,
            fields: fields,
            isCustomQuery: isCustomQuery,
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

        let trimmedSql = src.rawSql?.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedExpr = src.expr?.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveSql = (trimmedSql?.isEmpty == false) ? trimmedSql : nil
        let effectiveExpr = (trimmedExpr?.isEmpty == false) ? trimmedExpr : nil

        if effectiveSql != nil && effectiveExpr != nil {
            return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" cannot set both Grafana source.rawSql and source.expr")
        }

        let isCustomQuery = effectiveSql != nil || effectiveExpr != nil
        let prefix = src.bucketPrefix?.trimmingCharacters(in: .whitespacesAndNewlines)
        let exactID = src.bucketId?.trimmingCharacters(in: .whitespacesAndNewlines)

        let resolvedTable: String
        if !isCustomQuery {
            guard !(prefix ?? "").isEmpty || !(exactID ?? "").isEmpty else {
                return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" must set Grafana source.rawSql, source.expr, source.bucketPrefix, or source.bucketId")
            }
            let table = src.table?.trimmingCharacters(in: .whitespacesAndNewlines)
            resolvedTable = (table?.isEmpty == false) ? table! : HTTPGrafanaClient.defaultTable
            guard isSafeSQLIdentifier(resolvedTable) else {
                return InvalidMeterProvider(meterID: meter.id, message: "Meter \"\(meter.id.rawValue)\" has an invalid Grafana source.table")
            }
        } else {
            resolvedTable = HTTPGrafanaClient.defaultTable
        }

        let resolvedType = HTTPGrafanaClient.resolveDatasourceType(
            src.datasourceType,
            isExpr: effectiveExpr != nil && effectiveSql == nil
        )
        let resolvedFormat = src.format ?? (effectiveExpr != nil ? .timeSeries : .table)
        let timeout = src.timeoutSeconds ?? 20
        let client = context.coalescedGrafanaClient(
            baseURL: rawURL,
            datasourceUid: uid,
            datasourceType: resolvedType,
            table: resolvedTable,
            rawSql: effectiveSql,
            expr: effectiveExpr,
            format: resolvedFormat,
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
            format: resolvedFormat,
            fields: src.grafanaFields,
            isCustomQuery: isCustomQuery,
            lookbackDays: src.lookbackDays ?? Self.defaultLookbackDays,
            staleNoteAge: staleAge,
            sourceLabel: src.sourceLabel ?? "grafana"
        )
    }
}
