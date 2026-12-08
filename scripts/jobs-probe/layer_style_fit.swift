import AppKit

// "layer style sheet fit" and "layer style sheet refit": the Layer Style sheet is as tall as the
// pane it shows, within what its window holds (668 pt of content in a 1280 x 720 pt window, the
// `LiquifySheetController.sheetRoom` rule), and takes a new height about its own centre whenever
// its pane changes: a pane switch, a Bevel & Emboss section switched on or off, a Stroke's Fill
// Type, an Outer Glow's Fill. Bevel & Emboss shows its Contour and Texture rows only while their
// checkbox is on, and its pane scrolls past the room. Every sheet is cancelled.

/// A case's failed checks, collected so one run names every one of them.
private final class StyleFitFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// One reading of an open sheet after a layout pass.
private struct StyleFitReading {
    /// The content view's height and its fitting height.
    let frame: CGFloat
    let fitting: CGFloat
    /// The pane scroll view's document and visible heights (nil without the scroll view).
    let document: CGFloat?
    let visible: CGFloat?
    /// The sheet window's centre less the parent window's centre.
    let offset: CGPoint?

    var scrolls: Bool {
        guard let document, let visible else { return true }
        return document > visible + 0.5
    }

    var summary: String {
        String(format: "content %.1f, fitting %.1f, pane document %.1f in %.1f", frame, fitting,
               document ?? -1, visible ?? -1)
    }
}

/// The 64 x 48 fixture with an opaque square on layer 1.
private func styleFitDocument() throws -> ImageDocument {
    let document = try fixture(width: 64, height: 48)
    let side = 24
    var pixels = [UInt8](repeating: 255, count: side * side * 4)
    for at in stride(from: 0, to: pixels.count, by: 4) {
        pixels[at] = 60
        pixels[at + 1] = 110
        pixels[at + 2] = 170
    }
    guard let square = RasterImage.from(rgba: pixels, width: side, height: side) else {
        throw ProbeFailure(description: "the square layer's pixels")
    }
    document.applyEdit("Add", record: .notACommand) {
        $0.addingImageLayer(above: 0, square, name: "Square", offset: (x: 20, y: 12))
    }
    document.undoManager?.removeAllActions()
    try require(document.doc?.layerCount == 2, "the fixture holds the square on layer 1")
    return document
}

/// Sizes the editor window so its content layout rect is 1280 x `height` pt, kept off screen.
@discardableResult
private func styleFitParent(_ document: ImageDocument, height: CGFloat) throws -> NSWindow {
    guard let window = document.windowControllers.first?.window else {
        throw ProbeFailure(description: "no editor window")
    }
    let wanted = NSSize(width: 1280, height: height)
    for _ in 0..<2 {
        let layout = window.contentLayoutRect.size
        let content = window.contentRect(forFrameRect: window.frame).size
        window.setContentSize(NSSize(width: content.width + wanted.width - layout.width,
                                     height: content.height + wanted.height - layout.height))
    }
    window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
    let layout = window.contentLayoutRect.size
    try require(abs(layout.width - wanted.width) <= 0.5 && abs(layout.height - wanted.height) <= 0.5,
                "the editor window's content layout rect is \(layout), not \(wanted)")
    return window
}

/// Opens layer 1's Layer Style sheet on `initial` (Blending Options for nil).
private func styleFitOpen(_ controller: EditorViewController, _ initial: LayerStyleEffectKind?,
                          _ tag: String) throws -> LayerStyleSheetController {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    controller.editLayerStyle(1, initial: initial)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? LayerStyleSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 20)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Layer Style sheet") }
    return sheet
}

private func styleFitCancel(_ sheet: LayerStyleSheetController, _ tag: String) throws {
    guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        throw ProbeFailure(description: "\(tag) no Cancel button")
    }
    try uiSend(cancel, "\(tag) Cancel")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied }, seconds: 20)
}

