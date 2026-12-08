import AppKit

// The Export sheet's own layout and checks, through its controls' `export.*` identifiers:
// "export sheet fit" (one height whatever rows show), "export sheet grid" (the controls share
// one left edge), "export sheet value" (Value and Quality refused in the sheet's words, the last
// preview kept), "export sheet size line", "export sheet units" (Value's label and unit, the
// Quality slider, the pop-ups' first items) and the two unreadable-number cases. Each case
// presents its own sheet on its own fixture and closes both before it returns.

private let sheetCMYKProfile = URL(
    fileURLWithPath: "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc")

/// The Export sheet `controller` presents for `scope`, once its first preview has encoded.
private func sheetOpen(_ controller: EditorViewController, _ scope: ExportScope,
                       initial: ExportSettings? = nil,
                       _ tag: String) throws -> ExportWorkspaceSheetController {
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    controller.presentExport(scope: scope, initial: initial)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? ExportWorkspaceSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Export sheet") }
    try sheetSaves(sheet, "\(tag) the first preview")
    return sheet
}

/// The status line's text.
private func sheetStatus(_ sheet: ExportWorkspaceSheetController) -> String {
    (try? uiControl(sheet.view, id: "export.status", as: NSTextField.self))?.stringValue ?? "none"
}

/// Waits for Export… to enable: the current settings' preview has encoded.
private func sheetSaves(_ sheet: ExportWorkspaceSheetController, _ what: String) throws {
    let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
    do { try pumpUntil({ save.isEnabled }, seconds: 60) } catch {
        throw ProbeFailure(description: "\(what): Export… never enabled; the status line reads "
                           + "\"\(sheetStatus(sheet))\"")
    }
}

/// Presses the sheet's Esc button and waits for it to close. Run from a `defer`, so it never
/// throws; a sheet already closed is left alone.
private func sheetClose(_ sheet: ExportWorkspaceSheetController) {
    guard sheet.view.window?.isVisible == true,
          let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        return
    }
    try? uiSend(cancel, "Cancel")
    try? pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// Selects item `index` of the pop-up `id` and sends its action, as a choice does.
private func sheetChoose(_ sheet: ExportWorkspaceSheetController, _ id: String, at index: Int,
                         _ tag: String) throws {
    let popup = try uiControl(sheet.view, id: id, as: NSPopUpButton.self)
    try require(index < popup.numberOfItems, "\(tag) \(id) has an item \(index): \(popup.itemTitles)")
    popup.selectItem(at: index)
    try uiSend(popup, "\(tag) \(id) item \(index)")
}

/// Selects the item titled `title` of the pop-up `id` and sends its action.
private func sheetChoose(_ sheet: ExportWorkspaceSheetController, _ id: String, title: String,
                         _ tag: String) throws {
    let popup = try uiControl(sheet.view, id: id, as: NSPopUpButton.self)
    guard let index = popup.itemTitles.firstIndex(of: title) else {
        throw ProbeFailure(description: "\(tag) \(id) has no \"\(title)\": \(popup.itemTitles)")
    }
    try sheetChoose(sheet, id, at: index, tag)
}

/// Writes `text` into the field `id` and sends its action, as Return does.
private func sheetType(_ sheet: ExportWorkspaceSheetController, _ id: String, _ text: String,
                       _ tag: String) throws {
    let field = try uiControl(sheet.view, id: id, as: NSTextField.self)
    field.stringValue = text
    try uiSend(field, "\(tag) \(id) \"\(text)\"")
}

/// Ticks Output sharpening and waits for its encode.
private func sheetSharpen(_ sheet: ExportWorkspaceSheetController, _ tag: String) throws {
    let box = try uiControl(sheet.view, id: "export.sharpen", as: NSButton.self)
    box.state = .on
    try uiSend(box, "\(tag) Output sharpening on")
    try sheetSaves(sheet, "\(tag) Output sharpening on")
}

