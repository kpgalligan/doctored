import AppKit

// The Layers panel's header: "layers panel header rows" (the BLEND, OPACITY and FILL rows laid out
// as one column at two widths, and every blend-mode title fitting the pop-up), "layers panel fill
// row" (the Fill row enabled, or "—", on every colour mode, and reading a fill MCP set), and the
// Fill scrub as one undo step and one recorded `set_layer_style`: "layers panel fill scrub 8" (the
// byte live edit) and "layers panel fill scrub typed" (the typed session at 16 and 32 bits,
// Grayscale, Lab and CMYK). The private header views are read by reflection; the Fill row by its
// accessibility identifiers. No window is shown on screen and no event is posted.

private final class HeaderFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func row(_ what: String, _ body: () throws -> Void) {
        do { try body() } catch { failures.append("\(what): \(error)") }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// The panel's private view `name`, by reflection.
private func lphPrivate<T>(_ panel: LayersPanelViewController, _ name: String, as type: T.Type) throws -> T {
    guard let value = Mirror(reflecting: panel).children.first(where: { $0.label == name })?.value as? T
    else { throw ProbeFailure(description: "the panel has no \(name)") }
    return value
}

/// The non-editable label reading `text` (a micro label's upper-cased string).
private func lphLabel(_ root: NSView, _ text: String) throws -> NSTextField {
    guard let label = uiViews(root, as: NSTextField.self).first(where: {
        !$0.isEditable && $0.stringValue == text
    }) else { throw ProbeFailure(description: "no \(text) label") }
    return label
}

/// The layer's fill, at the precision a check compares it.
private func lphFill(_ document: ImageDocument, _ index: Int) -> Double {
    document.doc?.layerFillOpacity(index) ?? -1
}

/// The editor's Layers panel, loaded and reloaded.
private func lphPanel(_ controller: EditorViewController) throws -> LayersPanelViewController {
    guard let panel = controller.layersPanel else { throw ProbeFailure(description: "no Layers panel") }
    _ = panel.view
    panel.reload()
    return panel
}

/// "layers panel header rows": a standalone panel at 304 and 240 pt in the app's font, and at 304
/// in the probe's own.
func verifyLayersPanelHeaderRows() throws {
    let findings = HeaderFindings("[layers panel header rows]")
    let document = try fixture(width: 96, height: 72)
    defer { document.close() }
    _ = try editor(document)
    // A group, made active below, so the blend pop-up offers Pass Through beside every mode.
    _ = try agentOK("new_layer", document, ["name": "Top"])
    let grouped = try agentOK("group_layers", document, ["layers": [1]])
    guard let group = grouped["group"] as? Int ?? grouped["layer"] as? Int else {
        throw ProbeFailure(description: "group_layers gave no group: \(grouped)")
    }
    document.setLayerSelection(.single(group))
    try cardWithAppFont {
        for width in [304.0, 240.0] {
            findings.row("\(Int(width)) pt, app font") {
                try lphHeaderRows(document, width: width, "\(Int(width)) pt, app font", findings)
            }
        }
    }
    findings.row("304 pt, probe font") {
        try lphHeaderRows(document, width: 304, "304 pt, probe font", findings)
    }
    try findings.finish()
    print("PASS: layers panel header rows — at 304 and 240 pt in the app's font and at 304 in the "
        + "probe's, BLEND, OPACITY and FILL lead at 12, the blend container and both sliders share "
        + "one column, the rows run blend, opacity, fill, filter bar without overlapping or leaving "
        + "the panel, and every blend-mode title, Pass Through included, fits the pop-up")
}

/// One width: the panel as a never-shown borderless window's content, laid out once.
private func lphHeaderRows(_ document: ImageDocument, width: Double, _ at: String,
                           _ findings: HeaderFindings) throws {
    let panel = LayersPanelViewController()
    panel.document = document
    let window = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: width, height: 600),
                          styleMask: [.borderless], backing: .buffered, defer: true)
    window.isReleasedWhenClosed = false
    window.contentViewController = panel
    window.setContentSize(NSSize(width: width, height: 600))
    defer {
        window.contentViewController = nil
        panel.releaseForWindowClose()
    }
    let root = panel.view
    panel.reload()
    root.layoutSubtreeIfNeeded()
    try require(!root.isFlipped, "\(at): the panel's root is flipped")
    let blendTitle = try lphLabel(root, "BLEND")
    let opacityTitle = try lphLabel(root, "OPACITY")
    let fillTitle = try lphLabel(root, "FILL")
    let popup = try uiControl(root, id: "layers.blendMode", as: NSPopUpButton.self)
    let container = try lphPrivate(panel, "blendContainer", as: NSView.self)
    let opacity = try lphPrivate(panel, "opacitySlider", as: NSSlider.self)
    let opacityValue = try lphPrivate(panel, "opacityValueLabel", as: NSTextField.self)
    let fill = try uiControl(root, id: "layers.fill", as: NSSlider.self)
    let fillValue = try uiControl(root, id: "layers.fillValue", as: NSTextField.self)
    let search = try uiControl(root, id: "layers.filter.name", as: NSSearchField.self)
    // Alignment rects in the root's (unflipped) coordinates.
    func rect(_ view: NSView) -> NSRect {
        root.convert(view.alignmentRect(forFrame: view.frame), from: view.superview)
    }
    for (name, label) in [("BLEND", blendTitle), ("OPACITY", opacityTitle), ("FILL", fillTitle)] {
        findings.check(abs(rect(label).minX - 12) <= 0.5, "\(at): \(name) leads at \(rect(label).minX)")
    }
    let column = rect(opacity).minX
    findings.check(abs(rect(container).minX - column) <= 0.5 && abs(rect(fill).minX - column) <= 0.5,
                   "\(at): the blend container leads at \(rect(container).minX), the opacity slider "
                   + "at \(column), the fill slider at \(rect(fill).minX)")
    let order: [(String, NSView)] = [("blend", container), ("opacity", opacity), ("fill", fill),
                                      ("filter bar", search)]
    for i in 1..<order.count {
        findings.check(rect(order[i - 1].1).minY >= rect(order[i].1).maxY - 0.5,
                       "\(at): the \(order[i - 1].0) row \(rect(order[i - 1].1)) is not above the "
                       + "\(order[i].0) row \(rect(order[i].1))")
    }
    let views: [(String, NSView)] = [
        ("BLEND", blendTitle), ("blend container", container), ("OPACITY", opacityTitle),
        ("opacity slider", opacity), ("opacity value", opacityValue), ("FILL", fillTitle),
        ("fill slider", fill), ("fill value", fillValue), ("filter field", search),
    ]
    let bounds = root.bounds.insetBy(dx: -0.5, dy: -0.5)
    for (name, view) in views {
        findings.check(bounds.contains(rect(view)), "\(at): the \(name) \(rect(view)) leaves the panel")
    }
    for i in views.indices {
        for j in views.indices where j > i {
            let a = rect(views[i].1).insetBy(dx: 0.5, dy: 0.5)
            let b = rect(views[j].1).insetBy(dx: 0.5, dy: 0.5)
            findings.check(!a.intersects(b), "\(at): the \(views[i].0) \(rect(views[i].1)) and the "
                           + "\(views[j].0) \(rect(views[j].1)) overlap")
        }
    }
    // Every title the group's menu offers, Pass Through first.
    let titles = popup.itemArray.filter { !$0.isSeparatorItem }.map(\.title)
    findings.check(titles.first == DrBlendMode.displayName(for: DR_BLEND_PASS_THROUGH),
                   "\(at): the group's blend menu starts \(titles.first ?? "nothing")")
    guard let cell = popup.cell as? NSPopUpButtonCell, let font = popup.font else {
        throw ProbeFailure(description: "\(at): the blend pop-up has no cell or font")
    }
    for title in titles {
        popup.selectItem(withTitle: title)
        let room = cell.titleRect(forBounds: popup.bounds).width
        let needed = (title as NSString).size(withAttributes: [.font: font]).width
        findings.check(needed <= room, "\(at): \"\(title)\" needs \(needed) pt of the pop-up's "
                       + "\(room) pt title rect")
    }
}

