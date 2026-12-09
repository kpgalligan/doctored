import AppKit

// File ▸ Contact Sheet…'s cells, Cancel, Order, sources and Preset list. "contact sheet cells":
// layer cells are encoded at their cell size (`ContactSheetLayout.encodeSize`) and the whole
// build checks out ONE delayed panel. "contact sheet cancel cells": Cancel while a cell is being
// built ends the action with `JobCancelled`, nothing opened or recorded and the worker free.
// "contact sheet order": `contact_sheet`'s `order` (stack: bottom first, which is name order for
// a loaded folder; panel by default) is recorded and replayed. "contact sheet sources": the
// dialog's Open documents and Files… build the sheet `contact_sheet_from_sources` builds, a
// folder expands in name order with its other image files left out, and neither records a step.
// "contact sheet presets": an empty library shows one disabled placeholder and disables the
// preset output. Every verdict is a count, a state or a pixel, never a time; the Files… open
// panel itself is never shown (`useFiles` is its completion).

/// Straight RGBA8 of a one-layer document's layer 0.
private func csPixels(_ document: ImageDocument, _ what: String) throws
    -> (width: Int, height: Int, bytes: [UInt8])
{
    guard let image = document.doc?.layerCanvasImage(0),
          let bytes = image.withPlateBytes({
              Array(UnsafeBufferPointer(start: $0, count: image.width * image.height * 4))
          }) else {
        throw ProbeFailure(description: "\(what): the sheet has no pixels")
    }
    return (image.width, image.height, bytes)
}

/// "red", "green" or "blue" for a clearly primary pixel, else its values.
private func csColour(_ bytes: [UInt8], _ width: Int, _ x: Int, _ y: Int) -> String {
    let p = (y * width + x) * 4
    let (r, g, b) = (Int(bytes[p]), Int(bytes[p + 1]), Int(bytes[p + 2]))
    if r > 200 && g < 60 && b < 60 { return "red" }
    if g > 200 && r < 60 && b < 60 { return "green" }
    if b > 200 && r < 60 && g < 60 { return "blue" }
    return "(\(r),\(g),\(b))"
}

/// The colour at the centre of each of the first `count` cells of row 0, for
/// sources that fill their cells (the core's geometry, restated).
private func csCentres(_ document: ImageDocument, count: Int, layout: ContactSheetLayout,
                       _ what: String) throws -> [String] {
    let pixels = try csPixels(document, what)
    return (0..<count).map { k in
        let x = layout.gutter + k * (layout.cellWidth + layout.gutter) + layout.cellWidth / 2
        let y = layout.gutter + layout.cellHeight / 2
        return csColour(pixels.bytes, pixels.width, x, y)
    }
}

/// Solid sRGB PNGs `a2`, `a10` and `b` (red, green, blue), `side` pixels square, in `folder`.
private func csFrames(_ folder: URL, side: Int) throws -> [URL] {
    let colours: [(String, [UInt8])] = [("a2", [255, 0, 0, 255]), ("a10", [0, 255, 0, 255]),
                                        ("b", [0, 0, 255, 255])]
    return try colours.map { name, rgba in
        let url = folder.appendingPathComponent(name + ".png")
        try uiWritePNG(Array([[UInt8]](repeating: rgba, count: side * side).joined()),
                       width: side, height: side, to: url)
        return url
    }
}

