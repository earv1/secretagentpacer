import AppKit
import PacerCore

extension SemanticColor {
    var nsColor: NSColor {
        switch self {
        case .accent: .controlAccentColor
        case .ok: .systemGreen
        case .amber: .systemOrange
        case .red: .systemRed
        case .unknown: .systemGray
        case .labelPrimary: .labelColor
        case .labelSecondary: .secondaryLabelColor
        case .bannerSuccess: .systemGreen
        case .bannerError: .systemRed
        }
    }
}

enum BarRenderer {
    static func statusItemLength(for spec: StatusBarSpec) -> CGFloat {
        switch spec.visual {
        case .setupPill(let label, _, _, _):
            let font = NSFont.systemFont(ofSize: 11, weight: .semibold)
            let textSize = (label as NSString).size(withAttributes: [.font: font])
            return ceil(textSize.width) + 16 + 6
        case .emptyOutline(_, _, _, let itemLength, _):
            return CGFloat(itemLength)
        case .bars(_, _, _, let itemLength, _):
            return CGFloat(itemLength)
        }
    }

    /// White text on dark accent colors, near-black text on light ones (WCAG relative luminance).
    static func pillTextColor(on background: NSColor) -> NSColor {
        guard let rgb = background.usingColorSpace(.sRGB) else { return .white }
        func linear(_ c: CGFloat) -> CGFloat { c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
        let luminance = 0.2126 * linear(rgb.redComponent) + 0.7152 * linear(rgb.greenComponent) + 0.0722 * linear(rgb.blueComponent)
        return luminance > 0.4 ? NSColor(white: 0.1, alpha: 1) : .white
    }

    static func image(for spec: StatusBarSpec) -> NSImage {
        switch spec.visual {
        case .setupPill(let label, let color, let cornerRadius, let height):
            let font = NSFont.systemFont(ofSize: 11, weight: .semibold)
            let textSize = (label as NSString).size(withAttributes: [.font: font])
            let size = NSSize(width: ceil(textSize.width) + 16, height: CGFloat(height))
            let img = NSImage(size: size, flipped: false) { rect in
                let accent = color.nsColor
                accent.setFill()
                NSBezierPath(
                    roundedRect: rect.insetBy(dx: 0, dy: 1),
                    xRadius: CGFloat(cornerRadius),
                    yRadius: CGFloat(cornerRadius)
                ).fill()
                let attrs: [NSAttributedString.Key: Any] = [
                    .font: font,
                    .foregroundColor: pillTextColor(on: accent),
                ]
                (label as NSString).draw(
                    at: NSPoint(x: (rect.width - textSize.width) / 2, y: (rect.height - textSize.height) / 2),
                    withAttributes: attrs
                )
                return true
            }
            img.isTemplate = false
            return img

        case .emptyOutline(let barRect, let cornerRadius, let imageWidth, _, let height):
            let size = NSSize(width: CGFloat(imageWidth), height: CGFloat(height))
            let img = NSImage(size: size, flipped: false) { _ in
                let path = NSBezierPath(
                    roundedRect: barRect.cgRect,
                    xRadius: CGFloat(cornerRadius),
                    yRadius: CGFloat(cornerRadius)
                )
                NSColor.labelColor.withAlphaComponent(0.12).setFill()
                path.fill()
                NSColor.labelColor.withAlphaComponent(0.35).setStroke()
                path.lineWidth = 1
                path.stroke()
                return true
            }
            img.isTemplate = false
            return img

        case .bars(let bars, let cornerRadius, let imageWidth, _, let height):
            let size = NSSize(width: CGFloat(imageWidth), height: CGFloat(height))
            let img = NSImage(size: size, flipped: false) { _ in
                for bar in bars {
                    let bgRect = NSRect(x: bar.x, y: bar.y, width: bar.width, height: bar.height)
                    NSColor.labelColor.withAlphaComponent(0.2).setFill()
                    NSBezierPath(
                        roundedRect: bgRect,
                        xRadius: CGFloat(cornerRadius),
                        yRadius: CGFloat(cornerRadius)
                    ).fill()

                    let fgRect = NSRect(x: bar.x, y: bar.y, width: bar.width, height: bar.fillHeight)
                    bar.color.nsColor.setFill()
                    NSBezierPath(
                        roundedRect: fgRect,
                        xRadius: CGFloat(cornerRadius),
                        yRadius: CGFloat(cornerRadius)
                    ).fill()
                }
                return true
            }
            img.isTemplate = false
            return img
        }
    }
}
