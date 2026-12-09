import AppKit

// "picker wells", "color table preview", "color table entries" and "picker gamut label".
//
// "picker wells": every dialog colour well and Layer Style colour swatch opens the app's Color
// Picker over its own sheet, and #2E1A47 typed there reaches the sheet's numbers converted once
// (a well's alpha kept); a stop's double-click in the shared stop editor opens it too; on a
// Display P3 document Photo Filter stores P3's numbers, on a CMYK one the exact ink typed; the
// demo driver's `pick` still finds the Color Table's well and recolours an entry through it with
// no picker; and File ▸ New…'s Background ▸ Custom Colour… opens it as a sheet on the card, with
// no System Colors… and no Colors panel. Each part checks its well's class (or the swatch's
// picker, by reflection) BEFORE anything clicks it, so a well that would open the shared Colors
// panel fails without opening it.
//
// "color table preview": an entry edited in the Color Table draws on the canvas (that entry's
// pixels take the new codes, another entry's keep theirs) with the document and History
// untouched; Cancel clears it and releases its lease; OK publishes one step and clears it.
//
// "color table entries": the Transparent pop-up's items carry the entries' swatches, and the
// selected entry's index and codes show beside the well, following a selection, a pick and the
// transparent index, unclipped inside the sheet.
//
// "picker gamut label": the picker's CMYK alarm carries "Out of CMYK gamut" on the ⚠'s row,
// shown and hidden with it exactly as the working CMYK's separation says, in the 560 pt sheet.
//
// Controls are found by identifier, title and type, so the file names no product API made for it.

private let pwGenericCMYK = URL(
    fileURLWithPath: "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc")

/// #2E1A47's codes, the colour every part picks.
private let pwPurple = [46, 26, 71]

/// `hex`'s three codes; -999s for a spelling that is not six hex digits.
private func pwHexCodes(_ hex: String?) -> [Int] {
    var digits = Substring(hex ?? "")
    if digits.hasPrefix("#") { digits = digits.dropFirst() }
    guard digits.count >= 6, let value = Int(digits.prefix(6), radix: 16) else {
        return [-999, -999, -999]
    }
    return [(value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff]
}

/// `color`'s sRGB codes; -999s when it does not convert.
private func pwCodes(_ color: NSColor?) -> [Int] {
    guard let srgb = color?.usingColorSpace(.sRGB) else { return [-999, -999, -999] }
    return [srgb.redComponent, srgb.greenComponent, srgb.blueComponent]
        .map { Int(($0 * 255).rounded()) }
}

/// Whether every code of `a` is within `tolerance` of `b`'s.
private func pwNear(_ a: [Int], _ b: [Int], _ tolerance: Int = 1) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { abs($0 - $1) <= tolerance }
}

/// The sRGB colour of three codes.
private func pwColor(_ codes: [Int]) -> NSColor {
    NSColor(srgbRed: CGFloat(codes[0]) / 255, green: CGFloat(codes[1]) / 255,
            blue: CGFloat(codes[2]) / 255, alpha: 1)
}

/// #2E1A47 in Display P3's numbers, through AppKit's own conversion.
private func pwPurpleInP3() -> [Int] {
    guard let color = pwColor(pwPurple).usingColorSpace(.displayP3) else { return [-999, -999, -999] }
    return [color.redComponent, color.greenComponent, color.blueComponent]
        .map { Int(($0 * 255).rounded()) }
}