/// Opens File ▸ Contact Sheet… on `controller` and waits for it to show.
private func csOpenDialog(_ controller: EditorViewController, _ what: String) throws
    -> ContactSheetSheetController
{
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    controller.showContactSheet(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? ContactSheetSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else {
        throw ProbeFailure(description: "\(what): File ▸ Contact Sheet… opened no dialog")
    }
    return sheet
}

/// Presses the dialog's Cancel if it is still showing and waits for it to close; never throws.
private func csDismiss(_ sheet: NSViewController) {
    guard sheet.view.window?.isVisible == true else { return }
    if let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) {
        try? uiSend(cancel, "dismiss Cancel")
    }
    try? pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// The dialog's summary line, by reflection.
private func csSummary(_ sheet: ContactSheetSheetController, _ what: String) throws -> NSTextField {
    guard let summary = Mirror(reflecting: sheet).children
        .first(where: { $0.label == "summary" })?.value as? NSTextField else {
        throw ProbeFailure(description: "\(what): the dialog has no summary field")
    }
    return summary
}

/// Presses Build Sheet and answers the one document it opened, once the dialog has closed.
private func csBuild(_ sheet: ContactSheetSheetController, _ what: String) throws -> ImageDocument {
    let before = NSDocumentController.shared.documents
    try uiSend(try uiControl(sheet.view, id: "contact-sheet.run", as: NSControl.self),
               "\(what) Build Sheet")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 60)
    let made = uiNewDocuments(since: before)
    guard made.count == 1 else {
        made.forEach { $0.close() }
        throw ProbeFailure(description: "\(what): Build Sheet opened \(made.count) documents "
            + "(\(uiAlerts()))")
    }
    return made[0]
}

/// One MCP call that opens one sheet document: its reply and the document.
private func csSheetCall(_ tool: String, _ arguments: [String: Any], document: ImageDocument?,
                         _ what: String) throws -> (reply: [String: Any], sheet: ImageDocument) {
    let before = NSDocumentController.shared.documents
    let reply: [String: Any]
    if let document {
        reply = try agentOK(tool, document, arguments)
    } else {
        let answer = try uiExecute(tool, arguments)
        try require(!answer.isError, "\(what): \(tool) refused: \(answer.text)")
        reply = answer.result
    }
    let made = uiNewDocuments(since: before)
    guard made.count == 1 else {
        made.forEach { $0.close() }
        throw ProbeFailure(description: "\(what): \(tool) opened \(made.count) documents")
    }
    return (reply, made[0])
}

/// "contact sheet cells": `encodeSize` for a landscape, a portrait and a small source, the cells
/// `build` makes at those sizes (the core's fit: the smaller ratio binds, rounded, never
/// upscaled; round(800 · 256 / 1200) = 171), and ONE delayed "Contact Sheet" panel for a whole
/// three-cell `contactSheet`.
func verifyContactSheetCells() throws {
    let tag = "[contact sheet cells]"
    let defaults = ContactSheetLayout.defaults
    for (width, height, expected) in [(1200, 800, OutputSize.width(256)),
                                      (800, 1200, .height(256)), (200, 100, .none)] {
        let size = defaults.encodeSize(width: width, height: height)
        try require(size == expected,
                    "\(tag) encodeSize(\(width)×\(height)) is \(expected): \(size)")
    }
    var panel = ""
    for (width, height, layers, cell) in [(1200, 800, 3, (256, 171)), (800, 1200, 1, (171, 256)),
                                          (200, 100, 1, (200, 100))] {
        let document = try fixture(width: width, height: height)
        defer { document.close() }
        for _ in 1..<layers { _ = try agentOK("duplicate_layer", document, ["layer": 0]) }
        let built = try ContactSheet.build(.layers(document, .all, .panel), layout: defaults)
        let sizes = built.cells.map { "\($0.source.width)×\($0.source.height)" }
        try require(built.cells.count == layers
                        && built.cells.allSatisfy { $0.source.width == cell.0
                            && $0.source.height == cell.1 },
                    "\(tag) a \(width)×\(height) document's \(layers) cells are "
                    + "\(cell.0)×\(cell.1): \(sizes)")
        guard width == 1200 else { continue }
        let count = JobProgressController.checkoutCount
        let before = NSDocumentController.shared.documents
        _ = try document.contactSheet(items: .all, layout: defaults, output: .document)
        uiNewDocuments(since: before).forEach { $0.close() }
        let made = JobProgressController.checkoutCount - count
        let recent = JobProgressController.recentCheckouts.suffix(max(0, made))
        try require(made == 1 && recent.last?.title == ContactSheet.title
                        && recent.last?.immediate == false,
                    "\(tag) a three-cell contactSheet checks out one delayed \"Contact Sheet\" "
                    + "panel: \(made) checkouts \(Array(recent))")
        panel = "one delayed \"\(ContactSheet.title)\" panel"
    }
    print("PASS: \(tag) encodeSize .width(256), .height(256), .none; cells 256×171, 171×256 and "
        + "200×100; \(panel) for three cells")
}

