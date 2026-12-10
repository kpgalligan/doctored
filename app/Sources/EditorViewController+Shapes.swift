import AppKit

// A refused Shape re-edit keeps its session open like the Type tool's (`commitShapeEditSession`
// answers false, and a tool switch, Quick Mask, Free Transform or a panel re-edit stops on it).

// The shape tools (U): drag out a rectangle, ellipse or line and it lands
// as a new parametric layer — pixels rendered by ShapeLayer through the
// layer's transform, description in the layer's meta, position in the
// layer's offset (the anchor rule in DescribedLayer.swift, so Move keeps
// the description honest). A shape layer's description reopens as an
// editable box (ShapeEditSession below) from a double-click on its Layers
// row or its thumbnail, a Shape tool's double-click on its box, Layer ▸ Edit
// Shape and the row menu's Edit Shape (EditorViewController+ShapeReopen.swift),
// each where `LayerSourceEditor` says it reopens. Mirrored for the agent by
// `add_shape_layer` and `edit_shape_layer`.
//
// RE-EDITING UNDER A MAP. A transformed shape reopens with its handles on
// the placed quad, and every re-box happens in the shape's OWN space: the
// pointer is inverse-mapped through the layer's 2×2 map, the local box
// resizes exactly as an axis-aligned one would, and the anchor is
// renormalized so the un-dragged corner stays pinned on the canvas — a
// rotated rectangle therefore grows along its own axes. The box and its
// handles are drawn, and pressed, just outside everything the shape paints
// (`ShapeToolPreview.chromeQuad`); a handle drag carries its press's offset
// from the box's own handle, so the edge never jumps to the pointer.
//
// IN ITS PLACE IN THE STACK. A shape in flight is previewed as the document
// its commit would publish (ArtworkStackPreview.swift): a new shape's drag
// above the active layer, a reopened layer in its own slot, each with the
// slot's opacity, blend mode, mask and style under the layers above it,
// built from the same payload the commit builds (`newShapePayload`,
// `editedShapePayload`). Until a render lands for the current geometry —
// and while it is dragged on past one — a new shape draws the plain overlay
// (the style's colours) over the document and a re-edit over the composite
// without its layer;
// once one lands only the chrome is drawn over it. Render and fallback are
// drawn in the view the canvas draws (`canvasDisplayView`): proofed under
// Proof Colors, at a float window's exposure or extended range; a change of
// view asks again in the new one (`shapeStackFollowView`). While a channel
// replaces the composite a new shape keeps the overlay over that picture with
// no render, and a re-edit shows the composite without its layer under it.
extension EditorViewController {
    /// The canvas's drag committed: build the payload from the options
    /// bar's style and add the layer above the active one — the same
    /// addingDescribedLayer op a text commit uses.
    func commitShapeLayer(box: CGRect, flipped: Bool) {
        guard let built = newShapePayload(box: box, flipped: flipped, tool: currentTool) else { return }
        commitNewShapeLayer(built.payload, anchor: built.anchor)
    }

    /// The payload and anchor a new shape's drag commits: the options bar's style (the store's,
    /// as the commit reads it) in the document's authoring ink. The box's top-left lands on whole
    /// pixels (a new shape is never transformed) — the placement rule every interactive commit
    /// follows.
    func newShapePayload(box: CGRect, flipped: Bool, tool: EditorTool)
        -> (payload: ShapeLayerPayload, anchor: CGPoint)? {
        guard let doc = document?.doc else { return nil }
        let kind = tool == .shapeEllipse ? "ellipse" : tool == .shapeLine ? "line" : "rect"
        let options = ToolOptionsStore.shared.shape
        let payload = ShapeLayerPayload(
            kind: kind,
            w: Double(box.width), h: Double(box.height),
            flipped: flipped,
            fill: options.fillColor(float: doc.isFloat),
            stroke: options.strokeColor(float: doc.isFloat),
            strokeWidth: options.strokeWidth,
            radius: options.radius,
            ink: doc.authoringInk,
            strokeJoin: options.strokeJoin, strokeDash: options.strokeDash,
            strokeAlign: options.strokeAlign)
        return (payload, DescribedLayer.placementAnchor(box.origin, transform: .identity))
    }

