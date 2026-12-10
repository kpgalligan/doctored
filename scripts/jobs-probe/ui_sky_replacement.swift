import AppKit

// Edit ▸ Sky Replacement… through its own sheet at 8 and 16 bits. "sky replacement sheet" runs
// the sky model and the sky library from the shared fixture store ($DR_JOBS_PROBE_FIXTURES/models,
// filled once by `scripts/fill_model_fixtures.py --release-dir
// ~/devel/doctored-fixtures/models-release`; read only); without both ready there it prints its
// SKIP line. The photo is the phase-6 fixture `sky.jpg`. "sky replacement sheet synthetic" needs
// no model: it builds the sheet over a generated document, a coverage of its own and one user sky
// in the runner's isolated DR_SKIES_DIR.

/// The fixture store as the app's for `body` when the sky model and the sky library are both
/// ready there; false (after the SKIP line) when either is not.
private func withSkyFixtures(_ body: () throws -> Void) throws -> Bool {
    let folder = URL(fileURLWithPath: ProcessInfo.processInfo.environment["DR_JOBS_PROBE_FIXTURES"]
        ?? (NSHomeDirectory() + "/devel/doctored-fixtures")).appendingPathComponent("models")
    let store = ModelStore(directory: folder, catalog: ModelCatalog.entries)
    for capability in ["sky", SkyLibrary.capability] {
        guard ModelCatalog.entries(capability: capability).contains(where: { store.state($0.id) == .ready }) else {
            print("SKIP: sky replacement sheet — no ready \(capability) entry in the fixture store at \(folder.path)")
            return false
        }
    }
    let previous = ModelStore.shared
    ModelStore.shared = store
    defer { ModelStore.shared = previous }
    try body()
    return true
}

/// sky.jpg as an off-screen document, converted to 16 bits for `depth` 16.
private func skyPhoto(depth: Int) throws -> ImageDocument {
    let url = try uiFixture("phase6/photos/sky.jpg")
    guard let document = ImageDocument.makeUntitled(with: try RasterImage.open(url: url)) else {
        throw ProbeFailure(description: "sky.jpg did not open as a document")
    }
    document.undoManager?.groupsByEvent = false
    document.updateChangeCount(.changeCleared)
    NSDocumentController.shared.addDocument(document)
    document.makeWindowControllers()
    if let window = document.windowControllers.first?.window {
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.orderFront(nil)
    }
    if depth == 16 {
        _ = try agentOK("convert_precision", document, ["mode": "rgba16", "structure": "preserve"])
    }
    document.undoManager?.removeAllActions()
    return document
}

