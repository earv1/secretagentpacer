import AppKit
import Foundation

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private let explicitConfigURL: URL?
    private let sandboxed: Bool
    var controller: StatusController?

    init(explicitConfigURL: URL?, sandboxed: Bool) {
        self.explicitConfigURL = explicitConfigURL
        self.sandboxed = sandboxed
        super.init()
    }

    func applicationDidFinishLaunching(_ n: Notification) {
        controller = StatusController(configURL: explicitConfigURL, sandboxed: sandboxed)
    }
}
