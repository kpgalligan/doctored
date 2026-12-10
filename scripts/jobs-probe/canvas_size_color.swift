import AppKit

// "canvas size color": Image ▸ Canvas Size…'s Extension color row. The pop-up's six choices, the
// well that only Other… shows, the note under the row, an Apply in Black that fills the grown
// Background (and records the colour), an Apply in Transparent that fills nothing (and records
// none), the pop-up disabled when the bottom layer has a transparent pixel, and Transparent
// disabled on an Indexed document with no transparent index. The case opens the sheet through
// `showCanvasSize` on its own 160 x 120 fixture, finds every control by identifier and writes the
// notes out, so it names no type made for it; it closes the document without saving.

/// The pop-up's titles, in order, written out.
private let ccTitles = ["Transparent", "Foreground Color", "Background Color", "White", "Black",
                        "Other…"]
private let ccFillsNote = "Fills the Background layer only."
private let ccNoBackgroundNote = "Only an opaque Background can be filled."
private let ccOpaqueModeNote = "The new area cannot be transparent here."

/// The sheet's controls, found by identifier.
private struct CanvasColorControls {
    let popup: NSPopUpButton
    let well: NSColorWell
    let note: NSTextField
    let width: NSTextField
    let height: NSTextField
    let relative: NSButton
    let apply: NSButton

    init(_ sheet: NSViewController) throws {
        popup = try uiControl(sheet.view, id: "canvas-size-color", as: NSPopUpButton.self)
        well = try uiControl(sheet.view, id: "canvas-size-color-well", as: NSColorWell.self)
        note = try uiControl(sheet.view, id: "canvas-size-color-note", as: NSTextField.self)
        width = try uiControl(sheet.view, id: "canvas-size-width", as: NSTextField.self)
        height = try uiControl(sheet.view, id: "canvas-size-height", as: NSTextField.self)
        relative = try uiControl(sheet.view, id: "canvas-size-relative", as: NSButton.self)
        apply = try uiControl(sheet.view, id: "canvas-size-apply", as: NSButton.self)
    }
}

private func ccOpen(_ controller: EditorViewController,
                    _ tag: String) throws -> CanvasSizeSheetController {
    let sheet = try dialogsPresent(controller, CanvasSizeSheetController.self, tag) {
        controller.showCanvasSize(nil)
    }
    sheet.view.layoutSubtreeIfNeeded()
    return sheet
}

/// Presses Cancel on a sheet still showing; never throws (a `defer`).
private func ccDismiss(_ sheet: NSViewController) {
    guard sheet.view.window?.isVisible == true else { return }
    try? dialogsDismiss(sheet, "[canvas size color] dismiss")
}

/// Types `text` into `field` as an edit does: the text, then the change notification.
private func ccType(_ field: NSTextField, _ text: String) {
    field.stringValue = text
    NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: field)
}

/// Chooses the pop-up's item `index` as a click does: the selection, then its action.
private func ccChoose(_ c: CanvasColorControls, _ index: Int, _ what: String) throws {
    c.popup.selectItem(at: index)
    try uiSend(c.popup, "[canvas size color] \(what)")
}

/// Relative +20 / +10, the anchor left at its centre default.
private func ccGrow(_ c: CanvasColorControls) {
    c.relative.performClick(nil)
    ccType(c.width, "+20")
    ccType(c.height, "+10")
}

/// Presses Apply under the recorder and waits for the sheet to close: the steps it recorded.
private func ccApply(_ sheet: NSViewController, _ c: CanvasColorControls,
                     _ what: String) throws -> [ActionStep] {
    try uiRecorded {
        try uiSend(c.apply, "[canvas size color] \(what) Apply")
        try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 20)
    }
}