/// At 8 bits OK keeps the Output To default, New Layers (the group: five new entries with
/// Decontaminate Edge on, the group active at the top); at 16 bits the popup picks Duplicate
/// Layer (one new layer, active).
private func verifySkyReplacementSheet(depth: Int) throws {
    let tag = "[sky replacement sheet \(depth)-bit]"
    let output: SkyReplacementOutput = depth == 8 ? .newLayers : .duplicateLayer
    let document = try skyPhoto(depth: depth)
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        document.close()
    }
    let controller = try editor(document)
    guard let base = document.doc, base.isHighDepth == (depth == 16) else {
        throw ProbeFailure(description: "\(tag) the fixture's depth")
    }
    let presets = SkyLibrary.presets()
    guard presets.count >= 2, let entry = ModelGate.ready("sky")?.entry else {
        throw ProbeFailure(description: "\(tag) the library lists \(presets.count) skies")
    }
    try require(uiValidates(controller, "showSkyReplacement:"), "\(tag) Sky Replacement… validates")
    let entries = document.history.entries.count
    let layers = base.layerCount
    let alerts = AutomationAlerts.recorded.count
    let recorded = try uiRecorded {
        let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
        controller.showSkyReplacement(nil)
        let opened = {
            (controller.presentedViewControllers ?? []).compactMap { $0 as? SkyReplacementSheetController }
                .last { !known.contains(ObjectIdentifier($0)) }
        }
        try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 240)
        guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Sky Replacement sheet") }
        try require(sheet.choice == .library(presets[0]), "\(tag) the first library sky is picked")
        let reducedDocument = sheet.previewDocument
        try require(reducedDocument.width <= SkyReplacementSheetController.proxyLongSide
                    && reducedDocument.height <= SkyReplacementSheetController.proxyLongSide,
                    "\(tag) the preview's document is at most 1024 px: "
                    + "\(reducedDocument.width)×\(reducedDocument.height)")
        let full = try SkyLibrary.image(.library(presets[0]))
        let f = min(1, 4 * max(Double(reducedDocument.width) / Double(full.width),
                               Double(reducedDocument.height) / Double(full.height)))
        guard let reduced = sheet.previewSky else { throw ProbeFailure(description: "\(tag) no preview sky") }
        try require(Double(reduced.width) <= (Double(full.width) * f).rounded() + 1
                    && Double(reduced.height) <= (Double(full.height) * f).rounded() + 1,
                    "\(tag) the preview sky is at most f = \(f) of \(full.width)×\(full.height): "
                    + "\(reduced.width)×\(reduced.height)")
        try require(sheet.preview.image != nil, "\(tag) the preview renders")
        try require(controller.canvas.previewImage != nil
                    && controller.canvas.previewImage === sheet.preview.image,
                    "\(tag) the canvas previews the thumbnail's picture")
        let before = sheet.preview.image
        let lighting = try uiControl(sheet.view, id: "sky-replacement-lighting", as: NSSlider.self)
        lighting.doubleValue = 80
        try uiSend(lighting, "\(tag) Lighting Adjustment")
        try require(sheet.settings.lighting == 80, "\(tag) the slider sets Lighting Adjustment")
        try require(sheet.preview.image != nil && sheet.preview.image !== before, "\(tag) the slider re-renders")
        let popup = try uiControl(sheet.view, id: "sky-replacement-sky", as: NSPopUpButton.self)
        try require(presets.allSatisfy { preset in
                        popup.itemArray.contains { $0.title == preset.name && $0.indentationLevel == 1 }
                    }, "\(tag) every library sky is titled by its name, indented one level")
        guard let index = popup.itemArray.firstIndex(where: { $0.title == presets[1].name }) else {
            throw ProbeFailure(description: "\(tag) the popup lists \(presets[1].name)")
        }
        popup.selectItem(at: index)
        try uiSend(popup, "\(tag) the sky popup")
        try require(sheet.choice == .library(presets[1]), "\(tag) picking a sky selects it")
        let decontaminate = try uiControl(sheet.view, id: "sky-replacement-decontaminate", as: NSButton.self)
        try require(decontaminate.title == "Decontaminate edge" && decontaminate.state == .on
                    && sheet.settings.decontaminate,
                    "\(tag) Decontaminate edge is on by default")
        let outputs = try uiControl(sheet.view, id: "sky-replacement-output", as: NSPopUpButton.self)
        try require(outputs.itemTitles == ["New Layers", "Duplicate Layer"] && outputs.indexOfSelectedItem == 0
                    && sheet.settings.output == .newLayers,
                    "\(tag) Output To lists New Layers (selected) then Duplicate Layer: \(outputs.itemTitles)")
        if output == .duplicateLayer {
            outputs.selectItem(at: 1)
            try uiSend(outputs, "\(tag) the Output To popup")
            try require(sheet.settings.output == .duplicateLayer, "\(tag) Output To picks Duplicate Layer")
        }
        try require(document.doc === base && document.undoManager?.canUndo != true,
                    "\(tag) the preview leaves the document untouched")
        guard let ok = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
            throw ProbeFailure(description: "\(tag) no OK button")
        }
        try uiSend(ok, "\(tag) OK")
        try pumpUntil({ document.doc !== base && sheet.view.window?.isVisible != true
                        && !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 240)
        try require(controller.canvas.previewImage == nil, "\(tag) OK clears the canvas preview")
    }
    try require(document.history.entries.count == entries + 1
                && document.undoManager?.undoActionName == "Sky Replacement",
                "\(tag) one \"Sky Replacement\" step: \(document.history.entries.map(\.name))")
    let added = output == .newLayers ? 5 : 1
    try require(document.doc?.layerCount == layers + added && document.activeLayerIndex == added,
                "\(tag) \(output.title): \(added) new entries above the photo, the output active: "
                + "\(document.doc?.layerCount ?? 0) layers, active \(document.activeLayerIndex)")
    if output == .newLayers, let doc = document.doc {
        try require(doc.layerInfo(5)?.isGroup == true && doc.layerInfo(5)?.name == "Sky Replacement Group"
                    && (1...4).map({ doc.layerInfo($0)?.name ?? "" })
                        == ["Foreground Edge", "Foreground Color", "Foreground Lighting", "Sky"]
                    && !doc.layerIsAdjustment(1) && doc.layerIsAdjustment(2) && doc.layerIsAdjustment(3)
                    && !doc.layerIsAdjustment(4),
                    "\(tag) the Sky Replacement Group holds the Foreground Edge, its two adjustments and "
                    + "the Sky")
    }
    let number = { (key: String) in (recorded.first?.arguments[key] as? NSNumber)?.doubleValue }
    try require(recorded.count == 1 && recorded[0].tool == "sky_replacement"
                && recorded[0].arguments["sky"] as? String == presets[1].id && number("lighting") == 80
                && recorded[0].arguments["output"] as? String == output.rawValue
                && (recorded[0].arguments["decontaminate"] as? NSNumber)?.boolValue == true
                && recorded[0].note?.contains("\(entry.id) @ \(entry.version)") == true,
                "\(tag) one recorded sky_replacement step with the sky, the settings and a note naming the "
                + "model: \(recorded.map { "\($0.tool) \($0.arguments) \($0.note ?? "")" })")
    try require(AutomationAlerts.recorded.count == alerts, "\(tag) no alert: \(uiAlerts())")
    document.undoManager?.undo()
    try require(document.doc === base, "\(tag) one undo restores the document")
}

