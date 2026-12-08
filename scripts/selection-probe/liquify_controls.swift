import AppKit

// "liquify controls": the Liquify workspace's controls. Tool, Size, Pressure and Density sit on one
// label / slider / field grid; the preview takes the keyboard when the sheet opens and on a press;
// with it focused, [ and ] step Size, a tool's letter chooses the tool, and View ▸ Zoom In, Zoom Out,
// Actual Size and Zoom to Fit act on the preview; the pop-up and the tooltips show those keys, and
// Return and Escape stay Apply's and Cancel's; and a dwelling tool dabs about three times a second,
// also while the pointer trembles by less than the distance a stroke keeps. Everything goes through
// the controller's own entry points and its window's responder chain, with synthesized events handed
// straight to a responder (nothing is posted); controls are found by identifier or title, and the
// dwell timer and the readout by reflection. Every failed check is collected, so one run names them all.

/// A run's failed checks, collected so one run names every one of them.
private final class ControlsFindings {
    private var failures: [String] = []

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else { throw ProbeFailure(description: failures.joined(separator: " ;; ")) }
    }
}

/// The letter each listed tool answers to, pinned here rather than read from the product.
private let controlsLetters: [(tool: LiquifyTool, letter: String, keyCode: UInt16)] = [
    (.forwardWarp, "w", 13), (.reconstruct, "r", 15), (.twirlClockwise, "t", 17), (.pucker, "p", 35),
    (.bloat, "b", 11), (.freeze, "f", 3), (.thaw, "d", 2),
]

/// `object`'s stored property `label`, by reflection, an Optional unwrapped.
private func controlsMember<T>(_ object: Any, _ label: String, as type: T.Type) -> T? {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == label })?.value
    else { return nil }
    let mirror = Mirror(reflecting: value)
    if mirror.displayStyle == .optional { return mirror.children.first?.value as? T }
    return value as? T
}

private func controlsControl<T: NSView>(_ sheet: LiquifySheetController,
                                        _ id: String, as type: T.Type) throws -> T {
    guard let value = allViews(sheet.view).first(where: { $0.identifier?.rawValue == "liquify.\(id)" }) as? T else {
        throw ProbeFailure(description: "Missing liquify control \(id)")
    }
    return value
}

/// The sheet's label that reads `title`.
private func controlsLabel(_ sheet: LiquifySheetController, _ title: String) -> NSTextField? {
    allViews(sheet.view).compactMap { $0 as? NSTextField }.first { !$0.isEditable && $0.stringValue == title }
}

/// A control's alignment rect in window coordinates: NSGridView lines controls up by alignment
/// rect, and a pop-up's and a slider's insets differ, so their frames would not share an edge.
private func controlsRect(_ view: NSView) -> CGRect? {
    guard let parent = view.superview else { return nil }
    return parent.convert(view.alignmentRect(forFrame: view.frame), to: nil)
}

private func controlsKey(_ characters: String, keyCode: UInt16, flags: NSEvent.ModifierFlags = [],
                         window: NSWindow) throws -> NSEvent {
    guard let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
                                       windowNumber: window.windowNumber, context: nil, characters: characters,
                                       charactersIgnoringModifiers: characters, isARepeat: false,
                                       keyCode: keyCode) else {
        throw ProbeFailure(description: "Could not build the key event \(characters)")
    }
    return event
}

private func controlsMouse(_ kind: NSEvent.EventType, _ point: CGPoint, in view: NSView) throws -> NSEvent {
    guard let window = view.window,
          let event = NSEvent.mouseEvent(with: kind, location: view.convert(point, to: nil), modifierFlags: [],
                                         timestamp: 0, windowNumber: window.windowNumber, context: nil,
                                         eventNumber: 1, clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "Could not build the preview's mouse event")
    }
    return event
}

private func controlsName(_ responder: NSResponder?) -> String {
    responder.map { String(describing: type(of: $0)) } ?? "nothing"
}

