import AppKit

// The Indexed Color sheet's Preview: while its Preview box is on, the canvas shows the document
// through the sheet's current settings. View-only, so no MCP mirror (`convert_mode` and `render`
// cover it). The shape is `DuotonePreview`'s, the render `HdrToningSheetController.requestPreview`'s:
// the conversion is planned on main against the document captured when the sheet opened
// (`CmykModeConversion.indexedPreview`, Flatten asked for when the document needs it), then run on
// `PreviewRenderer`'s queue under a preview lease of the conversion's scratch plus the source's
// projection estimate (`indexedPreviewDocument`) and drawn through its display preparation; a
// render that lands after the document moved on clears the preview. One lease is registered at a
// time: a request that replaces another is planned only once the other's lease is gone.

final class IndexedModePreview {
    private weak var editor: EditorViewController?
    private weak var canvas: ImageCanvasView?
    private weak var document: ImageDocument?
    /// The handle the preview runs on, captured when the sheet opened: the renderer's closure runs
    /// on a background queue and must never reach into live document state.
    private let baseDoc: RasterDocument
    private let renderer = PreviewRenderer()
    /// Set by `stop` and `end`: the sheet is going away, and a request after it (the field's
    /// action as the dismissed sheet ends editing) would register a lease nothing releases until
    /// the sheet is freed, or one Apply's conversion would count beside its own.
    private var finished = false
    /// The newest request's options until `planHeld` takes them: at once while the renderer is
    /// idle, else when the render they superseded has returned (`PreviewRenderer.onIdle`).
    private var held: [String: Any]?

    init(editor: EditorViewController, document: ImageDocument) throws {
        guard let doc = document.doc else {
            throw DoctoredCoreError(message: "The Indexed Color preview needs an open document.")
        }
        self.editor = editor
        canvas = editor.canvas
        self.document = document
        baseDoc = doc
        renderer.onRender = { [weak self] image in self?.show(image) }
        renderer.onIdle = { [weak self] in self?.planHeld() }
    }

    /// The canvas through the sheet's `options` (its `coreOptions()`); nil clears the preview.
    /// Ignored once `stop` or `end` has run. A request it replaces is cancelled, or dropped with
    /// its lease when it had not started.
    func request(_ options: [String: Any]?) {
        guard !finished else { return }
        renderer.cancelCompute?()
        renderer.cancelCompute = nil
        renderer.dropPending()
        held = options
        guard options != nil, document != nil else {
            renderer.request { nil }
            canvas?.previewImage = nil
            return
        }
        planHeld()
    }

    /// Plans, reserves and queues the held options once no render is running: a cancelled render
    /// keeps its lease until it returns, and each lease is the whole conversion's scratch, so two
    /// can pass the working limit where one, and Apply, fit.
    private func planHeld() {
        guard !finished, !renderer.isRendering, let document, let options = held else { return }
        held = nil
        // `onIdle` can run while the render's block is still returning, before it frees its lease.
        renderer.waitUntilIdle()
        let source = baseDoc
        do {
            let conversion = try CmykModeConversion.indexedPreview(document, indexed: options)
            guard conversion.source === source else {
                throw DoctoredCoreError(message: "The document changed since the sheet opened.")
            }
            let scratch = conversion.scratch, conversionOptions = conversion.options
            let reservation = try SelectionWorkBudget.reservePreview(
                bytes: scratch + source.projectionScratchEstimate(), outputBytes: 0)
            renderer.cancelCompute = { reservation.control.cancel() }
            renderer.request { reservation.runAsOwnLease { token in
                do {
                    guard token.setScratchLimit(scratch) else { return nil }
                    let converted = try CmykModeConversion.indexedPreviewDocument(
                        source, options: conversionOptions, indexed: options, control: token)
                    guard !token.isCancelled else { return nil }
                    let preview = PreparedDocumentEdit(converted).preview
                    return token.isCancelled ? nil : preview
                } catch { return nil }
            } }
        } catch {
            renderer.request { nil }
        }
    }

    /// Cancels the renderer, waits out a render already running and keeps the picture: the
    /// sheet's Apply, whose preview stays on the canvas until the conversion has published (or
    /// failed) and `end` clears it. `cancel()` alone leaves a running render's lease registered
    /// until it returns, and that lease is the whole conversion's scratch: the final's admission
    /// (`PrecisionCapturedWork.run` → `RasterResources.report`, which adds
    /// `SelectionWorkBudget.scratchBytes`) would count it a second time. So it returns only once
    /// the render has returned and its lease has left the registry (`ColorizeSheet`'s Apply).
    func stop() {
        finished = true
        renderer.cancel()
        renderer.waitUntilIdle()
    }

    /// Cancels the renderer and clears the preview (the sheet's Cancel, and Apply once its
    /// conversion has published). Nothing is admitted after it, so it does not wait.
    func end() {
        finished = true
        renderer.cancel()
        canvas?.previewImage = nil
    }

    /// A render that lands after the document moved on is dropped, so a stale picture never sits
    /// over the canvas.
    private func show(_ image: CGImage?) {
        guard editor?.document?.doc === baseDoc else { canvas?.previewImage = nil; return }
        canvas?.previewImage = image
    }
}