/// "sky replacement sheet": Edit ▸ Sky Replacement… on sky.jpg at 8 and 16 bits with the fixture
/// store's sky model and library: the sheet runs the model once and previews a ≤1024 px copy of
/// the document on the canvas from the reduced sky, its library skies titled by name and
/// indented; Lighting Adjustment and a sky pick re-render with the document untouched; Output To
/// lists New Layers (the default) and Duplicate Layer; Decontaminate Edge is on; OK is one "Sky
/// Replacement" step adding the active group with its Foreground Edge (8 bits, New Layers) or one
/// active layer (16 bits, Duplicate Layer) with the canvas preview cleared, one recorded step
/// (decontaminate true) whose note names the model, and one undo.
func verifySkyReplacementSheet() throws {
    let ran = try withSkyFixtures {
        try verifySkyReplacementSheet(depth: 8)
        try verifySkyReplacementSheet(depth: 16)
    }
    guard ran else { return }
    print("PASS: sky replacement sheet — at 8 and 16 bits Edit ▸ Sky Replacement… runs the fixture store's "
        + "sky model once and previews a ≤1024 px copy of the document on the canvas with the sky reduced by "
        + "f = min(1, 4·max(pw/sw, ph/sh)), every library sky titled by name at indentation 1; Lighting "
        + "Adjustment 80 and a second library sky re-render with the document untouched; "
        + "Output To lists New Layers (default) then Duplicate Layer; Decontaminate edge is on by default; "
        + "OK is one \"Sky Replacement\" step adding the active Sky Replacement Group (five entries, the "
        + "Foreground Edge first) at 8 bits and one active layer (Duplicate Layer picked) at 16 bits, the "
        + "canvas preview cleared, one "
        + "recorded sky_replacement step naming the sky, the output and decontaminate true and a note "
        + "with the model's id and version, and one undo restores it")
}