/// Clicks Cancel on the "Contact Sheet" progress panel once its line names a cell being built
/// (`ContactSheet.cellStageLine`). Its timer runs in the modal-panel mode too.
private final class CellCanceller {
    private var timer: Timer?
    private(set) var line: String?

    init() {
        let timer = Timer(timeInterval: 0.01, repeats: true) { [weak self] _ in self?.tick() }
        RunLoop.main.add(timer, forMode: .common)
        RunLoop.main.add(timer, forMode: .modalPanel)
        self.timer = timer
    }

    private func tick() {
        guard line == nil,
              let panel = NSApp.windows.first(where: {
                  $0 is NSPanel && $0.title == ContactSheet.title && $0.isVisible
              }),
              let content = panel.contentView,
              let building = uiViews(content, as: NSTextField.self).map(\.stringValue)
                .first(where: { $0.hasPrefix("Building cell") }),
              let cancel = buttons(content).first(where: {
                  !$0.isHidden && $0.isEnabled && $0.title == "Cancel"
              }) else { return }
        line = building
        cancel.performClick(nil)
        stop()
    }

    func stop() {
        timer?.invalidate()
        timer = nil
    }
}

/// "contact sheet cancel cells": a 3000 × 2000 document of six layers; Cancel once the panel
/// reads "Building cell k of 6…" makes `contactSheet` throw `JobCancelled`, opens no document,
/// records no step, leaves the document as it was, frees the worker and presents nothing.
func verifyContactSheetCancelCells() throws {
    let tag = "[contact sheet cancel cells]"
    let document = try fixture(width: 3000, height: 2000)
    defer { document.close() }
    for _ in 1..<6 { _ = try agentOK("duplicate_layer", document, ["layer": 0]) }
    document.updateChangeCount(.changeCleared)
    document.undoManager?.removeAllActions()
    let base = document.doc
    let before = NSDocumentController.shared.documents
    let alerts = AutomationAlerts.recorded.count
    let canceller = CellCanceller()
    var thrown: Error?
    let steps = uiRecorded {
        do { _ = try document.contactSheet(items: .all, layout: .defaults, output: .document) }
        catch { thrown = error }
    }
    canceller.stop()
    let made = uiNewDocuments(since: before)
    made.forEach { $0.close() }
    let lines = (1...6).map { ContactSheet.cellStageLine($0, of: 6) }
    try require(canceller.line.map { lines.contains($0) } == true,
                "\(tag) Cancel was clicked on a cell line: \(canceller.line ?? "never") "
                + "(thrown: \(thrown.map { "\($0)" } ?? "nothing"))")
    try require(thrown is JobCancelled, "\(tag) the cancelled build throws JobCancelled: "
                + "\(thrown.map { "\($0)" } ?? "nothing")")
    try require(made.isEmpty, "\(tag) Cancel opened no document: \(made.count)")
    try require(steps.isEmpty, "\(tag) Cancel recorded no step: \(steps.map(\.tool))")
    try require(document.doc === base, "\(tag) Cancel left the document as it was")
    try require(!BackgroundWork.occupied && BackgroundWork.scratchEstimate == 0,
                "\(tag) Cancel released the worker slot and its scratch")
    try require(AutomationAlerts.recorded.count == alerts,
                "\(tag) Cancel presented no alert or error: \(uiAlerts())")
    print("PASS: \(tag) Cancel at \"\(canceller.line ?? "")\" throws JobCancelled; nothing "
        + "opened, recorded or changed")
}

