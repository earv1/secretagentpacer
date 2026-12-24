import XCTest
@testable import PacerCore

final class PacerConfigTests: XCTestCase {
    func testDefaultConfigDirectAndSandboxed() {
        for sandboxed in [false, true] {
            let cfg = PacerConfig.defaultConfig(sandboxed: sandboxed)
            XCTAssertTrue(cfg.isEnabled)
            XCTAssertFalse(cfg.isDemoMode, "sandboxed=\(sandboxed) should default to onboarding (demoMode=false)")
            XCTAssertTrue(cfg.meters.isEmpty, "sandboxed=\(sandboxed) should start with no meters")
            XCTAssertTrue(cfg.effectiveMeters.isEmpty)
            XCTAssertEqual(OnboardingState(config: cfg), .noMetersConfigured)
            XCTAssertEqual(cfg.resolvedThresholds.redProjected, 100)
            XCTAssertTrue(cfg.validate(sandboxed: sandboxed).isEmpty)
        }
    }

    func testRejectsForbiddenSecretKeyNames() {
        let payloads = [
            #"{"version":1,"apiKey":"not-even-a-token","meters":[]}"#,
            #"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","headers":{"Authorization":"foo"}}}]}"#,
            #"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","auth":{"token":"abc"}}}]}"#,
            #"{"version":1,"client_secret":"xyz","meters":[]}"#,
        ]
        for json in payloads {
            XCTAssertThrowsError(try PacerConfig.parse(data: Data(json.utf8))) { err in
                guard case ConfigError.secretNotAllowed = err else {
                    return XCTFail("Expected secretNotAllowed for \(json), got \(err)")
                }
            }
        }
    }

    func testRejectsInlineTokenValuesIncludingJWTAndGrafana() {
        let fakeJWT = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signature123"
        let payloads = [
            #"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","body":"sk-proj-1234567890"}}]}"#,
            #"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","body":"glsa_abcdefghijklmnop"}}]}"#,
            #"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","body":"Bearer mysecrettoken"}}]}"#,
            #"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","body":"\#(fakeJWT)"}}]}"#,
        ]
        for json in payloads {
            XCTAssertThrowsError(try PacerConfig.parse(data: Data(json.utf8))) { err in
                guard case ConfigError.secretNotAllowed = err else {
                    return XCTFail("Expected secretNotAllowed for \(json), got \(err)")
                }
            }
        }
    }

    func testAllowsSafeIndirectAuthConfig() throws {
        let json = """
        {
          "version": 1,
          "enabled": true,
          "demoMode": false,
          "meters": [
            {
              "id": "openrouter",
              "name": "OpenRouter",
              "source": {
                "type": "http",
                "url": "https://openrouter.ai/api/v1/auth/key",
                "auth": {
                  "header": "Authorization",
                  "prefix": "Bearer ",
                  "tokenFile": "~/.config/secretagentpacer/tokens/openrouter"
                },
                "extract": {
                  "used": "data.usage",
                  "limit": "data.limit",
                  "fixedWindowSeconds": 2592000
                }
              }
            }
          ]
        }
        """
        let cfg = try PacerConfig.parse(data: Data(json.utf8))
        XCTAssertTrue(cfg.validate(sandboxed: false).isEmpty)
        XCTAssertTrue(cfg.validate(sandboxed: true).isEmpty)
        XCTAssertEqual(cfg.meters.first?.source.auth?.tokenFile, "~/.config/secretagentpacer/tokens/openrouter")
    }

    func testSandboxValidationRejectsDirectOnlySources() throws {
        let cfg = PacerConfig(meters: [
            MeterConfig(id: "c", name: "Claude", source: MeterSourceConfig(type: .claude)),
            MeterConfig(id: "cmd", name: "CLI", source: MeterSourceConfig(type: .command, command: ["/bin/echo", "{}"])),
            MeterConfig(id: "scr", name: "BadScript", source: MeterSourceConfig(type: .script, script: "../escape.sh")),
        ])
        let issues = cfg.validate(sandboxed: true)
        XCTAssertEqual(issues.count, 3)
    }

    func testSchemaIsValidJSON() throws {
        let data = Data(PacerConfig.jsonSchema().utf8)
        let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        XCTAssertNotNil(obj?["$schema"])
        XCTAssertNotNil(obj?["$defs"])
    }

