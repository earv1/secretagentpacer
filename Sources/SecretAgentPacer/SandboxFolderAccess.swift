import AppKit
import Foundation

/// Persists a user-selected folder via macOS security-scoped bookmarks so the sandboxed
/// Mac App Store build can read a user-chosen config/feeds folder across launches.
@MainActor
final class SandboxFolderAccess {
    private static let bookmarkKey = "com.earv1.SecretAgentPacer.configFolderBookmark"
    private(set) var folderURL: URL?
    private var accessing = false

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
        guard let url = try? URL(
            resolvingBookmarkData: data,
            options: [.withSecurityScope],
            relativeTo: nil,
            bookmarkDataIsStale: &isStale
        ) else { return }

        if url.startAccessingSecurityScopedResource() {
            folderURL = url
            accessing = true
            if isStale, let refreshed = try? url.bookmarkData(
                options: [.withSecurityScope],
                includingResourceValuesForKeys: nil,
                relativeTo: nil
            ) {
                UserDefaults.standard.set(refreshed, forKey: Self.bookmarkKey)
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

        if let bookmark = try? selected.bookmarkData(
            options: [.withSecurityScope],
            includingResourceValuesForKeys: nil,
            relativeTo: nil
        ) {
            UserDefaults.standard.set(bookmark, forKey: Self.bookmarkKey)
        }

        accessing = selected.startAccessingSecurityScopedResource()
        folderURL = selected
        return selected
    }
}
