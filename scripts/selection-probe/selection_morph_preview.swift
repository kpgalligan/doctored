import AppKit

// "selection morph preview": Feather… and Select ▸ Modify ▸ Contract… show their result on the
// canvas while their sheet is open, with the document's selection, History and Undo untouched;
// Cancel leaves the document as it was and the canvas showing its selection; Apply commits the
// previewed coverage as one named History step that one Undo reverses. At 16 bits Feather…'s
// native sheet does the same for a radius typed into its field and left being edited, and the
// canvas and the commit keep the u16 samples. The sheets are opened through the editor's own
// actions and their controls found by type, title or identifier, so the file names no product API
// made for it. Every failed check is collected, so one run names them all.

/// A run's failed checks, collected so one run names every one of them.
private final class MorphFindings {
    private var failures: [String] = []

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else { throw ProbeFailure(description: failures.joined(separator: " ;; ")) }
    }
}

/// The sheet `open` presents on `controller`, once its window is up.
private func morphOpen(_ controller: EditorViewController, _ what: String,
                       _ open: () -> Void) throws -> NSViewController {
    try pumpUntil({ controller.view.window?.attachedSheet == nil },
                  message: "\(what): the previous sheet to detach")
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    open()
    let opened = {
        (controller.presentedViewControllers ?? []).last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window != nil }, message: "\(what) presentation")
    guard let sheet = opened() else { throw ProbeFailure(description: "\(what): no sheet opened") }
    sheet.view.window?.animationBehavior = .none
    return sheet
}

/// Pumps until `condition` holds with no preview reservation left, up to 5 s; whether it did.
private func morphSettles(_ condition: () -> Bool) -> Bool {
    (try? pumpUntil({ SelectionWorkBudget.scratchBytes == 0 && condition() })) != nil
}

/// Ends a sub-step: every preview reservation released, no background work, the sheet detached.
private func morphSettled(_ controller: EditorViewController, _ what: String) throws {
    try pumpUntil({
        SelectionWorkBudget.scratchBytes == 0 && !BackgroundWork.occupied
            && controller.view.window?.attachedSheet == nil
    }, message: "\(what): the reservations to release and the sheet to detach")
}

private func morphButton(_ sheet: NSViewController, _ title: String, _ what: String) throws -> NSButton {
    guard let button = allViews(sheet.view).compactMap({ $0 as? NSButton })
        .first(where: { $0.title == title }) else {
        throw ProbeFailure(description: "\(what): the sheet has no \(title) button")
    }
    return button
}

private func morphSlider(_ sheet: NSViewController, _ what: String) throws -> NSSlider {
    guard let slider = allViews(sheet.view).compactMap({ $0 as? NSSlider }).first else {
        throw ProbeFailure(description: "\(what): the sheet has no slider")
    }
    return slider
}

/// Types `text` over the whole of `field`'s value in its field editor and leaves it being edited.
private func morphType(_ field: NSTextField, _ text: String, _ what: String) throws {
    guard let window = field.window else { throw ProbeFailure(description: "\(what): the field is in no window") }
    if field.currentEditor() == nil {
        try require(window.makeFirstResponder(field), "\(what): the field takes the keyboard")
    }
    guard let editor = field.currentEditor() as? NSTextView else {
        throw ProbeFailure(description: "\(what): the field has no field editor")
    }
    editor.selectAll(nil)
    editor.insertText(text, replacementRange: editor.selectedRange())
    try require(field.currentEditor() != nil, "\(what): the field is still being edited after typing \"\(text)\"")
}

/// The History step at the cursor, and the cursor.
private func morphStep(_ document: ImageDocument) -> (cursor: Int, name: String?) {
    let history = document.history
    let cursor = history.cursor
    return (cursor, history.entries.indices.contains(cursor) ? history.entries[cursor].name : nil)
}