/// Waits up to 30 s for the status line to read `expected`, then requires it.
private func sheetStatusReads(_ sheet: ExportWorkspaceSheetController, _ expected: String,
                              _ what: String) throws {
    try? pumpUntil({ sheetStatus(sheet) == expected }, seconds: 30)
    try require(sheetStatus(sheet) == expected,
                "\(what): the status line reads \"\(expected)\": \"\(sheetStatus(sheet))\"")
}

/// Waits up to 30 s for a refusal (neither the encode's own line nor a result's pixel line), then
/// requires that it starts with a capital, Export… is disabled and the last preview stays, dimmed.
private func sheetRefused(_ sheet: ExportWorkspaceSheetController, _ what: String) throws {
    let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
    let preview = try uiControl(sheet.view, id: "export.preview", as: NSImageView.self)
    let settled = {
        let text = sheetStatus(sheet)
        return !save.isEnabled && text != "Encoding preview…" && !text.hasSuffix("-bit")
            && !text.hasSuffix(" encoded") && !text.isEmpty
    }
    try? pumpUntil(settled, seconds: 30)
    let text = sheetStatus(sheet)
    try require(settled() && text.first.map { $0.isUppercase } == true,
                "\(what): a refusal starting with a capital: \"\(text)\"")
    try require(preview.image != nil && preview.alphaValue < 1,
                "\(what): the last preview stays, dimmed: image \(preview.image != nil), "
                + "alpha \(preview.alphaValue)")
}

/// "export sheet fit": the sheet's height and its window's frame stay put as rows show and hide,
/// at 668 pt or less (a 720 pt window holds it): JPEG through Long edge, Output sharpening, Smart
/// Sharpen and Display P3; a 16-bit TIFF at 8 bits (Dither) through the same four; a CMYK TIFF
/// with its note through the same four.
func verifyExportSheetFit() throws {
    let tag = "[export sheet fit]"
    var report: [String] = []
    var problems: [String] = []
    let common: [(String, (ExportWorkspaceSheetController) throws -> Void)] = [
        ("Long edge", { try sheetChoose($0, "export.size", at: 3, tag) }),
        ("Output sharpening", { try sheetSharpen($0, tag) }),
        ("Smart Sharpen", { try sheetChoose($0, "export.sharpenMethod", at: 1, tag) }),
        ("Display P3", { try sheetChoose($0, "export.profile", title: "Display P3", tag) }),
    ]
    /// Opens `scope` on `document`, then records the height and frame at open and after each step.
    func measure(_ name: String, _ document: ImageDocument, _ scope: ExportScope,
                 _ steps: [(String, (ExportWorkspaceSheetController) throws -> Void)],
                 opened: (ExportWorkspaceSheetController) throws -> Void = { _ in }) throws {
        let sheet = try sheetOpen(try editor(document), scope, tag)
        defer { sheetClose(sheet) }
        try opened(sheet)
        var heights: [CGFloat] = []
        var frames: [NSRect] = []
        func record() {
            RunLoop.main.run(until: Date().addingTimeInterval(0.1))
            sheet.view.window?.layoutIfNeeded()
            heights.append(sheet.view.fittingSize.height)
            frames.append(sheet.view.window?.frame ?? .zero)
        }
        record()
        for (what, step) in steps {
            try step(sheet)
            try sheetSaves(sheet, "\(tag) \(name) \(what)")
            record()
        }
        let listed = heights.map { String(format: "%.1f", $0) }.joined(separator: "/")
        report.append("\(name) \(listed)")
        let tallest = heights.max() ?? 0
        if tallest > 668 { problems.append("\(name) is \(String(format: "%.1f", tallest)) pt tall") }
        if tallest - (heights.min() ?? 0) > 0.5 { problems.append("\(name)'s height moves") }
        let first = frames.first ?? .zero
        let moved = frames.contains {
            abs($0.minX - first.minX) > 0.5 || abs($0.minY - first.minY) > 0.5
                || abs($0.width - first.width) > 0.5 || abs($0.height - first.height) > 0.5
        }
        if moved {
            problems.append("\(name)'s window moves: " + frames.map {
                String(format: "%.0f,%.0f %.0fx%.0f", $0.minX, $0.minY, $0.width, $0.height)
            }.joined(separator: " / "))
        }
    }

    let byte = try fixture(width: 64, height: 48)
    do {
        defer { byte.close() }
        try measure("JPEG", byte, .format(.jpeg), common)
    }

    let deep = try precisionFixture(width: 64, height: 48)
    do {
        defer { deep.close() }
        let eight: (String, (ExportWorkspaceSheetController) throws -> Void) = ("8-bit", { sheet in
            try sheetChoose(sheet, "export.depth", title: "8-bit", tag)
            let dither = try uiControl(sheet.view, id: "export.dither", as: NSPopUpButton.self)
            try require(!dither.isHiddenOrHasHiddenAncestor, "\(tag) an 8-bit TIFF of a 16-bit "
                        + "document shows Dither")
        })
        try measure("16-bit TIFF", deep, .format(.tiff), [eight] + common)
    }

    let cmyk = try fixture(width: 64, height: 48)
    do {
        defer { cmyk.close() }
        let controller = try editor(cmyk)
        controller.commitColorMode(.cmyk, profile: try Data(contentsOf: sheetCMYKProfile),
                                   destination: [:], options: CmykConversionOptions(),
                                   document: cmyk)
        guard cmyk.doc?.isCmyk == true else { throw ProbeFailure(description: "\(tag) not CMYK") }
        try measure("CMYK TIFF", cmyk, .format(.tiff), common, opened: { sheet in
            let note = try uiControl(sheet.view, id: "export.cmykNote", as: NSView.self)
            try require(!note.isHiddenOrHasHiddenAncestor, "\(tag) a CMYK TIFF shows its note")
        })
    }
    let heights = report.joined(separator: "; ")
    try require(problems.isEmpty, "\(tag) \(problems.joined(separator: "; ")) (heights \(heights))")
    print("PASS: export sheet fit — one height and one window frame per sheet as rows show and "
        + "hide, at most 668 pt: \(heights)")
}

