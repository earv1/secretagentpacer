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
        let menuWidth = CGFloat(cards.first?.intrinsicContentSize.width ?? 624)
        var y: CGFloat = 6
        var seps: [CGFloat] = []

        for card in cards {
            let h = card.intrinsicContentSize.height
            card.frame = CGRect(x: outerPad, y: outerPad + y, width: menuWidth, height: h)
            y += h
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

            let border = NSColor.labelColor.withAlphaComponent(isDark ? 0.16 : 0.12)
            border.setStroke()
            let borderPath = NSBezierPath(roundedRect: menuRect.insetBy(dx: 0.5, dy: 0.5), xRadius: 9.5, yRadius: 9.5)
            borderPath.lineWidth = 1
            borderPath.stroke()
        }

        let sepColor = NSColor.labelColor.withAlphaComponent(isDark ? 0.11 : 0.09)
        sepColor.setFill()
        for sepY in separatorYs {
            NSRect(x: menuRect.minX + 12, y: sepY, width: menuRect.width - 24, height: 1).fill()
        }

        let textFont = NSFont.systemFont(ofSize: 13, weight: .regular)
        let trailingFont = NSFont.systemFont(ofSize: 12, weight: .regular)
        for item in footerItems {
            let titleAttr = NSAttributedString(
                string: item.title,
                attributes: [.font: textFont, .foregroundColor: NSColor.labelColor]
            )
            titleAttr.draw(at: NSPoint(x: menuRect.minX + 16, y: item.y + 3))
            if let trailing = item.trailing {
                let trAttr = NSAttributedString(
                    string: trailing,
                    attributes: [.font: trailingFont, .foregroundColor: NSColor.secondaryLabelColor]
                )
                let trSize = trAttr.size()
                trAttr.draw(at: NSPoint(x: menuRect.maxX - 16 - ceil(trSize.width), y: item.y + 3.5))
            }
        }
    }
}

@MainActor
private func renderPreview(to dirPath: String) throws {
    let dirURL = URL(fileURLWithPath: dirPath, isDirectory: true)
    try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)

    let now = Date()
    let snapshot = try RustAppController.demoPreviewSnapshot(includeOnboarding: false, sandboxed: false, now: now)
    let models = snapshot.menu.items.compactMap { item -> UsageCardModel? in
        if case .usageCard(let model) = item { return model }
        return nil
    }

    let configs: [(filename: String, appearanceName: NSAppearance.Name, isDark: Bool)] = [
        ("preview-dark.png", .darkAqua, true),
        ("preview-light.png", .aqua, false),
    ]

    for cfg in configs {
        guard let appearance = NSAppearance(named: cfg.appearanceName) else { continue }
        let cards = models.map { UsageCardView(model: $0) }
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

        NSGraphicsContext.saveGraphicsState()
        NSAppearance.current = appearance
        guard let ctx = NSGraphicsContext(bitmapImageRep: rep) else {
            NSGraphicsContext.restoreGraphicsState()
            continue
        }
        NSGraphicsContext.current = ctx
        container.layoutSubtreeIfNeeded()
        container.displayIgnoringOpacity(container.bounds, in: ctx)
        ctx.flushGraphics()
        NSGraphicsContext.restoreGraphicsState()

        if let png = rep.representation(using: .png, properties: [:]) {
            let outURL = dirURL.appendingPathComponent(cfg.filename)
            try png.write(to: outURL)
            print(outURL.path)
        }
    }
}

let arguments = CommandLine.arguments
let sandboxed = AppEnvironment.isSandboxed
let hasConfigFlag = arguments.firstIndex(of: "--config").map { $0 + 1 < arguments.count } ?? false
let hasConfigEnv = !(ProcessInfo.processInfo.environment[PacerConfig.configEnvVar]?
    .trimmingCharacters(in: .whitespacesAndNewlines)
    .isEmpty ?? true)
let hasExplicitConfig = !sandboxed && (hasConfigFlag || hasConfigEnv)
let configURL = PacerConfig.cliConfigURL(arguments: arguments, sandboxed: sandboxed)

if let idx = arguments.firstIndex(of: "--render-preview") {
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
}

do {
    let cliOutcome = try RustCLI.run(
        args: Array(arguments.dropFirst()),
        appVersion: AppEnvironment.appVersion,
        appBinaryPath: AppEnvironment.executablePath,
        scriptsDirPath: UserScriptProvider.defaultScriptsDirectory()?.path,
        defaultSandboxed: sandboxed,
        platform: sandboxed ? .macOSSandboxed : .macOSDirect
    )
    if cliOutcome.handled {
        if !cliOutcome.stdout.isEmpty {
            FileHandle.standardOutput.write(Data(cliOutcome.stdout.utf8))
        }
        if !cliOutcome.stderr.isEmpty {
            FileHandle.standardError.write(Data(cliOutcome.stderr.utf8))
        }
        exit(cliOutcome.exitCode)
    }
} catch {
    writeStderr("cli error: \(error.localizedDescription)")
    exit(1)
}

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