/// The Color Picker `open` presents over `host`, once its window shows; nil when none shows
/// within `seconds`.
private func pwPicker(over host: NSViewController, seconds: Double = 5,
                      _ open: () -> Void) -> ColorPickerSheetController? {
    let known = (host.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open()
    let opened = {
        (host.presentedViewControllers ?? []).compactMap { $0 as? ColorPickerSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try? pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: seconds)
    return opened()
}

/// Presses the picker's `title` button and waits for it to close.
private func pwClose(_ picker: ColorPickerSheetController, _ title: String, _ tag: String) throws {
    guard let button = buttons(picker.view).first(where: { $0.title == title }) else {
        throw ProbeFailure(description: "\(tag) the Color Picker has no \(title) button")
    }
    try uiSend(button, "\(tag) Color Picker \(title)")
    try pumpUntil({ picker.view.window?.isVisible != true }, seconds: 10)
}

/// Types `hex` into the picker's hex field, as Return commits it, then presses OK.
private func pwPickHex(_ picker: ColorPickerSheetController, _ hex: String, _ tag: String) throws {
    let field = try uiControl(picker.view, id: "picker-hex", as: NSTextField.self)
    field.stringValue = hex
    try uiSend(field, "\(tag) hex \(hex)")
    try pwClose(picker, "OK", tag)
}

/// The well `id` under `root`, required to be a `PickerColorWell` before anything clicks it: a
/// plain well's click opens the shared Colors panel.
private func pwWell(_ root: NSView, _ id: String, _ tag: String) throws -> PickerColorWell {
    let well = try uiControl(root, id: id, as: NSColorWell.self)
    guard let picker = well as? PickerColorWell else {
        throw ProbeFailure(description: "\(tag) \(id) is a \(type(of: well)), whose click opens "
            + "the Colors panel rather than the Color Picker")
    }
    return picker
}

/// A click on `well` presents the Color Picker over `host` within 5 s; `hex` typed, then OK.
private func pwPick(_ well: PickerColorWell, over host: NSViewController, _ tag: String,
                    hex: String = "2E1A47") throws {
    guard let picker = pwPicker(over: host, { well.performClick(nil) }) else {
        throw ProbeFailure(description: "\(tag) a click on the well presents no Color Picker over "
            + "the \(type(of: host))")
    }
    try pwPickHex(picker, hex, tag)
}

/// The sheet's default button (Apply or OK), pressed.
private func pwPressDefault(_ sheet: NSViewController, _ tag: String) throws {
    guard let button = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(tag) the sheet has no default button")
    }
    try uiSend(button, "\(tag) \(button.title)")
}

/// The one visible view of type `T` under `root`.
private func pwVisible<T: NSView>(_ root: NSView, _ type: T.Type, _ tag: String) throws -> T {
    guard let view = uiViews(root, as: T.self).first(where: { !$0.isHiddenOrHasHiddenAncestor }) else {
        throw ProbeFailure(description: "\(tag) no visible \(T.self)")
    }
    return view
}

/// A fixture with a second, empty layer for the Layer Style parts.
private func pwStyledDocument() throws -> ImageDocument {
    let document = try fixture(width: 48, height: 40)
    document.applyEdit("Add", record: .notACommand) { try $0.addingLayer(above: 0, name: "Styled") }
    document.undoManager?.removeAllActions()
    return document
}

/// A 64 × 48 fixture converted to Indexed Color: Uniform, no dither.
private func pwIndexedDocument(_ tag: String) throws -> ImageDocument {
    let document = try fixture(width: 64, height: 48)
    _ = try agentOK("convert_mode", document, ["mode": "indexed", "palette": "uniform", "dither": "none"])
    guard document.doc?.isIndexed == true else {
        document.close()
        throw ProbeFailure(description: "\(tag) the fixture did not convert to Indexed Color")
    }
    return document
}

/// The document's Color Table.
private func pwTable(_ document: ImageDocument, _ tag: String) throws -> IndexedColorTable {
    guard let typed = document.doc?.precision else {
        throw ProbeFailure(description: "\(tag) the document has no typed handle")
    }
    return try typed.indexedColorTable()
}

/// Image ▸ Mode ▸ Color Table… over `controller`, laid out.
private func pwColorTable(_ controller: EditorViewController, _ tag: String) throws
    -> ColorTableSheetController {
    let sheet = try dialogsPresent(controller, ColorTableSheetController.self, tag) {
        controller.showColorTable(nil)
    }
    sheet.view.layoutSubtreeIfNeeded()
    return sheet
}

/// An adjustment dialog over `controller`.
private func pwAdjustment(_ controller: EditorViewController, _ op: AdjustmentLayerOp,
                          _ tag: String) throws -> AdjustmentSheet {
    let item = try dialogsItem(op, tag)
    return try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.showAdjustmentSheet(item)
    }
}

/// A params array of numbers, Swift or bridged.
private func pwNumbers(_ value: Any?) -> [Double]? {
    (value as? [Any])?.compactMap { ($0 as? NSNumber)?.doubleValue }
}

// MARK: - picker wells

