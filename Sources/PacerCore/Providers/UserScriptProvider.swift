import Foundation

/// Runs a user-installed executable inside `~/Library/Application Scripts/<bundle-id>/`
/// using Apple's App-Store-approved `NSUserUnixTask` API, and parses stdout as `PacerPayload`.
public struct UserScriptProvider: UsageProvider, ConfigurableProvider {
    public static let sourceType: MeterSourceType = .script
    public let meterID: MeterID

    public static func make(for meter: MeterConfig, context: ProviderFactoryContext) -> any UsageProvider {
        let src = meter.source
        return UserScriptProvider(
            meterID: meter.id,
            scriptName: src.script ?? "",
            arguments: src.arguments ?? [],
            timeoutSeconds: src.timeoutSeconds ?? 20,
            sourceLabel: src.sourceLabel ?? "script"
        )
    }
    public let scriptName: String
    public let arguments: [String]
    public let timeoutSeconds: TimeInterval
    public let sourceLabel: String
    private let scriptsDirectoryOverride: URL?

    public init(meterID: MeterID,
                scriptName: String,
                arguments: [String] = [],
                timeoutSeconds: TimeInterval = 20,
                sourceLabel: String = "script",
                scriptsDirectoryOverride: URL? = nil) {
        self.meterID = meterID
        self.scriptName = scriptName
        self.arguments = arguments
        self.timeoutSeconds = timeoutSeconds
        self.sourceLabel = sourceLabel
        self.scriptsDirectoryOverride = scriptsDirectoryOverride
    }

    public static func defaultScriptsDirectory() -> URL? {
        try? FileManager.default.url(
            for: .applicationScriptsDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: false
        )
    }

    public func fetch(now: Date) async throws -> UsageSnapshot {
        guard !scriptName.isEmpty, !scriptName.contains("/"), !scriptName.contains("..") else {
            throw ProviderError("Invalid script filename \"\(scriptName)\"")
        }
        guard let dir = scriptsDirectoryOverride ?? Self.defaultScriptsDirectory() else {
            throw ProviderError("Application Scripts directory is unavailable")
        }
        let scriptURL = dir.appendingPathComponent(scriptName)
        guard FileManager.default.fileExists(atPath: scriptURL.path) else {
            throw ProviderError("Script \"\(scriptName)\" not found in \(dir.path)")
        }

        let output = try await runUserUnixTask(url: scriptURL, arguments: arguments, timeout: timeoutSeconds)
        return try PacerPayload.parse(output, meterID: meterID, defaultSource: sourceLabel, now: now)
    }

    private func runUserUnixTask(url: URL, arguments: [String], timeout: TimeInterval) async throws -> Data {
        let task: NSUserUnixTask
        do {
            task = try NSUserUnixTask(url: url)
        } catch {
            throw ProviderError("Could not load user script \"\(scriptName)\": \(error.localizedDescription)")
        }

        let outPipe = Pipe()
        let errPipe = Pipe()
        task.standardOutput = outPipe.fileHandleForWriting
        task.standardError = errPipe.fileHandleForWriting

        return try await withCheckedThrowingContinuation { cont in
            let lock = NSLock()
            var finished = false
            func finish(_ result: Result<Data, Error>) {
                lock.lock()
                guard !finished else { lock.unlock(); return }
                finished = true
                lock.unlock()
                cont.resume(with: result)
            }

            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout) {
                finish(.failure(ProviderError("Script \"\(self.scriptName)\" timed out after \(Int(timeout))s")))
            }

            task.execute(withArguments: arguments) { error in
                try? outPipe.fileHandleForWriting.close()
                try? errPipe.fileHandleForWriting.close()
                let stdout = outPipe.fileHandleForReading.readDataToEndOfFile()
                let stderr = errPipe.fileHandleForReading.readDataToEndOfFile()
                if let error {
                    let errMsg = String(decoding: stderr, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                    let suffix = errMsg.isEmpty ? error.localizedDescription : String(errMsg.prefix(160))
                    finish(.failure(ProviderError("Script \"\(self.scriptName)\" failed: \(suffix)")))
                } else {
                    finish(.success(stdout))
                }
            }
        }
    }
}
