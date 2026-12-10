import AppKit

// Edit ▸ Fill… previews on the canvas what its Apply would publish, over the target captured when
// the sheet opened, off the main thread; the sheet is `FillSheetController`, the commits
// `applyFill` (EditorViewController+FillStroke.swift) and `applyPrecisionFill`
// (EditorViewController+PrecisionFillStroke.swift).
//
// At 8 bits the preview runs the work Apply commits (`fillWork`, SelectionPaintWork.swift) on its
// own `PreviewRenderer` and shows it over what the canvas draws: the composite, or the colour plane
// or alpha channel shown in its place (`OperationCapture.preview(document:)`). At 16 and 32 bits and
// in the colour modes it plans the typed paint Apply runs (`precisionFillRequest`,
// `PrecisionFillStroke.paintWork`) as one stage of a `DocumentPreviewChain` and shows the
// composite; while a channel, plane or mask is drawn in place of the composite it shows nothing.
// Settings Apply would refuse — a blend mode a coverage target or a layer's transparency refuses,
// Pattern on a coverage target, a colour it cannot read — show nothing, silently: Apply names the
// refusal. Like every `canvas.previewImage` the picture is unproofed. The preview never writes the
// document, its selection or History. In Quick Mask it previews on the rubylith instead
// (`QuickMaskFillPreview`, which this forwards to); Paths ▸ Fill Path… previews nothing.

/// The canvas preview of one Edit ▸ Fill… sheet over the target it captured.
final class FillPreview {
    private weak var editor: EditorViewController?
    /// The 8-bit capture; nil for a typed one.
    private let capture: OperationCapture?
    /// The typed capture; nil at 8 bits.
    private let precision: PrecisionEditorCapture?
    /// The typed selection's u16 coverage, read once: the commit's own.
    private let coverage: [UInt16]?
    /// The Quick Mask variant; nil outside Quick Mask.
    private let quickMask: QuickMaskFillPreview?
    private let renderer = PreviewRenderer()
    private let chain = DocumentPreviewChain()
    /// Bumped by every request and refusal, so an 8-bit render in flight lands only for the
    /// request that made it.
    private var generation: UInt64 = 0
    /// Set by Apply and Cancel: the sheet's dismissal ends its Opacity field's editing, which
    /// sends one more `show`, and a finished preview requests nothing (it would land a picture
    /// after Cancel, or hold a reservation while Apply admits).
    private var finished = false

    init(editor: EditorViewController, capture: OperationCapture) {
        self.editor = editor
        self.capture = capture
        precision = nil
        coverage = nil
        quickMask = nil
    }

    init(editor: EditorViewController, precision capture: PrecisionEditorCapture) {
        self.editor = editor
        self.capture = nil
        precision = capture
        coverage = capture.selection?.maskSamples16()
        quickMask = nil
    }

    /// Fill… in Quick Mask over the state `expected`: the rubylith previews the fill.
    init(editor: EditorViewController, quickMask expected: SelectionHistoryState) {
        self.editor = editor
        capture = nil
        precision = nil
        coverage = nil
        quickMask = QuickMaskFillPreview(editor: editor, expected: expected)
    }

    /// Main: previews `settings` (the sheet's controls now); nil shows the document as it is.
    func show(_ settings: FillSettings?) {
        assert(Thread.isMainThread)
        guard !finished else { return }
        if let quickMask {
            quickMask.show(settings)
        } else if let precision {
            showTyped(settings, precision)
        } else if let capture {
            showBytes(settings, capture)
        }
    }

    /// Main: Apply. The render in flight is released before `commit` admits; the picture stays
    /// until the publication replaces it, and is cleared when nothing was published.
    func apply(_ commit: () -> Void) {
        finished = true
        if let quickMask {
            quickMask.apply(commit)
            return
        }
        generation &+= 1
        renderer.cancel()
        chain.release()
        let before = editor?.document?.doc
        commit()
        guard let editor, editor.document?.doc === before else { return }
        editor.canvas.previewImage = nil
    }

    /// Main: Cancel. Nothing in flight lands, and the picture goes.
    func cancel() {
        finished = true
        if let quickMask {
            quickMask.cancel()
            return
        }
        clear()
    }

    private func clear() {
        generation &+= 1
        renderer.dropPending()
        chain.cancel()
        editor?.canvas.previewImage = nil
    }

    private func showBytes(_ settings: FillSettings?, _ capture: OperationCapture) {
        guard let editor, let settings,
              !(capture.target.isCoverage && DrBlendMode.degeneratesOnGray(settings.mode)),
              PaintOnlyBlend.refusal(
                settings.mode, doc: capture.doc, layer: capture.layerIndex,
                coverage: capture.target.isCoverage, preserve: settings.preserveTransparency) == nil,
              let work = editor.fillWork(settings, capture: capture)
        else {
            clear()
            return
        }
        generation &+= 1
        let version = generation
        // Tags this request's picture, so a render still in flight from an earlier request never
        // lands under this one.
        let mailbox = TransformPreviewMailbox<CGImage?>()
        renderer.onRender = { [weak self] _ in
            guard let self, self.generation == version, case let .success(image)? = mailbox.take()
            else { return }
            self.land(image, current: { $0.doc === capture.doc })
        }
        renderer.request {
            let image = capture.preview(document: (try? work.destination()).flatMap(work.rewrite(on:)))
            mailbox.put(.success(image))
            return image
        }
    }

    private func showTyped(_ settings: FillSettings?, _ capture: PrecisionEditorCapture) {
        let coverageTarget = capture.target.isCoverage
        guard let editor, let settings, editor.canvas.channelDisplay?.replacesComposite != true,
              !(coverageTarget
                && (DrBlendMode.degeneratesOnGray(settings.mode) || settings.contents == .pattern)),
              PaintOnlyBlend.refusal(
                settings.mode, doc: capture.facade, layer: capture.layer, coverage: coverageTarget,
                preserve: settings.preserveTransparency) == nil,
              let request = editor.precisionFillRequest(settings, capture: capture)
        else {
            clear()
            return
        }
        let coverage = self.coverage
        let paint: DocumentPreviewChain.Planner = { _ in
            let work = try PrecisionFillStroke.paintWork(request, coverage: coverage, capture: capture)
            return DocumentPreviewStage(coreBytes: max(work.scratchEstimate, 65_536), heldBytes: 0) {
                control in
                try work.compute(control).map { try RasterDocument(precision: $0) }
            }
        }
        chain.request(from: capture.facade, through: [paint]) { [weak self] image in
            self?.land(image, current: { (try? capture.requireCurrent($0)) != nil })
        }
    }

    /// A landed picture shows only while the captured revision is the document's.
    private func land(_ image: CGImage?, current: (ImageDocument) -> Bool) {
        guard let editor else { return }
        guard let image, let document = editor.document, current(document) else {
            editor.canvas.previewImage = nil
            return
        }
        editor.canvas.previewImage = image
    }
}