/// "contact sheet order": a2, a10 and b (red, green, blue) loaded as a stack in natural name
/// order, bottom first; `contact_sheet` with `order: stack` gives red, green, blue, the default
/// blue, green, red; each step carries its order, and the stack step replays red, green, blue.
func verifyContactSheetOrder() throws {
    let tag = "[contact sheet order]"
    let folder = try uiCaseFolder("contact-sheet-order")
    let frames = try csFrames(folder, side: 48)
    let document = try ImageDocument.openStack(frames, name: nil).document
    uiSettle(document)
    var opened: [ImageDocument] = []
    defer {
        opened.forEach { $0.close() }
        document.close()
    }
    var layout = ContactSheetLayout.defaults
    (layout.columns, layout.cellWidth, layout.cellHeight, layout.gutter, layout.captions) =
        (3, 48, 48, 0, false)
    let arguments: [String: Any] = ["layout": layout.json, "output": ["kind": "document"]]
    var stacked: [String] = []
    var panel: [String] = []
    let steps = try uiRecorded {
        var stack = arguments
        stack["order"] = ContactSheetOrder.stack.rawValue
        let first = try csSheetCall("contact_sheet", stack, document: document, "\(tag) stack")
        opened.append(first.sheet)
        stacked = try csCentres(first.sheet, count: 3, layout: layout, "\(tag) stack")
        let second = try csSheetCall("contact_sheet", arguments, document: document,
                                     "\(tag) default")
        opened.append(second.sheet)
        panel = try csCentres(second.sheet, count: 3, layout: layout, "\(tag) default")
    }
    try require(stacked == ["red", "green", "blue"],
                "\(tag) order: stack puts the bottom layer first: \(stacked)")
    try require(panel == ["blue", "green", "red"],
                "\(tag) the default puts the top layer first: \(panel)")
    let orders = steps.map { $0.arguments["order"] as? String ?? "none" }
    try require(steps.map(\.tool) == ["contact_sheet", "contact_sheet"]
                    && orders == ["stack", "panel"],
                "\(tag) each step carries its order: \(steps.map(\.tool)) \(orders)")
    let refused = try agentCall("contact_sheet", document, ["order": "sideways"])
    try require(refused.isError && refused.text.contains("order must be panel or stack."),
                "\(tag) an unknown order is refused: \(refused.text)")

    let before = NSDocumentController.shared.documents
    let report = ActionPlayer.run(Action(name: "Contact sheet order", steps: [steps[0]]),
                                  on: document)
    let replayed = uiNewDocuments(since: before)
    opened += replayed
    try require(report.ok && replayed.count == 1,
                "\(tag) the stack step replays into one sheet: \(report.jsonObject())")
    let again = try csCentres(replayed[0], count: 3, layout: layout, "\(tag) replay")
    try require(again == ["red", "green", "blue"], "\(tag) the replay keeps stack order: \(again)")
    print("PASS: \(tag) stack \(stacked), panel \(panel), recorded \(orders), replayed \(again)")
}

