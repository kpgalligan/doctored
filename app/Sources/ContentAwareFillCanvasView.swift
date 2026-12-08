import AppKit

// Core owns recipe rasterization and synthesis; the view draws geometry/display only.

/// Source-coordinate geometry overlay only. The core remains the sole owner of
/// committed eligibility and image synthesis. 100% is one source per backing
/// pixel and opens on the centre of the selection's bounds; the same viewport is
/// retained across Before/After switches. At 100%, Pan mode, a Space-drag (with
/// the preview or one of the sheet's integer fields focused) and scrolling pan;
/// at Fit they move nothing and paint nothing.
final class ContentAwareFillCanvasView: NSView {
    enum Mode: Int { case pan, includeBrush, excludeBrush, includeRect, excludeRect }
    var image: CGImage? { didSet { needsDisplay = true } }
    var sourceMask = ContentAwareSourceMask() { didSet { needsDisplay = true } }
    var mode = Mode.pan
    var radius: CGFloat = 20
    var showSource = true { didSet { needsDisplay = true } }
    var nativeDetail = false { didSet { needsDisplay = true } }
    var onOperation: (([String: Any]) -> Void)?
    /// The selection's display outline, for drawing only: it is nil for some exact selections.
    var selectionPath: CGPath?
    /// `CanvasSelection.bounds` in canvas pixels, exact for every shape: where 100% opens.
    var selectionBounds: CGRect?
    /// The 100% viewport's centre as fractions of the image; nil until the first pan.
    private var center: CGPoint?
    private var points: [CGPoint] = []
    private var dragStart: CGPoint?
    private var originalCenter = CGPoint.zero
    private var spaceHeld = false
    /// Latched at mouseDown: this gesture pans rather than paints.
    private var dragPans = false
    private var spaceMonitor: Any?
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    // Apps linked against macOS 14+ no longer clip a view's drawing to its bounds by default:
    // at 100% the image rect is larger than the preview, and it covered the whole sheet.
    override init(frame: NSRect) { super.init(frame: frame); wantsLayer = true; clipsToBounds = true }
    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("ContentAwareFillCanvasView does not support NSCoder") }
    deinit { if let spaceMonitor { NSEvent.removeMonitor(spaceMonitor) } }

    /// Space goes to whichever view has the keyboard, often the Radius field the user just
    /// edited, so a local monitor catches it before dispatch while the view is in a window.
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        spaceHeld = false
        if let spaceMonitor { NSEvent.removeMonitor(spaceMonitor); self.spaceMonitor = nil }
        guard window != nil else { return }
        spaceMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) {
            [weak self] event in
            guard let self else { return event }
            return self.spaceKey(event)
        }
    }

    /// The Space monitor's body; nil consumes the event. Only a plain Space (Shift allowed) in
    /// this view's window counts. Its key-down (repeats included) holds pan while the first
    /// responder is no control (the preview, the window or a text field's editor, where a space
    /// would only invalidate the candidate), so a focused button, pop-up or checkbox keeps Space;
    /// its key-up releases pan.
    private func spaceKey(_ event: NSEvent) -> NSEvent? {
        guard let window, event.window === window, event.keyCode == 49,
              event.modifierFlags.isDisjoint(with: [.command, .control, .option]) else { return event }
        if event.type == .keyDown {
            guard !(window.firstResponder is NSControl) else { return event }
            spaceHeld = true
            return nil
        }
        guard spaceHeld else { return event }
        spaceHeld = false
        return nil
    }

    private var viewCenter: CGPoint {
        if let center { return center }
        guard let image, let selectionBounds, image.width > 0, image.height > 0 else {
            return CGPoint(x: 0.5, y: 0.5)
        }
        return CGPoint(x: min(1, max(0, selectionBounds.midX / CGFloat(image.width))),
                       y: min(1, max(0, selectionBounds.midY / CGFloat(image.height))))
    }

    private var scale: CGFloat {
        guard let image else { return 1 }
        return nativeDetail ? 1 / (window?.backingScaleFactor ?? 1)
            : min(bounds.width / CGFloat(image.width), bounds.height / CGFloat(image.height))
    }
    private var imageRect: CGRect {
        guard let image else { return .zero }
        let size = CGSize(width: CGFloat(image.width) * scale, height: CGFloat(image.height) * scale)
        let focus = nativeDetail ? viewCenter : CGPoint(x: 0.5, y: 0.5)
        return CGRect(x: bounds.midX - size.width * focus.x,
            y: bounds.midY - size.height * focus.y, width: size.width, height: size.height)
    }
    private func point(_ event: NSEvent) -> CGPoint {
        let p = convert(event.locationInWindow, from: nil), rect = imageRect
        return CGPoint(x: (p.x - rect.minX) / scale, y: (p.y - rect.minY) / scale)
    }
    override func draw(_ dirtyRect: NSRect) {
        NSColor.black.withAlphaComponent(0.8).setFill(); bounds.fill()
        guard let image, let context = NSGraphicsContext.current?.cgContext else { return }
        let rect = imageRect
        context.saveGState()
        context.translateBy(x: rect.minX, y: rect.minY)
        context.scaleBy(x: scale, y: scale)
        let extent = CGRect(x: 0, y: 0, width: image.width, height: image.height)
        context.clip(to: extent)
        context.saveGState(); context.translateBy(x: 0, y: CGFloat(image.height)); context.scaleBy(x: 1, y: -1)
        context.interpolationQuality = nativeDetail ? .none : .high
        context.draw(image, in: extent); context.restoreGState()
        if showSource {
            // An isolated transparency group makes last-write-wins marks
            // replace the overlay, matching the recipe's editing semantics.
            context.setAlpha(0.24); context.beginTransparencyLayer(auxiliaryInfo: nil)
            context.setBlendMode(.copy)
            context.setFillColor((sourceMask.initial == "all" ? NSColor.systemGreen : .systemRed).cgColor)
            context.fill(extent)
            for operation in sourceMask.operations { draw(operation, in: context) }
            if let operation = gestureOperation { draw(operation, in: context) }
            context.endTransparencyLayer()
        }
        if let selectionPath {
            context.setAlpha(1); context.setBlendMode(.normal)
            context.addPath(selectionPath); context.setLineWidth(3 / scale)
            context.setStrokeColor(NSColor.black.cgColor); context.strokePath()
            context.addPath(selectionPath); context.setLineWidth(1 / scale)
            context.setStrokeColor(NSColor.white.cgColor); context.strokePath()
        }
        context.restoreGState()
    }
    private func draw(_ operation: [String: Any], in context: CGContext) {
        guard let op = operation["op"] as? String else { return }
        let color = op.hasPrefix("include") ? NSColor.systemGreen : .systemRed
        context.setFillColor(color.cgColor); context.setStrokeColor(color.cgColor)
        if op.hasSuffix("rect"), let x = operation["x"] as? Double,
           let y = operation["y"] as? Double, let width = operation["width"] as? Double,
           let height = operation["height"] as? Double {
            context.fill(CGRect(x: x, y: y, width: width, height: height))
        } else if let points = operation["points"] as? [[Double]],
                  let radius = operation["radius"] as? Double, let first = points.first, first.count == 2 {
            if points.count == 1 {
                context.fillEllipse(in: CGRect(x: first[0] - radius, y: first[1] - radius,
                    width: radius * 2, height: radius * 2))
            } else {
                context.beginPath(); context.move(to: CGPoint(x: first[0], y: first[1]))
                for point in points.dropFirst() where point.count == 2 {
                    context.addLine(to: CGPoint(x: point[0], y: point[1]))
                }
                context.setLineWidth(radius * 2); context.setLineCap(.round); context.setLineJoin(.round)
                context.strokePath()
            }
        }
    }
    private var gestureOperation: [String: Any]? {
        guard let first = points.first, let last = points.last else { return nil }
        switch mode {
        case .pan: return nil
        case .includeBrush, .excludeBrush:
            return ["op": mode == .includeBrush ? "include_brush" : "exclude_brush",
                "radius": Double(radius), "points": points.map { [Double($0.x), Double($0.y)] }]
        case .includeRect, .excludeRect:
            guard abs(last.x - first.x) > 0, abs(last.y - first.y) > 0 else { return nil }
            return ["op": mode == .includeRect ? "include_rect" : "exclude_rect",
                "x": Double(min(first.x, last.x)), "y": Double(min(first.y, last.y)),
                "width": Double(abs(last.x - first.x)), "height": Double(abs(last.y - first.y))]
        }
    }
    override func mouseDown(with event: NSEvent) {
        guard image != nil else { return }
        window?.makeFirstResponder(self)
        dragPans = mode == .pan || spaceHeld
        dragStart = convert(event.locationInWindow, from: nil); originalCenter = viewCenter
        if !dragPans { points = [point(event)]; needsDisplay = true }
    }
    override func mouseDragged(with event: NSEvent) {
        guard let dragStart, image != nil else { return }
        if dragPans {
            guard nativeDetail else { return }
            let p = convert(event.locationInWindow, from: nil)
            pan(from: originalCenter, by: CGVector(dx: p.x - dragStart.x, dy: p.y - dragStart.y))
            return
        }
        if points.count < 4096 {
            let p = point(event)
            if mode == .includeRect || mode == .excludeRect { points = [points[0], p] }
            else { points.append(p) }
        }
        needsDisplay = true
    }
    override func mouseUp(with event: NSEvent) {
        if dragStart != nil { mouseDragged(with: event) }
        let operation = gestureOperation
        points = []; dragStart = nil; dragPans = false; needsDisplay = true
        if let operation { onOperation?(operation) }
    }
    /// At 100% a scroll pans: the content follows it as a pan drag moves it. A line-based wheel
    /// moves 10 pt per line.
    override func scrollWheel(with event: NSEvent) {
        guard nativeDetail, image != nil else { super.scrollWheel(with: event); return }
        let step: CGFloat = event.hasPreciseScrollingDeltas ? 1 : 10
        pan(from: viewCenter,
            by: CGVector(dx: event.scrollingDeltaX * step, dy: event.scrollingDeltaY * step))
    }
    private func pan(from start: CGPoint, by delta: CGVector) {
        guard let image else { return }
        center = CGPoint(x: min(1, max(0, start.x - delta.dx / (CGFloat(image.width) * scale))),
                         y: min(1, max(0, start.y - delta.dy / (CGFloat(image.height) * scale))))
        needsDisplay = true
    }
}