/// Size, Pressure and Density on rows of label, slider and field, the fields and the sliders each
/// at one x, the labels ending at one x, and the Tool pop-up starting where the sliders start.
private func verifyControlsLayout(_ sheet: LiquifySheetController, _ findings: ControlsFindings) throws {
    var fields: [CGRect] = [], sliders: [CGRect] = [], labelEnds: [CGFloat] = []
    for (id, title) in [("size", "Size (px)"), ("pressure", "Pressure (%)"), ("density", "Density (%)")] {
        let field = try controlsControl(sheet, id, as: NSTextField.self)
        let slider = try controlsControl(sheet, "\(id).slider", as: NSSlider.self)
        guard let label = controlsLabel(sheet, title) else {
            findings.check(false, "The sheet has no label \(title)")
            continue
        }
        guard let fieldRect = controlsRect(field), let sliderRect = controlsRect(slider),
              let labelRect = controlsRect(label) else {
            findings.check(false, "The \(id) row has a control with no superview")
            continue
        }
        fields.append(fieldRect); sliders.append(sliderRect); labelEnds.append(labelRect.maxX)
        findings.check(abs(sliderRect.midY - fieldRect.midY) <= 2,
                       "The \(id) slider's middle is at y \(sliderRect.midY), its field's at \(fieldRect.midY): not one row")
        findings.check(sliderRect.maxX <= fieldRect.minX,
                       "The \(id) slider ends at x \(sliderRect.maxX), past its field's start at \(fieldRect.minX)")
        findings.check(abs(labelRect.midY - sliderRect.midY) <= 2 && labelRect.maxX <= sliderRect.minX,
                       "The label \(title) (x \(labelRect.minX)…\(labelRect.maxX), middle y \(labelRect.midY)) is not before its slider on its row (x \(sliderRect.minX), middle y \(sliderRect.midY))")
    }
    let tool = try controlsControl(sheet, "tool", as: NSPopUpButton.self)
    if let toolLabel = controlsLabel(sheet, "Tool"), let labelRect = controlsRect(toolLabel),
       let toolRect = controlsRect(tool) {
        labelEnds.append(labelRect.maxX)
        findings.check(abs(labelRect.midY - toolRect.midY) <= 2 && labelRect.maxX <= toolRect.minX,
                       "The label Tool (x \(labelRect.minX)…\(labelRect.maxX), middle y \(labelRect.midY)) is not before the Tool pop-up on its row (x \(toolRect.minX), middle y \(toolRect.midY))")
        if let first = sliders.first {
            findings.check(abs(toolRect.minX - first.minX) <= 0.5,
                           "The Tool pop-up starts at x \(toolRect.minX), the sliders at \(first.minX)")
        }
    } else {
        findings.check(false, "The Tool pop-up or its label is missing or has no superview")
    }
    if let first = fields.first {
        findings.check(fields.allSatisfy { abs($0.minX - first.minX) <= 0.5 },
                       "The fields start at x \(fields.map(\.minX)), not at one x")
    }
    if let first = sliders.first {
        findings.check(sliders.allSatisfy { abs($0.minX - first.minX) <= 0.5 },
                       "The sliders start at x \(sliders.map(\.minX)), not at one x")
    }
    if let first = labelEnds.first {
        findings.check(labelEnds.allSatisfy { abs($0 - first) <= 0.5 },
                       "The labels end at x \(labelEnds), not at one x")
    }
}

/// The preview holds the keyboard at open, and takes it back from a field on a press.
private func verifyControlsFocus(_ sheet: LiquifySheetController, _ findings: ControlsFindings) throws {
    guard let window = sheet.view.window else { throw ProbeFailure(description: "The Liquify sheet has no window") }
    try? pumpUntil({ window.firstResponder === sheet.canvasView }, seconds: 2,
                   message: "the Liquify preview to take the keyboard")
    findings.check(window.firstResponder === sheet.canvasView,
                   "At open the sheet's first responder is \(controlsName(window.firstResponder)), not the preview")
    window.makeFirstResponder(try controlsControl(sheet, "size", as: NSTextField.self))
    let point = CGPoint(x: 700, y: 495)
    sheet.canvasView.mouseDown(with: try controlsMouse(.leftMouseDown, point, in: sheet.canvasView))
    sheet.canvasView.mouseUp(with: try controlsMouse(.leftMouseUp, point, in: sheet.canvasView))
    findings.check(window.firstResponder === sheet.canvasView,
                   "After a press in the preview the first responder is \(controlsName(window.firstResponder)), not the preview")
    sheet.undoStrokeClicked(nil)
}

