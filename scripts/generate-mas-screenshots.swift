#!/usr/bin/env swift
import AppKit
import Foundation

// Generates Apple Mac App Store 2560x1600 (Retina 16:10) screenshots in Dark & Light modes
// from docs/preview-dark.png, docs/preview-light.png, and AppIcon.icns.

let args = CommandLine.arguments
let rootDir = args.count > 1 ? args[1] : FileManager.default.currentDirectoryPath
let outDir = args.count > 2 ? args[2] : (rootDir as NSString).appendingPathComponent("docs/screenshots")

try FileManager.default.createDirectory(atPath: outDir, withIntermediateDirectories: true)

struct Spec {
    let name: String
    let previewFile: String
    let isDark: Bool
    let headline: String
    let subtitle: String
    let bullets: [(String, String)]
}

let specs: [Spec] = [
    Spec(
        name: "mas-dark-2560x1600.png",
        previewFile: "docs/preview-dark.png",
        isDark: true,
        headline: "Know your quota pace\nat a glance.",
        subtitle: "Break-even burn-down graphs for AI coding quotas,\nAPI budgets, and resetting rate limits — right in your menu bar.",
        bullets: [
            ("Break-Even Burn-Down Curves", "Track 30-minute measurements against even pace with live depletion projections."),
            ("Universal JSON Connectors", "Connect HTTP endpoints, Grafana/TimescaleDB, local JSON files, or sandboxed scripts."),
            ("Local-First & Zero Secrets", "No telemetry, no accounts required, and raw API keys in config.json are strictly blocked.")
        ]
    ),
    Spec(
        name: "mas-light-2560x1600.png",
        previewFile: "docs/preview-light.png",
        isDark: false,
        headline: "One menu bar utility.\nEvery resetting budget.",
        subtitle: "Instant Demo Mode out of the box, native Dark & Light themes,\nand a one-click Agent Setup Prompt to configure your meters.",
        bullets: [
            ("Color-Coded Menu Bar Bars", "Green when comfortable, amber on pace, red when projected to run out early."),
            ("Cached Curves on Error", "Upstream outages never blank your graph — last known history stays visible."),
            ("Mac App Store Sandbox Ready", "Security-scoped config folders, macOS Keychain auth, and NSUserUnixTask scripts.")
        ]
    )
]

let iconPath = (rootDir as NSString).appendingPathComponent("Sources/SecretAgentPacer/Resources/AppIcon.icns")
let appIcon = NSImage(contentsOfFile: iconPath)

func drawMicroBars(at origin: NSPoint, isDark: Bool) {
    let heights: [CGFloat] = [0.44, 0.74, 0.28]
    let colors: [NSColor] = [
        NSColor(calibratedRed: 0.96, green: 0.62, blue: 0.16, alpha: 1.0),
        NSColor(calibratedRed: 0.22, green: 0.78, blue: 0.42, alpha: 1.0),
        NSColor(calibratedRed: 0.94, green: 0.30, blue: 0.28, alpha: 1.0)
    ]
    let barW: CGFloat = 7
    let barH: CGFloat = 24
    let gap: CGFloat = 5
    let trackColor = isDark
        ? NSColor.white.withAlphaComponent(0.18)
        : NSColor.black.withAlphaComponent(0.14)

    for i in 0..<heights.count {
        let x = origin.x + CGFloat(i) * (barW + gap)
        let trackRect = NSRect(x: x, y: origin.y, width: barW, height: barH)
        trackColor.setFill()
        NSBezierPath(roundedRect: trackRect, xRadius: 2.5, yRadius: 2.5).fill()

        let fillH = max(5, barH * heights[i])
        let fillRect = NSRect(x: x, y: origin.y, width: barW, height: fillH)
        colors[i].setFill()
        NSBezierPath(roundedRect: fillRect, xRadius: 2.5, yRadius: 2.5).fill()
    }
}

