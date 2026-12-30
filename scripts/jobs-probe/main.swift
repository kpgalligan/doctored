import AppKit
import Darwin

struct ProbeFailure: Error, CustomStringConvertible { let description: String }
func require(_ value: @autoclosure () -> Bool, _ message: String) throws {
    if !value() { throw ProbeFailure(description: message) }
}
let directory = URL(fileURLWithPath: ProcessInfo.processInfo.environment["DR_JOBS_PROBE_DIR"] ?? NSTemporaryDirectory())

func pumpUntil(_ predicate: () -> Bool, seconds: Double = 40) throws {
    let deadline = Date().addingTimeInterval(seconds)
    while !predicate() {
        if Date() > deadline { throw ProbeFailure(description: "Timed out waiting for worker: \(DocumentJobs.active?.report ?? [:])") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    }
}

func fixture(width: Int = 1200, height: Int = 1000) throws -> ImageDocument {
    var bytes = [UInt8](repeating: 255, count: width * height * 4)
    for y in 0..<height {
        for x in 0..<width {
            let p = (y * width + x) * 4
            bytes[p] = UInt8(40 + (x * 3 + y * 5) % 170)
            bytes[p + 1] = UInt8(40 + (x * 7 + y * 11) % 170)
            bytes[p + 2] = UInt8(40 + (x * 13 + y * 3) % 170)
        }
    }
    guard let image = RasterImage.from(rgba: bytes, width: width, height: height),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "Fixture allocation")
    }
    document.undoManager?.groupsByEvent = false
    document.updateChangeCount(.changeCleared)
    NSDocumentController.shared.addDocument(document)
    document.makeWindowControllers()
    if let window = document.windowControllers.first?.window {
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.orderFront(nil)
    }
    document.undoManager?.removeAllActions()
    return document
}

func editor(_ document: ImageDocument) throws -> EditorViewController {
    guard let editor = document.windowControllers.first?.contentViewController as? EditorViewController else {
        throw ProbeFailure(description: "Editor window")
    }
    _ = editor.view
    return editor
}

func select(_ document: ImageDocument, side: Int) throws -> [UInt8] {
    guard let source = document.doc else { throw ProbeFailure(description: "No source") }
    var mask = [UInt8](repeating: 0, count: source.width * source.height)
    let x0 = (source.width - side) / 2
    let y0 = (source.height - side) / 2
    for y in y0..<(y0 + side) {
        for x in x0..<(x0 + side) { mask[y * source.width + x] = 255 }
    }
    document.setCanvasSelection(CanvasSelection(shape: .mask(mask), canvasWidth: source.width,
                                                canvasHeight: source.height))
    document.undoManager?.removeAllActions()
    return mask
}

func buttons(_ view: NSView) -> [NSButton] {
    (view as? NSButton).map { [$0] } ?? view.subviews.flatMap(buttons)
}

/// The sheet's captured review owner, by reflection over its private slot
/// (`scripts/content-aware-probe/main.swift`'s helper): no product-only API.
func fillReview(_ sheet: ContentAwareFillSheetController) throws -> ContentAwareFillReview {
    guard let slot = Mirror(reflecting: sheet).children.first(where: { $0.label == "review" })?.value,
          let owner = Mirror(reflecting: slot).children.first?.value as? ContentAwareFillReview else {
        throw ProbeFailure(description: "Sheet's captured review owner is missing")
    }
    return owner
}

func button(_ view: NSView, identifier: String) -> NSButton? {
    buttons(view).first { $0.identifier?.rawValue == identifier }
}

/// Phase 9E (694c39f) made the fill sheet prepare-then-apply: Apply publishes
/// an already prepared review and starts no job, so the cancellable work is
/// the review's PREPARE worker. This drives that worker through the real
/// sheet and cancels it with the sheet's own Cancel button.
func verifyRealSheetAndCancel() throws {
    let document = try fixture()
    defer { document.close() }
    let controller = try editor(document)
    _ = try select(document, side: 700)
    let base = document.doc
    let revision = document.revision
    controller.contentAwareFill(nil)
    try pumpUntil({ controller.presentedViewControllers?.contains { $0 is ContentAwareFillSheetController } == true },
                  seconds: 5)
    guard let sheet = controller.presentedViewControllers?.first(where: { $0 is ContentAwareFillSheetController })
        as? ContentAwareFillSheetController else { throw ProbeFailure(description: "No fill sheet") }
    _ = sheet.view
    let review = try fillReview(sheet)
    if review.state == "idle" {
        guard let prepare = button(sheet.view, identifier: "caf.prepare") else {
            throw ProbeFailure(description: "Actual Prepare Final Result button")
        }
        prepare.performClick(nil)
    }
    var ticks = 0
    let timer = Timer(timeInterval: 0.005, repeats: true) { _ in ticks += 1 }
    RunLoop.main.add(timer, forMode: .common)
    defer { timer.invalidate() }
    try pumpUntil({ (review.state == "running" && BackgroundWork.occupied && ticks >= 5)
                    || !["idle", "running"].contains(review.state) })
    try require(review.state == "running" && BackgroundWork.occupied,
                "Large sheet preparation stayed running until Cancel: \(review.state) \(review.message)")
    guard let cancel = button(sheet.view, identifier: "caf.cancel") else {
        throw ProbeFailure(description: "Actual sheet Cancel button")
    }
    let cancelled = Date()
    cancel.performClick(nil)
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 2)
    try require(review.state == "cancelled", "UI cancellation: \(review.report)")
    try require(document.doc === base && document.revision == revision, "Cancel preserved revision")
    try require(document.undoManager?.canUndo != true && !document.isDocumentEdited, "Cancel did not create undo/dirty")
    try require(BackgroundWork.scratchEstimate == 0, "Cancelled preparation released its scratch")
    try require(ticks > 1, "Main run loop stayed responsive")
    print("PASS: actual fill sheet Prepare/progress/Cancel; responsive ticks=\(ticks), cancellation_ms=\(Date().timeIntervalSince(cancelled) * 1000)")
}

func verifyCompletionAndStale() throws {
    let document = try fixture(width: 700, height: 600)
    defer { document.close() }
    _ = try editor(document)
    let mask = try select(document, side: 120)
    guard let base = document.doc else { throw ProbeFailure(description: "No base") }
    let request = try ContentAwareFillWork(source: base, layer: 0, coverage: mask,
                                           settings: ContentAwareFillSettings(ring: 48, seed: 17)).command.request
    let expected = try base.contentAwareFillEdit(request, coverage: mask, control: RasterJobControl())
    _ = try DocumentJobs.start(document: document, layer: 0, title: "Content-Aware Fill",
        scratch: UInt64(mask.count), record: .notACommand,
        showProgress: true) { captured, control in
        try captured.contentAwareFillEdit(request, coverage: mask, control: control)
    }
    guard let job = DocumentJobs.active else { throw ProbeFailure(description: "No success job") }
    try pumpUntil({ job.state != "running" })
    try require(job.state == "completed", "UI completion: \(job.report)")
    try require(document.doc?.layerPixels(0) == expected?.layerPixels(0), "UI worker equals the direct edit-export result")
    try require(document.isDocumentEdited, "Successful job dirties file")
    document.undoManager?.undo()
    try require(document.doc === base && !document.isDocumentEdited, "One undo restores saved revision")
    try require(document.undoManager?.canUndo != true, "Exactly one undo entry")
    document.undoManager?.redo()
    try require(document.doc?.layerPixels(0) == expected?.layerPixels(0), "Redo restores result")

    // Generic start avoids displaying the stale alert while testing the same
    // central completion guard. Undo returning to base still changes revision.
    // The raw `document.undoManager?.undo()` below deliberately still pops a
    // step during a job: that is now only the path of ⌘Z or History over an
    // agent job, and the monotonic-revision guard is what protects it. The UI
    // keys, History and MCP undo/redo/restore_history no longer reach it while
    // a UI job runs (`job_keys.swift`, `job_followups.swift`); this check's
    // behaviour is unchanged.
    document.undoManager?.undo()
    let stale = try DocumentJobs.start(document: document, layer: 0, title: "Stale Probe",
        scratch: UInt64(mask.count), record: .notACommand, showProgress: false) { captured, control in
        try captured.contentAwareFillEdit(request, coverage: mask, control: control)
    }
    withUndoGroup(document.undoManager) {
        document.applyEdit("Rename", record: .notACommand) { try $0.withLayerName(0, "Changed") }
    }
    document.undoManager?.undo()
    try require(document.doc === base, "Returned to exact captured handle")
    let before = document.revision
    try pumpUntil({ stale.state != "running" })
    try require(stale.state == "stale" && document.revision == before && document.doc === base,
                "Monotonic revision rejects mutation then undo")
    print("PASS: UI final pixels, exactly one undo/redo, saved-state identity and stale mutation/undo")
}

