import AppKit

// "readout number", "signed readout zero", "adjustment footnotes fit", "color balance note and
// ends", "channel mixer note", "selective color marks" and "black and white footnote": a slider
// readout never shows a negative zero and shows the value its row stores, every adjustment footnote
// fits its button row, Color Balance names both ends of its three sliders under a note that says
// what Preserve Luminosity does, Channel Mixer's note describes the orange Total and both clipping
// ends, Selective Color marks its changed ranges and reopens on the first one, and Black & White's
// footnote holds with Tint on and its note is short. End labels, marks and notes are
// found by their text, frame and image description, so the file names no product type made for it
// beyond `readoutNumber` and `ReadoutSign`.

// MARK: - Shared

/// `text`'s leading number, with the sign it carries ("-", "−", "+" or none); nil when the text
/// does not start with one.
private func readoutsLeadingNumber(_ text: String) -> (sign: Character?, value: Double)? {
    var rest = Substring(text)
    var sign: Character?
    if let first = rest.first, "+-\u{2212}".contains(first) {
        sign = first
        rest = rest.dropFirst()
    }
    let digits = rest.prefix { $0.isNumber || $0 == "." }
    guard let firstDigit = digits.first, firstDigit.isNumber, let value = Double(digits) else {
        return nil
    }
    return (sign, value)
}

/// The visible, non-editable labels under `root`.
private func readoutsLabels(_ root: NSView) -> [NSTextField] {
    uiViews(root, as: NSTextField.self).filter { !$0.isEditable && !$0.isHiddenOrHasHiddenAncestor }
}

/// Whether two frames share a row by the demo driver's rule: their mid-heights differ by no more
/// than half the taller one.
private func readoutsSameRow(_ a: NSRect, _ b: NSRect) -> Bool {
    abs(a.midY - b.midY) <= max(a.height, b.height) / 2
}

/// The visible slider on the row labelled `label` (the field label, colon included).
private func readoutsSlider(_ label: String, in root: NSView) -> NSSlider? {
    guard let field = dialogsLabel(label, in: root) else { return nil }
    let frame = dialogsFrame(field, in: root)
    return uiViews(root, as: NSSlider.self)
        .filter { !$0.isHiddenOrHasHiddenAncestor && readoutsSameRow(dialogsFrame($0, in: root), frame) }
        .min { dialogsFrame($0, in: root).minX < dialogsFrame($1, in: root).minX }
}

/// The sheet's note: its longest visible label.
private func readoutsNote(_ root: NSView) -> NSTextField? {
    readoutsLabels(root).max { $0.stringValue.count < $1.stringValue.count }
}

/// The 13 tagged adjustment sheets through Image ▸ Adjustments, then a Brightness/Contrast layer
/// through Adjustment Options…, each laid out and handed to `body`, then cancelled.
private func readoutsEverySheet(_ tag: String,
                                _ body: (AdjustmentSheet, String) throws -> Void) throws {
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    for op in AdjustmentMenuOrder.newOps {
        let item = try dialogsItem(op, tag)
        let sheet = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
            controller.showAdjustmentSheet(item)
        }
        sheet.view.layoutSubtreeIfNeeded()
        try body(sheet, op.displayName)
        try dialogsDismiss(sheet, tag)
    }
    _ = try agentOK("add_adjustment_layer", document, ["op": "bcs", "params": [String: Any]()])
    let bcs = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.editAdjustmentLayer(document.activeLayerIndex)
    }
    bcs.view.layoutSubtreeIfNeeded()
    try body(bcs, "Brightness/Contrast layer")
    try dialogsDismiss(bcs, tag)
}

// MARK: - readout number