    /// Adds `payload` as a new shape layer above the active one with its box's top-left at
    /// `anchor`, as one undo step that records `add_shape_layer`, and selects it: the shape tools'
    /// commit and Paths panel ▸ Convert to Shape Layer's (EditorViewController+PathCommands.swift).
    func commitNewShapeLayer(_ payload: ShapeLayerPayload, anchor: CGPoint) {
        guard let document = document, let doc = document.doc else { return }
        let name = ShapeLayer.layerName(for: payload)
        // A CMYK document records and renders the shape in ink (#1): the picked fill and
        // stroke inks and the swatches' stored ones are kept exactly.
        guard let committed = inkedShape(payload, in: doc, replacing: nil) else { return }

        let below = document.activeLayerIndex
        let before = document.doc
        // Where the new entry lands is the CORE's answer, the SAME at both
        // depths since 12E-2b: above a GROUP it goes above the whole subtree,
        // so `below + 1` would select the wrong row (§4.5's one definition).
        let landing = before.map { LayerInsertPosition.above.landingIndex(in: $0, anchor: below) }
            ?? below + 1
        document.applyEdit(
            "Add \(name) Layer", record: .addShapeLayer(committed, at: anchor)
        ) {
            try $0.addingArtworkLayer(above: below, .shape(committed), anchor: anchor, name: name)
        }
        guard document.doc !== before else { return }
        setActiveLayer(min(landing, document.doc.layerCount - 1))
    }

    // MARK: - The stacked preview

    /// The canvas's shape drag changed (`onShapePreviewChange`): a new shape's tick asks the stack
    /// for its render and shows it once landed; nil (released, cancelled, a tool change) ends it.
    /// A tick the canvas marked `stacked` is this method's own and is left alone.
    func shapePreviewChanged(_ preview: ShapeToolPreview?) {
        guard shapeEditSession == nil else { return }
        guard let preview else {
            guard let stack = shapeStack else { return }
            stack.end()
            shapeStack = nil
            canvas.previewImage = nil
            return
        }
        guard !preview.stacked, let document, let doc = document.doc else { return }
        // A channel in place of the composite: the overlay over that picture, with no render.
        if canvas.stackedRenderStandsDown {
            if let stack = shapeStack {
                stack.end()
                shapeStack = nil
                canvas.previewImage = nil
            }
            return
        }
        if shapeStack == nil || shapeStack?.source !== doc {
            shapeStack?.end()
            let stack = ArtworkStackPreview(source: doc,
                                            slot: .insert(above: document.activeLayerIndex))
            stack.onLanded = { [weak self] in self?.shapeStackLanded() }
            shapeStack = stack
        }
        guard let stack = shapeStack,
              let built = newShapePayload(box: preview.box, flipped: preview.flipped,
                                          tool: preview.kind) else { return }
        let key = ArtworkStackPreview.Key(description: .shape(built.payload), anchor: built.anchor,
                                          view: canvasDisplayView)
        let shown = stack.display(key) {
            .shape(try self.shapeInked(built.payload, in: stack.source, replacing: nil))
        }
        if canvas.previewImage !== shown.image { canvas.previewImage = shown.image }
        if shown.stacked { canvas.shapePreview?.stacked = true }
    }

    /// The document changed under a new shape's drag: its stack renders a stale revision, so it
    /// ends; a picture it had landed gives way to the overlay, which asks again on this revision.
    /// A re-edit's stack ends with its session (`imageDidChange`).
    func shapeStackDocumentDidChange() {
        guard shapeEditSession == nil, let stack = shapeStack, stack.source !== document?.doc else {
            return
        }
        stack.end()
        shapeStack = nil
        if canvas.shapePreview?.stacked == true { canvas.shapePreview?.stacked = false }
    }

