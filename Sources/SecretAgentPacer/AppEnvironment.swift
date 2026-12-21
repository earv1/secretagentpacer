import Foundation

enum AppEnvironment {
    /// True when running inside Apple's App Sandbox (Mac App Store build) or when `--sandbox-sim` is passed.
    static var isSandboxed: Bool {
        if CommandLine.arguments.contains("--sandbox-sim") {
            return true
        }
        if let container = ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"],
           !container.isEmpty {
            return true
        }
        return false
    }

    static var appVersion: String {
        let short = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        return short ?? "0.1.0"
    }

    static var executablePath: String {
        Bundle.main.executablePath ?? "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer"
    }
}
