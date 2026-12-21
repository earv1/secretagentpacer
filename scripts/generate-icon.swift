#!/usr/bin/env swift
import AppKit
import Foundation

// Deterministic vector-rendered macOS App Icon for SecretAgentPacer:
// Deep obsidian macOS squircle + dashed break-even diagonal + glowing emerald burn-down curve + measurement dots.

func renderIcon(size px: Int) -> NSBitmapImageRep {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: px,
        pixelsHigh: px,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    let s = CGFloat(px)
    rep.size = NSSize(width: s, height: s)

    NSGraphicsContext.saveGraphicsState()
    let ctx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = ctx
    let cg = ctx.cgContext

    // Transparent canvas
    cg.clear(CGRect(x: 0, y: 0, width: s, height: s))

    // Standard macOS icon inset (~10%) and rounded-rect squircle approximation
    let inset = s * 0.095
    let cardRect = CGRect(x: inset, y: inset, width: s - inset * 2, height: s - inset * 2)
    let radius = cardRect.width * 0.225
    let cardPath = CGPath(roundedRect: cardRect, cornerWidth: radius, cornerHeight: radius, transform: nil)

    // Subtle outer drop shadow
    cg.saveGState()
    cg.setShadow(offset: CGSize(width: 0, height: -s * 0.015), blur: s * 0.035, color: NSColor.black.withAlphaComponent(0.38).cgColor)
    cg.addPath(cardPath)
    cg.setFillColor(NSColor(calibratedRed: 0.08, green: 0.10, blue: 0.13, alpha: 1.0).cgColor)
    cg.fillPath()
    cg.restoreGState()

    // Clip to card
    cg.saveGState()
    cg.addPath(cardPath)
    cg.clip()

    // Background rich gradient (deep slate -> midnight indigo)
    let bgColors = [
        NSColor(calibratedRed: 0.12, green: 0.15, blue: 0.20, alpha: 1.0).cgColor,
        NSColor(calibratedRed: 0.055, green: 0.07, blue: 0.10, alpha: 1.0).cgColor,
    ] as CFArray
    if let grad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: bgColors, locations: [0, 1]) {
        cg.drawLinearGradient(
            grad,
            start: CGPoint(x: cardRect.midX, y: cardRect.maxY),
            end: CGPoint(x: cardRect.midX, y: cardRect.minY),
            options: []
        )
    }

    // Subtle plot gridlines
    let pad = cardRect.width * 0.16
    let plot = CGRect(
        x: cardRect.minX + pad,
        y: cardRect.minY + pad,
        width: cardRect.width - pad * 2,
        height: cardRect.height - pad * 2
    )

    cg.setStrokeColor(NSColor.white.withAlphaComponent(0.10).cgColor)
    cg.setLineWidth(max(1, s * 0.004))
    for frac in [CGFloat(0.0), 0.5, 1.0] {
        let y = plot.minY + frac * plot.height
        cg.move(to: CGPoint(x: plot.minX, y: y))
        cg.addLine(to: CGPoint(x: plot.maxX, y: y))
    }
    cg.strokePath()

    // Helper: normalized plot coords (x: 0..1 left-to-right, y: 0..1 bottom-to-top)
    func pt(_ nx: CGFloat, _ ny: CGFloat) -> CGPoint {
        CGPoint(x: plot.minX + nx * plot.width, y: plot.minY + ny * plot.height)
    }

    // Dashed break-even diagonal from (0,1) to (1,0)
    cg.saveGState()
    cg.setStrokeColor(NSColor.white.withAlphaComponent(0.36).cgColor)
    cg.setLineWidth(max(1.2, s * 0.012))
    cg.setLineDash(phase: 0, lengths: [s * 0.028, s * 0.022])
    cg.setLineCap(.round)
    cg.move(to: pt(0.0, 1.0))
    cg.addLine(to: pt(1.0, 0.0))
    cg.strokePath()
    cg.restoreGState()

    // Measured burn-down curve points (staying ahead of pace -> emerald green!)
    let curve: [(CGFloat, CGFloat)] = [
        (0.00, 1.00),
        (0.16, 0.91),
        (0.32, 0.85),
        (0.48, 0.72),
        (0.64, 0.61),
    ]
    let curvePts = curve.map { pt($0.0, $0.1) }
    let emerald = NSColor(calibratedRed: 0.18, green: 0.84, blue: 0.49, alpha: 1.0)
    let cyanAccent = NSColor(calibratedRed: 0.25, green: 0.90, blue: 0.65, alpha: 1.0)

    // Soft area fill under burn-down curve
    cg.saveGState()
    let area = CGMutablePath()
    area.move(to: curvePts[0])
    for p in curvePts.dropFirst() { area.addLine(to: p) }
    area.addLine(to: CGPoint(x: curvePts.last!.x, y: plot.minY))
    area.addLine(to: CGPoint(x: curvePts[0].x, y: plot.minY))
    area.closeSubpath()
    cg.addPath(area)
    cg.clip()
    let areaColors = [
        emerald.withAlphaComponent(0.34).cgColor,
        emerald.withAlphaComponent(0.02).cgColor,
    ] as CFArray
    if let aGrad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: areaColors, locations: [0, 1]) {
        cg.drawLinearGradient(
            aGrad,
            start: CGPoint(x: plot.midX, y: plot.maxY),
            end: CGPoint(x: plot.midX, y: plot.minY),
            options: []
        )
    }
    cg.restoreGState()

    // Dashed projection to window end (1.0, 0.36)
    cg.saveGState()
    cg.setStrokeColor(cyanAccent.withAlphaComponent(0.85).cgColor)
    cg.setLineWidth(max(1.5, s * 0.018))
    cg.setLineDash(phase: 0, lengths: [s * 0.032, s * 0.024])
    cg.setLineCap(.round)
    cg.move(to: curvePts.last!)
    cg.addLine(to: pt(1.0, 0.36))
    cg.strokePath()
    cg.restoreGState()

    // Solid bold measured usage line with soft glow
    cg.saveGState()
    cg.setShadow(offset: .zero, blur: s * 0.025, color: emerald.withAlphaComponent(0.65).cgColor)
    cg.setStrokeColor(emerald.cgColor)
    cg.setLineWidth(max(2.0, s * 0.028))
    cg.setLineJoin(.round)
    cg.setLineCap(.round)
    cg.move(to: curvePts[0])
    for p in curvePts.dropFirst() { cg.addLine(to: p) }
    cg.strokePath()
    cg.restoreGState()

    // Crisp uniform white-ringed measurement dots (signature SecretAgentPacer look)
    let outerD = max(3.5, s * 0.072)
    let innerD = outerD * 0.68
    for p in curvePts {
        cg.setFillColor(NSColor.white.withAlphaComponent(0.96).cgColor)
        cg.fillEllipse(in: CGRect(x: p.x - outerD * 0.5, y: p.y - outerD * 0.5, width: outerD, height: outerD))
        cg.setFillColor(emerald.cgColor)
        cg.fillEllipse(in: CGRect(x: p.x - innerD * 0.5, y: p.y - innerD * 0.5, width: innerD, height: innerD))
    }

    // Inner glass rim highlight
    cg.addPath(cardPath)
    cg.setStrokeColor(NSColor.white.withAlphaComponent(0.14).cgColor)
    cg.setLineWidth(max(1, s * 0.008))
    cg.strokePath()

    cg.restoreGState()
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

let args = CommandLine.arguments
let outDir = args.count > 1 ? args[1] : "Sources/SecretAgentPacer/Resources"
let fm = FileManager.default
let outURL = URL(fileURLWithPath: outDir, isDirectory: true)
let iconsetURL = outURL.appendingPathComponent("AppIcon.iconset", isDirectory: true)
try fm.createDirectory(at: iconsetURL, withIntermediateDirectories: true)

let specs: [(String, Int)] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
]

for (name, px) in specs {
    let rep = renderIcon(size: px)
    let data = rep.representation(using: .png, properties: [:])!
    try data.write(to: iconsetURL.appendingPathComponent(name))
}

let icnsURL = outURL.appendingPathComponent("AppIcon.icns")
let proc = Process()
proc.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
proc.arguments = ["-c", "icns", "-o", icnsURL.path, iconsetURL.path]
try proc.run()
proc.waitUntilExit()
guard proc.terminationStatus == 0 else {
    fputs("iconutil failed with status \(proc.terminationStatus)\n", stderr)
    exit(1)
}
try? fm.removeItem(at: iconsetURL)
print("Generated \(icnsURL.path)")
