import AppKit

/// Hue/Saturation's hue strip: two rows of the spectrum, hue 0…360 left to right (0° red,
/// 120° green, 240° blue — the core's band convention, `AdjustmentSchema.hueBands` at index × 60).
///
/// The upper row (18 pt) is the spectrum itself with the selected band drawn on it: the hues
/// outside the band dimmed by how little the band weighs them, its weight as a line (top inside
/// the flat top, falling along the ramps), and ticks at the centre, the flat top's edges
/// (± `inner`) and the ramps' ends (± `inner + falloff`). Dragging moves the band: the nearest
/// tick within 5 pt (ties go to the outer, then the inner tick, so a zero-width flat top or ramp
/// can still be opened), or anywhere else inside the band to move its centre. The lower row
/// (10 pt) is the same spectrum after the dialog's adjustment, run through the core's own op
/// (`dr_image_adjust_op` on a 360 × 1 image), so what it shows is what Apply does to each hue.
///
/// It owns no parameters: the dialog sets `placement` (nil on Master: nothing drawn, no drag),
/// `dimmed` (Colorize, where the band does nothing: the upper row dims and drags are refused)
/// and the adjustment, and hears each drag step that changes a whole degree through
/// `onPlacementChanged`, which goes through the same writer as the Center, Inner and Falloff
/// sliders.
final class HueRangeStrip: NSView {
    /// A band's place on the wheel, in degrees: the flat top's centre and half-width, and the
    /// ramp beyond it.
    struct Placement: Equatable {
        var center: Double
        var inner: Double
        var falloff: Double
    }

    /// The selected band's placement; nil on Master.
    var placement: Placement? {
        didSet { needsDisplay = true }
    }

    /// Colorize is on: the upper row dims, no band is drawn and drags are refused.
    var dimmed = false {
        didSet { needsDisplay = true }
    }

    /// A drag step that changed a whole-degree value of the placement.
    var onPlacementChanged: ((Placement) -> Void)?

    private static let upperHeight: CGFloat = 18
    private static let lowerHeight: CGFloat = 10
    private static let gap: CGFloat = 2
    /// How near a tick a press must land to take it.
    private static let grabDistance: CGFloat = 5
    /// How far the hues outside a band are dimmed: brightness falls to a quarter at weight 0.
    private static let dimming: CGFloat = 0.75

    /// The spectrum, HSB(h, 1, 1) for h = 0…359 in sRGB, made once.
    private static let spectrum: RasterImage? = {
        var bytes: [UInt8] = []
        bytes.reserveCapacity(360 * 4)
        for degree in 0..<360 {
            let color = NSColor(
                colorSpace: .sRGB, hue: CGFloat(degree) / 360, saturation: 1, brightness: 1,
                alpha: 1)
            for component in [color.redComponent, color.greenComponent, color.blueComponent] {
                bytes.append(UInt8((min(max(component, 0), 1) * 255).rounded()))
            }
            bytes.append(255)
        }
        return RasterImage.from(rgba: bytes, width: 360, height: 1)
    }()
    private static let spectrumImage: CGImage? = spectrum?.makeCGImage(in: ColorProfile.sRGB)

    /// The lower row: the spectrum after the dialog's adjustment.
    private var adjusted: CGImage?
    /// The drag in progress: what it grabbed, the placement it started from and the hue under
    /// the press.
    private var drag: (handle: Handle, start: Placement, hue: Double)?

