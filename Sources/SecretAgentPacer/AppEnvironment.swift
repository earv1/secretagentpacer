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

    private static var resolvedExecutableURL: URL? {
        if let execURL = Bundle.main.executableURL?.resolvingSymlinksInPath(),
           FileManager.default.isExecutableFile(atPath: execURL.path) {
            return execURL
        }
        if let arg0 = CommandLine.arguments.first, arg0.contains("/") {
            let resolved = URL(fileURLWithPath: arg0).resolvingSymlinksInPath()
            if FileManager.default.isExecutableFile(atPath: resolved.path) {
                return resolved
            }
        }
        return nil
    }

    static var appVersion: String {
        if let short = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
           !short.isEmpty {
            return short
        }
        // When invoked via a symlink (e.g. `pacer` via PATH -> /opt/homebrew/bin/pacer),
        // Bundle.main points at the symlink directory instead of the .app bundle.
        if let resolved = resolvedExecutableURL {
            let appBundle = resolved
                .deletingLastPathComponent()
                .deletingLastPathComponent()
                .deletingLastPathComponent()
            if appBundle.pathExtension == "app",
               let short = Bundle(url: appBundle)?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
               !short.isEmpty {
                return short
            }
        }
        return "0.2.1"
    }

    static var executablePath: String {
        if let resolved = resolvedExecutableURL {
            return resolved.path
        }
        return Bundle.main.executablePath ?? "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer"
    }
}
