import XCTest
@testable import PacerCore

final class PacerConfigTests: XCTestCase {
    func testDefaultConfigDirectAndSandboxed() {
        let direct = PacerConfig.defaultConfig(sandboxed: false)
        XCTAssertTrue(direct.isEnabled)
        XCTAssertFalse(direct.isDemoMode)
        XCTAssertEqual(direct.meters.map(\.id), [.claude, .codex])
        XCTAssertEqual(direct.effectiveMeters.count, 2)
        XCTAssertEqual(direct.resolvedThresholds.redProjected, 100)
        XCTAssertTrue(direct.validate(sandboxed: false).isEmpty)

        let sandbox = PacerConfig.defaultConfig(sandboxed: true)
        XCTAssertTrue(sandbox.isEnabled)
        XCTAssertTrue(sandbox.isDemoMode)
        XCTAssertTrue(sandbox.meters.isEmpty)
        XCTAssertEqual(sandbox.effectiveMeters.count, 3)
        XCTAssertTrue(sandbox.validate(sandboxed: true).isEmpty)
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
        let cfg = PacerConfig.defaultConfig(sandboxed: false).withMeterEnabled(false, id: .claude)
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
}