/// [ and ] step Size, each letter chooses its tool, ⌘B does nothing, and the pop-up's items, the
/// tooltips and Apply's and Cancel's keys show the keys.
private func verifyControlsKeys(_ sheet: LiquifySheetController, _ findings: ControlsFindings) throws {
    guard let window = sheet.view.window else { throw ProbeFailure(description: "The Liquify sheet has no window") }
    let field = try controlsControl(sheet, "size", as: NSTextField.self)
    let slider = try controlsControl(sheet, "size.slider", as: NSSlider.self)
    let popup = try controlsControl(sheet, "tool", as: NSPopUpButton.self)
    func press(_ characters: String, _ keyCode: UInt16, _ flags: NSEvent.ModifierFlags = []) throws {
        window.firstResponder?.keyDown(with: try controlsKey(characters, keyCode: keyCode, flags: flags, window: window))
    }
    findings.check(sheet.session.size == 140, "Size starts at \(sheet.session.size), not 140")
    for (characters, keyCode, expected) in [("]", UInt16(30), 175.0), ("[", UInt16(33), 140.0)] {
        try press(characters, keyCode)
        findings.check(sheet.session.size == expected && field.stringValue == "\(Int(expected))"
                       && slider.doubleValue == expected,
                       "After \(characters) Size is \(sheet.session.size) (field \(field.stringValue), slider \(slider.doubleValue)), not \(Int(expected))")
    }
    // Forward Warp last, so every press changes the tool.
    for entry in controlsLetters.dropFirst() + controlsLetters.prefix(1) {
        try press(entry.letter, entry.keyCode)
        let index = LiquifySheetController.tools.firstIndex(of: entry.tool)
        findings.check(sheet.session.tool == entry.tool && popup.indexOfSelectedItem == index,
                       "\(entry.letter) leaves the tool at \(sheet.session.tool.title) (pop-up item \(popup.indexOfSelectedItem)), not \(entry.tool.title)")
    }
    let before = (sheet.session.tool, popup.indexOfSelectedItem)
    try press("b", 11, .command)
    findings.check(sheet.session.tool == before.0 && popup.indexOfSelectedItem == before.1,
                   "⌘B changes the tool to \(sheet.session.tool.title)")

    var listed: [String] = []
    for entry in controlsLetters {
        guard let index = LiquifySheetController.tools.firstIndex(of: entry.tool), let item = popup.item(at: index) else {
            findings.check(false, "The Tool pop-up does not list \(entry.tool.title)")
            continue
        }
        let letter = entry.letter.uppercased()
        listed.append("\(letter) \(item.title)")
        findings.check(item.keyEquivalent == entry.letter && item.keyEquivalentModifierMask == [],
                       "The pop-up's \(item.title) shows the key \(item.keyEquivalent.debugDescription) with modifiers \(item.keyEquivalentModifierMask.rawValue), not a bare \(entry.letter)")
        findings.check(item.toolTip == "\(item.title) (\(letter))",
                       "The pop-up's \(item.title) has the tooltip \(item.toolTip.debugDescription), not \"\(item.title) (\(letter))\"")
    }
    let toolTip = popup.toolTip ?? ""
    findings.check(listed.allSatisfy { toolTip.contains($0) },
                   "The Tool pop-up's tooltip \(toolTip.debugDescription) does not name every letter: \(listed)")
    for view in [field, slider] as [NSView] {
        findings.check(view.toolTip?.contains("[ and ]") == true,
                       "The Size \(type(of: view)) has the tooltip \(view.toolTip.debugDescription), naming no [ and ]")
    }
    let fit = try controlsControl(sheet, "fit", as: NSView.self)
    let actual = try controlsControl(sheet, "actual", as: NSView.self)
    findings.check(fit.toolTip?.contains("⌘0") == true, "Fit's tooltip \(fit.toolTip.debugDescription) names no ⌘0")
    findings.check(actual.toolTip?.contains("⌘1") == true, "100%'s tooltip \(actual.toolTip.debugDescription) names no ⌘1")
    if let readout = controlsMember(sheet, "zoomLabel", as: NSTextField.self) {
        let tip = readout.toolTip ?? ""
        findings.check(tip.contains("⌘+") && tip.contains("⌘\u{2212}"),
                       "The zoom readout's tooltip \(tip.debugDescription) names no ⌘+ and ⌘−")
    } else {
        findings.check(false, "The Liquify zoom readout is not found")
    }
    let apply = try controlsControl(sheet, "apply", as: NSButton.self)
    let cancel = try controlsControl(sheet, "cancel", as: NSButton.self)
    findings.check(apply.keyEquivalent == "\r" && cancel.keyEquivalent == "\u{1b}",
                   "Apply's key is \(apply.keyEquivalent.debugDescription) and Cancel's \(cancel.keyEquivalent.debugDescription), not Return and Escape")
}