func verifyPickerWells() throws {
    let parts: [(String, () throws -> Void)] = [
        ("fill", pwFill),
        ("stroke", pwStroke),
        ("fill layer solid", pwFillLayerSolid),
        ("fill layer gradient", pwFillLayerGradient),
        ("gradient tool stops", pwGradientToolStops),
        ("layer style gradient overlay", pwStyleGradientOverlay),
        ("layer style drop shadow", pwStyleDropShadow),
        ("channel options", pwChannelOptions),
        ("proof setup", pwProofSetup),
        ("photo filter", pwPhotoFilter),
        ("black and white", pwBlackAndWhite),
        ("color table", pwColorTableWell),
        ("new document", pwNewDocument),
    ]
    var failures: [String] = []
    for (name, part) in parts {
        do { try autoreleasepool { try part() } } catch { failures.append("\(name): \(error)") }
        // A failed part may leave a preview or job running; let it end first.
        try? pumpUntil({ !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 10)
    }
    try require(failures.isEmpty, "[picker wells] " + failures.joined(separator: " ;; "))
    print("PASS: picker wells — Fill, Stroke, Solid Color, the stop editor (its well and a stop's "
        + "double-click), the Layer Style swatches, Channel Options, Proof Setup, Photo Filter, Black "
        + "& White, the Color Table and New Document's Custom Colour… open the Color Picker; each "
        + "pick reaches its sheet once")
}

/// File ▸ New…'s Background ▸ Custom Colour…: a colour preset names its colour on item 3; the
/// item presents the Color Picker as a sheet on the card (no System Colors…, no Colors panel), and
/// #2E1A47 and OK set the background once. `NewDocumentSheetController.run()` answers the request,
/// so no document opens.
private func pwNewDocument() throws {
    let tag = "[picker wells new document]"
    let seeded = "Picker wells preset \(getpid())"
    let request = try NewDocumentRequest(width: 64, height: 48, ppi: 72,
                                         background: .color(0x33, 0x66, 0x99))
    _ = try NewDocumentPresetLibrary.save(NewDocumentPreset(name: seeded, request: request, unit: .px),
                                          replace: true)
    defer { try? NewDocumentPresetLibrary.delete(name: seeded) }
    var result: NewDocumentRequest?
    try ModalSteps(title: "New Document", timeout: 20, steps: [
        ("the colour preset, then Custom Colour…", { window in
            guard let card = window.contentView else { return false }
            let presets = try uiControl(card, id: "new-document-preset-popup", as: NSPopUpButton.self)
            guard let index = presets.itemTitles.firstIndex(of: seeded) else {
                throw ProbeFailure(description: "\(tag) no \(seeded) preset: \(presets.itemTitles)")
            }
            presets.selectItem(at: index)
            try uiSend(presets, "\(tag) the preset")
            let background = try uiControl(card, id: "new-document-background", as: NSPopUpButton.self)
            try require(background.indexOfSelectedItem == 3 && background.item(at: 3)?.title == "#336699",
                        "\(tag) the preset selects item 3 titled #336699: item "
                        + "\(background.indexOfSelectedItem), \(background.item(at: 3)?.title ?? "-")")
            background.selectItem(at: 3)
            try uiSend(background, "\(tag) Custom Colour…")
            if NSColorPanel.sharedColorPanelExists && NSColorPanel.shared.isVisible {
                NSColorPanel.shared.orderOut(nil)
                throw ProbeFailure(description: "\(tag) Custom Colour… opens the Colors panel")
            }
            return true
        }),
        ("the Color Picker: no System Colors…, #2E1A47, OK", { window in
            guard let picker = window.attachedSheet?.contentViewController as? ColorPickerSheetController,
                  picker.view.window?.isVisible == true else { return false }
            let system = uiViews(picker.view, as: GhostButton.self).filter { $0.toolTip == "System Colors…" }
            try require(system.isEmpty, "\(tag) the card's picker offers System Colors…")
            let hex = try uiControl(picker.view, id: "picker-hex", as: NSTextField.self)
            hex.stringValue = "2E1A47"
            try uiSend(hex, "\(tag) hex 2E1A47")
            guard let ok = buttons(picker.view).first(where: { $0.title == "OK" }) else {
                throw ProbeFailure(description: "\(tag) the Color Picker has no OK button")
            }
            try uiSend(ok, "\(tag) Color Picker OK")
            return true
        }),
        ("the background, then Create", { window in
            guard window.attachedSheet == nil, let card = window.contentView else { return false }
            let background = try uiControl(card, id: "new-document-background", as: NSPopUpButton.self)
            try require(background.indexOfSelectedItem == 3 && background.item(at: 3)?.title == "#2e1a47",
                        "\(tag) OK leaves item 3 selected and titled #2e1a47: item "
                        + "\(background.indexOfSelectedItem), \(background.item(at: 3)?.title ?? "-")")
            try uiSend(try uiControl(card, id: "new-document-create", as: NSButton.self), "\(tag) Create")
            return true
        }),
    ]).run { result = NewDocumentSheetController.run() }
    try require(result?.background == .color(46, 26, 71),
                "\(tag) the request's background is #2e1a47: \(result?.background.name ?? "none")")
}

/// Edit ▸ Fill…'s Color…: a pick keeps the well's alpha.
private func pwFill() throws {
    let tag = "[picker wells fill]"
    let saved = ToolOptionsStore.shared.fillDialog
    defer { ToolOptionsStore.shared.fillDialog = saved }
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    var options = FillDialogOptions()
    options.contents = FillContents.color.rawValue
    options.customColor = "#80808080"
    var applied: FillSettings?
    let sheet = try dialogsPresent(controller, FillSheetController.self, tag) {
        controller.presentAsSheet(FillSheetController(
            coverage: false, quickMask: false, options: options) { applied = $0 })
    }
    let well = try pwWell(sheet.view, "fill-color", tag)
    try pwPick(well, over: sheet, tag)
    try uiSend(try uiControl(sheet.view, id: "fill-apply", as: NSButton.self), "\(tag) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 10)
    let color = applied?.customColor
    try require(pwCodes(color) == pwPurple && abs((color?.alphaComponent ?? 0) - 0.5) < 0.01,
                "\(tag) Apply's colour is #2E1A47 at the well's alpha 0.5: \(String(describing: color))")
}

/// Edit ▸ Stroke…'s colour.
private func pwStroke() throws {
    let tag = "[picker wells stroke]"
    let saved = ToolOptionsStore.shared.strokeDialog
    defer { ToolOptionsStore.shared.strokeDialog = saved }
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    var applied: StrokeSettings?
    let sheet = try dialogsPresent(controller, StrokeSheetController.self, tag) {
        controller.presentAsSheet(StrokeSheetController(
            target: .layer, color: NSColor(srgbRed: 0.5, green: 0.5, blue: 0.5, alpha: 1),
            options: StrokeDialogOptions()) { applied = $0 })
    }
    let well = try pwWell(sheet.view, "stroke-color", tag)
    try pwPick(well, over: sheet, tag)
    try pwPressDefault(sheet, tag)
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 10)
    try require(pwCodes(applied?.color) == pwPurple,
                "\(tag) Apply's colour is #2E1A47: \(String(describing: applied?.color))")
}

/// Layer ▸ New Fill Layer ▸ Solid Color…: the payload keeps the well's alpha.
private func pwFillLayerSolid() throws {
    let tag = "[picker wells fill layer solid]"
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    var applied: FillLayerPayload?
    let sheet = try dialogsPresent(controller, FillLayerSheetController.self, tag) {
        controller.presentAsSheet(FillLayerSheetController(
            title: "Solid Color",
            payload: FillLayerPayload(color: [0.5, 0.5, 0.5, 0.5], canvas: (width: 48, height: 40)),
            reference: (x: 0, y: 0)) { applied = $0 })
    }
    let well = try pwWell(sheet.view, "fill-layer-color", tag)
    try pwPick(well, over: sheet, tag)
    try uiSend(try uiControl(sheet.view, id: "fill-layer-apply", as: NSButton.self), "\(tag) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 10)
    let rgba = applied?.color ?? []
    try require(rgba.count == 4 && rgba.prefix(3).map { Int(($0 * 255).rounded()) } == pwPurple
                    && abs(rgba[3] - 0.5) < 0.01,
                "\(tag) the payload's colour is #2E1A47 at alpha 0.5: \(rgba)")
}

/// The stop editor in `sheet`: its selected stop takes the pick, over that sheet.
private func pwStopPick(_ sheet: NSViewController, _ tag: String) throws
    -> (GradientStopsPane, PickerColorWell) {
    let pane = try pwVisible(sheet.view, GradientStopsPane.self, tag)
    let well = try pwWell(pane, "gradient-stop-color", tag)
    try pwPick(well, over: sheet, tag)
    let stops = pane.fill.stops, index = pane.selectedStopIndex
    let color = stops.indices.contains(index) ? stops[index].color.lowercased() : "none"
    try require(color == "#2e1a47", "\(tag) the selected stop takes #2e1a47: \(color)")
    return (pane, well)
}

/// Layer ▸ New Fill Layer ▸ Gradient…'s stop editor.
private func pwFillLayerGradient() throws {
    let tag = "[picker wells fill layer gradient]"
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, FillLayerSheetController.self, tag) {
        controller.presentAsSheet(FillLayerSheetController(
            title: "Gradient Fill",
            payload: FillLayerPayload(gradient: GradientFill(), canvas: (width: 48, height: 40)),
            reference: (x: 0, y: 0)) { _ in })
    }
    _ = try pwStopPick(sheet, tag)
    try dialogsDismiss(sheet, tag)
}

/// The Gradient tool's stops sheet: the well, then a stop's double-click.
private func pwGradientToolStops() throws {
    let tag = "[picker wells gradient tool stops]"
    let gradient = ToolOptionsStore.shared.gradient
    defer { ToolOptionsStore.shared.gradient = gradient }
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, GradientStopsSheetController.self, tag) {
        controller.presentAsSheet(GradientStopsSheetController(foreground: .black, background: .white) {})
    }
    let (pane, well) = try pwStopPick(sheet, tag)
    // A stop's double-click (`GradientEditorView.onEditColor`) opens the picker too. Should it
    // open the shared Colors panel instead, the panel is closed at once and the part fails.
    let ramp = try uiControl(sheet.view, id: "gradient-stops-ramp", as: GradientEditorView.self)
    var panelOpened = false
    let again = pwPicker(over: sheet) {
        ramp.onEditColor?(ramp.selectedStop)
        if well.isActive || (NSColorPanel.sharedColorPanelExists && NSColorPanel.shared.isVisible) {
            panelOpened = true
            well.deactivate()
            if NSColorPanel.sharedColorPanelExists { NSColorPanel.shared.orderOut(nil) }
        }
    }
    try require(!panelOpened, "\(tag) a stop's double-click opens the Colors panel")
    guard let again else {
        throw ProbeFailure(description: "\(tag) a stop's double-click presents no Color Picker")
    }
    try pwClose(again, "Cancel", tag)
    let stops = pane.fill.stops, index = pane.selectedStopIndex
    let color = stops.indices.contains(index) ? stops[index].color.lowercased() : "none"
    try require(color == "#2e1a47", "\(tag) Cancel leaves the stop #2e1a47: \(color)")
    try dialogsDismiss(sheet, tag)
}

