import AppKit

// The text tool's layer logic: clicking to open or re-open a text layer,
// dragging a new paragraph box, the layers panel's double-click, and the
// commit that renders a session into a
// re-editable TEXT layer (pixels rendered by TextLayer through the layer's
// description, the description in the layer's meta, the anchor rule in
// DescribedLayer.swift). The canvas owns the on-canvas NSTextView session;
// this file owns the document side. Mirrored for the agent by
// `add_text_layer` (`wrap_width` gives a box, 0 point text) and
// `edit_text_layer` (AgentServer+Text.swift).
extension EditorViewController {
    /// A Text-tool press, as the canvas's TextBoxSession answered it.
    func textPressed(_ press: TextPress) {
        switch press {
        case let .click(point):
            textClicked(point)
        case let .box(origin, width):
            textBoxDragged(origin: origin, width: width)
        }
    }

    /// A text-tool click: re-open the topmost VISIBLE text layer under the
    /// point with the caret where the click landed, or start new POINT text
    /// there — a click has no width to give, so its box grows as it is typed
    /// and Return breaks the lines.
    func textClicked(_ point: CGPoint) {
        // A channel is the one target that survives picking the text tool
        // (EditorViewController+Channels.refuseChannelTargetEdit): text
        // cannot be written into a channel, so the session refuses rather
        // than editing the picture while every indicator names the channel.
        guard !refuseChannelTargetEdit() else { return }
        canvas.textSessionDisplayInk = textSessionDisplayInk()
        guard let doc = document?.doc, let idx = topmostTextLayer(at: point, in: doc) else {
            canvas.beginTextSession(at: point, pointText: true)
            // The new layer previews in its slot above the active one while it is typed
            // (EditorViewController+TextStack.swift).
            if let document, let doc = document.doc {
                beginTextStack(.insert(above: document.activeLayerIndex), in: doc)
            }
            return
        }
        // A click puts the caret where it landed, so nothing is preselected.
        openTextSession(layer: idx, selectAll: false, caretAt: point)
    }

    /// A text-tool drag: new paragraph text whose box's top-left is
    /// `origin`, wrapping at `width` image px. A drag that starts on a text
    /// layer draws a new box too: only a click reopens a layer.
    func textBoxDragged(origin: CGPoint, width: CGFloat) {
        guard !refuseChannelTargetEdit() else { return }
        canvas.textSessionDisplayInk = textSessionDisplayInk()
        canvas.beginTextSession(at: origin, width: width)
        if let document, let doc = document.doc {
            beginTextStack(.insert(above: document.activeLayerIndex), in: doc)
        }
    }

    /// A text session closed, committed or cancelled: drops the stacked
    /// preview the session put up (its stack and its picture) and the
    /// bar's baseline (`textStyleAfterOptionsEdit`), and types the next
    /// session with the bar's style rather than the closed layer's.
    func textSessionEnded() {
        endTextStack()
        canvas.previewImage = nil
        textBarBaseline = nil
        canvas.textStyle = currentTextStyle()
    }

    /// Double-clicking a TEXT layer in the layers panel: switch to the text
    /// tool and reopen the layer's description with the whole string
    /// selected, so typing replaces it and the options bar exposes the font,
    /// size, color, alignment and typography. The layer needn't be under the
    /// cursor or even visible — the panel already said which one.
    func editTextLayer(_ idx: Int) {
        guard let doc = document?.doc, doc.textPayload(idx) != nil else {
            NSSound.beep()
            return
        }
        // A click that ends an open session only ends it — the rule the
        // canvas follows too — because committing may insert a layer and
        // renumber everything above it, `idx` included.
        if canvas.hasActiveTextSession {
            canvas.commitTextSession()
            return
        }
        // An open shape session only commits too — editShapeLayer's rule —
        // so a refused commit never has a text session opened on top of it.
        if shapeEditSession != nil {
            commitShapeEditSession()
            return
        }
        // The session belongs to the text tool; entering it also drops any
        // mask paint target and swaps the options bar over.
        selectTool(.text)
        openTextSession(layer: idx, selectAll: true)
    }

