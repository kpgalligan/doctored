import AppKit

// The warp worker creates progress/Cancel before dispatch and prepares the final projection before
// one history/Action publication.

/// Captured native final edit and prepared display. The caller publishes once.
struct PersistedWarpWork {
    let source: RasterDocument
    let request: PersistedWarpRequest
    /// On an Indexed document, the colour an uncovered pixel's entry is nearest with no
    /// transparent index (#1 Indexed phase 3b, the core's `indexed_background` on a `set`);
    /// nil is white.
    var indexedBackground: NSColor? = nil

    /// The core request: `request`'s JSON, a `set` on an Indexed document with the background key
    /// appended (the field's own spelling kept exactly, `IndexedDocument.splicedRequest`).
    private func requestText() throws -> String {
        let text = try request.jsonRequest()
        guard case .set = request else { return text }
        return try IndexedDocument.splicedRequest(
            text, IndexedDocument.backgroundFields(indexedBackground, in: source))
    }

    /// The core's preflight of a `set`: where its nodes land and the displacement past the
    /// contraction bound. Nil for a clear or a bake, and for a set the core cannot check (a missing
    /// mask, say), whose reason `plan()` gives.
    func check(preferredNode: Int? = nil) -> PersistedWarpCheck? {
        guard case .set = request else { return nil }
        return try? PersistedWarpCheck(
            json: source.warpCheck(request: try requestText(), preferredNode: preferredNode))
    }

    /// The core's plan, which makes every refusal of the edit's own (a lock, a missing mask, a
    /// target switch, the bound) and no edit.
    func plan() throws -> [String: Any] {
        try source.warpEditPlan(request: requestText())
    }

    func wait(in document: ImageDocument, title: String) throws -> PreparedDocumentEdit? {
        assert(Thread.isMainThread)
        guard document.doc === source, !document.isLiveEditing,
              let targetID = source.layerInfo(request.layer)?.id else {
            throw DoctoredCoreError(message: "The warp target changed before work started.")
        }
        let revision = document.revision
        let state = document.captureEditingState()
        let text = try requestText()
        let plan = try source.warpEditPlan(request: text)
        let coreScratch = try PrecisionDocumentDescriptor.integer(plan, "scratch_bytes")
        if coreScratch == 0 {
            guard document.doc === source, document.revision == revision,
                  !document.isLiveEditing, document.isCurrentEditingState(state),
                  source.layerInfo(request.layer)?.id == targetID else {
                throw DoctoredCoreError(message: "The warp target or editing state changed while work ran.")
            }
            return nil
        }
        let projection = UInt64(source.width) * UInt64(source.height) * 24
        let scratch = try PrecisionDocumentDescriptor.sum(coreScratch, projection)
        _ = try RasterResources.shared.admit(scratch: scratch)
        let control = try RasterJobControl()
        // One panel past `DocumentJobs.panelDelay`, so a warp of about a second never flashes
        // one, and one bar: the warp fills 0…0.75 and the display 0.75…1 under the stage line
        // `finishingLine`, never the display's own restarted stages.
        let prepared = try BackgroundWork.wait(title: title, control: control,
                                               revealAfter: DocumentJobs.panelDelay) {
            try WorkerTask(scratchEstimate: scratch) {
                try control.beginCompoundOperation()
                guard let next = try control.withChildOperation(from: 0, to: 0.75, { child in
                    try source.editingWarp(request: text, control: child)
                }) else { return nil as PreparedDocumentEdit? }
                control.hostStage = JobProgressController.finishingLine
                let prepared = try control.withChildOperation(from: 0.75, to: 1) { child in
                    PreparedDocumentEdit(next, scratch: BackgroundWork.scratch, control: child)
                }
                if let error = prepared.error { throw DoctoredCoreError(message: error) }
                return prepared
            }
        }
        guard !control.isCancelled else { throw JobCancelled() }
        guard document.doc === source, document.revision == revision,
              !document.isLiveEditing, document.isCurrentEditingState(state),
              source.layerInfo(request.layer)?.id == targetID else {
            throw DoctoredCoreError(message: "The warp target or editing state changed while work ran.")
        }
        return prepared
    }
}