/// Opens layer 1's Layer Style sheet on `kind`.
private func pwLayerStyle(_ controller: EditorViewController, _ kind: LayerStyleEffectKind,
                          _ tag: String) throws -> LayerStyleSheetController {
    let sheet = try dialogsPresent(controller, LayerStyleSheetController.self, tag) {
        controller.editLayerStyle(1, initial: kind)
    }
    sheet.view.layoutSubtreeIfNeeded()
    return sheet
}

/// Layer Style ▸ Gradient Overlay's stop editor.
private func pwStyleGradientOverlay() throws {
    let tag = "[picker wells layer style gradient overlay]"
    let document = try pwStyledDocument()
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try pwLayerStyle(controller, .gradientOverlay, tag)
    _ = try pwStopPick(sheet, tag)
    try dialogsDismiss(sheet, tag)
}

/// Layer Style ▸ Drop Shadow's colour swatch: its picker (by reflection) must be set before the
/// swatch is clicked, since without one the swatch opens the Colors panel.
private func pwStyleDropShadow() throws {
    let tag = "[picker wells layer style drop shadow]"
    let document = try pwStyledDocument()
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try pwLayerStyle(controller, .dropShadow, tag)
    let swatch = try pwVisible(sheet.view, OptionSwatchControl.self, tag)
    guard let slot = Mirror(reflecting: swatch).children.first(where: { $0.label == "picker" })?.value
    else { throw ProbeFailure(description: "\(tag) the swatch has no picker member") }
    let optional = Mirror(reflecting: slot)
    try require(optional.displayStyle != .optional || optional.children.first != nil,
                "\(tag) the colour swatch has no picker, so its click opens the Colors panel")
    guard let picker = pwPicker(over: sheet, { swatch.openPicker() }) else {
        throw ProbeFailure(description: "\(tag) the swatch presents no Color Picker over the sheet")
    }
    try pwPickHex(picker, "2E1A47", tag)
    try require(pwCodes(swatch.color) == pwPurple,
                "\(tag) the swatch takes #2E1A47: \(pwCodes(swatch.color))")
    try dialogsDismiss(sheet, tag)
}

