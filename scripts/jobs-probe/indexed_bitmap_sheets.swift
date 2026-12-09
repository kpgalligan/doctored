import AppKit

// Image ▸ Mode ▸ Indexed Color… and Bitmap…, through their own sheets on owned documents.
// "indexed sheet palettes": the Palette pop-up lists the eight palettes that can be chosen, each
// item carrying its wire name as its represented object, and Adaptive's Apply records one
// `convert_mode`. "indexed sheet preview": the Preview box draws the sheet's conversion on the
// canvas without touching the document, flattening a layered one; Cancel, Apply and an Apply the
// conversion refuses clear it and release its lease, and a render already running when Apply stops
// the preview has left the registry when `stop()` returns; a setting changed while a 12 MP render
// runs or waits is drawn, although two such leases do not fit the limit. "indexed sheet remembers
// settings": the sheet reopens on the last applied settings, never on a cancelled sheet's. "bitmap
// sheet cell size": the Bitmap sheet's plain hint, its "Halftone Screen" item and its Cell size
// readout and caution as Output, Frequency and their units change, the sheet refitted as the
// caution shows or hides.

/// A reflected stored member of `object` (`field_commits.swift`'s `fcMember` shape).
private func ibMember(_ object: Any, _ label: String, _ what: String) throws -> Any {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == label })?.value
    else { throw ProbeFailure(description: "\(what): no member \(label)") }
    return value
}

/// `pumpUntil`, its timeout naming what was awaited.
private func ibWait(_ what: String, seconds: Double, _ predicate: () -> Bool) throws {
    do { try pumpUntil(predicate, seconds: seconds) } catch {
        throw ProbeFailure(description: "\(what): \(error)")
    }
}

/// The sheet of type `T` that `open` presents on `controller`.
private func ibSheet<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                          _ tag: String, open: () -> Void) throws -> T {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open()
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try ibWait("\(tag) the \(T.self) to show", seconds: 30) { opened()?.view.window?.isVisible == true }
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no \(T.self)") }
    return sheet
}

private func ibIndexedSheet(_ controller: EditorViewController, _ tag: String) throws
    -> IndexedModeSheetController {
    try ibSheet(controller, IndexedModeSheetController.self, tag) {
        controller.convertToIndexedMode(nil)
    }
}

/// Cancels every Indexed or Bitmap sheet still showing on `controller` (a failed case's cleanup);
/// a sheet already dismissed (its window ordered out) is left alone.
private func ibCancelSheets(_ controller: EditorViewController) {
    for sheet in controller.presentedViewControllers ?? [] where sheet.view.window?.isVisible == true {
        let id = sheet is IndexedModeSheetController ? "indexed-mode-cancel"
            : sheet is BitmapModeSheetController ? "bitmap-mode-cancel" : nil
        guard let id, let cancel = try? uiControl(sheet.view, id: id, as: NSButton.self) else { continue }
        try? uiSend(cancel, "cleanup Cancel")
    }
}

/// Selects the item titled `title` in the pop-up `id` and sends its action.
private func ibChoose(_ sheet: NSViewController, _ id: String, _ title: String, _ tag: String) throws {
    let popup = try uiControl(sheet.view, id: id, as: NSPopUpButton.self)
    guard let item = popup.item(withTitle: title) else {
        throw ProbeFailure(description: "\(tag) \(id) has no item \"\(title)\": \(popup.itemTitles)")
    }
    popup.select(item)
    try uiSend(popup, "\(tag) \(id) \(title)")
}

/// Types `text` into the field `id` and sends its action (Return).
private func ibType(_ sheet: NSViewController, _ id: String, _ text: String, _ tag: String) throws {
    let field = try uiControl(sheet.view, id: id, as: NSTextField.self)
    field.stringValue = text
    try uiSend(field, "\(tag) \(id) \(text)")
}

