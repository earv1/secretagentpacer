import AppKit
import PacerCore

enum MenuBuilder {
    private static func info(_ s: String, color: NSColor? = nil) -> NSMenuItem {
        let item = NSMenuItem(title: s, action: nil, keyEquivalent: "")
        item.isEnabled = false
        if let color {
            item.attributedTitle = NSAttributedString(string: s, attributes: [.foregroundColor: color])
        }
        return item
    }

    private static func wrapped(_ s: String, width: Int) -> [String] {
        var lines: [String] = []
        var current = ""
        for word in s.split(separator: " ") {
            let candidate = current.isEmpty ? String(word) : current + " " + word
            if candidate.count > width, !current.isEmpty {
                lines.append(current)
                current = String(word)
            } else {
                current = candidate
            }
        }
        if !current.isEmpty { lines.append(current) }
        return lines
    }

    @MainActor
    static func populate(_ menu: NSMenu,
                         states: [MeterID: ProviderState],
                         samples: [MeterID: [UsageSample]] = [:],
                         config: PacerConfig,
                         configError: String?,
                         statusBanner: String?,
                         sandboxed: Bool,
                         now: Date,
                         thresholds: Thresholds,
                         target: AnyObject) {
        menu.removeAllItems()

        if let statusBanner {
            menu.addItem(info(statusBanner, color: .systemGreen))
            menu.addItem(.separator())
        }

        if let configError {
            for line in wrapped("Config error: \(configError)", width: 76) {
                menu.addItem(info(line, color: .systemRed))
            }
            menu.addItem(.separator())
        }

        let onboarding = OnboardingGuidance.make(for: OnboardingState(config: config), sandboxed: sandboxed)
        if let onboarding {
            let card = NSMenuItem()
            card.view = OnboardingCardView(guidance: onboarding)
            menu.addItem(card)

            let primary = NSMenuItem(title: onboarding.primaryActionLabel,
                                     action: #selector(StatusController.copyAgentSetupPrompt),
                                     keyEquivalent: "p")
            primary.target = target
            primary.image = NSImage(systemSymbolName: "doc.on.clipboard.fill", accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(paletteColors: [.controlAccentColor]))
            primary.attributedTitle = NSAttributedString(
                string: onboarding.primaryActionLabel,
                attributes: [.font: NSFont.menuFont(ofSize: 0).withWeight(.semibold)])
            menu.addItem(primary)

            let demoTitle = config.isDemoMode ? "Exit Demo Mode" : "Try Demo Mode"
            let demo = NSMenuItem(title: demoTitle, action: #selector(StatusController.toggleDemoMode), keyEquivalent: "")
            demo.target = target
            menu.addItem(demo)

            let sampleFile = NSMenuItem(title: "Create Sample File Meter", action: #selector(StatusController.createSampleFileMeter), keyEquivalent: "")
            sampleFile.target = target
            menu.addItem(sampleFile)

            if sandboxed {
                let choose = NSMenuItem(title: "Choose Config Folder…", action: #selector(StatusController.chooseConfigFolder), keyEquivalent: "")
                choose.target = target
                menu.addItem(choose)
            }
            let open = NSMenuItem(title: "Open Config File…", action: #selector(StatusController.openConfig), keyEquivalent: "")
            open.target = target
            menu.addItem(open)
            menu.addItem(.separator())
        }

        let active = config.effectiveMeters
        if active.isEmpty, onboarding == nil {
            menu.addItem(info("Widget disabled in config"))
            menu.addItem(.separator())
        }

        for meter in active {
            let item = NSMenuItem()
            item.view = UsageCardView(
                title: meter.name,
                state: states[meter.id],
                samples: samples[meter.id] ?? [],
                now: now,
                thresholds: thresholds
            )
            menu.addItem(item)
            menu.addItem(.separator())
        }

        let refresh = NSMenuItem(title: "Refresh now", action: #selector(StatusController.refreshNow), keyEquivalent: "r")
        refresh.target = target
        refresh.isEnabled = !active.isEmpty
        menu.addItem(refresh)

        if onboarding == nil {
            let copyPrompt = NSMenuItem(
                title: "Copy Agent Setup Prompt",
                action: #selector(StatusController.copyAgentSetupPrompt),
                keyEquivalent: "p"
            )
            copyPrompt.target = target
            copyPrompt.isEnabled = true
            menu.addItem(copyPrompt)
        }

        let metersItem = NSMenuItem(title: "Meters", action: nil, keyEquivalent: "")
        metersItem.isEnabled = true
        let metersMenu = NSMenu(title: "Meters")
        metersMenu.autoenablesItems = false

        let widgetItem = NSMenuItem(title: "Widget Enabled", action: #selector(StatusController.toggleWidgetEnabled), keyEquivalent: "")
        widgetItem.target = target
        widgetItem.isEnabled = true
        widgetItem.state = config.isEnabled ? .on : .off
        metersMenu.addItem(widgetItem)

        let demoItem = NSMenuItem(title: "Demo Mode", action: #selector(StatusController.toggleDemoMode), keyEquivalent: "")
        demoItem.target = target
        demoItem.isEnabled = true
        demoItem.state = config.isDemoMode ? .on : .off
        metersMenu.addItem(demoItem)

        if !config.meters.isEmpty {
            metersMenu.addItem(.separator())
            for meter in config.meters {
                let item = NSMenuItem(title: meter.name, action: #selector(StatusController.toggleMeter(_:)), keyEquivalent: "")
                item.target = target
                item.isEnabled = !config.isDemoMode
                item.representedObject = meter.id.rawValue
                item.state = meter.isEnabled ? .on : .off
                metersMenu.addItem(item)
            }
        }
        metersItem.submenu = metersMenu
        menu.addItem(metersItem)

        let openConfig = NSMenuItem(title: "Open Config…", action: #selector(StatusController.openConfig), keyEquivalent: "")
        openConfig.target = target
        openConfig.isEnabled = true
        menu.addItem(openConfig)

        if sandboxed {
            let chooseFolder = NSMenuItem(title: "Choose Config Folder…", action: #selector(StatusController.chooseConfigFolder), keyEquivalent: "")
            chooseFolder.target = target
            chooseFolder.isEnabled = true
            menu.addItem(chooseFolder)

            let openScripts = NSMenuItem(title: "Open Scripts Folder…", action: #selector(StatusController.openScriptsFolder), keyEquivalent: "")
            openScripts.target = target
            openScripts.isEnabled = true
            menu.addItem(openScripts)
        }

        let login = NSMenuItem(title: "Launch at login", action: #selector(StatusController.toggleLogin), keyEquivalent: "")
        login.target = target
        login.isEnabled = true
        login.state = LoginItem.isEnabled ? .on : .off
        menu.addItem(login)

        menu.addItem(.separator())

        let github = NSMenuItem(title: "View on GitHub…", action: #selector(StatusController.openGitHub), keyEquivalent: "")
        github.target = target
        github.isEnabled = true
        menu.addItem(github)

        let quit = NSMenuItem(title: "Quit SecretAgentPacer", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        quit.target = NSApp
        quit.isEnabled = true
        menu.addItem(quit)
    }
}

private extension NSFont {
    func withWeight(_ weight: NSFont.Weight) -> NSFont {
        NSFont.systemFont(ofSize: pointSize, weight: weight)
    }
}
