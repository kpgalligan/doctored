import AppKit

// Image ▸ Mode ▸ Color Table…'s canvas preview: while the dialog edits a document's table, the
// canvas shows the document through the table the dialog holds. View-only, so no MCP mirror
// (`set_color_table` and `render` cover it). The shape is `IndexedModePreview`'s: the edit is
// planned on main against the document captured when the dialog opened (`setColorTablePlan`; a
// refusal, or a table equal to the document's, clears the preview), then run on
// `PreviewRenderer`'s queue under a preview lease of the plan's scratch plus the source's
// projection estimate (`setColorTable`, as `IndexedColorTableEdit.compute` runs it) and drawn
// through its display preparation; a render that lands after the document moved on clears the
// preview. One lease is registered at a time: a request that replaces another is planned only
// once the other's lease is gone.

final class ColorTablePreview {
    private weak var editor: EditorViewController?
    private weak var canvas: ImageCanvasView?
    private weak var document: ImageDocument?
    /// The handle the preview runs on, captured when the dialog opened: the renderer's closure
    /// runs on a background queue and must never reach into live document state.
    private let baseDoc: RasterDocument
    private let typed: RasterPrecisionDocument
    private let renderer = PreviewRenderer()
    /// Set by `stop` and `end`: the dialog is going away, and a request after it would register
    /// a lease nothing releases until the dialog is freed, or count beside OK's own edit.
    private var finished = false
    /// The newest request's table until `planHeld` takes it: at once while the renderer is idle,
    /// else when the render it superseded has returned (`PreviewRenderer.onIdle`).
    private var held: IndexedColorTable?

    init(editor: EditorViewController, document: ImageDocument) throws {
        guard let doc = document.doc, let typed = doc.precision, doc.isIndexed else {
            throw DoctoredCoreError(message: "The Color Table preview needs an Indexed Color document.")
        }
        self.editor = editor
        canvas = editor.canvas
        self.document = document
        baseDoc = doc
        self.typed = typed
        renderer.onRender = { [weak self] image in self?.show(image) }
        renderer.onIdle = { [weak self] in self?.planHeld() }
    }

    /// The canvas through `table`. Ignored once `stop` or `end` has run. A request it replaces
    /// is cancelled, or dropped with its lease when it had not started.
    func request(_ table: IndexedColorTable) {
        guard !finished else { return }
        renderer.cancelCompute?()
        renderer.cancelCompute = nil
        renderer.dropPending()
        held = table
        planHeld()
    }

    /// Plans, reserves and queues the held table once no render is running: a cancelled render
    /// keeps its lease until it returns, so two leases never count at once.
    private func planHeld() {
        guard !finished, !renderer.isRendering, document != nil, let table = held else { return }
        held = nil
        // `onIdle` can run while the render's block is still returning, before it frees its lease.
        renderer.waitUntilIdle()
        let source = typed
        do {
            let plan = try source.setColorTablePlan(table)
            // A table the core refuses, or the document's own, shows the document as it is.
            guard plan["refusal"] as? String == nil, plan["changes"] as? Bool == true else {
                clear()
                return
            }
            let scratch = try PrecisionDocumentDescriptor.integer(plan, "working_memory_plan_bytes")
            let bytes = try PrecisionDocumentDescriptor.sum(scratch, baseDoc.projectionScratchEstimate())
            let reservation = try SelectionWorkBudget.reservePreview(bytes: bytes, outputBytes: 0)
            renderer.cancelCompute = { reservation.control.cancel() }
            renderer.request { reservation.runAsOwnLease { token in
                do {
                    guard token.setScratchLimit(scratch) else { return nil }
                    let context = try PrecisionWorkContext(source: source)
                    guard let edited = try source.setColorTable(
                        table, workingLimit: context.limit, otherRetained: context.otherRetained,
                        control: token), !token.isCancelled else { return nil }
                    let preview = PreparedDocumentEdit(try RasterDocument(precision: edited)).preview
                    return token.isCancelled ? nil : preview
                } catch { return nil }
            } }
        } catch {
            renderer.request { nil }
        }
    }

    /// No picture: the renderer's newest request draws nothing, and the canvas clears at once.
    private func clear() {
        renderer.request { nil }
        canvas?.previewImage = nil
    }

    /// Cancels the renderer, waits out a render already running and keeps the picture: OK, whose
    /// preview stays on the canvas until the edit has published (or failed) and `end` clears it.
    /// It returns only once a running render's lease has left the registry, so OK's own
    /// admission never counts it (`IndexedModePreview.stop`).
    func stop() {
        finished = true
        renderer.cancel()
        renderer.waitUntilIdle()
    }

    /// Cancels the renderer and clears the preview (Cancel, and OK once its edit has published).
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