/// Channel Options…' rubylith colour.
private func pwChannelOptions() throws {
    let tag = "[picker wells channel options]"
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    _ = try agentOK("add_channel", document)
    guard let count = document.doc?.channelCount, count > 0 else {
        throw ProbeFailure(description: "\(tag) add_channel added no channel")
    }
    let index = count - 1
    guard let options = ChannelOptionsSheetController(document: document, channel: index) else {
        throw ProbeFailure(description: "\(tag) no Channel Options sheet for channel \(index)")
    }
    let sheet = try dialogsPresent(controller, ChannelOptionsSheetController.self, tag) {
        controller.presentAsSheet(options)
    }
    let well = try pwWell(sheet.view, "channel-options-color", tag)
    try pwPick(well, over: sheet, tag)
    let entries = document.history.entries.count
    try pwPressDefault(sheet, tag)
    try pumpUntil({ sheet.view.window?.isVisible != true && document.history.entries.count == entries + 1 },
                  seconds: 10)
    let info = document.doc?.channelInfo(index)
    let codes = [info?.red, info?.green, info?.blue].map { Int($0 ?? 0) }
    try require(codes == pwPurple, "\(tag) the channel's colour is 46/26/71: \(codes)")
}

/// View ▸ Proof Setup…'s gamut warning colour (enabled with Gamut Warning on).
private func pwProofSetup() throws {
    let tag = "[picker wells proof setup]"
    WorkingCMYK.install()
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, ProofSetupSheetController.self, tag) {
        controller.showProofSetup(nil)
    }
    guard let warning = buttons(sheet.view).first(where: { $0.title == "Gamut Warning" }) else {
        throw ProbeFailure(description: "\(tag) no Gamut Warning box")
    }
    warning.state = .on
    try uiSend(warning, "\(tag) Gamut Warning on")
    let well = try pwWell(sheet.view, "proof-setup-warning-color", tag)
    try pwPick(well, over: sheet, tag)
    try require(pwCodes(sheet.gamutWell.color) == pwPurple,
                "\(tag) the warning colour is #2E1A47: \(pwCodes(sheet.gamutWell.color))")
    try dialogsDismiss(sheet, tag)
}

/// Image ▸ Adjustments ▸ Photo Filter…: sRGB stores the pick, Display P3 its P3 numbers, CMYK
/// the ink typed in the picker exactly.
private func pwPhotoFilter() throws {
    let tag = "[picker wells photo filter]"
    for space in ["sRGB", "Display P3"] {
        let document = try fixture(width: 48, height: 40)
        defer { document.close() }
        let controller = try editor(document)
        if space == "Display P3" { _ = try agentOK("assign_profile", document, ["profile": "display_p3"]) }
        let sheet = try pwAdjustment(controller, .photoFilter, tag)
        let well = try pwWell(sheet.view, "photo-filter-color", "\(tag) \(space)")
        try pwPick(well, over: sheet, "\(tag) \(space)")
        let stored = sheet.currentParams()["color"] as? String
        if space == "sRGB" {
            try require(pwHexCodes(stored) == pwPurple, "\(tag) sRGB stores #2e1a47: \(stored ?? "none")")
        } else {
            try require(pwNear(pwHexCodes(stored), pwPurpleInP3()) && pwHexCodes(stored) != pwPurple,
                        "\(tag) Display P3 stores \(stored ?? "none"), not P3's \(pwPurpleInP3())")
        }
        try dialogsDismiss(sheet, tag)
    }
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    controller.commitColorMode(.cmyk, profile: try Data(contentsOf: pwGenericCMYK), destination: [:],
                               options: CmykConversionOptions(), document: document)
    guard document.doc?.isCmyk == true else { throw ProbeFailure(description: "\(tag) not CMYK") }
    let sheet = try pwAdjustment(controller, .photoFilter, tag)
    guard let stored = pwNumbers(sheet.currentParams()["ink"]), stored.count == 4 else {
        throw ProbeFailure(description: "\(tag) CMYK: the sheet holds no ink")
    }
    let well = try pwWell(sheet.view, "photo-filter-color", "\(tag) CMYK")
    guard let picker = pwPicker(over: sheet, { well.performClick(nil) }) else {
        throw ProbeFailure(description: "\(tag) CMYK: a click presents no Color Picker")
    }
    let ids = ["picker-cmyk-c", "picker-cmyk-m", "picker-cmyk-y", "picker-cmyk-k"]
    let fields = try ids.map { try uiControl(picker.view, id: $0, as: NSTextField.self) }
    let opened = fields.map(\.integerValue)
    let want = stored.map { Int(($0 * 100).rounded()) }
    guard opened == want else {
        try? pwClose(picker, "Cancel", tag)
        throw ProbeFailure(description: "\(tag) CMYK: the picker opens on \(opened), not the stored "
            + "ink \(want)")
    }
    for (field, value) in zip(fields, [37, 12, 80, 5]) {
        field.integerValue = value
        try uiSend(field, "\(tag) \(field.accessibilityIdentifier()) = \(value)")
    }
    try pwClose(picker, "OK", tag)
    let ink = pwNumbers(sheet.currentParams()["ink"]) ?? []
    try require(ink.count == 4 && zip(ink, [0.37, 0.12, 0.80, 0.05]).allSatisfy { abs($0 - $1) < 1e-9 },
                "\(tag) CMYK: C37 M12 Y80 K5 stores the ink exactly: \(ink)")
    try dialogsDismiss(sheet, tag)
}

