import XCTest
@testable import PacerCore

private struct MockHTTPTransport: HTTPTransport {
    let handler: @Sendable (URLRequest) throws -> (Data, Int)
    func send(_ req: URLRequest) async throws -> (Data, Int) {
        try handler(req)
    }
}

private struct MockProcessRunner: ProcessRunning {
    let handler: @Sendable ([String], TimeInterval) throws -> ProcessResult
    func run(executable: String, arguments: [String], timeout: TimeInterval) async throws -> ProcessResult {
        try handler([executable] + arguments, timeout)
    }
}

private actor CountingProvider: UsageProvider {
    let meterID: MeterID
    private(set) var calls = 0
    let result: Result<UsageSnapshot, Error>

    init(meterID: MeterID, result: Result<UsageSnapshot, Error>) {
        self.meterID = meterID
        self.result = result
    }

    func fetch(now: Date) async throws -> UsageSnapshot {
        calls += 1
        return try result.get()
    }
}

final class PacerPayloadAndProvidersTests: XCTestCase {
    func testUniversalPayloadParsesUsedPercentRemainingAndRatio() throws {
        let now = Date(timeIntervalSince1970: 1_800_000_000)

        let directJSON = """
        {
          "usedPercent": 42.5,
          "windowSeconds": 604800,
          "resetsAt": "2027-01-20T00:00:00Z",
          "detail": "Pro Weekly",
          "others": [
            { "label": "5h", "remainingPercent": 80 }
          ],
          "history": [
            { "timestamp": 1799990000, "usedPercent": 35.0 },
            { "timestamp": 1799995000, "remainingPercent": 60.0 }
          ]
        }
        """
        let snap1 = try PacerPayload.parse(Data(directJSON.utf8), meterID: "m1", defaultSource: "file", now: now)
        XCTAssertEqual(snap1.usedPercent, 42.5, accuracy: 0.001)
        XCTAssertEqual(snap1.windowSeconds, 604_800)
        XCTAssertEqual(snap1.others.first?.usedPercent, 20.0)
        XCTAssertEqual(snap1.historicalSamples.count, 2)
        XCTAssertEqual(snap1.historicalSamples[1].usedPercent, 40.0, accuracy: 0.001)

        let ratioJSON = #"{"used": 37.5, "limit": 150, "windowSeconds": 86400}"#
        let snap2 = try PacerPayload.parse(Data(ratioJSON.utf8), meterID: "m2", defaultSource: "http", now: now)
        XCTAssertEqual(snap2.usedPercent, 25.0, accuracy: 0.001)

        let remJSON = #"{"remainingPercent": 65}"#
        let snap3 = try PacerPayload.parse(Data(remJSON.utf8), meterID: "m3", defaultSource: "cmd", now: now)
        XCTAssertEqual(snap3.usedPercent, 35.0, accuracy: 0.001)
    }