/// The synthetic case's canvas, sky and coverage: a 600×300 user sky over a 320×240 document
/// whose top 120 rows are sky.
private let syntheticCanvas = (width: 320, height: 240)
private let syntheticSky = (width: 600, height: 300)

/// The probe's own copy of the placement rule's travel for the synthetic sizes: s = max(W/sw,
/// H/sh)·scale/100 and r = min(1, |sw·s − W|/(2W)), so 0.25 at Scale 100 and 1 at 200.
private func syntheticTravel(scale: Double) -> Double {
    let (w, h) = (Double(syntheticCanvas.width), Double(syntheticCanvas.height))
    let (sw, sh) = (Double(syntheticSky.width), Double(syntheticSky.height))
    let s = max(w / sw, h / sh) * scale / 100
    return min(1, abs(sw * s - w) / (2 * w))
}

/// One depth of "sky replacement sheet synthetic"; returns the sheet's fitting height. Every
/// check is collected, so one run names each that fails. The 8-bit pass ends with Cancel; the
/// 16-bit pass removes the user sky first, which leaves no sky row.
private func verifySkyReplacementSynthetic(depth: Int, sky: UserSky, entry: ModelCatalogEntry) throws
    -> CGFloat {
    let tag = "[sky replacement sheet synthetic \(depth)-bit]"
    let (width, height) = syntheticCanvas
    let document = depth == 8 ? try fixture(width: width, height: height)
        : try precisionFixture(width: width, height: height)
    defer { document.close() }
    let controller = try editor(document)
    let canvas = controller.canvas
    guard let base = document.doc, base.isHighDepth == (depth == 16) else {
        throw ProbeFailure(description: "\(tag) the fixture's depth")
    }
    let coverage = (0..<(width * height)).map { $0 / width < 120 ? UInt16(65535) : UInt16(0) }
    let alerts = AutomationAlerts.recorded.count
    let sheet = try SkyReplacementSheetController(document: document, canvas: canvas, layer: 0,
                                                  coverage: coverage, entry: entry)
    controller.presentAsSheet(sheet)
    try pumpUntil({ sheet.view.window?.isVisible == true }, seconds: 30)
    var failed: [String] = []
    func expect(_ ok: Bool, _ what: String) { if !ok { failed.append(what) } }

    // The content fits a 720 pt window (at most 668 pt).
    sheet.view.layoutSubtreeIfNeeded()
    let fitting = sheet.view.fittingSize.height
    expect(fitting <= 668, "the sheet's content is at most 668 pt tall: \(fitting)")

    // Each readout leading in a fixed column, one column gap from its slider.
    if let grid = uiViews(sheet.view, as: NSGridView.self).first {
        expect(!grid.hasAmbiguousLayout, "the slider grid's layout is unambiguous")
        var lefts: [CGFloat] = []
        for (row, slider) in SkyReplacementSettings.sliders.enumerated() {
            guard row < grid.numberOfRows,
                  let control = grid.cell(atColumnIndex: 1, rowIndex: row).contentView as? NSSlider,
                  let readout = grid.cell(atColumnIndex: 2, rowIndex: row).contentView as? NSTextField else {
                expect(false, "row \(row) holds a slider and its readout")
                continue
            }
            let sliderRect = control.alignmentRect(forFrame: control.frame)
            let readoutRect = readout.alignmentRect(forFrame: readout.frame)
            lefts.append(readoutRect.minX)
            expect(readout.alignment == .left, "\(slider.key)'s readout is left-aligned")
            expect(readout.accessibilityIdentifier() == "sky-replacement-\(slider.key)-value",
                   "\(slider.key)'s readout is sky-replacement-\(slider.key)-value")
            let gap = readoutRect.minX - sliderRect.maxX
            expect(abs(gap - grid.columnSpacing) <= 0.5,
                   "\(slider.key)'s readout is one column gap from its slider: \(gap)")
        }
        expect(Set(lefts).count == 1, "the readouts share one left edge: \(lefts)")
    } else {
        expect(false, "the sheet has a slider grid")
    }

    // The user sky titled by its name, indented under its header.
    let popup = try uiControl(sheet.view, id: "sky-replacement-sky", as: NSPopUpButton.self)
    let header = popup.itemArray.first { $0.title == "Your Skies" }
    expect(header?.indentationLevel == 0, "the Your Skies header is at level 0")
    let item = popup.itemArray.first { $0.title.trimmingCharacters(in: .whitespaces) == sky.name }
    expect(item?.title == sky.name && item?.indentationLevel == 1,
           "the user sky is titled \"\(sky.name)\" at level 1: \"\(item?.title ?? "none")\" at "
           + "\(item?.indentationLevel ?? -1)")
    expect(sheet.choice == .user(sky), "the user sky is picked")

    // The canvas previews the thumbnail's picture, and follows the controls.
    expect(canvas.previewImage != nil && canvas.previewImage === sheet.preview.image,
           "the canvas previews the thumbnail's picture")
    expect(canvas.previewImage?.width == width && canvas.previewImage?.height == height,
           "the canvas preview is \(width)×\(height): "
           + "\(canvas.previewImage?.width ?? 0)×\(canvas.previewImage?.height ?? 0)")
    let lighting = try uiControl(sheet.view, id: "sky-replacement-lighting", as: NSSlider.self)
    var before = canvas.previewImage
    lighting.doubleValue = 80
    try uiSend(lighting, "\(tag) Lighting Adjustment")
    expect(canvas.previewImage != nil && canvas.previewImage !== before
           && canvas.previewImage === sheet.preview.image, "a slider change replaces the canvas preview")
    let outputs = try uiControl(sheet.view, id: "sky-replacement-output", as: NSPopUpButton.self)
    before = canvas.previewImage
    outputs.selectItem(at: 1)
    try uiSend(outputs, "\(tag) the Output To popup")
    expect(sheet.settings.output == .duplicateLayer && canvas.previewImage != nil
           && canvas.previewImage !== before, "Output To re-renders the canvas preview")

    // The drag stops where the core places the sky.
    let r100 = syntheticTravel(scale: 100), r200 = syntheticTravel(scale: 200)
    if let drag = sheet.preview.onDrag {
        drag(0, 0.3)
        expect(sheet.settings.offset.y == 0, "a downward drag stops at the canvas top: \(sheet.settings.offset)")
        drag(0, -0.2)
        expect(abs(sheet.settings.offset.y + 0.2) < 1e-9, "an upward drag moves the sky up: \(sheet.settings.offset)")
        drag(0.9, 0)
        expect(abs(sheet.settings.offset.x - r100) < 1e-9,
               "a sideways drag stops at r = \(r100) at Scale 100: \(sheet.settings.offset)")
        let scale = try uiControl(sheet.view, id: "sky-replacement-scale", as: NSSlider.self)
        scale.doubleValue = 200
        try uiSend(scale, "\(tag) Scale 200")
        drag(0.9, 0)
        expect(abs(sheet.settings.offset.x - r200) < 1e-9,
               "at Scale 200 the sky travels to r = \(r200): \(sheet.settings.offset)")
        scale.doubleValue = 100
        try uiSend(scale, "\(tag) Scale 100")
        expect(abs(sheet.settings.offset.x - r100) < 1e-9,
               "Scale 100 clamps the offset back to r = \(r100): \(sheet.settings.offset)")
    } else {
        expect(false, "the thumbnail takes drags")
    }
    expect(document.doc === base && document.undoManager?.canUndo != true,
           "the preview leaves the document untouched")

    guard let ok = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }),
          let cancel = buttons(sheet.view).first(where: { !$0.isHidden && $0.title == "Cancel" }) else {
        throw ProbeFailure(description: "\(tag) the sheet's OK and Cancel")
    }
    if depth == 16 {
        // Removing the only sky leaves no sky row: both previews clear and OK disables.
        guard let remove = popup.itemArray.firstIndex(where: { $0.title == "Remove User Sky" }) else {
            throw ProbeFailure(description: "\(tag) the popup offers Remove User Sky")
        }
        popup.selectItem(at: remove)
        try uiSend(popup, "\(tag) Remove User Sky")
        expect(canvas.previewImage == nil && sheet.preview.image == nil && sheet.choice == nil
               && !ok.isEnabled, "removing the last sky clears both previews and disables OK")
    }
    try uiSend(cancel, "\(tag) Cancel")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
    expect(canvas.previewImage == nil, "Cancel clears the canvas preview")
    expect(document.doc === base, "Cancel leaves the document untouched")
    expect(AutomationAlerts.recorded.count == alerts, "no alert: \(uiAlerts())")
    try require(failed.isEmpty, "\(tag) " + failed.joined(separator: "; "))
    return fitting
}