/// The routed files outside the sheets "signed readout zero" opens, each with the fewest
/// `readoutNumber(` calls on its code lines that its routed readouts make.
private let readoutsRoutedFiles: [(String, Int)] = [
    ("LensCorrectionSheet", 2), ("PresenceSheet", 1), ("MotionLensBlurSheets", 2),
    ("DevelopFilterSheet", 2), ("DevelopFilterMaskPanel", 3), ("HdrToningSheetController", 1),
    ("HdrToningLocalAdaptationPane", 2), ("RawDevelopWindowController", 2),
    ("BatchWindowController", 2), ("RawEnhancementControls", 3), ("RawLocalControls", 2),
    ("RawLocalToneControls", 1), ("RawSidecar", 2), ("BevelEmbossPane", 1), ("LayerStylePane", 1),
    ("ColorizeSheet", 1), ("DepthBlurSheet", 1), ("SkyReplacementSheet", 1), ("FloatDocument", 1),
    ("ViewExposure", 1),
]

/// "readout number": `readoutNumber` over a table of values around zero at each precision and
/// sign mode; no `app/Sources` file formats a signed printf readout; and
/// every routed file outside the sheets "signed readout zero" opens calls `readoutNumber(` at
/// least as often as its table row says.
func verifyReadoutNumber() throws {
    let tag = "[readout number]"
    let findings = DialogFindings(tag)
    let table: [(Double, Int, ReadoutSign, String)] = [
        (-0.3, 0, .negativeOnly, "0"), (-0.0, 0, .negativeOnly, "0"),
        (-0.5, 0, .negativeOnly, "-1"), (0.5, 0, .negativeOnly, "1"),
        (-0.49, 0, .always, "+0"), (-0.04, 1, .negativeOnly, "0.0"),
        (-0.004, 2, .always, "+0.00"), (-0.005, 2, .always, "-0.01"),
        (-0.0004, 3, .always, "+0.000"), (-0.00004, 4, .always, "+0.0000"),
        (-0.00006, 4, .always, "-0.0001"), (0, 2, .nonZero, "0.00"),
        (-0.004, 2, .nonZero, "0.00"), (1.5, 2, .nonZero, "+1.50"), (-3, 2, .nonZero, "-3.00"),
    ]
    for (value, places, sign, want) in table {
        let got = readoutNumber(value, places: places, sign: sign)
        findings.check(got == want, "readoutNumber(\(value), places: \(places), sign: .\(sign)) "
                       + "is \"\(got)\", not \"\(want)\"")
    }

    let sources = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("app/Sources")
    let files = try FileManager.default.contentsOfDirectory(at: sources, includingPropertiesForKeys: nil)
        .filter { $0.pathExtension == "swift" }
        .sorted { $0.lastPathComponent < $1.lastPathComponent }
    try require(files.count > 100, "\(tag) \(sources.path) holds \(files.count) Swift files")
    let signed = try NSRegularExpression(pattern: #"%\+[0-9]*\.[0-9]+f"#)
    var hits: [String] = []
    var counts: [String: Int] = [:]
    for file in files {
        let name = file.deletingPathExtension().lastPathComponent
        let text = try String(contentsOf: file, encoding: .utf8)
        for (index, line) in text.components(separatedBy: "\n").enumerated() {
            let range = NSRange(line.startIndex..., in: line)
            if signed.firstMatch(in: line, range: range) != nil {
                hits.append("\(file.lastPathComponent):\(index + 1)")
            }
            if !line.trimmingCharacters(in: .whitespaces).hasPrefix("//") {
                counts[name, default: 0] += line.components(separatedBy: "readoutNumber(").count - 1
            }
        }
    }
    print("INFO: readout number: \(files.count) files scanned; signed printf readouts: "
        + "\(hits.isEmpty ? "none" : hits.joined(separator: ", "))")
    findings.check(hits.isEmpty, "signed printf readouts: " + hits.joined(separator: ", "))
    let short = readoutsRoutedFiles.filter { (counts[$0.0] ?? 0) < $0.1 }
        .map { "\($0.0) \(counts[$0.0] ?? 0) of \($0.1)" }
    findings.check(short.isEmpty, "routed files under their readoutNumber( count: "
                   + short.joined(separator: ", "))
    try findings.finish()
    print("PASS: readout number — \(table.count) values around zero read as their table says; no "
        + "signed printf readout in app/Sources; the \(readoutsRoutedFiles.count) routed "
        + "files each call readoutNumber( at least as often as their readouts")
}

// MARK: - signed readout zero

/// "signed readout zero": in every tagged adjustment sheet and a Brightness/Contrast layer's, each
/// visible enabled slider whose range crosses zero is set a hair below it and sent; then no
/// visible label starts with a negative zero. Vibrance's Saturation at -0.5 reads "-1%" and stores
/// -0.01.
func verifySignedReadoutZero() throws {
    let tag = "[signed readout zero]"
    let findings = DialogFindings(tag)
    var swept = 0
    try readoutsEverySheet(tag) { sheet, name in
        let view = sheet.view
        let sliders = uiViews(view, as: NSSlider.self).filter {
            !$0.isHiddenOrHasHiddenAncestor && $0.isEnabled && $0.minValue < 0 && $0.maxValue > 0
        }
        for slider in sliders {
            slider.doubleValue = -1e-7
            try uiSend(slider, "\(tag) [\(name)] a slider at -1e-7")
        }
        swept += sliders.count
        view.layoutSubtreeIfNeeded()
        let negativeZeros = readoutsLabels(view).filter {
            guard let number = readoutsLeadingNumber($0.stringValue) else { return false }
            return (number.sign == "-" || number.sign == "\u{2212}") && number.value == 0
        }.map { "\"\($0.stringValue)\"" }
        print("INFO: signed readout zero [\(name)]: \(sliders.count) sliders at -1e-7; negative "
            + "zeros: \(negativeZeros.isEmpty ? "none" : negativeZeros.joined(separator: ", "))")
        findings.check(negativeZeros.isEmpty,
                       "[\(name)] reads " + negativeZeros.joined(separator: ", "))
        guard name == AdjustmentLayerOp.vibrance.displayName else { return }
        guard let saturation = readoutsSlider("Saturation:", in: view),
              let readout = dialogsReadout(of: saturation, in: view) else {
            findings.check(false, "[\(name)] no Saturation slider and readout")
            return
        }
        saturation.doubleValue = -0.5
        try uiSend(saturation, "\(tag) [\(name)] Saturation at -0.5")
        let stored = sheet.currentParams()["saturation"] as? Double
        print("INFO: signed readout zero [\(name)]: Saturation at -0.5 reads "
            + "\"\(readout.stringValue)\" and stores \(String(describing: stored))")
        findings.check(readout.stringValue == "-1%",
                       "[\(name)] Saturation at -0.5 reads \"\(readout.stringValue)\", not \"-1%\"")
        findings.check(stored == -0.01,
                       "[\(name)] Saturation at -0.5 stores \(String(describing: stored)), not -0.01")
    }
    try findings.finish()
    print("PASS: signed readout zero — \(swept) sliders a hair below zero across the adjustment "
        + "sheets show no negative zero; Vibrance's Saturation at -0.5 reads -1% and stores -0.01")
}

// MARK: - adjustment footnotes fit

/// "adjustment footnotes fit": every tagged adjustment sheet's footnote, and a Brightness/Contrast
/// layer's, is no wider than the room its button row gives it; Color Balance's reads
/// "one undo step".
func verifyAdjustmentFootnotesFit() throws {
    let tag = "[adjustment footnotes fit]"
    let findings = DialogFindings(tag)
    var seen = 0
    try readoutsEverySheet(tag) { sheet, name in
        guard let footnote = readoutsLabels(sheet.view).first(where: {
            $0.toolTip != nil && $0.toolTip == $0.stringValue && $0.font?.pointSize == 10
                && $0.lineBreakMode == .byTruncatingTail
        }) else {
            findings.check(false, "[\(name)] no footnote")
            return
        }
        seen += 1
        let needed = footnote.intrinsicContentSize.width
        let given = footnote.frame.width
        print("INFO: adjustment footnotes fit [\(name)]: \"\(footnote.stringValue)\" needs "
            + "\(needed) pt of \(given) pt")
        findings.check(needed <= given + 0.5,
                       "[\(name)] \"\(footnote.stringValue)\" needs \(needed) pt of \(given) pt")
        if name == AdjustmentLayerOp.colorBalance.displayName {
            findings.check(footnote.stringValue == "one undo step",
                           "[\(name)] the footnote reads \"\(footnote.stringValue)\"")
        }
    }
    try findings.finish()
    print("PASS: adjustment footnotes fit — \(seen) footnotes fit their button rows; Color "
        + "Balance's reads one undo step")
}

// MARK: - color balance note and ends

/// "color balance note and ends": a new Color Balance layer's note says what Preserve Luminosity
/// does and that pushes can cancel, whole at the card's width; ticking the box moves neither the
/// window's height nor the content's; each axis slider has its two colours under its ends, clear
/// of every other control, with its label and readout on the slider's row; and the Tone pop-up
/// still retunes the sliders and their readouts.
func verifyColorBalanceNoteAndEnds() throws {
    let tag = "[color balance note and ends]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let item = try dialogsItem(.colorBalance, tag)
    let sheet = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.newAdjustmentLayerOp(item)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()

    let note = readoutsLabels(view).first { $0.stringValue.contains("Preserve Luminosity") }
    if let note, let holder = note.superview {
        let frame = dialogsFrame(note, in: view)
        // The text's extent: a label's frame is 2 pt wider each side than its alignment rect,
        // which the stack places on the card's inset.
        let text = holder.convert(note.alignmentRect(forFrame: note.frame), to: view)
        let fitting = note.fittingSize.height
        print("INFO: color balance note and ends: note \"\(note.stringValue)\" at \(frame), "
            + "text \(text), fitting height \(fitting) pt")
        findings.check(note.stringValue.contains("cancel"),
                       "the note \"\(note.stringValue)\" does not say pushes can cancel")
        findings.check(text.minX >= sheetInset - 0.5 && text.maxX <= sheetWidth - sheetInset + 0.5,
                       "the note's text spans \(text.minX)…\(text.maxX) pt, outside the card's "
                       + "content \(sheetInset)…\(sheetWidth - sheetInset)")
        findings.check(abs(frame.height - fitting) <= 0.5,
                       "the note is \(frame.height) pt tall, its text \(fitting) pt")
    } else {
        findings.check(false, "no visible note names Preserve Luminosity")
    }
    let content = view.fittingSize.height
    findings.check(content <= dialogsFitHeight, "content \(content) pt, over \(dialogsFitHeight)")

    if let box = buttons(view).first(where: { $0.title == "Preserve Luminosity" }) {
        let window = view.window?.frame.height ?? 0
        for state in [NSControl.StateValue.off, .on] {
            box.state = state
            try uiSend(box, "\(tag) Preserve Luminosity \(state == .on ? "on" : "off")")
            RunLoop.main.run(until: Date().addingTimeInterval(0.1))
            view.window?.layoutIfNeeded()
            view.layoutSubtreeIfNeeded()
            let windowNow = view.window?.frame.height ?? 0
            let contentNow = view.fittingSize.height
            print("INFO: color balance note and ends: Preserve Luminosity "
                + "\(state == .on ? "on" : "off"): window \(windowNow) pt (\(window) before), "
                + "content \(contentNow) pt (\(content) before)")
            findings.check(abs(windowNow - window) <= 0.5 && abs(contentNow - content) <= 0.5,
                           "with Preserve Luminosity \(state == .on ? "on" : "off") the window is "
                           + "\(windowNow) pt (\(window)) and the content \(contentNow) pt "
                           + "(\(content))")
        }
    } else {
        findings.check(false, "no Preserve Luminosity checkbox")
    }

    let axes: [(String, String, String)] = [
        ("Cyan / Red:", "Cyan", "Red"), ("Magenta / Green:", "Magenta", "Green"),
        ("Yellow / Blue:", "Yellow", "Blue"),
    ]
    let controls = uiViews(view, as: NSControl.self).filter { !$0.isHiddenOrHasHiddenAncestor }
    for (label, low, high) in axes {
        guard let field = dialogsLabel(label, in: view), let slider = readoutsSlider(label, in: view),
              let readout = dialogsReadout(of: slider, in: view) else {
            findings.check(false, "the \(label) row has no label, slider or readout")
            continue
        }
        let sliderFrame = dialogsFrame(slider, in: view)
        findings.check(readoutsSameRow(dialogsFrame(field, in: view), sliderFrame),
                       "the \(label) label is off its slider's row")
        findings.check(readoutsSameRow(dialogsFrame(readout, in: view), sliderFrame),
                       "the \(label) readout is off its slider's row")
        for (end, text) in [("low", low), ("high", high)] {
            guard let endLabel = dialogsLabel(text, in: view) else {
                findings.check(false, "the \(label) slider has no \(end) end label \"\(text)\"")
                continue
            }
            let frame = dialogsFrame(endLabel, in: view)
            let gap = end == "low" ? abs(frame.minX - sliderFrame.minX)
                : abs(frame.maxX - sliderFrame.maxX)
            let overlaps = controls.filter { $0 !== endLabel }.compactMap { other -> String? in
                let shared = frame.intersection(dialogsFrame(other, in: view))
                guard shared.width > 0.5, shared.height > 0.5 else { return nil }
                return "\(type(of: other)) \"\((other as? NSTextField)?.stringValue ?? "")\""
            }
            print("INFO: color balance note and ends: \(label) \(end) end \"\(text)\" at \(frame), "
                + "slider \(sliderFrame); \(gap) pt from its end; overlaps "
                + (overlaps.isEmpty ? "none" : overlaps.joined(separator: ", ")))
            findings.check(gap <= 3, "the \(label) \(end) end \"\(text)\" is \(gap) pt from the "
                           + "slider's end")
            findings.check(overlaps.isEmpty, "the \(label) \(end) end \"\(text)\" overlaps "
                           + overlaps.joined(separator: ", "))
        }
    }

    if let tone = try? uiControl(view, id: "color-balance-tone", as: NSPopUpButton.self),
       let slider = readoutsSlider("Yellow / Blue:", in: view),
       let readout = dialogsReadout(of: slider, in: view) {
        tone.selectItem(withTitle: "Highlights")
        try uiSend(tone, "\(tag) Tone ▸ Highlights")
        slider.doubleValue = -40
        try uiSend(slider, "\(tag) Highlights Yellow / Blue at -40")
        tone.selectItem(withTitle: "Shadows")
        try uiSend(tone, "\(tag) Tone ▸ Shadows")
        findings.check(slider.doubleValue == 0 && readout.stringValue == "0%",
                       "Shadows shows \(slider.doubleValue) / \"\(readout.stringValue)\", not 0 / 0%")
        tone.selectItem(withTitle: "Highlights")
        try uiSend(tone, "\(tag) Tone ▸ Highlights again")
        findings.check(slider.doubleValue == -40 && readout.stringValue == "-40%",
                       "Highlights shows \(slider.doubleValue) / \"\(readout.stringValue)\", not "
                       + "-40 / -40%")
    } else {
        findings.check(false, "no Tone pop-up or Yellow / Blue slider and readout")
    }
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: color balance note and ends — the note names Preserve Luminosity and the "
        + "cancelling pushes, whole at the card's width; the heights hold as the box changes; each "
        + "axis names its two colours under its ends; the Tone pop-up retunes the sliders")
}