/// Image ▸ Adjustments ▸ Black & White…'s Tint colour, with Tint on.
private func pwBlackAndWhite() throws {
    let tag = "[picker wells black and white]"
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try pwAdjustment(controller, .blackAndWhite, tag)
    guard let tint = buttons(sheet.view).first(where: { $0.title == "Tint" }) else {
        throw ProbeFailure(description: "\(tag) no Tint box")
    }
    tint.state = .on
    try uiSend(tint, "\(tag) Tint on")
    let well = try pwWell(sheet.view, "black-and-white-tint-color", tag)
    try pwPick(well, over: sheet, tag)
    let stored = sheet.currentParams()["tint_color"] as? String
    try require(pwHexCodes(stored) == pwPurple, "\(tag) tint_color is #2e1a47: \(stored ?? "none")")
    try dialogsDismiss(sheet, tag)
}

/// Image ▸ Mode ▸ Color Table…'s well: a pick and OK edit entry 0 as one step; then the demo
/// driver's `pick` finds the same well and recolours an entry through its action, no picker.
private func pwColorTableWell() throws {
    let tag = "[picker wells color table]"
    let document = try pwIndexedDocument(tag)
    defer { document.close() }
    let controller = try editor(document)
    let entries = document.history.entries.count
    let sheet = try pwColorTable(controller, tag)
    let well = try pwWell(sheet.view, "color-table-color", tag)
    try pwPick(well, over: sheet, tag)
    try uiSend(try uiControl(sheet.view, id: "color-table-ok", as: NSButton.self), "\(tag) OK")
    try pumpUntil({
        sheet.view.window?.isVisible != true && !BackgroundWork.occupied
            && document.history.entries.count > entries
    }, seconds: 30)
    let first = try pwTable(document, tag).colors.first.map { $0.map { Int($0) } } ?? []
    try require(first == pwPurple && document.history.entries.count == entries + 1,
                "\(tag) OK stores entry 0 as 46/26/71 in one step: \(first), "
                + "\(document.history.entries.count - entries) steps")

    let again = try pwColorTable(controller, tag)
    guard let window = document.windowControllers.first?.window,
          let target = DemoDriverTargets.colorWell(.identifier("color-table-color"), in: window) else {
        try dialogsDismiss(again, tag)
        throw ProbeFailure(description: "\(tag) the demo driver finds no colour well color-table-color")
    }
    let shown = try uiControl(again.view, id: "color-table-color", as: NSColorWell.self)
    let swatches = try uiControl(again.view, id: "color-table-swatches", as: ColorTableSwatchView.self)
    let demo = [20, 160, 90]
    target.well.color = pwColor(demo)
    try uiSend(target.well, "\(tag) the demo pick")
    let entry = swatches.colors.first.map { $0.map { Int($0) } } ?? []
    let presented = again.presentedViewControllers ?? []
    try dialogsDismiss(again, tag)
    try require(target.well === shown, "\(tag) the demo driver's well is the sheet's")
    try require(entry == demo && presented.isEmpty,
                "\(tag) the demo pick sets entry 0 to \(entry) with \(presented.count) sheets over the dialog")
}

// MARK: - color table preview

/// A rendered image's straight RGBA8, row 0 = top, drawn in its own RGB space.
private func pwPixels(_ image: CGImage) throws -> (width: Int, bytes: [UInt8]) {
    let (width, height) = (image.width, image.height)
    let own = image.colorSpace.flatMap { $0.model == .rgb ? $0 : nil }
    guard let space = own ?? CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width * 4, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
          let data = context.data else {
        throw ProbeFailure(description: "no RGBA8 context for a \(width) × \(height) image")
    }
    context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    let bound = data.bindMemory(to: UInt8.self, capacity: width * height * 4)
    return (width, Array(UnsafeBufferPointer(start: bound, count: width * height * 4)))
}

private func pwPixel(_ pixels: (width: Int, bytes: [UInt8]), _ x: Int, _ y: Int) -> [Int] {
    let p = (y * pixels.width + x) * 4
    return [Int(pixels.bytes[p]), Int(pixels.bytes[p + 1]), Int(pixels.bytes[p + 2])]
}

/// The table entry within a code of `codes`, or nil.
private func pwEntry(_ codes: [Int], in table: IndexedColorTable) -> Int? {
    table.colors.firstIndex { pwNear($0.map { Int($0) }, codes) }
}

