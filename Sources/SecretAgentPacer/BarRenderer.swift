import AppKit
import PacerCore

extension PaceLevel {
    var color: NSColor {
        switch self {
        case .red: .systemRed
        case .amber: .systemOrange
        case .ok: .systemGreen
        case .unknown: .systemGray
        }
    }
}

enum BarRenderer {
    struct Bar {
        var fill: Double?   // 0...1, nil = no data yet
        var level: PaceLevel
    }

    static func imageWidth(barCount: Int) -> CGFloat {
        guard barCount > 0 else { return 16 }
        let barW: CGFloat = 5, gap: CGFloat = 3
        let total = CGFloat(barCount) * barW + CGFloat(barCount - 1) * gap
        return max(16, total + 3)
    }

    static func statusItemLength(barCount: Int) -> CGFloat {
        imageWidth(barCount: barCount) + 6
    }

    /// Accent pill with a label, shown instead of bars when no real meters are active.
    /// White text on dark accent colors, near-black text on light ones (WCAG relative luminance).
    static func pillTextColor(on background: NSColor) -> NSColor {
        guard let rgb = background.usingColorSpace(.sRGB) else { return .white }
        func linear(_ c: CGFloat) -> CGFloat { c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
        let luminance = 0.2126 * linear(rgb.redComponent) + 0.7152 * linear(rgb.greenComponent) + 0.0722 * linear(rgb.blueComponent)
        return luminance > 0.4 ? NSColor(white: 0.1, alpha: 1) : .white
    }

    static func setupImage(label: String) -> NSImage {
        let font = NSFont.systemFont(ofSize: 11, weight: .semibold)
        let sizingAttrs: [NSAttributedString.Key: Any] = [.font: font]
        let textSize = (label as NSString).size(withAttributes: sizingAttrs)
        let size = NSSize(width: ceil(textSize.width) + 16, height: 18)
        let img = NSImage(size: size, flipped: false) { rect in
            let accent = NSColor.controlAccentColor
            accent.setFill()
            NSBezierPath(roundedRect: rect.insetBy(dx: 0, dy: 1), xRadius: 8, yRadius: 8).fill()
            let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: pillTextColor(on: accent)]
            (label as NSString).draw(
                at: NSPoint(x: (rect.width - textSize.width) / 2, y: (rect.height - textSize.height) / 2),
                withAttributes: attrs)
            return true
        }
        img.isTemplate = false
        return img
    }

    static func image(_ bars: [Bar]) -> NSImage {
        let size = NSSize(width: imageWidth(barCount: bars.count), height: 18)
        let img = NSImage(size: size, flipped: false) { _ in
            let barW: CGFloat = 5, gap: CGFloat = 3, h: CGFloat = 16, y0: CGFloat = 1
            if bars.isEmpty {
                let rect = NSRect(x: (size.width - barW) / 2, y: y0, width: barW, height: h)
                let path = NSBezierPath(roundedRect: rect, xRadius: 1.5, yRadius: 1.5)
                NSColor.labelColor.withAlphaComponent(0.12).setFill()
                path.fill()
                NSColor.labelColor.withAlphaComponent(0.35).setStroke()
                path.lineWidth = 1
                path.stroke()
                return true
            }
            let total = CGFloat(bars.count) * barW + CGFloat(max(0, bars.count - 1)) * gap
            var x = (size.width - total) / 2
            for bar in bars {
                NSColor.labelColor.withAlphaComponent(0.2).setFill()
                NSBezierPath(roundedRect: NSRect(x: x, y: y0, width: barW, height: h), xRadius: 1.5, yRadius: 1.5).fill()
                let f = min(1, max(0, bar.fill ?? 0))
                let fh = bar.fill == nil ? 2 : max(2, h * f)
                bar.level.color.setFill()
                NSBezierPath(roundedRect: NSRect(x: x, y: y0, width: barW, height: fh), xRadius: 1.5, yRadius: 1.5).fill()
                x += barW + gap
            }
            return true
        }
        img.isTemplate = false
        return img
    }
}