// MARK: - channel mixer note

/// "channel mixer note": the RGB Channel Mixer's note names the orange Total, white and black
/// clipping and the Constant, not "warning means", in at most three lines.
func verifyChannelMixerNote() throws {
    let tag = "[channel mixer note]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let item = try dialogsItem(.channelMixer, tag)
    let sheet = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.showAdjustmentSheet(item)
    }
    sheet.view.layoutSubtreeIfNeeded()
    guard let note = readoutsNote(sheet.view) else {
        throw ProbeFailure(description: "\(tag) no note")
    }
    let text = note.stringValue
    let line = NSLayoutManager().defaultLineHeight(for: DS.sans(12))
    let fitting = note.fittingSize.height
    print("INFO: channel mixer note: \"\(text)\" (\(text.count) characters), \(fitting) pt tall, "
        + "line \(line) pt")
    for word in ["orange", "white", "black", "Constant"] {
        findings.check(text.contains(word), "the note \"\(text)\" does not say \"\(word)\"")
    }
    findings.check(!text.contains("warning means"), "the note \"\(text)\" says \"warning means\"")
    findings.check(fitting <= 3 * line + 1, "the note is \(fitting) pt tall, over three lines "
                   + "(\(3 * line + 1) pt)")
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: channel mixer note — \"\(text)\" in \(fitting) pt")
}

