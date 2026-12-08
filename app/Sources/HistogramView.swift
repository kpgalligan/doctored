import AppKit

/// The ONE histogram plot: per-channel or luminosity, with a clipping wedge
/// at each end. Used by the Info panel, the Levels sheets and — through
/// `drawHistogram` — the Curves editor, so a tone the user reads in one
/// place is the same picture in the others.
final class HistogramView: NSView {
    /// Which counts the plot shows. `.rgb` overlays all three channels;
    /// `.luminosity` is the Rec. 709 luma the core bins alongside them.
    enum Display: Int, CaseIterable {
        case luminosity
        case rgb
        case red
        case green
        case blue

        var displayName: String {
            switch self {
            case .luminosity: return "Luminosity"
            case .rgb: return "RGB"
            case .red: return "Red"
            case .green: return "Green"
            case .blue: return "Blue"
            }
        }
    }

    var bins: HistogramBins? {
        didSet { needsDisplay = true }
    }
    var display: Display = .luminosity {
        didSet { needsDisplay = true }
    }
    /// #1 Lab phase 1c: a Lab Color document's Lightness, a and b bars, drawn neutral — the
    /// red, green and blue rows hold L*, a* and b* codes, not colours.
    var neutralPlanes = false {
        didSet { needsDisplay = true }
    }
    /// Why the bins could not be read, shown as the tooltip while the
    /// plot says `unavailableTitle`; nil for a plot that is merely empty.
    var unavailableReason: String? {
        didSet {
            toolTip = unavailableReason
            needsDisplay = true
        }
    }

    /// The Levels input points, on the plot's own 0…1 input axis.
    struct LevelMarkers: Equatable {
        var black: Double
        var white: Double
        /// The input that maps to output 0.5 at the stage's gamma.
        var midtone: Double
    }

    /// Levels' input plot draws a line at each point (Black and White
    /// solid, the midtone dashed); nil, the default, draws none, so the
    /// other plots are unchanged.
    var levelMarkers: LevelMarkers? {
        didSet { needsDisplay = true }
    }

    /// What an adjustment sheet's plot says when its read failed.
    static let unavailableTitle = "Histogram unavailable"

    /// 256 bins at 1 pt each, so a bar is a bar and nothing is resampled. A
    /// caller that pins a narrower width resamples the bars (Levels does, so its
    /// plot lines up with its sliders).
    override var intrinsicContentSize: NSSize { NSSize(width: 256, height: 72) }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("HistogramView does not support NSCoder")
    }

    override func draw(_ dirtyRect: NSRect) {
        let rect = bounds
        guard rect.width > 0, rect.height > 0 else { return }
        DS.canvasVoid.setFill()
        NSBezierPath(rect: rect).fill()
        if let bins = bins {
            drawHistogram(bins, display: display, in: rect.insetBy(dx: 1, dy: 1),
                          neutral: neutralPlanes)
        } else if unavailableReason != nil {
            drawHistogramUnavailable(in: rect)
        }
        if let levelMarkers { drawMarkers(levelMarkers) }
        let frame = NSBezierPath(rect: rect.insetBy(dx: 0.5, dy: 0.5))
        frame.lineWidth = 1
        DS.border.setStroke()
        frame.stroke()
    }

    /// x of normalized input `value` (clamped 0…1): the bars' rect,
    /// `bounds.insetBy(dx: 1, dy: 1)`, spans 0…1 left to right.
    func markerX(_ value: Double) -> CGFloat {
        let r = bounds.insetBy(dx: 1, dy: 1)
        return r.minX + CGFloat(min(max(value, 0), 1)) * r.width
    }

    /// 1 pt lines over the bars' rect, each on the pixel column holding its
    /// x (kept inside the rect, so 1 never lands on the frame).
    private func drawMarkers(_ markers: LevelMarkers) {
        let inner = bounds.insetBy(dx: 1, dy: 1)
        guard inner.width >= 1, inner.height > 0 else { return }
        DS.textStrong.withAlphaComponent(0.85).setStroke()
        let lines = [(markers.black, false), (markers.white, false), (markers.midtone, true)]
        for (value, dashed) in lines {
            let x = min(markerX(value).rounded(.down), inner.maxX - 1) + 0.5
            let line = NSBezierPath()
            line.move(to: NSPoint(x: x, y: inner.minY))
            line.line(to: NSPoint(x: x, y: inner.maxY))
            line.lineWidth = 1
            if dashed { line.setLineDash([3, 2], count: 2, phase: 0) }
            line.stroke()
        }
    }
}

