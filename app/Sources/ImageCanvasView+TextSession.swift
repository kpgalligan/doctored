import AppKit

// `TextSessionHostView` is a flipped canvas subview at the session origin holding the NSTextView at
// (0, 0), its frame `scale ×` the view's size, its bounds the view's size and its `frameRotation`
// the angle; `textSessionPresentation` is the ONE placement rule (a transformed layer whose quad
// overlaps the canvas opens exactly at its anchor, everything else at the upright clamp, a new
// session's at the whole-pixel anchor its commit takes),
// point text never wraps (`fitUnwrappedTextSession`), and the commit reads `textSessionOrigin`
// and `textSessionBox` (the host's `boxWidth`), never the text view's frame, which AppKit may
// widen to whole device pixels at a fractional zoom. A reopening click's
// caret lands where it was clicked (`placeTextSessionCaret`), a Text-tool drag previews its box
// (`drawTextBoxDrag`), and an open session is the only outline (`activeLayerBoundsGuide`). While
// the canvas shows the session's own render (EditorViewController+TextStack),
// the editor draws its caret and a faint selection but no glyphs (`textSessionGlyphsHidden`);
// `textSessionPayload()` is the one payload the commit and that render both read.

/// The on-canvas text editor's host: a flipped canvas subview
/// whose frame sits at the session's origin and turns and scales the
/// NSTextView inside it by the layer's `TextSessionPlacement`, so a rotated
/// or scaled text layer is edited where its glyphs are. The text view sits
/// at (0, 0) in the host; the host's frame is `scale ×` the text view's
/// size, its bounds the text view's size, and its `frameRotation` the
/// placement's angle about the origin — the layer's anchor.
final class TextSessionHostView: NSView {
    let placement: TextSessionPlacement
    let sessionOrigin: CGPoint
    /// The box width the session opened at (beginTextSession's clamped `width`): the editor's
    /// text-container width and a paragraph commit's `.width`. AppKit may widen the text view's
    /// frame to whole device pixels at a fractional zoom, so nothing reads the frame for the box.
    let boxWidth: CGFloat
    /// Point text: the editor never wraps it (`fitUnwrappedTextSession`),
    /// because the commit lays point text out unwrapped.
    let unwrapped: Bool

    init(origin: CGPoint, placement: TextSessionPlacement, boxWidth: CGFloat,
         unwrapped: Bool = false) {
        self.placement = placement
        self.sessionOrigin = origin
        self.boxWidth = boxWidth
        self.unwrapped = unwrapped
        super.init(frame: NSRect(origin: origin, size: .zero))
    }

    override var isFlipped: Bool { true }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("TextSessionHostView does not support NSCoder") }
}

extension ImageCanvasView {
    /// The ONE placement rule for a new session of `size` at `point`. A
    /// transformed layer whose editor quad overlaps the canvas opens exactly
    /// at its anchor, turned and scaled. Everything else — a new session, an
    /// untransformed or mirrored layer, a transformed one entirely off the
    /// canvas — opens upright at the original clamp: shifted left so the box
    /// does not overhang the right edge, and for a re-edit (`editing`) also
    /// clamped vertically. A new session's clamp is then placed at whole
    /// pixels (`DescribedLayer.placementAnchor`, the anchor its commit takes),
    /// so its editor sits on the stacked render of that commit
    /// (EditorViewController+TextStack.swift); a re-edit keeps its exact origin.
    func textSessionPresentation(
        at point: CGPoint, size: CGSize, placement: TextSessionPlacement, editing: Bool
    ) -> (origin: CGPoint, placement: TextSessionPlacement) {
        if !placement.isIdentity,
           TextSessionPlacement.convexQuad(
               placement.quad(origin: point, size: size), overlaps: bounds) {
            return (point, placement)
        }
        let x = max(0, min(point.x, bounds.width - size.width))
        guard editing else {
            let clamp = CGPoint(x: x, y: point.y)
            return (DescribedLayer.placementAnchor(clamp, transform: .identity), .identity)
        }
        let y = max(0, min(point.y, bounds.height - size.height))
        return (CGPoint(x: x, y: y), .identity)
    }