// MARK: - selective color marks

/// The Colors pop-up's titles marked changed.
private func readoutsMarked(_ root: NSView) -> [String] {
    guard let popup = try? uiControl(root, id: "selective-color-colors", as: NSPopUpButton.self)
    else { return ["no selective-color-colors"] }
    return popup.itemArray.filter { $0.image?.accessibilityDescription == "changed" }.map(\.title)
}

private func readoutsColors(_ root: NSView) -> String {
    (try? uiControl(root, id: "selective-color-colors", as: NSPopUpButton.self))?
        .titleOfSelectedItem ?? "no selective-color-colors"
}

/// "selective color marks": a new Selective Color layer marks no range; a Magenta push in Yellows
/// marks Yellows alone and back at zero marks none; the applied layer reopens on Yellows, marked;
/// an MCP layer whose Reds are spelled out at zero and whose Blues move opens on Blues with Reds
/// unmarked; and a loaded Greens-only payload marks Greens alone.
func verifySelectiveColorMarks() throws {
    let tag = "[selective color marks]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let item = try dialogsItem(.selectiveColor, tag)
    let sheet = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.newAdjustmentLayerOp(item)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    findings.check(readoutsMarked(view).isEmpty, "a new layer marks \(readoutsMarked(view))")
    let popup = try uiControl(view, id: "selective-color-colors", as: NSPopUpButton.self)
    popup.selectItem(withTitle: "Yellows")
    try uiSend(popup, "\(tag) Colors ▸ Yellows")
    guard let magenta = readoutsSlider("Magenta:", in: view) else {
        throw ProbeFailure(description: "\(tag) no Magenta slider")
    }
    magenta.doubleValue = 40
    try uiSend(magenta, "\(tag) Magenta +40")
    findings.check(readoutsMarked(view) == ["Yellows"],
                   "Magenta +40 in Yellows marks \(readoutsMarked(view))")
    magenta.doubleValue = 0
    try uiSend(magenta, "\(tag) Magenta 0")
    findings.check(readoutsMarked(view).isEmpty, "Magenta back at 0 marks \(readoutsMarked(view))")
    magenta.doubleValue = 40
    try uiSend(magenta, "\(tag) Magenta +40 again")
    let layers = document.doc?.layerCount ?? 0
    guard let apply = buttons(view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(tag) no Apply button")
    }
    try uiSend(apply, "\(tag) Apply")
    try pumpUntil({ view.window?.isVisible != true && !BackgroundWork.occupied
                    && (document.doc?.layerCount ?? 0) == layers + 1 }, seconds: 30)

    let applied = document.activeLayerIndex
    let reopened = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.editAdjustmentLayer(applied)
    }
    reopened.view.layoutSubtreeIfNeeded()
    let reopenedMagenta = readoutsSlider("Magenta:", in: reopened.view)?.doubleValue
    print("INFO: selective color marks: the applied layer reopens on "
        + "\(readoutsColors(reopened.view)), Magenta \(String(describing: reopenedMagenta)), "
        + "marked \(readoutsMarked(reopened.view))")
    findings.check(readoutsColors(reopened.view) == "Yellows",
                   "the applied layer reopens on \(readoutsColors(reopened.view)), not Yellows")
    findings.check(reopenedMagenta == 40,
                   "the applied layer reopens with Magenta \(String(describing: reopenedMagenta))")
    findings.check(readoutsMarked(reopened.view) == ["Yellows"],
                   "the applied layer reopens marking \(readoutsMarked(reopened.view))")
    try dialogsDismiss(reopened, tag)

    _ = try agentOK("add_adjustment_layer", document, [
        "op": "selective_color",
        "params": ["reds": ["c": 0, "m": 0, "y": 0, "k": 0], "blues": ["c": 0.2]],
    ])
    let agentLayer = document.activeLayerIndex
    let blues = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.editAdjustmentLayer(agentLayer)
    }
    blues.view.layoutSubtreeIfNeeded()
    print("INFO: selective color marks: the MCP layer opens on \(readoutsColors(blues.view)), "
        + "marked \(readoutsMarked(blues.view))")
    findings.check(readoutsColors(blues.view) == "Blues",
                   "the MCP layer opens on \(readoutsColors(blues.view)), not Blues")
    findings.check(readoutsMarked(blues.view) == ["Blues"],
                   "the MCP layer marks \(readoutsMarked(blues.view)), not Blues alone")
    blues.load(AdjustmentLayerPayload(op: .selectiveColor, params: ["greens": ["c": 0.1]]))
    blues.view.layoutSubtreeIfNeeded()
    print("INFO: selective color marks: a Greens-only payload loads on "
        + "\(readoutsColors(blues.view)), marked \(readoutsMarked(blues.view))")
    findings.check(readoutsMarked(blues.view) == ["Greens"],
                   "a Greens-only payload marks \(readoutsMarked(blues.view))")
    try dialogsDismiss(blues, tag)
    try findings.finish()
    print("PASS: selective color marks — no mark on a new layer; Yellows alone after a push and "
        + "none at zero; the applied layer reopens on Yellows, marked; an MCP layer opens on Blues "
        + "with its zero Reds unmarked; a loaded Greens-only payload marks Greens alone")
}

