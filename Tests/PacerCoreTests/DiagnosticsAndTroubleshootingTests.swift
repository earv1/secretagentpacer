import XCTest
@testable import PacerCore

final class DiagnosticsAndTroubleshootingTests: XCTestCase {
    func testUiActionCopyTroubleshootingInfoCodableRoundTrip() throws {
        let action: UiAction = .copyTroubleshootingInfo
        let data = try JSONEncoder().encode(action)
        let json = try XCTUnwrap(String(data: data, encoding: .utf8))
        XCTAssertTrue(json.contains("\"copyTroubleshootingInfo\""))
        let decoded = try JSONDecoder().decode(UiAction.self, from: data)
        XCTAssertEqual(decoded, .copyTroubleshootingInfo)
    }

    func testControllerCopyTroubleshootingInfoAndLastStatusRedaction() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("pacer-swift-diag-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let configURL = dir.appendingPathComponent("config.json")
        let rawSecret = "sk-ant-api03-swiftredactiontest1234567890"
        let configJSON = """
        {
          "version": 1,
          "enabled": true,
          "demoMode": false,
          "meters": [
            {
              "id": "secret-http",
              "name": "Secret HTTP",
              "source": {
                "type": "http",
                "url": "https://api.example.com/usage?api_key=\(rawSecret)",
                "headers": { "Authorization": "Bearer \(rawSecret)" }
              }
            }
          ]
        }
        """
        try Data(configJSON.utf8).write(to: configURL)

        let controller = try RustAppController(
            configPath: configURL,
            historyPath: nil,
            scriptsDir: nil,
            appBinaryPath: "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer",
            platform: .macOSDirect,
            loginItemEnabled: false
        )

        let snap = try controller.snapshot()
        let hasMenuItem = snap.menu.items.contains { item in
            if case let .action(action, title, _, _, _, enabled, _) = item {
                return action == .copyTroubleshootingInfo && title == "Copy Troubleshooting Info" && enabled
            }
            return false
        }
        XCTAssertTrue(hasMenuItem, "Menu should include Copy Troubleshooting Info")

        // Verify last-status.json was auto-written next to config.json and redacted
        let lastStatusURL = dir.appendingPathComponent("last-status.json")
        XCTAssertTrue(FileManager.default.fileExists(atPath: lastStatusURL.path))
        let lastStatusRaw = try String(contentsOf: lastStatusURL, encoding: .utf8)
        XCTAssertFalse(lastStatusRaw.contains(rawSecret), "last-status.json must not leak secrets")

        // Trigger CopyTroubleshootingInfo
        let outcome = try controller.handle(action: .copyTroubleshootingInfo)
        var copiedText: String?
        var scheduledClear: Double?
        for effect in outcome.effects {
            switch effect {
            case let .copyToClipboard(text):
                copiedText = text
            case let .scheduleBannerClear(afterSeconds):
                scheduledClear = afterSeconds
            default:
                break
            }
        }

        let markdown = try XCTUnwrap(copiedText)
        XCTAssertTrue(markdown.contains("## Environment"))
        XCTAssertTrue(markdown.contains("## Redacted `config.json`"))
        XCTAssertTrue(markdown.contains("[REDACTED]"))
        XCTAssertFalse(markdown.contains(rawSecret), "Troubleshooting markdown must not leak secrets")
        XCTAssertEqual(scheduledClear, 5.0)
    }

    func testCLIDiagnoseAndDiagnoseJSON() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("pacer-swift-cli-diag-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let configURL = dir.appendingPathComponent("config.json")
        let create = try RustCLI.run(
            args: ["pacer", "--create-sample-meter", "--config", configURL.path],
            appVersion: "0.2.0",
            appBinaryPath: "pacer",
            scriptsDirPath: nil,
            defaultSandboxed: false
        )
        XCTAssertTrue(create.handled)
        XCTAssertEqual(create.exitCode, 0)

        // Instantiate controller once so last-status.json is created
        _ = try RustAppController(
            configPath: configURL,
            historyPath: nil,
            scriptsDir: nil,
            appBinaryPath: "pacer",
            platform: .macOSDirect,
            loginItemEnabled: false
        )

        let diagMD = try RustCLI.run(
            args: ["pacer", "--diagnose", "--config", configURL.path],
            appVersion: "0.2.0",
            appBinaryPath: "pacer",
            scriptsDirPath: nil,
            defaultSandboxed: false
        )
        XCTAssertTrue(diagMD.handled)
        XCTAssertEqual(diagMD.exitCode, 0)
        XCTAssertTrue(diagMD.stdout.contains("## Environment"))
        XCTAssertTrue(diagMD.stdout.contains("## Running App Last Status"))

        let diagJSON = try RustCLI.run(
            args: ["pacer", "--diagnose-json", "--config", configURL.path],
            appVersion: "0.2.0",
            appBinaryPath: "pacer",
            scriptsDirPath: nil,
            defaultSandboxed: false
        )
        XCTAssertTrue(diagJSON.handled)
        XCTAssertEqual(diagJSON.exitCode, 0)
        let parsed = try JSONSerialization.jsonObject(with: Data(diagJSON.stdout.utf8)) as? [String: Any]
        let status = parsed?["status"] as? [String: Any]
        XCTAssertEqual(status?["configExists"] as? Bool, true)
        XCTAssertNotNil(parsed?["guiLastStatus"])
    }
}
