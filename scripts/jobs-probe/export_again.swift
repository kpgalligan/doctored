import AppKit
import UniformTypeIdentifiers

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

/// Waits for the sheet's preview to encode: Export… is enabled only then.
private func againEncoded(_ sheet: ExportWorkspaceSheetController, _ tag: String) throws {
    let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
    try pumpUntil({ save.isEnabled }, seconds: 60)
}

/// Clicks the sheet's Export…, answers its save panel with `into/name` through
/// `ExportWorkspaceSheetController.askDestination` (a headless probe cannot create a save panel),
/// checks the panel was asked for the sheet's format, starting in `folder` (when given) with the
/// document's `-export` name and the format's own extension, and waits for the sheet to close.
private func againSave(_ sheet: ExportWorkspaceSheetController, document: ImageDocument,
                       format: ExportFormat, startsIn folder: URL?, into: URL, name: String,
                       _ tag: String) throws {
    let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
    try pumpUntil({ save.isEnabled }, seconds: 60)
    var asked: [(type: UTType, directory: URL?, name: String)] = []
    let original = ExportWorkspaceSheetController.askDestination
    ExportWorkspaceSheetController.askDestination = { _, type, directory, proposed, answer in
        asked.append((type, directory, proposed))
        RunLoop.main.perform(inModes: [.common]) { answer(into.appendingPathComponent(name)) }
    }
    defer { ExportWorkspaceSheetController.askDestination = original }
    try uiSend(save, "\(tag) Export…")
    do { try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 60) } catch {
        throw ProbeFailure(description: "\(tag) the sheet stays open after Export… (\(name)): "
                           + "\(asked.count) panel(s) asked")
    }
    try require(asked.count == 1, "\(tag) one save panel: \(asked.count)")
    let panel = asked[0]
    try require(panel.type == format.utType && panel.name == ExportNaming.baseName(of: document)
                    + "-export." + format.fileExtension,
                "\(tag) the panel is for \(format.utType.identifier) proposing the -export name "
                + "with .\(format.fileExtension): \(panel.type.identifier) \(panel.name)")
    if let folder {
        try require(panel.directory?.standardizedFileURL.path == folder.standardizedFileURL.path,
                    "\(tag) the panel starts in \(folder.path): \(panel.directory?.path ?? "none")")
    }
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
/// with ⌥⇧⌘W (Other… has none) and the refresh hides it, still listed for Settings ▸ Shortcuts
/// with its chord not fixed; a recorded JPEG export names it "Export Again (JPEG)"
/// and never lists as a preset; the Again sheet starts from the record with no format row and
/// Export…, whose save panel starts in the recorded folder, with no alert, history entry or dirty
/// flag; a quality typed but not committed is the one Export… writes and the next Export Again,
/// on another document, starts from; a vanished folder keeps the record; PDF and PSD records
/// round-trip; junk reads as no record; a BMP record opens the Other… sheet at BMP and a preset
/// switches its format.
func verifyExportAgain() throws {
    let tag = "[export again]"
    let files = FileManager.default
    try? files.removeItem(at: LastExport.url)
    defer { try? files.removeItem(at: LastExport.url) }
    try require(LastExport.load() == nil, "\(tag) no record after removing the file")

    // The menu: built visible under its literal title, directly after Export As, with ⌥⇧⌘W.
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
    let chord = ShortcutChord(key: "w", modifiers: [.command, .option, .shift])
    try require(!again.isHidden && again.title == "Export Again"
                    && ShortcutChord(item: again) == chord && !again.allowsKeyEquivalentWhenHidden,
                "\(tag) built visible as \"Export Again\" with ⌥⇧⌘W, silent while hidden: hidden "
                + "\(again.isHidden), \"\(again.title)\", key \"\(again.keyEquivalent)\"")
    let other = fileMenu.items[index - 1].submenu?.items.first { $0.title == "Other…" }
    try require(other != nil && other?.keyEquivalent.isEmpty == true,
                "\(tag) Other… has no default chord: \"\(other?.keyEquivalent ?? "missing")\"")
    AppDelegate.refreshExportAgain(in: mainMenu)
    try require(again.isHidden, "\(tag) the refresh hides the item with no record")
    // Hidden, it is still an ordinary command: listed for Settings ▸ Shortcuts with ⌥⇧⌘W as its
    // default, and its chord is not a fixed one an import or another command is refused.
    let offered = ShortcutMenu.customizableItems(in: mainMenu)
        .first { $0.identity == "exportAgain:" }
    try require(offered?.defaultChord == chord,
                "\(tag) the hidden item is listed with ⌥⇧⌘W: "
                + String(describing: offered?.defaultChord))
    try require(ShortcutMenu.fixedChords(in: mainMenu)[chord] == nil,
                "\(tag) ⌥⇧⌘W is not a fixed chord: "
                + "\(String(describing: ShortcutMenu.fixedChords(in: mainMenu)[chord]))")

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

    // The Again sheet: no format row, quality 70, Export… and no destination controls; its
    // save panel starts in the recorded folder and the export writes with no alert.
    let alerts = AutomationAlerts.recorded.count
    let entries = document.history.entries.count
    var previous: ExportWorkspaceSheetController?
    do {
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        previous = sheet
        let format = try uiControl(sheet.view, id: "export.format", as: NSPopUpButton.self)
        let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
        let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
        try require(format.isHiddenOrHasHiddenAncestor, "\(tag) the JPEG sheet has no format row")
        try require(quality.stringValue == "70", "\(tag) quality 70: \(quality.stringValue)")
        try require(save.title == "Export…", "\(tag) the primary button is Export…: \(save.title)")
        for id in ["export.destination", "export.chooseLocation"] {
            try require((try? uiControl(sheet.view, id: id, as: NSView.self)) == nil,
                        "\(tag) the sheet has no \(id)")
        }
        try againSave(sheet, document: document, format: .jpeg, startsIn: folder, into: folder,
                      name: "first.jpg", tag)
        try require(files.fileExists(atPath: folder.appendingPathComponent("first.jpg").path),
                    "\(tag) first.jpg was written")
    }
    try require(AutomationAlerts.recorded.count == alerts, "\(tag) no alert: \(uiAlerts())")
    try require(document.history.entries.count == entries && !document.isDocumentEdited,
                "\(tag) the export added no history entry and left the document clean")

    // A quality typed but never committed (no Return or Tab) and then a click on Export…, which
    // leaves the field editing: the click commits it, the panel waits for its encode, and the
    // file, the record and the next Export Again, on another document, carry it.
    do {
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        previous = sheet
        try againEncoded(sheet, tag)
        let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
        guard let window = sheet.view.window, window.makeFirstResponder(quality),
              let typing = quality.currentEditor() as? NSTextView else {
            throw ProbeFailure(description: "\(tag) the quality field takes the focus")
        }
        typing.selectAll(nil)
        typing.insertText("77", replacementRange: typing.selectedRange())
        try require(quality.currentEditor() != nil, "\(tag) 77 is typed, not yet committed")
        try againSave(sheet, document: document, format: .jpeg, startsIn: folder, into: folder,
                      name: "typed.jpg", tag)
        try require(files.fileExists(atPath: folder.appendingPathComponent("typed.jpg").path),
                    "\(tag) typed.jpg was written")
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

    // A vanished folder: no folder to start the panel in, and the sheet still opens.
    let gone = directory.appendingPathComponent("export-again-gone-\(UUID().uuidString)",
                                                isDirectory: true)
    try files.createDirectory(at: gone, withIntermediateDirectories: true)
    LastExport.record(.raster(jpeg), wrote: gone.appendingPathComponent("x.jpg"))
    try files.removeItem(at: gone)
    try require(LastExport.load() != nil && LastExport.load()?.folderURL == nil,
                "\(tag) a vanished folder keeps the record with no folder to start in")
    do {
        let sheet = try againSheet(controller, after: previous, { controller.exportAgain(nil) }, tag)
        previous = sheet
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

    // A BMP record opens the Other… sheet at BMP, and a JPEG XL preset switches its format.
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
        let format = try uiControl(sheet.view, id: "export.format", as: NSPopUpButton.self)
        let presets = try uiControl(sheet.view, id: "export.presets", as: NSPopUpButton.self)
        try require(format.titleOfSelectedItem == ExportFormat.bmp.displayName,
                    "\(tag) the Other… sheet starts at BMP: \(format.titleOfSelectedItem ?? "")")
        guard presets.itemTitles.contains(presetName) else {
            throw ProbeFailure(description: "\(tag) no preset row: \(presets.itemTitles)")
        }
        presets.selectItem(withTitle: presetName)
        try uiSend(presets, "\(tag) choosing the JPEG XL preset")
        try require(format.titleOfSelectedItem == ExportFormat.jxl.displayName,
                    "\(tag) the preset switches to JPEG XL: \(format.titleOfSelectedItem ?? "")")
        try againCancel(sheet, tag)
    }
    try require(AutomationAlerts.recorded.count == alerts, "\(tag) no alert: \(uiAlerts())")
    print("PASS: export again — the item is built visible below Export As with ⌥⇧⌘W (Other… "
        + "has none) and hidden with no record, still listed for Shortcuts with ⌥⇧⌘W not fixed; a JPEG record titles it Export Again (JPEG) and is no preset "
        + "row; the Again sheet starts at quality 70 with no format row and Export…, its save "
        + "panel starts in the recorded folder and the export shows no alert, history entry or "
        + "dirty flag; 77 typed with no Return and then Export… writes at 77, and Export Again "
        + "on another document opens at 77; a vanished folder keeps the record; PDF and PSD "
        + "records round-trip; junk is no record; a BMP record opens Other… at BMP and a JPEG XL "
        + "preset switches it")
}
