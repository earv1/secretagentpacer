import Foundation

/// Runs a local command/script (Direct build) and parses stdout as a `PacerPayload` JSON object.
public struct CommandProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .command
    public let meterID: MeterID

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        let src = meter.source
        return CommandProvider(
            meterID: meter.id,
            command: src.command ?? [],
            timeoutSeconds: src.timeoutSeconds ?? 20,
            sourceLabel: src.sourceLabel ?? "command",
            runner: context.runner,
            baseDir: context.configBaseDir,
            home: context.home,
            sandboxed: context.sandboxed
        )
    }
    public let command: [String]
    public let timeoutSeconds: TimeInterval
    public let sourceLabel: String
    private let runner: any ProcessRunning
    private let baseDir: URL?
    private let home: URL
    private let sandboxed: Bool

    public init(meterID: MeterID,
                command: [String],
                timeoutSeconds: TimeInterval = 20,
                sourceLabel: String = "command",
                runner: any ProcessRunning = SystemProcessRunner(),
                baseDir: URL? = nil,
                home: URL = FileManager.default.homeDirectoryForCurrentUser,
                sandboxed: Bool = false) {
        self.meterID = meterID
        self.command = command
        self.timeoutSeconds = timeoutSeconds
        self.sourceLabel = sourceLabel
        self.runner = runner
        self.baseDir = baseDir
        self.home = home
        self.sandboxed = sandboxed
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        guard !sandboxed else {
            throw ProviderError("Command sources require the Direct build; in Mac App Store mode use a \"script\" in Application Scripts")
        }
        guard let rawExecutable = command.first?.trimmingCharacters(in: .whitespacesAndNewlines),
              !rawExecutable.isEmpty else {
            throw ProviderError("Meter \"\(meterID.rawValue)\" has an empty command")
        }
        let executable = PacerConfig.expandPath(rawExecutable, relativeTo: baseDir, home: home)
        let args = Array(command.dropFirst()).map { arg in
            arg.hasPrefix("~/") ? PacerConfig.expandPath(arg, home: home) : arg
        }
        let res = try await runner.run(executable: executable, arguments: args, timeout: timeoutSeconds)
        if res.timedOut {
            throw ProviderError("Command for \"\(meterID.rawValue)\" timed out after \(Int(timeoutSeconds))s")
        }
        guard res.exitCode == 0 else {
            let errText = String(decoding: res.stderr, as: UTF8.self)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            let suffix = errText.isEmpty ? "" : ": \(String(errText.prefix(160)))"
            throw ProviderError("Command exited \(res.exitCode)\(suffix)")
        }
        return try PacerPayload.parse(res.stdout, meterID: meterID, defaultSource: sourceLabel, now: now)
    }
}