/// "layers panel fill row": the editor panel's Fill row on every colour mode, and a fill set over
/// MCP read back.
func verifyLayersPanelFillRow() throws {
    let tag = "[layers panel fill row]"
    let findings = HeaderFindings(tag)
    for row in colourModeRows() {
        findings.row(row.name) {
            let opened = try openColourModeRow(row, tag: tag)
            defer { opened.document.close() }
            let panel = try lphPanel(opened.controller)
            let slider = try uiControl(panel.view, id: "layers.fill", as: NSSlider.self)
            let value = try uiControl(panel.view, id: "layers.fillValue", as: NSTextField.self)
            let refuses = row.name == "Indexed" || row.name == "Bitmap"
            findings.check(slider.isEnabled == !refuses,
                           "\(row.name): the Fill slider is \(slider.isEnabled ? "enabled" : "disabled")")
            findings.check(value.stringValue == (refuses ? "—" : "100%"),
                           "\(row.name): the Fill value reads \"\(value.stringValue)\"")
            guard row.name == "RGB 8" else { return }
            _ = try agentOK("set_layer_style", opened.document,
                            ["layer": opened.document.activeLayerIndex, "style": ["fill_opacity": 0.4]])
            panel.reload()
            findings.check(value.stringValue == "40%",
                           "RGB 8: after set_layer_style fill 0.4 the value reads \"\(value.stringValue)\"")
            findings.check(abs(panel.fillSliderValue - 0.4) < 1e-6,
                           "RGB 8: after set_layer_style fill 0.4 the slider is at \(panel.fillSliderValue)")
        }
    }
    try findings.finish()
    print("PASS: layers panel fill row — enabled at 100% on RGB, Grayscale, Duotone, Lab and CMYK at "
        + "every depth they have, disabled with \"—\" on Indexed and Bitmap, and 40% after "
        + "set_layer_style fill_opacity 0.4")
}

