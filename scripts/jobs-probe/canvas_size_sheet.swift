import AppKit

// "canvas size sheet": Image ▸ Canvas Size…'s anchor cells, its footnote and its Relative mode.
// The case opens the sheet through `showCanvasSize` on its own fixtures, finds every control by
// identifier and reads accessibility through the NSAccessibility getters, so it names no type made
// for it, and closes both documents without saving before it returns.

/// The nine anchor names, row by row from the top-left: the `canvas_size` tool's own, written out.
private let csAnchorNames = ["top-left", "top", "top-right", "left", "center", "right",
                             "bottom-left", "bottom", "bottom-right"]
/// Each cell's accessibility label, in the same order, written out.
private let csAnchorLabels = ["Anchor top left", "Anchor top", "Anchor top right", "Anchor left",
                              "Anchor center", "Anchor right", "Anchor bottom left",
                              "Anchor bottom", "Anchor bottom right"]

/// The sheet's controls, found by identifier.
private struct CanvasSizeControls {
    let width: NSTextField
    let height: NSTextField
    let relative: NSButton
    let line: NSTextField
    let apply: NSButton

    init(_ sheet: NSViewController) throws {
        width = try uiControl(sheet.view, id: "canvas-size-width", as: NSTextField.self)
        height = try uiControl(sheet.view, id: "canvas-size-height", as: NSTextField.self)
        relative = try uiControl(sheet.view, id: "canvas-size-relative", as: NSButton.self)
        line = try uiControl(sheet.view, id: "canvas-size-new-size", as: NSTextField.self)
        apply = try uiControl(sheet.view, id: "canvas-size-apply", as: NSButton.self)
    }
}

private func csOpen(_ controller: EditorViewController,
                    _ tag: String) throws -> CanvasSizeSheetController {
    let sheet = try dialogsPresent(controller, CanvasSizeSheetController.self, tag) {
        controller.showCanvasSize(nil)
    }
    sheet.view.layoutSubtreeIfNeeded()
    return sheet
}

/// Presses Cancel on a sheet still showing; never throws (a `defer`).
private func csDismiss(_ sheet: NSViewController) {
    guard sheet.view.window?.isVisible == true else { return }
    try? dialogsDismiss(sheet, "[canvas size sheet] dismiss")
}

/// Types `text` into `field` as an edit does: the text, then the change notification.
private func csType(_ field: NSTextField, _ text: String) {
    field.stringValue = text
    NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: field)
}