// MARK: - black and white footnote

/// "black and white footnote": Black & White's footnote reads "lower weight darkens · 1 undo"
/// with Tint off and on; its note is the short one, in at most two lines; and no visible label
/// says "colour".
func verifyBlackAndWhiteFootnote() throws {
    let tag = "[black and white footnote]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let item = try dialogsItem(.blackAndWhite, tag)
    let sheet = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.showAdjustmentSheet(item)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    let footnote = {
        readoutsLabels(view).first {
            $0.toolTip != nil && $0.toolTip == $0.stringValue && $0.font?.pointSize == 10
        }?.stringValue ?? "no footnote"
    }
    let want = "lower weight darkens · 1 undo"
    findings.check(footnote() == want, "Tint off: the footnote reads \"\(footnote())\"")
    guard let tint = buttons(view).first(where: { $0.title == "Tint" }) else {
        throw ProbeFailure(description: "\(tag) no Tint checkbox")
    }
    tint.state = .on
    try uiSend(tint, "\(tag) Tint on")
    view.layoutSubtreeIfNeeded()
    findings.check(footnote() == want, "Tint on: the footnote reads \"\(footnote())\"")

    let text = "Each weight sets how light that color turns: lower is darker. Tint colors the "
        + "result with the swatch."
    if let note = readoutsLabels(view).first(where: { $0.stringValue.hasPrefix("Each weight") }) {
        let line = NSLayoutManager().defaultLineHeight(for: DS.sans(12))
        let fitting = note.fittingSize.height
        print("INFO: black and white footnote: note \"\(note.stringValue)\", \(fitting) pt tall, "
            + "line \(line) pt; footnote \"\(footnote())\"")
        findings.check(note.stringValue == text, "the note reads \"\(note.stringValue)\"")
        findings.check(fitting <= 2 * line + 1, "the note is \(fitting) pt tall, over two lines "
                       + "(\(2 * line + 1) pt)")
    } else {
        findings.check(false, "no note starting \"Each weight\"")
    }
    let british = readoutsLabels(view).filter { $0.stringValue.contains("colour") }
        .map { "\"\($0.stringValue)\"" }
    findings.check(british.isEmpty, "labels say colour: " + british.joined(separator: ", "))
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: black and white footnote — \"\(want)\" with Tint off and on; the note in at most "
        + "two lines; no label says colour")
}
