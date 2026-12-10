import AppKit

// Edit ▸ Fill… in Quick Mask previewed on the rubylith (QuickMaskFillPreview.swift, the canvas's
// `quickMaskPreviewCoverage`), run off screen:
//
// "quick mask fill preview": at 8 bits (byte coverage) and 16 bits (native u16 coverage), an ellipse
//   in Quick Mask, Fill… opened on 50% Gray, Normal, 50 % lands a preview coverage equal to the
//   probe's own `QuickMaskFill` result on the opened coverage, with the selection history and
//   History untouched and the canvas drawn differently; Black lands a different coverage, and
//   Apply leaves one "Fill" step recorded as `fill_selection` `target: "quick_mask"`, no preview,
//   and the last preview as the Quick Mask. At 8 bits first the canvas seam redraws on assignment,
//   Cancel after a landing clears the preview, and a Cancel sent right after a change leaves none
//   once the preview's reservations have drained.

/// Fill… opened on Contents 50% Gray, Normal, 50 %.
private func qmfOptions() -> FillDialogOptions {
    var options = FillDialogOptions()
    options.contents = FillContents.gray50.rawValue
    options.blendMode = "Normal"
    options.opacity = 50
    return options
}

/// The canvas as `cacheDisplay` draws it, as raw bitmap bytes.
private func qmfSnapshot(_ canvas: ImageCanvasView) -> [UInt8]? {
    guard let rep = canvas.bitmapImageRepForCachingDisplay(in: canvas.bounds) else { return nil }
    canvas.cacheDisplay(in: canvas.bounds, to: rep)
    guard let data = rep.bitmapData else { return nil }
    return Array(UnsafeBufferPointer(start: data, count: rep.bytesPerRow * rep.pixelsHigh))
}

/// The preview coverage once one lands that is not `other`; throws naming `what` when none does.
private func qmfLanded(_ canvas: ImageCanvasView, other: [UInt8]?, _ tag: String,
                       _ what: String) throws -> [UInt8] {
    do {
        try pumpUntil({
            canvas.quickMaskPreviewCoverage != nil && canvas.quickMaskPreviewCoverage != other
        }, seconds: 20)
    } catch {
        throw ProbeFailure(description: "\(tag) \(what): no preview coverage landed")
    }
    guard let coverage = canvas.quickMaskPreviewCoverage else {
        throw ProbeFailure(description: "\(tag) \(what): the preview coverage went away")
    }
    return coverage
}

func verifyQuickMaskFillPreview() throws {
    let store = ToolOptionsStore.shared
    let saved = store.fillDialog
    defer { store.fillDialog = saved }
    var failures: [String] = []
    for name in ["8", "16"] {
        store.fillDialog = qmfOptions()
        do { try verifyQuickMaskFillPreviewRow(name) } catch { failures.append(String(describing: error)) }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: Fill… in Quick Mask previews on the rubylith at 8 bits (bytes) and 16 bits "
          + "(native): the preview is QuickMaskFill's own result, writes nothing and redraws the "
          + "canvas, Black lands another, Apply leaves one recorded Fill step equal to the last "
          + "preview, and Cancel, even right after a change, leaves no preview")
}