    /// Puts `textView` at (0, 0) in a new host over the canvas and sizes the
    /// host around it. The container never tracks the view's width: a box
    /// keeps `boxWidth` however AppKit rounds the frame, and point text is
    /// fitted by `fitUnwrappedTextSession`.
    func installTextSessionHost(
        _ textView: CanvasTextView, origin: CGPoint, placement: TextSessionPlacement,
        boxWidth: CGFloat, unwrapped: Bool = false
    ) {
        let host = TextSessionHostView(
            origin: origin, placement: placement, boxWidth: boxWidth, unwrapped: unwrapped)
        textView.setFrameOrigin(.zero)
        textView.textContainer?.widthTracksTextView = false
        host.addSubview(textView)
        addSubview(host)
        textSessionHost = host
        syncTextSessionHost()
    }

    /// Re-fits the host to its text view after the view's size changed.
    func syncTextSessionHost() {
        guard let host = textSessionHost, let textView = host.subviews.first else { return }
        let size = textView.frame.size
        let scale = host.placement.scale
        host.frame = NSRect(
            origin: host.sessionOrigin,
            size: NSSize(width: size.width * scale, height: size.height * scale))
        host.bounds = NSRect(origin: .zero, size: size)
        // AppKit reads 30° back as 29.999999999999996; don't re-assign it.
        if abs(host.frameRotation - host.placement.rotationDegrees) > 1e-9 {
            host.frameRotation = host.placement.rotationDegrees
        }
        needsDisplay = true
    }

