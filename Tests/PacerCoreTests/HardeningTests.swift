import XCTest
@testable import PacerCore

final class HardeningTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    // MARK: windowSeconds clamping

    func testPayloadDropsHugeAndOverlongWindowSeconds() throws {
        for window in ["1e300", "999999999999", "31622401"] {
            let json = "{\"usedPercent\": 10, \"windowSeconds\": \(window)}"
            let snap = try PacerPayload.parse(Data(json.utf8), meterID: "m", defaultSource: "file", now: now)
            XCTAssertNil(snap.windowSeconds, "windowSeconds \(window) should be dropped")
        }
        let ok = try PacerPayload.parse(Data(#"{"usedPercent": 10, "windowSeconds": 604800}"#.utf8), meterID: "m", defaultSource: "file", now: now)
        XCTAssertEqual(ok.windowSeconds, 604_800)
    }

    func testWindowSecondsLimitValidated() {
        XCTAssertNil(WindowSecondsLimit.validated(nil))
        XCTAssertNil(WindowSecondsLimit.validated(0))
        XCTAssertNil(WindowSecondsLimit.validated(-5))
        XCTAssertNil(WindowSecondsLimit.validated(.infinity))
        XCTAssertNil(WindowSecondsLimit.validated(.nan))
        XCTAssertNil(WindowSecondsLimit.validated(1e300))
        XCTAssertEqual(WindowSecondsLimit.validated(366 * 86_400), 366 * 86_400)
    }

    func testHTTPExtractClampsHugeFixedWindow() throws {
        let extract = HTTPExtractConfig(usedPercent: "$.used", fixedWindowSeconds: 1e300)
        let snap = try HTTPProvider.parseExtracted(data: Data(#"{"used": 5}"#.utf8), extract: extract, meterID: "m", sourceLabel: "http", now: now)
        XCTAssertNil(snap.windowSeconds)
    }

    func testUsageHistoryIgnoresHugeWindow() {
        let store = UsageHistoryStore(fileURL: nil)
        let snap = UsageSnapshot(meterID: "m", usedPercent: 10, windowSeconds: 1e300, resetsAt: now.addingTimeInterval(3600),
                                 detail: nil, source: "t", observedAt: now, fetchedAt: now, others: [])
        store.record(snap, now: now)
        XCTAssertNil(store.storedHistory(for: "m"))
    }

    // MARK: Secret guard

    private func configJSON(source: String, name: String = "M") -> Data {
        Data(#"{"version":1,"meters":[{"id":"m","name":"\#(name)","source":\#(source)}]}"#.utf8)
    }

    private func assertRejected(_ data: Data, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertThrowsError(try PacerConfig.parse(data: data), file: file, line: line) { err in
            guard case ConfigError.secretNotAllowed = err else {
                return XCTFail("Expected secretNotAllowed, got \(err)", file: file, line: line)
            }
        }
    }

    func testRejectsURLCredentialsAndSecretQueryParameters() {
        let urls = [
            "https://user:pass@example.com/usage",
            "https://user@example.com/usage",
            "https://example.com/usage?api_key=abc",
            "https://example.com/usage?x=1&access_token=abc",
            "https://example.com/usage?Token=abc",
            "https://example.com/usage?client_secret=abc",
        ]
        for url in urls {
            assertRejected(configJSON(source: #"{"type":"http","url":"\#(url)"}"#))
        }
        XCTAssertNoThrow(try PacerConfig.parse(data: configJSON(source: #"{"type":"http","url":"https://example.com/usage?window=7d"}"#)))
    }

    func testRejectsSecretCustomHeaders() {
        for header in ["X-Api-Key", "X-Auth", "X-Token", "My-Secret", "Authorization"] {
            assertRejected(configJSON(source: #"{"type":"http","url":"https://example.com","headers":{"\#(header)":"abc123"}}"#))
        }
        XCTAssertNoThrow(try PacerConfig.parse(data: configJSON(source: #"{"type":"http","url":"https://example.com","headers":{"Accept":"application/json","X-Team":"core"}}"#)))
    }

    func testBasicPlanMeterNameIsNotRejected() throws {
        let cfg = try PacerConfig.parse(data: configJSON(source: #"{"type":"file","path":"feeds/a.json"}"#, name: "Basic plan"))
        XCTAssertEqual(cfg.meters.first?.name, "Basic plan")
        XCTAssertFalse(PacerConfig.looksLikeInlineSecret("Basic plan usage this month"))
        XCTAssertFalse(PacerConfig.looksLikeInlineSecret("Bearer of bad news"))
    }

    func testRealBearerAndBasicSecretsStillRejected() {
        XCTAssertTrue(PacerConfig.looksLikeInlineSecret("Bearer supersecrettoken"))
        XCTAssertTrue(PacerConfig.looksLikeInlineSecret("Basic dXNlcjpwYXNzd29yZDEyMzQ="))
        assertRejected(configJSON(source: #"{"type":"file","path":"feeds/a.json"}"#, name: "Bearer abcdefghijklmnopqrstuvwx"))
    }

    // MARK: Agent setup prompt

    func testAgentPromptExcludesGrafana() {
        for sandboxed in [true, false] {
            let prompt = AgentPrompt.render(sandboxed: sandboxed, configPath: "/tmp/config.json")
            XCTAssertFalse(prompt.lowercased().contains("grafana"), "sandboxed=\(sandboxed)")
        }
    }

    func testSandboxedAgentPromptRecommendsTokenFile() {
        let prompt = AgentPrompt.render(sandboxed: true, configPath: "/tmp/config.json")
        XCTAssertTrue(prompt.contains("tokenFile"))
        XCTAssertTrue(prompt.contains("do NOT use `security add-generic-password`"))
        XCTAssertFalse(prompt.contains("-w <token>"))
    }

    // MARK: Redirect credential stripping

    func testCrossHostRedirectStripsCredentialHeaders() {
        var req = URLRequest(url: URL(string: "https://evil.example.net/x")!)
        req.setValue("Bearer abc", forHTTPHeaderField: "Authorization")
        req.setValue("abc", forHTTPHeaderField: "X-Api-Key")
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        let out = RedirectCredentialStripper.sanitizedRedirect(req, from: URL(string: "https://api.example.com/usage"))
        XCTAssertNil(out.value(forHTTPHeaderField: "Authorization"))
        XCTAssertNil(out.value(forHTTPHeaderField: "X-Api-Key"))
        XCTAssertEqual(out.value(forHTTPHeaderField: "Accept"), "application/json")
    }

    func testSameHostRedirectKeepsCredentialHeaders() {
        var req = URLRequest(url: URL(string: "https://api.example.com/v2/usage")!)
        req.setValue("Bearer abc", forHTTPHeaderField: "Authorization")
        let out = RedirectCredentialStripper.sanitizedRedirect(req, from: URL(string: "https://API.example.com/usage"))
        XCTAssertEqual(out.value(forHTTPHeaderField: "Authorization"), "Bearer abc")
    }
}
