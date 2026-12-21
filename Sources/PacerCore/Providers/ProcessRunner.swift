import Foundation

public struct ProcessResult: Equatable, Sendable {
    public var exitCode: Int32
    public var stdout: Data
    public var stderr: Data
    public var timedOut: Bool

    public init(exitCode: Int32, stdout: Data, stderr: Data = Data(), timedOut: Bool = false) {
        self.exitCode = exitCode
        self.stdout = stdout
        self.stderr = stderr
        self.timedOut = timedOut
    }
}

public protocol ProcessRunning: Sendable {
    func run(executable: String, arguments: [String], timeout: TimeInterval) async throws -> ProcessResult
}

private final class PipeCollector: @unchecked Sendable {
    private let lock = NSLock()
    private var buffer = Data()
    private var finished = false
    func append(_ d: Data) { lock.lock(); buffer.append(d); lock.unlock() }
    func finish() -> Bool { lock.lock(); defer { lock.unlock() }; if finished { return false }; finished = true; return true }
    var data: Data { lock.lock(); defer { lock.unlock() }; return buffer }
}

public struct SystemProcessRunner: ProcessRunning {
    public init() {}

    public func run(executable: String, arguments: [String], timeout: TimeInterval) async throws -> ProcessResult {
        try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .utility).async {
                do { cont.resume(returning: try Self.runBlocking(executable: executable, arguments: arguments, timeout: timeout)) }
                catch { cont.resume(throwing: error) }
            }
        }
    }

    static func runBlocking(executable: String, arguments: [String], timeout: TimeInterval) throws -> ProcessResult {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: executable)
        p.arguments = arguments
        p.currentDirectoryURL = FileManager.default.homeDirectoryForCurrentUser
        var env = ProcessInfo.processInfo.environment
        let dir = (executable as NSString).deletingLastPathComponent
        env["PATH"] = dir + ":/opt/homebrew/bin:/usr/local/bin:" + (env["PATH"] ?? "/usr/bin:/bin:/usr/sbin:/sbin")
        env["NO_COLOR"] = "1"
        p.environment = env
        p.standardInput = FileHandle.nullDevice

        let outPipe = Pipe(), errPipe = Pipe()
        p.standardOutput = outPipe
        p.standardError = errPipe
        let out = PipeCollector(), err = PipeCollector()
        let eof = DispatchGroup()
        for (pipe, collector) in [(outPipe, out), (errPipe, err)] {
            eof.enter()
            pipe.fileHandleForReading.readabilityHandler = { h in
                let d = h.availableData
                if d.isEmpty {
                    h.readabilityHandler = nil
                    if collector.finish() { eof.leave() }
                } else {
                    collector.append(d)
                }
            }
        }
        func stopReading() {
            outPipe.fileHandleForReading.readabilityHandler = nil
            errPipe.fileHandleForReading.readabilityHandler = nil
        }
        let exited = DispatchSemaphore(value: 0)
        p.terminationHandler = { _ in exited.signal() }
        do { try p.run() } catch { stopReading(); throw error }

        var timedOut = false
        if exited.wait(timeout: .now() + timeout) == .timedOut {
            timedOut = true
            p.terminate()
            if exited.wait(timeout: .now() + 2) == .timedOut {
                kill(p.processIdentifier, SIGKILL)
                _ = exited.wait(timeout: .now() + 2)
            }
        }
        _ = eof.wait(timeout: .now() + 2)
        stopReading()
        return ProcessResult(exitCode: p.isRunning ? -1 : p.terminationStatus,
                             stdout: out.data, stderr: err.data, timedOut: timedOut)
    }
}

public actor CoalescingProcessRunner: ProcessRunning {
    private struct Key: Hashable {
        let executable: String
        let arguments: [String]
    }

    private let underlying: any ProcessRunning
    private var inFlight: [Key: Task<ProcessResult, Error>] = [:]

    public init(underlying: any ProcessRunning = SystemProcessRunner()) {
        self.underlying = underlying
    }

    public func run(executable: String, arguments: [String], timeout: TimeInterval) async throws -> ProcessResult {
        let key = Key(executable: executable, arguments: arguments)
        if let existing = inFlight[key] {
            return try await existing.value
        }
        let underlying = self.underlying
        let task = Task<ProcessResult, Error> {
            try await underlying.run(executable: executable, arguments: arguments, timeout: timeout)
        }
        inFlight[key] = task
        defer {
            if inFlight[key] == task {
                inFlight.removeValue(forKey: key)
            }
        }
        return try await task.value
    }
}
