import AppKit

// "fade sheet" (v1, `designs/v1-shortcuts-fade.md`): Edit ▸ Fade… through its own item and sheet
// at 8 and 16 bits — after Image ▸ Adjustments ▸ Invert the item validates titled "Fade Invert…",
// at 16 bits a sheet cancelled with its Opacity field still editing, still held, keeps no preview
// reservation and leaves the Invert step, the sheet at 30 % previews with the document untouched,
// 50 typed into the Opacity field without Return is what Apply fades at, Apply is ONE "Fade
// Invert" step in place of "Invert" (the history keeps its entry count) recorded as `fade`, the
// closed sheet, still held, keeps no preview reservation, and one undo restores the original; a
// selection change makes the item unavailable. At 32 bits the Mode popup lists only the modes a
// float document admits (no Screen).

/// The Fade sheet `showFade(_:)` just presented on `controller`.
private func fadeSheet(_ controller: EditorViewController, _ tag: String) throws
    -> FadeSheetController {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    controller.showFade(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? FadeSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Fade sheet") }
    return sheet
}

/// Cancel with the Opacity field still editing: the field ends editing as the sheet closes and
/// sends its action, so the closed sheet, while something still holds it, must keep no preview
/// reservation (a 16-bit preview reserves scratch; an 8-bit one reserves nothing). The canvas
/// keeps no preview and the document keeps its step.
private func verifyFadeCancel(_ controller: EditorViewController, _ document: ImageDocument,
                              _ tag: String) throws {
    let canvas: ImageCanvasView = controller.canvas
    let before = document.doc, entries = document.history.entries.count
    let reserved = SelectionWorkBudget.scratchBytes
    let sheet = try fadeSheet(controller, tag)
    try withExtendedLifetime(sheet) {
        let slider = try uiControl(sheet.view, id: "fade.opacity", as: NSSlider.self)
        slider.doubleValue = 30
        try uiSend(slider, "\(tag) Cancel: the Opacity slider")
        try pumpUntil({ canvas.previewImage != nil }, seconds: 60)
        let field = try uiControl(sheet.view, id: "fade.opacity.field", as: NSTextField.self)
        if field.currentEditor() == nil { _ = sheet.view.window?.makeFirstResponder(field) }
        try require(field.currentEditor() != nil, "\(tag) Cancel: the Opacity field is being edited")
        guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
            throw ProbeFailure(description: "\(tag) no Cancel button")
        }
        try uiSend(cancel, "\(tag) Cancel")
        try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
        do {
            try pumpUntil({ SelectionWorkBudget.scratchBytes <= reserved }, seconds: 10)
        } catch {
            let left = SelectionWorkBudget.scratchBytes
            throw ProbeFailure(description: "\(tag) the cancelled sheet still holds "
                + "\(left > reserved ? left - reserved : 0) B of preview reservations")
        }
    }
    try require(canvas.previewImage == nil, "\(tag) Cancel leaves no preview")
    try require(document.doc === before && document.history.entries.count == entries
                && document.undoManager?.undoActionName == "Invert",
                "\(tag) Cancel leaves the Invert step: \(document.history.entries.map(\.name))")
    print("PASS: \(tag) Cancel with the Opacity field editing keeps no preview reservation")
}

/// The Edit ▸ Fade… item as the editor validates it: (enabled, title).
private func fadeItem(_ controller: EditorViewController) -> (Bool, String) {
    let item = NSMenuItem(title: "Fade…", action: #selector(EditorViewController.showFade(_:)),
                          keyEquivalent: "")
    let enabled = controller.validateUserInterfaceItem(item)
    return (enabled, item.title)
}