/// The pop-up's enabled state, its selection, its Transparent item and the note.
private func ccCheckState(_ c: CanvasColorControls, enabled: Bool, selected: String,
                          transparentEnabled: Bool, note: String, _ step: String,
                          _ findings: DialogFindings) {
    findings.check(c.popup.isEnabled == enabled,
                   "\(step): the pop-up is \(c.popup.isEnabled ? "enabled" : "disabled")")
    findings.check(c.popup.titleOfSelectedItem == selected,
                   "\(step): the pop-up shows \(String(describing: c.popup.titleOfSelectedItem))")
    findings.check(c.popup.item(at: 0)?.isEnabled == transparentEnabled,
                   "\(step): Transparent is \(c.popup.item(at: 0)?.isEnabled == true ? "" : "not ")"
                   + "enabled")
    findings.check(c.note.stringValue == note, "\(step): the note reads \"\(c.note.stringValue)\"")
    findings.check(c.well.isHidden, "\(step): the well shows")
}

/// The open sheet: the titles, Transparent with the fills note, the well only for Other…, and the
/// sheet's height.
private func ccCheckOpen(_ controller: EditorViewController, _ findings: DialogFindings) throws {
    let sheet = try ccOpen(controller, "[canvas size color] open")
    defer { ccDismiss(sheet) }
    let c = try CanvasColorControls(sheet)
    findings.check(c.popup.itemTitles == ccTitles, "the pop-up lists \(c.popup.itemTitles)")
    ccCheckState(c, enabled: true, selected: "Transparent", transparentEnabled: true,
                 note: ccFillsNote, "at open", findings)
    try ccChoose(c, 5, "Other…")
    findings.check(!c.well.isHidden, "Other…: the well is hidden")
    try ccChoose(c, 4, "Black")
    findings.check(c.well.isHidden, "Black: the well still shows")
    findings.check(sheet.view.fittingSize.height <= dialogsFitHeight,
                   "the sheet is \(sheet.view.fittingSize.height) pt tall")
}

/// Black, +20 / +10 centred: the Background grows to the new canvas in black, one step records the
/// colour; then Undo.
private func ccCheckBlack(_ document: ImageDocument, _ controller: EditorViewController,
                          _ findings: DialogFindings) throws {
    let sheet = try ccOpen(controller, "[canvas size color] Black")
    defer { ccDismiss(sheet) }
    let c = try CanvasColorControls(sheet)
    try ccChoose(c, 4, "Black")
    ccGrow(c)
    let steps = try ccApply(sheet, c, "Black")
    guard let after = document.doc else { throw ProbeFailure(description: "no document after Black") }
    findings.check(after.width == 180 && after.height == 130,
                   "Black: Apply made \(after.width) × \(after.height)")
    let layer = after.layerInfo(0)
    findings.check(layer?.offsetX == 0 && layer?.offsetY == 0 && layer?.width == 180
                   && layer?.height == 130,
                   "Black: layer 0 is \(String(describing: layer?.width)) × "
                   + "\(String(describing: layer?.height)) at \(String(describing: layer?.offsetX)), "
                   + "\(String(describing: layer?.offsetY))")
    let pixel = try agentOK("sample_pixel", document, ["x": 0, "y": 0])
    let rgba = ["r", "g", "b", "a"].map { pixel[$0] as? Int }
    findings.check(rgba == [0, 0, 0, 255], "Black: (0, 0) reads \(rgba)")
    let recorded = steps.filter { $0.tool == "canvas_size" }
    findings.check(recorded.count == 1, "Black: \(recorded.count) canvas_size steps recorded")
    findings.check(recorded.first?.arguments["background_color"] as? String == "#000000",
                   "Black: the step's background_color is "
                   + "\(String(describing: recorded.first?.arguments["background_color"]))")
    document.undoManager?.undo()
    findings.check(document.doc?.width == 160 && document.doc?.height == 120,
                   "Black: Undo left \(String(describing: document.doc?.width)) × "
                   + "\(String(describing: document.doc?.height))")
}

