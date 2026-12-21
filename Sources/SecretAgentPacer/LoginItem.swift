import Foundation
import ServiceManagement

enum LoginItem {
    static var isEnabled: Bool { SMAppService.mainApp.status == .enabled }

    /// Toggles launch-at-login. Returns a user-facing error message on failure, nil on success.
    @discardableResult
    static func toggle() -> String? {
        var failure: String?
        do {
            if isEnabled {
                try SMAppService.mainApp.unregister()
            } else {
                try SMAppService.mainApp.register()
            }
        } catch {
            NSLog("SecretAgentPacer: login item toggle failed: \(error.localizedDescription)")
            failure = "Could not change Launch at Login: \(error.localizedDescription)"
        }
        if SMAppService.mainApp.status == .requiresApproval {
            SMAppService.openSystemSettingsLoginItems()
        }
        return failure
    }
}