/// Sets the checkbox `id` to `on` and sends its action.
private func ibCheck(_ sheet: NSViewController, _ id: String, _ on: Bool, _ tag: String) throws {
    let box = try uiControl(sheet.view, id: id, as: NSButton.self)
    box.state = on ? .on : .off
    try uiSend(box, "\(tag) \(id) \(on)")
}

private func ibPress(_ sheet: NSViewController, _ id: String, _ tag: String) throws {
    try uiSend(try uiControl(sheet.view, id: id, as: NSButton.self), "\(tag) \(id)")
}

/// The open Indexed sheet's preview and its renderer, by reflection.
private func ibPreview(_ sheet: IndexedModeSheetController, _ tag: String) throws
    -> (preview: IndexedModePreview, renderer: PreviewRenderer) {
    guard let preview = try ibMember(sheet, "preview", "\(tag) the sheet") as? IndexedModePreview,
          let renderer = try ibMember(preview, "renderer", "\(tag) the preview") as? PreviewRenderer else {
        throw ProbeFailure(description: "\(tag) the sheet's preview or its renderer is missing")
    }
    return (preview, renderer)
}

/// The distinct opaque colours of `image`, drawn into an RGBA8 context in its own colour space.
private func ibDistinctColors(_ image: CGImage) throws -> Int {
    let (width, height) = (image.width, image.height)
    let own = image.colorSpace.flatMap { $0.model == .rgb ? $0 : nil }
    guard let space = own ?? CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width * 4, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
          let data = context.data else {
        throw ProbeFailure(description: "no RGBA8 context for the preview")
    }
    context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    let bytes = data.bindMemory(to: UInt8.self, capacity: width * height * 4)
    var colors = Set<UInt32>()
    for i in 0..<(width * height) where bytes[i * 4 + 3] == 255 {
        colors.insert(UInt32(bytes[i * 4]) << 16 | UInt32(bytes[i * 4 + 1]) << 8 | UInt32(bytes[i * 4 + 2]))
    }
    return colors.count
}

func verifyIndexedSheetPalettes() throws {
    let tag = "[indexed sheet palettes]"
    defer { IndexedModeSheetController.lastSettings = nil }
    let document = try fixture(width: 160, height: 120)
    let controller = try editor(document)
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        ibCancelSheets(controller)
        document.close()
    }
    let sheet = try ibIndexedSheet(controller, tag)
    let popup = try uiControl(sheet.view, id: "indexed-mode-palette", as: NSPopUpButton.self)
    let titles = ["Exact", "System (Mac OS)", "System (Windows)", "Web", "Uniform",
                  "Adaptive (median cut)", "Custom…", "Previous"]
    try require(popup.itemTitles == titles, "\(tag) the palettes: \(popup.itemTitles)")
    let names = popup.itemArray.map { $0.representedObject as? String ?? "nil" }
    try require(names == ["exact", "system_mac", "system_windows", "web", "uniform", "adaptive",
                          "custom", "previous"],
                "\(tag) each item's represented object: \(names)")
    let recorded = try uiRecorded {
        try ibChoose(sheet, "indexed-mode-palette", "Adaptive (median cut)", tag)
        try ibType(sheet, "indexed-mode-colors", "8", tag)
        try ibChoose(sheet, "indexed-mode-dither", "None", tag)
        try ibPress(sheet, "indexed-mode-apply", tag)
        try ibWait("\(tag) Apply's conversion", seconds: 60) {
            document.doc?.isIndexed == true && sheet.view.window?.isVisible != true
                && !BackgroundWork.occupied && DocumentJobs.active == nil
        }
    }
    try require(recorded.map(\.tool) == ["convert_mode"]
                && recorded.first?.arguments["palette"] as? String == "adaptive"
                && recorded.first?.arguments["colors"] as? Int == 8,
                "\(tag) one convert_mode, adaptive at 8: "
                + "\(recorded.map { "\($0.tool) \($0.arguments)" })")
    print("PASS: \(tag) eight palettes by represented object; Adaptive's Apply records convert_mode")
}