/// Transparent, +20 / +10 centred: the layer only moves and the step records no colour; then
/// Undo.
private func ccCheckTransparent(_ document: ImageDocument, _ controller: EditorViewController,
                                _ findings: DialogFindings) throws {
    let sheet = try ccOpen(controller, "[canvas size color] Transparent")
    defer { ccDismiss(sheet) }
    let c = try CanvasColorControls(sheet)
    try ccChoose(c, 0, "Transparent")
    ccGrow(c)
    let steps = try ccApply(sheet, c, "Transparent")
    let layer = document.doc?.layerInfo(0)
    findings.check(layer?.offsetX == 10 && layer?.offsetY == 5 && layer?.width == 160
                   && layer?.height == 120,
                   "Transparent: layer 0 is \(String(describing: layer?.width)) × "
                   + "\(String(describing: layer?.height)) at \(String(describing: layer?.offsetX)), "
                   + "\(String(describing: layer?.offsetY))")
    let recorded = steps.filter { $0.tool == "canvas_size" }
    findings.check(recorded.count == 1 && recorded.first?.arguments["background_color"] == nil,
                   "Transparent: the steps recorded \(recorded.map(\.arguments))")
    document.undoManager?.undo()
    findings.check(document.doc?.width == 160, "Transparent: Undo left "
                   + "\(String(describing: document.doc?.width)) px wide")
}

/// Undoes until the erased pixel at (3, 3) is opaque again, at most five steps.
private func ccRestore(_ document: ImageDocument) {
    for _ in 0..<5 {
        let alpha = (try? agentOK("sample_pixel", document, ["x": 3, "y": 3]))?["a"] as? Int
        if alpha == 255 { return }
        document.undoManager?.undo()
    }
}

/// One transparent pixel in the bottom layer: no Background to fill, so the pop-up is disabled at
/// Transparent; then the erase is undone.
private func ccCheckNoBackground(_ document: ImageDocument, _ controller: EditorViewController,
                                 _ findings: DialogFindings) throws {
    _ = try agentOK("select_rect", document, ["x": 3, "y": 3, "width": 1, "height": 1])
    _ = try agentOK("erase_selection", document, ["layer": 0])
    _ = try agentOK("deselect", document)
    defer { ccRestore(document) }
    let sheet = try ccOpen(controller, "[canvas size color] no Background")
    defer { ccDismiss(sheet) }
    let c = try CanvasColorControls(sheet)
    ccCheckState(c, enabled: false, selected: "Transparent", transparentEnabled: true,
                 note: ccNoBackgroundNote, "no Background", findings)
}

/// Indexed Color with no transparent index: the new area always takes a colour, so Transparent is
/// disabled and Background Color chosen.
private func ccCheckIndexed(_ document: ImageDocument, _ controller: EditorViewController,
                            _ findings: DialogFindings) throws {
    let opaque = try agentOK("sample_pixel", document, ["x": 3, "y": 3])["a"] as? Int
    findings.check(opaque == 255,
                   "Indexed: the erased pixel was not restored (alpha \(String(describing: opaque)))")
    _ = try agentOK("convert_mode", document, ["mode": "indexed", "palette": "uniform",
                                               "dither": "none"])
    let table = try agentOK("get_color_table", document)
    findings.check(table["transparent_index"] is NSNull, "Indexed: the table's transparent_index "
                   + "is \(String(describing: table["transparent_index"]))")
    let sheet = try ccOpen(controller, "[canvas size color] Indexed")
    defer { ccDismiss(sheet) }
    let c = try CanvasColorControls(sheet)
    ccCheckState(c, enabled: true, selected: "Background Color", transparentEnabled: false,
                 note: ccOpaqueModeNote, "Indexed", findings)
}

func verifyCanvasSizeColor() throws {
    let tag = "[canvas size color]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    // A missing control is one finding per step, so a run names every step's findings.
    let steps: [(EditorViewController, DialogFindings) throws -> Void] = [
        { try ccCheckOpen($0, $1) },
        { try ccCheckBlack(document, $0, $1) },
        { try ccCheckTransparent(document, $0, $1) },
        { try ccCheckNoBackground(document, $0, $1) },
        { try ccCheckIndexed(document, $0, $1) },
    ]
    for step in steps {
        do { try step(controller, findings) } catch { findings.check(false, "\(error)") }
    }
    try findings.finish()
    print("PASS: canvas size color: the Extension color pop-up's six choices at Transparent with "
          + "its note, the well shown only for Other…, the sheet's height, a Black Apply that "
          + "grows the Background in black and records background_color #000000 with one Undo, "
          + "a Transparent Apply that only moves the layer and records no colour, the pop-up "
          + "disabled with no opaque Background, and Transparent disabled on an Indexed document "
          + "with no transparent index")
}
