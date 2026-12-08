import AppKit

/// The Liquify workspace's picture: one proxy pixel per point at 100%,
/// with smooth display sampling below 100 %, nearest at 100 % and above;
/// scrolling and magnification belong to the surrounding NSScrollView. It draws what the sheet hands it and forwards
/// drags and pointer moves through the `on*` closures. It takes the keyboard on a press and
/// forwards its keys through `onKey`, where the sheet uses [ and ] (Size) and the tools' letters.
/// Points are in proxy pixels, row 0 at the top.
final class LiquifyCanvasView: NSView {
    /// The proxy through the field.
    var image: CGImage? { didSet { needsDisplay = true } }
    /// With a selection: the untouched proxy, shown where the selection is not.
    var baseImage: CGImage? { didSet { needsDisplay = true } }
    /// With a selection: its coverage as a gray image, white = selected.
    var clipMask: CGImage? { didSet { needsDisplay = true } }
    /// Show Mesh: the grid through the field.
    var meshImage: CGImage? { didSet { needsDisplay = true } }
    /// Show Mask: the freeze coverage as a gray image, white = frozen.
    var freezeImage: CGImage? { didSet { needsDisplay = true } }
    /// Show Mask: the frozen area's edge (freeze coverage >= 128), proxy pixels, y down.
    var freezeOutline: NSBezierPath? { didSet { needsDisplay = true } }
    /// The brush outline at the pointer. A move redraws only the circle's old and new rects.
    var brush: (center: CGPoint, radius: CGFloat)? {
        didSet {
            if let old = brushBounds(oldValue) { setNeedsDisplay(old) }
            if let new = brushBounds(brush) { setNeedsDisplay(new) }
        }
    }

    /// A drag began at this point with these modifiers; false leaves it to the view.
    var onStrokeBegin: ((CGPoint, NSEvent.ModifierFlags) -> Bool)?
    var onStrokeMove: ((CGPoint) -> Void)?
    var onStrokeEnd: (() -> Void)?
    /// The pointer is at this point, or (nil) has left the view.
    var onHover: ((CGPoint?) -> Void)?
    /// A key while the preview has the keyboard; true when the sheet used it, false passes it on.
    var onKey: ((NSEvent) -> Bool)?
    /// The liquified layer's rect in document canvas pixels, which the proxy (this view's
    /// bounds) covers: how a canvas pixel finds its place here (`point(canvasPixel:)`).
    var layerFrame: CGRect = .zero