    /// The canvas's view changed under a shape in flight (`artworkStacksFollowView`): a re-edit
    /// shows its session again; a drag's landed picture gives way to the overlay, which asks again
    /// in the new view, and a drag with none asks at once.
    func shapeStackFollowView() {
        if shapeEditSession != nil {
            pushShapeEditOverlay()
        } else if canvas.shapePreview?.stacked == true {
            canvas.shapePreview?.stacked = false
        } else {
            shapePreviewChanged(canvas.shapePreview)
        }
    }

    /// A render landed: whoever asked shows it.
    private func shapeStackLanded() {
        if shapeEditSession != nil {
            pushShapeEditOverlay()
        } else {
            shapePreviewChanged(canvas.shapePreview)
        }
    }

    /// The options bar's shape style, resolved for the canvas preview. An
    /// open edit session keeps its layer's EXACT colour for as long as the
    /// store still holds that colour's hex and stops (the store is by
    /// appearance, so the round trip through it would quantize the colour).
    func syncCanvasShapeStyle() {
        let options = ToolOptionsStore.shared.shape
        let float = document?.doc?.isFloat == true
        let original = shapeEditSession.flatMap { document?.doc?.displayedShapePayload($0.layer) }
        let kept: (NSColor?, String, Double) -> NSColor? = { exact, hex, intensity in
            ShapeToolOptions.stored(exact) == (hex, intensity) ? exact : nil
        }
        let fill = original.flatMap { kept($0.fillColor, options.fill, options.fillIntensity) }
            ?? options.fillColor(float: float)
        let stroke = original.flatMap {
            kept($0.strokeColor, options.stroke, options.strokeIntensity)
        } ?? options.strokeColor(float: float)
        canvas.shapeStyle = ShapeToolStyle(
            fill: fill,
            stroke: stroke,
            strokeWidth: CGFloat(min(max(options.strokeWidth, 0), 200)),
            radius: CGFloat(min(max(options.radius, 0), 500)),
            join: options.strokeJoin, dash: options.strokeDash, align: options.strokeAlign)
    }

    /// A shape option changed in the bar: the canvas preview follows, and
    /// an open edit session goes dirty and redraws with the new style —
    /// under the same placement, which is what the commit will render.
    func shapeStyleEdited() {
        syncCanvasShapeStyle()
        if shapeEditSession != nil {
            shapeEditSession?.dirty = true
            pushShapeEditOverlay()
        }
    }

    // MARK: - Re-editing

