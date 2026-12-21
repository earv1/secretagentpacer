import AppKit
import Darwin
import Foundation
import PacerCore

private func writeStderr(_ message: String) {
    if let data = (message + "\n").data(using: .utf8) {
        FileHandle.standardError.write(data)
    }
}

@MainActor
private final class MenuPreviewContainerView: NSView {
    private let isDark: Bool
    private let menuRect: CGRect
    private let separatorYs: [CGFloat]
    private let footerItems: [(title: String, trailing: String?, y: CGFloat)]

    override var isFlipped: Bool { true }

    init(cards: [UsageCardView], isDark: Bool) {
        self.isDark = isDark
        let outerPad: CGFloat = 14
        let menuWidth = UsageCardView.cardWidth
        var y: CGFloat = 6
        var seps: [CGFloat] = []

        for card in cards {
            card.frame = CGRect(x: outerPad, y: outerPad + y, width: menuWidth, height: card.frame.height)
            y += card.frame.height
            seps.append(outerPad + y + 4)
            y += 9
        }

        let itemH: CGFloat = 22
        var footer: [(String, String?, CGFloat)] = []
        footer.append(("Refresh now", "⌘R", outerPad + y))
        y += itemH
        footer.append(("Copy Agent Setup Prompt", "⌘P", outerPad + y))
        y += itemH
        footer.append(("Meters", "▸", outerPad + y))
        y += itemH
        footer.append(("Open Config…", nil, outerPad + y))
        y += itemH
        footer.append(("Launch at login", nil, outerPad + y))
        y += itemH
        seps.append(outerPad + y + 4)
        y += 9
        footer.append(("Quit SecretAgentPacer", "⌘Q", outerPad + y))
        y += itemH + 6

        self.menuRect = CGRect(x: outerPad, y: outerPad, width: menuWidth, height: y)
        self.separatorYs = seps
        self.footerItems = footer

        super.init(frame: CGRect(x: 0, y: 0, width: menuWidth + outerPad * 2, height: y + outerPad * 2))
        for card in cards {
            addSubview(card)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func draw(_ dirtyRect: NSRect) {
        let backdrop = isDark
            ? NSColor(calibratedRed: 0.09, green: 0.09, blue: 0.105, alpha: 1.0)
            : NSColor(calibratedRed: 0.87, green: 0.88, blue: 0.90, alpha: 1.0)
        backdrop.setFill()
        bounds.fill()

        if let ctx = NSGraphicsContext.current?.cgContext {
            ctx.saveGState()
            let shadow = NSShadow()
            shadow.shadowOffset = NSSize(width: 0, height: -4)
            shadow.shadowBlurRadius = 14
            shadow.shadowColor = NSColor.black.withAlphaComponent(isDark ? 0.55 : 0.22)
            shadow.set()

            let menuBg = isDark
                ? NSColor(calibratedWhite: 0.16, alpha: 1.0)
                : NSColor(calibratedWhite: 0.965, alpha: 1.0)
            menuBg.setFill()
            NSBezierPath(roundedRect: menuRect, xRadius: 10, yRadius: 10).fill()
            ctx.restoreGState()
        }

        let border = NSBezierPath(roundedRect: menuRect.insetBy(dx: 0.5, dy: 0.5), xRadius: 9.5, yRadius: 9.5)
        border.lineWidth = 1
        NSColor.labelColor.withAlphaComponent(isDark ? 0.16 : 0.12).setStroke()
        border.stroke()

        for sepY in separatorYs {
            let line = NSBezierPath()
            line.move(to: CGPoint(x: menuRect.minX + 10, y: floor(sepY) + 0.5))
            line.line(to: CGPoint(x: menuRect.maxX - 10, y: floor(sepY) + 0.5))
            line.lineWidth = 0.75
            NSColor.separatorColor.withAlphaComponent(isDark ? 0.45 : 0.65).setStroke()
            line.stroke()
        }

        let font = NSFont.menuFont(ofSize: 13)
        let trailingFont = NSFont.systemFont(ofSize: 12, weight: .regular)
        for item in footerItems {
            let titleAttr = NSAttributedString(string: item.title, attributes: [
                .font: font,
                .foregroundColor: NSColor.labelColor,
            ])
            let tSize = titleAttr.size()
            titleAttr.draw(in: CGRect(
                x: menuRect.minX + 14,
                y: item.y + (22 - tSize.height) * 0.5,
                width: ceil(tSize.width),
                height: ceil(tSize.height)
            ))
            if let trailing = item.trailing {
                let trailAttr = NSAttributedString(string: trailing, attributes: [
                    .font: trailingFont,
                    .foregroundColor: NSColor.secondaryLabelColor,
                ])
                let rSize = trailAttr.size()
                trailAttr.draw(in: CGRect(
                    x: menuRect.maxX - 14 - ceil(rSize.width),
                    y: item.y + (22 - rSize.height) * 0.5,
                    width: ceil(rSize.width),
                    height: ceil(rSize.height)
                ))
            }
        }
    }
}

@MainActor
private func renderPreview(to directory: String) throws {
    _ = NSApplication.shared
    NSApp.setActivationPolicy(.prohibited)

    let fm = FileManager.default
    let dirURL = URL(fileURLWithPath: directory, isDirectory: true)
    try fm.createDirectory(at: dirURL, withIntermediateDirectories: true)

    let now = Date()
    let thresholds = Thresholds.default

    let demoMeters = PacerConfig.demoMeters
    let sampleItems: [(String, ProviderState, [UsageSample])] = demoMeters.map { meter in
        let profile = meter.source.profile ?? "onPace"
        let snap = DemoProvider.snapshot(meterID: meter.id, profile: profile, now: now)
        return (meter.name, ProviderState(snapshot: snap, error: nil, lastAttempt: now), snap.historicalSamples)
    }

    let configs: [(filename: String, appearanceName: NSAppearance.Name, isDark: Bool)] = [
        ("preview-dark.png", .darkAqua, true),
        ("preview-light.png", .aqua, false),
    ]

    for cfg in configs {
        guard let appearance = NSAppearance(named: cfg.appearanceName) else { continue }
        let cards = sampleItems.map {
            UsageCardView(title: $0.0, state: $0.1, samples: $0.2, now: now, thresholds: thresholds)
        }
        let container = MenuPreviewContainerView(cards: cards, isDark: cfg.isDark)
        container.appearance = appearance
        for card in cards { card.appearance = appearance }

        let w = container.bounds.width
        let h = container.bounds.height
        let scale = 2
        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(w) * scale,
            pixelsHigh: Int(h) * scale,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else { continue }
        rep.size = NSSize(width: w, height: h)

        appearance.performAsCurrentDrawingAppearance {
            container.cacheDisplay(in: container.bounds, to: rep)
        }

        if let png = rep.representation(using: .png, properties: [:]) {
            let outURL = dirURL.appendingPathComponent(cfg.filename)
            try png.write(to: outURL)
            print(outURL.path)
        }
    }
}

let arguments = CommandLine.arguments
let sandboxed = AppEnvironment.isSandboxed
let hasExplicitConfig = arguments.contains("--config")
let configURL = PacerConfig.cliConfigURL(arguments: arguments, sandboxed: sandboxed)

if arguments.contains("--help") || arguments.contains("-h") {
    print("""
    SecretAgentPacer \(AppEnvironment.appVersion) — macOS menu bar burn-down pace tracker

    Usage:
      SecretAgentPacer                             Launch menu bar app
      SecretAgentPacer --config <path>             Use a custom config.json path
      SecretAgentPacer --init-config [--force]     Write starter config.json
      SecretAgentPacer --validate-config           Validate config.json & zero-secrets policy
      SecretAgentPacer --dump                      Fetch all enabled meters once and print results
      SecretAgentPacer --schema                    Print JSON Schema for config.json & PacerPayload
      SecretAgentPacer --agent-prompt              Print the Agent Setup Prompt to stdout
      SecretAgentPacer --render-preview <dir>      Render dark/light menu preview PNGs
      SecretAgentPacer --version                   Print version
    """)
    exit(0)
} else if arguments.contains("--version") {
    print(AppEnvironment.appVersion)
    exit(0)
} else if arguments.contains("--schema") {
    print(PacerConfig.jsonSchema())
    exit(0)
} else if arguments.contains("--agent-prompt") {
    print(AgentPrompt.render(
        sandboxed: sandboxed,
        configPath: configURL.path,
        scriptsDirPath: UserScriptProvider.defaultScriptsDirectory()?.path,
        appBinaryPath: AppEnvironment.executablePath
    ))
    exit(0)
} else if let idx = arguments.firstIndex(of: "--render-preview") {
    let dir = (idx + 1 < arguments.count) ? arguments[idx + 1] : "/tmp/secretagentpacer-preview"
    MainActor.assumeIsolated {
        do {
            try renderPreview(to: dir)
            exit(0)
        } catch {
            writeStderr("render-preview failed: \(error)")
            exit(1)
        }
    }
} else if arguments.contains("--init-config") {
    let force = arguments.contains("--force")
    if !force && FileManager.default.fileExists(atPath: configURL.path) {
        writeStderr("config error: file already exists at \(configURL.path) (pass --force to overwrite)")
        exit(1)
    }
    do {
        let cfg = PacerConfig.defaultConfig(sandboxed: sandboxed)
        try cfg.save(to: configURL)
        print(configURL.path)
        exit(0)
    } catch {
        writeStderr("config error: \(error.localizedDescription)")
        exit(1)
    }
} else if arguments.contains("--validate-config") {
    do {
        let cfg = try PacerConfig.load(from: configURL, sandboxed: sandboxed)
        let issues = cfg.validate(sandboxed: sandboxed)
        if !issues.isEmpty {
            for issue in issues {
                writeStderr("validation error: \(issue)")
            }
            exit(1)
        }
        print("OK (\(configURL.path)): \(cfg.meters.count) meter(s), \(cfg.effectiveMeters.count) active")
        exit(0)
    } catch {
        writeStderr("config error: \(error.localizedDescription)")
        exit(1)
    }
} else if arguments.contains("--dump") {
    let cfg: PacerConfig
    do {
        cfg = try PacerConfig.load(from: configURL, sandboxed: sandboxed)
        let issues = cfg.validate(sandboxed: sandboxed)
        if !issues.isEmpty {
            writeStderr("config error: " + issues.joined(separator: "; "))
            exit(1)
        }
    } catch {
        writeStderr("config error: \(error.localizedDescription)")
        exit(1)
    }

    Task {
        let now = Date()
        let thresholds = cfg.resolvedThresholds
        let baseDir = configURL.deletingLastPathComponent()
        let activeMeters = cfg.effectiveMeters
        let providers = await MainActor.run {
            MeterStore.buildProviders(for: activeMeters, configBaseDir: baseDir, sandboxed: sandboxed, thresholds: thresholds)
        }
        for meter in cfg.displayedAllMeters {
            if !cfg.isEnabled || (!cfg.isDemoMode && !meter.isEnabled) {
                print(DumpFormatter.disabledLine(meter: meter))
                continue
            }
            guard let provider = providers[meter.id] else { continue }
            let result: Result<UsageSnapshot, Error>
            do {
                result = .success(try await provider.fetch(now: now))
            } catch {
                result = .failure(error)
            }
            print(DumpFormatter.line(meter: meter, result: result, now: now, thresholds: thresholds))
        }
        exit(0)
    }
    RunLoop.main.run()
} else {
    MainActor.assumeIsolated {
        let app = NSApplication.shared
        let delegate = AppDelegate(
            explicitConfigURL: hasExplicitConfig ? configURL : nil,
            sandboxed: sandboxed
        )
        app.delegate = delegate
        app.setActivationPolicy(.accessory)
        app.run()
    }
}