    /// Opens the on-canvas editor on text layer `idx`, restoring its
    /// description into the options bar and the session. Shared by the
    /// text-tool click and the layers panel's double-click.
    ///
    /// A rotated or scaled layer opens IN PLACE: the editor
    /// sits at the layer's anchor (the layout origin's canvas position),
    /// turned and scaled by the layer's map (`TextSessionPlacement` — the
    /// baseline angle and √det, so shear and anisotropic scale are
    /// approximated), and the commit re-renders through the layer's own
    /// transform. A mirrored layer, or one whose editor would sit entirely
    /// off the canvas, opens upright at the canvas's clamp instead. The
    /// editor's width is the layer's stored box; a legacy layer with no
    /// stored width lets the canvas default it (the pre-change rule,
    /// `TextLayer.legacyBoxWidth`). Point text gets exactly its natural
    /// width, refitted as it is typed so it never wraps (the commit lays
    /// point text out unwrapped). `click`, a text-tool click's canvas
    /// point, puts the caret at the character it landed on
    /// (`placeTextSessionCaret`); nil leaves the selection to `selectAll`.
    func openTextSession(layer idx: Int, selectAll: Bool, caretAt click: CGPoint? = nil) {
        // The other door into a session (the layers panel's double-click)
        // takes the same refusal as the canvas click.
        guard !refuseChannelTargetEdit() else { return }
        canvas.textSessionDisplayInk = textSessionDisplayInk()
        // A CMYK layer opens on its sRGB appearance (#1, `displayedTextPayload`).
        guard let doc = document?.doc,
              let payload = doc.displayedTextPayload(idx), let anchor = doc.describedAnchor(idx)
        else {
            NSSound.beep()
            return
        }
        // Editing a layer makes it the active one (the commit replaces its
        // content, and the panel should show what is being edited).
        // setActiveLayer is the one path that moves it: it no-ops when the
        // layer is already active and carries the Channels panel and the
        // canvas's mask display with it when it is not.
        setActiveLayer(idx)
        let placement = TextSessionPlacement(map: payload.transform)
        let width: CGFloat?
        switch payload.box {
        case let .width(w):
            width = CGFloat(w)
        case .point:
            width = (TextLayer.layout(payload)?.rect.width ?? 0).rounded(.up) + 1
        case .unspecified:
            width = nil
        }
        // The options bar reflects what is being edited, and the session
        // draws with those very parameters.
        applyTextOptions(payload)
        canvas.beginTextSession(
            at: anchor, width: width, string: payload.string, editingLayer: idx,
            selectAll: selectAll, placement: placement, pointText: payload.box == .point)
        canvas.restoreArtworkText(payload)
        if let click {
            canvas.placeTextSessionCaret(at: click, layerAnchor: anchor)
        }
        // The layer previews in its own slot of the stack while it is edited, or the old glyphs
        // ghost behind every edit to the string (EditorViewController+TextStack.swift).
        beginTextStack(.replace(idx), in: doc)
    }

    /// The Text session's preview ink (#1 phase 6b): on a Grayscale document each run is shown
    /// as its gray (`grayDisplayColor`, the last colour memoized), so the session previews what
    /// the commit renders; nil elsewhere.
    private func textSessionDisplayInk() -> ((NSColor) -> NSColor)? {
        guard document?.doc?.isGray == true else { return nil }
        var last: (color: NSColor, gray: NSColor)?
        return { [weak document] color in
            if let last, last.color == color { return last.gray }
            let gray = document?.doc?.grayDisplayColor(color) ?? color
            last = (color, gray)
            return gray
        }
    }

    /// The topmost visible layer that carries a text description and whose
    /// extent contains `point` (image pixel coordinates). Plain raster layers
    /// above it do not block the hit. A transformed layer hit-tests on its
    /// source rect's canvas quad, so a click in the corner of its bounding
    /// box that the glyph block does not cover passes through; a layer whose
    /// quad cannot be computed keeps the bounding-box answer.
    func topmostTextLayer(at point: CGPoint, in doc: RasterDocument) -> Int? {
        for idx in stride(from: doc.layerCount - 1, through: 0, by: -1) {
            guard let info = doc.layerInfo(idx), info.visible else { continue }
            let rect = CGRect(
                x: CGFloat(info.offsetX), y: CGFloat(info.offsetY),
                width: CGFloat(info.width), height: CGFloat(info.height))
            guard rect.contains(point), doc.textPayload(idx) != nil else { continue }
            if let description = doc.layerDescription(idx), !description.transform.isIdentity,
               let source = description.sourceRect(), let anchor = doc.describedAnchor(idx),
               !TextSessionPlacement.convexQuad(
                   description.transform.quad(of: source, anchor: anchor), contains: point) {
                continue
            }
            return idx
        }
        return nil
    }