func verifyIndexedSheetPreview() throws {
    let tag = "[indexed sheet preview]"
    defer { IndexedModeSheetController.lastSettings = nil }
    let entry = SelectionWorkBudget.scratchBytes
    let document = try fixture(width: 160, height: 120)
    let controller = try editor(document)
    defer {
        ibCancelSheets(controller)
        document.close()
    }
    let canvas: ImageCanvasView = controller.canvas
    guard let base = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
    let entries = document.history.entries.count
    var sheet = try ibIndexedSheet(controller, tag)
    let box = try uiControl(sheet.view, id: "indexed-mode-preview", as: NSButton.self)
    try require(box.isEnabled, "\(tag) the Preview box is enabled")
    try ibCheck(sheet, "indexed-mode-preview", false, tag)
    try require(canvas.previewImage == nil, "\(tag) Preview off clears the canvas at once")
    try ibChoose(sheet, "indexed-mode-palette", "Adaptive (median cut)", tag)
    try ibType(sheet, "indexed-mode-colors", "8", tag)
    try ibChoose(sheet, "indexed-mode-dither", "None", tag)
    try ibCheck(sheet, "indexed-mode-preview", true, tag)
    try ibWait("\(tag) the first preview", seconds: 60) { canvas.previewImage != nil }
    guard let image = canvas.previewImage else { throw ProbeFailure(description: "\(tag) no preview") }
    try require(image.width == 160 && image.height == 120,
                "\(tag) the preview is the canvas: \(image.width) × \(image.height)")
    let colors = try ibDistinctColors(image)
    try require(colors <= 8, "\(tag) the preview holds at most 8 colours: \(colors)")
    try require(document.doc === base && document.history.entries.count == entries,
                "\(tag) the preview leaves the document untouched")
    try ibPress(sheet, "indexed-mode-cancel", tag)
    try require(canvas.previewImage == nil && sheet.view.window?.isVisible != true,
                "\(tag) Cancel clears the preview and closes the sheet")
    try ibWait("\(tag) Cancel's lease release", seconds: 30) { SelectionWorkBudget.scratchBytes <= entry }

    // An Apply the conversion refuses (Exact: the fixture holds more than 256 colours) publishes
    // nothing that would clear the canvas, so the sheet itself must.
    sheet = try ibIndexedSheet(controller, tag)
    try ibChoose(sheet, "indexed-mode-palette", "Adaptive (median cut)", tag)
    try ibCheck(sheet, "indexed-mode-preview", true, tag)
    try ibWait("\(tag) a preview before the refused Apply", seconds: 60) { canvas.previewImage != nil }
    try ibChoose(sheet, "indexed-mode-palette", "Exact", tag)
    let alerts = AutomationAlerts.recorded.count
    try ibPress(sheet, "indexed-mode-apply", tag)
    try ibWait("\(tag) the refused Apply", seconds: 60) {
        AutomationAlerts.recorded.count > alerts && !BackgroundWork.occupied && DocumentJobs.active == nil
    }
    try require(document.doc === base && canvas.previewImage == nil,
                "\(tag) a refused Apply (\(uiAlerts(1))) keeps the document and clears the preview: "
                + "document \(document.doc === base ? "kept" : "changed"), preview "
                + (canvas.previewImage == nil ? "cleared" : "left on the canvas"))
    try ibWait("\(tag) the refused Apply's lease release", seconds: 30) {
        SelectionWorkBudget.scratchBytes <= entry
    }

    sheet = try ibIndexedSheet(controller, tag)
    try ibChoose(sheet, "indexed-mode-palette", "Adaptive (median cut)", tag)
    try ibType(sheet, "indexed-mode-colors", "8", tag)
    try ibCheck(sheet, "indexed-mode-preview", true, tag)
    try ibWait("\(tag) the reopened sheet's preview", seconds: 60) { canvas.previewImage != nil }
    try ibPress(sheet, "indexed-mode-apply", tag)
    let applied = sheet
    try ibWait("\(tag) Apply's conversion", seconds: 60) {
        document.doc?.isIndexed == true && applied.view.window?.isVisible != true
            && !BackgroundWork.occupied && DocumentJobs.active == nil
    }
    try require(canvas.previewImage == nil, "\(tag) Apply leaves no preview")
    try ibWait("\(tag) Apply's lease release", seconds: 30) { SelectionWorkBudget.scratchBytes <= entry }

    // A layered document: the preview flattens, as Apply's Flatten answer would.
    let layered = try fixture(width: 160, height: 120)
    let layeredController = try editor(layered)
    defer {
        ibCancelSheets(layeredController)
        layered.close()
    }
    _ = try agentOK("add_text_layer", layered, ["text": "Probe", "x": 8, "y": 8])
    let layeredDoc = layered.doc
    let layeredSheet = try ibIndexedSheet(layeredController, tag)
    try ibChoose(layeredSheet, "indexed-mode-palette", "Adaptive (median cut)", tag)
    try ibType(layeredSheet, "indexed-mode-colors", "8", tag)
    try ibChoose(layeredSheet, "indexed-mode-dither", "None", tag)
    try ibCheck(layeredSheet, "indexed-mode-preview", true, tag)
    let layeredCanvas: ImageCanvasView = layeredController.canvas
    try ibWait("\(tag) a layered document's preview", seconds: 60) { layeredCanvas.previewImage != nil }
    if let shown = layeredCanvas.previewImage {
        let shownColors = try ibDistinctColors(shown)
        try require(shownColors <= 8 && layered.doc === layeredDoc && layered.doc?.layerCount == 2,
                    "\(tag) a layered document's preview: \(shownColors) colours, "
                    + "\(layered.doc?.layerCount ?? 0) layers")
    }
    try ibPress(layeredSheet, "indexed-mode-cancel", tag)
    try ibWait("\(tag) the layered sheet's lease release", seconds: 30) {
        SelectionWorkBudget.scratchBytes <= entry
    }

    // A render already running when Apply stops the preview: its lease is the whole conversion's
    // scratch, so it must have left the registry when `stop()` returns, before the final admits.
    let large = try fixture(width: 2400, height: 1800)
    let largeController = try editor(large)
    defer {
        ibCancelSheets(largeController)
        large.close()
    }
    IndexedModeSheetController.lastSettings?.preview = false
    let largeSheet = try ibIndexedSheet(largeController, tag)
    try ibChoose(largeSheet, "indexed-mode-palette", "Adaptive (median cut)", tag)
    try ibType(largeSheet, "indexed-mode-colors", "8", tag)
    try ibCheck(largeSheet, "indexed-mode-preview", true, tag)
    let (preview, renderer) = try ibPreview(largeSheet, tag)
    try ibWait("\(tag) a running render", seconds: 30) { renderer.isRendering }
    preview.stop()
    let afterStop = SelectionWorkBudget.scratchBytes
    try require(afterStop == entry, "\(tag) stop() returns once the running render's lease has left "
                + "the registry: \(afterStop) B registered, \(entry) B at entry")
    try ibPress(largeSheet, "indexed-mode-cancel", tag)
    try verifyIndexedPreviewSuperseded(tag, entry: entry)
    print("PASS: \(tag) the preview draws ≤ 8 colours, a layered document's too; Cancel, Apply and a "
          + "refused Apply clear it and its lease; stop() waits out a running render; at 12 MP a setting "
          + "changed while a render runs or waits still draws, and Cancel drops one held behind a render")
}

