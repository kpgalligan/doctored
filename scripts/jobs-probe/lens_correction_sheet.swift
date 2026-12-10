import AppKit

// Filters ▸ Lens Correction…'s rows: "lens auto scale" (the Auto Scale checkbox holding Scale at
// the core's fill scale and recording the flag, at 8 and 16 bits), "lens typed values" (typed
// values, arrow steps and the focus rules of the readouts, Angle in tenths) and "lens sheet
// groups" (the five headings, the ten end words, the label and readout on the slider line, the
// sheet's height and the demo driver's slider targets). Every control is driven through its own
// action or the field editor, never by calling a field's own methods.

/// The nine rows' labels, in the sheet's order.
private let lcLabels = ["Distortion:", "Red/Cyan:", "Blue/Yellow:", "Vignette:", "Midpoint:",
                        "Vertical:", "Horizontal:", "Angle:", "Scale:"]

/// The Lens Correction sheet `showLensCorrection(_:)` just presented.
private func lcSheet(_ controller: EditorViewController, _ tag: String) throws -> SliderSheetController {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    controller.showLensCorrection(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? SliderSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Lens Correction sheet") }
    sheet.view.layoutSubtreeIfNeeded()
    return sheet
}

/// The row's slider, by the sheet's order.
private func lcSlider(_ sheet: SliderSheetController, _ label: String) throws -> NSSlider {
    let sliders = uiViews(sheet.view, as: NSSlider.self)
    guard sliders.count == lcLabels.count, let index = lcLabels.firstIndex(of: label) else {
        throw ProbeFailure(description: "the sheet has \(sliders.count) sliders, not nine")
    }
    return sliders[index]
}

/// The row's typed readout.
private func lcField(_ sheet: SliderSheetController, _ label: String) throws -> NSTextField {
    try uiControl(sheet.view, id: "slider-value.\(label)", as: NSTextField.self)
}

/// The slider set to `value` and sent through its own action.
private func lcSet(_ sheet: SliderSheetController, _ label: String, _ value: Double, _ tag: String) throws {
    let slider = try lcSlider(sheet, label)
    slider.doubleValue = value
    try uiSend(slider, "\(tag) \(label) \(value)")
}

/// `field` made first responder: its field editor.
private func lcEdit(_ field: NSTextField, _ what: String) throws -> NSTextView {
    guard let window = field.window, window.makeFirstResponder(field),
          let editor = field.currentEditor() as? NSTextView else {
        throw ProbeFailure(description: "\(what): the field did not start editing")
    }
    return editor
}

/// `text` typed over the whole of `field`'s text, the edit left open.
private func lcType(_ field: NSTextField, _ text: String, _ what: String) throws {
    let editor = try lcEdit(field, what)
    editor.selectAll(nil)
    editor.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
}

/// The sheet's window with no first responder: an open edit ends.
private func lcEndEditing(_ sheet: SliderSheetController) {
    _ = sheet.view.window?.makeFirstResponder(nil)
}

/// Apply through its own action, pumped until the sheet has closed and every worker is done.
private func lcApply(_ sheet: SliderSheetController, _ tag: String) throws {
    guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(tag) the sheet has no Apply")
    }
    try uiSend(apply, "\(tag) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 120)
}

/// Cancel through its own action, pumped until the sheet has closed.
private func lcCancel(_ sheet: SliderSheetController, _ tag: String) throws {
    guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        throw ProbeFailure(description: "\(tag) the sheet has no Cancel")
    }
    try uiSend(cancel, "\(tag) Cancel")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// Whether every border pixel of layer 0 is opaque, at either depth.
private func lcBorderOpaque(_ document: ImageDocument, width: Int, height: Int) throws -> Bool {
    var border: [Int] = []
    for x in 0..<width { border += [x, (height - 1) * width + x] }
    for y in 0..<height { border += [y * width, y * width + width - 1] }
    if document.doc?.isHighDepth == true {
        guard let doc = document.doc else { return false }
        let alpha = try PrecisionScalarOperations.read(doc, target: RasterPlane.alpha.agentName, index: 0).samples
        return alpha.count == width * height && border.allSatisfy { alpha[$0] == 65535 }
    }
    guard let pixels = document.doc?.layerPixels(0), pixels.count == width * height * 4 else { return false }
    return border.allSatisfy { pixels[$0 * 4 + 3] == 255 }
}

/// "lens auto scale": Vertical −50 on a 400 × 300 layer, then Auto Scale: Scale is held at
/// ⌈100 + 0.4 · 50 · 299 / 400⌉ = 115 (the core test's closed form), disabled; unticked it is
/// free at 115; ticked again, Apply is one step recording `auto_scale` and no `scale`, and the
/// layer's border is opaque. At 8 and 16 bits.
func verifyLensAutoScale() throws {
    let tag = "[lens auto scale]"
    var report: [String] = []
    for depth in [8, 16] {
        let what = "\(tag) \(depth)-bit"
        let (width, height) = (400, 300)
        let document = depth == 8 ? try fixture(width: width, height: height)
            : try precisionFixture(width: width, height: height)
        defer {
            if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
            document.close()
        }
        let controller = try editor(document)
        try require((document.doc?.isHighDepth == true) == (depth == 16), "\(what) the fixture's depth")
        let entries = document.history.cursor
        let alerts = AutomationAlerts.recorded.count
        let steps = try uiRecorded {
            let sheet = try lcSheet(controller, what)
            let box = try uiControl(sheet.view, id: "lens-correction.auto-scale", as: NSButton.self)
            try require(box.state == .off, "\(what) Auto Scale opens unticked")
            try lcSet(sheet, "Vertical:", -50, what)
            box.state = .on
            try uiSend(box, "\(what) ticking Auto Scale")
            let scale = try lcSlider(sheet, "Scale:"), field = try lcField(sheet, "Scale:")
            try require(scale.doubleValue == 115 && !scale.isEnabled && !field.isEnabled
                        && field.stringValue == "115%",
                        "\(what) Auto Scale holds Scale at 115, disabled with \"115%\": "
                        + "\(scale.doubleValue) enabled \(scale.isEnabled), field \"\(field.stringValue)\" "
                        + "enabled \(field.isEnabled)")
            box.state = .off
            try uiSend(box, "\(what) unticking Auto Scale")
            try require(scale.isEnabled && field.isEnabled && scale.doubleValue == 115,
                        "\(what) unticked, Scale is free at 115: \(scale.doubleValue) enabled \(scale.isEnabled)")
            box.state = .on
            try uiSend(box, "\(what) ticking Auto Scale again")
            try lcApply(sheet, what)
        }
        try require(document.history.cursor == entries + 1
                    && document.undoManager?.undoActionName == "Lens Correction",
                    "\(what) one \"Lens Correction\" step: \(document.history.entries.map(\.name)) "
                    + "\(uiAlerts())")
        try require(steps.count == 1 && steps[0].tool == "apply_filter"
                    && steps[0].arguments["filter"] as? String == "lens_correction"
                    && steps[0].arguments["auto_scale"] as? Bool == true
                    && steps[0].arguments["scale"] == nil
                    && (steps[0].arguments["vertical_perspective"] as? NSNumber)?.intValue == -50,
                    "\(what) the step records auto_scale true and no scale: "
                    + "\(steps.map { "\($0.tool) \($0.arguments)" })")
        let opaque = try lcBorderOpaque(document, width: width, height: height)
        try require(opaque, "\(what) every border pixel of the layer is opaque")
        try require(AutomationAlerts.recorded.count == alerts, "\(what) no alert: \(uiAlerts())")
        report.append("\(depth)-bit")
    }
    print("PASS: lens auto scale — at \(report.joined(separator: " and ")) on a 400 × 300 layer, "
        + "Vertical −50 then Auto Scale holds Scale at 115 (\"115%\") with the slider and its field "
        + "disabled, unticking frees it at 115, and Apply is one \"Lens Correction\" step recording "
        + "apply_filter lens_correction auto_scale true with no scale, every border pixel opaque")
}

/// "lens typed values": Angle takes "0.5", steps up a tenth and ten tenths through the field
/// editor; Vertical takes "−50", refuses "abc" and clamps "500"; a focused field nobody typed in
/// follows its slider and writes nothing back; a row typed in keeps its text while another row
/// moves; Apply ends an open edit and records what was typed. Then, on a fresh sheet, Scale's
/// field stepped to 115 while edited, Auto Scale's 115 at Vertical −50 (⌈100 + 0.4 · 50 ·
/// 239 / 320⌉), shows "115%" once Auto Scale abandons the edit.
func verifyLensTypedValues() throws {
    let tag = "[lens typed values]"
    let document = try fixture(width: 320, height: 240)
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        document.close()
    }
    let controller = try editor(document)
    let near = { (a: Double, b: Double) in abs(a - b) < 1e-9 }
    let steps = try uiRecorded {
        let sheet = try lcSheet(controller, tag)
        let angle = try lcSlider(sheet, "Angle:"), angleField = try lcField(sheet, "Angle:")
        try require(angleField.stringValue == "0.0°", "\(tag) Angle opens at \"0.0°\": \(angleField.stringValue)")
        try lcType(angleField, "0.5", "\(tag) Angle")
        lcEndEditing(sheet)
        try require(near(angle.doubleValue, 0.5) && angleField.stringValue == "0.5°",
                    "\(tag) typed 0.5: \(angle.doubleValue) \"\(angleField.stringValue)\"")
        var editor = try lcEdit(angleField, "\(tag) Angle")
        editor.doCommand(by: #selector(NSResponder.moveUp(_:)))
        try require(near(angle.doubleValue, 0.6) && editor.string == "0.6°",
                    "\(tag) Up steps a tenth: \(angle.doubleValue) \"\(editor.string)\"")
        editor.doCommand(by: #selector(NSResponder.moveUpAndModifySelection(_:)))
        try require(near(angle.doubleValue, 1.6) && editor.string == "1.6°",
                    "\(tag) Shift-Up steps ten tenths: \(angle.doubleValue) \"\(editor.string)\"")
        lcEndEditing(sheet)
        try require(near(angle.doubleValue, 1.6) && angleField.stringValue == "1.6°",
                    "\(tag) ending the stepped edit keeps 1.6: \(angle.doubleValue) \"\(angleField.stringValue)\"")

        let vertical = try lcSlider(sheet, "Vertical:"), verticalField = try lcField(sheet, "Vertical:")
        try lcType(verticalField, "\u{2212}50", "\(tag) Vertical")
        lcEndEditing(sheet)
        try require(vertical.doubleValue == -50 && verticalField.stringValue == "-50",
                    "\(tag) typed −50: \(vertical.doubleValue) \"\(verticalField.stringValue)\"")
        try lcType(verticalField, "abc", "\(tag) Vertical")
        lcEndEditing(sheet)
        try require(vertical.doubleValue == -50 && verticalField.stringValue == "-50",
                    "\(tag) \"abc\" changes nothing: \(vertical.doubleValue) \"\(verticalField.stringValue)\"")
        try lcType(verticalField, "500", "\(tag) Vertical")
        lcEndEditing(sheet)
        try require(vertical.doubleValue == 100 && verticalField.stringValue == "+100",
                    "\(tag) \"500\" clamps to 100: \(vertical.doubleValue) \"\(verticalField.stringValue)\"")

        // A focused field nobody typed in follows its own slider and writes nothing back.
        let distortion = try lcSlider(sheet, "Distortion:")
        let distortionField = try lcField(sheet, "Distortion:")
        editor = try lcEdit(distortionField, "\(tag) Distortion")
        try lcSet(sheet, "Distortion:", 40, tag)
        try require(editor.string == "+40", "\(tag) the focused Distortion field shows its slider's +40: "
                    + "\"\(editor.string)\"")
        lcEndEditing(sheet)
        try require(distortion.doubleValue == 40 && distortionField.stringValue == "+40",
                    "\(tag) ending the untyped edit keeps 40: \(distortion.doubleValue) "
                    + "\"\(distortionField.stringValue)\"")

        // A row typed in keeps its text while another row moves; Apply ends the edit.
        try lcType(angleField, "2.5", "\(tag) Angle")
        try lcSet(sheet, "Distortion:", 45, tag)
        try lcSet(sheet, "Distortion:", 40, tag)
        editor = try lcUnwrap(angleField.currentEditor() as? NSTextView, "\(tag) Angle is still edited")
        try require(editor.string == "2.5", "\(tag) Angle keeps its typed \"2.5\" while Distortion moves: "
                    + "\"\(editor.string)\"")
        try lcApply(sheet, tag)
    }
    try require(steps.count == 1 && steps[0].tool == "apply_filter"
                && (steps[0].arguments["angle"] as? NSNumber)?.doubleValue == 2.5
                && (steps[0].arguments["distortion"] as? NSNumber)?.intValue == 40
                && (steps[0].arguments["vertical_perspective"] as? NSNumber)?.intValue == 100,
                "\(tag) Apply records angle 2.5, distortion 40 and vertical 100: "
                + "\(steps.map { "\($0.tool) \($0.arguments)" })")

    // An edit Auto Scale abandons shows the pinned value, here the value the edit stepped to.
    let sheet = try lcSheet(controller, tag)
    try lcSet(sheet, "Vertical:", -50, tag)
    let scale = try lcSlider(sheet, "Scale:"), scaleField = try lcField(sheet, "Scale:")
    let editor = try lcEdit(scaleField, "\(tag) Scale")
    editor.doCommand(by: #selector(NSResponder.moveUpAndModifySelection(_:)))
    for _ in 0..<5 { editor.doCommand(by: #selector(NSResponder.moveUp(_:))) }
    try require(scale.doubleValue == 115 && editor.string == "115%",
                "\(tag) Shift-Up and five Ups step Scale to 115: \(scale.doubleValue) \"\(editor.string)\"")
    let box = try uiControl(sheet.view, id: "lens-correction.auto-scale", as: NSButton.self)
    box.state = .on
    try uiSend(box, "\(tag) ticking Auto Scale while Scale is edited")
    try require(scaleField.currentEditor() == nil && !scale.isEnabled && !scaleField.isEnabled
                && scale.doubleValue == 115 && scaleField.stringValue == "115%",
                "\(tag) Auto Scale ends the edit and shows its 115 as \"115%\", disabled: "
                + "\(scale.doubleValue) enabled \(scale.isEnabled), field \"\(scaleField.stringValue)\" "
                + "enabled \(scaleField.isEnabled) editing \(scaleField.currentEditor() != nil)")
    try lcCancel(sheet, tag)
    print("PASS: lens typed values — Angle takes \"0.5\" (0.5°), Up makes it 0.6° and Shift-Up 1.6° "
        + "through the field editor; Vertical takes \"−50\", refuses \"abc\" and clamps \"500\" to "
        + "+100; a focused, untyped Distortion field follows its slider to +40 and keeps it when "
        + "editing ends; a typed \"2.5\" in Angle survives Distortion moving, and Apply ends that "
        + "edit and records angle 2.5, distortion 40, vertical 100; Scale stepped to 115 in its "
        + "field reads \"115%\", disabled, once Auto Scale pins it there")
}

/// `value` unwrapped, or a failure saying `message`.
private func lcUnwrap<T>(_ value: T?, _ message: String) throws -> T {
    guard let value else { throw ProbeFailure(description: message) }
    return value
}

/// `view`'s frame in its window's coordinates.
private func lcFrame(_ view: NSView) -> NSRect { view.convert(view.bounds, to: nil) }

/// "lens sheet groups": at 8 and 16 bits on a picture with no EXIF, the five headings in order,
/// each above its group's first label; the ten end words under their sliders; every row's label
/// and readout centred on its slider within 3 pt; the sheet's fitting height at most 668 pt; and
/// the demo driver finding all nine sliders by label.
func verifyLensSheetGroups() throws {
    let tag = "[lens sheet groups]"
    let headings: [(String, String)] = [("DISTORTION", "Distortion:"), ("CHROMATIC ABERRATION", "Red/Cyan:"),
                                        ("VIGNETTE", "Vignette:"), ("PERSPECTIVE", "Vertical:"),
                                        ("TRANSFORM", "Angle:")]
    let ends: [(String, String, String)] = [
        ("Distortion:", "Fix Pincushion", "Fix Barrel"), ("Vignette:", "Darken", "Lighten"),
        ("Vertical:", "Widen Top", "Widen Bottom"), ("Horizontal:", "Widen Left", "Widen Right"),
        ("Angle:", "Clockwise", "Counterclockwise"),
    ]
    var sizes: [String] = []
    for depth in [8, 16] {
        let what = "\(tag) \(depth)-bit"
        let document = depth == 8 ? try fixture(width: 320, height: 240)
            : try precisionFixture(width: 320, height: 240)
        defer { document.close() }
        let controller = try editor(document)
        let sheet = try lcSheet(controller, what)
        let labels = uiViews(sheet.view, as: NSTextField.self).filter { !$0.isEditable }
        func label(_ text: String) throws -> NSTextField {
            let found = labels.filter { $0.stringValue == text }
            guard found.count == 1, let only = found.first else {
                throw ProbeFailure(description: "\(what) \(found.count) labels read \"\(text)\"")
            }
            return only
        }
        var last = CGFloat.infinity
        for (heading, first) in headings {
            let title = lcFrame(try label(heading)), row = lcFrame(try label(first))
            try require(title.minY >= row.maxY && title.maxY < last,
                        "\(what) \(heading) sits above \(first) and below the heading before it: "
                        + "\(title) over \(row)")
            last = title.minY
        }
        for (row, low, high) in ends {
            let slider = lcFrame(try lcSlider(sheet, row))
            let left = lcFrame(try label(low)), right = lcFrame(try label(high))
            try require(left.maxY <= slider.minY + 2 && right.maxY <= slider.minY + 2
                        && abs(left.minX - slider.minX) <= 4 && abs(right.maxX - slider.maxX) <= 4,
                        "\(what) \(row)'s \"\(low)\" and \"\(high)\" sit under its slider's ends: "
                        + "\(left) \(right) under \(slider)")
        }
        for text in lcLabels {
            let slider = lcFrame(try lcSlider(sheet, text)), row = lcFrame(try label(text))
            let readout = lcFrame(try lcField(sheet, text))
            try require(abs(row.midY - slider.midY) <= 3 && abs(readout.midY - slider.midY) <= 3,
                        "\(what) \(text)'s label and readout are on its slider's line: label \(row), "
                        + "readout \(readout), slider \(slider)")
        }
        let size = sheet.view.fittingSize
        print("INFO: lens correction sheet \(depth)-bit \(Int(size.width)) × \(Int(size.height)) pt")
        sizes.append("\(depth)-bit \(Int(size.width)) × \(Int(size.height)) pt")
        try require(size.height <= 668, "\(what) the sheet fits 668 pt: \(size)")
        guard let window = controller.view.window else { throw ProbeFailure(description: "\(what) no window") }
        for text in lcLabels {
            try require(DemoDriverTargets.slide(.slider(text), to: 10, in: window) != nil,
                        "\(what) the demo driver finds the \(text) slider")
        }
        try lcCancel(sheet, what)
    }
    print("PASS: lens sheet groups — the five headings in order over their groups, the ten end "
        + "words under their sliders' ends, each label and readout on its slider's line, the "
        + "sheet at \(sizes.joined(separator: " and ")) (at most 668), and the demo driver's nine "
        + "slider targets found")
}
