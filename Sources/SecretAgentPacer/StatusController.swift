import AppKit
import Darwin
import Foundation
import PacerCore

@MainActor
final class StatusController: NSObject, NSMenuDelegate {
    private let sandboxed: Bool
    private let sandboxFolder: SandboxFolderAccess?
    private var configURL: URL
    private let controller: RustAppController
    private var latestSnapshot: UiSnapshot
    private var lastRefreshInterval: TimeInterval

    private let item: NSStatusItem
    private let menu = NSMenu()
    private var timer: Timer?
    private var bannerClearTask: Task<Void, Never>?

    private struct ConfigFileSignature: Equatable {
        let exists: Bool
        let modificationDate: Date?
        let fileSize: NSNumber?
        let fileSystemFileNumber: NSNumber?

        static func capture(at url: URL) -> ConfigFileSignature {
            guard let attrs = try? FileManager.default.attributesOfItem(atPath: url.path) else {
                return ConfigFileSignature(
                    exists: false,
                    modificationDate: nil,
                    fileSize: nil,
                    fileSystemFileNumber: nil
                )
            }
            return ConfigFileSignature(
                exists: true,
                modificationDate: attrs[.modificationDate] as? Date,
                fileSize: attrs[.size] as? NSNumber,
                fileSystemFileNumber: attrs[.systemFileNumber] as? NSNumber
            )
        }
    }

    private var dirWatcher: DispatchSourceFileSystemObject?
    private var fileWatcher: DispatchSourceFileSystemObject?
    private var reloadDebounceTask: Task<Void, Never>?
    private var lastObservedConfigSignature: ConfigFileSignature

