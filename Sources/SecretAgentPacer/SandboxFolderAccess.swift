import AppKit
import Foundation

/// Persists a user-selected folder via macOS security-scoped bookmarks so the sandboxed
/// Mac App Store build can read a user-chosen config/feeds folder across launches.
@MainActor
final class SandboxFolderAccess {
    private static let bookmarkKey = "com.earv1.SecretAgentPacer.configFolderBookmark"
    private(set) var folderURL: URL?
    private var accessing = false
    /// Human-readable reason the last restore/save of the folder bookmark failed; nil when healthy.
    private(set) var lastError: String?

    init() {
        restoreBookmark()
    }

    deinit {
        if accessing, let folderURL {
            folderURL.stopAccessingSecurityScopedResource()
        }
    }

    var configURL: URL? {
        folderURL?.appendingPathComponent("config.json")
    }

    private func restoreBookmark() {
        guard let data = UserDefaults.standard.data(forKey: Self.bookmarkKey) else { return }
        var isStale = false
        let url: URL
        do {
            url = try URL(
                resolvingBookmarkData: data,
                options: [.withSecurityScope],
                relativeTo: nil,
                bookmarkDataIsStale: &isStale
            )
        } catch {
            UserDefaults.standard.removeObject(forKey: Self.bookmarkKey)
            lastError = "Saved config folder can no longer be opened (\(error.localizedDescription)). Choose Config Folder… again."
            return
        }

        guard url.startAccessingSecurityScopedResource() else {
            UserDefaults.standard.removeObject(forKey: Self.bookmarkKey)
            lastError = "Access to the saved config folder was denied. Choose Config Folder… again."
            return
        }
        folderURL = url
        accessing = true
        if isStale {
            do {
                let refreshed = try url.bookmarkData(
                    options: [.withSecurityScope],
                    includingResourceValuesForKeys: nil,
                    relativeTo: nil
                )
                UserDefaults.standard.set(refreshed, forKey: Self.bookmarkKey)
            } catch {
                lastError = "Could not refresh the saved config folder bookmark (\(error.localizedDescription))."
            }
        }
    }

    @discardableResult
    func chooseFolder() -> URL? {
        let panel = NSOpenPanel()
        panel.title = "Choose SecretAgentPacer Config Folder"
        panel.message = "Select a folder containing config.json (and optional feeds/ or tokens/ subfolders)."
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.canCreateDirectories = true

        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let selected = panel.url else { return nil }

        if accessing, let prev = folderURL {
            prev.stopAccessingSecurityScopedResource()
            accessing = false
        }

        lastError = nil
        do {
            let bookmark = try selected.bookmarkData(
                options: [.withSecurityScope],
                includingResourceValuesForKeys: nil,
                relativeTo: nil
            )
            UserDefaults.standard.set(bookmark, forKey: Self.bookmarkKey)
        } catch {
            UserDefaults.standard.removeObject(forKey: Self.bookmarkKey)
            lastError = "Could not remember the chosen folder (\(error.localizedDescription)); you will need to choose it again after restart."
        }

        guard selected.startAccessingSecurityScopedResource() else {
            UserDefaults.standard.removeObject(forKey: Self.bookmarkKey)
            folderURL = nil
            lastError = "macOS denied access to the chosen folder. Choose a different Config Folder…"
            return nil
        }
        accessing = true
        folderURL = selected
        return selected
    }
}
