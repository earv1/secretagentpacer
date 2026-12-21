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

    static func runUserUnixTaskSync(
        scriptName: String,
        arguments: [String],
        timeout: TimeInterval,
        scriptsDirectoryOverride: URL? = nil
    ) throws -> Data {
        guard !scriptName.isEmpty, !scriptName.contains("/"), !scriptName.contains("..") else {
            throw ProviderError("Invalid script filename \"\(scriptName)\"")
        }
        guard let dir = scriptsDirectoryOverride ?? defaultScriptsDirectory() else {
            throw ProviderError("Application Scripts directory is unavailable")
        }
        let scriptURL = dir.appendingPathComponent(scriptName)
        guard FileManager.default.fileExists(atPath: scriptURL.path) else {
            throw ProviderError("Script \"\(scriptName)\" not found in \(dir.path)")
        }

        let sem = DispatchSemaphore(value: 0)
        var captured: Result<Data, Error>!
        Task.detached {
            do {
                let data = try await executeUserUnixTask(
                    url: scriptURL,
                    scriptName: scriptName,
                    arguments: arguments,
                    timeout: timeout
                )
                captured = .success(data)
            } catch {
                captured = .failure(error)
            }
            sem.signal()
        }
        sem.wait()
        return try captured.get()
    }

    private func runUserUnixTask(url: URL, arguments: [String], timeout: TimeInterval) async throws -> Data {
        try await Self.executeUserUnixTask(url: url, scriptName: scriptName, arguments: arguments, timeout: timeout)
    }

    private static func executeUserUnixTask(url: URL, scriptName: String, arguments: [String], timeout: TimeInterval) async throws -> Data {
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

        let stdoutBuffer = CappedOutputBuffer(limit: Self.maxOutputBytes)
        let stderrBuffer = CappedOutputBuffer(limit: Self.maxOutputBytes)
        // Drain both pipes continuously so scripts writing more than the 64 KB pipe buffer never block.
        let stdoutEOF = DispatchSemaphore(value: 0)
        let stderrEOF = DispatchSemaphore(value: 0)
        outPipe.fileHandleForReading.readabilityHandler = { handle in
            let chunk = handle.availableData
            if chunk.isEmpty { handle.readabilityHandler = nil; stdoutEOF.signal() } else { stdoutBuffer.append(chunk) }
        }
        errPipe.fileHandleForReading.readabilityHandler = { handle in
            let chunk = handle.availableData
            if chunk.isEmpty { handle.readabilityHandler = nil; stderrEOF.signal() } else { stderrBuffer.append(chunk) }
        }

        return try await withCheckedThrowingContinuation { cont in
            let lock = NSLock()
            var finished = false
            func finish(_ result: Result<Data, Error>) {
                lock.lock()
                guard !finished else { lock.unlock(); return }
                finished = true
                lock.unlock()
                outPipe.fileHandleForReading.readabilityHandler = nil
                errPipe.fileHandleForReading.readabilityHandler = nil
                try? outPipe.fileHandleForWriting.close()
                try? errPipe.fileHandleForWriting.close()
                try? outPipe.fileHandleForReading.close()
                try? errPipe.fileHandleForReading.close()
                cont.resume(with: result)
            }

            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout) {
                finish(.failure(ProviderError("Script \"\(scriptName)\" timed out after \(Int(timeout))s")))
            }

            task.execute(withArguments: arguments) { error in
                // Close our write ends so the readability handlers see EOF, then drain what remains.
                try? outPipe.fileHandleForWriting.close()
                try? errPipe.fileHandleForWriting.close()
                // Wait briefly for the handlers to consume the remaining bytes up to EOF.
                _ = stdoutEOF.wait(timeout: .now() + 2)
                _ = stderrEOF.wait(timeout: .now() + 2)
                if let error {
                    let errMsg = String(decoding: stderrBuffer.data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                    let suffix = errMsg.isEmpty ? error.localizedDescription : String(errMsg.prefix(160))
                    finish(.failure(ProviderError("Script \"\(scriptName)\" failed: \(suffix)")))
                } else if stdoutBuffer.overflowed {
                    finish(.failure(ProviderError("Script \"\(scriptName)\" output exceeded \(Self.maxOutputBytes / 1024) KB")))
                } else {
                    finish(.success(stdoutBuffer.data))
                }
            }
        }
    }

    static let maxOutputBytes = 2 * 1024 * 1024
}

/// Thread-safe byte accumulator that stops storing after `limit` bytes.
final class CappedOutputBuffer: @unchecked Sendable {
    private let lock = NSLock()
    private let limit: Int
    private var storage = Data()
    private var didOverflow = false

    init(limit: Int) { self.limit = limit }

    func append(_ chunk: Data) {
        lock.lock(); defer { lock.unlock() }
        let room = limit - storage.count
        if chunk.count > room {
            storage.append(chunk.prefix(max(0, room)))
            didOverflow = true
        } else {
            storage.append(chunk)
        }
    }

    var data: Data { lock.lock(); defer { lock.unlock() }; return storage }
    var overflowed: Bool { lock.lock(); defer { lock.unlock() }; return didOverflow }
}