/// Presses Apply and waits for the sheet to close.
private func csApply(_ sheet: NSViewController, _ controls: CanvasSizeControls,
                     _ what: String) throws {
    try uiSend(controls.apply, "\(what) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 20)
}

/// The line's text is `text`, its tooltip the same, and it is not cut short in its column.
private func csLineShows(_ sheet: NSViewController, _ controls: CanvasSizeControls, _ text: String,
                         _ step: String, _ findings: DialogFindings) {
    let line = controls.line
    findings.check(line.stringValue == text, "\(step): the line reads \"\(line.stringValue)\"")
    findings.check(line.toolTip == line.stringValue,
                   "\(step): the line's tooltip is \(String(describing: line.toolTip))")
    sheet.view.layoutSubtreeIfNeeded()
    findings.check(line.intrinsicContentSize.width <= line.frame.width,
                   "\(step): the line needs \(line.intrinsicContentSize.width) pt and has "
                   + "\(line.frame.width)")
}

/// The anchor cells and the footnote on an open sheet: the nine labelled radio cells, the
/// "Anchor" group, the selection following a click, and "max 100 MP".
private func csCheckAnchorsAndFootnote(_ sheet: NSViewController, _ findings: DialogFindings) throws {
    var cells: [String: NSButton] = [:]
    for (index, name) in csAnchorNames.enumerated() {
        let id = "canvas-size-anchor-\(name)"
        let matches = uiViews(sheet.view, as: NSButton.self).filter {
            $0.identifier?.rawValue == id || $0.accessibilityIdentifier() == id
        }
        findings.check(matches.count == 1, "\(matches.count) buttons carry \(id)")
        guard let cell = matches.first else { continue }
        cells[name] = cell
        findings.check(cell.accessibilityLabel() == csAnchorLabels[index],
                       "\(id) is labelled \(String(describing: cell.accessibilityLabel()))")
        findings.check(cell.accessibilityRole() == .radioButton,
                       "\(id) has the role \(String(describing: cell.accessibilityRole()))")
        // row * 3 + col, which the 9H case `canvas-size-sheet-ui` reads.
        findings.check(cell.tag == index, "\(id) has the tag \(cell.tag), not \(index)")
    }
    func selected() -> [String] {
        csAnchorNames.filter { cells[$0]?.isAccessibilitySelected() == true }
    }
    func valued() -> [String] {
        csAnchorNames.filter { (cells[$0]?.accessibilityValue() as? NSNumber)?.intValue == 1 }
    }
    findings.check(selected() == ["center"] && valued() == ["center"],
                   "at open the selected cells are \(selected()), valued \(valued())")
    if let top = cells["top"] {
        try uiSend(top, "[canvas size sheet] the top anchor cell")
        findings.check(selected() == ["top"] && valued() == ["top"],
                       "after a click on top the selected cells are \(selected()), "
                       + "valued \(valued())")
    }
    let groups = uiViews(sheet.view, as: NSView.self).filter {
        $0.isAccessibilityElement() && $0.accessibilityRole() == .radioGroup
    }
    findings.check(groups.count == 1 && groups.first?.accessibilityLabel() == "Anchor",
                   "radio groups labelled \(groups.map { String(describing: $0.accessibilityLabel()) })")

    let labels = uiViews(sheet.view, as: NSTextField.self).filter { !$0.isEditable }
    let footnotes = labels.filter { $0.font?.pointSize == 10 && $0.toolTip == $0.stringValue }
    findings.check(footnotes.map(\.stringValue) == ["max 100 MP"],
                   "the footnotes read \(footnotes.map(\.stringValue))")
    findings.check(!labels.contains { $0.stringValue.contains("⌥⌘C") }, "a label still reads ⌥⌘C")
}

/// Relative mode on the 160 x 120 fixture: the line in both modes, the conversions, a refused
/// height, and a relative Apply anchored bottom-right that leaves the unset ruler origin at the
/// top-left.
private func csCheckRelative(_ document: ImageDocument, _ sheet: NSViewController,
                             _ findings: DialogFindings) throws {
    let c = try CanvasSizeControls(sheet)
    findings.check(c.width.stringValue == "160" && c.height.stringValue == "120"
                   && c.relative.state == .off,
                   "at open the fields read \(c.width.stringValue) / \(c.height.stringValue), "
                   + "Relative \(c.relative.state.rawValue)")
    csLineShows(sheet, c, "New size: 160 × 120 px", "at open", findings)
    csType(c.width, "200")
    csLineShows(sheet, c, "New size: 200 × 120 px", "width 200", findings)
    c.relative.performClick(nil)
    findings.check(c.width.stringValue == "+40" && c.height.stringValue == "0",
                   "Relative on: the fields read \(c.width.stringValue) / \(c.height.stringValue)")
    csLineShows(sheet, c, "New size: 200 × 120 px", "Relative on", findings)
    csType(c.width, "+150")
    csType(c.height, "-20")
    csLineShows(sheet, c, "New size: 310 × 100 px", "relative +150 / -20", findings)
    csType(c.width, "150")
    csLineShows(sheet, c, "New size: 310 × 100 px", "relative 150 / -20", findings)
    c.relative.performClick(nil)
    findings.check(c.width.stringValue == "310" && c.height.stringValue == "100",
                   "Relative off: the fields read \(c.width.stringValue) / \(c.height.stringValue)")
    csLineShows(sheet, c, "New size: 310 × 100 px", "Relative off", findings)
    c.relative.performClick(nil)
    findings.check(c.width.stringValue == "+150" && c.height.stringValue == "-20",
                   "Relative on again: the fields read \(c.width.stringValue) / "
                   + "\(c.height.stringValue)")
    csType(c.height, "-120")
    csLineShows(sheet, c, "New height must be 1 to 20,000 px", "relative height -120", findings)
    csType(c.height, "-20")
    csLineShows(sheet, c, "New size: 310 × 100 px", "relative height -20 again", findings)
    try uiSend(try uiControl(sheet.view, id: "canvas-size-anchor-bottom-right", as: NSButton.self),
               "[canvas size sheet] the bottom-right anchor cell")
    findings.check(sheet.view.fittingSize.height <= dialogsFitHeight,
                   "the sheet is \(sheet.view.fittingSize.height) pt tall")

    try csApply(sheet, c, "[canvas size sheet] relative")
    guard let after = document.doc else { throw ProbeFailure(description: "no document after Apply") }
    findings.check(after.width == 310 && after.height == 100,
                   "Apply made \(after.width) × \(after.height)")
    let layer = after.layerInfo(0)
    findings.check(layer?.offsetX == 150 && layer?.offsetY == -20,
                   "layer 0 sits at \(String(describing: layer?.offsetX)), "
                   + "\(String(describing: layer?.offsetY))")
    findings.check(after.rulerOrigin == (0, 0),
                   "the unset ruler origin moved to \(after.rulerOrigin)")
    document.undoManager?.undo()
    findings.check(document.doc?.width == 160 && document.doc?.height == 120,
                   "one Undo left \(String(describing: document.doc?.width)) × "
                   + "\(String(describing: document.doc?.height))")
}

/// The 100 MP and channel-budget refusals read the resulting size: Apply records the alert and
/// leaves the document as it was.
private func csCheckRefusal(_ document: ImageDocument, _ controller: EditorViewController,
                            width: String, height: String, line: String, message: String,
                            informative: String?, _ findings: DialogFindings) throws {
    let sheet = try csOpen(controller, "[canvas size sheet] \(message)")
    defer { csDismiss(sheet) }
    let c = try CanvasSizeControls(sheet)
    c.relative.performClick(nil)
    csType(c.width, width)
    csType(c.height, height)
    findings.check(c.line.stringValue == line, "\(message): the line reads \(c.line.stringValue)")
    let before = document.doc
    let alerts = AutomationAlerts.recorded.count
    try uiSend(c.apply, "[canvas size sheet] \(message) Apply")
    try? pumpUntil({ AutomationAlerts.recorded.count > alerts }, seconds: 10)
    let said = AutomationAlerts.recorded.dropFirst(alerts)
    let matching = said.filter { record in
        record.messageText == message
            && (informative.map { text in record.informativeText == text } ?? true)
    }
    findings.check(!matching.isEmpty, "\(message): the alerts recorded were "
                   + "\(said.map { "\($0.messageText): \($0.informativeText)" })")
    findings.check(document.doc === before, "\(message): the document changed")
}

/// A 20100 x 10 fixture: a side already past 20,000 px can be kept or trimmed in both
/// modes, and its own bound names the error.
private func csCheckWideAxis(_ findings: DialogFindings) throws {
    let wide = try fixture(width: 20100, height: 10)
    defer { wide.close() }
    let controller = try editor(wide)
    let sheet = try csOpen(controller, "[canvas size sheet] 20100 x 10")
    defer { csDismiss(sheet) }
    let c = try CanvasSizeControls(sheet)
    csLineShows(sheet, c, "New size: 20100 × 10 px", "20100 x 10 at open", findings)
    csType(c.height, "15")
    csLineShows(sheet, c, "New size: 20100 × 15 px", "20100 x 10, height 15", findings)
    c.relative.performClick(nil)
    findings.check(c.width.stringValue == "0" && c.height.stringValue == "+5",
                   "20100 x 10, Relative on: the fields read \(c.width.stringValue) / "
                   + "\(c.height.stringValue)")
    csLineShows(sheet, c, "New size: 20100 × 15 px", "20100 x 10, Relative on", findings)
    csType(c.width, "+1")
    csLineShows(sheet, c, "New width must be 1 to 20,100 px", "20100 x 10, width +1", findings)
    csType(c.width, "0")
    csLineShows(sheet, c, "New size: 20100 × 15 px", "20100 x 10, width 0", findings)
    try csApply(sheet, c, "[canvas size sheet] 20100 x 10")
    findings.check(wide.doc?.width == 20100 && wide.doc?.height == 15,
                   "20100 x 10: Apply made \(String(describing: wide.doc?.width)) × "
                   + "\(String(describing: wide.doc?.height))")
}

func verifyCanvasSizeSheet() throws {
    let tag = "[canvas size sheet]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try csOpen(controller, tag)
    defer { csDismiss(sheet) }
    // A missing control is one finding, so a run names the anchor and footnote findings too.
    do {
        try csCheckAnchorsAndFootnote(sheet, findings)
        try csCheckRelative(document, sheet, findings)
    } catch { findings.check(false, "\(error)") }
    csDismiss(sheet)
    do {
        try csCheckRefusal(document, controller, width: "+19840", height: "+4881",
                           line: "New size: 20000 × 5001 px", message: "Size Too Large",
                           informative: RasterDocument.canvasTooLargeRefusal, findings)
        for _ in 0..<10 { _ = try agentOK("add_channel", document) }
        try csCheckRefusal(document, controller, width: "+19840", height: "+4880",
                           line: "New size: 20000 × 5000 px", message: "Too Many Channels",
                           informative: nil, findings)
        try csCheckWideAxis(findings)
    } catch { findings.check(false, "\(error)") }
    try findings.finish()
    print("PASS: canvas size sheet: nine labelled anchor radio cells in an Anchor group, the "
          + "selection following a click, the footnote \"max 100 MP\", the New size line in both "
          + "modes and fitting its column, Relative's conversions, a relative Apply anchored "
          + "bottom-right with one Undo and the ruler origin left at 0, 0, an axis past 20,000 "
          + "kept, and both size refusals on the resulting size")
}