    init(configURL explicitConfigURL: URL? = nil, sandboxed: Bool = AppEnvironment.isSandboxed) {
        self.sandboxed = sandboxed
        let folderAccess = sandboxed ? SandboxFolderAccess() : nil
        self.sandboxFolder = folderAccess

        let resolvedURL = explicitConfigURL
            ?? folderAccess?.configURL
            ?? PacerConfig.defaultURL(sandboxed: sandboxed)
        self.configURL = resolvedURL
        self.lastObservedConfigSignature = ConfigFileSignature.capture(at: resolvedURL)

        let historyURL = UsageHistoryStore.url(forConfigURL: resolvedURL, sandboxed: sandboxed)
        let scriptsDir = UserScriptProvider.defaultScriptsDirectory()
        let platform: PlatformKind = sandboxed ? .macOSSandboxed : .macOSDirect
        let rustController: RustAppController
        do {
            rustController = try RustAppController(
                configPath: resolvedURL,
                historyPath: historyURL,
                scriptsDir: scriptsDir,
                appBinaryPath: AppEnvironment.executablePath,
                platform: platform,
                loginItemEnabled: LoginItem.isEnabled
            )
        } catch {
            fatalError("Failed to initialize RustAppController: \(error)")
        }
        self.controller = rustController

        let initialSnapshot: UiSnapshot
        do {
            initialSnapshot = try rustController.snapshot()
        } catch {
            fatalError("Failed to fetch initial UiSnapshot: \(error)")
        }
        self.latestSnapshot = initialSnapshot
        self.lastRefreshInterval = initialSnapshot.refreshIntervalSeconds
        self.item = NSStatusBar.system.statusItem(
            withLength: BarRenderer.statusItemLength(for: initialSnapshot.statusBar)
        )
        super.init()

        item.button?.imagePosition = .imageOnly
        menu.delegate = self
        menu.autoenablesItems = false
        item.menu = menu

        applySnapshot(initialSnapshot)
        startTimer()
        startWatchingIfNeeded()

        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                await self?.performRefresh(plan: .all(force: false))
            }
        }

        Task { @MainActor [weak self] in
            await self?.performRefresh(plan: .all(force: false))
        }
    }

    deinit {
        timer?.invalidate()
        reloadDebounceTask?.cancel()
        bannerClearTask?.cancel()
        dirWatcher?.cancel()
        fileWatcher?.cancel()
    }

    private func startTimer() {
        timer?.invalidate()
        let interval = max(1, lastRefreshInterval)
        timer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            Task { @MainActor in
                await self?.performRefresh(plan: .all(force: false))
            }
        }
    }

    private func scheduleBannerClear(afterSeconds: Double) {
        bannerClearTask?.cancel()
        let ns = UInt64(max(0.1, afterSeconds) * 1_000_000_000)
        bannerClearTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: ns)
            guard !Task.isCancelled, let self else { return }
            if let snap = try? self.controller.clearBanner() {
                self.applySnapshot(snap)
            }
        }
    }

    private func applySnapshot(_ snapshot: UiSnapshot) {
        latestSnapshot = snapshot
        item.length = BarRenderer.statusItemLength(for: snapshot.statusBar)
        item.button?.image = BarRenderer.image(for: snapshot.statusBar)
        item.button?.toolTip = snapshot.statusBar.tooltip
        item.button?.setAccessibilityLabel(snapshot.statusBar.accessibilityLabel)

        if snapshot.refreshIntervalSeconds != lastRefreshInterval {
            lastRefreshInterval = snapshot.refreshIntervalSeconds
            startTimer()
        }
    }

    private func applyOutcome(_ outcome: ControllerOutcome) {
        applySnapshot(outcome.snapshot)
        for effect in outcome.effects {
            executeEffect(effect)
        }
        if outcome.refresh != .none {
            let plan = outcome.refresh
            Task { @MainActor [weak self] in
                await self?.performRefresh(plan: plan)
            }
        }
    }

    private func executeEffect(_ effect: HostEffect) {
        switch effect {
        case .copyToClipboard(let text):
            let pb = NSPasteboard.general
            pb.clearContents()
            pb.setString(text, forType: .string)
        case .openPath(let path):
            NSWorkspace.shared.open(URL(fileURLWithPath: path))
        case .openUrl(let urlString):
            if let url = URL(string: urlString) {
                NSWorkspace.shared.open(url)
            }
        case .chooseConfigFolder:
            chooseConfigFolder()
        case .openScriptsFolder(let defaultPath):
            openScriptsFolder(defaultPath: defaultPath)
        case .toggleLoginItem:
            let failure = LoginItem.toggle()
            if let outcome = try? controller.setLoginResult(enabled: LoginItem.isEnabled, error: failure) {
                applyOutcome(outcome)
            }
        case .scheduleBannerClear(let afterSeconds):
            scheduleBannerClear(afterSeconds: afterSeconds)
        case .quitApp:
            NSApp.terminate(nil)
        }
    }

    private func performRefresh(plan: RefreshPlan) async {
        let ctrl = controller
        let snapshot: UiSnapshot? = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let snap = try? ctrl.refresh(plan: plan)
                continuation.resume(returning: snap)
            }
        }
        if let snapshot {
            applySnapshot(snapshot)
        }
    }

    // MARK: - NSMenuDelegate

    func menuNeedsUpdate(_ menu: NSMenu) {
        if let snap = try? controller.snapshot() {
            applySnapshot(snap)
        }
        MenuBuilder.populate(menu, from: latestSnapshot.menu, target: self)
    }

    @objc func dispatchRustAction(_ sender: NSMenuItem) {
        guard let box = sender.representedObject as? RustActionBox else { return }
        if let outcome = try? controller.handle(action: box.action) {
            applyOutcome(outcome)
        }
    }

    // MARK: - Config Watching & Folder Access

    private func stopWatchers() {
        dirWatcher?.cancel()
        dirWatcher = nil
        fileWatcher?.cancel()
        fileWatcher = nil
    }

    private func startWatchingIfNeeded() {
        let dirURL = configURL.deletingLastPathComponent()
        if dirWatcher == nil {
            let dirFD = open(dirURL.path, O_EVTONLY)
            if dirFD >= 0 {
                let source = DispatchSource.makeFileSystemObjectSource(
                    fileDescriptor: dirFD,
                    eventMask: [.write, .rename, .delete, .extend, .attrib],
                    queue: .main
                )
                source.setEventHandler { [weak self] in
                    Task { @MainActor in
                        self?.scheduleConfigReload()
                    }
                }
                source.setCancelHandler {
                    close(dirFD)
                }
                dirWatcher = source
                source.resume()
            }
        }
        reattachFileWatcher()
    }

    private func reattachFileWatcher() {
        fileWatcher?.cancel()
        fileWatcher = nil

        let fileFD = open(configURL.path, O_EVTONLY)
        guard fileFD >= 0 else { return }
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fileFD,
            eventMask: [.write, .rename, .delete, .extend, .attrib],
            queue: .main
        )
        source.setEventHandler { [weak self] in
            Task { @MainActor in
                self?.scheduleConfigReload()
            }
        }
        source.setCancelHandler {
            close(fileFD)
        }
        fileWatcher = source
        source.resume()
    }

    private func scheduleConfigReload() {
        reloadDebounceTask?.cancel()
        reloadDebounceTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 150_000_000)
            guard !Task.isCancelled, let self else { return }
            self.handleWatchedConfigChange()
        }
    }

    private func handleWatchedConfigChange() {
        if dirWatcher == nil {
            startWatchingIfNeeded()
        }
        let currentSignature = ConfigFileSignature.capture(at: configURL)
        if currentSignature == lastObservedConfigSignature {
            if currentSignature.exists && fileWatcher == nil {
                reattachFileWatcher()
            }
            return
        }
        lastObservedConfigSignature = currentSignature
        reattachFileWatcher()
        if let outcome = try? controller.reloadConfig() {
            applyOutcome(outcome)
        }
    }

    private func chooseConfigFolder() {
        guard let selected = sandboxFolder?.chooseFolder() else { return }
        stopWatchers()
        configURL = selected.appendingPathComponent("config.json")
        lastObservedConfigSignature = ConfigFileSignature.capture(at: configURL)
        startWatchingIfNeeded()
        if let outcome = try? controller.setConfigPath(configURL) {
            applyOutcome(outcome)
        }
    }

    private func openScriptsFolder(defaultPath: String) {
        let dir = UserScriptProvider.defaultScriptsDirectory()
            ?? URL(fileURLWithPath: defaultPath, isDirectory: true)
        if !sandboxed {
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        if FileManager.default.fileExists(atPath: dir.path), NSWorkspace.shared.open(dir) {
            return
        }
        let parent = dir.deletingLastPathComponent()
        if FileManager.default.fileExists(atPath: parent.path) {
            NSWorkspace.shared.open(parent)
        }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(dir.path, forType: .string)
    }
}
