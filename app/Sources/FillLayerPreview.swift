import AppKit

// Layer ▸ New Fill Layer ▸ Solid Color…, Gradient… and Pattern…, and the same dialog reopened on a
// fill layer, preview on the canvas the document their Apply would publish: the commit's own
// stages on a `DocumentPreviewChain` (DocumentPreviewChain.swift) off the main thread, then its
// display. A new layer is the fill layer above the active one and, with a selection, its mask from
// it and an aligned gradient's re-render over the mask's box; a reopened one is the layer
// re-rendered in its place. Nothing is shown while a channel, plane or mask is drawn in place of
// the composite, for a colour the dialog cannot read, or for a reopened layer left as it was.
// Like every `canvas.previewImage` the picture is unproofed. The preview never writes the
// document, its selection or History; the dialog is `FillLayerSheetController`, the commits
// `EditorViewController+FillLayers.swift`.

/// The canvas preview of one fill-layer dialog over the document revision it opened on.
final class FillLayerPreview {
    /// The commit the dialog makes: a new layer above `below`, or the reopened `layer`'s edit from
    /// the payload it opened on.
    enum Slot {
        case new(below: Int)
        case edit(layer: Int, opened: FillLayerPayload)
    }

    private weak var editor: EditorViewController?
    private let source: RasterDocument
    private let slot: Slot
    /// Whether a new layer is masked: the canvas had a selection when the dialog opened.
    private let masks: Bool
    /// The selection a new layer's mask is made from, as the commit reads it: the canvas's at 8
    /// bits (`addLayerMaskFromSelection`), the document's at 16 and 32 bits and in the colour
    /// modes (`addPrecisionMask`).
    private let selection: CanvasSelection?
    /// The 8-bit selection's bytes, read once.
    private let coverage: [UInt8]?
    private let chain = DocumentPreviewChain()

    init(editor: EditorViewController, source: RasterDocument, slot: Slot) {
        self.editor = editor
        self.source = source
        self.slot = slot
        if case .new = slot {
            masks = editor.canvas.selection != nil
            selection = source.isHighDepth ? editor.document?.canvasSelection : editor.canvas.selection
        } else {
            masks = false
            selection = nil
        }
        coverage = source.isHighDepth ? nil : selection?.maskBytes()
    }

    /// A new layer commits before the dialog is dismissed, so the Layers panel lists its row as
    /// the dialog closes; an edit dismisses first.
    var commitsBeforeDismiss: Bool {
        if case .new = slot { return true }
        return false
    }

    /// Main: previews `payload` (the dialog's controls now); nil clears the picture, showing the
    /// document as it is.
    func show(_ payload: FillLayerPayload?) {
        assert(Thread.isMainThread)
        guard let editor, let payload, editor.canvas.channelDisplay?.replacesComposite != true else {
            clear()
            return
        }
        var replacing: Int?
        if case let .edit(layer, opened) = slot {
            guard payload != opened else {
                clear()
                return
            }
            replacing = layer
        }
        let inked: FillLayerPayload
        do {
            inked = try editor.fillInked(payload, in: source, replacing: replacing)
        } catch {
            clear()
            return
        }
        chain.request(from: source, through: planners(inked, kind: FillLayer.layerName(for: payload))) {
            [weak self] image in self?.land(image)
        }
    }

    /// Main: Apply. The render in flight is released before `commit` admits; the picture stays
    /// until the publication replaces it, and is cleared when nothing was published.
    func apply(_ commit: () -> Void) {
        chain.release()
        let before = editor?.document?.doc
        commit()
        guard let editor, editor.document?.doc === before else { return }
        editor.canvas.previewImage = nil
    }

    /// Main: Cancel. Nothing in flight lands, and the picture goes.
    func cancel() {
        clear()
    }

    private func clear() {
        chain.cancel()
        editor?.canvas.previewImage = nil
    }

    /// A landed picture shows only over the revision it was rendered from.
    private func land(_ image: CGImage?) {
        guard let editor else { return }
        guard let image, editor.document?.doc === source else {
            editor.canvas.previewImage = nil
            return
        }
        editor.canvas.previewImage = image
    }

    /// The commit's stages for `inked`; the master copy is `commitNewFillLayer` and
    /// `commitFillLayerEdit` (EditorViewController+FillLayers.swift). A reopened layer re-renders
    /// in its place (`rerenderingArtworkLayer`). A new one is rendered above `below` under the
    /// commit's name (`addingArtworkLayer`); with a selection, the new entry's mask is made from it
    /// at its landing index, and an aligned gradient then re-renders over the mask's box.
    private func planners(_ inked: FillLayerPayload, kind: String) -> [DocumentPreviewChain.Planner] {
        switch slot {
        case let .edit(layer, _):
            let name = source.layerInfo(layer)?.name ?? ""
            return [{ doc in
                .artwork(try doc.nativeArtworkPlan(.fill(inked), anchor: .zero, layer: layer,
                                                   replacing: true, name: name))
            }]
        case let .new(below):
            var stages: [DocumentPreviewChain.Planner] = [{ doc in
                .artwork(try doc.nativeArtworkPlan(.fill(inked), anchor: .zero, layer: below,
                                                   replacing: false, name: doc.unusedLayerName(kind),
                                                   position: .above))
            }]
            guard masks else { return stages }
            let landing = LayerInsertPosition.above.landingIndex(in: source, anchor: below)
            stages.append(maskPlanner(landing))
            guard inked.gradient?.alignWithLayer == true else { return stages }
            stages.append({ doc in
                let index = min(landing, doc.layerCount - 1)
                return .artwork(try doc.nativeArtworkPlan(
                    .fill(inked), anchor: .zero, layer: index, replacing: true,
                    name: doc.layerInfo(index)?.name ?? ""))
            })
            return stages
        }
    }

    /// The new entry's mask from the captured selection (`addLayerMaskFromSelection`): at 8 bits
    /// a canvas-sized linked mask at (0, 0) (`addingLayerMask(_:fromCoverage:)`), at 16 and 32 bits
    /// and in the colour modes the typed `set_mask` over the selection's u16 coverage. An unchanged
    /// mask keeps the document as it was, as the commit's no-op does.
    private func maskPlanner(_ landing: Int) -> DocumentPreviewChain.Planner {
        let selection = self.selection, coverage = self.coverage
        return { doc in
            let index = min(landing, doc.layerCount - 1)
            guard doc.isHighDepth else {
                let bytes = coverage ?? []
                // The core's work is the canvas-sized mask it sets.
                let core = max(UInt64(doc.width) * UInt64(doc.height), 65_536)
                return DocumentPreviewStage(coreBytes: core, heldBytes: 0) { _ in
                    doc.addingLayerMask(index, fromCoverage: bytes) ?? doc
                }
            }
            guard let precision = doc.precision, let selection else {
                throw DoctoredCoreError(message: "Make a selection before creating its mask.")
            }
            let input = try PrecisionStrokeCoverage.selection(
                width: doc.width, height: doc.height, selection: selection)
            let work = try PrecisionPixelEdit(
                precision, command: .setMask(layer: index, width: doc.width, height: doc.height),
                input: input)
            return DocumentPreviewStage(coreBytes: max(work.scratchEstimate, 65_536), heldBytes: 0) {
                control in
                guard let result = try work.compute(control: control) else { return doc }
                return try RasterDocument(precision: result)
            }
        }
    }
}