    /// Reopening a SHAPE layer — its Layers row's or thumbnail's double-click,
    /// a Shape tool's double-click on its box, Layer ▸ Edit Shape or the row
    /// menu's Edit Shape (EditorViewController+ShapeReopen.swift): switch to the
    /// matching shape tool and reopen the layer's description as an
    /// editable box — editTextLayer's shape-layer sibling. The options bar
    /// takes over the layer's own fill, stroke, weight and radius; handle
    /// and interior drags adjust the box in the shape's own space; Return,
    /// a double-click, a click away, a tool switch or Quick Mask commits;
    /// Escape cancels.
    func editShapeLayer(_ idx: Int) {
        guard let document = document, document.doc?.shapePayload(idx) != nil else {
            NSSound.beep()
            return
        }
        // A gesture landing with a session already open only commits it —
        // the text rule: `idx` could be stale after any commit. An open
        // TEXT session's commit may even insert a layer and renumber
        // everything above it, so it too only commits.
        if shapeEditSession != nil {
            commitShapeEditSession()
            return
        }
        if canvas.hasActiveTextSession {
            canvas.commitTextSession()
            return
        }
        guard let kind = document.doc?.shapePayload(idx)?.kind else { return }
        selectTool(Self.shapeTool(for: kind))
        // Re-read AFTER selectTool: it commits a pending Free Transform,
        // which replaces the document — and can even rasterize this very
        // layer, dropping the payload (then there is nothing to reopen).
        // A CMYK layer opens on its sRGB appearance (#1, `displayedShapePayload`).
        guard let doc = document.doc, let payload = doc.displayedShapePayload(idx),
              let anchor = doc.describedAnchor(idx)
        else {
            NSSound.beep()
            return
        }
        // Editing a layer makes it the active one (the commit replaces its
        // content, and the panel should show what is being edited).
        if document.activeLayerIndex != idx {
            setActiveLayer(idx)
        }
        // The bar reflects what is being edited; edits there re-render on
        // commit (applyTextOptions' role for a reopened text layer).
        // The store is app-wide and by appearance: a 32-bit
        // layer's linear hex is never copied into it. It takes the colour's
        // sRGB base and its stops, so an above-white fill stays one.
        ToolOptionsStore.shared.shape.setFill(payload.fillColor)
        ToolOptionsStore.shared.shape.setStroke(payload.strokeColor)
        ToolOptionsStore.shared.shape.strokeWidth = payload.strokeWidth
        ToolOptionsStore.shared.shape.radius = payload.radius
        ToolOptionsStore.shared.shape.strokeJoinIndex = payload.strokeJoin.index
        ToolOptionsStore.shared.shape.strokeDashIndex = payload.strokeDash.index
        ToolOptionsStore.shared.shape.strokeAlignIndex = payload.strokeAlign.index
        syncCanvasShapeStyle()
        canvas.shapeStyle.fill = payload.fillColor
        canvas.shapeStyle.stroke = payload.strokeColor
        optionsBar.refreshValues()
        shapeEditSession = Self.reopenedShapeSession(idx, payload: payload, anchor: anchor)
        // The session previews the layer re-rendered in its own slot
        // (ArtworkStackPreview.swift). Until a render lands for a changed box
        // or style, the composite without the layer is shown under the
        // overlay, or the old shape would ghost behind every adjustment. An
        // already-hidden layer has nothing to hide (nil is correct).
        shapeStack?.end()
        let stack = ArtworkStackPreview(source: doc, slot: .replace(idx))
        stack.onLanded = { [weak self] in self?.shapeStackLanded() }
        shapeStack = stack
        pushShapeEditOverlay()
    }

    /// The session a reopen of layer `idx` opens with (`editShapeLayer`, and the box a Shape
    /// tool's double-click tests in `shapeToolDoubleClicked`). The layer's anchor IS the shape
    /// box's top-left — the commit's placement rule, inverted (DescribedLayer.swift) — and the
    /// session keeps it EXACT: a transformed shape's anchor is fractional, and rounding it here
    /// would shift the reopened quad off the layer's pixels and register a phantom edit on commit.
    static func reopenedShapeSession(
        _ idx: Int, payload: ShapeLayerPayload, anchor: CGPoint
    ) -> ShapeEditSession {
        let size = CGSize(width: CGFloat(payload.w), height: CGFloat(payload.h))
        return ShapeEditSession(
            layer: idx, kind: payload.kind,
            anchor: anchor, openedAnchor: anchor,
            size: size,
            transform: payload.transform,
            flipped: payload.flipped,
            outline: payload.path, openedSize: size,
            outlineAxes: payload.path?.scalingAxes(in: size) ?? (true, true))
    }

    /// The shape tool a payload kind reopens with.
    static func shapeTool(for kind: String) -> EditorTool {
        switch kind {
        case "ellipse": return .shapeEllipse
        case "line": return .shapeLine
        default: return .shapeRect
        }
    }