/// "export sheet grid": at JPEG with Long edge and Output sharpening, every control starts at one
/// x (alignment rects, within 1 pt), whatever its label's width.
func verifyExportSheetGrid() throws {
    let tag = "[export sheet grid]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let sheet = try sheetOpen(try editor(document), .format(.jpeg), tag)
    defer { sheetClose(sheet) }
    try sheetChoose(sheet, "export.size", at: 3, tag)
    try sheetSaves(sheet, "\(tag) Long edge")
    try sheetSharpen(sheet, tag)
    sheet.view.window?.layoutIfNeeded()
    sheet.view.layoutSubtreeIfNeeded()
    let ids = ["export.quality", "export.size", "export.sizeValue", "export.profile",
               "export.sharpen", "export.sharpenMethod", "export.sharpenRadius",
               "export.sharpenAmount", "export.sharpenThreshold", "export.embedProfile",
               "export.stripMetadata", "export.metadata", "export.presets"]
    var lefts: [(id: String, x: CGFloat)] = []
    for id in ids {
        let view = try uiControl(sheet.view, id: id, as: NSView.self)
        try require(!view.isHiddenOrHasHiddenAncestor, "\(tag) \(id) is shown")
        guard let parent = view.superview else {
            throw ProbeFailure(description: "\(tag) \(id) has no superview")
        }
        let rect = parent.convert(view.alignmentRect(forFrame: view.frame), to: sheet.view)
        lefts.append((id, rect.minX))
    }
    let xs = lefts.map(\.x)
    let spread = (xs.max() ?? 0) - (xs.min() ?? 0)
    let listing = lefts.map { "\($0.id) \(String(format: "%.1f", $0.x))" }
        .joined(separator: ", ")
    try require(spread <= 1, "\(tag) the controls start at one x: spread "
                + "\(String(format: "%.1f", spread)) pt (\(listing))")
    print("PASS: export sheet grid — \(ids.count) controls start within "
        + "\(String(format: "%.1f", spread)) pt of one another at x \(String(format: "%.1f", xs.min() ?? 0))")
}