/// A layout pass, then the sheet's heights, its pane's scroll and its centre's offset.
private func styleFitRead(_ sheet: LayerStyleSheetController, parent: NSWindow) -> StyleFitReading {
    sheet.view.window?.layoutIfNeeded()
    RunLoop.current.run(until: Date().addingTimeInterval(0.1))
    sheet.view.layoutSubtreeIfNeeded()
    let scroll = try? uiControl(sheet.view, id: "layer-style.pane", as: NSScrollView.self)
    let offset = sheet.view.window.map {
        CGPoint(x: $0.frame.midX - parent.frame.midX, y: $0.frame.midY - parent.frame.midY)
    }
    return StyleFitReading(
        frame: sheet.view.frame.height, fitting: sheet.view.fittingSize.height,
        document: scroll?.documentView?.frame.height, visible: scroll?.contentView.bounds.height,
        offset: offset)
}

/// The grid row holding the label `label`, or the checkbox titled `label`.
private func styleFitRow(_ root: NSView, _ label: String) -> NSGridRow? {
    let views: [NSView] = uiViews(root, as: NSTextField.self).filter { $0.stringValue == label }
        + uiViews(root, as: NSButton.self).filter { $0.title == label }
    for view in views {
        for grid in uiViews(root, as: NSGridView.self) {
            if let row = grid.cell(for: view)?.row { return row }
        }
    }
    return nil
}

/// Sets the pane's checkbox titled `title` and sends its action, as a click does.
private func styleFitToggle(_ sheet: LayerStyleSheetController, _ title: String, on: Bool,
                            _ tag: String) throws {
    guard let box = uiViews(sheet.view, as: NSButton.self).first(where: { $0.title == title }) else {
        throw ProbeFailure(description: "\(tag) no \(title) checkbox")
    }
    box.state = on ? .on : .off
    try uiSend(box, "\(tag) \(title)")
}

/// The popup in the grid row whose label reads `label`.
private func styleFitPopup(_ root: NSView, _ label: String) throws -> NSPopUpButton {
    guard let row = styleFitRow(root, label) else {
        throw ProbeFailure(description: "no grid row labelled \(label)")
    }
    for index in 0..<row.numberOfCells {
        if let popup = row.cell(at: index).contentView as? NSPopUpButton { return popup }
    }
    throw ProbeFailure(description: "the \(label) row holds no popup")
}

private func styleFitOffsets(_ a: CGPoint?, _ b: CGPoint?) -> Bool {
    guard let a, let b else { return false }
    return abs(a.x - b.x) <= 1 && abs(a.y - b.y) <= 1
}