/// "sky replacement sheet synthetic": the Sky Replacement sheet without the sky model, over a
/// 320×240 document at 8 and 16 bits with a coverage of its own and one 600×300 user sky added
/// through `SkyLibrary.addUserSky`: the content fits a 720 pt window (at most 668 pt); the slider
/// readouts are left-aligned, one column gap from their sliders, on one edge; the user sky is titled
/// by its name at indentation 1 under its level-0 header; the canvas previews the thumbnail's
/// picture at the canvas size, a slider and Output To replace it; the drag stops at the canvas top
/// and at the travel the placement rule allows at Scale 100 and 200; Cancel (8 bits), and removing
/// the last sky then Cancel (16 bits), clear the canvas preview with no alert.
func verifySkyReplacementSheetSynthetic() throws {
    let (w, h) = syntheticSky
    var rgba: [UInt8] = []
    rgba.reserveCapacity(w * h * 4)
    for y in 0..<h {
        for x in 0..<w {
            rgba += [UInt8(40 + 150 * x / w), UInt8(80 + 120 * y / h), 220, 255]
        }
    }
    let url = directory.appendingPathComponent("Probe Gradient Sky.png")
    try uiWritePNG(rgba, width: w, height: h, to: url)
    let sky = try SkyLibrary.addUserSky(from: url)
    defer { try? SkyLibrary.deleteUserSky(named: sky.name) }
    guard let entry = ModelCatalog.entry(capability: "sky") else {
        throw ProbeFailure(description: "[sky replacement sheet synthetic] the catalogue has no sky model")
    }
    let fit8 = try verifySkyReplacementSynthetic(depth: 8, sky: sky, entry: entry)
    let fit16 = try verifySkyReplacementSynthetic(depth: 16, sky: sky, entry: entry)
    print("PASS: sky replacement sheet synthetic — at 8 and 16 bits the sheet's content is \(fit8) and "
        + "\(fit16) pt tall (at most 668); each slider's readout is left-aligned one column gap from it on "
        + "one edge; the user sky is titled by its name at indentation 1 under the level-0 Your Skies "
        + "header; the canvas previews the thumbnail's \(syntheticCanvas.width)×\(syntheticCanvas.height) "
        + "picture and a slider and Output To replace it; drags stop at the canvas top and at "
        + "r = \(syntheticTravel(scale: 100)) (Scale 100) and \(syntheticTravel(scale: 200)) (Scale 200); "
        + "Cancel, and removing the last sky, clear the canvas preview with no alert")
}