    func testRoundTripSaveAndLoad() throws {
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("sap-cfg-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let url = tmp.appendingPathComponent("config.json")
        let cfg = PacerConfig(meters: [
            MeterConfig(id: .claude, name: "Claude", enabled: true, source: MeterSourceConfig(type: .claude)),
            MeterConfig(id: .codex, name: "ChatGPT (Codex)", enabled: true, source: MeterSourceConfig(type: .codex)),
        ]).withMeterEnabled(false, id: .claude)
        try cfg.save(to: url)
        let loaded = try PacerConfig.load(from: url)
        XCTAssertEqual(loaded, cfg)
        XCTAssertEqual(loaded.effectiveMeters.map(\.id), [.codex])
    }

    func testGrafanaConfigValidationAndSandboxCompatibility() throws {
        let validJSON = """
        {
          "version": 1,
          "enabled": true,
          "demoMode": false,
          "meters": [
            {
              "id": "codex",
              "name": "Codex",
              "source": {
                "type": "grafana",
                "url": "https://grafana.example.com",
                "datasourceUid": "metrics-tsdb",
                "table": "public.quota_snapshots",
                "bucketPrefix": "codex-",
                "lookbackDays": 8,
                "auth": {
                  "tokenFile": "~/.config/secretagentpacer/tokens/grafana"
                }
              }
            }
          ]
        }
        """
        let valid = try PacerConfig.parse(data: Data(validJSON.utf8))
        XCTAssertTrue(valid.validate(sandboxed: false).isEmpty)
        XCTAssertTrue(valid.validate(sandboxed: true).isEmpty)

        let invalid = PacerConfig(meters: [
            MeterConfig(
                id: "bad-grafana",
                name: "Bad Grafana",
                source: MeterSourceConfig(
                    type: .grafana,
                    url: "https://grafana.example.com",
                    datasourceUid: "",
                    table: "quota_snapshots; DROP TABLE users",
                    lookbackDays: 99
                )
            ),
        ])
        let issues = invalid.validate(sandboxed: false)
        XCTAssertEqual(issues.count, 4)
    }

    func testGenericGrafanaConfigValidationAndSecretRejection() throws {
        let genericJSON = """
        {
          "version": 1,
          "enabled": true,
          "demoMode": false,
          "meters": [
            {
              "id": "sql-budget",
              "name": "SQL API Budget",
              "source": {
                "type": "grafana",
                "url": "https://grafana.example.com",
                "datasourceUid": "pg-main",
                "datasourceType": "postgres",
                "rawSql": "SELECT sampled_at, service, pct_used, resets_at FROM api_quotas WHERE sampled_at >= '${from}' ORDER BY sampled_at ASC",
                "format": "table",
                "grafanaFields": {
                  "timestampColumn": "sampled_at",
                  "valueColumn": "pct_used",
                  "valueKind": "usedPercent",
                  "resetTimeColumn": "resets_at",
                  "labelColumn": "service",
                  "filterColumn": "service",
                  "filterValue": "llm-gateway",
                  "fixedWindowSeconds": 604800
                },
                "auth": {
                  "tokenFile": "~/.config/secretagentpacer/tokens/grafana"
                }
              }
            },
            {
              "id": "prom-quota",
              "name": "Prometheus Quota",
              "source": {
                "type": "grafana",
                "url": "https://grafana.example.com",
                "datasourceUid": "prom-main",
                "datasourceType": "prometheus",
                "expr": "llm_quota_remaining_percent{env=\\"prod\\"}",
                "format": "time_series",
                "grafanaFields": {
                  "valueKind": "remainingPercent",
                  "metricLabels": { "provider": "anthropic" },
                  "windowKindColumn": "window",
                  "fixedWindowSeconds": 604800
                },
                "auth": {
                  "keychainAccount": "grafana-sa-token"
                }
              }
            }
          ]
        }
        """
        let cfg = try PacerConfig.parse(data: Data(genericJSON.utf8))
        XCTAssertTrue(cfg.validate(sandboxed: false).isEmpty)
        XCTAssertTrue(cfg.validate(sandboxed: true).isEmpty)
        XCTAssertEqual(cfg.meters[0].source.grafanaFields?.valueKind, .usedPercent)
        XCTAssertEqual(cfg.meters[1].source.format, .timeSeries)
        XCTAssertEqual(cfg.meters[1].source.grafanaFields?.metricLabels?["provider"], "anthropic")

        // Reject both rawSql and expr on the same meter, and non-positive fixedWindowSeconds.
        let conflicting = PacerConfig(meters: [
            MeterConfig(
                id: "conflict",
                name: "Conflict",
                source: MeterSourceConfig(
                    type: .grafana,
                    url: "https://grafana.example.com",
                    datasourceUid: "ds-1",
                    rawSql: "SELECT 1",
                    expr: "up",
                    grafanaFields: GrafanaFieldMapping(fixedWindowSeconds: 0)
                )
            ),
        ])
        let issues = conflicting.validate(sandboxed: false)
        XCTAssertEqual(issues.count, 2)

        // Still strictly rejects inline Grafana service account tokens inside custom query fields.
        let inlineSecretPayloads = [
            #"{"version":1,"meters":[{"id":"g","name":"G","source":{"type":"grafana","url":"https://grafana.example.com","datasourceUid":"ds","rawSql":"glsa_abcdefghijklmnop1234"}}]}"#,
            #"{"version":1,"meters":[{"id":"g","name":"G","source":{"type":"grafana","url":"https://grafana.example.com","datasourceUid":"ds","expr":"Bearer supersecrettoken"}}]}"#,
        ]
        for json in inlineSecretPayloads {
            XCTAssertThrowsError(try PacerConfig.parse(data: Data(json.utf8))) { err in
                guard case ConfigError.secretNotAllowed = err else {
                    return XCTFail("Expected secretNotAllowed for \(json), got \(err)")
                }
            }
        }
    }

    func testUsageHistoryURLResolutionForDefaultAndCustomConfigs() {
        let home = URL(fileURLWithPath: "/Users/earv1", isDirectory: true)
        let defaultHistory = home
            .appendingPathComponent("Library/Application Support/SecretAgentPacer", isDirectory: true)
            .appendingPathComponent("history.json")
        let standardDefaultConfig = PacerConfig.standardDefaultURL(sandboxed: false, home: home)

        // 1. Default config (no override) -> default history URL
        let defaultResolved = PacerConfig.cliConfigURL(
            arguments: ["SecretAgentPacer"],
            sandboxed: false,
            environment: [:],
            home: home
        )
        XCTAssertEqual(
            UsageHistoryStore.url(
                forConfigURL: defaultResolved,
                sandboxed: false,
                home: home,
                defaultHistoryURL: defaultHistory
            ),
            defaultHistory
        )

        // 2. Custom --config flag -> isolated next to custom config
        let cliResolved = PacerConfig.cliConfigURL(
            arguments: ["SecretAgentPacer", "--config", "~/.config/secretagentpacer-test/config.json"],
            sandboxed: false,
            environment: [:],
            home: home
        )
        XCTAssertEqual(
            UsageHistoryStore.url(
                forConfigURL: cliResolved,
                sandboxed: false,
                home: home,
                defaultHistoryURL: defaultHistory
            ),
            home.appendingPathComponent(".config/secretagentpacer-test/history.json")
        )

        // 3. Custom SECRETAGENTPACER_CONFIG env var -> isolated next to custom config
        let envResolved = PacerConfig.cliConfigURL(
            arguments: ["SecretAgentPacer"],
            sandboxed: false,
            environment: [PacerConfig.configEnvVar: "~/alt-pacer/custom.json"],
            home: home
        )
        XCTAssertEqual(
            UsageHistoryStore.url(
                forConfigURL: envResolved,
                sandboxed: false,
                home: home,
                defaultHistoryURL: defaultHistory
            ),
            home.appendingPathComponent("alt-pacer/history.json")
        )

        // 4. Custom --config equal to default config path -> keeps default history URL
        let equalCLIResolved = PacerConfig.cliConfigURL(
            arguments: ["SecretAgentPacer", "--config", standardDefaultConfig.path],
            sandboxed: false,
            environment: [:],
            home: home
        )
        XCTAssertEqual(
            UsageHistoryStore.url(
                forConfigURL: equalCLIResolved,
                sandboxed: false,
                home: home,
                defaultHistoryURL: defaultHistory
            ),
            defaultHistory
        )

        // 5. Lexically equivalent custom path equal to default -> keeps default history URL
        let equivalentConfig = URL(fileURLWithPath: "/Users/earv1/.config/secretagentpacer/./sub/../config.json")
        XCTAssertEqual(
            UsageHistoryStore.url(
                forConfigURL: equivalentConfig,
                sandboxed: false,
                home: home,
                defaultHistoryURL: defaultHistory
            ),
            defaultHistory
        )

        // 6. Sandboxed build always keeps default history URL even with a custom config URL
        XCTAssertEqual(
            UsageHistoryStore.url(
                forConfigURL: cliResolved,
                sandboxed: true,
                home: home,
                defaultHistoryURL: defaultHistory
            ),
            defaultHistory
        )
    }
}