    private var stroking = false
    private var tracking: NSTrackingArea?
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override init(frame: NSRect) { super.init(frame: frame) }
    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("LiquifyCanvasView does not support NSCoder") }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero,
                                  options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                  owner: self, userInfo: nil)
        addTrackingArea(area)
        tracking = area
    }

    override func mouseMoved(with event: NSEvent) { onHover?(convert(event.locationInWindow, from: nil)) }
    override func mouseExited(with event: NSEvent) { onHover?(nil) }

    /// A document canvas pixel as a point of this view (proxy pixels), the inverse of
    /// `LiquifySession.canvasPoint(proxy:)`; nil before the layer's frame is known.
    func point(canvasPixel pixel: CGPoint) -> CGPoint? {
        guard layerFrame.width > 0, layerFrame.height > 0 else { return nil }
        return CGPoint(x: (pixel.x - layerFrame.minX) * bounds.width / layerFrame.width,
                       y: (pixel.y - layerFrame.minY) * bounds.height / layerFrame.height)
    }

    override func keyDown(with event: NSEvent) {
        if onKey?(event) != true { super.keyDown(with: event) }
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        stroking = onStrokeBegin?(convert(event.locationInWindow, from: nil), event.modifierFlags) ?? false
        if !stroking { super.mouseDown(with: event) }
    }

    override func mouseDragged(with event: NSEvent) {
        guard stroking else { super.mouseDragged(with: event); return }
        let point = convert(event.locationInWindow, from: nil)
        onHover?(point)
        onStrokeMove?(point)
    }

    override func mouseUp(with event: NSEvent) {
        guard stroking else { super.mouseUp(with: event); return }
        stroking = false
        onStrokeEnd?()
    }

    /// Display sampling: `.high` below 1, `.none` at 1 and above. Below 100 % nearest
    /// sampling drops whole one-pixel lines (the mesh's among them), while smoothing keeps
    /// every line, fainter; at 100 % and above a zoomed pixel reads as a square.
    static func interpolation(at magnification: CGFloat) -> CGInterpolationQuality {
        magnification >= 1 ? .none : .high
    }

    override func draw(_ dirtyRect: NSRect) {
        let visible = dirtyRect.intersection(bounds)
        DS.checkerA.setFill(); visible.fill()
        let side: CGFloat = 12
        let firstX = Int(floor(visible.minX / side)), lastX = Int(ceil(visible.maxX / side))
        let firstY = Int(floor(visible.minY / side)), lastY = Int(ceil(visible.maxY / side))
        DS.checkerB.setFill()
        if firstX < lastX, firstY < lastY {
            for y in firstY..<lastY {
                for x in firstX..<lastX where (x + y) % 2 == 0 {
                    // The last row and column are cut at the bounds: the view does not clip.
                    NSRect(x: CGFloat(x) * side, y: CGFloat(y) * side, width: side, height: side)
                        .intersection(visible).fill()
                }
            }
        }
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        // CoreGraphics draws an image and a clipping mask bottom-up; the view
        // is flipped, so the pictures are drawn in an upright copy of its space.
        context.saveGState()
        context.translateBy(x: 0, y: bounds.height)
        context.scaleBy(x: 1, y: -1)
        context.interpolationQuality = Self.interpolation(at: enclosingScrollView?.magnification ?? 1)
        let frame = CGRect(origin: .zero, size: bounds.size)
        if let clipMask, let image {
            // base·(1 − coverage) + image·coverage, as the commit writes it, in a
            // layer of their own so a transparent result stays transparent over
            // the checkerboard: the base, erased through the mask, then the
            // image added through the mask.
            context.beginTransparencyLayer(auxiliaryInfo: nil)
            if let baseImage { context.draw(baseImage, in: frame) }
            context.saveGState()
            context.clip(to: frame, mask: clipMask)
            context.setBlendMode(.destinationOut)
            context.setFillColor(NSColor.black.cgColor)
            context.fill(frame)
            context.setBlendMode(.plusLighter)
            context.draw(image, in: frame)
            context.restoreGState()
            context.endTransparencyLayer()
        } else if let image {
            context.draw(image, in: frame)
        }
        if let meshImage { context.draw(meshImage, in: frame) }
        if let freezeImage {
            context.saveGState()
            context.clip(to: frame, mask: freezeImage)
            context.setFillColor(DS.coral.withAlphaComponent(0.4).cgColor)
            context.fill(frame)
            context.restoreGState()
        }
        context.restoreGState()
        if let freezeOutline { strokeOutline(freezeOutline) }
        drawBrush()
    }

    /// One screen pixel, in proxy pixels, at the current magnification.
    private var hairline: CGFloat { 1 / max(enclosingScrollView?.magnification ?? 1, 0.01) }

    /// The brush as a circle one screen pixel wide at any magnification.
    private func drawBrush() {
        guard let brush, brush.radius > 0 else { return }
        strokeOutline(NSBezierPath(ovalIn: NSRect(x: brush.center.x - brush.radius, y: brush.center.y - brush.radius,
                                                  width: brush.radius * 2, height: brush.radius * 2)))
    }

    /// A line one screen pixel wide at any magnification, dark under light so
    /// it reads on any picture and over the freeze tint: black at half
    /// opacity three hairlines wide, then white one hairline wide.
    private func strokeOutline(_ path: NSBezierPath) {
        path.lineWidth = hairline * 3
        NSColor.black.withAlphaComponent(0.5).setStroke()
        path.stroke()
        path.lineWidth = hairline
        NSColor.white.setStroke()
        path.stroke()
    }

    /// The rect a brush circle draws in: the circle's, padded by two hairlines
    /// and a point for the dark stroke and its antialiasing; nil with no circle.
    private func brushBounds(_ brush: (center: CGPoint, radius: CGFloat)?) -> NSRect? {
        guard let brush, brush.radius > 0 else { return nil }
        let reach = brush.radius + 2 * hairline + 1
        return NSRect(x: brush.center.x - reach, y: brush.center.y - reach, width: reach * 2, height: reach * 2)
    }
}