    /// The session's overlay and the picture under it. Untouched, or put back exactly as it was,
    /// the document's own picture already holds the layer in its place, in whatever view the
    /// canvas draws; with a channel in place of the composite, the composite without the layer
    /// under the overlay; otherwise the stack's render of the edited payload once it lands, the
    /// composite without the layer until then, each in the canvas's view.
    private func pushShapeEditOverlay() {
        guard let session = shapeEditSession else {
            canvas.shapeEditOverlay = nil
            return
        }
        var overlay = shapeEditPreview(session)
        let edited = editedShapePayload(session)
        let view = canvasDisplayView
        let shown: ArtworkStackPreview.Display
        if let stack = shapeStack, let doc = document?.doc {
            if !session.dirty || edited.map({
                shapeEditUnchanged($0.payload, anchor: $0.anchor, layer: session.layer, in: doc)
            }) == true {
                shown = ArtworkStackPreview.Display(stacked: true, image: nil)
            } else if canvas.channelDisplay?.replacesComposite == true {
                shown = ArtworkStackPreview.Display(stacked: false, image: stack.fallback(in: view))
            } else if let edited {
                let key = ArtworkStackPreview.Key(description: .shape(edited.payload),
                                                  anchor: edited.anchor, view: view)
                shown = stack.display(key) {
                    .shape(try self.shapeInked(edited.payload, in: stack.source,
                                               replacing: session.layer))
                }
            } else {
                shown = ArtworkStackPreview.Display(stacked: false, image: stack.fallback(in: view))
            }
        } else {
            shown = ArtworkStackPreview.Display(stacked: false, image: canvas.previewImage)
        }
        if canvas.previewImage !== shown.image { canvas.previewImage = shown.image }
        overlay.stacked = shown.stacked
        canvas.shapeEditOverlay = overlay
    }

    /// The session as the canvas draws it: the local box under the placement, in `style` (the
    /// canvas's shape style unless given; `shapeToolDoubleClicked` passes the layer's own, the
    /// style the reopen will set).
    func shapeEditPreview(
        _ session: ShapeEditSession, style: ShapeToolStyle? = nil
    ) -> ShapeToolPreview {
        ShapeToolPreview(
            kind: Self.shapeTool(for: session.kind), box: session.localBox,
            placement: session.placement, flipped: session.flipped,
            style: style ?? canvas.shapeStyle, outline: session.scaledOutline)
    }

    // MARK: - Re-edit gesture

    func shapeEditMouseDown(_ point: CGPoint) {
        guard var session = shapeEditSession else { return }
        let slop = ImageCanvasView.transformHandleSize / canvas.magnification
        // Pressed where they are drawn: just outside the shape's paint.
        let quad = shapeEditPreview(session).chromeQuad(magnification: canvas.magnification)
        if let handle = Self.shapeHandleIndex(at: point, quad: quad, slop: slop) {
            session.drag = .handle(handle, start: (session.anchor, session.size))
            session.pressPoint = point
            let own = ImageCanvasView.transformHandlePoints(session.quad)[handle]
            session.grabOffset = CGVector(dx: own.x - point.x, dy: own.y - point.y)
            shapeEditSession = session
        } else if Self.quadGrabs(point, quad: quad, slop: slop) {
            session.drag = .move(grab: point, start: session.anchor)
            session.pressPoint = point
            session.grabOffset = .zero
            shapeEditSession = session
        } else {
            // Clicking away commits, and only commits — the text session's
            // click-through rule (no new shape starts from this click).
            commitShapeEditSession()
        }
    }

    /// Which of the placed quad's eight handles a press at `point` grabs,
    /// within `slop` canvas px on each axis (the Free Transform box's
    /// square test) — nil for none. Index order is `CropSession.handles`'.
    static func shapeHandleIndex(at point: CGPoint, quad: [CGPoint], slop: CGFloat) -> Int? {
        for (index, handle) in ImageCanvasView.transformHandlePoints(quad).enumerated()
        where abs(point.x - handle.x) <= slop && abs(point.y - handle.y) <= slop {
            return index
        }
        return nil
    }