    func testFileProviderReadsPacerPayload() async throws {
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("sap-file-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: tmp) }
        try #"{"usedPercent": 61.2, "windowSeconds": 604800, "detail": "Local feed"}"#.write(to: tmp, atomically: true, encoding: .utf8)

        let provider = FileProvider(meterID: "feed", fileURL: tmp)
        let snap = try await provider.fetch(now: Date())
        XCTAssertEqual(snap.usedPercent, 61.2, accuracy: 0.01)
        XCTAssertEqual(snap.detail, "Local feed")
        XCTAssertEqual(snap.source, "file")
    }

    func testHTTPProviderExtractAndTokenFileAuth() async throws {
        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("sap-http-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let tokenURL = tmpDir.appendingPathComponent("api.token")
        try "secret-value-123\n".write(to: tokenURL, atomically: true, encoding: .utf8)

        let transport = MockHTTPTransport { req in
            XCTAssertEqual(req.value(forHTTPHeaderField: "Authorization"), "Bearer secret-value-123")
            let body = """
            {
              "data": {
                "usage": 45,
                "limit": 100,
                "reset_at": "2027-01-22T00:00:00Z",
                "series": {
                  "times": [1799900000000, 1799903600000],
                  "remaining": [0.70, 0.55]
                }
              }
            }
            """
            return (Data(body.utf8), 200)
        }

        let provider = HTTPProvider(
            meterID: "budget",
            url: URL(string: "https://api.example.com/usage")!,
            auth: HTTPAuthConfig(tokenFile: "api.token"),
            extract: HTTPExtractConfig(
                used: "data.usage",
                limit: "data.limit",
                percentScale: 100,
                fixedWindowSeconds: 604_800,
                resetsAt: "data.reset_at",
                historyTimestamps: "data.series.times",
                historyValues: "data.series.remaining",
                historyValuesAreRemaining: true
            ),
            baseDir: tmpDir,
            transport: transport
        )

        let snap = try await provider.fetch(now: Date(timeIntervalSince1970: 1_799_910_000))
        XCTAssertEqual(snap.usedPercent, 45.0, accuracy: 0.01)
        XCTAssertEqual(snap.windowSeconds, 604_800)
        XCTAssertEqual(snap.historicalSamples.count, 2)
        XCTAssertEqual(snap.historicalSamples[0].usedPercent, 30.0, accuracy: 0.01)
        XCTAssertEqual(snap.historicalSamples[1].usedPercent, 45.0, accuracy: 0.01)
    }

    func testCommandProviderParsesStdoutAndBlocksInSandbox() async throws {
        let runner = MockProcessRunner { argv, _ in
            XCTAssertEqual(argv, ["/usr/local/bin/my-quota", "--json"])
            return ProcessResult(
                exitCode: 0,
                stdout: Data(#"{"usedPercent": 28, "windowSeconds": 18000}"#.utf8),
                stderr: Data(),
                timedOut: false
            )
        }
        let direct = CommandProvider(meterID: "cli", command: ["/usr/local/bin/my-quota", "--json"], runner: runner, sandboxed: false)
        let snap = try await direct.fetch(now: Date())
        XCTAssertEqual(snap.usedPercent, 28, accuracy: 0.01)

        let sandboxed = CommandProvider(meterID: "cli", command: ["/usr/local/bin/my-quota"], runner: runner, sandboxed: true)
        do {
            _ = try await sandboxed.fetch(now: Date())
            XCTFail("Expected sandbox error")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("Direct build"))
        }
    }

    func testDemoProviderGeneratesRich30MinuteCurves() async throws {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        for profile in ["onPace", "ahead", "heavy"] {
            let snap = try await DemoProvider(meterID: MeterID(rawValue: "demo-\(profile)"), profile: profile).fetch(now: now)
            XCTAssertEqual(snap.source, "demo")
            XCTAssertEqual(snap.windowSeconds, 604_800)
            XCTAssertGreaterThan(snap.historicalSamples.count, 20)
        }
    }

    @MainActor
    func testMeterStoreSkipsDisabledMetersAndKeepsCachedGraphOnError() async {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let reset = now.addingTimeInterval(300_000)
        let history = UsageHistoryStore(fileURL: nil)
        let cachedSnap = UsageSnapshot(
            meterID: "m1",
            usedPercent: 40,
            windowSeconds: 604_800,
            resetsAt: reset,
            source: "http",
            observedAt: now.addingTimeInterval(-1800),
            fetchedAt: now.addingTimeInterval(-1800)
        )
        history.record(cachedSnap, now: now.addingTimeInterval(-1800))

        let failing = CountingProvider(meterID: "m1", result: .failure(ProviderError("HTTP 503")))
        let disabledMeter = MeterConfig(id: "m2", name: "Disabled", enabled: false, source: MeterSourceConfig(type: .demo))
        let enabledMeter = MeterConfig(id: "m1", name: "Enabled", enabled: true, source: MeterSourceConfig(type: .demo))
        let disabledProvider = CountingProvider(meterID: "m2", result: .success(cachedSnap))

        let cfg = PacerConfig(meters: [enabledMeter, disabledMeter])
        let store = MeterStore(meters: cfg.effectiveMeters, providers: ["m1": failing, "m2": disabledProvider], history: history)

        await store.refreshAll(now: now, force: true)

        let enabledCalls = await failing.calls
        let disabledCalls = await disabledProvider.calls
        XCTAssertEqual(enabledCalls, 1)
        XCTAssertEqual(disabledCalls, 0)
        XCTAssertEqual(store.states["m1"]?.error, "HTTP 503")
        XCTAssertEqual(store.states["m1"]?.snapshot?.usedPercent, 40)
    }

    func testJDoubleHandlesZeroOneAndRejectsBooleans() throws {
        // From JSONSerialization (NSNumber / CFBoolean bridging on Darwin)
        let raw = Data("""
        {
          "zeroInt": 0,
          "oneInt": 1,
          "zeroFloat": 0.0,
          "oneFloat": 1.0,
          "boolTrue": true,
          "boolFalse": false,
          "usedPercent": 0.0,
          "others": [
            { "label": "5h zero", "usedPercent": 0.0 },
            { "label": "5h one", "usedPercent": 1.0 }
          ]
        }
        """.utf8)
        let obj = try J.object(raw, "test")
        XCTAssertEqual(J.double(obj["zeroInt"]), 0)
        XCTAssertEqual(J.double(obj["oneInt"]), 1)
        XCTAssertEqual(J.double(obj["zeroFloat"]), 0)
        XCTAssertEqual(J.double(obj["oneFloat"]), 1)
        XCTAssertNil(J.double(obj["boolTrue"]))
        XCTAssertNil(J.double(obj["boolFalse"]))

        // Native Swift values
        XCTAssertEqual(J.double(0), 0)
        XCTAssertEqual(J.double(1), 1)
        XCTAssertEqual(J.double(0.0), 0)
        XCTAssertEqual(J.double(1.0), 1)
        XCTAssertNil(J.double(true))
        XCTAssertNil(J.double(false))

        // End-to-end PacerPayload parsing with 0% and 1% values
        let snap = try PacerPayload.parse(raw, meterID: "m", defaultSource: "test")
        XCTAssertEqual(snap.usedPercent, 0)
        XCTAssertEqual(snap.others.count, 2)
        XCTAssertEqual(snap.others[0].usedPercent, 0)
        XCTAssertEqual(snap.others[1].usedPercent, 1)
    }

    func testProviderFactorySelectsConsumerForEverySourceTypeAndSupportsCustomRegistration() async throws {
        let factory = ProviderFactory.default
        XCTAssertEqual(factory.registeredTypes(), Set(MeterSourceType.allCases))

        let ctx = ProviderFactoryContext()
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "c", name: "C", source: .init(type: .claude)), context: ctx) is ClaudeProvider)
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "x", name: "X", source: .init(type: .codex)), context: ctx) is CodexProvider)
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "f", name: "F", source: .init(type: .file, path: "/tmp/a.json")), context: ctx) is FileProvider)
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "h", name: "H", source: .init(type: .http, url: "https://example.com")), context: ctx) is HTTPProvider)
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "cmd", name: "Cmd", source: .init(type: .command, command: ["/bin/echo"])), context: ctx) is CommandProvider)
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "s", name: "S", source: .init(type: .script, script: "run.sh")), context: ctx) is UserScriptProvider)
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "g", name: "G", source: .init(type: .grafana, url: "https://grafana.example.com", datasourceUid: "tsdb", bucketPrefix: "codex-")), context: ctx) is GrafanaProvider)
        XCTAssertTrue(factory.makeProvider(for: MeterConfig(id: "d", name: "D", source: .init(type: .demo)), context: ctx) is DemoProvider)

        // Custom builder registration overrides consumer selection cleanly.
        var custom = ProviderFactory.default
        let now = Date()
        let stub = UsageSnapshot(
            meterID: "custom",
            usedPercent: 12,
            windowSeconds: nil,
            resetsAt: nil,
            source: "custom",
            observedAt: now,
            fetchedAt: now
        )
        custom.register(.demo) { meter, _ in
            CountingProvider(meterID: meter.id, result: .success(stub))
        }
        let chosen = custom.makeProvider(for: MeterConfig(id: "custom", name: "Custom", source: .init(type: .demo)), context: ctx)
        let fetched = try await chosen.fetch(now: Date())
        XCTAssertEqual(fetched.source, "custom")
        XCTAssertEqual(fetched.usedPercent, 12)
    }

    func testGrafanaProviderFactoryCoalescesQueriesAndParsesBuckets() async throws {
        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent("sap-grafana-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let tokenURL = tmpDir.appendingPathComponent("grafana.token")
        try "test-grafana-token\n".write(to: tokenURL, atomically: true, encoding: .utf8)

        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let weeklyReset = now.addingTimeInterval(3 * 86_400).timeIntervalSince1970
        let fiveHourReset = now.addingTimeInterval(2 * 3_600).timeIntervalSince1970
        let t1 = now.addingTimeInterval(-3_600).timeIntervalSince1970
        let t2 = now.addingTimeInterval(-300).timeIntervalSince1970

        final class Counter: @unchecked Sendable {
            private let lock = NSLock()
            var count = 0
            func inc() { lock.lock(); count += 1; lock.unlock() }
        }
        let calls = Counter()

        let transport = MockHTTPTransport { req in
            calls.inc()
            XCTAssertEqual(req.url?.absoluteString, "https://grafana.example.com/api/ds/query")
            XCTAssertEqual(req.value(forHTTPHeaderField: "Authorization"), "Bearer test-grafana-token")
            let payload: [String: Any] = [
                "results": [
                    "A": [
                        "frames": [
                            [
                                "schema": [
                                    "fields": [
                                        ["name": "ts_epoch"],
                                        ["name": "bucket_id"],
                                        ["name": "group_name"],
                                        ["name": "window_kind"],
                                        ["name": "remaining_fraction"],
                                        ["name": "reset_epoch"],
                                    ],
                                ],
                                "data": [
                                    "values": [
                                        [t1, t2, t2, t2],
                                        ["codex-weekly", "codex-weekly", "codex-5h", "gemini-weekly"],
                                        ["Codex", "Codex", "Codex", "Gemini"],
                                        ["weekly", "weekly", "5h", "weekly"],
                                        [0.70, 0.55, 0.80, 0.90],
                                        [weeklyReset, weeklyReset, fiveHourReset, weeklyReset],
                                    ],
                                ],
                            ],
                        ],
                    ],
                ],
            ]
            return (try JSONSerialization.data(withJSONObject: payload), 200)
        }

        let meters = [
            MeterConfig(
                id: "codex",
                name: "Codex",
                source: MeterSourceConfig(
                    type: .grafana,
                    url: "https://grafana.example.com/",
                    auth: HTTPAuthConfig(tokenFile: "grafana.token"),
                    datasourceUid: "pi-metrics-tsdb",
                    bucketPrefix: "codex-"
                )
            ),
            MeterConfig(
                id: "gemini",
                name: "Gemini",
                source: MeterSourceConfig(
                    type: .grafana,
                    url: "https://grafana.example.com",
                    auth: HTTPAuthConfig(tokenFile: "grafana.token"),
                    datasourceUid: "pi-metrics-tsdb",
                    bucketPrefix: "gemini-"
                )
            ),
        ]

        let context = ProviderFactoryContext(configBaseDir: tmpDir, transport: transport)
        let providers = ProviderFactory.default.makeProviders(for: meters, context: context)
        let codexSnap = try await providers["codex"]!.fetch(now: now)
        let geminiSnap = try await providers["gemini"]!.fetch(now: now)

        // Both meters point at the same Grafana endpoint/datasource/auth and must coalesce into 1 HTTP call.
        XCTAssertEqual(calls.count, 1)
        XCTAssertEqual(codexSnap.usedPercent, 45.0, accuracy: 0.01)
        XCTAssertEqual(codexSnap.windowSeconds, 604_800)
        XCTAssertEqual(codexSnap.detail, "Codex weekly")
        XCTAssertEqual(codexSnap.others.count, 1)
        XCTAssertEqual(codexSnap.others[0].label, "Codex 5h")
        XCTAssertEqual(codexSnap.others[0].usedPercent, 20.0, accuracy: 0.01)
        XCTAssertEqual(codexSnap.historicalSamples.count, 2)
        XCTAssertEqual(geminiSnap.usedPercent, 10.0, accuracy: 0.01)
        XCTAssertEqual(geminiSnap.detail, "Gemini weekly")
    }
}