/// One byte sheet over `document`'s selection: opened at its 4 px default, moved to `value` with
/// its slider, cancelled, reopened at `value` and applied, then undone.
private func verifyByteMorph(_ findings: MorphFindings, _ document: ImageDocument, _ what: String,
                             history name: String, value: Double, open: (EditorViewController) -> Void,
                             expected transform: (CanvasSelection, Double) -> CanvasSelection?) throws {
    let controller = try editor(document)
    let canvas = controller.canvas
    guard let original = document.canvasSelection else {
        throw ProbeFailure(description: "\(what): the fixture has no selection")
    }
    let state = document.selectionHistory, step = morphStep(document)
    let count = document.history.entries.count, canUndo = document.undoManager?.canUndo == true
    let opening = transform(original, pow(10, log10(4.0)))?.maskBytes()
    let chosen = transform(original, pow(10, log10(value)))?.maskBytes()
    try require(opening != nil && chosen != nil && opening != original.maskBytes() && chosen != opening,
                "\(what): the 4 px and \(value) px results differ from the selection and from each other")
    func untouched() -> Bool {
        document.selectionHistory == state && document.history.entries.count == count
            && (document.undoManager?.canUndo == true) == canUndo
    }

    let sheet = try morphOpen(controller, what) { open(controller) }
    findings.check(morphSettles({ canvas.selection?.maskBytes() == opening }),
                   "\(what): the canvas does not show the 4 px result while the sheet opens")
    let slider = try morphSlider(sheet, what)
    slider.doubleValue = log10(value)
    _ = slider.sendAction(slider.action, to: slider.target)
    findings.check(morphSettles({ canvas.selection?.maskBytes() == chosen }),
                   "\(what): the canvas does not show the \(value) px result byte for byte with the slider there")
    findings.check(untouched(), "\(what): the preview changed the document's selection, History or Undo")
    try morphButton(sheet, "Cancel", what).performClick(nil)
    try morphSettled(controller, "\(what) Cancel")
    findings.check(untouched(), "\(what): Cancel changed the document's selection, History or Undo")
    findings.check(SelectionHistoryState.equivalent(canvas.selection, original),
                   "\(what): after Cancel the canvas does not show the document's selection")

    let again = try morphOpen(controller, "\(what) again") { open(controller) }
    let moved = try morphSlider(again, what)
    moved.doubleValue = log10(value)
    _ = moved.sendAction(moved.action, to: moved.target)
    try morphButton(again, "Apply", what).performClick(nil)
    try morphSettled(controller, "\(what) Apply")
    let applied = morphStep(document)
    findings.check(document.canvasSelection?.maskBytes() == chosen,
                   "\(what): Apply does not commit the \(value) px result")
    findings.check(applied.cursor == step.cursor + 1 && applied.name == name,
                   "\(what): Apply leaves History at \(applied.cursor) \(applied.name ?? "nil"), not one \"\(name)\" step past \(step.cursor)")
    findings.check(SelectionHistoryState.equivalent(canvas.selection, document.canvasSelection),
                   "\(what): after Apply the canvas does not show the committed selection")
    document.undoManager?.undo()
    try pumpUntil({ SelectionWorkBudget.scratchBytes == 0 }, message: "\(what) Undo")
    findings.check(document.selectionHistory == state && morphStep(document).cursor == step.cursor,
                   "\(what): one Undo does not restore the selection exactly")
}

/// Feather… and Contract… at 8 bits.
private func verifyByteMorphs(_ findings: MorphFindings) throws {
    let width = 200, height = 150
    let document = try fixture(width: width, height: height)
    defer { document.close() }
    document.setCanvasSelection(CanvasSelection(shape: .ellipse(CGRect(x: 40, y: 30, width: 120, height: 90)),
                                                canvasWidth: width, canvasHeight: height))
    document.undoManager?.removeAllActions()
    try verifyByteMorph(findings, document, "[Feather 8-bit]", history: "Feather Selection", value: 20,
                        open: { $0.featherSelection(nil) }, expected: { $0.feathered(by: $1) })
    try verifyByteMorph(findings, document, "[Contract 8-bit]", history: "Modify Selection", value: 6,
                        open: { $0.shrinkSelection(nil) }, expected: { $0.shrunk(by: $1) })
}

