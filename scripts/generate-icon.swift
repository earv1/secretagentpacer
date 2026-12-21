#!/usr/bin/env swift
import AppKit
import Foundation

// Renders SecretAgentPacer's macOS AppIcon.icns from Sources/SecretAgentPacer/Resources/AppIcon-source.png,
// framed inside a standard macOS squircle with balanced padding, drop shadow, and subtle rim highlight.

func loadSourceCGImage(at url: URL) -> CGImage {
    guard let src = CGImageSourceCreateWithURL(url as CFURL, nil),
          let cgImage = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        fputs("Failed to load source icon PNG at \(url.path)\n", stderr)
        exit(1)
    }
    return cgImage
}

func renderIcon(from source: CGImage, size px: Int) -> NSBitmapImageRep {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: px,
        pixelsHigh: px,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .calibratedRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    let s = CGFloat(px)
    rep.size = NSSize(width: s, height: s)

    NSGraphicsContext.saveGraphicsState()
    let ctx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = ctx
    let cg = ctx.cgContext
    cg.interpolationQuality = .high

    // Transparent outer canvas
    cg.clear(CGRect(x: 0, y: 0, width: s, height: s))

    // Standard macOS Big Sur+ squircle inset (~9.5%) and corner radius (22.5% of card width)
    let inset = s * 0.095
    let cardRect = CGRect(x: inset, y: inset, width: s - inset * 2, height: s - inset * 2)
    let radius = cardRect.width * 0.225
    let cardPath = CGPath(roundedRect: cardRect, cornerWidth: radius, cornerHeight: radius, transform: nil)

    // Matching charcoal backdrop color (#14161A)
    let bgColor = NSColor(srgbRed: 20.0 / 255.0, green: 22.0 / 255.0, blue: 26.0 / 255.0, alpha: 1.0).cgColor

    // Outer drop shadow
    cg.saveGState()
    cg.setShadow(
        offset: CGSize(width: 0, height: -s * 0.015),
        blur: s * 0.032,
        color: NSColor.black.withAlphaComponent(0.38).cgColor
    )
    cg.addPath(cardPath)
    cg.setFillColor(bgColor)
    cg.fillPath()
    cg.restoreGState()

    // Clip to squircle and draw source artwork centered with balanced breathing room
    cg.saveGState()
    cg.addPath(cardPath)
    cg.clip()

    cg.setFillColor(bgColor)
    cg.fill(cardRect)

    let drawSize = s * 0.90
    let drawX = (s - drawSize) * 0.5
    // Source artwork's bounding box sits slightly above center; shift down by 1.4% to center visually
    let drawY = (s - drawSize) * 0.5 - s * 0.014
    cg.draw(source, in: CGRect(x: drawX, y: drawY, width: drawSize, height: drawSize))

    // Subtle glass rim highlight so the dark squircle edge stays crisp on dark wallpapers
    cg.addPath(cardPath)
    cg.setStrokeColor(NSColor.white.withAlphaComponent(0.13).cgColor)
    cg.setLineWidth(max(1.0, s * 0.007))
    cg.strokePath()

    cg.restoreGState()
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

let args = CommandLine.arguments
let outDir = args.count > 1 ? args[1] : "Sources/SecretAgentPacer/Resources"
let fm = FileManager.default
let outURL = URL(fileURLWithPath: outDir, isDirectory: true)
let sourceURL = args.count > 2
    ? URL(fileURLWithPath: args[2])
    : outURL.appendingPathComponent("AppIcon-source.png")

let sourceImage = loadSourceCGImage(at: sourceURL)
let iconsetURL = outURL.appendingPathComponent("AppIcon.iconset", isDirectory: true)
try? fm.removeItem(at: iconsetURL)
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
    let rep = renderIcon(from: sourceImage, size: px)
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
print("Generated \(icnsURL.path) from \(sourceURL.path)")
