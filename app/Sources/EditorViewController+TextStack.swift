import AppKit

// A text layer reopened for editing previews in its own slot of the stack
// (ArtworkStackPreview.swift): the commit's own render of the session's string, with the layer's
// opacity, blend mode, mask and style, under the layers above it, while the editor draws its caret
// and a faint selection on the rendered glyphs but no glyphs of its own
// (`ImageCanvasView.textSessionGlyphsHidden`). Built from the payload the commit builds
// (`editedTextPayload`, `textInked`), so what is previewed is what commits.
//
// Render and fallback are drawn in the view the canvas draws (`canvasDisplayView`): proofed under
// Proof Colors, at a float window's exposure or extended range; a change of view asks again in the
// new one (`artworkStacksFollowView`).
//
// Until a render lands for the current string, the canvas shows the composite without the layer
// and the editor draws its glyphs over it, so a stale string never shows. So it does throughout
// while a channel replaces the composite (`stackedRenderStandsDown`), while the layer does not
// contribute (it, or
// a group holding it, is hidden), while an input method is composing (its clause underlines are the
// editor's to draw), for an empty or all-whitespace string (the commit cancels those), and while
// the editor cannot sit on the glyphs: a layer on a path or warped, a map the upright editor cannot
// show (mirrored, sheared, scaled unevenly), or an editor the upright clamp moved off the anchor.
// A new session keeps the editor over the canvas with no stack.
//
// A live document change (the Layers panel's opacity scrub) stops the stack's work and draws the
// glyphs over the live composite, building nothing; the settled change rebuilds on its document.
// The commit detaches the stack before it publishes (`commitTextLayer`), so its own publication
// rebuilds nothing here.
extension EditorViewController {
    /// The open session reopened text layer `idx` of `doc`: its stack opens and shows.
    func beginTextStack(layer idx: Int, in doc: RasterDocument) {
        endTextStack()
        let stack = ArtworkStackPreview(source: doc, slot: .replace(idx))
        stack.onLanded = { [weak self] in self?.pushTextStack() }
        textStack = stack
        pushTextStack()
    }

    /// The session's text, style or box changed, a render landed, or the document settled: the
    /// canvas shows what the stack has for the current string, and the editor's glyphs are hidden
    /// only while that picture is of it.
    func pushTextStack() {
        guard let stack = textStack, let doc = document?.doc, stack.source === doc,
              canvas.hasActiveTextSession, case let .replace(idx) = stack.slot else { return }
        let shown = textStackDisplay(stack, layer: idx, in: doc)
        if canvas.previewImage !== shown.image { canvas.previewImage = shown.image }
        canvas.textSessionGlyphsHidden = shown.stacked
    }

    /// The document changed under the session (`imageDidChange`, after its
    /// `canvas.previewImage = nil`). A live tick stops the stack and draws the glyphs over the
    /// live composite, keeping the stack, whose stale source holds `pushTextStack` off until a
    /// settled change; a settled change on the stack's own document puts its picture back; one
    /// on another document ends the stack and opens a new one there while the session still
    /// reopens a text layer.
    func textStackDocumentDidChange(_ note: Notification) {
        guard let stack = textStack else { return }
        if note.userInfo?["isLive"] as? Bool == true {
            stack.end()
            canvas.textSessionGlyphsHidden = false
            return
        }
        if stack.source === document?.doc {
            pushTextStack()
            return
        }
        stack.end()
        textStack = nil
        canvas.textSessionGlyphsHidden = false
        guard canvas.hasActiveTextSession, case let .replace(idx) = stack.slot,
              let doc = document?.doc, doc.textPayload(idx) != nil else { return }
        beginTextStack(layer: idx, in: doc)
    }

    /// The session ended: its stack goes.
    func endTextStack() {
        textStack?.end()
        textStack = nil
    }

    /// What the canvas shows for layer `idx`'s session: the composite without the layer under
    /// the editor's glyphs in the cases the file's header names; untouched, or put back exactly
    /// as it was, the document's own composite; otherwise the stack's render once it lands.
    private func textStackDisplay(_ stack: ArtworkStackPreview, layer idx: Int,
                                  in doc: RasterDocument) -> ArtworkStackPreview.Display {
        let view = canvasDisplayView
        guard !canvas.stackedRenderStandsDown, doc.contributingEntries().contains(idx),
              canvas.activeTextView?.hasMarkedText() != true,
              let session = canvas.textSessionPayload(), let origin = canvas.textSessionOrigin,
              !session.string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              let edited = editedTextPayload(session, origin: origin, layer: idx, in: doc),
              textEditorOnGlyphs(edited.payload, anchor: edited.anchor)
        else {
            return ArtworkStackPreview.Display(stacked: false, image: stack.fallback(in: view))
        }
        if edited.unchanged { return ArtworkStackPreview.Display(stacked: true, image: nil) }
        let payload = edited.payload
        let key = ArtworkStackPreview.Key(description: .text(payload), anchor: edited.anchor,
                                          view: view)
        return stack.display(key) {
            .text(try self.textInked(payload, in: stack.source, replacing: idx))
        }
    }

    /// Whether the open editor's glyphs lie on the layer's own: a straight layer (no path, no
    /// warp) under a map the editor shows exactly, opened under that map's placement at the
    /// layer's anchor rather than the upright clamp.
    private func textEditorOnGlyphs(_ payload: TextLayerPayload, anchor: CGPoint) -> Bool {
        payload.onPath == nil && payload.warp == nil
            && TextSessionPlacement.showsExactly(payload.transform)
            && canvas.textSessionHost?.placement == TextSessionPlacement(map: payload.transform)
            && canvas.textSessionOrigin == anchor
    }
}