/// "layer style sheet fit": on a 1280 x 720 parent, the sheet opened on Bevel & Emboss is its
/// fitting height, at most 668 pt, with its pane unscrolled and the Contour and Texture rows
/// hidden; Contour on shows Range within the room; Texture on shows its rows and the pane
/// scrolls; both off give back the at-open height. On a 1280 x 1000 parent, both on fit its room.
func verifyLayerStyleSheetFit() throws {
    let tag = "[layer style sheet fit]"
    let findings = StyleFitFindings(tag)
    let document = try styleFitDocument()
    defer { document.close() }
    let controller = try editor(document)
    let parent = try styleFitParent(document, height: 720)
    let room: CGFloat = 668
    var notes: [String] = []
    do {
        let sheet = try styleFitOpen(controller, .bevelEmboss, tag)
        let open = styleFitRead(sheet, parent: parent)
        notes.append("open \(open.summary)")
        findings.check(abs(open.frame - open.fitting) <= 1, "at open: \(open.summary)")
        findings.check(open.fitting <= room, "at open the sheet is over \(room) pt: \(open.summary)")
        findings.check(!open.scrolls, "at open the pane scrolls: \(open.summary)")
        for label in ["Range:", "Pattern:", "Texture Depth:"] {
            findings.check(styleFitRow(sheet.view, label)?.isHidden == true,
                           "at open the \(label) row is not hidden")
        }
        for title in ["Contour", "Texture"] {
            findings.check(styleFitRow(sheet.view, title)?.isHidden == false,
                           "at open the \(title) checkbox row is not shown")
        }

        try styleFitToggle(sheet, "Contour", on: true, tag)
        let contour = styleFitRead(sheet, parent: parent)
        notes.append("contour \(contour.summary)")
        findings.check(styleFitRow(sheet.view, "Range:")?.isHidden == false,
                       "Contour on does not show the Range: row")
        findings.check(contour.fitting <= room, "Contour on: over \(room) pt: \(contour.summary)")
        findings.check(abs(contour.frame - contour.fitting) <= 1, "Contour on: \(contour.summary)")

        try styleFitToggle(sheet, "Texture", on: true, tag)
        let texture = styleFitRead(sheet, parent: parent)
        notes.append("texture \(texture.summary)")
        for label in ["Pattern:", "Texture Depth:"] {
            findings.check(styleFitRow(sheet.view, label)?.isHidden == false,
                           "Texture on does not show the \(label) row")
        }
        findings.check(texture.fitting <= room, "Texture on: over \(room) pt: \(texture.summary)")
        findings.check(abs(texture.frame - texture.fitting) <= 1, "Texture on: \(texture.summary)")
        findings.check(texture.scrolls, "Texture on: the pane does not scroll: \(texture.summary)")

        try styleFitToggle(sheet, "Contour", on: false, tag)
        try styleFitToggle(sheet, "Texture", on: false, tag)
        let off = styleFitRead(sheet, parent: parent)
        notes.append("off \(off.summary)")
        for label in ["Range:", "Pattern:", "Texture Depth:"] {
            findings.check(styleFitRow(sheet.view, label)?.isHidden == true,
                           "both off: the \(label) row is not hidden")
        }
        findings.check(abs(off.fitting - open.fitting) <= 0.5,
                       "both off: \(off.summary), at open \(open.summary)")
        try styleFitCancel(sheet, tag)
    } catch { findings.check(false, "720 pt parent: \(error)") }

    do {
        let tall = try styleFitParent(document, height: 1000)
        let sheet = try styleFitOpen(controller, .bevelEmboss, tag)
        try styleFitToggle(sheet, "Contour", on: true, tag)
        try styleFitToggle(sheet, "Texture", on: true, tag)
        let both = styleFitRead(sheet, parent: tall)
        notes.append("1000 pt parent, both on \(both.summary)")
        findings.check(both.fitting <= 948, "1000 pt parent, both on: over 948 pt: \(both.summary)")
        findings.check(abs(both.frame - both.fitting) <= 1, "1000 pt parent, both on: \(both.summary)")
        try styleFitCancel(sheet, tag)
    } catch { findings.check(false, "1000 pt parent: \(error)") }
    print("INFO \(tag) \(notes.joined(separator: "; "))")
    try findings.finish()
    print("PASS: \(tag) Bevel & Emboss opens at its fitting height within 668 pt, its Contour and "
          + "Texture rows show while checked, and it scrolls past the room")
}