    /// Commits a text session: a NEW text layer above the active one, or the
    /// re-render of the layer the session was editing. Both are one pure
    /// document op (DescribedLayer.swift), so each is one undo step.
    /// `origin` is the session's origin — the layout origin's canvas
    /// position, the anchor. Answers false when the edit was refused and
    /// the canvas must keep the session open with the typed text: the
    /// core's sentence is thrown through `applyEdit`, which presents it.
    @discardableResult
    func commitTextLayer(_ payload: TextLayerPayload, origin: CGPoint, editing: Int?) -> Bool {
        guard let document = document, let doc = document.doc else {
            NSSound.beep()
            return false
        }
        // A CMYK layer compares and commits on its sRGB appearance; the commit converts the
        // colours to ink first (`textInked`: the swatches' stored inks and the layer's own
        // among the matches), and records and renders that (#1).
        if let idx = editing, let info = doc.layerInfo(idx),
           let edited = editedTextPayload(payload, origin: origin, layer: idx, in: doc) {
            let (payload, anchor, old) = (edited.payload, edited.anchor, edited.original)
            let name = TextLayer.layerName(for: payload.string)
            // A placed layer stays one line: the session stays open on a line break.
            if old.onPath != nil, TextOnPath.hasLineBreak(payload.string) {
                document.presentError(DoctoredCoreError(
                    message: "Text on a path is one line: remove the line break, or choose "
                        + "Layer ▸ Remove Text from Path first."))
                return false
            }
            // Opening a text layer and closing it unchanged (⌘Return, or a
            // tool switch) must not register an undo step or dirty the file.
            guard !edited.unchanged else { return true }
            // The name follows the text only while it still IS the text: a
            // name the user typed themselves survives the re-edit.
            let nameFollowsText = info.name == TextLayer.layerName(for: old.string)
            // A re-render REWRITES the layer's pixels, so it answers to the
            // same locks every other pixel path does. Without this the core
            // refused and `applyEdit` beeped with nothing said.
            guard !refuseLockedEdit(layer: idx, kind: DR_EDIT_PIXELS) else { return false }
            let beforeEdit = document.doc
            guard let committed = inkedText(payload, in: doc, replacing: idx) else {
                return false
            }
            // The preview's render in flight leaves before the commit admits, and the stack
            // leaves the session so the commit's own publication does not rebuild it.
            let stack = textStack
            textStack = nil
            stack?.releaseForCommit()
            // Whether the edit THREW (its sentence already presented by
            // `applyEdit`), so the lock alert below never follows it. A
            // publication the core refused on a transparency-locked layer is
            // the lock's: it answers nothing, so the lock alert is the one shown.
            var threw = false
            document.applyEdit(
                "Edit Text Layer",
                record: .editTextLayer(committed, layer: document.doc?.layerRef(idx))
            ) { doc in
                let rendered: RasterDocument?
                do {
                    rendered = try doc.rerenderingArtworkLayer(idx, .text(committed), anchor: anchor)
                } catch is ArtworkPublicationRefusal where doc.transparencyLockOwner(idx) != nil {
                    return nil
                } catch {
                    threw = true
                    throw error
                }
                guard let described = rendered else { return nil }
                guard nameFollowsText else { return described }
                return try described.withLayerName(idx, name) ?? described
            }
            guard document.doc !== beforeEdit else {
                // A TRANSPARENCY lock refuses a re-layout that resizes the
                // raster, and only then — so it is named here, after the
                // fact, instead of leaving `applyEdit`'s bare beep.
                if !threw { refuseLockedRerender(layer: idx) }
                // The session stays open: its stack comes back and asks again for what the
                // release dropped.
                textStack = stack
                pushTextStack()
                return false
            }
            stack?.end()
            // The active layer is unchanged, so the change notification alone
            // refreshes the panel, the status bar and the layer boundary.
            return true
        }

        // The session's numbers in the document's ink, at the whole-pixel anchor.
        let built = newTextPayload(payload, origin: origin, in: doc)
        let (payload, anchor) = (built.payload, built.anchor)
        let name = TextLayer.layerName(for: payload.string)
        let below = document.activeLayerIndex
        let before = document.doc
        // Where the new entry lands is the CORE's answer, the SAME at both
        // depths since 12E-2b: above a GROUP it goes above the whole subtree,
        // so `below + 1` would select the wrong row (§4.5's one definition).
        let landing = before.map { LayerInsertPosition.above.landingIndex(in: $0, anchor: below) }
            ?? below + 1
        guard let committed = inkedText(payload, in: doc, replacing: nil) else {
            return false
        }
        // The preview's render in flight leaves before the commit admits, and the stack leaves
        // the session so the commit's own publication does not rebuild it.
        let stack = textStack
        textStack = nil
        stack?.releaseForCommit()
        document.applyEdit(
            "Add Text Layer", record: .addTextLayer(committed, at: anchor)
        ) {
            try $0.addingArtworkLayer(above: below, .text(committed), anchor: anchor, name: name)
        }
        guard document.doc !== before else {
            // The session stays open: its stack comes back and asks again for what the release
            // dropped.
            textStack = stack
            pushTextStack()
            return false
        }
        stack?.end()
        // The active layer moves to the new text layer; any mask paint target
        // goes with it.
        setActiveLayer(min(landing, document.doc.layerCount - 1))
        return true
    }