for spec in specs {
    let width = 2560
    let height = 1600
    let previewPath = (rootDir as NSString).appendingPathComponent(spec.previewFile)
    guard let previewImg = NSImage(contentsOfFile: previewPath),
          let previewCG = previewImg.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
        fputs("Missing preview image: \(previewPath)\n", stderr)
        exit(1)
    }

    guard let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: width,
        pixelsHigh: height,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    ) else {
        exit(1)
    }
    rep.size = NSSize(width: width, height: height)

    NSGraphicsContext.saveGraphicsState()
    guard let ctx = NSGraphicsContext(bitmapImageRep: rep) else { exit(1) }
    NSGraphicsContext.current = ctx
    let cg = ctx.cgContext
    cg.interpolationQuality = .high

    // 1. Background gradient
    let bgGradient: NSGradient
    if spec.isDark {
        bgGradient = NSGradient(colors: [
            NSColor(calibratedRed: 0.06, green: 0.07, blue: 0.11, alpha: 1.0),
            NSColor(calibratedRed: 0.09, green: 0.11, blue: 0.17, alpha: 1.0),
            NSColor(calibratedRed: 0.05, green: 0.06, blue: 0.09, alpha: 1.0)
        ])!
    } else {
        bgGradient = NSGradient(colors: [
            NSColor(calibratedRed: 0.90, green: 0.93, blue: 0.98, alpha: 1.0),
            NSColor(calibratedRed: 0.85, green: 0.89, blue: 0.96, alpha: 1.0),
            NSColor(calibratedRed: 0.93, green: 0.95, blue: 0.98, alpha: 1.0)
        ])!
    }
    bgGradient.draw(in: NSRect(x: 0, y: 0, width: width, height: height), angle: -32)

    // Subtle ambient glow behind the dropdown
    let glowColor = spec.isDark
        ? NSColor(calibratedRed: 0.22, green: 0.56, blue: 0.98, alpha: 0.12)
        : NSColor(calibratedRed: 0.20, green: 0.50, blue: 0.95, alpha: 0.10)
    if let radial = NSGradient(starting: glowColor, ending: glowColor.withAlphaComponent(0)) {
        radial.draw(in: NSRect(x: 1120, y: 80, width: 1480, height: 1480), relativeCenterPosition: .zero)
    }

    // 2. Native-style macOS Menu Bar at top (height 56px at 2x = 28pt)
    let menuBarH: CGFloat = 56
    let menuBarRect = NSRect(x: 0, y: CGFloat(height) - menuBarH, width: CGFloat(width), height: menuBarH)
    let menuBarBg = spec.isDark
        ? NSColor(calibratedRed: 0.11, green: 0.12, blue: 0.15, alpha: 0.90)
        : NSColor(calibratedWhite: 0.98, alpha: 0.88)
    menuBarBg.setFill()
    menuBarRect.fill()

    let sepColor = spec.isDark ? NSColor.white.withAlphaComponent(0.10) : NSColor.black.withAlphaComponent(0.10)
    sepColor.setFill()
    NSRect(x: 0, y: CGFloat(height) - menuBarH, width: CGFloat(width), height: 1).fill()

    let barTextColor = spec.isDark ? NSColor.white.withAlphaComponent(0.90) : NSColor.black.withAlphaComponent(0.85)
    let leftAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 26, weight: .semibold),
        .foregroundColor: barTextColor
    ]
    let leftRegularAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 25, weight: .regular),
        .foregroundColor: barTextColor.withAlphaComponent(0.82)
    ]
    ("SecretAgentPacer" as NSString).draw(at: NSPoint(x: 42, y: CGFloat(height) - 43), withAttributes: leftAttrs)
    ("File     Edit     View     Window     Help" as NSString).draw(at: NSPoint(x: 310, y: CGFloat(height) - 42), withAttributes: leftRegularAttrs)

    // Right side menu bar clock + active SecretAgentPacer pill
    let timeStr = "Mon Dec 21   12:18 PM" as NSString
    let timeSize = timeStr.size(withAttributes: leftRegularAttrs)
    timeStr.draw(at: NSPoint(x: CGFloat(width) - timeSize.width - 42, y: CGFloat(height) - 42), withAttributes: leftRegularAttrs)

    let pillW: CGFloat = 68
    let pillH: CGFloat = 42
    let pillX: CGFloat = 2110
    let pillY: CGFloat = CGFloat(height) - menuBarH + (menuBarH - pillH) / 2
    let pillColor = spec.isDark ? NSColor.white.withAlphaComponent(0.16) : NSColor.black.withAlphaComponent(0.10)
    pillColor.setFill()
    NSBezierPath(roundedRect: NSRect(x: pillX, y: pillY, width: pillW, height: pillH), xRadius: 9, yRadius: 9).fill()
    drawMicroBars(at: NSPoint(x: pillX + 18, y: pillY + 9), isDark: spec.isDark)

    // 3. Crop the rounded menu card cleanly from preview PNG (remove outer 26px padding on each side)
    let cropInset = 26
    let cropRect = CGRect(
        x: cropInset,
        y: cropInset,
        width: previewCG.width - cropInset * 2,
        height: previewCG.height - cropInset * 2
    )
    if let cropped = previewCG.cropping(to: cropRect) {
        let targetH: CGFloat = 1476
        let aspect = CGFloat(cropped.width) / CGFloat(cropped.height)
        let targetW = round(targetH * aspect)
        let menuX = pillX + pillW - targetW + 30
        let menuY = CGFloat(height) - menuBarH - targetH - 18
        let targetRect = NSRect(x: menuX, y: menuY, width: targetW, height: targetH)

        cg.saveGState()
        let shadow = NSShadow()
        shadow.shadowOffset = NSSize(width: 0, height: -18)
        shadow.shadowBlurRadius = 48
        shadow.shadowColor = NSColor.black.withAlphaComponent(spec.isDark ? 0.65 : 0.25)
        shadow.set()

        let clipPath = NSBezierPath(roundedRect: targetRect, xRadius: 20, yRadius: 20)
        (spec.isDark ? NSColor(calibratedWhite: 0.16, alpha: 1) : NSColor(calibratedWhite: 0.965, alpha: 1)).setFill()
        clipPath.fill()
        cg.restoreGState()

        cg.saveGState()
        clipPath.addClip()
        cg.draw(cropped, in: targetRect)
        cg.restoreGState()

        let borderColor = spec.isDark ? NSColor.white.withAlphaComponent(0.14) : NSColor.black.withAlphaComponent(0.12)
        borderColor.setStroke()
        clipPath.lineWidth = 2
        clipPath.stroke()
    }

    // 4. Left-column marketing typography
    let leftX: CGFloat = 140
    let textMaxW: CGFloat = 1020
    var cursorY: CGFloat = CGFloat(height) - 210

    if let icon = appIcon {
        let iconRect = NSRect(x: leftX, y: cursorY - 128, width: 128, height: 128)
        icon.draw(in: iconRect)
        let badgeAttrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 36, weight: .bold),
            .foregroundColor: spec.isDark ? NSColor.white : NSColor(calibratedWhite: 0.10, alpha: 1)
        ]
        let subBadgeAttrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 24, weight: .medium),
            .foregroundColor: spec.isDark ? NSColor.white.withAlphaComponent(0.62) : NSColor.black.withAlphaComponent(0.55)
        ]
        ("SecretAgentPacer" as NSString).draw(at: NSPoint(x: leftX + 152, y: cursorY - 62), withAttributes: badgeAttrs)
        ("macOS Menu Bar Utility · Open Source" as NSString).draw(at: NSPoint(x: leftX + 152, y: cursorY - 102), withAttributes: subBadgeAttrs)
        cursorY -= 190
    }

    let primaryText = spec.isDark ? NSColor.white : NSColor(calibratedRed: 0.07, green: 0.09, blue: 0.14, alpha: 1.0)
    let secondaryText = spec.isDark ? NSColor.white.withAlphaComponent(0.74) : NSColor(calibratedRed: 0.20, green: 0.24, blue: 0.32, alpha: 1.0)

    let headPara = NSMutableParagraphStyle()
    headPara.lineSpacing = 8
    let headAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 78, weight: .bold),
        .foregroundColor: primaryText,
        .paragraphStyle: headPara
    ]
    let headRect = (spec.headline as NSString).boundingRect(
        with: NSSize(width: textMaxW, height: 400),
        options: [.usesLineFragmentOrigin],
        attributes: headAttrs
    )
    (spec.headline as NSString).draw(
        in: NSRect(x: leftX, y: cursorY - headRect.height, width: textMaxW, height: headRect.height + 8),
        withAttributes: headAttrs
    )
    cursorY -= headRect.height + 34

    let subPara = NSMutableParagraphStyle()
    subPara.lineSpacing = 8
    let subAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 32, weight: .regular),
        .foregroundColor: secondaryText,
        .paragraphStyle: subPara
    ]
    let subRect = (spec.subtitle as NSString).boundingRect(
        with: NSSize(width: textMaxW, height: 300),
        options: [.usesLineFragmentOrigin],
        attributes: subAttrs
    )
    (spec.subtitle as NSString).draw(
        in: NSRect(x: leftX, y: cursorY - subRect.height, width: textMaxW, height: subRect.height + 8),
        withAttributes: subAttrs
    )
    cursorY -= subRect.height + 72

    // Feature cards
    let dotColors: [NSColor] = [
        NSColor(calibratedRed: 0.96, green: 0.62, blue: 0.16, alpha: 1.0),
        NSColor(calibratedRed: 0.22, green: 0.78, blue: 0.42, alpha: 1.0),
        NSColor(calibratedRed: 0.32, green: 0.62, blue: 0.98, alpha: 1.0)
    ]

    for (idx, item) in spec.bullets.enumerated() {
        let cardH: CGFloat = 152
        let cardRect = NSRect(x: leftX, y: cursorY - cardH, width: textMaxW - 40, height: cardH)
        let cardBg = spec.isDark
            ? NSColor.white.withAlphaComponent(0.055)
            : NSColor.white.withAlphaComponent(0.72)
        cardBg.setFill()
        let path = NSBezierPath(roundedRect: cardRect, xRadius: 20, yRadius: 20)
        path.fill()
        (spec.isDark ? NSColor.white.withAlphaComponent(0.10) : NSColor.black.withAlphaComponent(0.07)).setStroke()
        path.lineWidth = 1.5
        path.stroke()

        // Accent dot
        dotColors[idx % dotColors.count].setFill()
        NSBezierPath(ovalIn: NSRect(x: cardRect.minX + 30, y: cardRect.maxY - 56, width: 18, height: 18)).fill()

        let titleAttrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 30, weight: .semibold),
            .foregroundColor: primaryText
        ]
        let descPara = NSMutableParagraphStyle()
        descPara.lineSpacing = 4
        let descAttrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 25, weight: .regular),
            .foregroundColor: secondaryText,
            .paragraphStyle: descPara
        ]
        (item.0 as NSString).draw(at: NSPoint(x: cardRect.minX + 64, y: cardRect.maxY - 66), withAttributes: titleAttrs)
        (item.1 as NSString).draw(
            in: NSRect(x: cardRect.minX + 64, y: cardRect.minY + 18, width: cardRect.width - 96, height: 68),
            withAttributes: descAttrs
        )
        cursorY -= cardH + 26
    }

    NSGraphicsContext.restoreGraphicsState()

    guard let png = rep.representation(using: .png, properties: [:]) else { exit(1) }
    let outPath = (outDir as NSString).appendingPathComponent(spec.name)
    try png.write(to: URL(fileURLWithPath: outPath))
    print("Wrote \(outPath) (\(width)x\(height))")
}
