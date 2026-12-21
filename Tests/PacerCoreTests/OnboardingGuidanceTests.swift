import XCTest
@testable import PacerCore

final class OnboardingGuidanceTests: XCTestCase {
    private func meter(_ id: String, enabled: Bool) -> MeterConfig {
        MeterConfig(id: MeterID(id), name: id, enabled: enabled, source: MeterSourceConfig(type: .claude))
    }

    func testNoMetersConfigured() {
        let state = OnboardingState(config: PacerConfig(meters: []))
        XCTAssertEqual(state, .noMetersConfigured)
        XCTAssertTrue(state.needsOnboarding)
    }

    func testAllMetersDisabled() {
        let config = PacerConfig(meters: [meter("a", enabled: false), meter("b", enabled: false)])
        XCTAssertEqual(OnboardingState(config: config), .allMetersDisabled(disabledCount: 2))
    }

    func testDemoModeWinsOverMeters() {
        XCTAssertEqual(OnboardingState(config: PacerConfig(demoMode: true, meters: [])), .demoMode)
        XCTAssertEqual(OnboardingState(config: PacerConfig(demoMode: true, meters: [meter("a", enabled: true)])), .demoMode)
    }

    func testConfiguredWithOneActiveMeter() {
        let config = PacerConfig(meters: [meter("a", enabled: false), meter("b", enabled: true)])
        let state = OnboardingState(config: config)
        XCTAssertEqual(state, .configured)
        XCTAssertFalse(state.needsOnboarding)
        XCTAssertNil(OnboardingGuidance.make(for: state, sandboxed: false))
    }

    func testWidgetDisabledIsNotOnboarding() {
        XCTAssertEqual(OnboardingState(config: PacerConfig(enabled: false, meters: [])), .configured)
    }

    func testNoMetersCopyDirectVsSandboxed() throws {
        let direct = try XCTUnwrap(OnboardingGuidance.make(for: .noMetersConfigured, sandboxed: false))
        let sandboxed = try XCTUnwrap(OnboardingGuidance.make(for: .noMetersConfigured, sandboxed: true))
        XCTAssertEqual(direct.steps.count, 3)
        XCTAssertEqual(sandboxed.steps.count, 3)
        XCTAssertEqual(direct.primaryActionLabel, "Copy Agent Setup Prompt")
        XCTAssertEqual(direct.menuBarLabel, "Setup")
        XCTAssertTrue(direct.steps[0].contains("Copy Agent Setup Prompt"))
        XCTAssertTrue(direct.steps[1].contains("Create Sample File Meter"))
        XCTAssertTrue(direct.steps[1].contains("open config.json"))
        XCTAssertTrue(sandboxed.steps[1].contains("Create Sample File Meter"))
        XCTAssertTrue(sandboxed.steps[1].contains("choose a config folder"))
        XCTAssertTrue(direct.steps[2].contains("Try Demo Mode"))
        XCTAssertTrue(sandboxed.steps[2].contains("Try Demo Mode"))
        XCTAssertNotEqual(direct.steps, sandboxed.steps)
    }

    func testAllDisabledCopyPluralisation() throws {
        let one = try XCTUnwrap(OnboardingGuidance.make(for: .allMetersDisabled(disabledCount: 1), sandboxed: false))
        let many = try XCTUnwrap(OnboardingGuidance.make(for: .allMetersDisabled(disabledCount: 3), sandboxed: true))
        XCTAssertEqual(one.subtitle, "1 meter is configured but switched off.")
        XCTAssertEqual(many.subtitle, "3 meters are configured but switched off.")
        XCTAssertTrue(one.steps[0].contains("enable"))
        XCTAssertTrue(one.steps[1].contains("Copy Agent Setup Prompt"))
    }

    func testDemoModeCopyHighlightsAgentPromptAndExit() throws {
        let direct = try XCTUnwrap(OnboardingGuidance.make(for: .demoMode, sandboxed: false))
        let sandboxed = try XCTUnwrap(OnboardingGuidance.make(for: .demoMode, sandboxed: true))
        XCTAssertEqual(direct.title, "Demo Mode — sample data shown")
        XCTAssertEqual(sandboxed.title, "Demo Mode — sample data shown")
        XCTAssertEqual(direct.primaryActionLabel, "Copy Agent Setup Prompt")
        XCTAssertEqual(direct.menuBarLabel, "Demo")
        XCTAssertTrue(direct.steps.contains { $0.contains("Copy Agent Setup Prompt") })
        XCTAssertTrue(sandboxed.steps.contains { $0.contains("Copy Agent Setup Prompt") })
        XCTAssertTrue(direct.steps.contains { $0.contains("Exit Demo Mode") })
        XCTAssertTrue(sandboxed.steps.contains { $0.contains("Exit Demo Mode") })
        XCTAssertTrue(direct.steps.contains { $0.contains("Open Config File") })
        XCTAssertTrue(sandboxed.steps.contains { $0.contains("Choose Config Folder") })
        XCTAssertNotEqual(direct.steps, sandboxed.steps)
    }
}
