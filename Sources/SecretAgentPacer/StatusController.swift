import AppKit
import Darwin
import Foundation
import PacerCore

@MainActor
final class StatusController: NSObject, NSMenuDelegate {
    private let sandboxed: Bool
    private let sandboxFolder: SandboxFolderAccess?
    private var configURL: URL
    private var config: PacerConfig
    private var configError: String?
    /// True when config.json exists but could not be loaded (invalid JSON, rejected secret, I/O).
    /// While set, menu toggles refuse to save so the user's broken file is never overwritten with defaults.
    private var configLoadFailed: Bool
    private var appliedBaseDir: URL
    private var statusBanner: String?
    private var bannerClearTask: Task<Void, Never>?
    private var lastRefreshInterval: TimeInterval

    private let item: NSStatusItem
    private let store: MeterStore
    private let menu = NSMenu()
    private var timer: Timer?

    private var dirWatcher: DispatchSourceFileSystemObject?
    private var fileWatcher: DispatchSourceFileSystemObject?
    private var reloadDebounceTask: Task<Void, Never>?

    init(configURL explicitConfigURL: URL? = nil, sandboxed: Bool = AppEnvironment.isSandboxed) {
        self.sandboxed = sandboxed
        let folderAccess = sandboxed ? SandboxFolderAccess() : nil
        self.sandboxFolder = folderAccess

        let resolvedURL = explicitConfigURL
            ?? folderAccess?.configURL
            ?? PacerConfig.defaultURL(sandboxed: sandboxed)
        self.configURL = resolvedURL

        let initialConfig: PacerConfig
        let initialError: String?
        let initialLoadFailed: Bool
        do {
            let loaded = try PacerConfig.load(from: resolvedURL, sandboxed: sandboxed)
            let issues = loaded.validate(sandboxed: sandboxed)
            initialConfig = loaded
            initialError = issues.isEmpty ? nil : issues.joined(separator: "; ")
            initialLoadFailed = false
        } catch {
            initialConfig = PacerConfig.defaultConfig(sandboxed: sandboxed)
            initialError = error.localizedDescription
            initialLoadFailed = true
        }

        self.config = initialConfig
        self.configLoadFailed = initialLoadFailed
        self.appliedBaseDir = resolvedURL.deletingLastPathComponent()
        self.configError = initialError
        self.lastRefreshInterval = initialConfig.resolvedThresholds.refreshInterval
        self.store = MeterStore(
            config: initialConfig,
            configBaseDir: resolvedURL.deletingLastPathComponent(),
            sandboxed: sandboxed,
            history: UsageHistoryStore(fileURL: UsageHistoryStore.defaultURL())
        )
        self.item = NSStatusBar.system.statusItem(
            withLength: BarRenderer.statusItemLength(barCount: initialConfig.effectiveMeters.count)
        )
        super.init()

        item.button?.imagePosition = .imageOnly
        item.button?.setAccessibilityLabel("SecretAgentPacer")
        menu.delegate = self
        menu.autoenablesItems = false
        item.menu = menu

        updateStatusItem()
        startTimer()
        startWatchingIfNeeded()

        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in await self?.refresh() }
        }
        if let folderError = folderAccess?.lastError {
            showTransientBanner(folderError)
        }
        Task { await refresh() }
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
        timer = Timer.scheduledTimer(withTimeInterval: lastRefreshInterval, repeats: true) { [weak self] _ in
            Task { @MainActor in await self?.refresh() }
        }
    }

    private func showTransientBanner(_ message: String) {
        statusBanner = message
        bannerClearTask?.cancel()
        bannerClearTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: 6_000_000_000)
            guard !Task.isCancelled else { return }
            self?.statusBanner = nil
        }
    }

    @discardableResult
    private func reloadConfig() -> (previousActiveIDs: Set<MeterID>, changed: Bool) {
        let previousConfig = config
        let previousActiveIDs = Set(config.effectiveMeters.map(\.id))
        if dirWatcher == nil {
            startWatchingIfNeeded()
        }
        do {
            let loaded = try PacerConfig.load(from: configURL, sandboxed: sandboxed)
            let issues = loaded.validate(sandboxed: sandboxed)
            configError = issues.isEmpty ? nil : issues.joined(separator: "; ")
            configLoadFailed = false
            let changed = loaded != previousConfig
            let baseDir = configURL.deletingLastPathComponent()
            config = loaded
            if changed || baseDir != appliedBaseDir {
                appliedBaseDir = baseDir
                store.apply(config: config, configBaseDir: baseDir, sandboxed: sandboxed)
            }
            let newInterval = config.resolvedThresholds.refreshInterval
            if newInterval != lastRefreshInterval {
                lastRefreshInterval = newInterval
                startTimer()
            }
            return (previousActiveIDs, changed)
        } catch {
            configLoadFailed = true
            configError = error.localizedDescription
            return (previousActiveIDs, false)
        }
    }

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
        reattachFileWatcher()
        let (previousActiveIDs, _) = reloadConfig()
        updateStatusItem()
        let currentActiveIDs = Set(config.effectiveMeters.map(\.id))
        let newlyEnabled = currentActiveIDs.subtracting(previousActiveIDs)
        if !newlyEnabled.isEmpty && config.isEnabled {
            Task {
                await store.refresh(meterIDs: newlyEnabled, force: true)
                updateStatusItem()
            }
        }
    }

    func refresh(force: Bool = false) async {
        reloadConfig()
        await store.refreshAll(force: force)
        render()
    }

    func render() {
        updateStatusItem()
    }

    private func updateStatusItem() {
        let t = config.resolvedThresholds
        let now = Date()
        let active = config.effectiveMeters
        let bars = active.map { meter -> BarRenderer.Bar in
            let st = store.states[meter.id]
            return .init(
                fill: st?.snapshot.map { $0.usedPercent / 100 },
                level: PaceCalculator.level(for: st, now: now, thresholds: t)
            )
        }
        if let guidance = OnboardingGuidance.make(for: OnboardingState(config: config), sandboxed: sandboxed),
           guidance.state != .demoMode {
            let image = BarRenderer.setupImage(label: guidance.menuBarLabel)
            item.length = image.size.width + 6
            item.button?.image = image
            item.button?.toolTip = "SecretAgentPacer: \(guidance.title) — click to get started"
        } else if active.isEmpty {
            item.length = BarRenderer.statusItemLength(barCount: 0)
            item.button?.image = BarRenderer.image(bars)
            item.button?.toolTip = "SecretAgentPacer: widget disabled"
        } else {
            item.length = BarRenderer.statusItemLength(barCount: bars.count)
            item.button?.image = BarRenderer.image(bars)
            item.button?.toolTip = active.map { meter in
                "\(meter.name): \(store.states[meter.id]?.snapshot.map { Format.percent($0.usedPercent) } ?? "—")"
            }.joined(separator: " · ")
        }
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        render()
        MenuBuilder.populate(
            menu,
            states: store.states,
            samples: store.allSamples(),
            config: config,
            configError: configError,
            statusBanner: statusBanner,
            sandboxed: sandboxed,
            now: Date(),
            thresholds: config.resolvedThresholds,
            target: self
        )
    }

    @objc func refreshNow() { Task { await refresh(force: true) } }
    @objc func toggleLogin() {
        if let failure = LoginItem.toggle() {
            showTransientBanner(failure)
        }
    }

    /// Refuses config edits while config.json is unreadable so we never overwrite the user's file with defaults.
    private func canSaveConfig() -> Bool {
        guard configLoadFailed else { return true }
        let detail = configError.map { " (\($0))" } ?? ""
        showTransientBanner("config.json has an error\(detail) — fix it before using menu toggles; your file was left untouched")
        return false
    }

    @objc func copyAgentSetupPrompt() {
        let scriptsPath = UserScriptProvider.defaultScriptsDirectory()?.path
        let prompt = AgentPrompt.render(
            sandboxed: sandboxed,
            configPath: configURL.path,
            scriptsDirPath: scriptsPath,
            appBinaryPath: AppEnvironment.executablePath
        )
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(prompt, forType: .string)
        showTransientBanner("Copied Agent Setup Prompt — paste into Claude Code, Codex, or pi")
    }

    @objc func toggleMeter(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String else { return }
        let id = MeterID(rawValue: raw)
        guard canSaveConfig() else { return }
        guard let current = config.meters.first(where: { $0.id == id }) else { return }
        let willEnable = !current.isEnabled
        let updated = config.withMeterEnabled(willEnable, id: id)
        saveAndApply(updated, refreshIDs: willEnable && updated.isEnabled ? [id] : [])
    }

    @objc func toggleDemoMode() {
        guard canSaveConfig() else { return }
        let willEnable = !config.isDemoMode
        let updated = config.withDemoMode(willEnable)
        saveAndApply(updated, refreshAll: updated.isEnabled)
    }

    @objc func toggleWidgetEnabled() {
        guard canSaveConfig() else { return }
        let willEnable = !config.isEnabled
        let updated = config.withWidgetEnabled(willEnable)
        saveAndApply(updated, refreshAll: willEnable)
    }

    @objc func createSampleFileMeter() {
        guard canSaveConfig() else { return }
        let baseDir = configURL.deletingLastPathComponent()
        let feedURL = baseDir.appendingPathComponent(SampleMeterTemplate.relativeFeedPath)
        do {
            try FileManager.default.createDirectory(
                at: feedURL.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            let payload = try SampleMeterTemplate.payloadJSON()
            try payload.write(to: feedURL, options: .atomic)
        } catch {
            showTransientBanner("Could not create sample meter feed: \(error.localizedDescription)")
            return
        }
        let updated = SampleMeterTemplate.upsertingSampleMeter(into: config)
        guard saveAndApply(updated, refreshAll: updated.isEnabled) else { return }
        showTransientBanner("Created feeds/sample-meter.json — edit usedPercent and save to see live updates")
        NSWorkspace.shared.open(feedURL)
    }

    @discardableResult
    private func saveAndApply(_ updated: PacerConfig, refreshIDs: Set<MeterID> = [], refreshAll: Bool = false) -> Bool {
        do {
            try updated.save(to: configURL)
            config = updated
            let issues = updated.validate(sandboxed: sandboxed)
            configError = issues.isEmpty ? nil : issues.joined(separator: "; ")
            startWatchingIfNeeded()
            store.apply(
                config: config,
                configBaseDir: configURL.deletingLastPathComponent(),
                sandboxed: sandboxed
            )
            updateStatusItem()
            if refreshAll {
                Task {
                    await store.refreshAll(force: true)
                    updateStatusItem()
                }
            } else if !refreshIDs.isEmpty {
                Task {
                    await store.refresh(meterIDs: refreshIDs, force: true)
                    updateStatusItem()
                }
            }
            return true
        } catch {
            configError = error.localizedDescription
            showTransientBanner("Could not save config.json: \(error.localizedDescription)")
            updateStatusItem()
            return false
        }
    }

    @objc func openConfig() {
        if !FileManager.default.fileExists(atPath: configURL.path) {
            do {
                try config.save(to: configURL)
                configError = nil
                startWatchingIfNeeded()
            } catch {
                configError = error.localizedDescription
                updateStatusItem()
                return
            }
        }
        NSWorkspace.shared.open(configURL)
    }

    @objc func chooseConfigFolder() {
        guard let selected = sandboxFolder?.chooseFolder() else {
            if let folderError = sandboxFolder?.lastError { showTransientBanner(folderError) }
            return
        }
        if let folderError = sandboxFolder?.lastError { showTransientBanner(folderError) }
        stopWatchers()
        configURL = selected.appendingPathComponent("config.json")
        if !FileManager.default.fileExists(atPath: configURL.path) {
            do { try config.save(to: configURL) } catch {
                showTransientBanner("Could not create config.json in the chosen folder: \(error.localizedDescription)")
            }
        }
        startWatchingIfNeeded()
        Task { await refresh(force: true) }
    }

    @objc func openScriptsFolder() {
        let dir = UserScriptProvider.defaultScriptsDirectory()
            ?? FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent("Library/Application Scripts/com.earv1.SecretAgentPacer", isDirectory: true)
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
        showTransientBanner("Scripts folder path copied — create \(dir.lastPathComponent) inside Application Scripts")
    }

    private static let githubRepositoryURL = URL(string: "https://github.com/earv1/secretagentpacer")!

    @objc func openGitHub() {
        NSWorkspace.shared.open(Self.githubRepositoryURL)
    }
}