    /// What a press can grab, in tie order (a later case wins a tie).
    private enum Handle: Int {
        case center
        case inner
        case outer
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setAccessibilityIdentifier("hue-saturation-strip")
        toolTip = "Drag inside the band to move its centre, or drag its ticks to widen its flat "
            + "top or its ramps. The lower row shows every hue after the adjustment."
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("HueRangeStrip does not support NSCoder")
    }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric,
               height: Self.upperHeight + Self.gap + Self.lowerHeight)
    }

    /// Redraws the lower row from `params`, the dialog's current Hue/Saturation params. A
    /// refusal draws the plain spectrum.
    func showAdjustment(_ params: [String: Any]) {
        adjusted = Self.spectrum?.applyingAdjustment(op: "hue_saturation", params: params)?
            .makeCGImage(in: ColorProfile.sRGB)
        needsDisplay = true
    }

    // MARK: - Geometry

    private var upperRect: NSRect {
        NSRect(x: bounds.minX, y: bounds.maxY - Self.upperHeight,
               width: bounds.width, height: Self.upperHeight)
    }

    private var lowerRect: NSRect {
        NSRect(x: bounds.minX, y: bounds.minY, width: bounds.width, height: Self.lowerHeight)
    }

    /// The hue under view x (not wrapped: a drag past either end keeps counting).
    private func hue(atX x: CGFloat) -> Double {
        guard bounds.width > 0 else { return 0 }
        return Double((x - bounds.minX) / bounds.width) * 360
    }

    /// The view x of `hue`, wrapped into 0…360.
    private func x(ofHue hue: Double) -> CGFloat {
        bounds.minX + CGFloat(Self.wrapped(hue) / 360) * bounds.width
    }

    /// `hue` wrapped into 0…360. Adding 0 turns a −0 (a centre rounded up from just below 0°) into +0,
    /// so it never reaches a readout as "-0°" or the band's params as −0.
    private static func wrapped(_ hue: Double) -> Double {
        let turn = hue.truncatingRemainder(dividingBy: 360)
        return turn < 0 ? turn + 360 : turn + 0
    }

    /// The angle between two hues, 0…180.
    private static func angle(_ a: Double, _ b: Double) -> Double {
        let d = abs(a - b).truncatingRemainder(dividingBy: 360)
        return min(d, 360 - d)
    }

    /// The band's weight at `hue`: 1 on the flat top, falling linearly to 0 across the ramp.
    /// The core places these edges on its 1536-unit wheel (`core/src/adjust_hue_saturation.rs`,
    /// `handle`), which differs from whole degrees by under a pixel at this width.
    private static func weight(_ hue: Double, _ placement: Placement) -> Double {
        let distance = angle(hue, placement.center)
        if distance <= placement.inner { return 1 }
        guard placement.falloff > 0 else { return 0 }
        return max(0, 1 - (distance - placement.inner) / placement.falloff)
    }

    /// Each tick's hue and what it grabs.
    private static func ticks(_ placement: Placement) -> [(hue: Double, handle: Handle)] {
        let outer = placement.inner + placement.falloff
        return [
            (placement.center, .center),
            (placement.center - placement.inner, .inner),
            (placement.center + placement.inner, .inner),
            (placement.center - outer, .outer),
            (placement.center + outer, .outer),
        ]
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        guard bounds.width > 0, let context = NSGraphicsContext.current?.cgContext else { return }
        context.interpolationQuality = .none
        if let spectrum = Self.spectrumImage {
            context.draw(spectrum, in: upperRect)
            context.draw(adjusted ?? spectrum, in: lowerRect)
        }
        if dimmed {
            // Black is brightness itself: the upper row darkens rather than tints.
            NSColor.black.withAlphaComponent(0.6).setFill()
            upperRect.fill()
        } else if let placement {
            drawBand(placement)
        }
    }

    /// The band on the upper row: the dimming, the weight line and the ticks.
    private func drawBand(_ placement: Placement) {
        let rect = upperRect
        let columns = Int(rect.width.rounded(.up))
        let line = NSBezierPath()
        line.lineWidth = 1
        for column in 0..<columns {
            let columnX = rect.minX + CGFloat(column)
            let weight = CGFloat(Self.weight(hue(atX: columnX + 0.5), placement))
            let dim = Self.dimming * (1 - weight)
            if dim > 0 {
                NSColor.black.withAlphaComponent(dim).setFill()
                NSRect(x: columnX, y: rect.minY, width: 1, height: rect.height).fill()
            }
            let point = NSPoint(
                x: columnX + 0.5, y: rect.minY + 0.5 + weight * (rect.height - 1))
            if column == 0 { line.move(to: point) } else { line.line(to: point) }
        }
        DS.textStrong.setStroke()
        line.stroke()
        for tick in Self.ticks(placement) {
            let tickX = min(max(x(ofHue: tick.hue).rounded(.down), rect.minX), rect.maxX - 1)
                + 0.5
            let mark = NSBezierPath()
            mark.move(to: NSPoint(x: tickX, y: rect.minY))
            mark.line(to: NSPoint(x: tickX, y: rect.maxY))
            mark.lineWidth = 1
            mark.stroke()
        }
    }

    // MARK: - Dragging

    override func mouseDown(with event: NSEvent) {
        drag = nil
        guard !dimmed, let placement, bounds.width > 0 else { return }
        let pressX = convert(event.locationInWindow, from: nil).x
        let pressHue = hue(atX: pressX)
        if let handle = grabbedTick(at: pressX, placement) {
            drag = (handle, placement, pressHue)
        } else if Self.angle(pressHue, placement.center) <= placement.inner + placement.falloff {
            drag = (.center, placement, pressHue)
        }
    }

    override func mouseDragged(with event: NSEvent) {
        step(event)
    }

    override func mouseUp(with event: NSEvent) {
        step(event)
        drag = nil
    }

    /// The tick nearest view x within `grabDistance`, measured around the wheel; a tie goes to
    /// the outer, then the inner tick.
    private func grabbedTick(at pressX: CGFloat, _ placement: Placement) -> Handle? {
        var best: (distance: CGFloat, handle: Handle)?
        for tick in Self.ticks(placement) {
            let at = x(ofHue: tick.hue)
            let distance = [at - bounds.width, at, at + bounds.width]
                .map { abs($0 - pressX) }.min() ?? .infinity
            guard distance <= Self.grabDistance else { continue }
            if let current = best, distance > current.distance
                || (distance == current.distance && tick.handle.rawValue <= current.handle.rawValue) {
                continue
            }
            best = (distance, tick.handle)
        }
        return best?.handle
    }

    /// One drag step: the grabbed value from the pointer's hue, reported when a whole degree
    /// changed. The centre follows the pointer's travel, wrapped into 0…359; a flat top's edge
    /// sets `inner` to its angle from the centre, a ramp's end sets `falloff` to its angle past
    /// the flat top, each held to 0…180.
    private func step(_ event: NSEvent) {
        guard let drag, !dimmed, let current = placement else { return }
        let pointerHue = hue(atX: convert(event.locationInWindow, from: nil).x)
        let distance = Self.angle(pointerHue, drag.start.center)
        var next = drag.start
        switch drag.handle {
        case .center:
            next.center = Self.wrapped((drag.start.center + pointerHue - drag.hue).rounded())
        case .inner:
            next.inner = min(max(distance.rounded(), 0), 180)
        case .outer:
            next.falloff = min(max((distance - drag.start.inner).rounded(), 0), 180)
        }
        guard next != current else { return }
        placement = next
        onPlacementChanged?(next)
    }
}