func verifyColorTablePreview() throws {
    let tag = "[color table preview]"
    let entryBytes = SelectionWorkBudget.scratchBytes
    let document = try pwIndexedDocument(tag)
    defer { document.close() }
    let controller = try editor(document)
    let canvas: ImageCanvasView = controller.canvas
    guard let base = document.doc, let render = PreparedDocumentEdit(base).preview else {
        throw ProbeFailure(description: "\(tag) the document does not render")
    }
    let table = try pwTable(document, tag)
    let before = try pwPixels(render)
    // One pixel's entry, and a pixel of another entry.
    let probe = (x: 10, y: 10)
    guard let edited = pwEntry(pwPixel(before, probe.x, probe.y), in: table) else {
        throw ProbeFailure(description: "\(tag) pixel 10,10 matches no entry")
    }
    var other: (x: Int, y: Int, codes: [Int])?
    search: for y in 0..<render.height {
        for x in 0..<render.width {
            let codes = pwPixel(before, x, y)
            if let entry = pwEntry(codes, in: table), entry != edited {
                other = (x, y, codes)
                break search
            }
        }
    }
    guard let other else { throw ProbeFailure(description: "\(tag) the fixture holds one entry") }
    let newCodes = [250, 5, 180]
    let entries = document.history.entries.count

    /// Opens the dialog, selects the edited entry and gives it `newCodes` through the well's action.
    func edit() throws -> ColorTableSheetController {
        let sheet = try pwColorTable(controller, tag)
        let swatches = try uiControl(sheet.view, id: "color-table-swatches", as: ColorTableSwatchView.self)
        swatches.onSelect?(edited)
        let well = try uiControl(sheet.view, id: "color-table-color", as: NSColorWell.self)
        well.color = pwColor(newCodes)
        try uiSend(well, "\(tag) entry \(edited) set to \(newCodes)")
        return sheet
    }

    let sheet = try edit()
    do {
        try pumpUntil({ canvas.previewImage != nil }, seconds: 30)
    } catch {
        try? dialogsDismiss(sheet, tag)
        throw ProbeFailure(description: "\(tag) an edited entry draws no preview on the canvas")
    }
    guard let image = canvas.previewImage else { throw ProbeFailure(description: "\(tag) no preview") }
    let shown = try pwPixels(image)
    let moved = pwPixel(shown, probe.x, probe.y), kept = pwPixel(shown, other.x, other.y)
    try require(pwNear(moved, newCodes), "\(tag) entry \(edited)'s pixel previews \(moved), not \(newCodes)")
    try require(pwNear(kept, other.codes), "\(tag) another entry's pixel previews \(kept), not \(other.codes)")
    try require(document.doc === base && document.history.entries.count == entries,
                "\(tag) the preview leaves the document and History untouched")
    try uiSend(try uiControl(sheet.view, id: "color-table-cancel", as: NSButton.self), "\(tag) Cancel")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 10)
    try require(canvas.previewImage == nil, "\(tag) Cancel clears the preview")
    try pumpUntil({ SelectionWorkBudget.scratchBytes <= entryBytes }, seconds: 30)
    try require(document.doc === base, "\(tag) Cancel changes nothing")

    let second = try edit()
    try pumpUntil({ canvas.previewImage != nil }, seconds: 30)
    try uiSend(try uiControl(second.view, id: "color-table-ok", as: NSButton.self), "\(tag) OK")
    try pumpUntil({
        second.view.window?.isVisible != true && !BackgroundWork.occupied
            && document.history.entries.count > entries
    }, seconds: 30)
    try require(document.history.entries.count == entries + 1, "\(tag) OK publishes one step")
    try require(canvas.previewImage == nil, "\(tag) OK leaves no preview once published")
    let stored = try pwTable(document, tag).colors[edited].map { Int($0) }
    try require(stored == newCodes, "\(tag) OK stores entry \(edited) as \(stored)")
    try pumpUntil({ SelectionWorkBudget.scratchBytes <= entryBytes }, seconds: 30)
    print("PASS: color table preview — an edited entry draws on the canvas with the document "
        + "untouched; Cancel clears it and its lease; OK publishes one step and clears it")
}

// MARK: - color table entries

/// The sRGB codes at the centre of `image` drawn at its point size.
private func pwCentre(_ image: NSImage) -> [Int] {
    let width = Int(image.size.width.rounded()), height = Int(image.size.height.rounded())
    guard width > 0, height > 0, let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width * 4, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return [-999, -999, -999] }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    image.draw(in: NSRect(x: 0, y: 0, width: width, height: height))
    NSGraphicsContext.restoreGraphicsState()
    guard let data = context.data else { return [-999, -999, -999] }
    let bytes = data.bindMemory(to: UInt8.self, capacity: width * height * 4)
    let p = ((height / 2) * width + width / 2) * 4
    return [Int(bytes[p]), Int(bytes[p + 1]), Int(bytes[p + 2])]
}

/// What the codes label reads for `codes`.
private func pwCodesText(_ codes: [Int]) -> String {
    "\(codes[0]), \(codes[1]), \(codes[2]) · "
        + String(format: "#%02X%02X%02X", codes[0], codes[1], codes[2])
}

/// Whether `label` shows its whole text inside `root`'s bounds.
private func pwFits(_ label: NSTextField, in root: NSView) -> Bool {
    let frame = dialogsFrame(label, in: root)
    return label.fittingSize.width <= label.frame.width + 0.5
        && root.bounds.insetBy(dx: -0.5, dy: -0.5).contains(frame)
}