func verifySpotGesture() throws {
    let document = try fixture(width: 700, height: 600)
    defer { document.close() }
    let controller = try editor(document)
    let mask = try select(document, side: 120)
    guard let base = document.doc else { throw ProbeFailure(description: "No spot base") }
    controller.selectSpotHealTool(nil)
    try require(controller.canvas.onStrokeBegin?() == true, "Actual spot stroke begin")
    var overlay = [UInt8](repeating: 0, count: mask.count * 4)
    for i in mask.indices { for c in 0..<4 { overlay[i * 4 + c] = mask[i] } }
    overlay.withUnsafeBufferPointer { buffer in
        if let data = buffer.baseAddress { controller.canvas.onCommitStrokeOverlay?(data, "Spot Healing") }
    }
    controller.canvas.onStrokeEnd?("Spot Healing")
    guard let job = DocumentJobs.active else { throw ProbeFailure(description: "Spot gesture did not start worker") }
    try require(!document.isLiveEditing && document.doc === base, "Spot releases live gesture before worker")
    try pumpUntil({ job.state != "running" })
    try require(job.state == "completed", "Spot completed: \(job.report)")
    document.undoManager?.undo()
    try require(document.doc === base && document.undoManager?.canUndo != true, "Spot one undo")
    print("PASS: actual spot-heal gesture callback, worker completion and one undo")
}

func verifyCapturedSave() throws {
    let document = try fixture(width: 2400, height: 1600)
    defer { document.close() }
    guard let captured = document.doc else { throw ProbeFailure(description: "No save source") }
    let destination = directory.appendingPathComponent("captured.rz")
    var edited = false
    let timer = Timer(timeInterval: 0.01, repeats: false) { _ in
        withUndoGroup(document.undoManager) {
            document.applyEdit("During Save", record: .notACommand) { try $0.withLayerName(0, "Newer edit") }
        }
        edited = true
    }
    RunLoop.main.add(timer, forMode: .common)
    var finished = false
    var failure: Error?
    document.save(to: destination, ofType: ImageDocument.nativeTypeIdentifier, for: .saveAsOperation) {
        failure = $0
        finished = true
    }
    try pumpUntil({ finished })
    if let failure { throw failure }
    try require(edited, "An edit landed while the worker saved")
    try require(document.isDocumentEdited, "Newer edit remains dirty after save completion")
    try require(document.windowControllers.first?.window?.isDocumentEdited == true,
                "Window dirty indicator follows the newer revision")
    let reopened = try RasterDocument.open(url: destination)
    try require(reopened.layerInfo(0)?.name == captured.layerInfo(0)?.name,
                "File contains captured revision rather than newer edit")
    try require(reopened.layerPixels(0) == captured.layerPixels(0), "Captured save pixel roundtrip")
    document.undoManager?.undo()
    try require(document.doc === captured && !document.isDocumentEdited, "Undo to saved revision is clean")
    document.undoManager?.redo()
    try require(document.isDocumentEdited, "Redo newer edit is dirty")

    let preserved = try Data(contentsOf: destination)
    let bad = directory.appendingPathComponent("missing-parent/out.rz")
    var failed = false
    document.save(to: bad, ofType: ImageDocument.nativeTypeIdentifier, for: .saveAsOperation) {
        failed = $0 != nil
    }
    try pumpUntil({ failed })
    let retained = try Data(contentsOf: destination)
    try require(retained == preserved && document.isDocumentEdited,
                "Failed save retains previous file and dirty state")
    print("PASS: real NSDocument save captures one revision, preserves newer dirty/undo/redo and survives write failure")
}