/// At 12 MP one conversion's lease fits the probe's 2 GiB limit and two do not, so a request that
/// replaces another is admitted only once the other's lease has left the registry: a setting
/// changed while a render runs, and one changed while a render still waits on the debounce, must
/// each end in a preview of the new setting. A sheet cancelled with a setting held behind a running
/// render starts nothing for it.
private func verifyIndexedPreviewSuperseded(_ tag: String, entry: UInt64) throws {
    let document = try fixture(width: 4000, height: 3000)
    let controller = try editor(document)
    defer {
        ibCancelSheets(controller)
        document.close()
    }
    let canvas: ImageCanvasView = controller.canvas
    IndexedModeSheetController.lastSettings = IndexedModeSettings(
        palette: "adaptive", colors: "8", dither: "none", preview: false)
    let sheet = try ibIndexedSheet(controller, tag)
    let renderer = try ibPreview(sheet, tag).renderer
    /// Waits for a preview of more than `over` colours and at most `most`: a superseded render's
    /// picture may land first. The fixture repeats every 170 pixels, so a 340-pixel crop holds
    /// every colour it has.
    func expectPreview(_ step: String, over: Int, most: Int) throws {
        var counted: CGImage?, colors: [Int] = []
        do {
            try pumpUntil({
                if let image = canvas.previewImage, image !== counted {
                    counted = image
                    let crop = image.cropping(to: CGRect(x: 0, y: 0, width: 340, height: 340))
                    colors.append(crop.flatMap { try? ibDistinctColors($0) } ?? 0)
                }
                return colors.last.map { $0 > over && $0 <= most } ?? false
            }, seconds: 60)
        } catch {
            throw ProbeFailure(description: "\(tag) \(step): no preview of \(over + 1) to \(most) colours "
                               + "landed; the previews held \(colors), and the canvas shows "
                               + (canvas.previewImage == nil ? "none" : "the last"))
        }
    }
    try ibCheck(sheet, "indexed-mode-preview", true, tag)
    let lease = SelectionWorkBudget.scratchBytes - entry, limit = RasterResources.shared.workingLimit
    try require(lease > 0 && lease < limit && lease * 2 > limit,
                "\(tag) one 12 MP lease fits the limit and two do not: \(lease) B of \(limit) B")
    try ibWait("\(tag) the 12 MP render", seconds: 30) { renderer.isRendering }
    // The render keeps its lease until it returns, however late it polls its control: this one
    // never sees the cancel, as a render in its display preparation does not.
    renderer.cancelCompute = nil
    try ibType(sheet, "indexed-mode-colors", "16", tag)
    try expectPreview("a preview of Colors 16, set while a render ran", over: 8, most: 16)

    try ibCheck(sheet, "indexed-mode-preview", false, tag)
    try ibCheck(sheet, "indexed-mode-preview", true, tag)
    try ibType(sheet, "indexed-mode-colors", "24", tag)
    try expectPreview("a preview of Colors 24, set while a render waited", over: 16, most: 24)

    try ibType(sheet, "indexed-mode-colors", "8", tag)
    try ibWait("\(tag) the render before Cancel", seconds: 30) { renderer.isRendering }
    try ibType(sheet, "indexed-mode-colors", "16", tag)
    try ibPress(sheet, "indexed-mode-cancel", tag)
    try ibWait("\(tag) the cancelled render's return", seconds: 60) { !renderer.isRendering }
    let after = SelectionWorkBudget.scratchBytes
    try require(after <= entry && canvas.previewImage == nil,
                "\(tag) Cancel drops the setting held behind a render: \(after) B registered, "
                + "\(entry) B at entry")
}