func verifyColorTableEntries() throws {
    let tag = "[color table entries]"
    let findings = DialogFindings(tag)
    let document = try pwIndexedDocument(tag)
    defer { document.close() }
    let controller = try editor(document)
    let table = try pwTable(document, tag)
    let sheet = try pwColorTable(controller, tag)
    let view = sheet.view
    let popup = try uiControl(view, id: "color-table-transparent", as: NSPopUpButton.self)
    let swatches = try uiControl(view, id: "color-table-swatches", as: ColorTableSwatchView.self)
    let well = try uiControl(view, id: "color-table-color", as: NSColorWell.self)
    let index = try? uiControl(view, id: "color-table-entry-index", as: NSTextField.self)
    let codes = try? uiControl(view, id: "color-table-entry-codes", as: NSTextField.self)
    findings.check(index != nil && codes != nil, "no color-table-entry-index or -codes label")

    findings.check(popup.numberOfItems == table.colors.count + 1,
                   "the pop-up holds \(popup.numberOfItems) items for \(table.colors.count) entries")
    findings.check(popup.item(at: 0)?.title == "None" && popup.item(at: 0)?.image == nil,
                   "item 0 is \(popup.item(at: 0)?.title ?? "none") with an image")
    var wrong: [String] = []
    for (entry, entryCodes) in table.colors.enumerated() {
        let want = entryCodes.map { Int($0) }
        guard let image = popup.item(at: entry + 1)?.image else { wrong.append("\(entry): no image"); continue }
        let centre = pwCentre(image)
        if !pwNear(centre, want) { wrong.append("\(entry): \(centre) not \(want)") }
    }
    findings.check(wrong.isEmpty, "item swatches: \(wrong.prefix(4).joined(separator: ", "))"
                   + (wrong.count > 4 ? " and \(wrong.count - 4) more" : ""))

    func reads(_ entry: Int, _ entryCodes: [Int], transparent: Bool, _ step: String) {
        view.layoutSubtreeIfNeeded()
        let indexText = transparent ? "Entry \(entry) · transparent" : "Entry \(entry)"
        findings.check(index?.stringValue == indexText,
                       "\(step): the index reads \(index?.stringValue ?? "nothing"), not \(indexText)")
        findings.check(codes?.stringValue == pwCodesText(entryCodes),
                       "\(step): the codes read \(codes?.stringValue ?? "nothing"), not "
                       + pwCodesText(entryCodes))
        for label in [index, codes].compactMap({ $0 }) {
            findings.check(pwFits(label, in: view), "\(step): \"\(label.stringValue)\" is clipped "
                           + "(fits \(label.fittingSize.width), frame \(label.frame.width)) or "
                           + "outside the sheet")
        }
    }
    reads(0, table.colors[0].map { Int($0) }, transparent: false, "opening")
    swatches.onSelect?(5)
    reads(5, table.colors[5].map { Int($0) }, transparent: false, "entry 5 selected")
    let picked = [250, 5, 180]
    well.color = pwColor(picked)
    try uiSend(well, "\(tag) entry 5 set to \(picked)")
    reads(5, picked, transparent: false, "entry 5 picked")
    let image = popup.item(at: 6)?.image
    findings.check(image.map { pwNear(pwCentre($0), picked) } == true,
                   "item 6's swatch is \(image.map(pwCentre) ?? []) after the pick, not \(picked)")
    popup.selectItem(at: 6)
    try uiSend(popup, "\(tag) Transparent entry 5")
    reads(5, picked, transparent: true, "entry 5 transparent")
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: color table entries — the Transparent items carry the entries' swatches, and the "
        + "selected entry's index and codes follow a selection, a pick and the transparent index")
}

// MARK: - picker gamut label

func verifyPickerGamutLabel() throws {
    let tag = "[picker gamut label]"
    let findings = DialogFindings(tag)
    WorkingCMYK.install()
    let shared = ToolOptionsStore.shared.sharedState
    defer { ToolOptionsStore.shared.sharedState = shared }
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    controller.resetColors()
    let sheet = try dialogsPresent(controller, ColorPickerSheetController.self, tag) {
        controller.presentColorPicker(.foreground)
    }
    let view = sheet.view
    let alarm = try uiControl(view, id: "picker-cmyk-gamut-alarm", as: NSTextField.self)
    let label: NSTextField
    do {
        label = try uiControl(view, id: "picker-cmyk-gamut-label", as: NSTextField.self)
    } catch {
        try? pwClose(sheet, "Cancel", tag)
        throw ProbeFailure(description: "\(tag) the alarm has no label: \(error)")
    }

    func expect(_ codes: [Int], _ step: String, required: Bool) throws {
        view.layoutSubtreeIfNeeded()
        let separation = try RasterPrecisionDocument.separate(
            rgb: codes.map { Double($0) / 255 }, rgbProfile: nil, document: nil)
        let out = separation.outOfGamut
        if required { findings.check(out, "\(step): the working CMYK does not flag it") }
        findings.check(alarm.isHidden == !out, "\(step): the ⚠ is \(alarm.isHidden ? "hidden" : "shown")"
                       + " for out of gamut \(out)")
        findings.check(label.isHidden == !out, "\(step): the label is "
                       + "\(label.isHidden ? "hidden" : "shown") for out of gamut \(out)")
        guard out else { return }
        findings.check(label.stringValue == "Out of CMYK gamut", "\(step): the label reads "
                       + "\"\(label.stringValue)\"")
        let a = dialogsFrame(alarm, in: view), l = dialogsFrame(label, in: view)
        findings.check(abs(a.midY - l.midY) <= max(a.height, l.height) / 2,
                       "\(step): the label (\(l)) is not on the ⚠'s row (\(a))")
        findings.check(pwFits(label, in: view), "\(step): the label is clipped (fits "
                       + "\(label.fittingSize.width), frame \(label.frame.width)) or outside the sheet")
    }
    try expect([0, 0, 0], "#000000", required: true)
    let hex = try uiControl(view, id: "picker-hex", as: NSTextField.self)
    hex.stringValue = "808080"
    try uiSend(hex, "\(tag) hex 808080")
    try expect([128, 128, 128], "#808080", required: false)
    findings.check(abs(view.frame.width - 560) < 0.5, "the sheet is \(view.frame.width) pt wide, not 560")
    try pwClose(sheet, "Cancel", tag)
    try findings.finish()
    print("PASS: picker gamut label — \"Out of CMYK gamut\" sits on the ⚠'s row, shown and hidden "
        + "with it as the working CMYK's separation says, in the 560 pt sheet")
}