do {
    _ = NSApplication.shared
    AutomationAlerts.installIfEnabled()
    // Every layout case measures in the app's fonts (scripts/probe-support/app_fonts.swift).
    if let failure = registerProbeAppFonts() {
        fputs("FAIL: \(failure)\n", stderr)
        exit(1)
    }
    // Run the main loop once: until it has, a modal session's timers never
    // fire, so a case that runs first could not click a progress panel's Cancel.
    RunLoop.main.run(until: Date())
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    // Every Copy the cases make goes to the runner's private pasteboard.
    guard let pasteboardName = ProcessInfo.processInfo.environment[Clipboard.environmentName],
          !pasteboardName.isEmpty else {
        fputs("FAIL: the runner set no private pasteboard (DR_PASTEBOARD_NAME)\n", stderr)
        exit(1)
    }
    let checks: [(String, () throws -> Void)] = [
        // First: the 37 MP rotate and the 22 MP ⌘T must discriminate the
        // largest stage from the old sum against a baseline residency, and
        // the 13 MP straighten must fit beside what later cases retain.
        ("transform admission", verifyTransformLargeAdmission),
        ("canvas geometry 13 MP crop", verifyCanvasGeometryLargeCrop),
        // Sized against the 2 GiB pin too (a 16 MP float ⌘T's commit
        // plan must admit, and its 65 MP twin must not), so it runs before
        // the cases that leave documents and caches behind.
        ("preview fallback", verifyPreviewFallback),
        ("sheet/cancel", verifyRealSheetAndCancel), ("completion/stale", verifyCompletionAndStale),
        ("spot gesture", verifySpotGesture), ("captured save", verifyCapturedSave),
        ("transforms", verifyTransformJobs), ("job reporting", verifyJobReporting),
        ("escape", verifyEscapeCancelsModalWait), ("convert preflight", verifyConvertPreflightSheet),
        ("convert preflight 16", verifyConvertPreflightSheet16),
        ("transform cancel", verifyTransformCancel),
        ("agent worker wait", verifyAgentWaitsForWorker),
        ("agent serve-thread wait", verifyAgentServeThreadWait),
        ("agent release mid-call", verifyAgentReleaseMidCall),
        ("mcp settings pane", verifyMCPSettingsPane),
        ("commit during preview", verifyCommitDuringPreview),
        ("heal gesture", verifyHealGesture), ("patch commit", verifyPatchCommit),
        ("precision patch commit", verifyPrecisionPatchCommit),
        ("remove accumulation", verifyRemoveAccumulation),
        // A Remove job's strokes stay marked until it ends, and its model stays loaded
        // (remove_accumulation.swift).
        ("remove running strokes", verifyRemoveRunningStrokes),
        ("remove kept model", verifyRemoveKeptModel),
        ("precision stroke jobs", verifyPrecisionStrokeJobs),
        ("stroke stops at cap", verifyStrokeStopsAtCap),
        ("heal leak", verifyHealLeak), ("gesture guard", verifyGestureGuard),
        ("lazy panel", verifyLazyPanel), ("agent heal jobs", verifyAgentHealJobs),
        ("byte render-neutral carry", verifyByteRenderNeutralCarry),
        ("closed view panels", verifyClosedViewPanels),
        ("byte proof retained", verifyByteProofRetained),
        ("group expansion keeps proof", verifyGroupExpansionKeepsProof),
        ("layer thumbnail costs", verifyLayerThumbnailCosts),
        ("composite readers", verifyCompositeReaders),
        ("job escape", verifyJobEscape),
        ("job undo keys", verifyUndoKeysCancelJob),
        ("agent undo during job", verifyAgentUndoDuringJob),
        ("refused job no step", verifyRefusedJobLeavesNoStep),
        ("history during job", verifyHistoryDuringJob),
        ("window escape", verifyWindowEscape),
        ("no empty undo step", verifyNoEmptyUndoStep),
        ("truthful agent undo", verifyTruthfulAgentUndo),
        ("session commit no empty step", verifySessionCommitNoEmptyStep),
        ("window keys to canvas", verifyWindowKeysToCanvas),
        ("floating window escape", verifyFloatingWindowEscape),
        ("silent refusal beeps", verifySilentRefusalBeeps),
        ("group open no undo", verifyGroupOpenNoUndo),
        ("guides refused mid-gesture", verifyGuidesRefusedMidGesture),
        ("panel table keys", verifyPanelTableKeys),
        ("text session window keys", verifyTextSessionWindowKeys),
        ("floating panel undo", verifyFloatingPanelUndo),
        ("progress panel escape", verifyProgressPanelEscape),
        ("session refusal sentences", verifySessionRefusalSentences),
        ("more composite readers", verifyMoreCompositeReaders),
        ("precision readers", verifyPrecisionReaders),
        ("info analysis", verifyInfoAnalysis),
        ("info pointer rows dim", verifyInfoPointerRowsDim),
        ("info footnotes plain", verifyInfoFootnotesPlain),
        ("alt nudge duplicate", verifyAltNudgeDuplicate),
        ("alt drag duplicates layers", verifyAltDragDuplicatesLayers),
        ("free transform copy", verifyFreeTransformCopy),
        ("selected pixels polish", verifySelectedPixelsPolish),
        ("move float", verifyMoveFloat),
        ("floating commit refusal", verifyFloatingCommitRefusal),
        ("discard empty group cost", verifyDiscardEmptyGroupCost),
        ("history bookkeeping cost", verifyHistoryBookkeepingCost),
        ("undo while recording", verifyUndoRefusedWhileRecording),
        ("free transform copy layers", verifyFreeTransformCopyLayers),
        ("duplicate snaps to source", verifyDuplicateSnapsToSource),
        ("geometry commit reveal", verifyGeometryCommitReveal),
        ("transform again layers", verifyTransformAgainLayers),
        ("transform again selected pixels", verifyTransformAgainSelectedPixels),
        ("transform again memory", verifyTransformAgainMemory),
        ("transform again perspective", verifyTransformAgainPerspective),
        // Sets of layers at every depth, and a new adjustment layer's mask in every mode.
        ("transform layer sets", verifyTransformLayerSets),
        ("adjustment layer masks", verifyAdjustmentLayerMasks),
        ("adjustment layer items", verifyAdjustmentLayerItems),
        ("add layer mask replaces", verifyAddLayerMaskReplaces),
        ("raster masks reach a grown canvas", { try verifyMasksReachGrownCanvas(.raster) }),
        ("group masks reach a grown canvas", { try verifyMasksReachGrownCanvas(.group) }),
        ("adjustment masks reach a grown canvas", { try verifyMasksReachGrownCanvas(.adjustment) }),
        ("rotated view subviews", verifyRotatedViewSubviews),
        ("precision artwork transform", verifyPrecisionArtworkTransform),
        ("perspective artwork set prompt", verifyPerspectiveArtworkSetPrompt),
        ("canvas geometry cancel", verifyCanvasGeometryCancel),
        ("auto-align cancel", verifyAutoAlignCancel),
        ("stack mode cancel", verifyStackModeCancel),
        ("merge panorama cancel", verifyMergePanoramaCancel),
        ("hdr toning cancel", verifyHdrToningCancel),
        ("save and open cancel", verifySaveOpenCancel),
        ("snapshot fingerprint cancel", verifySnapshotFingerprintCancel),
        ("float quick mask fill", verifyFloatQuickMaskFill),
        ("float paint strokes", verifyFloatPaintStrokes),
        ("float retouch strokes", verifyFloatRetouchStrokes),
        ("float retouch brushes", verifyFloatRetouchBrushes),
        ("float filters", verifyFloatFilters),
        ("float plane edits", verifyFloatPlaneEdits),
        ("target default layer", verifyTargetDefaultLayer),
        ("byte set perspective prompt", verifyByteSetPerspectivePrompt),
        ("set prompt decline and truncation", verifySetPromptDeclineAndTruncation),
        ("parallelogram copy replay", verifyParallelogramCopyReplay),
        ("copy preview tick cost", verifyCopyPreviewTickCost),
        ("preview own lease", verifyPreviewOwnLease),
        ("stroke layer edge", verifyStrokeLayerEdge),
        ("pencil", verifyPencil),
        ("pencil canvas", verifyPencilCanvases),
        ("brush dynamics", verifyBrushDynamics),
        ("pattern library", verifyPatternLibrary),
        ("pattern fill charge", verifyPatternFillCharge),
        ("behind clear", verifyBehindClear),
        ("gradient presets", verifyGradientPresets),
        // #18: the Layer Style panes' stop editor (style_gradient_stops.swift).
        ("style gradient stops", verifyStyleGradientStops),
        // The stop editor's reset, Preset name label and built-ins, and the Gradient Fill
        // dialog's Radial rule (gradient_stop_editor.swift).
        ("gradient stops reset", verifyGradientStopsReset),
        ("gradient preset name", verifyGradientPresetName),
        ("gradient built-ins", verifyGradientBuiltIns),
        ("gradient fill radial rule", verifyGradientFillRadialRule),
        ("fill layer preview", verifyFillLayerPreview),
        ("fill layer preview masks", verifyFillLayerPreviewMasks),
        ("fill preview", verifyFillPreview),
        ("quick mask fill preview", verifyQuickMaskFillPreview),
        ("selection stroke twin", verifySelectionStrokeTwin),
        // #18: the Magic Eraser tool (magic_eraser.swift).
        ("magic eraser", verifyMagicEraser),
        // #18: the Background Eraser tool (background_eraser.swift).
        ("background eraser", verifyBackgroundEraser),
        ("action failure prompt", verifyActionFailurePrompt),
        ("inverse no selection", verifyInverseNoSelection),
        ("progress panel reuse", verifyProgressPanelReuse),
        // The panel's waits (panel_waits.swift).
        ("high depth edit waits for worker", verifyHighDepthEditWaitsForWorker),
        ("display waits reveal late", verifyDisplayWaitsRevealLate),
        ("one panel per action", verifyOnePanelPerAction),
        ("warp panel forward", verifyWarpPanelForward),
        ("panel bar forward", verifyPanelBarForward),
        ("agent document ids", verifyAgentDocumentIDs),
        ("agent stroke jobs", verifyAgentStrokeJobs),
        ("crop delete cropped", verifyCropDeleteCropped),
        ("fill grows trimmed layer", verifyFillGrowsTrimmedLayer),
        ("convert precision default", verifyConvertPrecisionDefault),
        ("new entries into group", verifyNewEntriesIntoGroup),
        ("window memory", verifyWindowMemory),
        ("long text line", verifyLongTextLine),
        ("late busy reopen", verifyLateBusyReopen),
        ("typed style preview", verifyTypedStylePreview),
        ("float style preview", verifyFloatStylePreviews),
        ("layer via typed", verifyLayerViaTyped),
        ("paths follow active layer", verifyPathsFollowActiveLayer),
        ("lens grid overlay", verifyLensGridOverlay),
        // The v1 UI coverage batch: sheets and menu actions through their own
        // controls. The Develop cases come last.
        ("view exposure sheet", verifyViewExposureSheet),
        ("tone map sheet preview", verifyToneMapSheetPreview),
        ("float export rows", verifyFloatExportRows),
        ("export again", verifyExportAgain),
        ("export notice", verifyExportNotice),
        ("export preview spinner", verifyExportPreviewSpinner),
        ("export proposed names", verifyExportProposedNames),
        ("export sheet fit", verifyExportSheetFit),
        ("export sheet grid", verifyExportSheetGrid),
        ("export sheet value", verifyExportSheetValue),
        ("export sheet size line", verifyExportSheetSizeLine),
        ("export sheet units", verifyExportSheetUnits),
        ("export sheet unreadable value", verifyExportSheetUnreadableValue),
        ("export sheet unreadable radius", verifyExportSheetUnreadableRadius),
        ("export sheet preset policy", verifyExportSheetPresetPolicy),
        ("layer export preset policy", verifyLayerExportPresetPolicy),
        // Edit ▸ Content-Aware Fill…'s sheet: its fit, focus, 100% centre and pan, and the
        // active layer after New Layer (caf_sheet.swift); Auto-Blend's added layer (ui_stacks.swift).
        ("caf sheet fit", verifyCafSheetFit),
        ("caf sheet focus", verifyCafSheetFocus),
        ("caf preview centre", verifyCafPreviewCentre),
        ("caf preview pan", verifyCafPreviewPan),
        ("caf sheet new layer active", verifyCafSheetNewLayerActive),
        ("auto-blend added layer", verifyAutoBlendAddedLayer),
        // The Crop tool's box, Ratio, Orientation and straighten preview, the Ruler's Crop
        // option and the options bar's tool name (crop_tool.swift).
        ("crop commit closes box", verifyCropCommitClosesBox),
        ("crop ratio centre", verifyCropRatioCentre),
        ("crop orientation swap", verifyCropOrientationSwap),
        ("crop straighten preview clip", verifyCropStraightenPreviewClip),
        ("ruler straighten crop", verifyRulerStraightenCrop),
        ("options bar title ink", verifyOptionsBarTitleInk),
        ("presence sheet", verifyPresenceSheet),
        ("smart sharpen sheet", verifySmartSharpenSheet),
        ("develop filter sheet", verifyDevelopFilterSheet),
        ("load files into stack", verifyLoadFilesIntoStack),
        ("auto-align action", verifyAutoAlignAction),
        ("stack mode items", verifyStackModeItems),
        ("reduce noise stack sheet", verifyReduceNoiseStackSheet),
        ("merge to hdr sheet", verifyMergeToHDRSheet),
        ("merge layers to hdr sheet", verifyMergeLayersToHDRSheet),
        // The Merge to HDR card's scale and its estimate after alignment (ui_merge_hdr.swift),
        // the Auto-Align and Auto-Blend hints (stack_sheet_hints.swift) and the contact sheets'
        // titles (contact_sheet_titles.swift), then their cells, Cancel, Order, sources and
        // Preset list (contact_sheet_sources.swift).
        ("merge hdr card scale", verifyMergeHDRCardScale),
        ("merge layers to hdr refined", verifyMergeLayersToHDRRefined),
        ("auto-align and auto-blend hints", verifyStackSheetHints),
        ("contact sheet titles", verifyContactSheetTitles),
        ("contact sheet cells", verifyContactSheetCells),
        ("contact sheet cancel cells", verifyContactSheetCancelCells),
        ("contact sheet order", verifyContactSheetOrder),
        ("contact sheet sources", verifyContactSheetSources),
        ("contact sheet host files", verifyContactSheetHostFiles),
        ("contact sheet file cells", verifyContactSheetFileCells),
        ("contact sheet presets", verifyContactSheetPresets),
        ("float lens correction sheet", verifyFloatLensCorrectionSheet),
        ("float liquify sheet", verifyFloatLiquifySheet),
        ("paths panel stroke float", verifyPathsPanelStrokeFloat),
        // Paths panel ▸ Convert to Shape Layer and Combine with Path… (path_commands.swift).
        ("convert path to shape", verifyConvertPathToShape),
        ("combine paths", verifyCombinePaths),
        // #19: Path Selection and Direct Selection (path_select.swift).
        ("path selection tools", verifyPathSelectionTools),
        ("path selection gestures", verifyPathSelectionGestures),
        ("path subpath booleans", verifyPathSubpathBooleans),
        // Per-subpath operations held on a path: the options bar's Operation (subpath_ops.swift).
        ("path subpath operations", verifyPathSubpathOperations),
        ("path fill and stroke sheets", verifyPathFillStrokeSheets),
        // A path shape's outline as the current path (path_shape_outline.swift).
        ("path shape outline target", verifyPathShapeOutlineTarget),
        // A shape in flight in its place in the stack, and its re-edit box clear of its paint
        // (shape_stack_preview.swift).
        ("shape stacked preview", verifyShapeStackedPreview),
        ("shape edit chrome", verifyShapeEditChrome),
        // Every door back into a shape layer, the shape bar's labels, Make Selection from Path…
        // and Hide Path, and Quick Mask's Q (shape_path_entries.swift).
        ("shape reopen entries", verifyShapeReopenEntries),
        ("shape bar labels", verifyShapeBarLabels),
        ("path menu entries", verifyPathMenuEntries),
        ("quick mask key hint", verifyQuickMaskKeyHint),
        // Layer ▸ Place Text on Path / Remove Text from Path (text_on_path.swift).
        ("text on a path", verifyTextOnPath),
        // A straight text layer's raster covers its glyphs' ink (text_ink_rect.swift).
        ("text ink rect", verifyTextInkRect),
        // Layer ▸ Warp Text… (warp_text.swift).
        ("warp text", verifyWarpText),
        // Text tool size, caret, click and drag, outline; field widths; swatch (text_tool_bar.swift).
        ("text size range", verifyTextSizeRange),
        ("text caret at click", verifyTextCaretAtClick),
        ("text one outline", verifyTextOneOutline),
        ("text click and drag", verifyTextClickAndDrag),
        ("text stacked preview", verifyTextStackedPreview),
        ("text stacked preview new session", verifyTextStackedNewSession),
        // A box session's declared width at a fractional zoom (text_box_width.swift).
        ("text box width at a fractional zoom", verifyTextBoxWidth),
        ("option field widths", verifyOptionFieldWidths),
        ("options bar color picker", verifyOptionsBarColorPicker),
        // The options bar's accessibility and keys, pop-up titles, the selection bar's commands
        // and the bar at 1280 pt (option_access.swift); the rail's group menus and the tool
        // glyphs (tool_rail_glyphs.swift).
        ("options bar accessibility", verifyOptionsBarAccessibility),
        ("options bar keyboard", verifyOptionsBarKeyboard),
        ("popup titles fit", verifyPopupTitlesFit),
        ("selection bar commands", verifySelectionBarCommands),
        ("options bar at 1280", verifyOptionsBarAt1280),
        ("tool rail group menu", verifyToolRailGroupMenu),
        ("tool glyphs", verifyToolGlyphs),
        // Round 2: File ▸ New at 32 bits, Convert Precision, Select People,
        // Lens Correction's profile, the float canvas tools, Select and Mask,
        // the Magnetic Lasso, Presence and the Develop Filter at 32 bits.
        ("new document float", verifyNewDocumentFloat),
        ("convert precision float", verifyConvertPrecisionFloat),
        ("convert precision apply", verifyConvertPrecisionApply),
        ("select people", verifySelectPeople),
        ("lens correction profile", verifyLensCorrectionProfile),
        ("float paint bucket", verifyFloatPaintBucket),
        ("float dodge", verifyFloatDodge),
        ("float sponge", verifyFloatSponge),
        ("float magic wand", verifyFloatMagicWand),
        ("float quick selection", verifyFloatQuickSelection),
        ("float color range sheet", verifyFloatColorRangeSheet),
        ("select and mask float", verifySelectAndMaskFloat),
        ("magnetic lasso float", verifyMagneticLassoFloat),
        // #17: the Magnetic Lasso's input half (magnetic_lasso_input.swift).
        ("magnetic lasso input", verifyMagneticLassoInput),
        ("presence float", verifyPresenceFloat),
        ("develop filter float", verifyDevelopFilterFloat),
        ("develop range rows", verifyDevelopRangeRows),
        ("develop generated masks", verifyDevelopGeneratedMasks),
        ("develop output space", verifyDevelopOutputSpace),
        // The Develop RAW card's fit, Temperature track, order, kept frame and
        // Local Masks fixes (ui_develop_card.swift).
        ("develop card fit", verifyDevelopCardFit),
        ("develop temperature scale", verifyDevelopTemperatureScale),
        ("batch raw temperature scale", verifyBatchRawTemperatureScale),
        // The Batch card's fit, its last-run memory and its hidden per-file job panels
        // (batch_card.swift).
        ("batch card fit", verifyBatchCardFit),
        ("batch remembers settings", verifyBatchRemembersSettings),
        ("batch hides job panels", verifyBatchHidesJobPanels),
        ("outside call during a step", verifyOutsideCallDuringStep),
        // A modal card's title shown once; the New Document, Settings and convert dialogs' fit
        // (modal_cards.swift); the 32-bit Exposure card's place and slider (view_exposure_card.swift).
        ("modal card titles", verifyModalCardTitles),
        ("new document card", verifyNewDocumentCard),
        ("settings card tabs", verifySettingsCardTabs),
        ("convert dialogs fit", verifyConvertDialogsFit),
        ("view exposure card", verifyViewExposureCard),
        ("develop control order", verifyDevelopControlOrder),
        ("develop preview keeps frame", verifyDevelopPreviewKeepsFrame),
        ("develop local labels", verifyDevelopLocalLabels),
        ("develop local tool after gradient", verifyDevelopLocalToolAfterGradient),
        ("develop overlay toggle", verifyDevelopOverlayToggle),
        // The Develop brush and new local; Split, 100% and views (ui_develop_brush/_view.swift).
        ("develop brush footprint", verifyDevelopBrushFootprint),
        ("develop new local stays selected", verifyDevelopNewLocalStaysSelected),
        ("develop split divider", verifyDevelopSplitDivider),
        ("develop detail canvas", verifyDevelopDetailCanvas),
        ("develop view keeps frame", verifyDevelopViewKeepsFrame),
        ("develop comparison keeps frame", verifyDevelopComparisonKeepsFrame),
        // The Develop preview while a control moves (ui_develop_proxy.swift).
        ("develop proxy presence", verifyDevelopProxyPresence),
        ("develop proxy local", verifyDevelopProxyLocal),
        // The import card's proxy and the card's checkbox labels (ui_develop_import_proxy.swift).
        ("develop import proxy", verifyDevelopImportProxy),
        ("develop checkbox text", verifyDevelopCheckboxText),
        // The card's working memory: charges, the limit and a refused edit (ui_develop_memory.swift).
        ("develop charges each local once", verifyDevelopChargesLocalsOnce),
        ("develop brush at the limit", verifyDevelopBrushAtLimit),
        ("develop stroke limit keeps the card", verifyDevelopStrokeLimitKeepsCard),
        // The 32-bit float RAW development's opacity rule on hand-made buffers.
        ("raw float alpha rule", verifyRawFloatAlphaRule),
        ("develop lens line", verifyDevelopLensLine),
        // v1 shortcuts and Fade: the default chord table and tool letters,
        // Edit ▸ Fade…'s sheet, and Curves… on ⌘M.
        ("default shortcuts", verifyDefaultShortcuts),
        // #20: the remappable bare tool keys (tool_keys.swift).
        ("tool keys", verifyToolKeys),
        // #20: named shortcut sets (shortcut_sets.swift).
        ("shortcut sets", verifyShortcutSets),
        // Every Shortcuts row's Reset button shows whole beside either scroller (shortcut_reset_column.swift).
        ("shortcut reset column", verifyShortcutResetColumn),
        // #20: `.kys` import into a new set (kys_import.swift).
        ("kys import", verifyKysImport),
        // #20: the Parameters… sheet's row-to-edit rule (action_parameter_rows.swift).
        ("action parameter rows", verifyActionParameterRows),
        // Edit JSON and Import… on a step key its tool does not declare (action_undeclared_keys.swift).
        ("action undeclared keys", verifyActionUndeclaredKeys),
        // Duplicate Action keeps parameters and bundled files (action_duplicate.swift).
        ("duplicate action", verifyDuplicateAction),
        // What Layer ▸ Lock records replays on any locks (action_lock_steps.swift).
        ("lock steps", verifyLockSteps),
        // A relative step after a command that changes the canvas (action_canvas_steps.swift).
        ("canvas steps", verifyCanvasSteps),
        ("fade sheet", verifyFadeSheets),
        // Image ▸ Mode ▸ Indexed Color… and Bitmap…'s sheets (indexed_bitmap_sheets.swift).
        ("indexed sheet palettes", verifyIndexedSheetPalettes),
        ("indexed sheet preview", verifyIndexedSheetPreview),
        ("indexed sheet remembers settings", verifyIndexedSheetRemembers),
        ("bitmap sheet cell size", verifyBitmapSheetCellSize),
        // Show Clipping at 32 bits, Proof Setup's opening profile and preview, Convert to Profile's
        // opening options, both sheets' heights, the Bits/Channel titles (color_sheets.swift).
        ("float clipping overlay", verifyFloatClippingOverlay),
        ("proof setup opening profile", verifyProofSetupOpeningProfile),
        ("proof setup preview", verifyProofSetupPreview),
        ("convert profile color settings", verifyConvertProfileColorSettings),
        ("color sheet heights", verifyColorSheetHeights),
        ("depth item titles", verifyDepthItemTitles),
        ("curves sheet", verifyCurvesSheets),
        ("curves pencil", verifyCurvesPencil),
        // The Levels dialog's fit, its sliders on the plot's scale, and Fine entry's focus,
        // display and refusals in Levels, Curves and Threshold (ui_levels_dialog.swift).
        ("levels dialog fit", verifyLevelsDialogFit),
        ("levels dialog sliders", verifyLevelsDialogSliders),
        ("fine entry", verifyFineEntry),
        // The adjustment dialogs' Preset row on reopen, the histogram plots' peak and the rows'
        // alignment (ui_adjustment_dialogs.swift); Hue/Saturation's steady layout and hue strip
        // (ui_hue_saturation.swift).
        ("adjustment preset reopen", verifyAdjustmentPresetReopen),
        ("histogram plot peak", verifyHistogramPlotPeak),
        ("adjustment row alignment", verifyAdjustmentRowAlignment),
        // The adjustment sheets' readouts, footnotes, notes and marks (adjustment_readouts.swift).
        ("readout number", verifyReadoutNumber),
        ("signed readout zero", verifySignedReadoutZero),
        ("adjustment footnotes fit", verifyAdjustmentFootnotesFit),
        ("color balance note and ends", verifyColorBalanceNoteAndEnds),
        ("channel mixer note", verifyChannelMixerNote),
        ("selective color marks", verifySelectiveColorMarks),
        ("black and white footnote", verifyBlackAndWhiteFootnote),
        // The Gradient Map dialog's rows, midpoint hint, stop picker and gradient library
        // (gradient_map_sheet.swift).
        ("gradient map rows", verifyGradientMapRows),
        ("gradient map midpoint hint", verifyGradientMapMidpointHint),
        ("gradient map stop picker", verifyGradientMapStopPicker),
        ("gradient map library", verifyGradientMapLibrary),
        // HDR Toning's sheet fit and its log-scale sliders (ui_hdr_toning_sheet.swift).
        ("hdr toning sheet fit", verifyHdrToningSheetFit),
        ("hdr toning slider scale", verifyHdrToningSliderScale),
        ("hue saturation layout", verifyHueSaturationLayout),
        ("hue saturation strip", verifyHueSaturationStrip),
        // #1: the CMYK document's Mode sheet, Channels panel and open routing.
        ("cmyk mode sheet", verifyCmykModeSheet),
        ("cmyk channels panel", verifyCmykChannelsPanel),
        ("cmyk open routing", verifyCmykOpenRouting),
        // #1 phase 2: the picker's C/M/Y/K fields and the Levels/Curves ink channels.
        ("cmyk picker", verifyCmykPicker),
        ("cmyk tone channels", verifyCmykToneChannels),
        ("cmyk hue saturation", verifyCmykHueSaturation),
        // #1: the selection batch's menu items and tools, and Stroke… in ink.
        ("cmyk selection menus", verifyCmykSelectionMenus),
        ("cmyk stroke sheet", verifyCmykStrokeSheet),
        // #1: the channels batch's Select, Channels, Paths and Vector Mask items, the ink-row
        // targets and Quick Mask on CMYK.
        ("cmyk channels menus", verifyCmykChannelsMenus),
        ("cmyk quick mask", verifyCmykQuickMask),
        // #1 phase 4a: groups, clipping, merges, blend modes and Fill on CMYK.
        ("cmyk structure", verifyCmykStructure),
        // #1 styles batch: layer effects in ink and knockout on CMYK.
        ("cmyk layer style", verifyCmykLayerStyle),
        // #1 phase 5: Color Settings, File ▸ New in CMYK, and Levels/Curves' Auto,
        // eyedroppers and presets on ink.
        ("cmyk color settings", verifyCmykColorSettings),
        ("cmyk new document", verifyCmykNewDocument),
        ("cmyk tone auto", verifyCmykToneAuto),
        ("cmyk tone eyedroppers", verifyCmykToneEyedroppers),
        ("cmyk tone presets", verifyCmykTonePresets),
        // #1 phase 4b: geometry menus and tools on CMYK, and one ⌘T session.
        ("cmyk geometry menus", verifyCmykGeometryMenus),
        ("cmyk transform session", verifyCmykTransformSession),
        // #1: the adjustments and filters on CMYK — menus per the take1 table, two sheets.
        ("cmyk adjustment menus", verifyCmykAdjustmentMenus),
        ("cmyk filter menus", verifyCmykFilterMenus),
        ("cmyk channel mixer sheet", verifyCmykChannelMixerSheet),
        ("cmyk gaussian blur sheet", verifyCmykGaussianBlurSheet),
        // #1 phase 4c: copy and paste, Stamp Selected, Merge Group and Duplicate to Document.
        ("cmyk clipboard", verifyCmykClipboard),
        // #1 phase 3: the import report sheet on a layered CMYK PSD and the
        // layered-TIFF chooser on a layered CMYK TIFF.
        ("cmyk psd import report", verifyCmykPsdImportReport),
        // #1's retouch batch: the CMYK retouch tools, Equalize's prompt and menus, and
        // Dodge/Burn's Protect Tones.
        ("cmyk retouch tools", verifyCmykRetouchTools),
        ("cmyk equalize prompt", verifyCmykEqualizePrompt),
        // #1's remaining gaps: one ink plate targeted — its menus and a Fill on Cyan.
        ("cmyk plate menus", verifyCmykPlateMenus),
        ("equalize menus", verifyEqualizeMenus),
        ("dodge protect tones option", verifyDodgeProtectTonesOption),
        // #1's artwork batch: the Type tool and a gradient fill layer's sheet on CMYK.
        ("cmyk type tool", verifyCmykTypeTool),
        ("cmyk fill layer sheet", verifyCmykFillLayerSheet),
        // Edit ▸ Puppet Warp's on-canvas session.
        ("puppet warp", verifyPuppetWarp),
        // v1.x: HDR photos and the EDR canvas; the loop below
        // runs them at DR_EDR_HEADROOM=4 (`edrCases`, ui_hdr.swift).
        ("hdr open choice", verifyHDROpenChoice),
        ("hdr revert keeps rendition", verifyHDRRevertKeepsRendition),
        ("hdr preview toggle", verifyHDRPreviewToggle),
        ("hdr export rows", verifyHDRExportRows),
        // #1: a float window's spot overprint at its own view, and HDR Preview standing down.
        ("float spot view", verifyFloatSpotView),
        ("hdr spot view", verifyHDRSpotView),
        // Edit ▸ Perspective Warp's on-canvas session.
        ("perspective warp", verifyPerspectiveWarp),
        // Layer ▸ Warp…'s sheet, and the two sessions' bars, rail and status
        // (warp_sheet_chrome.swift).
        ("warp sheet preflight", verifyWarpSheetPreflight),
        ("warp sheet nodes and wording", verifyWarpSheetNodes),
        ("mesh warp chrome", verifyMeshWarpChrome),
        // The model store against the loopback server, Settings ▸ Models and the
        // Depth Blur sheet (fixture model store; SKIP without it).
        ("model store licence gate", verifyModelStoreLicenceGate),
        ("model store sha refusal", verifyModelStoreShaRefusal),
        ("model store resume", verifyModelStoreResume),
        ("models pane", verifyModelsPane),
        ("models pane ready size", verifyModelsPaneReadySize),
        ("models intro path", verifyModelsIntroPath),
        ("settings card height", verifySettingsCardHeight),
        ("model catalog release urls", verifyModelCatalogReleaseURLs),
        ("model store legacy id", verifyModelStoreLegacyID),
        ("depth blur sheet", verifyDepthBlurSheet),
        ("depth blur focus controls", verifyDepthBlurFocusControls),
        ("depth blur preview proxy", verifyDepthBlurPreviewProxy),
        // Tilt-Shift's and Lens Blur's displayed proxy, the proxy stage's cancel and Tilt-Shift's
        // band well (tilt_shift_sheet.swift).
        ("display sized proxy", verifyDisplaySizedProxy),
        ("proxy stage cancel", verifyProxyStageCancel),
        ("tilt-shift band well", verifyTiltShiftBandWell),
        // Lens Correction's Auto Scale, typed values and grouped rows (lens_correction_sheet.swift).
        ("lens auto scale", verifyLensAutoScale),
        ("lens typed values", verifyLensTypedValues),
        ("lens sheet groups", verifyLensSheetGroups),
        ("zero centred sliders", verifyZeroCentredSliders),
        // Select ▸ Sky, Person Parts… and the Object Finder (fixture model store;
        // SKIP without it) and the Models pane's five entries.
        ("model selection entries", verifyModelSelectionEntries),
        ("select sky menu", verifySelectSkyMenu),
        ("person parts sheet", verifyPersonPartsSheet),
        ("object finder click", verifyObjectFinderClick),
        // Edit ▸ Sky Replacement…'s sheet (fixture sky model and library; SKIP without them).
        ("sky replacement sheet", verifySkyReplacementSheet),
        // The same sheet without the model: fit, readouts, menu indentation, canvas preview, drag.
        ("sky replacement sheet synthetic", verifySkyReplacementSheetSynthetic),
        // PrecisionGeometryWork's merged-key branch on an Indexed Color document.
        ("indexed background key", verifyIndexedBackgroundKey),
        // The status bar's mode segment on every colour mode and depth.
        ("status mode segment", verifyStatusModeSegment),
        // What the colour modes refuse over MCP, and the Channels footer (mode_refusals.swift).
        ("mode refusals cmyk", verifyCmykModeRefusals),
        ("mode refusals duotone", verifyDuotoneModeRefusals),
        ("mode refusals bitmap", verifyBitmapModeRefusals),
        ("channels footer", verifyChannelsFooter),
        // The History names of agent selection edits and 16-bit adjustment layers
        // (agent_history_names.swift), a Duotone document's handler errors
        // (duotone_wording.swift) and the numbers a tool result writes (result_numbers.swift).
        ("selection history names", verifySelectionHistoryNames),
        ("adjustment history names", verifyAdjustmentHistoryNames),
        ("duotone handler wording", verifyDuotoneHandlerWording),
        ("agent result numbers", verifyAgentResultNumbers),
        // The status bar's tool segment names the key as "Name (K)".
        ("status tool key", verifyStatusToolKey),
        // The output pop-up's label, the no-source hint and the source overlay's strength
        // (retouch_feedback.swift).
        ("output option labels", verifyOutputOptionLabels),
        ("clone source hint", verifyCloneSourceHint),
        ("source overlay opacity", verifySourceOverlayOpacity),
        // get_precision's mode and the summary's precision on every colour mode and depth.
        ("precision reply modes", verifyPrecisionReplyModes),
        // Image ▸ Apply Image…'s Scale and Offset typed without Return and applied.
        ("apply image typed scale", verifyApplyImageTypedScale),
        // Previews during a stream of requests (preview_drags.swift; at 16 and 32 bits,
        // precision_preview_drags.swift), previews kept through Apply and a new layer's row at
        // the sheet's dismissal (preview_through_apply.swift), and the sheet card's title and
        // height (sheet_chrome.swift).
        ("preview renderer throttle", verifyPreviewRendererThrottle),
        ("adjustment preview drag", verifyAdjustmentPreviewDrag),
        ("staged preview drag", verifyStagedPreviewDrag),
        ("precision adjustment drag", verifyPrecisionAdjustmentDrag),
        ("adjustment layer row at dismiss", verifyAdjustmentLayerRowAtDismiss),
        ("view exposure drag", verifyViewExposureDrag),
        ("preview kept through apply", verifyPreviewKeptThroughApply),
        ("sheet window titles", verifySheetWindowTitles),
        ("sheet hugs content", verifySheetHugsContent),
        // Liquify's options column stays packed at the preview's top (liquify_options_layout.swift).
        ("liquify options layout", verifyLiquifyOptionsLayout),
        // The opening zoom, Fit beside the zoom pill, the ladder, the rulers' toggle and their ink (view_framing.swift).
        ("opening fit after frame change", verifyOpeningFitAfterFrameChange),
        ("fit clears zoom pill", verifyFitClearsZoomPill),
        ("zoom ladder steps", verifyZoomLadderSteps),
        ("rulers toggle keeps canvas", verifyRulersToggleKeepsCanvas),
        ("ruler label ink", verifyRulerLabelInk),
        // The Layer Style sheet's fit and re-fit (layer_style_fit.swift), and the Styles,
        // Snapshots and Layer Comps panels' widths, captions, first frame and swatch scale
        // (panel_layout.swift).
        ("layer style sheet fit", verifyLayerStyleSheetFit),
        ("layer style sheet refit", verifyLayerStyleSheetRefit),
        // Bevel & Emboss's "Anti-aliased" boxes in full while the pane scrolls (layer_style_contour_fit.swift).
        ("layer style contour fit", verifyLayerStyleContourFit),
        ("styles panel first show", verifyStylesPanelFirstShow),
        ("styles panel captions", verifyStylesPanelCaptions),
        ("style swatch scale", verifyStyleSwatchScale),
        ("panel minimum widths", verifyPanelMinimumWidths),
        // History, Snapshots and Layer Comps: placement, undone rows, New… selection (document_panels.swift).
        ("document panels placement", verifyDocumentPanelsPlacement),
        ("history undone rows", verifyHistoryUndoneRows),
        ("snapshots new selects", verifySnapshotsNewSelects),
        ("layer comps new selects", verifyLayerCompsNewSelects),
        ("memory lines binary units", verifyMemoryLinesBinaryUnits),
        ("layer comps sheet", verifyLayerCompsSheet),
        // Typed values take effect when editing ends (field_commits.swift).
        ("color range end editing", verifyColorRangeEndEditing),
        ("transform selection end editing", verifyTransformSelectionEndEditing),
        ("select and mask end editing", verifySelectAndMaskEndEditing),
        ("color picker hex live", verifyColorPickerHexLive),
        ("navigator percent return", verifyNavigatorPercentReturn),
        ("contact sheet end editing", verifyContactSheetEndEditing),
        // Actions rows and Repeat Last name a step by its command (step_titles.swift).
        ("step titles", verifyStepTitles),
        // Default names of new groups, adjustment and fill layers and their recorded replay
        // (layer_default_names.swift); the Layers panel's count, Fill kind and filter row
        // (layers_panel_filter.swift).
        ("layer default names", verifyLayerDefaultNames),
        ("layers panel count", verifyLayersPanelCount),
        ("layers panel fill kind", verifyLayersPanelFillKind),
        ("layers panel filter row", verifyLayersPanelFilterRow),
        // The Layers panel's header rows, its Fill row and Fill scrub at 8 bits and typed
        // (layers_panel_header.swift); a row's lock badge, its click and its menu
        // (layers_panel_locks.swift).
        ("layers panel header rows", verifyLayersPanelHeaderRows),
        ("layers panel fill row", verifyLayersPanelFillRow),
        ("layers panel fill scrub 8", verifyLayersPanelFillScrub8),
        ("layers panel fill scrub typed", verifyLayersPanelFillScrubTyped),
        ("layers panel opacity scrub cache", verifyLayersPanelScrubCache),
        ("layers panel typed scrub cache", verifyLayersPanelTypedScrubCache),
        ("layers panel lock badge", verifyLayersPanelLockBadge),
        // Edit ▸ Clear records erase_selection; the neural filters' paths say Filters ▸
        // (erase_selection.swift).
        ("erase selection record", verifyEraseSelectionRecord),
        // Color Range's layout, coverage preview and sample removal (color_range_sheet.swift);
        // the canvas checkerboard at fractional zooms (canvas_checkerboard.swift).
        ("color range layout", verifyColorRangeLayout),
        ("color range preview", verifyColorRangePreview),
        ("color range remove sample", verifyColorRangeRemoveSample),
        ("canvas checkerboard seams", verifyCanvasCheckerboardSeams),
        // The Command Palette's empty list, ranking, shared titles, pointer and recent commands
        // (command_palette.swift); the Navigator's thumbnail height and view box
        // (navigator_layout.swift).
        ("palette empty query", verifyPaletteEmptyQuery),
        ("palette ranking", verifyPaletteRanking),
        ("palette duplicate titles", verifyPaletteDuplicateTitles),
        ("palette repeated command", verifyPaletteRepeatedCommand),
        ("palette pointer", verifyPalettePointer),
        ("palette recents", verifyPaletteRecents),
        ("navigator aspect layout", verifyNavigatorAspectLayout),
        ("navigator view box", verifyNavigatorViewBox),
        // Canvas Size's labelled anchor cells, footnote and Relative mode (canvas_size_sheet.swift).
        ("canvas size sheet", verifyCanvasSizeSheet),
        ("canvas size color", verifyCanvasSizeColor),
        // Duotone Options' column headings (duotone_sheet.swift) and Image Size's refusal line
        // (image_size_sheet.swift).
        ("duotone ink columns", verifyDuotoneInkColumns),
        ("image size message fits", verifyImageSizeMessageFits),
        // Colour wells open the Color Picker; Color Table's preview and entries; the gamut label (picker_wells.swift).
        ("picker wells", verifyPickerWells),
        ("color table preview", verifyColorTablePreview),
        ("color table entries", verifyColorTableEntries),
        ("picker gamut label", verifyPickerGamutLabel),
        // The demo driver's timed wait, steps[N] messages and front-window rows, and the text
        // assistance a styled field turns off (demo_driver.swift).
        ("demo timed wait", verifyDemoTimedWait),
        ("demo step messages", verifyDemoStepMessages),
        ("demo front windows", verifyDemoFrontWindows),
        ("field text assistance", verifyFieldTextAssistance),
        // View ▸ Dim Outside Selection and Select ▸ Quick Mask Options… (selection_washes.swift).
        ("selection wash toggle", verifySelectionWashToggle),
        ("quick mask tint options", verifyQuickMaskTintOptions),
        ("quick mask tint strokes", verifyQuickMaskTintStrokes),
        ("view wash items validate", verifyViewWashItemsValidate),
        // The PSD open notice's per-file lines and its general-limits disclosure (psd_notice_disclosure.swift).
        ("psd notice disclosure", verifyPSDNoticeDisclosure),
        // A Duotone PSD's notice and title name a Duotone document (duotone_psd_notice.swift).
        ("duotone psd notice", verifyDuotonePSDNotice),
        // Lens Correction's Auto match on a saved channel at the canvas, sheet and MCP alike (lens_channel_frame.swift).
        ("lens channel frame", verifyLensChannelFrame),
        // A Remove stroke joins the strokes a refused job gives back, never past 64 (remove_given_back.swift).
        ("remove given back", verifyRemoveGivenBack),
        // Sheet headings in title case, checkbox labels in sentence style (sheet_text_case.swift).
        ("sheet text case", verifySheetTextCase),
        // Channel Options' Apply takes a Name and an Opacity still being edited (channel_options_commit.swift).
        ("channel options typed values", verifyChannelOptionsTypedValues),
        // A HistogramLoader read's preview reservation leaves the registry once the read
        // returns, while the loader lives on (reservation_lifetime.swift).
        ("histogram loader releases reads", verifyHistogramLoaderReleasesReads),
    ]
    // Opt-in measurements: run only when named in DR_JOBS_PROBE_CASES.
    let measurements: [(String, () throws -> Void)] = [
        ("slider preview latency", verifySliderPreviewLatency),
        // 45 MP filters complete and cancel at 8 and 16 bits; needs
        // DR_WORKING_LIMIT_BYTES=8589934592.
        ("large filter jobs", verifyLargeFilterJobs),
        // The Develop Local video's steps on a 48 MP RAW; needs DR_JOBS_PROBE_LARGE_RAW and
        // DR_WORKING_LIMIT_BYTES=8589934592 (ui_develop_memory.swift).
        ("develop large brush", verifyDevelopLargeBrush),
    ]
    // DR_JOBS_PROBE_CASES: comma-separated exact case names (unset or empty
    // runs every case); an unknown name fails before any case runs.
    // DR_JOBS_PROBE_REPEAT: run the selected list that many times (default 1).
    let environment = ProcessInfo.processInfo.environment
    let wanted = (environment["DR_JOBS_PROBE_CASES"] ?? "")
        .split(separator: ",")
        .map { $0.trimmingCharacters(in: .whitespaces) }
        .filter { !$0.isEmpty }
    let unknown = wanted.filter { name in !(checks + measurements).contains { $0.0 == name } }
    guard unknown.isEmpty else {
        fputs("FAIL: DR_JOBS_PROBE_CASES names no case: \(unknown.joined(separator: ", "))\n",
              stderr)
        exit(1)
    }
    let selected = wanted.isEmpty ? checks : (checks + measurements).filter { wanted.contains($0.0) }
    let repeatText = environment["DR_JOBS_PROBE_REPEAT"] ?? ""
    guard let repeats = repeatText.isEmpty ? 1 : Int(repeatText), repeats > 0 else {
        fputs("FAIL: DR_JOBS_PROBE_REPEAT is not a positive integer: \(repeatText)\n", stderr)
        exit(1)
    }
    // The screen headroom each case sees: the EDR cases engage HDR
    // Preview at 4 even on an SDR Mac; every other case runs at 1, so HDR
    // Preview (on by default) never fills a float window's proof slot on an
    // EDR screen. `EDRDisplay` reads the variable on every call.
    let edrCases: Set<String> = [
        "hdr open choice", "hdr revert keeps rendition", "hdr preview toggle", "hdr export rows",
        "hdr spot view",
    ]
    var failures = 0
    for _ in 0..<repeats {
        for (name, check) in selected {
            setenv(EDRDisplay.headroomOverrideVariable, edrCases.contains(name) ? "4" : "1", 1)
            let entry = SelectionWorkBudget.scratchBytes
            // Top-level code has no pool of its own, so what a case
            // autoreleases (and any preview reservation it keeps) is drained here.
            do { try autoreleasepool { try check() } }
            catch {
                fputs("FAIL [\(name)]: \(error)\n", stderr)
                failures += 1
                DocumentJobs.active?.control.cancel()
                try? pumpUntil({ DocumentJobs.active == nil })
            }
            if !previewRegistryDrained(after: name, entry: entry) { failures += 1 }
        }
    }
    Clipboard.releasePrivatePasteboard()
    exit(failures == 0 ? 0 : 1)
} catch {
    fputs("FAIL: \(error)\n", stderr)
    Clipboard.releasePrivatePasteboard()
    exit(1)
}