func verifyIndexedSheetRemembers() throws {
    let tag = "[indexed sheet remembers settings]"
    defer { IndexedModeSheetController.lastSettings = nil }
    let first = try fixture(width: 160, height: 120)
    let firstController = try editor(first)
    defer {
        ibCancelSheets(firstController)
        first.close()
    }
    let sheet = try ibIndexedSheet(firstController, tag)
    try ibChoose(sheet, "indexed-mode-palette", "Adaptive (median cut)", tag)
    try ibType(sheet, "indexed-mode-colors", "12", tag)
    try ibChoose(sheet, "indexed-mode-forced", "Black and White", tag)
    try ibCheck(sheet, "indexed-mode-transparency", false, tag)
    try ibChoose(sheet, "indexed-mode-matte", "White", tag)
    try ibChoose(sheet, "indexed-mode-dither", "Diffusion", tag)
    try ibType(sheet, "indexed-mode-amount", "40", tag)
    try ibCheck(sheet, "indexed-mode-preserve", true, tag)
    if (try? uiControl(sheet.view, id: "indexed-mode-preview", as: NSButton.self)) != nil {
        try ibCheck(sheet, "indexed-mode-preview", false, tag)
    }
    try ibPress(sheet, "indexed-mode-apply", tag)
    try ibWait("\(tag) Apply's conversion", seconds: 60) {
        first.doc?.isIndexed == true && sheet.view.window?.isVisible != true
            && !BackgroundWork.occupied && DocumentJobs.active == nil
    }

    let second = try fixture(width: 160, height: 120)
    let controller = try editor(second)
    defer {
        ibCancelSheets(controller)
        second.close()
    }
    /// What the open sheet shows that differs from doc A's settings.
    func mismatches(_ sheet: NSViewController, colors: String) -> [String] {
        let popups: [(String, String)] = [
            ("indexed-mode-palette", "Adaptive (median cut)"), ("indexed-mode-forced", "Black and White"),
            ("indexed-mode-matte", "White"), ("indexed-mode-dither", "Diffusion"),
        ]
        var out: [String] = []
        for (id, title) in popups {
            let shown = (try? uiControl(sheet.view, id: id, as: NSPopUpButton.self))?.titleOfSelectedItem
            if shown != title { out.append("\(id) \(shown ?? "nil")") }
        }
        for (id, text) in [("indexed-mode-colors", colors), ("indexed-mode-amount", "40")] {
            let shown = (try? uiControl(sheet.view, id: id, as: NSTextField.self))?.stringValue
            if shown != text { out.append("\(id) \(shown ?? "nil")") }
        }
        let boxes: [(String, NSControl.StateValue)] = [
            ("indexed-mode-transparency", .off), ("indexed-mode-preserve", .on), ("indexed-mode-preview", .off),
        ]
        for (id, state) in boxes {
            let shown = (try? uiControl(sheet.view, id: id, as: NSButton.self))?.state
            if shown != state { out.append("\(id) \(shown.map { "\($0.rawValue)" } ?? "nil")") }
        }
        return out
    }
    var reopened = try ibIndexedSheet(controller, tag)
    let atReopen = mismatches(reopened, colors: "12")
    try require(atReopen.isEmpty, "\(tag) the sheet reopens on the last Apply's settings: \(atReopen)")
    try ibType(reopened, "indexed-mode-colors", "16", tag)
    try ibPress(reopened, "indexed-mode-cancel", tag)
    reopened = try ibIndexedSheet(controller, tag)
    let afterCancel = mismatches(reopened, colors: "12")
    try require(afterCancel.isEmpty, "\(tag) a cancelled sheet's settings are not kept: \(afterCancel)")
    try ibPress(reopened, "indexed-mode-cancel", tag)
    print("PASS: \(tag) the sheet reopens on the last Apply's settings, not a cancelled sheet's")
}