private func verifyQuickMaskFillPreviewRow(_ name: String) throws {
    let tag = "[quick mask fill preview \(name)]"
    let document = name == "16" ? try precisionFixture(width: 160, height: 120)
        : try fixture(width: 160, height: 120)
    let controller = try editor(document)
    defer { flpClose(controller, document) }
    let canvas: ImageCanvasView = controller.canvas
    guard let doc = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
    let (width, height) = (doc.width, doc.height)
    document.setCanvasSelection(CanvasSelection(
        shape: .ellipse(CGRect(x: 30, y: 20, width: 90, height: 70)), canvasWidth: width,
        canvasHeight: height))
    controller.toggleQuickMask(nil)
    try require(document.quickMaskActive, "\(tag) Quick Mask is on")
    document.undoManager?.removeAllActions()
    try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil }, seconds: 30)

    // The probe's own fill of the opened coverage: Apply's colour, mode, opacity and depth.
    let space = document.nsColorSpace
    func expected(_ contents: FillContents) throws -> [UInt8] {
        guard let authored = contents.color(foreground: .black, background: .white, custom: nil,
                                            in: space),
              let color = ColorProfile.quantized(authored, in: space) else {
            throw ProbeFailure(description: "\(tag) no \(contents.title) colour")
        }
        let fill = try QuickMaskFill(color: color, mode: DR_BLEND_NORMAL, opacity: 0.5)
        if name == "16" {
            let samples = try fill.applyingNative(
                to: document.canvasSelection?.maskSamples16(), width: width, height: height,
                space: space)
            return CanvasSelection(shape: .mask16(samples), canvasWidth: width,
                                   canvasHeight: height)?.maskBytes()
                ?? [UInt8](repeating: 0, count: width * height)
        }
        return try fill.applying(to: document.canvasSelection?.maskBytes(), width: width,
                                 height: height, space: space)
    }
    let gray = try expected(.gray50)
    let blackFill = try expected(.black)
    let opened = document.selectionHistory
    let entries = document.history.entries.count
    func open() throws -> NSViewController {
        try dialogsPresent(controller, FillSheetController.self, tag) { controller.fillSelection(nil) }
    }
    func contents(_ sheet: NSViewController, _ choice: FillContents) throws {
        let popup = try uiControl(sheet.view, id: "fill-contents", as: NSPopUpButton.self)
        popup.selectItem(withTitle: choice.title)
        try uiSend(popup, "\(tag) Contents")
    }

    if name == "8" {
        // The seam: an assigned coverage marks the canvas for display. The window is drawn up to
        // date first, twice (the first pass may lay out and dirty it again). Read on the window:
        // `NSView.needsDisplay` does not read back here, even a value just set.
        canvas.window?.displayIfNeeded()
        canvas.window?.displayIfNeeded()
        let clean = canvas.window?.viewsNeedDisplay == false
        canvas.quickMaskPreviewCoverage = [UInt8](repeating: 128, count: width * height)
        let redraws = canvas.window?.viewsNeedDisplay == true
        canvas.quickMaskPreviewCoverage = nil
        try require(clean && redraws, "\(tag) an assigned preview coverage marks the canvas for "
                    + "display: clean before \(clean), marked after \(redraws)")

        // Cancel after a landing clears the preview and writes nothing.
        var sheet = try open()
        _ = try qmfLanded(canvas, other: nil, tag, "the first fill before Cancel")
        try dialogsDismiss(sheet, tag)
        try require(canvas.quickMaskPreviewCoverage == nil, "\(tag) Cancel clears the preview")
        try require(document.selectionHistory == opened && document.history.entries.count == entries,
                    "\(tag) Cancel leaves the Quick Mask and History as they were")

        // A Cancel sent right after a change: nothing in flight lands after it.
        let entry = SelectionWorkBudget.scratchBytes
        sheet = try open()
        try contents(sheet, .white)
        try dialogsDismiss(sheet, tag)
        try pumpUntil({ SelectionWorkBudget.scratchBytes <= entry }, seconds: 30)
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        try require(canvas.quickMaskPreviewCoverage == nil,
                    "\(tag) a Cancel right after a change leaves no preview once its work drains")
    }

    let before = qmfSnapshot(canvas)
    let sheet = try open()
    let first = try qmfLanded(canvas, other: nil, tag, "50% Gray")
    try require(first == gray, "\(tag) the preview is QuickMaskFill's own result on the opened coverage")
    try require(document.selectionHistory == opened && document.history.entries.count == entries,
                "\(tag) the open dialog wrote nothing")
    let drawn = qmfSnapshot(canvas)
    try require(before != nil && drawn != nil && before != drawn,
                "\(tag) the canvas draws the preview: before \(before?.count ?? -1) B, after "
                    + "\(drawn?.count ?? -1) B")
    try contents(sheet, .black)
    let black = try qmfLanded(canvas, other: first, tag, "Black")
    try require(black == blackFill, "\(tag) Black's preview is QuickMaskFill's result")
    let steps = try uiRecorded { try flpApply(sheet, document, "fill-apply", tag) }
    try require(document.history.entries.count == entries + 1
                    && document.undoManager?.undoActionName == "Fill",
                "\(tag) Apply leaves one Fill step: \(document.history.entries.count - entries) "
                    + "steps, \(document.undoManager?.undoActionName ?? "-"): \(uiAlerts())")
    let fills = steps.filter { $0.tool == "fill_selection" }
    try require(steps.count == 1 && fills.first?.arguments["target"] as? String == "quick_mask",
                "\(tag) Apply records one fill_selection pinned to quick_mask: "
                    + "\(steps.map { "\($0.tool) \($0.arguments)" })")
    try require(canvas.quickMaskPreviewCoverage == nil && document.quickMaskActive,
                "\(tag) Apply leaves no preview, in Quick Mask")
    try require(document.canvasSelection?.maskBytes() == black,
                "\(tag) Apply's Quick Mask is the last preview")
}
