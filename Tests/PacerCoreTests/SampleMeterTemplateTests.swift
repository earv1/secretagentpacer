import XCTest
@testable import PacerCore

final class SampleMeterTemplateTests: XCTestCase {
    private let fixedNow = Date(timeIntervalSince1970: 1_800_000_000)

    func testPayloadParsesCleanlyWithPacerPayload() throws {
        let data = try SampleMeterTemplate.payloadJSON(now: fixedNow)
        let snapshot = try PacerPayload.parse(
            data,
            meterID: SampleMeterTemplate.meterID,
            defaultSource: "file",
            now: fixedNow
        )

        XCTAssertEqual(snapshot.meterID, SampleMeterTemplate.meterID)
        XCTAssertEqual(snapshot.usedPercent, 42.0, accuracy: 0.001)
        XCTAssertEqual(snapshot.windowSeconds, 604_800)
        let resetsAt = try XCTUnwrap(snapshot.resetsAt)
        XCTAssertEqual(resetsAt.timeIntervalSince(fixedNow), 3.5 * 86_400, accuracy: 1.0)
        XCTAssertTrue(snapshot.detail?.contains("usedPercent") == true)
        XCTAssertEqual(snapshot.others.count, 1)
        XCTAssertEqual(snapshot.others.first?.label, "5h")
        XCTAssertEqual(snapshot.historicalSamples.count, 10)
        let firstTS = try XCTUnwrap(snapshot.historicalSamples.first?.timestamp)
        let lastTS = try XCTUnwrap(snapshot.historicalSamples.last?.timestamp)
        XCTAssertEqual(fixedNow.timeIntervalSince(firstTS), 36 * 3600, accuracy: 1.0)
        XCTAssertEqual(fixedNow.timeIntervalSince(lastTS), 0, accuracy: 1.0)
    }

    func testUpsertValidatesAndIsIdempotent() {
        let base = PacerConfig.defaultConfig(sandboxed: true).withDemoMode(true)
        let once = SampleMeterTemplate.upsertingSampleMeter(into: base)
        XCTAssertFalse(once.isDemoMode)
        XCTAssertEqual(once.meters.count, 1)
        XCTAssertEqual(once.meters[0].id, "sample")
        XCTAssertEqual(once.meters[0].name, "Sample File Meter")
        XCTAssertTrue(once.meters[0].isEnabled)
        XCTAssertEqual(once.meters[0].source.type, .file)
        XCTAssertEqual(once.meters[0].source.path, "feeds/sample-meter.json")
        XCTAssertTrue(once.validate(sandboxed: false).isEmpty)
        XCTAssertTrue(once.validate(sandboxed: true).isEmpty)
        XCTAssertEqual(OnboardingState(config: once), .configured)

        // Calling again with a disabled or modified sample meter should replace in place, not duplicate.
        let modified = once.withMeterEnabled(false, id: SampleMeterTemplate.meterID)
        let twice = SampleMeterTemplate.upsertingSampleMeter(into: modified)
        XCTAssertEqual(twice.meters.count, 1)
        XCTAssertEqual(twice, once)
    }

    func testUpsertPreservesOtherMeters() {
        let existing = MeterConfig(
            id: "custom",
            name: "Custom",
            enabled: true,
            source: MeterSourceConfig(type: .file, path: "feeds/custom.json")
        )
        let base = PacerConfig(demoMode: true, meters: [existing])
        let updated = SampleMeterTemplate.upsertingSampleMeter(into: base)
        XCTAssertFalse(updated.isDemoMode)
        XCTAssertEqual(updated.meters.map(\.id), ["custom", "sample"])
        XCTAssertTrue(updated.validate(sandboxed: true).isEmpty)
    }

    func testFileProviderReadsGeneratedSampleFeed() async throws {
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("sap-sample-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let feedURL = tmp.appendingPathComponent(SampleMeterTemplate.relativeFeedPath)
        try FileManager.default.createDirectory(at: feedURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try SampleMeterTemplate.payloadJSON(now: fixedNow).write(to: feedURL, options: .atomic)

        let ctx = ProviderFactoryContext(configBaseDir: tmp, sandboxed: true, thresholds: .default)
        let provider = FileProvider.make(for: SampleMeterTemplate.meterConfig, context: ctx)
        let snapshot = try await provider.fetch(now: fixedNow)
        XCTAssertEqual(snapshot.usedPercent, 42.0, accuracy: 0.001)
        XCTAssertEqual(snapshot.historicalSamples.count, 10)
    }
}
