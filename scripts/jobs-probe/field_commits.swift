import AppKit

// Typed values take effect when editing ends: the selection sheets' fields (Color Range, Transform
// Selection, Select and Mask), the Color Picker's hex field, the Navigator's percentage field and
// Contact Sheet's fields. Text goes into the field's own field editor (`insertText`, as keystrokes
// do), "end editing" is always the window's `makeFirstResponder(nil)` (Tab or a click away, never
// Return), and a button is pressed with `uiSend`, which leaves the first responder where it is, as
// a click does. Each case opens what it drives on its own fixture and closes both before it
// returns; nothing is posted.

/// A private member of `object`, by reflection (`apply_image_scale.swift`'s way).
private func fcMember(_ object: Any, _ label: String, _ what: String) throws -> Any {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == label })?.value
    else { throw ProbeFailure(description: "\(what): no member \(label)") }
    return value
}

/// Whether a reflected member is an optional holding nothing.
private func fcIsNil(_ value: Any) -> Bool {
    let mirror = Mirror(reflecting: value)
    return mirror.displayStyle == .optional && mirror.children.isEmpty
}

/// The sheet's `previewGeneration`, the count of its preview requests.
private func fcGeneration(_ sheet: NSViewController, _ what: String) throws -> Int {
    guard let generation = try fcMember(sheet, "previewGeneration", what) as? Int else {
        throw ProbeFailure(description: "\(what): previewGeneration is not an Int")
    }
    return generation
}

/// The sheet's `PreviewRenderer`.
private func fcRenderer(_ sheet: NSViewController, _ what: String) throws -> PreviewRenderer {
    guard let renderer = try fcMember(sheet, "renderer", what) as? PreviewRenderer else {
        throw ProbeFailure(description: "\(what): the sheet has no PreviewRenderer")
    }
    return renderer
}

/// Whether the renderer holds no debounced request.
private func fcNoDebounced(_ renderer: PreviewRenderer, _ what: String) throws -> Bool {
    fcIsNil(try fcMember(renderer, "debounced", what))
}

/// Runs `open` and pumps until a sheet of type `T` that was not presented before is visible.
private func fcOpen<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                         _ what: String, _ open: () -> Void) throws -> T {
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    open()
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(what): no \(T.self)") }
    return sheet
}

/// The sheet's Cancel button (the button row's Escape key).
private func fcCancelButton(_ sheet: NSViewController, _ what: String) throws -> NSButton {
    guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        throw ProbeFailure(description: "\(what): no Cancel button")
    }
    return cancel
}