func verifyBitmapSheetCellSize() throws {
    let tag = "[bitmap sheet cell size]"
    let document = try fixture(width: 160, height: 120)
    let controller = try editor(document)
    defer {
        ibCancelSheets(controller)
        document.close()
    }
    _ = try agentOK("convert_mode", document, ["mode": "gray"])
    try require(document.doc?.isGray == true, "\(tag) the fixture is Grayscale")
    let sheet = try ibSheet(controller, BitmapModeSheetController.self, tag) {
        controller.convertToBitmapMode(nil)
    }
    let input = try uiControl(sheet.view, id: "bitmap-mode-input", as: NSTextField.self)
    try require(input.stringValue == "72 Pixels/Inch", "\(tag) the Input: \(input.stringValue)")
    let methods = try uiControl(sheet.view, id: "bitmap-mode-method", as: NSPopUpButton.self).itemTitles
    try require(methods.contains("Halftone Screen") && !methods.contains { $0.hasSuffix("…") },
                "\(tag) the methods: \(methods)")
    let labels = uiViews(sheet.view, as: NSTextField.self).map(\.stringValue)
    try require(!labels.contains { $0.contains("1-bit plane") }
                && labels.contains("Converts the 8-bit Grayscale image to one layer of pure black and "
                                   + "white pixels."),
                "\(tag) the plain hint: \(labels.filter { $0.hasPrefix("Converts") })")
    let cell = try uiControl(sheet.view, id: "bitmap-mode-cell", as: NSTextField.self)
    let caution = try uiControl(sheet.view, id: "bitmap-mode-cell-caution", as: NSTextField.self)
    let frequency = try uiControl(sheet.view, id: "bitmap-mode-frequency", as: NSTextField.self)
    let output = try uiControl(sheet.view, id: "bitmap-mode-output", as: NSTextField.self)
    func expect(_ text: String, cautioned: Bool, _ step: String) throws {
        try require(cell.stringValue == text && caution.isHidden == !cautioned,
                    "\(tag) \(step): Cell size \(cell.stringValue), caution "
                    + (caution.isHidden ? "hidden" : "shown"))
    }
    func typeLive(_ field: NSTextField, _ text: String) {
        field.stringValue = text
        NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: field)
    }
    /// The sheet's window height, its content laid out.
    func sheetHeight() throws -> CGFloat {
        guard let window = sheet.view.window else {
            throw ProbeFailure(description: "\(tag) the sheet has no window")
        }
        window.layoutIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        return window.frame.height
    }
    try expect("1.4 px", cautioned: false, "Diffusion at 72 ppi and 53 lpi")
    let plainHeight = try sheetHeight()
    try ibChoose(sheet, "bitmap-mode-method", "Halftone Screen", tag)
    try expect("1.4 px", cautioned: true, "Halftone Screen at 1.4 px")
    try require(!caution.stringValue.isEmpty, "\(tag) the caution has text")
    let cautionedHeight = try sheetHeight()
    try require(cautionedHeight > plainHeight + caution.frame.height,
                "\(tag) the sheet grows by the caution: \(plainHeight) pt, then \(cautionedHeight) pt")
    if let content = sheet.view.window?.contentView {
        let frame = caution.convert(caution.bounds, to: content)
        try require(content.bounds.contains(frame),
                    "\(tag) the caution lies inside the sheet: \(frame) in \(content.bounds)")
    }
    typeLive(frequency, "6")
    try expect("12 px", cautioned: false, "Frequency 6")
    let hiddenHeight = try sheetHeight()
    try require(abs(hiddenHeight - plainHeight) < 1,
                "\(tag) the sheet shrinks back as the caution hides: \(plainHeight) pt without it, "
                + "\(cautionedHeight) pt with it, \(hiddenHeight) pt once hidden")
    try ibChoose(sheet, "bitmap-mode-line-unit", "Lines/Centimeter", tag)
    try expect("4.7 px", cautioned: false, "6 lines/cm")
    typeLive(frequency, "21")
    try expect("1.3 px", cautioned: true, "21 lines/cm")
    try ibChoose(sheet, "bitmap-mode-unit", "Pixels/Centimeter", tag)
    try expect("1.3 px", cautioned: true, "Output in pixels/cm, the document's value")
    typeLive(output, "100")
    try expect("4.8 px", cautioned: false, "Output 100 pixels/cm")
    typeLive(frequency, "abc")
    try expect("—", cautioned: false, "Frequency abc")
    try ibPress(sheet, "bitmap-mode-cancel", tag)
    try ibWait("\(tag) Cancel to close the sheet", seconds: 10) { sheet.view.window?.isVisible != true }
    try require(document.doc?.isGray == true && document.doc?.isBitmap != true,
                "\(tag) Cancel leaves the document Grayscale")
    print("PASS: \(tag) plain hint, Halftone Screen, Cell size and its caution follow the inputs")
}