/// "export sheet value": Value 0 or empty at Long edge, a scale of 0 or 1601 % and Quality 0 are
/// refused in the sheet's own sentence with Export… disabled and the last preview kept, dimmed;
/// 1600 % encodes; a Width over the format's cap is the core's refusal, starting with a capital.
func verifyExportSheetValue() throws {
    let tag = "[export sheet value]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let sheet = try sheetOpen(try editor(document), .format(.jpeg), tag)
    defer { sheetClose(sheet) }
    let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
    let preview = try uiControl(sheet.view, id: "export.preview", as: NSImageView.self)
    func refusedWith(_ sentence: String, _ what: String) throws {
        try sheetStatusReads(sheet, sentence, "\(tag) \(what)")
        try require(preview.image != nil && preview.alphaValue < 1,
                    "\(tag) \(what): the last preview stays, dimmed: image \(preview.image != nil), "
                    + "alpha \(preview.alphaValue)")
        try require(!save.isEnabled, "\(tag) \(what): Export… is disabled")
    }

    try sheetChoose(sheet, "export.size", at: 3, tag)
    try sheetSaves(sheet, "\(tag) Long edge")
    let longEdge = "Enter a long edge of at least 1 px."
    try sheetType(sheet, "export.sizeValue", "0", tag)
    try refusedWith(longEdge, "Long edge 0")
    try sheetType(sheet, "export.sizeValue", "", tag)
    try refusedWith(longEdge, "Long edge empty")

    try sheetChoose(sheet, "export.size", at: 4, tag)
    try sheetSaves(sheet, "\(tag) Scale %")
    let scale = "Enter a scale above 0% and at most 1600%."
    try sheetType(sheet, "export.sizeValue", "0", tag)
    try refusedWith(scale, "Scale 0 %")
    try sheetType(sheet, "export.sizeValue", "1601", tag)
    try refusedWith(scale, "Scale 1601 %")
    try sheetType(sheet, "export.sizeValue", "1600", tag)
    try sheetSaves(sheet, "\(tag) Scale 1600 %")

    try sheetType(sheet, "export.quality", "0", tag)
    try refusedWith("Enter a quality from 1 to 100.", "Quality 0")
    try sheetType(sheet, "export.quality", "90", tag)
    try sheetSaves(sheet, "\(tag) Quality 90")

    try sheetChoose(sheet, "export.size", at: 1, tag)
    try sheetSaves(sheet, "\(tag) Width")
    try sheetType(sheet, "export.sizeValue", "70000", tag)
    try sheetRefused(sheet, "\(tag) Width 70000")
    let refusal = sheetStatus(sheet)
    print("PASS: export sheet value — Long edge 0 and empty, Scale 0 % and 1601 % and Quality 0 "
        + "are refused in the sheet's words with Export… disabled and the last preview dimmed; "
        + "1600 % and Quality 90 encode; Width 70000 reads \"\(refusal)\"")
}

/// "export sheet size line": under the preview the encoded size, as ByteCountFormatter writes the
/// result's bytes, in type at least 13 pt and larger than the line under it, which reads the
/// pixels and the depth.
func verifyExportSheetSizeLine() throws {
    let tag = "[export sheet size line]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let sheet = try sheetOpen(try editor(document), .format(.jpeg), tag)
    defer { sheetClose(sheet) }
    let size = try uiControl(sheet.view, id: "export.fileSize", as: NSTextField.self)
    let status = try uiControl(sheet.view, id: "export.status", as: NSTextField.self)
    guard let bytes = floatViewEncodedBytes(sheet) else {
        throw ProbeFailure(description: "\(tag) no encoded result")
    }
    let expected = ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
    try require(size.stringValue == expected,
                "\(tag) the size line reads \"\(expected)\": \"\(size.stringValue)\"")
    let sizePoints = size.font?.pointSize ?? 0
    let statusPoints = status.font?.pointSize ?? 0
    try require(sizePoints >= 13 && sizePoints > statusPoints,
                "\(tag) the size line is at least 13 pt and larger than the status line: "
                + "\(sizePoints) against \(statusPoints)")
    try require(size.textColor == DS.textStrong,
                "\(tag) the size line is in the strong text colour: \(String(describing: size.textColor))")
    try require(status.stringValue == "64×48 px · 8-bit",
                "\(tag) the status line reads the pixels and the depth: \"\(status.stringValue)\"")
    print("PASS: export sheet size line — \"\(expected)\" at \(sizePoints) pt over "
        + "\"\(status.stringValue)\" at \(statusPoints) pt")
}