/// The recorded `set_layer_style` steps of `steps`, each with its style's fill and its layer's name.
private func lphStyleSteps(_ steps: [ActionStep]) -> [(fill: Double?, layer: String?)] {
    steps.filter { $0.tool == "set_layer_style" }.map { step in
        let style = step.arguments["style"] as? [String: Any]
        let layer = (step.arguments["layer"] as? [String: Any])?["$layer"] as? [String: Any]
        return ((style?["fill_opacity"] as? NSNumber)?.doubleValue, layer?["name"] as? String)
    }
}

/// A style with everything but its fill reset to 1, so two styles compare by their effects.
private func lphEffects(_ style: LayerStyle?) -> LayerStyle? {
    guard var style else { return nil }
    style.fillOpacity = 1
    return style
}

/// "layers panel fill scrub 8": the byte live edit — live ticks, one step, one recorded
/// `set_layer_style`, undo, a no-move click and a two-layer selection.
func verifyLayersPanelFillScrub8() throws {
    let tag = "[layers panel fill scrub 8]"
    let findings = HeaderFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        document.close()
    }
    let controller = try editor(document)
    let shadow: [String: Any] = ["effects": [[
        "type": "drop_shadow", "angle": 90, "use_global_light": false, "distance": 6, "size": 8,
    ]]]
    let idx = document.activeLayerIndex
    _ = try agentOK("set_layer_style", document, ["layer": idx, "style": shadow])
    document.undoManager?.removeAllActions()
    let panel = try lphPanel(controller)
    guard let styled = document.doc?.layerStylePayload(idx), !styled.dropShadows.isEmpty else {
        throw ProbeFailure(description: "\(tag) the drop shadow did not land")
    }
    let name = document.doc?.layerInfo(idx)?.name
    let entries = document.history.cursor

    findings.row("the scrub") {
        ActionRecorder.shared.start()
        panel.scrubFill(0.6, ended: false)
        findings.check(document.isLiveEditing, "a non-ended tick is not a live edit")
        findings.check(abs(lphFill(document, idx) - 0.6) < 1e-6,
                       "a non-ended tick left the fill at \(lphFill(document, idx))")
        findings.check(document.history.cursor == entries && document.undoManager?.canUndo != true,
                       "a non-ended tick made an undo step")
        panel.scrubFill(0.4, ended: true)
        let steps = ActionRecorder.shared.stop()
        findings.check(!document.isLiveEditing, "the ended tick left the live edit open")
        findings.check(abs(lphFill(document, idx) - 0.4) < 1e-6,
                       "the ended tick left the fill at \(lphFill(document, idx))")
        findings.check(lphEffects(document.doc?.layerStylePayload(idx)) == lphEffects(styled),
                       "the scrub changed the layer's effects")
        findings.check(document.history.cursor == entries + 1
                       && document.undoManager?.undoActionName == "Layer Fill Opacity",
                       "the scrub made \(document.history.cursor - entries) steps, the last "
                       + "\"\(document.undoManager?.undoActionName ?? "none")\"")
        let recorded = lphStyleSteps(steps)
        findings.check(recorded.count == 1 && abs((recorded.first?.fill ?? -1) - 0.4) < 1e-6
                       && recorded.first?.layer == name,
                       "the scrub recorded \(steps.map(\.tool)) with \(recorded), want one "
                       + "set_layer_style fill 0.4 on \(name ?? "?")")
        document.undoManager?.undo()
        findings.check(abs(lphFill(document, idx) - 1) < 1e-6
                       && document.doc?.layerStylePayload(idx)?.dropShadows.isEmpty == false,
                       "undo left the fill at \(lphFill(document, idx)) with style "
                       + "\(document.doc?.layerStyle(idx) ?? "none")")
    }

    findings.row("an unstyled layer") {
        _ = try agentOK("new_layer", document, ["name": "Plain"])
        let plain = document.activeLayerIndex
        panel.reload()
        document.undoManager?.removeAllActions()
        let before = document.history.cursor
        // A no-move click: the slider's value is the layer's.
        panel.scrubFill(1, ended: true)
        findings.check(document.history.cursor == before && !document.isLiveEditing,
                       "a no-move click made \(document.history.cursor - before) steps")
        panel.scrubFill(0.5, ended: false)
        panel.scrubFill(0.5, ended: true)
        findings.check(document.doc?.layerHasStyle(plain) == true
                       && abs(lphFill(document, plain) - 0.5) < 1e-6,
                       "the unstyled layer's scrub left fill \(lphFill(document, plain))")
        document.undoManager?.undo()
        findings.check(document.doc?.layerHasStyle(plain) == false,
                       "undo left the unstyled layer with style \(document.doc?.layerStyle(plain) ?? "none")")
    }

    findings.row("two layers") {
        guard let count = document.doc?.layerCount, count >= 2 else {
            throw ProbeFailure(description: "the document holds no second layer")
        }
        let pair = LayerSelection(primary: count - 1, others: [idx])
        document.setLayerSelection(pair)
        panel.reload()
        let before = document.history.cursor
        ActionRecorder.shared.start()
        panel.scrubFill(0.3, ended: false)
        panel.scrubFill(0.3, ended: true)
        let steps = ActionRecorder.shared.stop()
        findings.check(pair.all.allSatisfy { abs(lphFill(document, $0) - 0.3) < 1e-6 },
                       "the pair's fills are \(pair.all.map { lphFill(document, $0) })")
        findings.check(document.history.cursor == before + 1,
                       "the pair's scrub made \(document.history.cursor - before) steps")
        findings.check(steps.map(\.tool) == [ActionStep.unrecordedTool],
                       "the pair's scrub recorded \(steps.map(\.tool))")
    }
    try findings.finish()
    print("PASS: layers panel fill scrub 8 — a live tick sets the fill with no step, the ended tick "
        + "leaves fill 0.4 and the drop shadow, one Layer Fill Opacity step and one set_layer_style "
        + "fill 0.4 naming the layer, undo restores fill 1 with the shadow and an unstyled layer "
        + "unstyled, a no-move click makes no step, and two layers take one step recorded as a "
        + "placeholder")
}