/// Feather… at 16 bits through the native sheet, over a ramp whose codes are not multiples of 257.
private func verifyNativeMorph(_ findings: MorphFindings) throws {
    let what = "[Feather 16-bit]"
    let width = 128, height = 96
    let document = try fixture(width: width, height: height)
    defer { document.close() }
    _ = try call(document, "convert_precision", ["mode": "rgba16", "structure": "preserve"])
    var codes = [UInt16](repeating: 0, count: width * height)
    for y in 16..<80 { for x in 20..<108 { codes[y * width + x] = UInt16(1 + (x - 20) * 65534 / 87) } }
    document.setCanvasSelection(CanvasSelection(shape: .mask16(codes), canvasWidth: width, canvasHeight: height))
    document.undoManager?.removeAllActions()
    let controller = try editor(document)
    let canvas = controller.canvas
    guard document.doc?.isHighDepth == true, let original = document.canvasSelection,
          original.maskSamples16() == codes else {
        throw ProbeFailure(description: "\(what): the 16-bit fixture and its u16 selection")
    }
    let expected = try original.nativeModified("feather", radius: 6)?.maskSamples16()
    try require(expected?.contains { $0 % 257 != 0 } == true && expected != codes,
                "\(what): the 6 px native feather holds a code that is not a multiple of 257")
    let state = document.selectionHistory, step = morphStep(document)
    let count = document.history.entries.count, canUndo = document.undoManager?.canUndo == true
    func untouched() -> Bool {
        document.selectionHistory == state && document.canvasSelection?.maskSamples16() == codes
            && document.history.entries.count == count && (document.undoManager?.canUndo == true) == canUndo
    }

    let sheet = try morphOpen(controller, what) { controller.featherSelection(nil) }
    guard let field = allViews(sheet.view).first(where: { $0.identifier?.rawValue == "nativeSelection.radius" })
        as? NSTextField else { throw ProbeFailure(description: "\(what): the native sheet has no radius field") }
    try morphType(field, "6", "\(what) radius 6")
    findings.check(morphSettles({ canvas.selection?.maskSamples16() == expected }),
                   "\(what): the canvas does not show the 6 px native feather's u16 samples while 6 is typed")
    findings.check(untouched(), "\(what): the preview changed the document's selection, History or Undo")
    try morphButton(sheet, "Cancel", what).performClick(nil)
    try morphSettled(controller, "\(what) Cancel")
    findings.check(untouched(), "\(what): Cancel changed the document's selection or its samples")
    findings.check(canvas.selection?.maskSamples16() == codes,
                   "\(what): after Cancel the canvas does not show the document's samples")

    let again = try morphOpen(controller, "\(what) again") { controller.featherSelection(nil) }
    guard let typed = allViews(again.view).first(where: { $0.identifier?.rawValue == "nativeSelection.radius" })
        as? NSTextField else { throw ProbeFailure(description: "\(what): the native sheet has no radius field") }
    try morphType(typed, "6", "\(what) radius 6 again")
    try morphButton(again, "Apply", what).performClick(nil)
    try morphSettled(controller, "\(what) Apply")
    let applied = morphStep(document)
    findings.check(document.canvasSelection?.maskSamples16() == expected,
                   "\(what): Apply does not commit the 6 px native feather's u16 samples")
    findings.check(applied.cursor == step.cursor + 1 && applied.name == "Feather Selection",
                   "\(what): Apply leaves History at \(applied.cursor) \(applied.name ?? "nil"), not one \"Feather Selection\" step past \(step.cursor)")
    document.undoManager?.undo()
    try pumpUntil({ SelectionWorkBudget.scratchBytes == 0 }, message: "\(what) Undo")
    findings.check(document.canvasSelection?.maskSamples16() == codes && morphStep(document).cursor == step.cursor,
                   "\(what): one Undo does not restore the u16 codes")
}

func verifySelectionMorphPreview() throws {
    let findings = MorphFindings()
    try verifyByteMorphs(findings)
    try verifyNativeMorph(findings)
    try findings.finish()
    print("PASS: Feather… and Contract… at 8 bits and Feather…'s native sheet at 16 bits preview on the canvas with the document untouched, Cancel restores, and Apply commits the previewed coverage (u16 samples kept) as one named step one Undo reverses")
}