private func verifyFadeSheet(depth: Int) throws {
    let tag = "[fade sheet \(depth)-bit]"
    let document = depth == 8
        ? try fixture(width: 160, height: 120) : try precisionFixture(width: 160, height: 120)
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        document.close()
    }
    let controller = try editor(document)
    let canvas: ImageCanvasView = controller.canvas
    guard let base = document.doc, base.isHighDepth == (depth == 16) else {
        throw ProbeFailure(description: "\(tag) the fixture's depth")
    }
    try require(!fadeItem(controller).0 && fadeItem(controller).1 == "Fade…",
                "\(tag) nothing to fade on a fresh document: \(fadeItem(controller))")

    // Image ▸ Adjustments ▸ Invert, through its own action.
    controller.applyInvert(nil)
    try pumpUntil({ document.doc !== base && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 60)
    guard let inverted = document.doc else { throw ProbeFailure(description: "\(tag) no result") }
    try require(document.undoManager?.undoActionName == "Invert", "\(tag) one Invert step")
    let (enabled, title) = fadeItem(controller)
    try require(enabled && title == "Fade Invert…", "\(tag) the item after Invert: \(enabled) \(title)")
    let entries = document.history.entries.count
    if depth == 16 { try verifyFadeCancel(controller, document, tag) }

    let reserved = SelectionWorkBudget.scratchBytes
    var opened: FadeSheetController?
    let recorded = try uiRecorded {
        let sheet = try fadeSheet(controller, tag)
        opened = sheet
        let slider = try uiControl(sheet.view, id: "fade.opacity", as: NSSlider.self)
        try require(slider.doubleValue == 100, "\(tag) Opacity opens at 100: \(slider.doubleValue)")
        slider.doubleValue = 30
        try uiSend(slider, "\(tag) the Opacity slider")
        try pumpUntil({ canvas.previewImage != nil }, seconds: 60)
        try require(document.doc === inverted && document.history.entries.count == entries,
                    "\(tag) the preview leaves the document untouched")
        // 50 typed into the focused Opacity field, no Return: the slider still holds 30.
        let field = try uiControl(sheet.view, id: "fade.opacity.field", as: NSTextField.self)
        guard let window = sheet.view.window, window.makeFirstResponder(field),
              let typing = field.currentEditor() as? NSTextView else {
            throw ProbeFailure(description: "\(tag) the Opacity field is not being edited")
        }
        typing.selectAll(nil)
        typing.insertText("50", replacementRange: NSRange(location: NSNotFound, length: 0))
        try require(slider.doubleValue == 30, "\(tag) typing alone moved the slider to \(slider.doubleValue)")
        guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
            throw ProbeFailure(description: "\(tag) no Apply button")
        }
        try uiSend(apply, "\(tag) Apply")
        try pumpUntil({ document.doc !== inverted && sheet.view.window?.isVisible != true
                        && !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 60)
    }
    // The closed sheet, while something still holds it, keeps no preview reservation: Apply
    // ends the Opacity field's editing before `closePreview()`, which releases the preview that
    // edit requested.
    try withExtendedLifetime(opened) {
        do {
            try pumpUntil({ SelectionWorkBudget.scratchBytes <= reserved }, seconds: 10)
        } catch {
            let left = SelectionWorkBudget.scratchBytes
            throw ProbeFailure(description: "\(tag) the closed sheet still holds "
                + "\(left > reserved ? left - reserved : 0) B of preview reservations")
        }
    }
    try require(canvas.previewImage == nil, "\(tag) Apply leaves no preview")
    let applied = recorded.first?.arguments["opacity"] as? Double
    try require(applied == 0.5, "\(tag) Apply fades at the 50 typed without Return: recorded "
                + "\(applied.map { String($0) } ?? "nothing")")
    try require(document.history.entries.count == entries
                && document.undoManager?.undoActionName == "Fade Invert",
                "\(tag) one \"Fade Invert\" step in place of Invert: "
                + "\(document.history.entries.map(\.name))")
    try require(!document.history.entries.contains { $0.name == "Invert" },
                "\(tag) the Invert step was replaced: \(document.history.entries.map(\.name))")
    try require(recorded.map(\.tool) == ["fade"]
                && (recorded.first?.arguments["opacity"] as? Double) == 0.5
                && (recorded.first?.arguments["mode"] as? String) == "Normal",
                "\(tag) the recorded step: \(recorded.map { "\($0.tool) \($0.arguments)" })")
    // Halfway between a sample and its inverse is mid-grey: every byte of the
    // 8-bit layer lands within one code of 127.5.
    if depth == 8, let pixels = document.doc?.layerPixels(0) {
        var worst = 0.0
        for i in stride(from: 0, to: pixels.count, by: 4) {
            for c in 0..<3 { worst = max(worst, abs(Double(pixels[i + c]) - 127.5)) }
        }
        try require(worst <= 1.0, "\(tag) the 50 % fade of Invert is mid-grey: worst \(worst)")
    }
    try require(!fadeItem(controller).0, "\(tag) a Fade is not itself fadeable")
    document.undoManager?.undo()
    try require(document.doc === base, "\(tag) one undo restores the original")

    // A selection change makes the item unavailable.
    controller.applyInvert(nil)
    try pumpUntil({ document.doc !== base && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 60)
    try require(fadeItem(controller).0, "\(tag) the second Invert is fadeable")
    _ = try select(document, side: 40)
    try require(!fadeItem(controller).0, "\(tag) a selection change makes Fade unavailable")
    print("PASS: \(tag) Fade Invert previews, applies at the 50 % typed without Return, "
          + "replaces the step, records `fade` and undoes")
}

/// At 32 bits the Mode popup offers only what a float document admits.
private func verifyFadeSheetFloat() throws {
    let tag = "[fade sheet 32-bit]"
    let document = try floatFixture()
    defer { document.close() }
    let controller = try editor(document)
    guard let doc = document.doc, doc.isFloat else {
        throw ProbeFailure(description: "\(tag) the fixture is not a float document")
    }
    // The candidate a float filter leaves, installed directly: the popup is
    // the case's subject, not the filter.
    let candidate = FadeCandidate(
        name: "Gaussian Blur", kind: .region, layer: 0, before: doc, after: doc,
        selection: document.selectionHistory, layerSelection: document.layerSelection,
        historyID: document.history.currentID)
    let sheet = FadeSheetController(editor: controller, candidate: candidate)
    _ = sheet.view
    let popup = try uiControl(sheet.view, id: "fade.mode", as: NSPopUpButton.self)
    let titles = popup.itemArray.filter { !$0.isSeparatorItem }.map(\.title)
    try require(!titles.contains("Screen") && titles.contains("Multiply")
                && titles.contains("Normal") && popup.titleOfSelectedItem == "Normal",
                "\(tag) the float modes: \(titles)")
    try require(titles.count == NativeLayerBlending.floatModes.count,
                "\(tag) every admitted mode and no other: \(titles)")
    print("PASS: \(tag) the Mode popup lists the \(titles.count) float modes, Screen omitted")
}

func verifyFadeSheets() throws {
    try verifyFadeSheet(depth: 8)
    try verifyFadeSheet(depth: 16)
    try verifyFadeSheetFloat()
}