/// Presses Cancel on a sheet still showing and waits for it to close. Run from a `defer`, so it
/// never throws.
private func fcDismiss(_ sheet: NSViewController) {
    guard sheet.view.window?.isVisible == true else { return }
    if let cancel = try? fcCancelButton(sheet, "dismiss") { try? uiSend(cancel, "dismiss Cancel") }
    try? pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// Waits for the sheet to close after a button press.
private func fcClosed(_ sheet: NSViewController, _ what: String) throws {
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// Types `text` over the whole of `field`'s value in its field editor; the field takes the
/// keyboard first unless it is already being edited. Answers the field editor, still editing.
@discardableResult
private func fcType(_ field: NSTextField, _ text: String, _ what: String) throws -> NSTextView {
    guard let window = field.window else {
        throw ProbeFailure(description: "\(what): the field is in no window")
    }
    if field.currentEditor() == nil {
        try require(window.makeFirstResponder(field), "\(what): the field takes the keyboard")
    }
    guard let fieldEditor = field.currentEditor() as? NSTextView else {
        throw ProbeFailure(description: "\(what): the field has no field editor")
    }
    fieldEditor.selectAll(nil)
    fieldEditor.insertText(text, replacementRange: fieldEditor.selectedRange())
    try require(field.currentEditor() != nil,
                "\(what): the field is still being edited after typing \"\(text)\"")
    return fieldEditor
}

/// Ends the field's editing the way Tab or a click away does: the window takes the keyboard.
private func fcEndEditing(_ field: NSTextField, _ what: String) throws {
    guard let window = field.window else {
        throw ProbeFailure(description: "\(what): the field is in no window")
    }
    try require(window.makeFirstResponder(nil), "\(what): the field gives up the keyboard")
}

/// Pumps the run loop for `seconds`.
private func fcPump(_ seconds: Double) {
    let end = Date().addingTimeInterval(seconds)
    while Date() < end { RunLoop.main.run(until: min(end, Date().addingTimeInterval(0.01))) }
}

/// "color range end editing": Tolerance 40, then the edit ended, makes a preview request; 45 typed
/// and left uncommitted makes one more when Cancel is pressed, and the renderer then holds none.
/// One sampled colour first, so the sheet's preview requests reach the renderer.
func verifyColorRangeEndEditing() throws {
    let tag = "[color range end editing]"
    let saved = ToolOptionsStore.shared.colorRangeDialog
    ToolOptionsStore.shared.colorRangeDialog = ColorRangeDialogOptions()
    defer { ToolOptionsStore.shared.colorRangeDialog = saved }
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try fcOpen(controller, ColorRangeSheetController.self, tag) {
        controller.showColorRange(nil)
    }
    defer { fcDismiss(sheet) }
    sheet.sample(CGPoint(x: 32, y: 24))
    let field = try uiControl(sheet.view, id: "colorRange.tolerance", as: NSTextField.self)
    let opened = try fcGeneration(sheet, tag)
    try fcType(field, "40", "\(tag) Tolerance 40")
    try fcEndEditing(field, "\(tag) Tolerance 40")
    let ended = try fcGeneration(sheet, tag)
    try require(ended > opened, "\(tag) ending the edit of Tolerance 40 requests a preview: "
                + "generation \(opened) → \(ended)")
    let renderer = try fcRenderer(sheet, tag)
    let cancel = try fcCancelButton(sheet, tag)
    try fcType(field, "45", "\(tag) Tolerance 45")
    try uiSend(cancel, "\(tag) Cancel")
    let closing = try fcGeneration(sheet, tag)
    try require(closing > ended, "\(tag) Cancel ends the edit of Tolerance 45 first: "
                + "generation \(ended) → \(closing)")
    let idle = try fcNoDebounced(renderer, tag)
    try require(idle, "\(tag) after Cancel the renderer still holds a debounced request")
    try fcClosed(sheet, tag)
    print("PASS: \(tag) the end of an edit requests a preview; Cancel ends the edit first and "
          + "leaves no request")
}

/// "transform selection end editing": a horizontal move of 10, then the edit ended, makes a
/// preview request; 12 typed and left uncommitted makes one more when Apply is pressed, and the
/// renderer then holds none.
func verifyTransformSelectionEndEditing() throws {
    let tag = "[transform selection end editing]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    _ = try select(document, side: 20)
    let sheet = try fcOpen(controller, SelectionTransformSheetController.self, tag) {
        controller.transformSelection(nil)
    }
    defer { fcDismiss(sheet) }
    let field = try uiControl(sheet.view, id: "selectionTransform.translate_x",
                              as: NSTextField.self)
    let opened = try fcGeneration(sheet, tag)
    try fcType(field, "10", "\(tag) move 10")
    try fcEndEditing(field, "\(tag) move 10")
    let ended = try fcGeneration(sheet, tag)
    try require(ended > opened, "\(tag) ending the edit of a move of 10 requests a preview: "
                + "generation \(opened) → \(ended)")
    let renderer = try fcRenderer(sheet, tag)
    guard let apply = try fcMember(sheet, "applyButton", tag) as? NSButton else {
        throw ProbeFailure(description: "\(tag) no Apply button")
    }
    try fcType(field, "12", "\(tag) move 12")
    try uiSend(apply, "\(tag) Apply")
    let closing = try fcGeneration(sheet, tag)
    try require(closing > ended, "\(tag) Apply ends the edit of a move of 12 first: "
                + "generation \(ended) → \(closing)")
    let idle = try fcNoDebounced(renderer, tag)
    try require(idle, "\(tag) after Apply the renderer still holds a debounced request")
    try fcClosed(sheet, tag)
    print("PASS: \(tag) the end of an edit requests a preview; Apply ends the edit first and "
          + "leaves no request")
}

/// "select and mask end editing": Smooth 4, then the edit ended, moves the Smooth slider to 4; 6
/// typed and left uncommitted moves it to 6 when Cancel is pressed, and the renderer then holds no
/// request and no `onRender`.
func verifySelectAndMaskEndEditing() throws {
    let tag = "[select and mask end editing]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    _ = try select(document, side: 20)
    let sheet = try fcOpen(controller, RefineSelectionSheetController.self, tag) {
        controller.refineSelection(nil)
    }
    defer { fcDismiss(sheet) }
    let field = try uiControl(sheet.view, id: "refine.smooth", as: NSTextField.self)
    let slider = try uiControl(sheet.view, id: "refine.smooth.slider", as: NSSlider.self)
    try fcType(field, "4", "\(tag) Smooth 4")
    try fcEndEditing(field, "\(tag) Smooth 4")
    try require(slider.doubleValue == 4,
                "\(tag) ending the edit of Smooth 4 moves its slider: \(slider.doubleValue)")
    let renderer = try fcRenderer(sheet, tag)
    let cancel = try fcCancelButton(sheet, tag)
    try fcType(field, "6", "\(tag) Smooth 6")
    try uiSend(cancel, "\(tag) Cancel")
    try require(slider.doubleValue == 6,
                "\(tag) Cancel ends the edit of Smooth 6 first: the slider reads "
                + "\(slider.doubleValue)")
    let noRender = fcIsNil(try fcMember(renderer, "onRender", tag))
    try require(noRender, "\(tag) after Cancel the renderer still has an onRender")
    let idle = try fcNoDebounced(renderer, tag)
    try require(idle, "\(tag) after Cancel the renderer still holds a debounced request")
    try fcClosed(sheet, tag)
    print("PASS: \(tag) the end of an edit moves the slider; Cancel ends the edit first and "
          + "leaves no request")
}

/// "color picker hex live": 2e1a47 typed into the hex field sets R/G/B 46/26/71 while it is still
/// being edited, the text left as typed with the caret at its end; 2E1A4 and abc change nothing
/// until the edit ends, and abc then reads AABBCC.
func verifyColorPickerHexLive() throws {
    let tag = "[color picker hex live]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try fcOpen(controller, ColorPickerSheetController.self, tag) {
        controller.presentColorPicker(.foreground)
    }
    defer { fcDismiss(sheet) }
    let hex = try uiControl(sheet.view, id: "picker-hex", as: NSTextField.self)
    func rgb() throws -> [Int] {
        try ["redField", "greenField", "blueField"].map { name in
            guard let field = try fcMember(sheet, name, tag) as? NSTextField else {
                throw ProbeFailure(description: "\(tag) \(name) is not a text field")
            }
            return field.integerValue
        }
    }
    let fieldEditor = try fcType(hex, "2e1a47", "\(tag) 2e1a47")
    let live = try rgb()
    try require(live == [46, 26, 71],
                "\(tag) 2e1a47 typed sets R/G/B 46/26/71 while editing: \(live)")
    try require(fieldEditor.string == "2e1a47"
                    && fieldEditor.selectedRange() == NSRange(location: 6, length: 0),
                "\(tag) the hex field keeps its text as typed: \"\(fieldEditor.string)\", "
                + "selection \(fieldEditor.selectedRange())")
    try fcType(hex, "2E1A4", "\(tag) 2E1A4")
    let partial = try rgb()
    try require(partial == [46, 26, 71], "\(tag) 2E1A4 typed changes nothing: \(partial)")
    try fcType(hex, "abc", "\(tag) abc")
    let short = try rgb()
    try require(short == [46, 26, 71], "\(tag) abc typed changes nothing while editing: \(short)")
    try fcEndEditing(hex, "\(tag) abc")
    let committed = try rgb()
    try require(committed == [170, 187, 204] && hex.stringValue == "AABBCC",
                "\(tag) abc applies as AABBCC when the edit ends: \(committed), "
                + "\"\(hex.stringValue)\"")
    try uiSend(try fcCancelButton(sheet, tag), "\(tag) Cancel")
    try fcClosed(sheet, tag)
    print("PASS: \(tag) a complete value applies as typed; 3 digits apply when the edit ends")
}

/// "navigator percent return": (1) Return on 50 zooms to 50 % and gives the window the keyboard;
/// (2) the field follows a later Zoom In; (3) a zoom made while the field is focused and untouched
/// survives the end of editing; (4) Escape on 75 restores; (5) the end of an edit of 200 zooms to
/// 200 %; (6) at 16.67 %, Return or the end of editing on an untouched field changes nothing.
func verifyNavigatorPercentReturn() throws {
    let tag = "[navigator percent return]"
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    controller.showNavigator(nil)
    let field = try uiControl(controller.navigatorPanel.view, id: "navigator.zoom.percent",
                              as: NSTextField.self)
    guard let window = field.window else {
        throw ProbeFailure(description: "\(tag) the percentage field is in no window")
    }
    func near(_ value: Double, _ target: Double) -> Bool { abs(value - target) <= 0.01 }
    func shown(_ zoom: Double) -> String { "\(Int(zoom.rounded()))%" }
    func focus(_ step: String) throws -> NSTextView {
        try require(window.makeFirstResponder(field), "\(tag) \(step) the field takes the keyboard")
        guard let fieldEditor = field.currentEditor() as? NSTextView else {
            throw ProbeFailure(description: "\(tag) \(step) the field has no field editor")
        }
        return fieldEditor
    }

    // (1) Return applies the typed value and gives the keyboard back.
    let first = try fcType(field, "50", "\(tag) (1) 50")
    first.doCommand(by: #selector(NSResponder.insertNewline(_:)))
    fcPump(0.2)
    try require(near(controller.zoomPercent, 50),
                "\(tag) (1) Return on 50 zooms to 50 %: \(controller.zoomPercent)")
    try require(field.currentEditor() == nil, "\(tag) (1) the field is still being edited after "
                + "Return")
    try require(window.firstResponder === window, "\(tag) (1) after Return the first responder is "
                + "\(window.firstResponder.map { String(describing: type(of: $0)) } ?? "none"), "
                + "not the window")
    try require(field.stringValue == "50%", "\(tag) (1) the field reads \"\(field.stringValue)\"")

    // (2) A later zoom shows in the field.
    controller.zoomInAction(nil)
    fcPump(0.2)
    try require(!near(controller.zoomPercent, 50)
                    && field.stringValue == shown(controller.zoomPercent),
                "\(tag) (2) after Zoom In at \(controller.zoomPercent) % the field reads "
                + "\"\(field.stringValue)\"")

    // (3) A zoom made while the field is focused and untouched survives the end of editing.
    let beforeFocus = controller.zoomPercent
    _ = try focus("(3)")
    controller.zoomInAction(nil)
    fcPump(0.2)
    let zoomed = controller.zoomPercent
    try require(!near(zoomed, beforeFocus), "\(tag) (3) Zoom In with the field focused zooms: "
                + "\(beforeFocus) → \(zoomed)")
    try fcEndEditing(field, "\(tag) (3)")
    fcPump(0.2)
    try require(near(controller.zoomPercent, zoomed),
                "\(tag) (3) ending an untouched field's edit moves the zoom \(zoomed) → "
                + "\(controller.zoomPercent)")
    try require(field.stringValue == shown(zoomed),
                "\(tag) (3) the field reads \"\(field.stringValue)\" at \(zoomed) %")

    // (4) Escape restores.
    let beforeEscape = controller.zoomPercent
    let escaped = try fcType(field, "75", "\(tag) (4) 75")
    escaped.doCommand(by: #selector(NSResponder.cancelOperation(_:)))
    fcPump(0.2)
    try require(near(controller.zoomPercent, beforeEscape) && field.currentEditor() == nil
                    && field.stringValue == shown(beforeEscape),
                "\(tag) (4) Escape on 75: zoom \(beforeEscape) → \(controller.zoomPercent), "
                + "editing \(field.currentEditor() != nil), field \"\(field.stringValue)\"")

    // (5) Tab or a click away applies a typed value.
    try fcType(field, "200", "\(tag) (5) 200")
    try fcEndEditing(field, "\(tag) (5)")
    fcPump(0.2)
    try require(near(controller.zoomPercent, 200) && field.stringValue == "200%",
                "\(tag) (5) the end of an edit of 200: zoom \(controller.zoomPercent), field "
                + "\"\(field.stringValue)\"")

    // (6) At 16.67 % (shown as 17 %), an untouched field changes nothing on Return or Tab.
    var steps = 0
    while !near(controller.zoomPercent, 16.67), controller.zoomPercent > 16.67, steps < 40 {
        controller.zoomOutAction(nil)
        fcPump(0.05)
        steps += 1
    }
    let ladder = controller.zoomPercent
    try require(near(ladder, 16.67), "\(tag) (6) Zoom Out from 200 % reaches 16.67 %: \(ladder)")
    let untouched = try focus("(6)")
    untouched.doCommand(by: #selector(NSResponder.insertNewline(_:)))
    fcPump(0.2)
    try require(near(controller.zoomPercent, ladder) && field.currentEditor() == nil,
                "\(tag) (6) Return on an untouched field: zoom \(ladder) → "
                + "\(controller.zoomPercent), editing \(field.currentEditor() != nil)")
    _ = try focus("(6) again")
    try fcEndEditing(field, "\(tag) (6)")
    fcPump(0.2)
    try require(near(controller.zoomPercent, ladder),
                "\(tag) (6) ending an untouched field's edit: zoom \(ladder) → "
                + "\(controller.zoomPercent)")
    print("PASS: \(tag) Return applies and gives the window the keyboard; the field follows the "
          + "zoom; an untouched field commits nothing")
}

/// "contact sheet end editing": a cell width of 300, then the edit ended, changes the summary.
func verifyContactSheetEndEditing() throws {
    let tag = "[contact sheet end editing]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try fcOpen(controller, ContactSheetSheetController.self, tag) {
        controller.showContactSheet(nil)
    }
    defer { fcDismiss(sheet) }
    guard let summary = try fcMember(sheet, "summary", tag) as? NSTextField else {
        throw ProbeFailure(description: "\(tag) the summary is not a text field")
    }
    let before = summary.stringValue
    let field = try uiControl(sheet.view, id: "contact-sheet.cell-width", as: NSTextField.self)
    try fcType(field, "300", "\(tag) cell width 300")
    try fcEndEditing(field, "\(tag) cell width 300")
    try require(summary.stringValue != before && summary.stringValue.contains("px"),
                "\(tag) ending the edit of a cell width of 300 updates the summary: "
                + "\"\(before)\" → \"\(summary.stringValue)\"")
    try uiSend(try fcCancelButton(sheet, tag), "\(tag) Cancel")
    try fcClosed(sheet, tag)
    print("PASS: \(tag) \"\(before)\" → \"\(summary.stringValue)\" when the edit ends")
}