    /// Whether a press at `point` grabs the quad's interior: inside the
    /// polygon, or within `slop` canvas px of one of its edges. The edge
    /// margin is what keeps a hairline box grabbable — an axis-aligned
    /// line's box legitimately has a zero dimension, so its quad has no
    /// interior at all — and it is measured on the CANVAS rather than as an
    /// inset of the local box mapped through the placement, so the margin
    /// is the same handful of screen pixels whatever the map (a local inset
    /// would stretch to dozens of pixels along a scaled-up axis and vanish
    /// along a scaled-down one).
    static func quadGrabs(_ point: CGPoint, quad: [CGPoint], slop: CGFloat) -> Bool {
        guard quad.count == 4 else { return false }
        let polygon = NSBezierPath()
        polygon.move(to: quad[0])
        for corner in quad.dropFirst() {
            polygon.line(to: corner)
        }
        polygon.close()
        if polygon.contains(point) { return true }
        for index in 0..<4
        where distance(from: point, toSegment: quad[index], quad[(index + 1) % 4]) <= slop {
            return true
        }
        return false
    }

    /// Euclidean distance from `p` to the segment `a`–`b` (to `a` when the
    /// segment is a point).
    private static func distance(from p: CGPoint, toSegment a: CGPoint, _ b: CGPoint) -> CGFloat {
        let dx = b.x - a.x
        let dy = b.y - a.y
        let lengthSquared = dx * dx + dy * dy
        var t: CGFloat = 0
        if lengthSquared > 0 {
            t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / lengthSquared
            t = min(max(t, 0), 1)
        }
        return hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
    }

    /// `modifiers` carries ⌃, which suspends snapping for this tick — read
    /// per tick, never latched, so it can be pressed and released mid-drag.
    ///
    /// The snap goes on the canvas point, before the inverse map — guides are
    /// canvas objects and the local box is derived from the canvas point —
    /// and a HANDLE is restricted exactly like a transform handle, to an
    /// identity placement (`DragSnapping.snapShapeEditPoint`, which carries
    /// the argument).
    func shapeEditMouseDragged(_ rawPoint: CGPoint, _ modifiers: NSEvent.ModifierFlags) {
        guard var session = shapeEditSession, let drag = session.drag else { return }
        // Sub-2-screen-point movement is a click, not a drag — the same
        // misclick threshold the other canvas gestures apply. Without it,
        // trackpad jitter inside a double-click would dirty the session
        // and commit a phantom edit. Measured on the RAW point: a snap can
        // move a coordinate by a whole pull radius, and a click that landed
        // beside a guide would otherwise cross the threshold on its own and
        // dirty the session nobody dragged.
        if !session.dirty, let press = session.pressPoint,
           hypot(rawPoint.x - press.x, rawPoint.y - press.y) * canvas.magnification < 2 {
            return
        }
        // A handle was pressed where it is drawn, outside the box: the box's
        // own handle follows the pointer by the press's offset from it, and
        // that is the point that snaps.
        var grabbed = rawPoint
        if case .handle = drag {
            grabbed = CGPoint(x: rawPoint.x + session.grabOffset.dx, y: rawPoint.y + session.grabOffset.dy)
        }
        let point = snapShapeEditPoint(grabbed, drag: drag, modifiers)
        switch drag {
        case let .handle(index, start):
            // The pointer goes into the shape's own space (relative to the
            // anchor, through the inverse map), where the box is still
            // axis-aligned and CropSession.resizing applies unchanged. No
            // canvas clamp, unlike the crop box: a shape may extend past
            // the canvas edge (only its on-canvas pixels composite). The
            // map is invertible by decode's contract; a session could only
            // lose that to a document change, which ends it first.
            guard let inverse = session.transform.inverted() else { return }
            let local = inverse.apply(
                CGPoint(x: point.x - start.anchor.x, y: point.y - start.anchor.y))
            var box = CropSession.resizing(
                CGRect(origin: .zero, size: start.size), handle: index, to: local, ratio: nil)
            // An edge handle drags one axis, yet resizing floors the other
            // to 1 px: a box under that on the axis the handle leaves alone
            // (an axis-aligned line's 0, a path shape's sliver) keeps its
            // size there, in local space where the axis is still an axis.
            // An axis a path shape's outline does not span (a straight
            // path, whose box there is 0 or the fraction past its
            // whole-pixel origin) has nothing to scale, so it keeps its
            // size under every handle (`ShapeOutline.scalingAxes`).
            if index == 4 || index == 6 || !session.outlineAxes.x {
                box.origin.x = 0
                box.size.width = start.size.width
            }
            if index == 5 || index == 7 || !session.outlineAxes.y {
                box.origin.y = 0
                box.size.height = start.size.height
            }
            // Renormalize: the local box's origin moved when a top/left
            // handle was dragged (or a drag crossed the opposite edge), so
            // the anchor shifts by the MAPPED origin and the local box goes
            // back to (0, 0) — the un-dragged corner stays exactly where it
            // was on the canvas.
            let shift = session.transform.apply(box.origin)
            session.anchor = CGPoint(x: start.anchor.x + shift.x, y: start.anchor.y + shift.y)
            session.size = box.size
        case let .move(grab, start):
            // A move is a canvas-space translation of the anchor: the map
            // and the local box are untouched (Move-tool semantics).
            session.anchor = CGPoint(x: start.x + point.x - grab.x, y: start.y + point.y - grab.y)
        }
        session.dirty = true
        shapeEditSession = session
        pushShapeEditOverlay()
    }