/// View ▸ Zoom In, Zoom Out, Actual Size and Zoom to Fit, sent up the sheet window's responder
/// chain from its first responder as the menu sends them.
private func verifyControlsZoom(_ sheet: LiquifySheetController, _ findings: ControlsFindings) throws {
    guard let window = sheet.view.window, let scroll = sheet.canvasView.enclosingScrollView else {
        throw ProbeFailure(description: "The Liquify preview has no window or scroll view")
    }
    func send(_ action: Selector) -> Bool { window.firstResponder?.tryToPerform(action, with: nil) ?? false }
    sheet.fitClicked(nil)
    let fitted = scroll.magnification
    findings.check(fitted < 1, "At Fit the preview is at \(fitted)x, not under 1")
    let zoomedIn = send(#selector(EditorViewController.zoomInAction(_:)))
    findings.check(zoomedIn && scroll.magnification > fitted + 0.0001,
                   "Zoom In from Fit (\(fitted)x) was \(zoomedIn ? "taken" : "not taken") and leaves \(scroll.magnification)x")
    sheet.fitClicked(nil)
    let zoomedOut = send(#selector(EditorViewController.zoomOutAction(_:)))
    findings.check(zoomedOut && scroll.magnification < fitted - 0.0001,
                   "Zoom Out from Fit (\(fitted)x) was \(zoomedOut ? "taken" : "not taken") and leaves \(scroll.magnification)x")
    let actual = send(#selector(EditorViewController.zoomActualAction(_:)))
    findings.check(actual && abs(scroll.magnification - 1) <= 0.0001,
                   "Actual Size was \(actual ? "taken" : "not taken") and leaves \(scroll.magnification)x")
    let before = scroll.contentView.bounds
    let inFromActual = send(#selector(EditorViewController.zoomInAction(_:)))
    let after = scroll.contentView.bounds
    let moved = hypot(after.midX - before.midX, after.midY - before.midY)
    findings.check(inFromActual && scroll.magnification > 1 + 0.0001,
                   "Zoom In from 100 % was \(inFromActual ? "taken" : "not taken") and leaves \(scroll.magnification)x")
    findings.check(moved <= 2,
                   "Zoom In from 100 % moves the preview's centre \(moved) px, from (\(before.midX), \(before.midY)) to (\(after.midX), \(after.midY))")
    if let readout = controlsMember(sheet, "zoomLabel", as: NSTextField.self) {
        let expected = LiquifySheetController.zoomText(scroll.magnification)
        findings.check(readout.stringValue == expected,
                       "At \(scroll.magnification)x the readout says \(readout.stringValue), not \(expected)")
    }
    let fit = send(#selector(EditorViewController.zoomFitAction(_:)))
    findings.check(fit && abs(scroll.magnification - fitted) <= 0.0001,
                   "Zoom to Fit was \(fit ? "taken" : "not taken") and leaves \(scroll.magnification)x, not \(fitted)x")
}

/// A 2 s hold at the defaults gives six to eight dabs, and a Bloat whose drags tremble by less
/// than the distance a stroke keeps still dabs at each tick, as does a tick after a kept drag's
/// tick; Forward Warp does not dwell.
private func verifyControlsDwell(_ findings: ControlsFindings) throws {
    let document = try fixture(width: 256, height: 192)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try LiquifySheetController(editor: controller)
    try present(sheet, in: controller)
    let size = try controlsControl(sheet, "size", as: NSTextField.self)
    size.stringValue = "40"
    _ = size.sendAction(size.action, to: size.target)
    let popup = try controlsControl(sheet, "tool", as: NSPopUpButton.self)
    guard let bloat = LiquifySheetController.tools.firstIndex(of: .bloat),
          let warp = LiquifySheetController.tools.firstIndex(of: .forwardWarp) else {
        throw ProbeFailure(description: "Liquify lists no Bloat or Forward Warp")
    }
    popup.selectItem(at: bloat)
    _ = popup.sendAction(popup.action, to: popup.target)
    let p = CGPoint(x: 128, y: 96), q = CGPoint(x: 140, y: 96)
    try require(sheet.strokeBegan(at: p, modifiers: []), "A Bloat stroke begins")
    if let timer = controlsMember(sheet, "dwellTimer", as: Timer.self) {
        let dabs = 1 + Int((2 / timer.timeInterval + 1e-9).rounded(.down))
        findings.check((6...8).contains(dabs),
                       "A 2 s hold gives \(dabs) dabs at one dwell every \(timer.timeInterval) s, not 6 to 8")
        timer.fire()
        sheet.strokeMoved(to: CGPoint(x: 129, y: 96))
        timer.fire()
        sheet.strokeMoved(to: CGPoint(x: 128, y: 97))
        timer.fire()
        sheet.strokeMoved(to: q)
        timer.fire()
        timer.fire()
    } else {
        findings.check(false, "A Bloat stroke starts no dwell timer")
    }
    sheet.strokeEnded()
    let points = sheet.session.strokes.last?.points ?? []
    findings.check(points == [p, p, p, p, q, q],
                   "A trembling Bloat hold records \(points), not \([p, p, p, p, q, q])")
    popup.selectItem(at: warp)
    _ = popup.sendAction(popup.action, to: popup.target)
    try require(sheet.strokeBegan(at: p, modifiers: []), "A Forward Warp stroke begins")
    findings.check(controlsMember(sheet, "dwellTimer", as: Timer.self) == nil, "A Forward Warp stroke dwells")
    sheet.strokeEnded()
    try controlsControl(sheet, "cancel", as: NSButton.self).performClick(nil)
    try pumpUntil({ SelectionWorkBudget.scratchBytes == 0 }, message: "the dwell workspace's reservation to release")
}

func verifyLiquifyControls() throws {
    let findings = ControlsFindings()
    let document = try fixture(width: 1400, height: 990)
    defer { document.close() }
    let controller = try editor(document)
    guard let window = controller.view.window else {
        throw ProbeFailure(description: "Liquify controls: the editor has no window")
    }
    window.setContentSize(NSSize(width: 1280, height: 720))
    let sheet = try LiquifySheetController(editor: controller)
    try present(sheet, in: controller)
    sheet.view.window?.layoutIfNeeded()
    try verifyControlsLayout(sheet, findings)
    try verifyControlsFocus(sheet, findings)
    try verifyControlsKeys(sheet, findings)
    try verifyControlsZoom(sheet, findings)
    try controlsControl(sheet, "cancel", as: NSButton.self).performClick(nil)
    try pumpUntil({ SelectionWorkBudget.scratchBytes == 0 }, message: "the controls workspace's reservation to release")
    try verifyControlsDwell(findings)
    try findings.finish()
    print("PASS: Liquify controls: Tool, Size, Pressure and Density on one label, slider and field grid; the preview takes the keyboard at open and on a press; [ and ] step Size, a tool's letter chooses it, and Zoom In, Zoom Out, Actual Size and Zoom to Fit reach the preview; the pop-up and the tooltips show the keys; and a trembling Bloat hold dabs at each third-of-a-second tick")
}
