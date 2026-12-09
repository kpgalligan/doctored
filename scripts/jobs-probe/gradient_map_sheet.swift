import AppKit

// "gradient map rows", "gradient map midpoint hint", "gradient map stop picker" and "gradient map
// library": the Gradient Map dialog names its ramp pop-up "Gradient:" right under the ramp, with the
// map's own rows (Method, Smoothness, Reverse, Dither) above "Selected stop"; it says "Foreground →
// Background"; the diamond's Midpoint has its own header and a "select a diamond" hint; a stop's
// colour opens the Color Picker over the dialog (a CMYK document's ink exactly); and the user's
// saved gradients are listed in the pop-up and taken by MCP's `{"name": …}` stops, converted to the
// document's numbers. Controls are found by identifier, text and type, so the file names no
// product type made for it.

private let gmapGenericCMYK = URL(
    fileURLWithPath: "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc")

/// The pop-up's fixed ramps, in order.
private let gmapFixedTitles = ["Custom", "Black → White", "White → Black", "Foreground → Background"]

/// The pair the Foreground → Background checks set: a deep purple over an orange.
private let gmapPurple = "#2e1a47"
private let gmapOrange = "#f4a259"

/// A fresh fixture converted to CMYK through Image ▸ Mode's commit (`ui_cmyk_edit.swift`'s rule).
private func gmapCmyk(_ controller: EditorViewController, _ document: ImageDocument,
                      _ tag: String) throws {
    controller.commitColorMode(.cmyk, profile: try Data(contentsOf: gmapGenericCMYK),
                               destination: [:], options: CmykConversionOptions(),
                               document: document)
    guard document.doc?.isCmyk == true else { throw ProbeFailure(description: "\(tag) not CMYK") }
}

/// Image ▸ Adjustments ▸ Gradient Map… over `controller`, laid out.
private func gmapOpen(_ controller: EditorViewController, _ tag: String) throws -> AdjustmentSheet {
    let item = try dialogsItem(.gradientMap, tag)
    let sheet = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.showAdjustmentSheet(item)
    }
    sheet.view.layoutSubtreeIfNeeded()
    return sheet
}

/// The visible, non-editable labels under `root`.
private func gmapLabels(_ root: NSView) -> [NSTextField] {
    uiViews(root, as: NSTextField.self).filter { !$0.isEditable && !$0.isHiddenOrHasHiddenAncestor }
}

/// The footnote beside Cancel and Apply ("adjustment footnotes fit"'s rule).
private func gmapFootnote(_ root: NSView) -> String {
    gmapLabels(root).first {
        $0.toolTip != nil && $0.toolTip == $0.stringValue && $0.font?.pointSize == 10
            && $0.lineBreakMode == .byTruncatingTail
    }?.stringValue ?? "no footnote"
}

/// The visible checkbox titled `title`.
private func gmapCheckbox(_ title: String, in root: NSView) -> NSButton? {
    buttons(root).first { $0.title == title && !$0.isHiddenOrHasHiddenAncestor }
}

/// How far down `view` sits in `root`: its mid-height counted from the top.
private func gmapDepth(_ view: NSView, in root: NSView) -> CGFloat {
    let frame = dialogsFrame(view, in: root)
    return root.isFlipped ? frame.midY : root.bounds.height - frame.midY
}

/// Whether two views share a row by the demo driver's rule (mid-heights within half the taller).
private func gmapSameRow(_ a: NSView, _ b: NSView, in root: NSView) -> Bool {
    let first = dialogsFrame(a, in: root), second = dialogsFrame(b, in: root)
    return abs(first.midY - second.midY) <= max(first.height, second.height) / 2
}

/// Whether a visible label reading `text` sits on `view`'s row.
private func gmapOnRow(_ view: NSView, _ text: String, in root: NSView) -> Bool {
    gmapLabels(root).contains { $0.stringValue == text && gmapSameRow($0, view, in: root) }
}