    /// An unwrapped session's box is exactly as wide as its widest line: the
    /// string is measured at the point-text width (`TextLayer.unboundedWidth`,
    /// what the commit lays point text out at), then the container and the
    /// view are fitted to it, so alignment still acts within the block.
    func fitUnwrappedTextSession(_ textView: NSTextView) {
        guard textSessionHost?.unwrapped == true,
              let manager = textView.layoutManager, let container = textView.textContainer
        else { return }
        container.size = NSSize(width: TextLayer.unboundedWidth, height: container.size.height)
        manager.ensureLayout(for: container)
        // The widest line fragment's USED width: the container's used rect
        // can report the whole unbounded width inside a text view.
        var widest: CGFloat = 0
        var glyph = 0
        while glyph < manager.numberOfGlyphs {
            var line = NSRange(location: 0, length: 0)
            let used = manager.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: &line)
            if used.width.isFinite { widest = max(widest, used.width) }
            glyph = max(NSMaxRange(line), glyph + 1)
        }
        let width = max(widest.rounded(.up) + 1, 1)
        container.size = NSSize(width: width, height: container.size.height)
        textView.minSize.width = width
        textView.maxSize.width = width
        if textView.frame.width != width {
            textView.setFrameSize(NSSize(width: width, height: textView.frame.height))
        }
    }

    /// The session's anchor in canvas space; nil without a session.
    var textSessionOrigin: CGPoint? { textSessionHost?.sessionOrigin }

    /// Whether the session's editor draws its glyphs clear: the layout manager's
    /// `glyphsHidden` (ArtworkTextEditing.swift). False without a session.
    var textSessionGlyphsHidden: Bool {
        get {
            (activeTextView?.layoutManager as? ArtworkEditingLayoutManager)?.glyphsHidden == true
        }
        set {
            guard let textView = activeTextView,
                  let manager = textView.layoutManager as? ArtworkEditingLayoutManager,
                  manager.glyphsHidden != newValue else { return }
            manager.glyphsHidden = newValue
            textView.needsDisplay = true
        }
    }

    /// The session's description as the commit hands it off: string, typography, colour and the
    /// box it wraps in (`textSessionBox`); nil without a session.
    func textSessionPayload() -> TextLayerPayload? {
        guard let textView = activeTextView, let box = textSessionBox else { return nil }
        return ArtworkTextEditing.payload(
            view: textView, style: textStyle, ink: textView.textColor ?? paintColor, box: box)
    }

    /// The box the session commits: point text for an unwrapped session (a
    /// click's, or a reopened point-text layer's), else paragraph text
    /// wrapping at the host's `boxWidth`, never the text view's frame; nil
    /// without a session.
    var textSessionBox: TextBox? {
        guard let host = textSessionHost else { return nil }
        return host.unwrapped ? .point : .width(Double(host.boxWidth))
    }

    /// Puts the open session's caret at the character nearest `point`, a
    /// canvas point on the layer whose anchor is `layerAnchor`. The editor
    /// sits at the session origin, which the upright clamp may have moved
    /// off the anchor, so the point moves with it before the text view
    /// (which honours the host's turn and scale) maps it to a character.
    func placeTextSessionCaret(at point: CGPoint, layerAnchor: CGPoint) {
        guard let textView = activeTextView, let origin = textSessionOrigin else { return }
        let shifted = CGPoint(x: point.x + origin.x - layerAnchor.x,
                              y: point.y + origin.y - layerAnchor.y)
        let index = textView.characterIndexForInsertion(at: textView.convert(shifted, from: self))
        textView.setSelectedRange(NSRange(location: index, length: 0))
    }

    /// The Text tool's box drag, in the session border's style, while the
    /// press would make a box (`TextBoxSession.previewRect`, one em of the
    /// current Size the narrowest).
    func drawTextBoxDrag() {
        guard let rect = textBoxSession.previewRect(
            magnification: magnification, minimumWidth: CGFloat(textStyle.size)) else { return }
        drawTextSessionBorder([
            CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY),
            CGPoint(x: rect.maxX, y: rect.maxY), CGPoint(x: rect.minX, y: rect.maxY),
        ])
    }

    /// True, after making the session's text view first responder again,
    /// when `tool == .text`, `event.clickCount >= 2` and the open session's
    /// string is empty: a double-click's second press that missed the 1 px
    /// point-text view keeps the session its first press opened. The canvas
    /// took first responder on the press; no `textDidEndEditing` exists, so
    /// that brief resign commits nothing.
    func keepTextSessionForRepeatClick(_ event: NSEvent) -> Bool {
        guard tool == .text, event.clickCount >= 2, let textView = activeTextView,
              textView.string.isEmpty
        else { return false }
        window?.makeFirstResponder(textView)
        return true
    }

    /// The active layer's extent, for `draw` to outline; nil when no guide shows.
    ///
    /// Paint can only land inside the active layer's extent; when that is
    /// smaller than the canvas, show the boundary so strokes and text
    /// outside it don't silently vanish. Gated on the TARGET, not on what
    /// is being displayed: a layer, its mask and its colour planes are all
    /// clipped to that extent, while a Quick Mask stroke and a channel
    /// stroke land on a canvas-sized buffer the layer says nothing about,
    /// so the boundary would mislead there. Nothing else can reach a
    /// channel: clone and dodge strokes are refused by `onStrokeBegin` and
    /// a text session by `refuseChannelTargetEdit`, so there is no edit
    /// left for the guide to place. An open text session hides it: the
    /// session draws its own outline, and two offset boxes say nothing more.
    var activeLayerBoundsGuide: CGRect? {
        guard tool.usesBrushTip || [.text, .patch, .contentAwareMove, .redEye].contains(tool),
              !isTransforming, !hasActiveTextSession,
              !quickMaskActive, !paintTarget.isChannel,
              let layerRect = activeLayerRect,
              layerRect != CGRect(origin: .zero, size: bounds.size)
        else { return nil }
        return layerRect
    }

    /// The session border's corners (TL, TR, BR, BL) in canvas space: the
    /// text view's bounds outset by 2 canvas pixels, through the host.
    func textSessionBorderQuad() -> [CGPoint]? {
        guard let host = textSessionHost, let textView = host.subviews.first else { return nil }
        let outset = 2 / host.placement.scale
        let rect = textView.bounds.insetBy(dx: -outset, dy: -outset)
        return [
            CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY),
            CGPoint(x: rect.maxX, y: rect.maxY), CGPoint(x: rect.minX, y: rect.maxY),
        ].map { convert($0, from: textView) }
    }

    /// Dashed hairline border (selection style) around the active text
    /// session, through the quad's corners in `NSBezierPath(rect:)`'s order.
    func drawTextSessionBorder(_ quad: [CGPoint]) {
        guard quad.count == 4 else { return }
        let scale = magnification
        let lineWidth = 1 / scale
        let dashPattern: [CGFloat] = [4 / scale, 4 / scale]
        func outline() -> NSBezierPath {
            let path = NSBezierPath()
            path.move(to: quad[0])
            for corner in quad.dropFirst() {
                path.line(to: corner)
            }
            path.close()
            path.lineWidth = lineWidth
            return path
        }

        let blackPath = outline()
        blackPath.setLineDash(dashPattern, count: dashPattern.count, phase: 0)
        NSColor.black.setStroke()
        blackPath.stroke()

        let whitePath = outline()
        whitePath.setLineDash(dashPattern, count: dashPattern.count, phase: 4 / scale)
        NSColor.white.setStroke()
        whitePath.stroke()
    }
}