    /// What a new session's `payload` at `origin` commits: the payload in `doc`'s ink
    /// (`inInk(doc.artworkInk)`) and its anchor (`DescribedLayer.placementAnchor(origin,
    /// transform: .identity)`). The commit's builder, and the stacked preview's
    /// (EditorViewController+TextStack.swift).
    func newTextPayload(_ payload: TextLayerPayload, origin: CGPoint, in doc: RasterDocument)
        -> (payload: TextLayerPayload, anchor: CGPoint) {
        (payload.inInk(doc.artworkInk), DescribedLayer.placementAnchor(origin, transform: .identity))
    }

    /// What a re-edit of text layer `idx` commits from the session's `payload` at `origin`: the
    /// payload and its anchor, the layer's own displayed payload, and whether the edit leaves the
    /// layer exactly as it is; nil when the layer holds no text description. The commit's
    /// builder, and the stacked preview's (EditorViewController+TextStack.swift).
    func editedTextPayload(
        _ payload: TextLayerPayload, origin: CGPoint, layer idx: Int, in doc: RasterDocument
    ) -> (payload: TextLayerPayload, anchor: CGPoint, original: TextLayerPayload,
          unchanged: Bool)? {
        guard let old = doc.displayedTextPayload(idx) else { return nil }
        // The session's numbers in the document's ink, before
        // the no-op compare below reads them against the layer's.
        var payload = payload.inInk(doc.artworkInk)
        // The editor edits the string, never the map: the layer's own
        // transform re-attaches to the edited description.
        payload.transform = old.transform
        // Nor the path: a placed layer stays on it, edited straight (TP-8), and stays one
        // line (the commit refuses a line break). Nor the warp: a warped layer
        // stays warped, edited straight (WT-7).
        payload = payload.withOnPath(old.onPath).withWarp(old.warp)
        // A point-text layer stays point text — the editor's width was
        // only its viewport (D11). A stored box wider than the editor's
        // cap (`TextLayer.maxBoxWidth` — a file from elsewhere) came
        // back AT the cap: that is the same box, not an edit.
        switch (old.box, payload.box) {
        case (.point, _):
            payload.box = .point
        case let (.width(stored), .width(session))
            where stored > TextLayer.maxBoxWidth && session == TextLayer.maxBoxWidth:
            payload.box = old.box
        default:
            break
        }
        // A re-edit never moves the origin: the editor is not draggable
        // (and opened at the layer's anchor, or at the canvas's upright
        // clamp of it), so the layer keeps its EXACT anchor. Re-placing
        // the editor's origin through the whole-pixel rule would round a
        // fractional anchor — one a transform composition left behind,
        // even under a map that has snapped back to the identity — and
        // register a phantom edit that nudges the glyphs by up to half a
        // pixel. `origin` is that anchor by construction (or its upright
        // clamp); it is only consulted should the layer's anchor have
        // become unrecoverable under the session.
        let anchor = doc.describedAnchor(idx)
            ?? DescribedLayer.placementAnchor(origin, transform: old.transform)
        // A legacy layer's box is materialized only by a REAL edit, never
        // by an unchanged ⌘Return, so the comparison treats its
        // unspecified box as the session's; the session's payload carries
        // fraction [0, 0] by construction, and the anchor — the layer's
        // own — is re-stamped by the re-render unchanged. The ink outset
        // is the render's to measure (TextInkRect.swift), never the session's.
        let comparable = old.box == .unspecified ? old.withBox(payload.box) : old
        let unchanged = comparable.withOriginFraction(.zero).withInkOutset(nil) == payload
        return (payload, anchor, old, unchanged)
    }

    /// `payload` in `doc`'s ink (`inkedArtwork`): the swatches' stored inks and, re-editing, the
    /// layer's own among the matches — what a commit records and renders, and so what the
    /// stacked preview renders. Any other document's payload as it is.
    func textInked(_ payload: TextLayerPayload, in doc: RasterDocument,
                   replacing: Int?) throws -> TextLayerPayload {
        let swatches = CmykInkMatch.swatches(paint: paintColor, background: backgroundColor)
        guard case let .text(inked) = try doc.inkedArtwork(
            .text(payload), replacing: replacing, swatches: swatches) else { return payload }
        return inked
    }

    /// `payload` in `doc`'s ink (`textInked`); nil, with the error presented, when the colours
    /// cannot be converted.
    private func inkedText(_ payload: TextLayerPayload, in doc: RasterDocument,
                           replacing: Int?) -> TextLayerPayload? {
        do {
            return try textInked(payload, in: doc, replacing: replacing)
        } catch {
            _ = document?.presentError(error)
            return nil
        }
    }
}