/// Each named row below the one before it, by at least a few points.
private func gmapCheckOrder(_ rows: [(String, NSView?)], in root: NSView,
                            _ findings: DialogFindings) {
    var previous: (name: String, depth: CGFloat)?
    for (name, view) in rows {
        guard let view else {
            findings.check(false, "no \(name) row")
            continue
        }
        let depth = gmapDepth(view, in: root)
        if let previous {
            findings.check(depth > previous.depth + 4, "\(name) (at \(depth) pt) is not below "
                           + "\(previous.name) (at \(previous.depth) pt)")
        }
        previous = (name, depth)
    }
}

/// `hex`'s three codes; -999s for a spelling that is not six hex digits.
private func gmapCodes(_ hex: String?) -> [Int] {
    var digits = Substring(hex ?? "")
    if digits.hasPrefix("#") { digits = digits.dropFirst() }
    guard digits.count >= 6, let value = Int(digits.prefix(6), radix: 16) else {
        return [-999, -999, -999]
    }
    return [(value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff]
}

/// The authored sRGB colour `hex` names.
private func gmapColor(_ hex: String) -> NSColor {
    let codes = gmapCodes(hex).map { CGFloat($0) / 255 }
    return NSColor(srgbRed: codes[0], green: codes[1], blue: codes[2], alpha: 1)
}

/// The authored sRGB `hex` in Display P3's numbers, through AppKit's own conversion.
private func gmapP3(_ hex: String) -> [Int] {
    guard let color = gmapColor(hex).usingColorSpace(.displayP3) else { return [-999, -999, -999] }
    return [color.redComponent, color.greenComponent, color.blueComponent]
        .map { Int(($0 * 255).rounded()) }
}

/// Whether `hex` is within one code of `want` in every channel.
private func gmapNear(_ hex: String?, _ want: [Int]) -> Bool {
    zip(gmapCodes(hex), want).allSatisfy { abs($0 - $1) <= 1 }
}

/// A params number, Swift or bridged.
private func gmapNumber(_ value: Any?) -> Double? {
    (value as? NSNumber)?.doubleValue
}

/// The `gradient` object of the sheet's current params.
private func gmapGradient(_ sheet: AdjustmentSheet) -> [String: Any] {
    sheet.currentParams()["gradient"] as? [String: Any] ?? [:]
}

private func gmapStops(_ gradient: [String: Any]) -> [[String: Any]] {
    gradient["stops"] as? [[String: Any]] ?? []
}

private func gmapColors(_ gradient: [String: Any]) -> [String] {
    gmapStops(gradient).map { $0["color"] as? String ?? "none" }
}

/// The Color Picker `open` presents over `sheet`, once its window shows; nil when none shows
/// within `seconds`.
private func gmapPicker(over sheet: NSViewController, seconds: Double = 5,
                        _ open: () -> Void) -> ColorPickerSheetController? {
    let known = (sheet.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open()
    let opened = {
        (sheet.presentedViewControllers ?? []).compactMap { $0 as? ColorPickerSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try? pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: seconds)
    return opened()
}

/// Presses the picker's `title` button and waits for it to close.
private func gmapClose(_ picker: ColorPickerSheetController, _ title: String,
                       _ tag: String) throws {
    guard let button = buttons(picker.view).first(where: { $0.title == title }) else {
        throw ProbeFailure(description: "\(tag) the Color Picker has no \(title) button")
    }
    try uiSend(button, "\(tag) Color Picker \(title)")
    try pumpUntil({ picker.view.window?.isVisible != true }, seconds: 10)
}

/// The visible colour well of the sheet's Color row.
private func gmapWell(_ root: NSView, _ tag: String) throws -> NSColorWell {
    guard let well = uiViews(root, as: NSColorWell.self).first(where: {
        !$0.isHiddenOrHasHiddenAncestor
    }) else { throw ProbeFailure(description: "\(tag) no colour well") }
    return well
}

// MARK: - gradient map rows

/// "gradient map rows": one visible "Preset:" label (the saved-adjustment row's); "Gradient:" on
/// `gradient-map-preset`'s row, whose first titles are Custom, Black → White, White → Black and
/// Foreground → Background; the rows top to bottom Gradient, Method, Smoothness, Reverse, Dither,
/// Selected stop, Position, Opacity, Color, Selected diamond, Midpoint; the footnote
/// "document-space colors · 1 undo"; Foreground → Background gives the pair's stops; and on a
/// CMYK document no Method row, Smoothness's row directly under Gradient's.
func verifyGradientMapRows() throws {
    let tag = "[gradient map rows]"
    let findings = DialogFindings(tag)
    let pair = ToolOptionsStore.shared.sharedState
    defer { ToolOptionsStore.shared.sharedState = pair }
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    controller.setPaintInk(nil, color: gmapColor(gmapPurple))
    controller.setBackgroundInk(nil, color: gmapColor(gmapOrange))
    let sheet = try gmapOpen(controller, tag)
    let view = sheet.view

    let presets = gmapLabels(view).filter { $0.stringValue == "Preset:" }.count
    findings.check(presets == 1, "\(presets) visible \"Preset:\" labels, not 1")
    let popup = try uiControl(view, id: "gradient-map-preset", as: NSPopUpButton.self)
    if let label = dialogsLabel("Gradient:", in: view) {
        findings.check(gmapSameRow(label, popup, in: view),
                       "\"Gradient:\" is off gradient-map-preset's row")
    } else {
        findings.check(false, "no visible \"Gradient:\" label")
    }
    let titles = Array(popup.itemTitles.prefix(4))
    findings.check(titles == gmapFixedTitles, "the pop-up's first titles are \(titles)")
    gmapCheckOrder([
        ("the Gradient pop-up", popup),
        ("Method:", dialogsLabel("Method:", in: view)),
        ("Smoothness:", dialogsLabel("Smoothness:", in: view)),
        ("Reverse", gmapCheckbox("Reverse", in: view)),
        ("Dither", gmapCheckbox("Dither", in: view)),
        ("SELECTED STOP", dialogsLabel("SELECTED STOP", in: view)),
        ("Position:", dialogsLabel("Position:", in: view)),
        ("Opacity:", dialogsLabel("Opacity:", in: view)),
        ("Color:", dialogsLabel("Color:", in: view)),
        ("SELECTED DIAMOND", dialogsLabel("SELECTED DIAMOND", in: view)),
        ("Midpoint:", dialogsLabel("Midpoint:", in: view)),
    ], in: view, findings)
    let footnote = gmapFootnote(view)
    print("INFO: gradient map rows: titles \(popup.itemTitles), footnote \"\(footnote)\"")
    findings.check(footnote == "document-space colors · 1 undo", "the footnote reads \"\(footnote)\"")
    popup.selectItem(at: 3)
    try uiSend(popup, "\(tag) the pop-up's item 3")
    let colors = gmapColors(gmapGradient(sheet))
    findings.check(colors == [gmapPurple, gmapOrange], "item 3 gives the stops \(colors)")
    try dialogsDismiss(sheet, tag)

    let cmyk = try fixture(width: 64, height: 48)
    defer { cmyk.close() }
    let cmykController = try editor(cmyk)
    try gmapCmyk(cmykController, cmyk, tag)
    let inkSheet = try gmapOpen(cmykController, tag)
    let inkView = inkSheet.view
    findings.check(dialogsLabel("Method:", in: inkView) == nil, "CMYK shows a Method row")
    let inkPopup = try uiControl(inkView, id: "gradient-map-preset", as: NSPopUpButton.self)
    if let smoothness = dialogsLabel("Smoothness:", in: inkView) {
        let top = gmapDepth(inkPopup, in: inkView), bottom = gmapDepth(smoothness, in: inkView)
        let candidates: [NSView] = gmapLabels(inkView).map { $0 as NSView }
            + buttons(inkView).filter { !$0.isHiddenOrHasHiddenAncestor }.map { $0 as NSView }
        let between = candidates.filter {
            let depth = gmapDepth($0, in: inkView)
            return depth > top + 8 && depth < bottom - 8
        }.map { ($0 as? NSTextField)?.stringValue ?? ($0 as? NSButton)?.title ?? "\(type(of: $0))" }
        print("INFO: gradient map rows: CMYK Gradient at \(top) pt, Smoothness at \(bottom) pt, "
            + "between \(between)")
        findings.check(bottom > top + 4 && between.isEmpty, "CMYK: Smoothness (at \(bottom) pt) "
                       + "is not directly under Gradient (at \(top) pt); between: \(between)")
    } else {
        findings.check(false, "CMYK shows no Smoothness row")
    }
    try dialogsDismiss(inkSheet, tag)
    try findings.finish()
    print("PASS: gradient map rows — one Preset: label; Gradient: on the ramp's pop-up, first in "
        + "the map's rows above Selected stop and Selected diamond; Foreground → Background gives "
        + "the pair; the footnote says colors; CMYK puts Smoothness right under Gradient")
}

// MARK: - gradient map midpoint hint

/// "gradient map midpoint hint": with no diamond selected `gradient-map-midpoint` is disabled and
/// empty, "select a diamond" shows on its row in place of "%", and "Selected diamond" heads it;
/// selecting the first colour diamond enables it at 50 with "%" back and the hint gone.
func verifyGradientMapMidpointHint() throws {
    let tag = "[gradient map midpoint hint]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try gmapOpen(controller, tag)
    let view = sheet.view
    let field = try uiControl(view, id: "gradient-map-midpoint", as: NSTextField.self)
    let ramp = try uiControl(view, id: "gradient-map-ramp", as: GradientEditorView.self)
    findings.check(!field.isEnabled && field.stringValue.isEmpty,
                   "no diamond: the field is enabled \(field.isEnabled), \"\(field.stringValue)\"")
    findings.check(gmapOnRow(field, "select a diamond", in: view),
                   "no diamond: no \"select a diamond\" on the Midpoint row")
    findings.check(!gmapOnRow(field, "%", in: view), "no diamond: \"%\" shows on the Midpoint row")
    if let header = dialogsLabel("SELECTED DIAMOND", in: view) {
        findings.check(gmapDepth(header, in: view) + 4 < gmapDepth(field, in: view),
                       "the SELECTED DIAMOND header is not above the Midpoint field")
    } else {
        findings.check(false, "no SELECTED DIAMOND header")
    }
    ramp.selectedMidpoint = GradientEditorView.Midpoint(segment: 0, opacity: false)
    ramp.onMidpointSelectionChanged?(ramp.selectedMidpoint)
    view.layoutSubtreeIfNeeded()
    print("INFO: gradient map midpoint hint: with a diamond the field is enabled "
        + "\(field.isEnabled) at \"\(field.stringValue)\"")
    findings.check(field.isEnabled && field.doubleValue == 50,
                   "a diamond: the field is enabled \(field.isEnabled), \"\(field.stringValue)\"")
    findings.check(!gmapOnRow(field, "select a diamond", in: view),
                   "a diamond: \"select a diamond\" still shows")
    findings.check(gmapOnRow(field, "%", in: view), "a diamond: no \"%\" on the Midpoint row")
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: gradient map midpoint hint — the hint stands in for \"%\" until a diamond is "
        + "selected, under the Selected diamond header; a diamond enables the field at 50")
}

// MARK: - gradient map stop picker

/// "gradient map stop picker": on a Display P3 document a click on the stop's well presents the
/// Color Picker over the dialog, and #2E1A47 + OK stores stop 0 as that sRGB colour in P3's
/// numbers (within a code); a double-click on a stop presents it too; setting the well's colour
/// and sending its action still recolours the stop. On a CMYK document the picker opens on stop
/// 0's K 100 and C37 M12 Y80 K5 + OK stores that ink exactly.
func verifyGradientMapStopPicker() throws {
    let tag = "[gradient map stop picker]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    _ = try agentOK("assign_profile", document, ["profile": "display_p3"])
    let sheet = try gmapOpen(controller, tag)
    let view = sheet.view
    let well = try gmapWell(view, tag)
    defer { well.deactivate() }
    let ramp = try uiControl(view, id: "gradient-map-ramp", as: GradientEditorView.self)
    if let picker = gmapPicker(over: sheet, { well.performClick(nil) }) {
        let hex = try uiControl(picker.view, id: "picker-hex", as: NSTextField.self)
        hex.stringValue = "2E1A47"
        try uiSend(hex, "\(tag) hex 2E1A47")
        try gmapClose(picker, "OK", tag)
        let color = gmapStops(gmapGradient(sheet)).first?["color"] as? String
        print("INFO: gradient map stop picker: #2E1A47 picked stores \(color ?? "none"); P3 "
            + "\(gmapP3(gmapPurple))")
        findings.check(gmapNear(color, gmapP3(gmapPurple)) && color != gmapPurple,
                       "#2E1A47 picked stores \(color ?? "none"), not P3 \(gmapP3(gmapPurple))")
    } else {
        findings.check(false, "a click on the stop's well presents no Color Picker over the sheet")
    }
    if let again = gmapPicker(over: sheet, { ramp.onEditColor?(0) }) {
        try gmapClose(again, "Cancel", tag)
    } else {
        findings.check(false, "a double-click on a stop presents no Color Picker")
    }
    well.color = gmapColor(gmapOrange)
    try uiSend(well, "\(tag) the well set to #F4A259")
    let sent = gmapStops(gmapGradient(sheet)).first?["color"] as? String
    findings.check(gmapNear(sent, gmapP3(gmapOrange)),
                   "the well's own action stores \(sent ?? "none"), not P3 \(gmapP3(gmapOrange))")
    try dialogsDismiss(sheet, tag)

    let cmyk = try fixture(width: 64, height: 48)
    defer { cmyk.close() }
    let cmykController = try editor(cmyk)
    try gmapCmyk(cmykController, cmyk, tag)
    let inkSheet = try gmapOpen(cmykController, tag)
    let inkWell = try gmapWell(inkSheet.view, tag)
    defer { inkWell.deactivate() }
    if let picker = gmapPicker(over: inkSheet, { inkWell.performClick(nil) }) {
        let ids = ["picker-cmyk-c", "picker-cmyk-m", "picker-cmyk-y", "picker-cmyk-k"]
        let fields = try ids.map { try uiControl(picker.view, id: $0, as: NSTextField.self) }
        let opened = fields.map(\.integerValue)
        findings.check(opened == [0, 0, 0, 100], "the CMYK picker opens on \(opened)")
        for (field, value) in zip(fields, [37, 12, 80, 5]) {
            field.integerValue = value
            try uiSend(field, "\(tag) \(field.accessibilityIdentifier()) = \(value)")
        }
        try gmapClose(picker, "OK", tag)
        let ink = (gmapStops(gmapGradient(inkSheet)).first?["ink"] as? [Any])?
            .compactMap(gmapNumber)
        print("INFO: gradient map stop picker: CMYK opened on \(opened), stores ink "
            + "\(String(describing: ink))")
        findings.check(ink == [0.37, 0.12, 0.80, 0.05],
                       "C37 M12 Y80 K5 stores the ink \(String(describing: ink))")
    } else {
        findings.check(false, "CMYK: a click on the stop's well presents no Color Picker")
    }
    try dialogsDismiss(inkSheet, tag)
    try findings.finish()
    print("PASS: gradient map stop picker — the well and a double-click open the Color Picker; "
        + "a pick lands in P3's numbers; the well's own action still recolours; CMYK keeps the ink")
}

// MARK: - gradient map library

/// "gradient map library": with "Probe Map" and "Custom" in the library, on a Display P3
/// document the pop-up keeps its four fixed items first and lists both after a separator; item 3
/// still gives the pair; "Probe Map" gives its stops in P3's numbers (within a code) with their
/// positions, opacity and midpoint and its Smoothness, and the pop-up names it; a Smoothness edit
/// moves it to Custom, and so does a Midpoint typed for its first diamond. MCP `add_adjustment_layer` gradient_map with `{"name": "Probe Map"}` stores
/// the sheet's colours, its smoothness and method classic, `edit_adjustment_layer` with no op
/// takes the layer's and keeps a given smoothness, and `apply_filter` takes it; on a CMYK document
/// the stops carry ink and no color; an unknown name refuses in-band.
func verifyGradientMapLibrary() throws {
    let tag = "[gradient map library]"
    let findings = DialogFindings(tag)
    let authored = [
        GradientStop(position: 0, color: "#102030", opacity: 1),
        GradientStop(position: 0.6, color: "#c04080", opacity: 0.7, midpoint: 0.3),
        GradientStop(position: 1, color: "#f0e0a0", opacity: 1),
    ]
    try GradientPresetLibrary.save(name: "Probe Map", stops: authored, smoothness: 0.25,
                                   replace: true)
    defer { try? GradientPresetLibrary.delete(name: "Probe Map") }
    try GradientPresetLibrary.save(
        name: "Custom", stops: [GradientStop(position: 0, color: "#ff0000", opacity: 1),
                                GradientStop(position: 1, color: "#0000ff", opacity: 1)],
        smoothness: 1, replace: true)
    defer { try? GradientPresetLibrary.delete(name: "Custom") }
    let pair = ToolOptionsStore.shared.sharedState
    defer { ToolOptionsStore.shared.sharedState = pair }

    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    _ = try agentOK("assign_profile", document, ["profile": "display_p3"])
    controller.setPaintInk(nil, color: gmapColor(gmapPurple))
    controller.setBackgroundInk(nil, color: gmapColor(gmapOrange))
    let sheet = try gmapOpen(controller, tag)
    let view = sheet.view
    let popup = try uiControl(view, id: "gradient-map-preset", as: NSPopUpButton.self)
    print("INFO: gradient map library: the pop-up lists \(popup.itemTitles)")
    findings.check(Array(popup.itemTitles.prefix(4)) == gmapFixedTitles,
                   "the first four titles are \(Array(popup.itemTitles.prefix(4)))")
    findings.check(popup.numberOfItems > 4 && popup.item(at: 4)?.isSeparatorItem == true,
                   "no separator after the fixed items")
    let library = Set(popup.itemArray.dropFirst(5).map(\.title))
    findings.check(library.isSuperset(of: ["Probe Map", "Custom"]),
                   "the library items after the separator are \(library)")
    popup.selectItem(at: 3)
    try uiSend(popup, "\(tag) item 3")
    let pairColors = gmapColors(gmapGradient(sheet))
    findings.check(pairColors.count == 2 && gmapNear(pairColors.first, gmapP3(gmapPurple))
                   && gmapNear(pairColors.last, gmapP3(gmapOrange)),
                   "item 3 gives \(pairColors), not the pair in P3's numbers")

    var sheetColors: [String] = []
    if let index = popup.itemArray.firstIndex(where: { $0.title == "Probe Map" }) {
        popup.selectItem(at: index)
        try uiSend(popup, "\(tag) Probe Map")
        let gradient = gmapGradient(sheet)
        let stops = gmapStops(gradient)
        sheetColors = gmapColors(gradient)
        let positions = stops.compactMap { gmapNumber($0["position"]) }
        let opacities = stops.compactMap { gmapNumber($0["opacity"]) }
        let midpoints = stops.map { gmapNumber($0["midpoint"]) }
        let field = try uiControl(view, id: "gradient-map-smoothness", as: NSTextField.self)
        print("INFO: gradient map library: Probe Map gives \(sheetColors) at \(positions), "
            + "opacity \(opacities), midpoints \(midpoints), smoothness "
            + "\(String(describing: gmapNumber(gradient["smoothness"]))), field "
            + "\(field.stringValue), titled \(popup.titleOfSelectedItem ?? "none")")
        findings.check(sheetColors.count == 3
                       && zip(sheetColors, authored).allSatisfy { gmapNear($0, gmapP3($1.color)) },
                       "Probe Map gives \(sheetColors), not its colours in P3's numbers")
        findings.check(positions == [0, 0.6, 1] && opacities == [1, 0.7, 1]
                       && midpoints == [nil, 0.3, nil],
                       "Probe Map gives positions \(positions), opacity \(opacities), midpoints "
                       + "\(midpoints)")
        findings.check(gmapNumber(gradient["smoothness"]) == 0.25 && field.doubleValue == 25,
                       "Probe Map's Smoothness: params \(String(describing: gradient["smoothness"]))"
                       + ", field \(field.stringValue)")
        findings.check(popup.titleOfSelectedItem == "Probe Map",
                       "the pop-up names \(popup.titleOfSelectedItem ?? "none")")
        field.stringValue = "80"
        field.delegate?.controlTextDidChange?(
            Notification(name: NSControl.textDidChangeNotification, object: field))
        findings.check(popup.indexOfSelectedItem == 0,
                       "Smoothness 80 leaves the pop-up at index \(popup.indexOfSelectedItem)")
        // A typed Midpoint changes the stops too, so the pop-up stops naming the gradient.
        popup.selectItem(at: index)
        try uiSend(popup, "\(tag) Probe Map again")
        let ramp = try uiControl(view, id: "gradient-map-ramp", as: GradientEditorView.self)
        let midpoint = try uiControl(view, id: "gradient-map-midpoint", as: NSTextField.self)
        ramp.selectedMidpoint = GradientEditorView.Midpoint(segment: 0, opacity: false)
        ramp.onMidpointSelectionChanged?(ramp.selectedMidpoint)
        let chosen = popup.titleOfSelectedItem ?? "none"
        midpoint.stringValue = "30"
        midpoint.delegate?.controlTextDidChange?(
            Notification(name: NSControl.textDidChangeNotification, object: midpoint))
        let typed = gmapStops(gmapGradient(sheet)).map { gmapNumber($0["midpoint"]) }
        print("INFO: gradient map library: Midpoint 30 on the first diamond of \(chosen) gives "
            + "midpoints \(typed), titled \(popup.titleOfSelectedItem ?? "none")")
        findings.check(chosen == "Probe Map" && typed.first == 0.3
                       && popup.indexOfSelectedItem == 0,
                       "Midpoint 30 on \(chosen) (midpoints \(typed)) leaves the pop-up at "
                       + "index \(popup.indexOfSelectedItem)")
    } else {
        findings.check(false, "the pop-up lists no Probe Map")
    }
    try dialogsDismiss(sheet, tag)

    let named: [String: Any] = [
        "op": "gradient_map", "params": ["gradient": ["stops": ["name": "Probe Map"]]],
    ]
    let reply = try agentCall("add_adjustment_layer", document, named)
    if reply.isError {
        findings.check(false, "add_adjustment_layer with Probe Map refused: \(reply.text)")
    } else {
        let params = document.doc?.adjustmentPayload(document.activeLayerIndex)?.params ?? [:]
        let gradient = params["gradient"] as? [String: Any] ?? [:]
        print("INFO: gradient map library: MCP stores \(gmapColors(gradient)), smoothness "
            + "\(String(describing: gradient["smoothness"])), method "
            + "\(String(describing: params["method"]))")
        findings.check(gmapColors(gradient) == sheetColors && sheetColors.count == 3,
                       "MCP stores \(gmapColors(gradient)), the sheet \(sheetColors)")
        findings.check(gmapNumber(gradient["smoothness"]) == 0.25
                       && params["method"] as? String == "classic",
                       "MCP stores smoothness \(String(describing: gradient["smoothness"])), "
                       + "method \(String(describing: params["method"]))")
        // edit_adjustment_layer names no op (the layer's own is read) and gives a smoothness.
        let layer = document.activeLayerIndex
        let edited = try agentCall("edit_adjustment_layer", document, [
            "layer": layer,
            "params": ["gradient": ["stops": ["name": "Probe Map"], "smoothness": 0.5]],
        ])
        let editedParams = document.doc?.adjustmentPayload(layer)?.params ?? [:]
        let editedGradient = editedParams["gradient"] as? [String: Any] ?? [:]
        findings.check(!edited.isError && gmapColors(editedGradient) == sheetColors
                       && gmapNumber(editedGradient["smoothness"]) == 0.5
                       && editedParams["method"] as? String == "classic",
                       "edit_adjustment_layer with Probe Map stores \(gmapColors(editedGradient)), "
                       + "smoothness \(String(describing: editedGradient["smoothness"])): "
                       + edited.text)
        let filtered = try agentCall("apply_filter", document, [
            "layer": 0, "filter": "gradient_map",
            "params": ["gradient": ["stops": ["name": "Probe Map"]]],
        ])
        findings.check(!filtered.isError, "apply_filter with Probe Map refused: \(filtered.text)")
    }
    let unknown = try agentCall("add_adjustment_layer", document, [
        "op": "gradient_map", "params": ["gradient": ["stops": ["name": "No Such Probe Map"]]],
    ])
    findings.check(unknown.isError && unknown.text.contains("No gradient named"),
                   "an unknown name answers \(unknown.isError ? "an error" : "a result"): "
                   + unknown.text)

    let cmyk = try fixture(width: 64, height: 48)
    defer { cmyk.close() }
    let cmykController = try editor(cmyk)
    try gmapCmyk(cmykController, cmyk, tag)
    let inkReply = try agentCall("add_adjustment_layer", cmyk, named)
    if inkReply.isError {
        findings.check(false, "CMYK add_adjustment_layer with Probe Map refused: \(inkReply.text)")
    } else if let precision = cmyk.doc?.precision {
        let params = cmyk.doc?.adjustmentPayload(cmyk.activeLayerIndex)?.params ?? [:]
        let stops = gmapStops(params["gradient"] as? [String: Any] ?? [:])
        let inks = stops.map { ($0["ink"] as? [Any])?.compactMap(gmapNumber) ?? [] }
        let wants = try authored.map { stop -> [Double] in
            try RasterPrecisionDocument.cmykInk(
                fromSRGB: gmapCodes(stop.color).map { Double($0) / 255 }, document: precision).unit
        }
        print("INFO: gradient map library: CMYK stores inks \(inks), want \(wants)")
        findings.check(stops.count == 3 && stops.allSatisfy { $0["color"] == nil },
                       "CMYK stores \(stops.count) stops, colours \(gmapColors(["stops": stops]))")
        findings.check(inks.count == 3 && zip(inks, wants).allSatisfy { got, want in
            got.count == 4 && zip(got, want).allSatisfy { abs($0 - $1) <= 0.005 }
        }, "CMYK stores inks \(inks), not \(wants)")
    } else {
        findings.check(false, "the CMYK fixture has no typed document")
    }
    try findings.finish()
    print("PASS: gradient map library — the fixed items stay first, the library follows a "
        + "separator; Probe Map lands in P3's numbers with its Smoothness; a Smoothness or Midpoint "
        + "edit shows Custom; MCP's {name} stores the same stops, as ink on CMYK; an unknown name refuses")
}