/// "export sheet units": the Metadata policy and Preset pop-ups start at "None"; Value's label and
/// unit follow the size mode; the Quality slider runs 1…100 from 90 and writes the field; a record
/// carrying a policy no library row names shows "Custom", and choosing item 0 makes it "None"; a
/// policy and a preset named "None" are rows of their own beside item 0.
func verifyExportSheetUnits() throws {
    let tag = "[export sheet units]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    do {
        let sheet = try sheetOpen(controller, .format(.jpeg), tag)
        defer { sheetClose(sheet) }
        let metadata = try uiControl(sheet.view, id: "export.metadata", as: NSPopUpButton.self)
        let presets = try uiControl(sheet.view, id: "export.presets", as: NSPopUpButton.self)
        try require(metadata.itemTitles.first == "None" && presets.itemTitles.first == "None",
                    "\(tag) the policy and preset pop-ups start at None: "
                    + "\(metadata.itemTitles.first ?? "none"), \(presets.itemTitles.first ?? "none")")
        for (index, name, unit) in [(1, "Width", "px"), (2, "Height", "px"),
                                    (3, "Long edge", "px"), (4, "Scale", "%")] {
            try sheetChoose(sheet, "export.size", at: index, tag)
            try sheetSaves(sheet, "\(tag) \(name)")
            let label = try uiControl(sheet.view, id: "export.sizeValueLabel", as: NSTextField.self)
            let shown = try uiControl(sheet.view, id: "export.sizeUnit", as: NSTextField.self)
            try require(label.stringValue == name && shown.stringValue == unit
                        && !label.isHiddenOrHasHiddenAncestor && !shown.isHiddenOrHasHiddenAncestor,
                        "\(tag) size mode \(index) labels Value \(name) in \(unit): "
                        + "\(label.stringValue) in \(shown.stringValue)")
        }
        let slider = try uiControl(sheet.view, id: "export.qualitySlider", as: NSSlider.self)
        let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
        try require(slider.minValue == 1 && slider.maxValue == 100 && slider.integerValue == 90,
                    "\(tag) the Quality slider runs 1…100 from 90: \(slider.minValue)…"
                    + "\(slider.maxValue) at \(slider.integerValue)")
        slider.integerValue = 50
        try uiSend(slider, "\(tag) the Quality slider at 50")
        try require(quality.stringValue == "50", "\(tag) the slider writes 50: \(quality.stringValue)")
        try sheetSaves(sheet, "\(tag) Quality 50 from the slider")
    }
    do {
        var initial = ExportSettings.defaults(for: document, scope: .format(.jpeg))
        initial.metadata = MetadataPolicy(exif: .drop, xmp: .default, iptc: .default,
                                          density: .default, stamp: nil)
        let sheet = try sheetOpen(controller, .format(.jpeg), initial: initial, tag)
        defer { sheetClose(sheet) }
        let metadata = try uiControl(sheet.view, id: "export.metadata", as: NSPopUpButton.self)
        try require(metadata.indexOfSelectedItem == 0 && metadata.itemTitles.first == "Custom",
                    "\(tag) a recorded policy shows Custom: item \(metadata.indexOfSelectedItem) "
                    + "of \(metadata.itemTitles)")
        try sheetChoose(sheet, "export.metadata", at: 0, tag)
        try require(metadata.itemTitles.first == "None",
                    "\(tag) choosing item 0 makes it None: \(metadata.itemTitles)")
        try sheetSaves(sheet, "\(tag) no policy")
    }
    // A policy and a preset named "None" are rows of their own: item 0 stays, and each row
    // chooses its own entry.
    var named = ExportSettings.defaults(for: document, scope: .format(.jpeg))
    named.jpegQuality = 61
    try MetadataPolicyLibrary.save(NamedMetadataPolicy(
        name: "None", policy: MetadataPolicy(exif: .drop, xmp: .default, iptc: .default,
                                             density: .default, stamp: nil)), replace: true)
    defer { try? MetadataPolicyLibrary.delete(name: "None") }
    try ExportPresetLibrary.save(ExportPreset(name: "None", settings: named,
                                              destination: directory.path, pattern: "{name}"))
    defer { try? ExportPresetLibrary.delete(name: "None") }
    do {
        let sheet = try sheetOpen(controller, .format(.jpeg), tag)
        defer { sheetClose(sheet) }
        let metadata = try uiControl(sheet.view, id: "export.metadata", as: NSPopUpButton.self)
        let presets = try uiControl(sheet.view, id: "export.presets", as: NSPopUpButton.self)
        let policyRows = try MetadataPolicyLibrary.entries()
        try require(metadata.numberOfItems == policyRows.count + 2
                    && metadata.itemTitles.filter { $0 == "None" }.count == 2,
                    "\(tag) a policy named None is a row beside item 0: \(metadata.itemTitles)")
        try require(presets.itemTitles.filter { $0 == "None" }.count == 2,
                    "\(tag) a preset named None is a row beside item 0: \(presets.itemTitles)")
        guard let row = presets.itemTitles.indices.dropFirst()
                .first(where: { presets.itemTitles[$0] == "None" }) else {
            throw ProbeFailure(description: "\(tag) no preset row named None")
        }
        try sheetChoose(sheet, "export.presets", at: row, tag)
        let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
        try require(quality.stringValue == "61",
                    "\(tag) the preset named None applies its quality 61: \(quality.stringValue)")
        try sheetSaves(sheet, "\(tag) the preset named None")
    }
    print("PASS: export sheet units — the policy and preset pop-ups start at None; Value reads "
        + "Width, Height and Long edge in px and Scale in %; the Quality slider runs 1…100 from "
        + "90 and 50 writes the field and encodes; a recorded policy shows Custom until item 0 "
        + "is chosen; a policy and a preset named None are rows of their own")
}