/// The plot itself, so the Curves editor draws the same picture inside its
/// own `plotRect` without owning a subview.
///
/// Bars scale by `bins.plotPeak` and are clamped to the rect. The peak is
/// robust (`HistogramBins.robustPeak`): a smooth hill draws unchanged, at its
/// own height; a spike or plateau up to 4 bins wide, mid-range or against
/// either end, is clipped and draws to the top instead of flattening every
/// other tone; and bins 0 and 255 set it only when every inner bin is empty,
/// so one spike at pure black or pure white cannot flatten everything between
/// them. The two end bins are instead reported by the clipping wedges at the
/// top corners, which light when at least 0.1 % of
/// the counted pixels sit there: the same "enough pixels to matter"
/// threshold Auto Tone clips by, so the warning and the automatic
/// correction agree about what counts as clipped.
///
/// Nothing here fills a background: the caller owns its ground (the view
/// below, and `CurveEditorView`'s own `DS.canvasVoid` fill). `neutral` draws a single plane in
/// the luminosity colour (a Lab document's Lightness, a or b, #1 Lab phase 1c).
func drawHistogram(_ bins: HistogramBins, display: HistogramView.Display, in rect: NSRect,
                   neutral: Bool = false) {
    guard rect.width > 0, rect.height > 0 else { return }
    let peak = CGFloat(bins.plotPeak)

    func bars(_ counts: [Double], _ color: NSColor) {
        let path = NSBezierPath()
        let step = rect.width / 256
        for bin in 0..<256 {
            let height = min(CGFloat(counts[bin]) / peak, 1) * rect.height
            guard height > 0 else { continue }
            path.appendRect(
                NSRect(
                    x: rect.minX + CGFloat(bin) * step, y: rect.minY,
                    width: max(step, 1), height: height))
        }
        color.setFill()
        path.fill()
    }

    let neutralColor = DS.textFaint.withAlphaComponent(0.75)
    switch display {
    case .red where neutral:
        bars(bins.red, neutralColor)
    case .green where neutral:
        bars(bins.green, neutralColor)
    case .blue where neutral:
        bars(bins.blue, neutralColor)
    case .luminosity:
        bars(bins.luma, DS.textFaint.withAlphaComponent(0.75))
    case .rgb:
        // Overlaid at partial alpha rather than stacked: where the three
        // agree the bar reads neutral, which is what "this tone is grey"
        // looks like in every editor's RGB histogram.
        bars(bins.red, NSColor.systemRed.withAlphaComponent(0.45))
        bars(bins.green, NSColor.systemGreen.withAlphaComponent(0.45))
        bars(bins.blue, NSColor.systemBlue.withAlphaComponent(0.45))
    case .red:
        bars(bins.red, CurveChannel.red.strokeColor.withAlphaComponent(0.7))
    case .green:
        bars(bins.green, CurveChannel.green.strokeColor.withAlphaComponent(0.7))
    case .blue:
        bars(bins.blue, CurveChannel.blue.strokeColor.withAlphaComponent(0.7))
    }

    let threshold = Double(bins.total) * 0.001
    let side: CGFloat = 7
    func wedge(atLeft left: Bool) {
        let path = NSBezierPath()
        let x = left ? rect.minX : rect.maxX
        let dx: CGFloat = left ? side : -side
        path.move(to: NSPoint(x: x, y: rect.maxY))
        path.line(to: NSPoint(x: x + dx, y: rect.maxY))
        path.line(to: NSPoint(x: x, y: rect.maxY - side))
        path.close()
        NSColor.systemOrange.withAlphaComponent(0.9).setFill()
        path.fill()
    }
    if bins.total > 0, Double(bins.shadowClipped) > threshold { wedge(atLeft: true) }
    if bins.total > 0, Double(bins.highlightClipped) > threshold { wedge(atLeft: false) }
}

/// `HistogramView.unavailableTitle`, centred in `rect` — what the Levels and
/// Curves plots show when their read failed. The reason is the
/// caller's tooltip.
func drawHistogramUnavailable(in rect: NSRect) {
    let style = NSMutableParagraphStyle()
    style.alignment = .center
    let title = NSAttributedString(string: HistogramView.unavailableTitle, attributes: [
        .font: DS.sans(11),
        .foregroundColor: DS.textMuted,
        .paragraphStyle: style,
    ])
    let height = title.size().height
    title.draw(in: NSRect(x: rect.minX, y: rect.midY - height / 2,
                          width: rect.width, height: height))
}
