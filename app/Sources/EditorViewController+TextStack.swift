import AppKit

// A text session previews in its slot of the stack (ArtworkStackPreview.swift): a new session as
// the new layer above the active one, a reopened text layer in its own place. The canvas shows the
// commit's own render of the session's string, with the slot's opacity, blend mode, mask and style,
// under the layers above it, while the editor draws its caret and a faint selection on the rendered
// glyphs but no glyphs of its own (`ImageCanvasView.textSessionGlyphsHidden`). Built from the
// payload the commit builds (`newTextPayload` or `editedTextPayload`, then `textInked`), so what is
// previewed is what commits. A new session opens at the whole-pixel anchor its commit takes
// (`textSessionPresentation`), so its editor sits on the render; its slot follows the active layer
// at each push, so a Layers panel click with no keystroke after it shows the old slot until the
// next push or the commit.
//
// Render and fallback are drawn in the view the canvas draws (`canvasDisplayView`): proofed under
// Proof Colors, at a float window's exposure or extended range; a change of view asks again in the
// new one (`artworkStacksFollowView`).
//
// Until a render lands for the current string, the canvas shows the fallback, the composite without
// the layer (for a new session, the document's own picture), and the editor draws its glyphs over
// it, so a stale string never shows. So it does throughout while a channel replaces the composite
// (`stackedRenderStandsDown`), while the slot does not contribute (a reopened layer, or a group
// holding it, is hidden; a new layer's enclosing group is hidden), while an input method is
// composing (its clause underlines are the editor's to draw), for an empty or all-whitespace string
// (the commit cancels those), and while the editor cannot sit on the glyphs: a reopened layer on a
// path or warped, a map the upright editor cannot show (mirrored, sheared, scaled unevenly), or an
// editor the upright clamp moved off the anchor. Those reopened layers keep the layer-hidden
// picture under the editor's glyphs, held in #403.
//
// A live document change (the Layers panel's opacity scrub) stops the stack's work and draws the
// glyphs over the live composite, building nothing; the settled change rebuilds on its document.
// The commit detaches the stack before it publishes, a new layer and a re-edit alike
// (`commitTextLayer`), so its own publication rebuilds nothing here.
extension EditorViewController {
    /// The open session's stack opens at `slot` of `doc` and shows: `.insert(above:)` for a new
    /// session, `.replace(idx)` for one that reopened text layer `idx`.
    func beginTextStack(_ slot: ArtworkStackPreview.Slot, in doc: RasterDocument) {
        endTextStack()
        let stack = ArtworkStackPreview(source: doc, slot: slot)
        stack.onLanded = { [weak self] in self?.pushTextStack() }
        textStack = stack
        pushTextStack()
    }

    /// The session's text, style or box changed, a render landed, or the document settled: the
    /// canvas shows what the stack has for the current string, and the editor's glyphs are hidden
    /// only while that picture is of it. A new session's stack whose slot is no longer above the
    /// active layer opens again above it, where the commit would land.
    func pushTextStack() {
        guard let stack = textStack, let document, let doc = document.doc, stack.source === doc,
              canvas.hasActiveTextSession else { return }
        if case let .insert(above) = stack.slot, above != document.activeLayerIndex {
            beginTextStack(.insert(above: document.activeLayerIndex), in: doc)
            return
        }
        let shown = textStackDisplay(stack, in: doc)
        if canvas.previewImage !== shown.image { canvas.previewImage = shown.image }
        canvas.textSessionGlyphsHidden = shown.stacked
    }

    /// The document changed under the session (`imageDidChange`, after its
    /// `canvas.previewImage = nil`). A live tick stops the stack and draws the glyphs over the
    /// live composite, keeping the stack, whose stale source holds `pushTextStack` off until a
    /// settled change; a settled change on the stack's own document puts its picture back; one
    /// on another document ends the stack and opens a new one there while the session is open:
    /// above the active layer for a new session, in place while the reopened layer still holds
    /// its text.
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
        guard canvas.hasActiveTextSession, let document, let doc = document.doc else { return }
        switch stack.slot {
        case let .replace(idx):
            guard doc.textPayload(idx) != nil else { return }
            beginTextStack(.replace(idx), in: doc)
        case .insert:
            beginTextStack(.insert(above: document.activeLayerIndex), in: doc)
        }
    }

    /// The session ended: its stack goes.
    func endTextStack() {
        textStack?.end()
        textStack = nil
    }

    /// What the canvas shows for the session in `stack`'s slot: the fallback under the editor's
    /// glyphs in the cases the file's header names; for a re-edit untouched, or put back exactly
    /// as it was, the document's own composite; otherwise the stack's render once it lands.
    private func textStackDisplay(_ stack: ArtworkStackPreview,
                                  in doc: RasterDocument) -> ArtworkStackPreview.Display {
        let view = canvasDisplayView
        func fallback() -> ArtworkStackPreview.Display {
            ArtworkStackPreview.Display(stacked: false, image: stack.fallback(in: view))
        }
        guard !canvas.stackedRenderStandsDown,
              canvas.activeTextView?.hasMarkedText() != true,
              let session = canvas.textSessionPayload(), let origin = canvas.textSessionOrigin,
              !session.string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else { return fallback() }
        switch stack.slot {
        case let .replace(idx):
            guard doc.contributingEntries().contains(idx),
                  let edited = editedTextPayload(session, origin: origin, layer: idx, in: doc),
                  textEditorOnGlyphs(edited.payload, anchor: edited.anchor)
            else { return fallback() }
            if edited.unchanged { return ArtworkStackPreview.Display(stacked: true, image: nil) }
            let payload = edited.payload
            let key = ArtworkStackPreview.Key(description: .text(payload), anchor: edited.anchor,
                                              view: view)
            return stack.display(key) {
                .text(try self.textInked(payload, in: stack.source, replacing: idx))
            }
        case let .insert(above):
            guard newTextSlotContributes(above: above, in: doc),
                  canvas.textSessionHost?.placement == .identity else { return fallback() }
            let built = newTextPayload(session, origin: origin, in: doc)
            guard origin == built.anchor else { return fallback() }
            let payload = built.payload
            let key = ArtworkStackPreview.Key(description: .text(payload), anchor: built.anchor,
                                              view: view)
            return stack.display(key) {
                .text(try self.textInked(payload, in: stack.source, replacing: nil))
            }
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

    /// Whether a new layer above entry `above` would contribute: every group enclosing it is
    /// visible. The new entry's enclosing groups are `above`'s, whether `above` is a leaf or a
    /// group (the commit puts it above that group's whole subtree).
    private func newTextSlotContributes(above: Int, in doc: RasterDocument) -> Bool {
        doc.layerTree.ancestors(of: above).allSatisfy { doc.layerInfo($0)?.visible == true }
    }
}