/// "export sheet unreadable value": Value "inf" at Long edge is refused in the sheet's words and
/// "1e30" is the core's capitalised refusal, with no crash.
func verifyExportSheetUnreadableValue() throws {
    let tag = "[export sheet unreadable value]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let sheet = try sheetOpen(try editor(document), .format(.jpeg), tag)
    defer { sheetClose(sheet) }
    try sheetChoose(sheet, "export.size", at: 3, tag)
    try sheetSaves(sheet, "\(tag) Long edge")
    try sheetType(sheet, "export.sizeValue", "inf", tag)
    try sheetStatusReads(sheet, "Enter a long edge of at least 1 px.", "\(tag) Long edge inf")
    try sheetType(sheet, "export.sizeValue", "1e30", tag)
    try sheetRefused(sheet, "\(tag) Long edge 1e30")
    print("PASS: export sheet unreadable value — Long edge inf is refused in the sheet's words "
        + "and 1e30 reads \"\(sheetStatus(sheet))\"")
}

/// "export sheet unreadable radius": Unsharp Mask's Radius "inf" and "nan" fall back to its
/// default and encode, with no crash.
func verifyExportSheetUnreadableRadius() throws {
    let tag = "[export sheet unreadable radius]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let sheet = try sheetOpen(try editor(document), .format(.jpeg), tag)
    defer { sheetClose(sheet) }
    try sheetSharpen(sheet, tag)
    for text in ["inf", "nan"] {
        try sheetType(sheet, "export.sharpenRadius", text, tag)
        try sheetSaves(sheet, "\(tag) Radius \(text)")
    }
    print("PASS: export sheet unreadable radius — Unsharp Mask's Radius inf and nan encode")
}
