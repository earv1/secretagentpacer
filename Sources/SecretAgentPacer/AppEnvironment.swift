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
        if let short = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
           !short.isEmpty {
            return short
        }
        // When invoked via a symlink (e.g. /opt/homebrew/bin/pacer), Bundle.main points
        // at the symlink directory instead of the .app bundle. Resolve the real binary path.
        if let arg0 = CommandLine.arguments.first {
            let resolved = URL(fileURLWithPath: arg0).resolvingSymlinksInPath()
            let macOSDir = resolved.deletingLastPathComponent()
            let contentsDir = macOSDir.deletingLastPathComponent()
            let appBundle = contentsDir.deletingLastPathComponent()
            if appBundle.pathExtension == "app",
               let short = Bundle(url: appBundle)?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
               !short.isEmpty {
                return short
            }
        }
        return "0.1.1"
    }

    static var executablePath: String {
        if let arg0 = CommandLine.arguments.first {
            let resolved = URL(fileURLWithPath: arg0).resolvingSymlinksInPath().path
            if FileManager.default.isExecutableFile(atPath: resolved) {
                return resolved
            }
        }
        return Bundle.main.executablePath ?? "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer"
    }
}
