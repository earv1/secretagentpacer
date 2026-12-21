import AppKit
import PacerCore

@MainActor
final class UsageCardView: NSView {
    static let cardWidth: CGFloat = 624

    private static let horizontalInset: CGFloat = 16
    private static let topPadding: CGFloat = 9
    private static let bottomPadding: CGFloat = 9
    private static let headerHeight: CGFloat = 20
    private static let timelineBoxHeight: CGFloat = 144
    private static let fallbackBoxHeight: CGFloat = 50

    private let title: String
    private let state: ProviderState?
    private let now: Date
    private let thresholds: Thresholds
    private let level: PaceLevel
    private let graph: BreakEvenGraph?

    private struct FooterRow {
        enum Kind {
            case metadata(String)
            case otherLimit(UsageWindow, dotLevel: PaceLevel)
            case note(String)
            case error(String)
        }
        var kind: Kind
        var rect: CGRect
        var dotCenterY: CGFloat?
    }

    private let graphBoxRect: CGRect?
    private let footerRows: [FooterRow]
    private let totalHeight: CGFloat

    override var isFlipped: Bool { true }
    override var intrinsicContentSize: NSSize { NSSize(width: Self.cardWidth, height: totalHeight) }

    init(title: String, state: ProviderState?, samples: [UsageSample] = [], now: Date, thresholds: Thresholds) {
        self.title = title
        self.state = state
        self.now = now
        self.thresholds = thresholds
        self.level = PaceCalculator.level(for: state, now: now, thresholds: thresholds)
        self.graph = state?.snapshot.map { BreakEvenGraph.make(snapshot: $0, samples: samples, now: now, thresholds: thresholds) }

        let contentWidth = Self.cardWidth - Self.horizontalInset * 2
        var y = Self.topPadding + Self.headerHeight

        if let graph = self.graph {
            y += 7
            let boxH = graph.hasTimeline ? Self.timelineBoxHeight : Self.fallbackBoxHeight
            self.graphBoxRect = CGRect(x: Self.horizontalInset, y: y, width: contentWidth, height: boxH)
            y += boxH
        } else {
            self.graphBoxRect = nil
        }

        var rows: [FooterRow] = []

        if let s = state?.snapshot {
            y += 6
            var updated = "Updated \(Format.clock(s.fetchedAt, now: now)) · \(s.source)"
            if s.observedAt != s.fetchedAt {
                updated += " (data from \(Format.clock(s.observedAt, now: now)))"
            }
            if now.timeIntervalSince(s.fetchedAt) > thresholds.staleAfter {
                updated += " · stale"
            }
            let metaH = Self.measureHeight(Self.metadataAttributed(updated), width: contentWidth)
            rows.append(FooterRow(
                kind: .metadata(updated),
                rect: CGRect(x: Self.horizontalInset, y: y, width: contentWidth, height: metaH),
                dotCenterY: nil
            ))
            y += metaH

            if !s.others.isEmpty {
                y += 5
                let dotIndent: CGFloat = 11
                let otherWidth = contentWidth - dotIndent
                for (idx, other) in s.others.enumerated() {
                    if idx > 0 { y += 3 }
                    let otherLevel: PaceLevel = (self.level == .unknown)
                        ? .unknown
                        : PaceCalculator.level(usedPercent: other.usedPercent, projectedPercent: nil, thresholds: thresholds)
                    let attr = Self.otherLimitAttributed(other, now: now)
                    let h = Self.measureHeight(attr, width: otherWidth)
                    let firstLineH = Self.otherPrimaryFont.ascender - Self.otherPrimaryFont.descender
                    rows.append(FooterRow(
                        kind: .otherLimit(other, dotLevel: otherLevel),
                        rect: CGRect(x: Self.horizontalInset + dotIndent, y: y, width: otherWidth, height: h),
                        dotCenterY: y + firstLineH * 0.54
                    ))
                    y += h
                }
            }

            if let note = s.note, !note.isEmpty {
                y += 4
                let text = "Note: \(note)"
                let h = Self.measureHeight(Self.noteAttributed(text), width: contentWidth)
                rows.append(FooterRow(
                    kind: .note(text),
                    rect: CGRect(x: Self.horizontalInset, y: y, width: contentWidth, height: h),
                    dotCenterY: nil
                ))
                y += h
            }
        }

        if let error = state?.error, !error.isEmpty {
            y += (rows.isEmpty && self.graphBoxRect == nil) ? 5 : 4
            let text = "Error: \(error)"
            let h = Self.measureHeight(Self.errorAttributed(text), width: contentWidth)
            rows.append(FooterRow(
                kind: .error(text),
                rect: CGRect(x: Self.horizontalInset, y: y, width: contentWidth, height: h),
                dotCenterY: nil
            ))
            y += h
        }

        self.footerRows = rows
        self.totalHeight = ceil(y + Self.bottomPadding)

        super.init(frame: NSRect(x: 0, y: 0, width: Self.cardWidth, height: self.totalHeight))
        self.autoresizingMask = []
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    // MARK: - Fonts & Colors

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

    private var isDarkAppearance: Bool {
        NSAppearance.currentDrawing().bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    private var graphSurfaceColor: NSColor {
        isDarkAppearance
            ? NSColor(calibratedWhite: 0.195, alpha: 1.0)
            : NSColor(calibratedWhite: 0.928, alpha: 1.0)
    }

    private func paceColor(for level: PaceLevel) -> NSColor {
        level.color
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        drawHeader()
        if let graph, let boxRect = graphBoxRect, let snapshot = state?.snapshot {
            drawGraphBox(boxRect, snapshot: snapshot, graph: graph)
        }
        drawFooterRows()
    }

    private func drawHeader() {
        let contentLeft = Self.horizontalInset
        let contentRight = Self.cardWidth - Self.horizontalInset
        let headerTop = Self.topPadding
        let centerY = headerTop + Self.headerHeight * 0.5

        // Status dot (8pt)
        let dotSize: CGFloat = 8
        let dotRect = CGRect(x: contentLeft, y: centerY - dotSize * 0.5, width: dotSize, height: dotSize)
        paceColor(for: level).setFill()
        NSBezierPath(ovalIn: dotRect).fill()

        // Right-aligned readout ("72% left" or "No data")
        let rightAttr: NSAttributedString
        if let graph {
            let pct = Int(graph.remainingPercent.rounded())
            let color: NSColor = (level == .unknown) ? .secondaryLabelColor : paceColor(for: level)
            rightAttr = NSAttributedString(
                string: "\(pct)% left",
                attributes: [.font: Self.readoutFont, .foregroundColor: color]
            )
        } else {
            rightAttr = NSAttributedString(
                string: "No data",
                attributes: [.font: Self.noDataFont, .foregroundColor: NSColor.secondaryLabelColor]
            )
        }
        let rightSize = rightAttr.size()
        let rightRect = CGRect(
            x: contentRight - ceil(rightSize.width),
            y: centerY - rightSize.height * 0.5,
            width: ceil(rightSize.width),
            height: ceil(rightSize.height)
        )
        rightAttr.draw(in: rightRect)

        // Left title + optional muted tag pill
        let titleX = dotRect.maxX + 6
        let maxLeftRightEdge = rightRect.minX - 8
        let tagText = state?.snapshot.flatMap { Self.headerTag(for: $0) }

        let tagAttr: NSAttributedString? = tagText.map {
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
            string: title,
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

    private func drawGraphBox(_ boxRect: CGRect, snapshot: UsageSnapshot, graph: BreakEvenGraph) {
        let boxPath = NSBezierPath(roundedRect: boxRect, xRadius: 8, yRadius: 8)
        NSColor.labelColor.withAlphaComponent(0.045).setFill()
        boxPath.fill()

        let borderPath = NSBezierPath(roundedRect: boxRect.insetBy(dx: 0.375, dy: 0.375), xRadius: 7.75, yRadius: 7.75)
        borderPath.lineWidth = 0.75
        NSColor.labelColor.withAlphaComponent(0.085).setStroke()
        borderPath.stroke()

        if graph.hasTimeline {
            drawTimelineGraph(in: boxRect, snapshot: snapshot, graph: graph)
        } else {
            drawNoTimelineFallback(in: boxRect, snapshot: snapshot, graph: graph)
        }
    }

    private func drawTimelineGraph(in boxRect: CGRect, snapshot: UsageSnapshot, graph: BreakEvenGraph) {
        guard let current = graph.currentPoint else { return }

        let plotRect = CGRect(
            x: boxRect.minX + 38,
            y: boxRect.minY + 14,
            width: boxRect.width - 38 - 14,
            height: boxRect.height - 14 - 24
        )

        func pt(_ p: BreakEvenPoint) -> CGPoint {
            CGPoint(
                x: plotRect.minX + CGFloat(p.x) * plotRect.width,
                y: plotRect.maxY - CGFloat(p.y) * plotRect.height
            )
        }

        let startPt = pt(BreakEvenPoint(x: 0, y: 1))
        let breakEvenEndPt = pt(BreakEvenPoint(x: 1, y: 0))
        let curPt = pt(current)
        let avgStartPt = graph.averageLineStart.map(pt)
        let avgEndPt = graph.averageLineEnd.map(pt)
        let projStartPt = graph.isFinished ? nil : graph.projectionStartPoint.map(pt)
        let projPt = graph.isFinished ? nil : graph.projectedEndPoint.map(pt)
        let measuredCGPoints = graph.measuredPoints.map(pt)
        let accent = paceColor(for: level)

        // 1. Horizontal gridlines & Y-axis labels (100%, 50%, 0%)
        let yTicks: [(Double, String)] = [(1.0, "100%"), (0.5, "50%"), (0.0, "0%")]
        for (frac, label) in yTicks {
            let y = floor((plotRect.maxY - CGFloat(frac) * plotRect.height) * 2) / 2
            let line = NSBezierPath()
            line.move(to: CGPoint(x: plotRect.minX, y: y))
            line.line(to: CGPoint(x: plotRect.maxX, y: y))
            line.lineWidth = 0.5
            NSColor.labelColor.withAlphaComponent(frac == 0 ? 0.13 : 0.08).setStroke()
            line.stroke()

            let attr = NSAttributedString(
                string: label,
                attributes: [
                    .font: Self.axisFont,
                    .foregroundColor: NSColor.secondaryLabelColor,
                ]
            )
            let sz = attr.size()
            let rect = CGRect(
                x: plotRect.minX - 5 - ceil(sz.width),
                y: y - sz.height * 0.5,
                width: ceil(sz.width),
                height: ceil(sz.height)
            )
            attr.draw(in: rect)
        }

        // 1b. Subtle vertical day dividers for multi-day windows (helps read time scale across wide plot)
        if let window = snapshot.windowSeconds, window.isFinite, window > 0, window <= 366 * 86_400 {
            let daySeconds: TimeInterval = 86_400
            let dayCount = Int((window / daySeconds).rounded())
            if dayCount >= 2 && dayCount <= 14 && abs(window - Double(dayCount) * daySeconds) < 3600 {
                NSColor.labelColor.withAlphaComponent(isDarkAppearance ? 0.06 : 0.055).setStroke()
                for day in 1..<dayCount {
                    let x = floor((plotRect.minX + CGFloat(day) / CGFloat(dayCount) * plotRect.width) * 2) / 2
                    let vLine = NSBezierPath()
                    vLine.move(to: CGPoint(x: x, y: plotRect.minY))
                    vLine.line(to: CGPoint(x: x, y: plotRect.maxY))
                    vLine.lineWidth = 0.5
                    vLine.stroke()
                }
            }
        }

        // 2. Soft gradient fill under measured trajectory (skip if already depleted on first observation)
        let hasTrajectoryToFill = !graph.isDepleted || measuredCGPoints.count >= 2
        if hasTrajectoryToFill, current.x > 0.002, let ctx = NSGraphicsContext.current?.cgContext {
            ctx.saveGState()
            let area = CGMutablePath()
            if measuredCGPoints.count >= 2 {
                let firstPt = measuredCGPoints[0]
                area.move(to: firstPt)
                for p in measuredCGPoints.dropFirst() {
                    area.addLine(to: p)
                }
                area.addLine(to: CGPoint(x: curPt.x, y: plotRect.maxY))
                area.addLine(to: CGPoint(x: firstPt.x, y: plotRect.maxY))
            } else {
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
                accent.withAlphaComponent(topAlpha).cgColor,
                accent.withAlphaComponent(0.01).cgColor,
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

        // 3. Surplus / deficit wedge shading between average burn line and break-even diagonal (active only)
        if !graph.isFinished,
           let avgStart = avgStartPt,
           let avgEnd = avgEndPt,
           let avgEndModel = graph.averageLineEnd,
           avgEndModel.x > 0.005,
           let surplus = graph.surplusPercent,
           abs(surplus) >= 0.5 {
            let breakEvenAtAvgEnd = pt(BreakEvenPoint(x: avgEndModel.x, y: 1.0 - avgEndModel.x))
            let wedge = NSBezierPath()
            wedge.move(to: avgStart)
            wedge.line(to: avgEnd)
            wedge.line(to: breakEvenAtAvgEnd)
            wedge.close()

            let wedgeColor: NSColor
            if level == .unknown {
                wedgeColor = NSColor.systemGray.withAlphaComponent(0.10)
            } else if surplus >= 0 {
                wedgeColor = accent.withAlphaComponent(isDarkAppearance ? 0.12 : 0.10)
            } else {
                let deficitBase: NSColor = (level == .red) ? .systemRed : .systemOrange
                wedgeColor = deficitBase.withAlphaComponent(isDarkAppearance ? 0.13 : 0.10)
            }
            wedgeColor.setFill()
            wedge.fill()
        }

        // 4. Break-even diagonal (0, 100%) -> (1, 0%)
        let diag = NSBezierPath()
        diag.move(to: startPt)
        diag.line(to: breakEvenEndPt)
        diag.lineWidth = 1.0
        diag.setLineDash([3, 3], count: 2, phase: 0)
        NSColor.labelColor.withAlphaComponent(isDarkAppearance ? 0.34 : 0.28).setStroke()
        diag.stroke()

        // 5. Faint vertical "now" hairline (active only, when above the 0% baseline)
        if !graph.isFinished, current.y > 0.02 {
            let vGuide = NSBezierPath()
            vGuide.move(to: curPt)
            vGuide.line(to: CGPoint(x: curPt.x, y: plotRect.maxY))
            vGuide.lineWidth = 0.75
            vGuide.setLineDash([2, 2], count: 2, phase: 0)
            NSColor.labelColor.withAlphaComponent(isDarkAppearance ? 0.20 : 0.15).setStroke()
            vGuide.stroke()
        }

        // 6. Average burn-down trend line through measurements (drawn under the actual usage line so measurements stay crisp)
        if let avgStart = avgStartPt, let avgEnd = avgEndPt, hypot(avgEnd.x - avgStart.x, avgEnd.y - avgStart.y) > 0.5 {
            let avgPath = NSBezierPath()
            avgPath.move(to: avgStart)
            avgPath.line(to: avgEnd)
            avgPath.lineCapStyle = .round
            if measuredCGPoints.count >= 2 {
                avgPath.lineWidth = 1.6
                avgPath.setLineDash([6, 4], count: 2, phase: 0)
                accent.withAlphaComponent(isDarkAppearance ? 0.62 : 0.55).setStroke()
            } else {
                avgPath.lineWidth = 2.2
                accent.setStroke()
            }
            avgPath.stroke()
        }

        // 7. Dashed projection line continuing the average line (active only — never when finished)
        let projAnchorPt = projStartPt ?? curPt
        let hasProjectionLine: Bool
        if let projPt, hypot(projPt.x - projAnchorPt.x, projPt.y - projAnchorPt.y) > 2 {
            hasProjectionLine = true
            let proj = NSBezierPath()
            proj.move(to: projAnchorPt)
            proj.line(to: projPt)
            proj.lineWidth = 1.8
            proj.lineCapStyle = .round
            proj.setLineDash([5, 3.5], count: 2, phase: 0)
            accent.withAlphaComponent(0.88).setStroke()
            proj.stroke()
        } else {
            hasProjectionLine = false
        }

        // 8. Bold solid actual usage line connecting measured 30-minute points
        if measuredCGPoints.count >= 2 {
            let trace = NSBezierPath()
            trace.move(to: measuredCGPoints[0])
            for p in measuredCGPoints.dropFirst() {
                trace.line(to: p)
            }
            trace.lineWidth = 2.6
            trace.lineJoinStyle = .round
            trace.lineCapStyle = .round
            accent.setStroke()
            trace.stroke()
        }

        // 9. Uniform discrete circular measurement points (fixed 7.7pt outer diameter, 1.1pt white border)
        let outerSize: CGFloat = 7.7
        let borderWidth: CGFloat = 1.1
        let innerSize = outerSize - borderWidth * 2
        let borderColor = NSColor.white.withAlphaComponent(isDarkAppearance ? 0.92 : 1.0)
        func drawDot(at p: CGPoint) {
            let borderRect = CGRect(x: p.x - outerSize * 0.5, y: p.y - outerSize * 0.5, width: outerSize, height: outerSize)
            borderColor.setFill()
            NSBezierPath(ovalIn: borderRect).fill()

            let dotRect = CGRect(x: p.x - innerSize * 0.5, y: p.y - innerSize * 0.5, width: innerSize, height: innerSize)
            accent.setFill()
            NSBezierPath(ovalIn: dotRect).fill()
        }

        let displayMeasuredDots = Self.thinnedPoints(measuredCGPoints, targetSpacing: 9.5, minGap: 7.2)
        for p in displayMeasuredDots.dropLast() {
            drawDot(at: p)
        }
        drawDot(at: curPt)

        // 11. Collision-free plot annotations
        var occupied: [CGRect] = [
            CGRect(x: curPt.x - 7, y: curPt.y - 7, width: 14, height: 14),
        ]
        for p in displayMeasuredDots.dropLast() {
            occupied.append(CGRect(x: p.x - 6, y: p.y - 6, width: 12, height: 12))
        }
        if let projPt {
            occupied.append(CGRect(x: projPt.x - 6, y: projPt.y - 6, width: 12, height: 12))
        }

        let actualSeg: (CGPoint, CGPoint)? = (avgStartPt != nil && avgEndPt != nil) ? (avgStartPt!, avgEndPt!) : nil
        let projSeg = (hasProjectionLine && projPt != nil) ? (projAnchorPt, projPt!) : nil
        let diagSeg = (startPt, breakEvenEndPt)

        if graph.isDepleted {
            // Finished (depleted): label the finish point cleanly — no pace or projection estimates.
            let text = "Finished"
            let pillSize = Self.pillSize(text: text, font: Self.annotationFont, padX: 5, padY: 1.5)
            let clampedX = Self.clamp(
                curPt.x - pillSize.width * 0.5,
                min: plotRect.minX + 2,
                max: plotRect.maxX - pillSize.width - 2
            )
            let aboveDotY = plotRect.maxY - pillSize.height - 9
            let candidates = [
                CGRect(x: clampedX, y: aboveDotY, width: pillSize.width, height: pillSize.height),
                CGRect(x: Self.clamp(curPt.x + 8, min: plotRect.minX + 2, max: plotRect.maxX - pillSize.width - 2), y: plotRect.maxY - pillSize.height - 4, width: pillSize.width, height: pillSize.height),
                CGRect(x: Self.clamp(curPt.x - pillSize.width - 8, min: plotRect.minX + 2, max: plotRect.maxX - pillSize.width - 2), y: plotRect.maxY - pillSize.height - 4, width: pillSize.width, height: pillSize.height),
                CGRect(x: plotRect.maxX - pillSize.width - 2, y: plotRect.minY + 2, width: pillSize.width, height: pillSize.height),
            ]
            let chosen = Self.bestRect(
                candidates: candidates,
                occupied: occupied,
                actualSeg: actualSeg,
                projSeg: nil,
                diagSeg: diagSeg
            )
            drawCalloutPill(text: text, in: chosen, textColor: accent, tint: accent, padX: 5, padY: 1.5)
            occupied.append(chosen.insetBy(dx: -3, dy: -2))
        } else if graph.isWindowEnded {
            let text = "Window ended"
            let pillSize = Self.pillSize(text: text, font: Self.annotationFont, padX: 5, padY: 1.5)
            let badgeColor: NSColor = (level == .unknown) ? .secondaryLabelColor : accent
            let candidates = [
                CGRect(x: plotRect.maxX - pillSize.width - 2, y: plotRect.minY + 2, width: pillSize.width, height: pillSize.height),
                CGRect(x: plotRect.minX + 3, y: plotRect.maxY - pillSize.height - 4, width: pillSize.width, height: pillSize.height),
            ]
            let chosen = Self.bestRect(
                candidates: candidates,
                occupied: occupied,
                actualSeg: actualSeg,
                projSeg: nil,
                diagSeg: diagSeg
            )
            drawCalloutPill(text: text, in: chosen, textColor: badgeColor, tint: badgeColor, padX: 5, padY: 1.5)
            occupied.append(chosen.insetBy(dx: -3, dy: -2))
        } else {
            // 12a. Projection endpoint callout (active only)
            if let projPt {
                if !graph.depletesBeforeReset, let projRem = graph.projectedRemainingPercent, current.x < 0.995 {
                    let text = "~\(Int(projRem.rounded()))% left"
                    let pillSize = Self.pillSize(text: text, font: Self.annotationFont, padX: 4, padY: 1)
                    let x = max(plotRect.minX + 2, projPt.x - pillSize.width - 7)
                    let candidates = [
                        CGRect(x: x, y: Self.clamp(projPt.y - pillSize.height - 5, min: plotRect.minY + 1, max: plotRect.maxY - pillSize.height - 1), width: pillSize.width, height: pillSize.height),
                        CGRect(x: x, y: Self.clamp(projPt.y + 5, min: plotRect.minY + 1, max: plotRect.maxY - pillSize.height - 1), width: pillSize.width, height: pillSize.height),
                        CGRect(x: x, y: Self.clamp(projPt.y - pillSize.height * 0.5, min: plotRect.minY + 1, max: plotRect.maxY - pillSize.height - 1), width: pillSize.width, height: pillSize.height),
                        CGRect(x: max(plotRect.minX + 2, projPt.x - pillSize.width - 14), y: Self.clamp(projPt.y - pillSize.height - 6, min: plotRect.minY + 1, max: plotRect.maxY - pillSize.height - 1), width: pillSize.width, height: pillSize.height),
                    ]
                    let chosen = Self.bestRect(
                        candidates: candidates,
                        occupied: occupied,
                        actualSeg: actualSeg,
                        projSeg: projSeg,
                        diagSeg: diagSeg
                    )
                    drawCalloutPill(text: text, in: chosen, textColor: accent, tint: nil, padX: 4, padY: 1)
                    occupied.append(chosen.insetBy(dx: -3, dy: -2))
                } else if graph.depletesBeforeReset {
                    let text: String
                    if let hits = graph.hitsZeroAt {
                        text = "0% \(Format.relative(hits, now: now))"
                    } else {
                        text = "0% before reset"
                    }
                    let pillSize = Self.pillSize(text: text, font: Self.annotationFont, padX: 4.5, padY: 1.5)
                    let clampedX = Self.clamp(
                        projPt.x - pillSize.width * 0.5,
                        min: plotRect.minX + 2,
                        max: plotRect.maxX - pillSize.width - 2
                    )
                    let aboveDotY = plotRect.maxY - pillSize.height - 8
                    let candidates = [
                        CGRect(x: clampedX, y: aboveDotY, width: pillSize.width, height: pillSize.height),
                        CGRect(x: Self.clamp(projPt.x + 6, min: plotRect.minX + 2, max: plotRect.maxX - pillSize.width - 2), y: plotRect.maxY - pillSize.height - 4, width: pillSize.width, height: pillSize.height),
                        CGRect(x: Self.clamp(projPt.x - pillSize.width - 6, min: plotRect.minX + 2, max: plotRect.maxX - pillSize.width - 2), y: plotRect.maxY - pillSize.height - 4, width: pillSize.width, height: pillSize.height),
                        CGRect(x: clampedX, y: max(plotRect.minY + 2, aboveDotY - pillSize.height - 4), width: pillSize.width, height: pillSize.height),
                    ]
                    let chosen = Self.bestRect(
                        candidates: candidates,
                        occupied: occupied,
                        actualSeg: actualSeg,
                        projSeg: nil,
                        diagSeg: nil
                    )
                    drawCalloutPill(text: text, in: chosen, textColor: accent, tint: accent, padX: 4.5, padY: 1.5)
                    occupied.append(chosen.insetBy(dx: -3, dy: -2))
                }
            }

            // 12b. Compact pace status badge (active only)
            if let surplus = graph.surplusPercent {
                let rounded = Int(surplus.rounded())
                let badgeText: String
                let badgeColor: NSColor
                if surplus >= 1.5 {
                    badgeText = "+\(rounded)% ahead"
                    badgeColor = (level == .unknown) ? .systemGray : accent
                } else if surplus <= -1.5 {
                    badgeText = "\(rounded)% over pace"
                    badgeColor = (level == .unknown) ? .systemGray : (level == .red ? .systemRed : .systemOrange)
                } else {
                    badgeText = "On pace"
                    badgeColor = (level == .unknown) ? .systemGray : accent
                }

                let pillSize = Self.pillSize(text: badgeText, font: Self.annotationFont, padX: 5, padY: 1.5)
                let candidates = [
                    CGRect(x: plotRect.maxX - pillSize.width - 2, y: plotRect.minY + 2, width: pillSize.width, height: pillSize.height),
                    CGRect(x: plotRect.minX + 3, y: plotRect.maxY - pillSize.height - 4, width: pillSize.width, height: pillSize.height),
                    CGRect(x: plotRect.minX + 3, y: plotRect.minY + 2, width: pillSize.width, height: pillSize.height),
                    CGRect(x: plotRect.maxX - pillSize.width - 2, y: plotRect.maxY - pillSize.height - 4, width: pillSize.width, height: pillSize.height),
                ]
                let chosen = Self.bestRect(
                    candidates: candidates,
                    occupied: occupied,
                    actualSeg: actualSeg,
                    projSeg: projSeg,
                    diagSeg: diagSeg
                )
                drawCalloutPill(text: badgeText, in: chosen, textColor: badgeColor, tint: badgeColor, padX: 5, padY: 1.5)
                occupied.append(chosen.insetBy(dx: -3, dy: -2))
            }
        }

        // 12c. Tiny unobtrusive "even" label along the diagonal (only if completely clear)
        let evenAttr = NSAttributedString(
            string: "even",
            attributes: [
                .font: Self.evenFont,
                .foregroundColor: NSColor.tertiaryLabelColor,
            ]
        )
        let evenSize = evenAttr.size()
        let evenW = ceil(evenSize.width)
        let evenH = ceil(evenSize.height)
        let evenSpots: [(Double, CGFloat, CGFloat)] = [
            (0.74, -evenW - 5, 1),
            (0.28, -evenW - 5, 1),
            (0.74, 4, -evenH - 1),
            (0.28, 4, -evenH - 1),
            (0.50, -evenW - 5, 1),
            (0.50, 4, -evenH - 1),
        ]
        for (t, dx, dy) in evenSpots {
            let anchor = pt(BreakEvenPoint(x: t, y: 1 - t))
            let rect = CGRect(x: anchor.x + dx, y: anchor.y + dy, width: evenW, height: evenH)
            guard plotRect.insetBy(dx: 2, dy: 1).contains(rect) else { continue }
            let hitsOccupied = occupied.contains { $0.intersects(rect.insetBy(dx: -6, dy: -2)) }
            let hitsActual = actualSeg.map { Self.segmentIntersectsRect($0.0, $0.1, rect.insetBy(dx: -2, dy: -2)) } ?? false
            let hitsProj = projSeg.map { Self.segmentIntersectsRect($0.0, $0.1, rect.insetBy(dx: -2, dy: -2)) } ?? false
            if !hitsOccupied && !hitsActual && !hitsProj {
                evenAttr.draw(in: rect)
                break
            }
        }

        // 11. X-axis labels below 0% line
        let xLabelY = plotRect.maxY + 5
        let startAttr = NSAttributedString(
            string: "Start",
            attributes: [
                .font: Self.axisFont,
                .foregroundColor: NSColor.secondaryLabelColor,
            ]
        )
        let startSize = startAttr.size()
        let startRect = CGRect(x: plotRect.minX, y: xLabelY, width: ceil(startSize.width), height: ceil(startSize.height))
        startAttr.draw(in: startRect)

        var resetMinX = plotRect.maxX
        if let reset = snapshot.resetsAt {
            let maxRightW = plotRect.width - ceil(startSize.width) - 8
            let fullReset = "Resets \(Format.clock(reset, now: now)) (\(Format.relative(reset, now: now)))"
            let shortReset = "Resets \(Format.relative(reset, now: now))"
            let resetAttrs: [NSAttributedString.Key: Any] = [
                .font: Self.axisFont,
                .foregroundColor: NSColor.secondaryLabelColor,
            ]
            let fullAttr = NSAttributedString(string: fullReset, attributes: resetAttrs)
            let chosenResetAttr: NSAttributedString
            if fullAttr.size().width <= maxRightW {
                chosenResetAttr = fullAttr
            } else {
                let para = NSMutableParagraphStyle()
                para.lineBreakMode = .byTruncatingTail
                var truncAttrs = resetAttrs
                truncAttrs[.paragraphStyle] = para
                let shortAttr = NSAttributedString(string: shortReset, attributes: truncAttrs)
                chosenResetAttr = shortAttr
            }
            let rSize = chosenResetAttr.size()
            let drawW = min(ceil(rSize.width), maxRightW)
            let rRect = CGRect(x: plotRect.maxX - drawW, y: xLabelY, width: drawW, height: ceil(rSize.height))
            resetMinX = rRect.minX
            chosenResetAttr.draw(with: rRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        }

        if let interval = graph.sampleIntervalSeconds, interval > 0 {
            let minutes = Int((interval / 60).rounded())
            let intervalAttr = NSAttributedString(
                string: "\(minutes)m intervals",
                attributes: [
                    .font: Self.axisFont,
                    .foregroundColor: NSColor.tertiaryLabelColor,
                ]
            )
            let iSize = intervalAttr.size()
            let iW = ceil(iSize.width)
            let iX = plotRect.midX - iW * 0.5
            if iX > startRect.maxX + 12 && (iX + iW) < resetMinX - 12 {
                intervalAttr.draw(in: CGRect(x: iX, y: xLabelY, width: iW, height: ceil(iSize.height)))
            }
        }
    }

    private func drawNoTimelineFallback(in boxRect: CGRect, snapshot: UsageSnapshot, graph: BreakEvenGraph) {
        let insetX: CGFloat = 12
        let trackRect = CGRect(
            x: boxRect.minX + insetX,
            y: boxRect.minY + 11,
            width: boxRect.width - insetX * 2,
            height: 8
        )
        let trackPath = NSBezierPath(roundedRect: trackRect, xRadius: 4, yRadius: 4)
        NSColor.labelColor.withAlphaComponent(0.10).setFill()
        trackPath.fill()

        let remFrac = CGFloat(graph.remainingPercent / 100)
        if remFrac > 0.001 {
            let fillW = max(6, trackRect.width * remFrac)
            let fillRect = CGRect(x: trackRect.minX, y: trackRect.minY, width: min(trackRect.width, fillW), height: trackRect.height)
            paceColor(for: level).setFill()
            NSBezierPath(roundedRect: fillRect, xRadius: 4, yRadius: 4).fill()
        }

        let caption: String
        if let reset = snapshot.resetsAt {
            caption = "Window length unknown — resets \(Format.clock(reset, now: now)) (\(Format.relative(reset, now: now)))"
        } else {
            caption = "Reset time unknown — starts on first use"
        }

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
        let textRect = CGRect(
            x: rect.minX + padX,
            y: rect.minY + padY,
            width: rect.width - padX * 2,
            height: rect.height - padY * 2
        )
        attr.draw(in: textRect)
    }

    private func drawFooterRows() {
        for row in footerRows {
            switch row.kind {
            case .metadata(let text):
                Self.metadataAttributed(text).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            case .otherLimit(let other, let dotLevel):
                if let dotY = row.dotCenterY {
                    let d: CGFloat = 5
                    let dotRect = CGRect(x: Self.horizontalInset + 1.5, y: dotY - d * 0.5, width: d, height: d)
                    paceColor(for: dotLevel).withAlphaComponent(0.9).setFill()
                    NSBezierPath(ovalIn: dotRect).fill()
                }
                Self.otherLimitAttributed(other, now: now).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            case .note(let text):
                Self.noteAttributed(text).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            case .error(let text):
                Self.errorAttributed(text).draw(with: row.rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
            }
        }
    }

    // MARK: - Formatting & Layout Helpers

    static func headerTag(for snapshot: UsageSnapshot) -> String? {
        var parts: [String] = []
        let windowStr = snapshot.windowSeconds.map { Format.windowLabel($0) }
        if let windowStr {
            parts.append(windowStr)
        }
        if let rawDetail = snapshot.detail?.trimmingCharacters(in: .whitespacesAndNewlines), !rawDetail.isEmpty {
            let cleaned = rawDetail.hasPrefix("plan: ")
                ? String(rawDetail.dropFirst("plan: ".count))
                : rawDetail
            if !isRedundantDetail(cleaned, windowLabel: windowStr) {
                parts.append(cleaned)
            }
        }
        if snapshot.windowInferred {
            parts.append("inferred")
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private static func isRedundantDetail(_ detail: String, windowLabel: String?) -> Bool {
        guard let windowLabel else { return false }
        let lower = detail.lowercased()
        let servicePrefixes = ["gemini ", "claude/gpt ", "claude ", "codex "]
        guard servicePrefixes.contains(where: { lower.hasPrefix($0) }) else { return false }
        if windowLabel == "7d" && (lower.hasSuffix(" weekly") || lower.hasSuffix(" 7d")) { return true }
        if windowLabel == "5h" && lower.hasSuffix(" 5h") { return true }
        if windowLabel == "1d" && (lower.hasSuffix(" daily") || lower.hasSuffix(" 1d")) { return true }
        if windowLabel == "30d" && (lower.hasSuffix(" monthly") || lower.hasSuffix(" 30d")) { return true }
        return false
    }

    private static func wrappedParagraphStyle(lineSpacing: CGFloat = 1.5) -> NSParagraphStyle {
        let p = NSMutableParagraphStyle()
        p.lineBreakMode = .byWordWrapping
        p.lineSpacing = lineSpacing
        return p
    }

    private static func metadataAttributed(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: [
            .font: metadataFont,
            .foregroundColor: NSColor.secondaryLabelColor,
            .paragraphStyle: wrappedParagraphStyle(),
        ])
    }

    private static func otherLimitAttributed(_ other: UsageWindow, now: Date) -> NSAttributedString {
        let rem = min(100, max(0, 100 - other.usedPercent))
        let para = wrappedParagraphStyle(lineSpacing: 1.5)
        let out = NSMutableAttributedString(string: "\(other.label): ", attributes: [
            .font: otherPrimaryFont,
            .foregroundColor: NSColor.labelColor,
            .paragraphStyle: para,
        ])
        out.append(NSAttributedString(string: "\(Format.percent(rem)) left", attributes: [
            .font: otherNumFont,
            .foregroundColor: NSColor.labelColor,
            .paragraphStyle: para,
        ]))
        out.append(NSAttributedString(string: " (\(Format.percent(other.usedPercent)) used)", attributes: [
            .font: otherSecondaryFont,
            .foregroundColor: NSColor.secondaryLabelColor,
            .paragraphStyle: para,
        ]))
        if let reset = other.resetsAt {
            out.append(NSAttributedString(string: " · resets \(Format.relative(reset, now: now))", attributes: [
                .font: otherSecondaryFont,
                .foregroundColor: NSColor.secondaryLabelColor,
                .paragraphStyle: para,
            ]))
        }
        return out
    }

    private static func noteAttributed(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: [
            .font: noteFont,
            .foregroundColor: NSColor.secondaryLabelColor,
            .paragraphStyle: wrappedParagraphStyle(),
        ])
    }

    private static func errorAttributed(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: [
            .font: errorFont,
            .foregroundColor: NSColor.systemRed,
            .paragraphStyle: wrappedParagraphStyle(),
        ])
    }

    private static func measureHeight(_ attr: NSAttributedString, width: CGFloat) -> CGFloat {
        let bounds = attr.boundingRect(
            with: NSSize(width: width, height: .greatestFiniteMagnitude),
            options: [.usesLineFragmentOrigin, .usesFontLeading]
        )
        return ceil(bounds.height)
    }

    private static func pillSize(text: String, font: NSFont, padX: CGFloat, padY: CGFloat) -> CGSize {
        let sz = (text as NSString).size(withAttributes: [.font: font])
        return CGSize(width: ceil(sz.width) + padX * 2, height: ceil(sz.height) + padY * 2)
    }

    private static func clamp(_ v: CGFloat, min lo: CGFloat, max hi: CGFloat) -> CGFloat {
        Swift.min(hi, Swift.max(lo, v))
    }

    /// Thins dense measurement runs evenly by arc length so dots stay uniformly spaced right up to
    /// the final point without leaving an artificial gap before the end, while preserving sparse points.
    private static func thinnedPoints(_ points: [CGPoint], targetSpacing: CGFloat, minGap: CGFloat) -> [CGPoint] {
        guard points.count > 2 else { return points }

        // Split into contiguous dense runs where consecutive raw points are closer than targetSpacing.
        var runs: [(start: Int, end: Int)] = []
        var runStart = 0
        for i in 1..<points.count {
            if hypot(points[i].x - points[i - 1].x, points[i].y - points[i - 1].y) >= targetSpacing {
                runs.append((runStart, i - 1))
                runStart = i
            }
        }
        runs.append((runStart, points.count - 1))

        var out: [CGPoint] = []
        out.reserveCapacity(points.count)
        for run in runs {
            if run.start == run.end {
                out.append(points[run.start])
                continue
            }

            var cum: [CGFloat] = [0]
            cum.reserveCapacity(run.end - run.start + 1)
            for i in (run.start + 1)...run.end {
                let step = hypot(points[i].x - points[i - 1].x, points[i].y - points[i - 1].y)
                cum.append(cum[cum.count - 1] + step)
            }
            let total = cum[cum.count - 1]

            // Very short interior cluster: emit one anchor instead of two overlapping dots.
            if total < minGap * 0.75 {
                if run.end == points.count - 1 {
                    if run.start == 0 { out.append(points[run.start]) }
                    out.append(points[run.end])
                } else {
                    out.append(points[run.start])
                }
                continue
            }

            var k = max(1, Int((total / targetSpacing).rounded()))
            while k > 1 && (total / CGFloat(k)) < minGap {
                k -= 1
            }
            let step = total / CGFloat(k)

            var runIndices: [Int] = [run.start]
            if k > 1 {
                for m in 1..<k {
                    let goal = CGFloat(m) * step
                    let searchStart = runIndices[runIndices.count - 1] + 1
                    guard searchStart < run.end else { break }
                    var bestIdx = searchStart
                    var bestErr = CGFloat.greatestFiniteMagnitude
                    for idx in searchStart..<run.end {
                        let err = abs(cum[idx - run.start] - goal)
                        if err < bestErr {
                            bestErr = err
                            bestIdx = idx
                        }
                    }
                    runIndices.append(bestIdx)
                }
            }
            runIndices.append(run.end)

            for idx in runIndices {
                out.append(points[idx])
            }
        }
        return out
    }

    private static func bestRect(
        candidates: [CGRect],
        occupied: [CGRect],
        actualSeg: (CGPoint, CGPoint)?,
        projSeg: (CGPoint, CGPoint)?,
        diagSeg: (CGPoint, CGPoint)?
    ) -> CGRect {
        var best = candidates[0]
        var bestScore = Int.max
        for (idx, rect) in candidates.enumerated() {
            var score = idx
            for occ in occupied where occ.intersects(rect) {
                score += 1000
            }
            if let actualSeg, segmentIntersectsRect(actualSeg.0, actualSeg.1, rect.insetBy(dx: -1, dy: -1)) {
                score += 60
            }
            if let projSeg, segmentIntersectsRect(projSeg.0, projSeg.1, rect.insetBy(dx: -1, dy: -1)) {
                score += 35
            }
            if let diagSeg, segmentIntersectsRect(diagSeg.0, diagSeg.1, rect) {
                score += 12
            }
            if score < bestScore {
                bestScore = score
                best = rect
            }
        }
        return best
    }

    /// Liang-Barsky segment-vs-AABB intersection check.
    private static func segmentIntersectsRect(_ p0: CGPoint, _ p1: CGPoint, _ rect: CGRect) -> Bool {
        if rect.contains(p0) || rect.contains(p1) { return true }
        let dx = p1.x - p0.x
        let dy = p1.y - p0.y
        let p = [-dx, dx, -dy, dy]
        let q = [p0.x - rect.minX, rect.maxX - p0.x, p0.y - rect.minY, rect.maxY - p0.y]
        var u1: CGFloat = 0
        var u2: CGFloat = 1
        for i in 0..<4 {
            if abs(p[i]) < 1e-6 {
                if q[i] < 0 { return false }
            } else {
                let t = q[i] / p[i]
                if p[i] < 0 {
                    if t > u2 { return false }
                    if t > u1 { u1 = t }
                } else {
                    if t < u1 { return false }
                    if t < u2 { u2 = t }
                }
            }
        }
        return u1 <= u2
    }
}