/// "contact sheet sources": (a) Items ▸ Open documents builds, pixel for pixel, what
/// `contact_sheet_from_sources` builds from the same documents; (b) `useFiles` with a folder of
/// a2, a10, b and c.heic shows Files…, 3 cells and 1 left out, an empty folder changes nothing,
/// and Build Sheet matches `files` naming the three files and `files` naming the folder (whose
/// reply lists c.heic as skipped), red, green, blue; no build records a step. The Items action
/// is sent only with Open documents chosen, so no open panel can appear.
func verifyContactSheetSources() throws {
    let tag = "[contact sheet sources]"
    let first = try fixture(width: 160, height: 120)
    let second = try fixture(width: 90, height: 140)
    var opened: [ImageDocument] = []
    defer {
        opened.forEach { $0.close() }
        second.close()
        first.close()
    }
    let controller = try editor(first)
    let documents = ContactSheet.openDocuments()
    try require(documents.contains { $0 === first } && documents.contains { $0 === second },
                "\(tag) both fixtures are open documents")
    let ids = documents.map { AgentServer.shared.documentID(for: $0) }

    var fromDialog: ImageDocument?
    var fromServer: ImageDocument?
    var reply: [String: Any] = [:]
    let documentSteps = try uiRecorded {
        let sheet = try csOpenDialog(controller, tag)
        defer { csDismiss(sheet) }
        let items = try uiControl(sheet.view, id: "contact-sheet.items", as: NSPopUpButton.self)
        items.selectItem(withTag: ContactSheetSheetController.openDocumentsTag)
        try require(items.selectedItem?.tag == ContactSheetSheetController.openDocumentsTag,
                    "\(tag) Items offers Open documents")
        try uiSend(items, "\(tag) Items ▸ Open documents")
        let built = try csBuild(sheet, "\(tag) Open documents")
        opened.append(built)
        fromDialog = built
        let call = try csSheetCall("contact_sheet_from_sources",
                                   ["documents": ids, "output": ["kind": "document"]],
                                   document: nil, "\(tag) documents")
        opened.append(call.sheet)
        fromServer = call.sheet
        reply = call.reply
    }
    guard let fromDialog, let fromServer else {
        throw ProbeFailure(description: "\(tag) no Open documents sheets")
    }
    let dialogPixels = try csPixels(fromDialog, "\(tag) dialog")
    let serverPixels = try csPixels(fromServer, "\(tag) MCP")
    try require(reply["cells"] as? Int == ids.count
                    && dialogPixels.width == serverPixels.width
                    && dialogPixels.height == serverPixels.height
                    && dialogPixels.bytes == serverPixels.bytes,
                "\(tag) Open documents builds the sheet contact_sheet_from_sources builds from "
                + "\(ids.count) documents: \(dialogPixels.width)×\(dialogPixels.height) vs "
                + "\(serverPixels.width)×\(serverPixels.height), \(reply["cells"] ?? "?") cells")

    let folder = try uiCaseFolder("contact-sheet-sources")
    let frames = try csFrames(folder, side: 256)
    try Data([0]).write(to: folder.appendingPathComponent("c.heic"))
    let empty = try uiCaseFolder("contact-sheet-empty")
    let layout = ContactSheetLayout.defaults
    var sheets: [(String, ImageDocument)] = []
    var skipped: [String] = []
    var summaryLine = ""
    let fileSteps = try uiRecorded {
        let sheet = try csOpenDialog(controller, tag)
        defer { csDismiss(sheet) }
        let items = try uiControl(sheet.view, id: "contact-sheet.items", as: NSPopUpButton.self)
        let summary = try csSummary(sheet, tag)
        try require(items.selectedItem?.tag == LayerExportItems.allCases.firstIndex(of: .all),
                    "\(tag) the dialog starts on All layers")
        try require(sheet.useFiles([folder]), "\(tag) a folder of three PNGs is used")
        summaryLine = summary.stringValue
        try require(items.selectedItem?.tag == ContactSheetSheetController.filesTag,
                    "\(tag) Items shows Files…: \(items.titleOfSelectedItem ?? "")")
        try require(summaryLine.hasPrefix("3 cells ·") && summaryLine.hasSuffix("· 1 left out"),
                    "\(tag) the summary counts 3 cells and 1 left out: \"\(summaryLine)\"")
        try require(!sheet.useFiles([empty]), "\(tag) an empty folder is not used")
        try require(items.selectedItem?.tag == ContactSheetSheetController.filesTag
                        && summary.stringValue == summaryLine,
                    "\(tag) an empty folder changes nothing: \(items.titleOfSelectedItem ?? "") "
                    + "\"\(summary.stringValue)\"")
        let built = try csBuild(sheet, "\(tag) Files…")
        opened.append(built)
        sheets.append(("dialog", built))
        let named = try csSheetCall("contact_sheet_from_sources",
                                    ["files": frames.map(\.path), "output": ["kind": "document"]],
                                    document: nil, "\(tag) files")
        opened.append(named.sheet)
        sheets.append(("files", named.sheet))
        let listed = try csSheetCall("contact_sheet_from_sources",
                                     ["files": [folder.path], "output": ["kind": "document"]],
                                     document: nil, "\(tag) folder")
        opened.append(listed.sheet)
        sheets.append(("folder", listed.sheet))
        skipped = (listed.reply["skipped"] as? [String] ?? []).map {
            URL(fileURLWithPath: $0).lastPathComponent
        }
    }
    try require(skipped == ["c.heic"], "\(tag) the folder's reply skips c.heic: \(skipped)")
    let reference = try csPixels(sheets[0].1, "\(tag) dialog files")
    for (name, sheet) in sheets {
        let centres = try csCentres(sheet, count: 3, layout: layout, "\(tag) \(name)")
        try require(centres == ["red", "green", "blue"],
                    "\(tag) the \(name) sheet runs a2, a10, b: \(centres)")
        let pixels = try csPixels(sheet, "\(tag) \(name)")
        try require(pixels.width == reference.width && pixels.bytes == reference.bytes,
                    "\(tag) the \(name) sheet matches the dialog's pixel for pixel")
    }
    let steps = documentSteps + fileSteps
    try require(steps.isEmpty, "\(tag) no source build records a step: \(steps.map(\.tool))")
    print("PASS: \(tag) Open documents ≡ contact_sheet_from_sources (\(ids.count) documents); "
        + "Files… \"\(summaryLine)\" ≡ files ≡ folder (skipped \(skipped)); no step")
}

