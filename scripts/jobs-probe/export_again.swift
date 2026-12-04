import AppKit

// "export again": File ▸ Export Again's record (`LastExport`), its menu item and its sheet's
// direct write. The runner points DR_EXPORT_PRESETS_DIR at its own scratch folder, so the record
// this case writes and deletes is never the user's.

/// The Export sheet `controller` presents after `open`, a sheet other than `previous`.
private func againSheet(_ controller: EditorViewController,
                        after previous: ExportWorkspaceSheetController? = nil,
                        _ open: () -> Void, _ tag: String) throws -> ExportWorkspaceSheetController {
    let opened = {
        (controller.presentedViewControllers ?? [])
            .compactMap { $0 as? ExportWorkspaceSheetController }.last
    }
    open()
    try pumpUntil({
        guard let sheet = opened() else { return false }
        return sheet !== previous && sheet.view.window?.isVisible == true
    }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Export sheet") }
    return sheet
}

/// The sheet's status line once its preview has encoded.
private func againEncoded(_ sheet: ExportWorkspaceSheetController, _ tag: String) throws {
    try pumpUntil({
        uiViews(sheet.view, as: NSTextField.self).contains { $0.stringValue.hasSuffix(" encoded") }
    }, seconds: 60)
}

/// Presses the sheet's Esc button and waits for it to close.
private func againCancel(_ sheet: ExportWorkspaceSheetController, _ tag: String) throws {
    guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        throw ProbeFailure(description: "\(tag) the sheet has no Cancel")
    }
    try uiSend(cancel, "\(tag) Cancel")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// "export again": with no record File ▸ Export Again is built visible directly below Export As
/// with no chord and the refresh hides it; a recorded JPEG export names it "Export Again (JPEG)"
/// and never lists as a preset; the Again sheet starts from the record with no format row,
/// Export writes `<folder>/<base>.jpg` and then `<base>-2.jpg` with no alert, history entry or
/// dirty flag; a quality typed but not committed is the one Export writes and the next Export
/// Again, on another document, starts from; a vanished folder gives the ordinary Export… sheet; PDF and PSD records round-trip;
/// junk reads as no record; a preset that changes the format moves the destination's extension;
/// and a document name that is not a plain file name is refused with Export disabled.
func verifyExportAgain() throws {
    let tag = "[export again]"
    let files = FileManager.default
    try? files.removeItem(at: LastExport.url)
    defer { try? files.removeItem(at: LastExport.url) }
    try require(LastExport.load() == nil, "\(tag) no record after removing the file")

    // The menu: built visible under its literal title, directly after Export As, no chord.
    let mainMenu = AppDelegate().buildMainMenu()
    guard let fileMenu = mainMenu.items.first(where: { $0.title == "File" })?.submenu else {
        throw ProbeFailure(description: "\(tag) no File menu")
    }
    let againAction = #selector(EditorViewController.exportAgain(_:))
    guard let index = fileMenu.items.firstIndex(where: { $0.action == againAction }) else {
        throw ProbeFailure(description: "\(tag) the File menu has no exportAgain: item")
    }
    let again = fileMenu.items[index]
    try require(index > 0 && fileMenu.items[index - 1].submenu?.title == "Export As",
                "\(tag) Export Again sits directly after Export As")
    try require(!again.isHidden && again.title == "Export Again" && again.keyEquivalent.isEmpty,
                "\(tag) built visible as \"Export Again\" with no chord: hidden \(again.isHidden), "
                + "\"\(again.title)\", key \"\(again.keyEquivalent)\"")
    AppDelegate.refreshExportAgain(in: mainMenu)
    try require(again.isHidden, "\(tag) the refresh hides the item with no record")

    let folder = directory.appendingPathComponent("export-again-\(UUID().uuidString)",
                                                  isDirectory: true)
    try files.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? files.removeItem(at: folder) }
    let listed = try ExportPresetLibrary.listing()

    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    var jpeg = ExportSettings.defaults(for: document, scope: .format(.jpeg))
    jpeg.jpegQuality = 70
    jpeg.bitDepth = 8
    LastExport.record(.raster(jpeg), wrote: folder.appendingPathComponent("earlier.jpg"))
    let recorded = LastExport(kind: .raster(jpeg), folder: folder.path)
    try require(LastExport.load() == recorded,
                "\(tag) the record loads as written: \(String(describing: LastExport.load()))")
    AppDelegate.refreshExportAgain(in: mainMenu)
    try require(!again.isHidden && again.title == "Export Again (JPEG)",
                "\(tag) the item shows as \"Export Again (JPEG)\": \"\(again.title)\"")
    let listing = try ExportPresetLibrary.listing()
    try require(listing.entries.count == listed.entries.count
                && listing.broken.count == listed.broken.count
                && !listing.broken.contains { $0.file == LastExport.fileName },
                "\(tag) the record is never a preset or a broken row")

    // The Again sheet: no format row, quality 70, Export, and the destination.
    let base = ExportNaming.baseName(of: document)
    let alerts = AutomationAlerts.recorded.count
    let entries = document.history.entries.count
    var previous: ExportWorkspaceSheetController?
    for expected in ["\(base).jpg", "\(base)-2.jpg"] {
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        previous = sheet
        let format = try uiControl(sheet.view, id: "export.format", as: NSPopUpButton.self)
        let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
        let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
        let line = try uiControl(sheet.view, id: "export.destination", as: NSTextField.self)
        _ = try uiControl(sheet.view, id: "export.chooseLocation", as: NSButton.self)
        try require(format.isHiddenOrHasHiddenAncestor, "\(tag) the JPEG sheet has no format row")
        try require(quality.stringValue == "70", "\(tag) quality 70: \(quality.stringValue)")
        try require(save.title == "Export", "\(tag) the primary button is Export: \(save.title)")
        let target = folder.appendingPathComponent(expected)
        try require(line.toolTip == target.path
                    && line.stringValue == "Saves to "
                        + (target.path as NSString).abbreviatingWithTildeInPath,
                    "\(tag) the destination names \(target.path): \(line.stringValue)")
        try pumpUntil({ save.isEnabled }, seconds: 60)
        try uiSend(save, "\(tag) Export")
        try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
        try require(files.fileExists(atPath: target.path), "\(tag) \(expected) was written")
    }
    try require(AutomationAlerts.recorded.count == alerts, "\(tag) no alert: \(uiAlerts())")
    try require(document.history.entries.count == entries && !document.isDocumentEdited,
                "\(tag) the export added no history entry and left the document clean")

    // A quality typed but never committed (no Return or Tab) and then a click on Export, which
    // leaves the field editing: the click commits it, the write waits for its encode, and the
    // record and the next Export Again, on another document, carry it.
    do {
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        previous = sheet
        try againEncoded(sheet, tag)
        let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
        let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
        guard let window = sheet.view.window, window.makeFirstResponder(quality),
              let typing = quality.currentEditor() as? NSTextView else {
            throw ProbeFailure(description: "\(tag) the quality field takes the focus")
        }
        typing.selectAll(nil)
        typing.insertText("77", replacementRange: typing.selectedRange())
        try require(quality.currentEditor() != nil, "\(tag) 77 is typed, not yet committed")
        let target = folder.appendingPathComponent("\(base)-3.jpg")
        try uiSend(save, "\(tag) Export with 77 still being typed")
        try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 60)
        try require(files.fileExists(atPath: target.path),
                    "\(tag) \(target.lastPathComponent) was written")
        guard case .raster(let written)? = LastExport.load()?.kind else {
            throw ProbeFailure(description: "\(tag) the typed export left a raster record")
        }
        try require(written.jpegQuality == 77 && document.jpegExportQuality == 77,
                    "\(tag) the export used the typed 77: record \(written.jpegQuality), "
                    + "document \(document.jpegExportQuality)")
        let other = try fixture(width: 40, height: 30)
        defer { other.close() }
        let otherController = try editor(other)
        let next = try againSheet(otherController, { otherController.exportAgain(nil) }, tag)
        let nextQuality = try uiControl(next.view, id: "export.quality", as: NSTextField.self)
        try require(nextQuality.stringValue == "77",
                    "\(tag) Export Again on another document starts at 77: "
                    + nextQuality.stringValue)
        try againCancel(next, tag)
    }

    // A vanished folder: the ordinary Export… sheet, no Choose Location….
    let gone = directory.appendingPathComponent("export-again-gone-\(UUID().uuidString)",
                                                isDirectory: true)
    try files.createDirectory(at: gone, withIntermediateDirectories: true)
    LastExport.record(.raster(jpeg), wrote: gone.appendingPathComponent("x.jpg"))
    try files.removeItem(at: gone)
    do {
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        previous = sheet
        let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
        try require(save.title == "Export…", "\(tag) a vanished folder gives Export…: \(save.title)")
        try require((try? uiControl(sheet.view, id: "export.chooseLocation", as: NSButton.self))
                    == nil, "\(tag) a vanished folder has no Choose Location…")
        try againCancel(sheet, tag)
    }

    // PDF and PSD records round-trip.
    let pdf = PDFExportOptions(compression: .jpeg, bitDepth: 8, jpegQuality: 80)
    LastExport.record(.pdf(pdf), wrote: folder.appendingPathComponent("page.pdf"))
    try require(LastExport.load() == LastExport(kind: .pdf(pdf), folder: folder.path)
                && LastExport.load()?.menuTitle == "Export Again (PDF)",
                "\(tag) a PDF record round-trips: \(String(describing: LastExport.load()))")
    LastExport.record(.psd(container: .psd, mode: .layers),
                      wrote: folder.appendingPathComponent("layers.psd"))
    try require(LastExport.load() == LastExport(kind: .psd(container: .psd, mode: .layers),
                                                folder: folder.path)
                && LastExport.load()?.menuTitle == "Export Again (PSD)",
                "\(tag) a PSD record round-trips: \(String(describing: LastExport.load()))")

    // Junk reads as no record.
    try Data((0..<300).map { UInt8(truncatingIfNeeded: $0 * 7 + 1) }).write(to: LastExport.url)
    try require(LastExport.load() == nil, "\(tag) 300 bytes of junk load as no record")

    // A preset that changes the format moves the destination's extension.
    var bmp = ExportSettings.defaults(for: document, scope: .other)
    bmp.format = .bmp
    LastExport.record(.raster(bmp), wrote: folder.appendingPathComponent("earlier.bmp"))
    var jxl = bmp
    jxl.format = .jxl
    let presetName = "Export Again JXL \(UUID().uuidString.prefix(8))"
    try ExportPresetLibrary.save(ExportPreset(name: presetName, settings: jxl,
                                              destination: folder.path, pattern: "{name}"))
    do {
        defer { try? ExportPresetLibrary.delete(name: presetName) }
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        previous = sheet
        let line = try uiControl(sheet.view, id: "export.destination", as: NSTextField.self)
        let presets = try uiControl(sheet.view, id: "export.presets", as: NSPopUpButton.self)
        try require(line.toolTip?.hasSuffix(".bmp") == true,
                    "\(tag) the Other… sheet starts at BMP: \(line.stringValue)")
        guard presets.itemTitles.contains(presetName) else {
            throw ProbeFailure(description: "\(tag) no preset row: \(presets.itemTitles)")
        }
        presets.selectItem(withTitle: presetName)
        try uiSend(presets, "\(tag) choosing the JPEG XL preset")
        try require(line.toolTip?.hasSuffix(".jxl") == true,
                    "\(tag) the preset moves the destination to .jxl: \(line.stringValue)")
        try againCancel(sheet, tag)
    }

    // A document name that is not a plain file name: refused, Export disabled.
    LastExport.record(.raster(jpeg), wrote: folder.appendingPathComponent("again.jpg"))
    document.displayName = "a/b"
    var refused = false
    do { _ = try LastExport.destination(in: folder, for: document, format: .jpeg) }
    catch { refused = true }
    try require(refused, "\(tag) the name a/b is refused")
    do {
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        let line = try uiControl(sheet.view, id: "export.destination", as: NSTextField.self)
        let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
        try againEncoded(sheet, tag)
        try require(!line.stringValue.hasPrefix("Saves to") && !line.stringValue.isEmpty,
                    "\(tag) the line shows the refusal: \(line.stringValue)")
        try require(!save.isEnabled, "\(tag) Export stays disabled after the encode")
        try againCancel(sheet, tag)
    }
    try require(AutomationAlerts.recorded.count == alerts, "\(tag) no alert: \(uiAlerts())")
    print("PASS: export again — the item is built visible below Export As with no chord and "
        + "hidden with no record; a JPEG record titles it Export Again (JPEG) and is no preset "
        + "row; the Again sheet starts at quality 70 with no format row and Export writes "
        + "\(base).jpg then \(base)-2.jpg into the folder with no alert, history entry or dirty "
        + "flag; 77 typed with no Return and then Export writes \(base)-3.jpg at 77, and Export "
        + "Again on another document opens at 77; a vanished folder gives Export… without Choose Location…; PDF and PSD records "
        + "round-trip; junk is no record; a JPEG XL preset moves the destination from .bmp to "
        + ".jxl; the name a/b is refused and Export stays disabled")
}
