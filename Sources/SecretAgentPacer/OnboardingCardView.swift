import AppKit
import PacerCore

/// Accent-tinted card shown at the top of the menu while no real meters are active.
final class OnboardingCardView: NSView {
    private static let inset: CGFloat = 16
    private static let cardInset: CGFloat = 8
    private static let pad: CGFloat = 14
    private static let titleFont = NSFont.systemFont(ofSize: 14, weight: .semibold)
    private static let subtitleFont = NSFont.systemFont(ofSize: 12, weight: .regular)
    private static let stepFont = NSFont.systemFont(ofSize: 12, weight: .regular)
    private static let numberFont = NSFont.systemFont(ofSize: 11, weight: .bold)
    private static let badgeSize: CGFloat = 18

    private let guidance: OnboardingGuidance
    private let totalHeight: CGFloat
    private let titleRect: CGRect
    private let subtitleRect: CGRect
    private let stepRects: [CGRect]

    init(guidance: OnboardingGuidance) {
        self.guidance = guidance
        let width = UsageCardView.cardWidth
        let textX = Self.cardInset + Self.pad
        let contentWidth = width - 2 * textX
        let stepTextX = textX + Self.badgeSize + 8
        let stepWidth = width - Self.cardInset - Self.pad - stepTextX

        func measure(_ s: String, _ font: NSFont, _ w: CGFloat) -> CGFloat {
            let r = (s as NSString).boundingRect(
                with: NSSize(width: w, height: .greatestFiniteMagnitude),
                options: [.usesLineFragmentOrigin, .usesFontLeading],
                attributes: [.font: font])
            return ceil(r.height)
        }

        var y = Self.cardInset + Self.pad
        let th = measure(guidance.title, Self.titleFont, contentWidth)
        titleRect = CGRect(x: textX, y: y, width: contentWidth, height: th)
        y += th + 3
        let sh = measure(guidance.subtitle, Self.subtitleFont, contentWidth)
        subtitleRect = CGRect(x: textX, y: y, width: contentWidth, height: sh)
        y += sh + 10
        var rects: [CGRect] = []
        for step in guidance.steps {
            let h = max(Self.badgeSize, measure(step, Self.stepFont, stepWidth))
            rects.append(CGRect(x: stepTextX, y: y, width: stepWidth, height: h))
            y += h + 7
        }
        stepRects = rects
        totalHeight = ceil(y - 7 + Self.pad + Self.cardInset)

        super.init(frame: NSRect(x: 0, y: 0, width: width, height: totalHeight))
        autoresizingMask = []
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override var isFlipped: Bool { true }
    override var intrinsicContentSize: NSSize { NSSize(width: UsageCardView.cardWidth, height: totalHeight) }

    private var isDark: Bool {
        NSAppearance.currentDrawing().bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    override func draw(_ dirtyRect: NSRect) {
        let accent = NSColor.controlAccentColor
        let card = NSRect(x: Self.cardInset, y: Self.cardInset,
                          width: bounds.width - 2 * Self.cardInset,
                          height: totalHeight - 2 * Self.cardInset)
        let path = NSBezierPath(roundedRect: card, xRadius: 10, yRadius: 10)
        accent.withAlphaComponent(isDark ? 0.16 : 0.10).setFill()
        path.fill()
        accent.withAlphaComponent(0.65).setStroke()
        path.lineWidth = 1.5
        path.stroke()

        (guidance.title as NSString).draw(
            in: titleRect, withAttributes: [.font: Self.titleFont, .foregroundColor: NSColor.labelColor])
        (guidance.subtitle as NSString).draw(
            in: subtitleRect, withAttributes: [.font: Self.subtitleFont, .foregroundColor: NSColor.secondaryLabelColor])

        for (index, rect) in stepRects.enumerated() {
            let badge = NSRect(x: Self.cardInset + Self.pad, y: rect.minY, width: Self.badgeSize, height: Self.badgeSize)
            accent.setFill()
            NSBezierPath(ovalIn: badge).fill()
            let num = "\(index + 1)" as NSString
            let attrs: [NSAttributedString.Key: Any] = [.font: Self.numberFont, .foregroundColor: NSColor.white]
            let size = num.size(withAttributes: attrs)
            num.draw(at: NSPoint(x: badge.midX - size.width / 2, y: badge.midY - size.height / 2), withAttributes: attrs)
            let stepAttrs: [NSAttributedString.Key: Any] = [.font: Self.stepFont, .foregroundColor: NSColor.labelColor]
            let textHeight = ceil((guidance.steps[index] as NSString).boundingRect(
                with: NSSize(width: rect.width, height: .greatestFiniteMagnitude),
                options: [.usesLineFragmentOrigin],
                attributes: stepAttrs).height)
            // Center short (single-line) text vertically against the 18pt badge.
            var textRect = rect
            textRect.origin.y += max(0, (rect.height - textHeight) / 2)
            textRect.size.height = min(rect.height, textHeight)
            (guidance.steps[index] as NSString).draw(in: textRect, withAttributes: stepAttrs)
        }
    }
}
