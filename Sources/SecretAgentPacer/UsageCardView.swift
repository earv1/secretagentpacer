import AppKit
import PacerCore

@MainActor
final class UsageCardView: NSView {
    private let model: UsageCardModel

    private struct FooterRow {
        enum Kind {
            case metadata(String)
            case secondary(SecondaryWindowRow)
            case note(String)
            case error(String)
        }
        var kind: Kind
        var rect: CGRect
        var dotCenterY: CGFloat?
    }

    private let footerRows: [FooterRow]

    override var isFlipped: Bool { true }
    override var intrinsicContentSize: NSSize {
        NSSize(width: CGFloat(model.metrics.cardWidth), height: CGFloat(model.height))
    }

    init(model: UsageCardModel) {
        self.model = model
        let m = model.metrics
        let contentWidth = CGFloat(m.cardWidth - m.horizontalInset * 2)
        var y = CGFloat(m.topPadding + m.headerHeight)
        if model.chart != nil {
            y += 7 + CGFloat(m.chartBoxRect.height)
        }

        var rows: [FooterRow] = []
        if let meta = model.metadataLine {
            y += 6
            let attr = Self.metadataAttributed(meta)
            let h = Self.measureHeight(attr, width: contentWidth)
            rows.append(FooterRow(
                kind: .metadata(meta),
                rect: CGRect(x: CGFloat(m.horizontalInset), y: y, width: contentWidth, height: h),
                dotCenterY: nil
            ))
            y += h
        }

        if !model.secondaryRows.isEmpty {
            y += 5
            let dotIndent: CGFloat = 11
            let otherWidth = contentWidth - dotIndent
            for (idx, row) in model.secondaryRows.enumerated() {
                if idx > 0 { y += 3 }
                let attr = Self.secondaryAttributed(row)
                let h = Self.measureHeight(attr, width: otherWidth)
                let firstLineH = Self.otherPrimaryFont.ascender - Self.otherPrimaryFont.descender
                rows.append(FooterRow(
                    kind: .secondary(row),
                    rect: CGRect(x: CGFloat(m.horizontalInset) + dotIndent, y: y, width: otherWidth, height: h),
                    dotCenterY: y + firstLineH * 0.54
                ))
                y += h
            }
        }

        if let note = model.note, !note.isEmpty {
            y += 4
            let attr = Self.noteAttributed(note)
            let h = Self.measureHeight(attr, width: contentWidth)
            rows.append(FooterRow(
                kind: .note(note),
                rect: CGRect(x: CGFloat(m.horizontalInset), y: y, width: contentWidth, height: h),
                dotCenterY: nil
            ))
            y += h
        }

        if let error = model.error, !error.isEmpty {
            y += (rows.isEmpty && model.chart == nil) ? 5 : 4
            let attr = Self.errorAttributed(error)
            let h = Self.measureHeight(attr, width: contentWidth)
            rows.append(FooterRow(
                kind: .error(error),
                rect: CGRect(x: CGFloat(m.horizontalInset), y: y, width: contentWidth, height: h),
                dotCenterY: nil
            ))
            y += h
        }

        self.footerRows = rows
        super.init(frame: NSRect(x: 0, y: 0, width: CGFloat(m.cardWidth), height: CGFloat(model.height)))
        autoresizingMask = []
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    // MARK: - Appearance & Typography

    private var isDarkAppearance: Bool {
        NSAppearance.currentDrawing().bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    private var graphSurfaceColor: NSColor {
        isDarkAppearance
            ? NSColor(calibratedRed: 0x32 / 255.0, green: 0x32 / 255.0, blue: 0x32 / 255.0, alpha: 1.0)
            : NSColor(calibratedRed: 0xED / 255.0, green: 0xED / 255.0, blue: 0xED / 255.0, alpha: 1.0)
    }

    private static let titleFont = NSFont.systemFont(ofSize: 13, weight: .semibold)
    private static let readoutFont = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .semibold)
    private static let noDataFont = NSFont.systemFont(ofSize: 12, weight: .medium)
    private static let tagFont = NSFont.systemFont(ofSize: 9.5, weight: .medium)
    private static let axisFont = NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .regular)
    private static let evenFont = NSFont.systemFont(ofSize: 9.5, weight: .medium)
    private static let annotationFont = NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .semibold)
    private static let captionFont = NSFont.systemFont(ofSize: 10, weight: .regular)
    private static let metadataFont = NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .regular)
    private static let otherPrimaryFont = NSFont.systemFont(ofSize: 11, weight: .medium)
    private static let otherNumFont = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .semibold)
    private static let otherSecondaryFont = NSFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .regular)
    private static let noteFont = NSFont.systemFont(ofSize: 10, weight: .regular)
    private static let errorFont = NSFont.systemFont(ofSize: 10.5, weight: .regular)

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        drawHeader()
        if let chart = model.chart {
            drawGraphBox(model.metrics.chartBoxRect.cgRect, chart: chart)
        }
        drawFooterRows()
    }

    private func drawHeader() {
        let m = model.metrics
        let contentLeft = CGFloat(m.horizontalInset)
        let contentRight = CGFloat(m.cardWidth - m.horizontalInset)
        let centerY = CGFloat(m.topPadding + m.headerHeight * 0.5)

        let dotSize: CGFloat = 8
        let dotRect = CGRect(x: contentLeft, y: centerY - dotSize * 0.5, width: dotSize, height: dotSize)
        model.levelColor.nsColor.setFill()
        NSBezierPath(ovalIn: dotRect).fill()

        let isNoData = model.chart == nil
        let rightColor: NSColor = (isNoData || model.level == .unknown) ? .secondaryLabelColor : model.levelColor.nsColor
        let rightAttr = NSAttributedString(
            string: model.remainingText,
            attributes: [.font: isNoData ? Self.noDataFont : Self.readoutFont, .foregroundColor: rightColor]
        )
        let rightSize = rightAttr.size()
        let rightRect = CGRect(
            x: contentRight - ceil(rightSize.width),
            y: centerY - rightSize.height * 0.5,
            width: ceil(rightSize.width),
            height: ceil(rightSize.height)
        )
        rightAttr.draw(in: rightRect)

        let titleX = dotRect.maxX + 6
        let maxLeftRightEdge = rightRect.minX - 8
        let tagAttr: NSAttributedString? = model.detail.map {
            NSAttributedString(string: $0, attributes: [
                .font: Self.tagFont,
                .foregroundColor: NSColor.secondaryLabelColor,
            ])
        }
        let tagPadX: CGFloat = 5
        let tagPadY: CGFloat = 1.5
        let fullTagW = tagAttr.map { ceil($0.size().width) + tagPadX * 2 } ?? 0

        let titlePara = NSMutableParagraphStyle()
        titlePara.lineBreakMode = .byTruncatingTail
        let titleAttr = NSAttributedString(
            string: model.title,
            attributes: [
                .font: Self.titleFont,
                .foregroundColor: NSColor.labelColor,
                .paragraphStyle: titlePara,
            ]
        )
        let naturalTitleSize = titleAttr.size()
        let reservedForTag: CGFloat = (tagAttr != nil) ? min(fullTagW, 64) + 6 : 0
        let maxTitleW = max(40, maxLeftRightEdge - titleX - reservedForTag)
        let titleW = min(ceil(naturalTitleSize.width), maxTitleW)
        let titleRect = CGRect(
            x: titleX,
            y: centerY - naturalTitleSize.height * 0.5,
            width: titleW,
            height: ceil(naturalTitleSize.height)
        )
        titleAttr.draw(with: titleRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])

        if let tagAttr {
            let tagX = titleRect.maxX + 6
            let availTagW = maxLeftRightEdge - tagX
            if availTagW >= 22 {
                let textSize = tagAttr.size()
                let pillW = min(ceil(textSize.width) + tagPadX * 2, availTagW)
                let pillH = ceil(textSize.height) + tagPadY * 2
                let pillRect = CGRect(x: tagX, y: centerY - pillH * 0.5, width: pillW, height: pillH)
                let pillPath = NSBezierPath(roundedRect: pillRect, xRadius: 4, yRadius: 4)
                NSColor.labelColor.withAlphaComponent(isDarkAppearance ? 0.08 : 0.055).setFill()
                pillPath.fill()

                let tagPara = NSMutableParagraphStyle()
                tagPara.lineBreakMode = .byTruncatingTail
                let truncatedTag = NSAttributedString(
                    string: tagAttr.string,
                    attributes: [
                        .font: Self.tagFont,
                        .foregroundColor: NSColor.secondaryLabelColor,
                        .paragraphStyle: tagPara,
                    ]
                )
                let textRect = CGRect(
                    x: pillRect.minX + tagPadX,
                    y: pillRect.minY + tagPadY,
                    width: pillW - tagPadX * 2,
                    height: ceil(textSize.height)
                )
                truncatedTag.draw(with: textRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
            }
        }
    }

    private func drawGraphBox(_ boxRect: CGRect, chart: ChartGeometry) {
        let boxPath = NSBezierPath(roundedRect: boxRect, xRadius: 8, yRadius: 8)
        NSColor.labelColor.withAlphaComponent(0.045).setFill()
        boxPath.fill()

        let borderPath = NSBezierPath(roundedRect: boxRect.insetBy(dx: 0.375, dy: 0.375), xRadius: 7.75, yRadius: 7.75)
        borderPath.lineWidth = 0.75
        NSColor.labelColor.withAlphaComponent(0.085).setStroke()
        borderPath.stroke()

        if chart.hasTimeline {
            drawTimelineGraph(in: boxRect, chart: chart)
        } else {
            drawNoTimelineFallback(in: boxRect, chart: chart)
        }
    }

    private func drawTimelineGraph(in boxRect: CGRect, chart: ChartGeometry) {
        let m = model.metrics
        let plotRect = chart.plotRect.cgRect
        let paceColor = model.levelColor.nsColor

        // 1. Horizontal gridlines & Y-axis labels (100%, 50%, 0%)
        for tick in chart.yTicks {
            let y = floor((plotRect.maxY - CGFloat(tick.y) * plotRect.height) * 2) / 2
            let grid = NSBezierPath()
            grid.move(to: CGPoint(x: plotRect.minX, y: y))
            grid.line(to: CGPoint(x: plotRect.maxX, y: y))
            grid.lineWidth = 0.5
            NSColor.labelColor.withAlphaComponent(tick.y == 0 ? 0.13 : 0.08).setStroke()
            grid.stroke()

            let labelAttr = NSAttributedString(
                string: tick.label,
                attributes: [.font: Self.axisFont, .foregroundColor: NSColor.secondaryLabelColor]
            )
            let size = labelAttr.size()
            labelAttr.draw(in: CGRect(
                x: plotRect.minX - 5 - ceil(size.width),
                y: y - size.height * 0.5,
                width: ceil(size.width),
                height: ceil(size.height)
            ))
        }

        // 1b. Subtle vertical day dividers for multi-day windows
        if !chart.verticalDividers.isEmpty {
            NSColor.labelColor.withAlphaComponent(isDarkAppearance ? 0.06 : 0.055).setStroke()
            for x in chart.verticalDividers {
                let vLine = NSBezierPath()
                vLine.move(to: CGPoint(x: CGFloat(x), y: plotRect.minY))
                vLine.line(to: CGPoint(x: CGFloat(x), y: plotRect.maxY))
                vLine.lineWidth = 0.5
                vLine.stroke()
            }
        }

        // 2. Soft vertical gradient fill under measured trajectory
        let hasTrajectoryToFill = !chart.isDepleted || chart.actualPolyline.count >= 2
        if hasTrajectoryToFill,
           let cur = chart.currentPoint,
           cur.x - chart.plotRect.x > 1.0,
           let ctx = NSGraphicsContext.current?.cgContext {
            ctx.saveGState()
            let area = CGMutablePath()
            let curPt = cur.cgPoint
            if chart.actualPolyline.count >= 2 {
                let firstPt = chart.actualPolyline[0].cgPoint
                area.move(to: firstPt)
                for p in chart.actualPolyline.dropFirst() {
                    area.addLine(to: p.cgPoint)
                }
                area.addLine(to: CGPoint(x: curPt.x, y: plotRect.maxY))
                area.addLine(to: CGPoint(x: firstPt.x, y: plotRect.maxY))
            } else {
                let startPt = chart.breakEvenLine.start.cgPoint
                area.move(to: startPt)
                area.addLine(to: curPt)
                area.addLine(to: CGPoint(x: curPt.x, y: plotRect.maxY))
                area.addLine(to: CGPoint(x: startPt.x, y: plotRect.maxY))
            }
            area.closeSubpath()
            ctx.addPath(area)
            ctx.clip()

            let topAlpha: CGFloat = isDarkAppearance ? 0.14 : 0.11
            let colors = [
                paceColor.withAlphaComponent(topAlpha).cgColor,
                paceColor.withAlphaComponent(0.01).cgColor,
            ] as CFArray
            if let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1]) {
                ctx.drawLinearGradient(
                    gradient,
                    start: CGPoint(x: plotRect.minX, y: plotRect.minY),
                    end: CGPoint(x: plotRect.minX, y: plotRect.maxY),
                    options: []
                )
            }
            ctx.restoreGState()
        }

        // 3. Surplus / deficit wedge shading between average burn line and break-even diagonal
        if !chart.isFinished,
           let avg = chart.averageLine,
           let surplus = chart.surplusPercent,
           abs(surplus) >= 0.5,
           abs(avg.end.x - avg.start.x) > 1.0 {
            let ts = min(1.0, max(0.0, (avg.start.x - chart.plotRect.x) / chart.plotRect.width))
            let te = min(1.0, max(0.0, (avg.end.x - chart.plotRect.x) / chart.plotRect.width))
            let diagStartY = plotRect.minY + CGFloat(ts) * plotRect.height
            let diagEndY = plotRect.minY + CGFloat(te) * plotRect.height
            let avgStart = avg.start.cgPoint
            let avgEnd = avg.end.cgPoint

            let wedgeColor: NSColor
            if model.level == .unknown {
                wedgeColor = NSColor.systemGray.withAlphaComponent(0.10)
            } else if surplus >= 0 {
                wedgeColor = paceColor.withAlphaComponent(isDarkAppearance ? 0.12 : 0.10)
            } else {
                let deficitBase: NSColor = (model.level == .red) ? .systemRed : .systemOrange
                wedgeColor = deficitBase.withAlphaComponent(isDarkAppearance ? 0.13 : 0.10)
            }
            wedgeColor.setFill()

            let ds = avgStart.y - diagStartY
            let de = avgEnd.y - diagEndY
            if ds * de < 0 {
                let u = ds / (ds - de)
                let ix = avgStart.x + u * (avgEnd.x - avgStart.x)
                let iy = avgStart.y + u * (avgEnd.y - avgStart.y)
                let crossPt = CGPoint(x: ix, y: iy)

                let tri1 = NSBezierPath()
                tri1.move(to: avgStart)
                tri1.line(to: crossPt)
                tri1.line(to: CGPoint(x: avgStart.x, y: diagStartY))
                tri1.close()
                tri1.fill()

                let tri2 = NSBezierPath()
                tri2.move(to: crossPt)
                tri2.line(to: avgEnd)
                tri2.line(to: CGPoint(x: avgEnd.x, y: diagEndY))
                tri2.close()
                tri2.fill()
            } else {
                let quad = NSBezierPath()
                quad.move(to: avgStart)
                quad.line(to: avgEnd)
                quad.line(to: CGPoint(x: avgEnd.x, y: diagEndY))
                quad.line(to: CGPoint(x: avgStart.x, y: diagStartY))
                quad.close()
                quad.fill()
            }
        }

        // 4. Break-even diagonal
        let startPt = chart.breakEvenLine.start.cgPoint
        let endPt = chart.breakEvenLine.end.cgPoint
        let breakEvenPath = NSBezierPath()
        breakEvenPath.move(to: startPt)
        breakEvenPath.line(to: endPt)
        breakEvenPath.lineWidth = 1.0
        let beDash = m.breakEvenDash.map { CGFloat($0) }
        breakEvenPath.setLineDash(beDash, count: beDash.count, phase: 0)
        NSColor.labelColor.withAlphaComponent(isDarkAppearance ? 0.34 : 0.28).setStroke()
        breakEvenPath.stroke()

        // 5. Faint vertical "now" hairline (active only, when above the 0% baseline)
        if !chart.isFinished, let current = chart.currentPoint {
            let cur = current.cgPoint
            if cur.y < plotRect.maxY - 2 {
                let vGuide = NSBezierPath()
                vGuide.move(to: cur)
                vGuide.line(to: CGPoint(x: cur.x, y: plotRect.maxY))
                vGuide.lineWidth = 0.75
                vGuide.setLineDash([2, 2], count: 2, phase: 0)
                NSColor.labelColor.withAlphaComponent(isDarkAppearance ? 0.20 : 0.15).setStroke()
                vGuide.stroke()
            }
        }

        // 6. Average burn-down trend line
        if let avg = chart.averageLine {
            let avgStart = avg.start.cgPoint
            let avgEnd = avg.end.cgPoint
            if hypot(avgEnd.x - avgStart.x, avgEnd.y - avgStart.y) > 0.5 {
                let avgPath = NSBezierPath()
                avgPath.move(to: avgStart)
                avgPath.line(to: avgEnd)
                avgPath.lineCapStyle = .round
                if chart.actualPolyline.count >= 2 {
                    avgPath.lineWidth = 1.6
                    avgPath.setLineDash([6, 4], count: 2, phase: 0)
                    paceColor.withAlphaComponent(isDarkAppearance ? 0.62 : 0.55).setStroke()
                } else {
                    avgPath.lineWidth = 2.2
                    paceColor.setStroke()
                }
                avgPath.stroke()
            }
        }

        // 7. Projection dashed line
        if let proj = chart.projectionLine {
            let projPath = NSBezierPath()
            projPath.move(to: proj.start.cgPoint)
            projPath.line(to: proj.end.cgPoint)
            projPath.lineWidth = 1.8
            projPath.lineCapStyle = .round
            let pDash = m.projectionDash.map { CGFloat($0) }
            projPath.setLineDash(pDash, count: pDash.count, phase: 0)
            paceColor.withAlphaComponent(0.88).setStroke()
            projPath.stroke()
        }

        // 8. Solid actual usage polyline
        if chart.actualPolyline.count >= 2 {
            let line = NSBezierPath()
            line.move(to: chart.actualPolyline[0].cgPoint)
            for p in chart.actualPolyline.dropFirst() {
                line.line(to: p.cgPoint)
            }
            line.lineWidth = CGFloat(m.lineWidth)
            line.lineJoinStyle = .round
            line.lineCapStyle = .round
            paceColor.setStroke()
            line.stroke()
        }

        // 9. Uniform discrete circular measurement points
        let outerD = CGFloat(m.dotOuterDiameter)
        let innerD = CGFloat(m.dotCoreDiameter)
        let borderColor = NSColor.white.withAlphaComponent(isDarkAppearance ? 0.92 : 1.0)
        func drawDot(at c: CGPoint) {
            let outerRect = CGRect(x: c.x - outerD * 0.5, y: c.y - outerD * 0.5, width: outerD, height: outerD)
            borderColor.setFill()
            NSBezierPath(ovalIn: outerRect).fill()

            let innerRect = CGRect(x: c.x - innerD * 0.5, y: c.y - innerD * 0.5, width: innerD, height: innerD)
            paceColor.setFill()
            NSBezierPath(ovalIn: innerRect).fill()
        }

        let currentCGPoint = chart.currentPoint?.cgPoint
        for pt in chart.thinnedDots {
            let c = pt.cgPoint
            if let cur = currentCGPoint, hypot(c.x - cur.x, c.y - cur.y) <= 0.5 {
                continue
            }
            drawDot(at: c)
        }
        if let cur = currentCGPoint {
            drawDot(at: cur)
        }

        // 10. Pre-placed callout pills
        if let projBadge = chart.projectionBadge {
            let projColor: NSColor = (projBadge.color == .unknown) ? .secondaryLabelColor : projBadge.color.nsColor
            let projTint: NSColor? = projBadge.text.hasPrefix("~") ? nil : projColor
            drawCalloutPill(
                text: projBadge.text,
                in: projBadge.rect.cgRect,
                textColor: projColor,
                tint: projTint,
                padX: 4,
                padY: 1
            )
        }
        if let paceBadge = chart.paceBadge {
            let paceTextColor: NSColor = (paceBadge.color == .unknown) ? .secondaryLabelColor : paceBadge.color.nsColor
            drawCalloutPill(
                text: paceBadge.text,
                in: paceBadge.rect.cgRect,
                textColor: paceTextColor,
                tint: paceBadge.color.nsColor,
                padX: 5,
                padY: 1.5
            )
        }

        // 11. X-axis labels ("Start", optional interval, "Resets ...")
        let axisY = plotRect.maxY + 5
        let startAttr = NSAttributedString(
            string: chart.xStartLabel,
            attributes: [.font: Self.axisFont, .foregroundColor: NSColor.secondaryLabelColor]
        )
        let startSize = startAttr.size()
        startAttr.draw(in: CGRect(x: plotRect.minX, y: axisY, width: ceil(startSize.width), height: ceil(startSize.height)))

        let endAttr = NSAttributedString(
            string: chart.xEndLabel,
            attributes: [.font: Self.axisFont, .foregroundColor: NSColor.secondaryLabelColor]
        )
        let endSize = endAttr.size()
        endAttr.draw(in: CGRect(
            x: plotRect.maxX - ceil(endSize.width),
            y: axisY,
            width: ceil(endSize.width),
            height: ceil(endSize.height)
        ))

        if let intervalLabel = chart.sampleIntervalLabel {
            let midAttr = NSAttributedString(
                string: intervalLabel,
                attributes: [.font: Self.axisFont, .foregroundColor: NSColor.tertiaryLabelColor]
            )
            let midSize = midAttr.size()
            let midX = plotRect.midX - ceil(midSize.width) * 0.5
            if midX > plotRect.minX + ceil(startSize.width) + 8 && midX + ceil(midSize.width) < plotRect.maxX - ceil(endSize.width) - 8 {
                midAttr.draw(in: CGRect(x: midX, y: axisY, width: ceil(midSize.width), height: ceil(midSize.height)))
            }
        }
    }

    private func drawNoTimelineFallback(in boxRect: CGRect, chart: ChartGeometry) {
        let insetX: CGFloat = 12
        let trackRect = CGRect(x: boxRect.minX + insetX, y: boxRect.minY + 13, width: boxRect.width - insetX * 2, height: 8)
        let trackPath = NSBezierPath(roundedRect: trackRect, xRadius: 4, yRadius: 4)
        NSColor.labelColor.withAlphaComponent(0.10).setFill()
        trackPath.fill()

        let frac = CGFloat(min(1, max(0, chart.remainingPercent / 100.0)))
        if frac > 0 {
            let fillW = max(8, trackRect.width * frac)
            let fillRect = CGRect(x: trackRect.minX, y: trackRect.minY, width: min(trackRect.width, fillW), height: trackRect.height)
            model.levelColor.nsColor.setFill()
            NSBezierPath(roundedRect: fillRect, xRadius: 4, yRadius: 4).fill()
        }

        if let caption = chart.fallbackCaption {
            let para = NSMutableParagraphStyle()
            para.lineBreakMode = .byTruncatingTail
            let captionAttr = NSAttributedString(
                string: caption,
                attributes: [
                    .font: Self.captionFont,
                    .foregroundColor: NSColor.secondaryLabelColor,
                    .paragraphStyle: para,
                ]
            )
            let captionRect = CGRect(
                x: boxRect.minX + insetX,
                y: trackRect.maxY + 7,
                width: boxRect.width - insetX * 2,
                height: ceil(captionAttr.size().height)
            )
            captionAttr.draw(with: captionRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        }
    }

    private func drawCalloutPill(text: String, in rect: CGRect, textColor: NSColor, tint: NSColor?, padX: CGFloat, padY: CGFloat) {
        let path = NSBezierPath(roundedRect: rect, xRadius: 4, yRadius: 4)
        graphSurfaceColor.withAlphaComponent(0.86).setFill()
        path.fill()

        if let tint {
            tint.withAlphaComponent(isDarkAppearance ? 0.17 : 0.12).setFill()
            path.fill()
            path.lineWidth = 0.5
            tint.withAlphaComponent(isDarkAppearance ? 0.32 : 0.25).setStroke()
            path.stroke()
        }

        let attr = NSAttributedString(
            string: text,
            attributes: [.font: Self.annotationFont, .foregroundColor: textColor]
        )
        let textSize = attr.size()
        let textPoint = CGPoint(
            x: rect.minX + max(padX, (rect.width - textSize.width) * 0.5),
            y: rect.minY + (rect.height - textSize.height) * 0.5
        )
        attr.draw(at: textPoint)
    }

    private func drawFooterRows() {
        for row in footerRows {
            switch row.kind {
            case .metadata(let text):
                Self.metadataAttributed(text).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            case .secondary(let sec):
                if let dotY = row.dotCenterY {
                    let d: CGFloat = 5
                    let dotRect = CGRect(x: CGFloat(model.metrics.horizontalInset) + 1.5, y: dotY - d * 0.5, width: d, height: d)
                    sec.color.nsColor.withAlphaComponent(0.9).setFill()
                    NSBezierPath(ovalIn: dotRect).fill()
                }
                Self.secondaryAttributed(sec).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            case .note(let text):
                Self.noteAttributed(text).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            case .error(let text):
                Self.errorAttributed(text).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            }
        }
    }

    // MARK: - Attributed Strings & Measurement

    private static func measureHeight(_ attr: NSAttributedString, width: CGFloat) -> CGFloat {
        let r = attr.boundingRect(
            with: NSSize(width: width, height: .greatestFiniteMagnitude),
            options: [.usesLineFragmentOrigin, .usesFontLeading]
        )
        return ceil(r.height)
    }

    private static func metadataAttributed(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: [
            .font: metadataFont,
            .foregroundColor: NSColor.tertiaryLabelColor,
        ])
    }

    private static func secondaryAttributed(_ row: SecondaryWindowRow) -> NSAttributedString {
        let result = NSMutableAttributedString(string: "\(row.label): ", attributes: [
            .font: otherPrimaryFont,
            .foregroundColor: NSColor.labelColor,
        ])
        result.append(NSAttributedString(string: row.remainingText, attributes: [
            .font: otherNumFont,
            .foregroundColor: NSColor.labelColor,
        ]))
        if let resetsText = row.resetsText, !resetsText.isEmpty {
            result.append(NSAttributedString(string: " · \(resetsText)", attributes: [
                .font: otherSecondaryFont,
                .foregroundColor: NSColor.secondaryLabelColor,
            ]))
        }
        return result
    }

    private static func noteAttributed(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: [
            .font: noteFont,
            .foregroundColor: NSColor.secondaryLabelColor,
        ])
    }

    private static func errorAttributed(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: [
            .font: errorFont,
            .foregroundColor: NSColor.systemRed,
        ])
    }
}