/// "layers panel fill scrub typed": the typed session at 16 bits, one ended tick at 32 bits, on
/// Grayscale 8, Lab 8 and CMYK 8, and the Opacity drag unchanged at 16 bits.
func verifyLayersPanelFillScrubTyped() throws {
    let tag = "[layers panel fill scrub typed]"
    let findings = HeaderFindings(tag)
    defer { if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() } }
    let alerts = AutomationAlerts.recorded.count

    findings.row("16-bit") {
        let deep = try precisionFixture(width: 64, height: 48)
        defer { deep.close() }
        let controller = try editor(deep)
        let panel = try lphPanel(controller)
        let idx = deep.activeLayerIndex
        let name = deep.doc?.layerInfo(idx)?.name
        deep.undoManager?.removeAllActions()
        let base = deep.doc
        let entries = deep.history.cursor
        ActionRecorder.shared.start()
        panel.scrubFill(0.5, ended: false)
        findings.check(deep.doc === base, "a non-ended typed tick changed the document")
        findings.check(controller.precisionOpacityDrag?.property == .fill,
                       "the typed session is \(String(describing: controller.precisionOpacityDrag?.property))")
        try pumpUntil({ controller.canvas.previewImage != nil }, seconds: 20)
        panel.scrubFill(0.5, ended: true)
        let steps = ActionRecorder.shared.stop()
        findings.check(abs(lphFill(deep, idx) - 0.5) < 1e-6, "the typed fill is \(lphFill(deep, idx))")
        findings.check(deep.history.cursor == entries + 1
                       && deep.undoManager?.undoActionName == "Layer Fill Opacity",
                       "the typed scrub made \(deep.history.cursor - entries) steps, the last "
                       + "\"\(deep.undoManager?.undoActionName ?? "none")\"")
        let recorded = lphStyleSteps(steps)
        findings.check(recorded.count == 1 && abs((recorded.first?.fill ?? -1) - 0.5) < 1e-6
                       && recorded.first?.layer == name,
                       "the typed scrub recorded \(steps.map(\.tool)) with \(recorded)")
        findings.check(controller.precisionOpacityDrag == nil, "the typed session outlived its release")
        findings.check(controller.canvas.previewImage == nil, "the release left a preview")
        deep.undoManager?.undo()
        findings.check(abs(lphFill(deep, idx) - 1) < 1e-6 && deep.doc?.layerHasStyle(idx) == false,
                       "undo left the typed fill at \(lphFill(deep, idx))")

        // The Opacity drag at 16 bits: one Layer Opacity step, the fill untouched.
        let opacityEntries = deep.history.cursor
        panel.scrubOpacity(0.5, ended: false)
        panel.scrubOpacity(0.5, ended: true)
        findings.check(deep.history.cursor == opacityEntries + 1
                       && deep.undoManager?.undoActionName == "Layer Opacity",
                       "the 16-bit opacity drag made \(deep.history.cursor - opacityEntries) "
                       + "steps, the last \"\(deep.undoManager?.undoActionName ?? "none")\"")
        findings.check(abs(Double(deep.doc?.layerInfo(idx)?.opacity ?? 0) - 0.5) < 1e-6
                       && abs(lphFill(deep, idx) - 1) < 1e-6,
                       "the 16-bit opacity drag left opacity \(deep.doc?.layerInfo(idx)?.opacity ?? 0) "
                       + "and fill \(lphFill(deep, idx))")
    }

    for row in colourModeRows() where ["RGB 32", "Grayscale 8", "Lab 8", "CMYK 8"].contains(row.name) {
        findings.row(row.name) {
            let opened = try openColourModeRow(row, tag: tag)
            defer { opened.document.close() }
            let document = opened.document
            let panel = try lphPanel(opened.controller)
            let idx = document.activeLayerIndex
            document.undoManager?.removeAllActions()
            let entries = document.history.cursor
            panel.scrubFill(0.25, ended: true)
            findings.check(abs(lphFill(document, idx) - 0.25) < 1e-6,
                           "\(row.name): the fill is \(lphFill(document, idx))")
            findings.check(document.history.cursor == entries + 1
                           && document.undoManager?.undoActionName == "Layer Fill Opacity",
                           "\(row.name): \(document.history.cursor - entries) steps, the last "
                           + "\"\(document.undoManager?.undoActionName ?? "none")\"")
            findings.check(opened.controller.precisionOpacityDrag == nil,
                           "\(row.name): the session outlived its release")
        }
    }
    findings.check(AutomationAlerts.recorded.count == alerts,
                   "the typed scrubs presented \(AutomationAlerts.recorded.suffix(3))")
    try findings.finish()
    print("PASS: layers panel fill scrub typed — at 16 bits a live tick previews through a .fill "
        + "session and leaves the document, the release sets fill 0.5 as one Layer Fill Opacity "
        + "step recorded as set_layer_style and undo restores it; one ended tick sets the fill on "
        + "RGB 32, Grayscale 8, Lab 8 and CMYK 8; the 16-bit Opacity drag is still one Layer "
        + "Opacity step")
}