/// "layer style sheet refit": on a 1280 x 720 parent, a sheet opened on Bevel & Emboss takes the
/// height of a sheet opened directly on Drop Shadow, then on Blending Options, then its own again
/// as the checklist switches panes, its centre unmoved; Cancel leaves no history entry. On a
/// 1280 x 1000 parent the Stroke and Outer Glow panes grow for a Gradient fill, unscrolled, and
/// give the height back for Color.
func verifyLayerStyleSheetRefit() throws {
    let tag = "[layer style sheet refit]"
    let findings = StyleFitFindings(tag)
    let document = try styleFitDocument()
    defer { document.close() }
    let controller = try editor(document)
    let entries = document.history.entries.count
    var notes: [String] = []
    do {
        let parent = try styleFitParent(document, height: 720)
        var direct: [String: CGFloat] = [:]
        for (name, initial) in [("Drop Shadow", LayerStyleEffectKind.dropShadow),
                                ("Blending Options", nil)] {
            let sheet = try styleFitOpen(controller, initial, tag)
            let reading = styleFitRead(sheet, parent: parent)
            direct[name] = reading.frame
            notes.append("\(name) direct \(reading.summary)")
            try styleFitCancel(sheet, tag)
        }
        let sheet = try styleFitOpen(controller, .bevelEmboss, tag)
        let open = styleFitRead(sheet, parent: parent)
        notes.append("Bevel open \(open.summary)")
        let rows: [(String, String, CGFloat?)] = [
            ("layer-style.row.drop_shadow", "Drop Shadow", direct["Drop Shadow"]),
            ("layer-style.row.blending_options", "Blending Options", direct["Blending Options"]),
            ("layer-style.row.bevel_emboss", "Bevel & Emboss", open.frame),
        ]
        for (id, name, expected) in rows {
            let row = try uiControl(sheet.view, id: id, as: StyleListRow.self)
            try require(row.accessibilityPerformPress(), "\(tag) \(name)'s row takes a press")
            let reading = styleFitRead(sheet, parent: parent)
            notes.append("\(name) pressed \(reading.summary)")
            findings.check(abs(reading.frame - reading.fitting) <= 1, "\(name): \(reading.summary)")
            findings.check(abs(reading.frame - (expected ?? -100)) <= 1,
                           "\(name): \(reading.summary), not the \(expected ?? -1) pt it opens at")
            findings.check(styleFitOffsets(reading.offset, open.offset),
                           "\(name): the sheet's centre moved from \(String(describing: open.offset)) "
                           + "to \(String(describing: reading.offset))")
        }
        try styleFitCancel(sheet, tag)
        findings.check(document.history.entries.count == entries,
                       "Cancel left \(document.history.entries.count - entries) history entries")
    } catch { findings.check(false, "720 pt parent: \(error)") }

    for (kind, name, label) in [(LayerStyleEffectKind.stroke, "Stroke", "Fill Type:"),
                                (.outerGlow, "Outer Glow", "Fill:")] {
        do {
            let parent = try styleFitParent(document, height: 1000)
            notes += try styleFitFillSwitch(controller, parent: parent, kind, name, label: label,
                                            findings, tag)
        } catch { findings.check(false, "1000 pt parent, \(name): \(error)") }
    }
    print("INFO \(tag) \(notes.joined(separator: "; "))")
    try findings.finish()
    print("PASS: \(tag) a pane switch, and the Stroke's Fill Type and the Outer Glow's Fill, re-fit "
          + "the sheet about its centre")
}

/// Opens `kind`'s pane over `parent` and switches its `label` popup to Gradient (its second item)
/// and back to Color: Gradient grows the sheet to its fitting height, unscrolled, and Color gives
/// the height back. Returns the readings' notes.
private func styleFitFillSwitch(_ controller: EditorViewController, parent: NSWindow,
                                _ kind: LayerStyleEffectKind, _ name: String, label: String,
                                _ findings: StyleFitFindings, _ tag: String) throws -> [String] {
    let sheet = try styleFitOpen(controller, kind, tag)
    let color = styleFitRead(sheet, parent: parent)
    var notes = ["\(name) Color \(color.summary)"]
    let fill = try styleFitPopup(sheet.view, label)
    fill.selectItem(at: 1)
    try uiSend(fill, "\(tag) \(name) \(label) Gradient")
    let gradient = styleFitRead(sheet, parent: parent)
    notes.append("\(name) Gradient \(gradient.summary)")
    findings.check(abs(gradient.frame - gradient.fitting) <= 1,
                   "\(name) Gradient: \(gradient.summary)")
    findings.check(gradient.frame > color.frame + 0.5,
                   "\(name) Gradient: \(gradient.summary), no taller than Color \(color.summary)")
    findings.check(!gradient.scrolls, "\(name) Gradient: the pane scrolls: \(gradient.summary)")
    fill.selectItem(at: 0)
    try uiSend(fill, "\(tag) \(name) \(label) Color")
    let back = styleFitRead(sheet, parent: parent)
    notes.append("\(name) Color again \(back.summary)")
    findings.check(abs(back.frame - color.frame) <= 1,
                   "\(name) Color again: \(back.summary), at first \(color.summary)")
    try styleFitCancel(sheet, tag)
    return notes
}