    // MARK: - Re-edit commit

    /// Return, a double-click, a click away, a tool switch or Quick Mask:
    /// re-render the layer from the session's box, through the layer's
    /// own map, with the options bar's style — pixels, offset, description
    /// and the re-cropped mask in ONE undo step. An untouched session just
    /// closes; a style that renders nothing (fill and stroke both gone)
    /// refuses rather than commit an empty raster.
    ///
    /// Answers true when no session remains (none, untouched, unchanged or
    /// published). A refused commit (a lock alert, the core's sentence
    /// presented by `applyEdit`, or a beep) answers false and leaves the
    /// session, its overlay, the picture under it, the stack's landed render
    /// and the canvas's shape style exactly as they were — the text
    /// session's rule.
    @discardableResult
    func commitShapeEditSession() -> Bool {
        guard let session = shapeEditSession, let document = document,
              let doc = document.doc, let edited = editedShapePayload(session)
        else {
            endShapeEditSession()
            return true
        }
        guard session.dirty else {
            endShapeEditSession()
            return true
        }
        let idx = session.layer
        let (payload, anchor) = edited
        // Reopened and put back exactly as it was (dragged away and back,
        // a style nudged and reverted): no edit, no undo step — the text
        // commit's rule, on values rather than the intent flag.
        if shapeEditUnchanged(payload, anchor: anchor, layer: idx, in: doc) {
            endShapeEditSession()
            return true
        }
        // A stroke restyled onto a path shape whose outline holds subpath operations.
        if let refusal = payload.heldOpsRefusal {
            presentHeldOpsRefusal(refusal)
            return false
        }
        // A re-render REWRITES the layer's pixels, so it answers to the same
        // locks every other pixel path does; without it the core refused and
        // `applyEdit` beeped with nothing said.
        guard !refuseLockedEdit(layer: idx, kind: DR_EDIT_PIXELS) else { return false }
        guard let committed = inkedShape(payload, in: doc, replacing: idx) else { return false }
        let beforeEdit = document.doc
        // Whether the edit THREW (its sentence already presented by
        // `applyEdit`), so the lock alert below never follows it. A
        // publication the core refused on a transparency-locked layer is the
        // lock's: it answers nothing, so the lock alert is the one shown.
        var threw = false
        // The preview's render in flight must leave before the commit admits.
        shapeStack?.releaseForCommit()
        document.applyEdit(
            "Edit Shape Layer",
            record: .editShapeLayer(
                committed, at: anchor, layer: doc.layerRef(idx))
        ) { current in
            do {
                return try current.rerenderingArtworkLayer(idx, .shape(committed), anchor: anchor)
            } catch is ArtworkPublicationRefusal where current.transparencyLockOwner(idx) != nil {
                return nil
            } catch {
                threw = true
                throw error
            }
        }
        // A TRANSPARENCY lock refuses a re-layout that resizes the raster, and
        // only then — named here, after the fact, instead of a bare beep.
        if document.doc === beforeEdit {
            if !threw { refuseLockedRerender(layer: idx) }
            // The release dropped a render that had not landed: ask again.
            pushShapeEditOverlay()
            return false
        }
        endShapeEditSession()
        return true
    }