/// "contact sheet presets": with an empty library the Preset pop-up holds one disabled
/// `noPresetsTitle` item and Output's "Export through a preset" is disabled with its tooltip;
/// once a preset is saved, a new dialog lists it and enables that output.
func verifyContactSheetPresets() throws {
    let tag = "[contact sheet presets]"
    let existing = try ExportPresetLibrary.entries()
    try require(existing.isEmpty, "\(tag) precondition: the probe's export preset library is "
                + "empty: \(existing.map(\.name))")
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    do {
        let sheet = try csOpenDialog(controller, tag)
        defer { csDismiss(sheet) }
        let presets = try uiControl(sheet.view, id: "contact-sheet.preset", as: NSPopUpButton.self)
        let output = try uiControl(sheet.view, id: "contact-sheet.output", as: NSPopUpButton.self)
        // `itemArray`, never `item(at:)`: an index past the end raises in NSMenu.
        let placeholder = presets.itemArray
        try require(placeholder.map(\.title) == [ContactSheetSheetController.noPresetsTitle]
                        && placeholder.first?.isEnabled == false,
                    "\(tag) an empty library shows one disabled placeholder: "
                    + "\(placeholder.map(\.title)) \(placeholder.first?.isEnabled ?? true)")
        let exporting = output.itemArray.dropFirst().first
        try require(exporting?.isEnabled == false
                        && exporting?.toolTip == ContactSheetSheetController.noPresetsTip,
                    "\(tag) Export through a preset is disabled with its tooltip: "
                    + "\(exporting?.isEnabled ?? true) \(exporting?.toolTip ?? "")")
    }
    let folder = try uiCaseFolder("contact-sheet-presets")
    let name = "Contact Sheet Probe"
    try ExportPresetLibrary.save(ExportPreset(name: name,
                                              settings: ExportSettings.defaults(for: document),
                                              destination: folder.path, pattern: "{name}"))
    defer { try? ExportPresetLibrary.delete(name: name) }
    let sheet = try csOpenDialog(controller, tag)
    defer { csDismiss(sheet) }
    let presets = try uiControl(sheet.view, id: "contact-sheet.preset", as: NSPopUpButton.self)
    let output = try uiControl(sheet.view, id: "contact-sheet.output", as: NSPopUpButton.self)
    let exporting = output.itemArray.dropFirst().first
    try require(presets.itemArray.map(\.title) == [name] && presets.itemArray.first?.isEnabled == true
                    && exporting?.isEnabled == true,
                "\(tag) a saved preset is listed and enables the preset output: "
                + "\(presets.itemArray.map(\.title)) \(exporting?.isEnabled ?? false)")
    print("PASS: \(tag) \"\(ContactSheetSheetController.noPresetsTitle)\" greyed with the preset "
        + "output disabled; a saved preset is listed and enables it")
}