    /// Escape: the layer never changed; the box just goes away.
    func cancelShapeEditSession() {
        endShapeEditSession()
    }

    /// Clears the session, its overlay, its stack and the picture under it.
    func endShapeEditSession() {
        shapeEditSession = nil
        shapeStack?.end()
        shapeStack = nil
        canvas.shapeEditOverlay = nil
        canvas.previewImage = nil
    }

    /// The payload and anchor a re-edit commits. The session cannot change the map — only a Free
    /// Transform does — so the layer's own transform re-attaches to the edited box. The style is
    /// the one the OVERLAY drew with — this window's canvas style, not the app-global store, which
    /// another window's bar may have changed since: what was previewed is what commits. The anchor
    /// is the layer's own EXACT one unless a drag moved it — a restyle from the bar must not nudge
    /// the shape by the half pixel the whole-pixel rule would round a fraction left by a Free
    /// Transform (nor demote it to version 1); a drag's delta lands on whole pixels for an
    /// untransformed shape and exactly under a map (a re-box on a rotated shape keeps its
    /// un-dragged corner pinned exactly).
    func editedShapePayload(_ session: ShapeEditSession)
        -> (payload: ShapeLayerPayload, anchor: CGPoint)? {
        guard let doc = document?.doc else { return nil }
        let style = canvas.shapeStyle
        let payload = ShapeLayerPayload(
            kind: session.kind,
            w: Double(session.size.width), h: Double(session.size.height),
            flipped: session.flipped,
            fill: style.fill,
            stroke: style.stroke,
            strokeWidth: Double(style.strokeWidth),
            radius: Double(style.radius),
            transform: session.transform,
            ink: doc.authoringInk,
            strokeJoin: style.join, strokeDash: style.dash, strokeAlign: style.align,
            path: session.scaledOutline)
        let anchor = DescribedLayer.placementAnchor(
            from: session.openedAnchor, to: session.anchor, transform: session.transform)
        return (payload, anchor)
    }

    /// Whether `payload` at `anchor` is layer `layer` exactly as `doc` holds it. The session's
    /// payload carries fraction [0, 0] by construction; the anchor comparison covers the fraction.
    func shapeEditUnchanged(_ payload: ShapeLayerPayload, anchor: CGPoint, layer: Int,
                            in doc: RasterDocument) -> Bool {
        guard let old = doc.displayedShapePayload(layer) else { return false }
        return old.withOriginFraction(.zero) == payload && doc.describedAnchor(layer) == anchor
    }

    /// `payload` in `doc`'s ink (`shapeInked`); nil, with the error presented, when the colours
    /// cannot be converted.
    private func inkedShape(_ payload: ShapeLayerPayload, in doc: RasterDocument,
                            replacing: Int?) -> ShapeLayerPayload? {
        do {
            return try shapeInked(payload, in: doc, replacing: replacing)
        } catch {
            _ = document?.presentError(error)
            return nil
        }
    }

    /// `payload` in `doc`'s ink (`inkedArtwork`): the swatches' stored inks, the shape options'
    /// picked fill and stroke inks and, re-editing, the layer's own among the matches — what a
    /// commit records and renders, and so what the stacked preview renders.
    private func shapeInked(_ payload: ShapeLayerPayload, in doc: RasterDocument,
                            replacing: Int?) throws -> ShapeLayerPayload {
        let matches = CmykInkMatch.swatches(paint: paintColor, background: backgroundColor)
            + ToolOptionsStore.shared.shape.inkMatches
        guard case let .shape(inked) = try doc.inkedArtwork(.shape(payload), replacing: replacing,
                                                            swatches: matches) else { return payload }
        return inked
    }
}
