import AppKit
import UniformTypeIdentifiers

// "export notice", "export preview spinner" and "export proposed names": what an export says
// once it wrote the file, what the Export sheet shows while its first preview encodes, and the
// name its save panel proposes. The runner points DR_EXPORT_PRESETS_DIR at its own scratch
// folder, so the `LastExport` record and the Quick Export default this file writes are never the
// user's. Save panels are answered through `ExportWorkspaceSheetController.askDestination`: a
// headless probe cannot create one.

/// The Export sheet `open` presents over `controller`, as presented (no pump).
private func efPresented(_ controller: EditorViewController, _ open: () -> Void,
                         _ tag: String) throws -> ExportWorkspaceSheetController {
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    open()
    guard let sheet = (controller.presentedViewControllers ?? [])
        .compactMap({ $0 as? ExportWorkspaceSheetController })
        .last(where: { !known.contains(ObjectIdentifier($0)) }) else {
        throw ProbeFailure(description: "\(tag) no Export sheet")
    }
    return sheet
}

/// The Export sheet `open` presents over `controller`, once its window shows.
private func efOpen(_ controller: EditorViewController, _ open: () -> Void,
                    _ tag: String) throws -> ExportWorkspaceSheetController {
    let sheet = try efPresented(controller, open, tag)
    try pumpUntil({ sheet.view.window?.isVisible == true }, seconds: 30)
    return sheet
}

/// Waits up to 60 s for Export… to enable: the current settings' preview has encoded.
private func efEncoded(_ sheet: ExportWorkspaceSheetController, _ tag: String) throws -> NSButton {
    let save = try uiControl(sheet.view, id: "export.save", as: NSButton.self)
    do { try pumpUntil({ save.isEnabled }, seconds: 60) } catch {
        throw ProbeFailure(description: "\(tag) Export… never enabled")
    }
    return save
}

/// Presses the sheet's Esc button and waits for it to close. Run from a `defer`, so it never
/// throws; a sheet already closed is left alone.
private func efClose(_ sheet: ExportWorkspaceSheetController) {
    guard sheet.view.window?.isVisible == true,
          let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        return
    }
    try? uiSend(cancel, "Cancel")
    try? pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// Opens the sheet `open` presents, waits for its preview, answers its save panel with
/// `folder/name` and waits for the sheet to close; answers the written file.
private func efExport(_ controller: EditorViewController, _ open: () -> Void, into folder: URL,
                      name: String, _ tag: String) throws -> URL {
    let sheet = try efOpen(controller, open, tag)
    defer { efClose(sheet) }
    let save = try efEncoded(sheet, tag)
    let url = folder.appendingPathComponent(name)
    let original = ExportWorkspaceSheetController.askDestination
    ExportWorkspaceSheetController.askDestination = { _, _, _, _, answer in
        RunLoop.main.perform(inModes: [.common]) { answer(url) }
    }
    defer { ExportWorkspaceSheetController.askDestination = original }
    try uiSend(save, "\(tag) Export…")
    do { try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 60) } catch {
        throw ProbeFailure(description: "\(tag) the sheet stays open after Export… (\(name))")
    }
    try require(FileManager.default.fileExists(atPath: url.path), "\(tag) \(name) was written")
    return url
}

/// Whether `path` and `url` name the same file, symlinks resolved.
private func efSamePath(_ path: String?, _ url: URL) -> Bool {
    guard let path else { return false }
    return URL(fileURLWithPath: path).resolvingSymlinksInPath().path
        == url.resolvingSymlinksInPath().path
}

/// The editor's export notice segment.
private func efSegment(_ controller: EditorViewController) throws -> StatusSegment {
    try uiControl(controller.view, id: "status-export", as: StatusSegment.self)
}

/// Requires the notice segment empty and hidden, with no tooltip.
private func efSilent(_ controller: EditorViewController, _ step: String) throws {
    let segment = try efSegment(controller)
    try require(segment.text.isEmpty && segment.isHidden && segment.toolTip == nil,
                "\(step): the notice is empty and hidden: \"\(segment.text)\", hidden "
                + "\(segment.isHidden), tooltip \(segment.toolTip ?? "none")")
}

/// Requires the notice to name `url` with its size on disk and its path as the tooltip, then to
/// empty and hide within 20 s.
private func efNotice(_ controller: EditorViewController, wrote url: URL, _ step: String) throws {
    let segment = try efSegment(controller)
    let attributes = try? FileManager.default.attributesOfItem(atPath: url.path)
    let want = ((attributes?[.size] as? NSNumber)?.int64Value).map {
        "Exported \(url.lastPathComponent) · "
            + ByteCountFormatter.string(fromByteCount: $0, countStyle: .file)
    } ?? "Exported \(url.lastPathComponent)"
    try require(!segment.isHidden && segment.text == want && efSamePath(segment.toolTip, url),
                "\(step): the status bar reads \"\(want)\" with the path as its tooltip: "
                + "\"\(segment.text)\", hidden \(segment.isHidden), tooltip "
                + "\(segment.toolTip ?? "none")")
    do {
        try pumpUntil({ segment.text.isEmpty && segment.isHidden && segment.toolTip == nil },
                      seconds: 20)
    } catch {
        throw ProbeFailure(description: "\(step): the notice still reads \"\(segment.text)\" "
            + "after 20 s")
    }
}

/// How many non-comment lines of `app/Sources/<file>` hold `text`.
private func efSourceCount(_ file: String, _ text: String) throws -> Int {
    let sources = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("app/Sources")
    let source = try String(contentsOf: sources.appendingPathComponent(file), encoding: .utf8)
    return source.components(separatedBy: "\n")
        .filter { !$0.trimmingCharacters(in: .whitespaces).hasPrefix("//") }
        .reduce(0) { $0 + $1.components(separatedBy: text).count - 1 }
}

/// "export notice": the editor's status bar names a written export and its size for a few
/// seconds (Export As, Export Again, Quick Export), says nothing before any export or after a
/// Save As, and shows no alert. The PDF and PSD panels cannot run headless, so their callers are
/// checked in the source.
func verifyExportNotice() throws {
    let tag = "[export notice]"
    let files = FileManager.default
    try? files.removeItem(at: LastExport.url)
    defer { try? files.removeItem(at: LastExport.url) }
    let folder = directory.appendingPathComponent("export-notice-\(UUID().uuidString)",
                                                  isDirectory: true)
    try files.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? files.removeItem(at: folder) }
    let alerts = AutomationAlerts.recorded.count

    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    controller.view.layoutSubtreeIfNeeded()
    try efSilent(controller, "\(tag) (a) before any export")

    // (a) Save As writes the native file and says nothing in the status bar.
    var finished = false
    var failure: Error?
    document.save(to: folder.appendingPathComponent("notice.rz"),
                  ofType: ImageDocument.nativeTypeIdentifier, for: .saveAsOperation) {
        failure = $0
        finished = true
    }
    try pumpUntil({ finished })
    if let failure { throw failure }
    try efSilent(controller, "\(tag) (a) after Save As")

    // (b) Export As ▸ JPEG….
    let jpeg = try efExport(controller, { controller.presentExport(scope: .format(.jpeg)) },
                            into: folder, name: "notice.jpg", "\(tag) (b)")
    try efNotice(controller, wrote: jpeg, "\(tag) (b) Export As ▸ JPEG…")

    // (c) File ▸ Export Again, from the record (b) wrote.
    let again = try efExport(controller, { controller.exportAgain(nil) },
                             into: folder, name: "again.jpg", "\(tag) (c)")
    try efNotice(controller, wrote: again, "\(tag) (c) Export Again")

    // (d) Quick Export with a default preset writing into the folder. A pattern must hold
    // {name}, so the file is "<name>-quick-notice.png".
    let presetName = "Export Notice \(UUID().uuidString.prefix(8))"
    let previousDefault = try ExportPresetLibrary.defaultPresetName()
    try ExportPresetLibrary.save(ExportPreset(
        name: presetName, settings: ExportSettings.defaults(for: document, scope: .format(.png)),
        destination: folder.path, pattern: "{name}-quick-notice"))
    defer { try? ExportPresetLibrary.delete(name: presetName) }
    try ExportPresetLibrary.setDefault(name: presetName)
    defer { try? ExportPresetLibrary.setDefault(name: previousDefault) }
    controller.quickExport(nil)
    let quick = try files.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        .filter { $0.lastPathComponent.hasSuffix("-quick-notice.png") }
    guard quick.count == 1, let written = quick.first else {
        throw ProbeFailure(description: "\(tag) (d) Quick Export wrote \(quick.count) "
            + "-quick-notice.png files: \(uiAlerts())")
    }
    try efNotice(controller, wrote: written, "\(tag) (d) Quick Export")
    try require(AutomationAlerts.recorded.count == alerts, "\(tag) no alert: \(uiAlerts())")

    // (e) The PDF and PSD panels' writes and the sheet's tail call the notice.
    let callers = [("EditorViewController+Export.swift", 2), ("ImageDocument+PSDExport.swift", 1),
                   ("ExportWorkspaceSheetController.swift", 1)]
    for (file, least) in callers {
        let count = try efSourceCount(file, "showExportNotice(wrote: ")
        try require(count >= least, "\(tag) (e) \(file) calls showExportNotice(wrote:) \(count) "
                    + "times, not at least \(least)")
    }
    print("PASS: export notice — the status bar is empty and hidden before any export and after "
        + "Save As; Export As ▸ JPEG…, Export Again and Quick Export each show \"Exported <name> · "
        + "<size>\" with the path as its tooltip, gone within 20 s, with no alert; the PDF panel, "
        + "the PSD panel and the sheet's tail call the notice")
}

/// "export preview spinner": the Export sheet opens with an empty preview and a spinner centred
/// on it; the first preview hides the spinner, and a re-encode keeps the picture with no spinner.
func verifyExportPreviewSpinner() throws {
    let tag = "[export preview spinner]"
    let document = try fixture()
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try efPresented(controller, { controller.presentExport(scope: .format(.jpeg)) }, tag)
    defer { efClose(sheet) }
    let preview = try uiControl(sheet.view, id: "export.preview", as: NSImageView.self)
    let spinner = try uiControl(sheet.view, id: "export.previewSpinner", as: NSProgressIndicator.self)
    try require(preview.image == nil && !spinner.isHidden,
                "\(tag) at open the preview is empty with the spinner shown: image "
                + "\(preview.image != nil), spinner hidden \(spinner.isHidden)")
    sheet.view.layoutSubtreeIfNeeded()
    let well = preview.convert(preview.bounds, to: sheet.view)
    let turn = spinner.convert(spinner.bounds, to: sheet.view)
    try require(abs(well.midX - turn.midX) <= 1 && abs(well.midY - turn.midY) <= 1,
                "\(tag) the spinner (\(turn)) is centred on the preview (\(well))")
    _ = try efEncoded(sheet, tag)
    guard let first = preview.image else {
        throw ProbeFailure(description: "\(tag) Export… is enabled with no preview")
    }
    try require(spinner.isHidden, "\(tag) the first preview hides the spinner")
    let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
    quality.stringValue = "50"
    try uiSend(quality, "\(tag) quality 50")
    let status = try uiControl(sheet.view, id: "export.status", as: NSTextField.self)
    try require(status.stringValue == "Encoding preview…" && preview.image === first
                    && spinner.isHidden,
                "\(tag) a re-encode keeps the picture with no spinner: status \"\(status.stringValue)\", "
                + "picture kept \(preview.image === first), spinner hidden \(spinner.isHidden)")
    print("PASS: export preview spinner — the sheet opens with an empty preview and the spinner "
        + "centred on it; the first preview hides it; quality 50 re-encodes under the kept picture "
        + "with no spinner")
}

/// "export proposed names": Export… asks for `<name>-export.<the format's own extension>` (".jpg"
/// for JPEG) in the format's own type.
func verifyExportProposedNames() throws {
    let tag = "[export proposed names]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    var wrong: [String] = []
    for format in [ExportFormat.jpeg, .png, .webp, .gif, .tiff] {
        let what = "\(tag) \(format.menuName)"
        let sheet = try efOpen(controller, { controller.presentExport(scope: .format(format)) }, what)
        defer { efClose(sheet) }
        let save = try efEncoded(sheet, what)
        var asked: [(type: UTType, name: String)] = []
        let original = ExportWorkspaceSheetController.askDestination
        ExportWorkspaceSheetController.askDestination = { _, type, _, name, answer in
            asked.append((type, name))
            RunLoop.main.perform(inModes: [.common]) { answer(nil) }
        }
        defer { ExportWorkspaceSheetController.askDestination = original }
        try uiSend(save, "\(what) Export…")
        try? pumpUntil({ !asked.isEmpty }, seconds: 30)
        let want = ExportNaming.baseName(of: document) + "-export." + format.fileExtension
        if asked.count != 1 || asked.first?.type != format.utType || asked.first?.name != want {
            wrong.append("\(format.menuName): \(asked.map { "\($0.type.identifier) \($0.name)" }) "
                         + "for \(format.utType.identifier) \(want)")
        }
    }
    try require(wrong.isEmpty, "\(tag) " + wrong.joined(separator: "; "))
    print("PASS: export proposed names — JPEG, PNG, WebP, GIF and TIFF each propose "
        + "<name>-export.<the format's own extension> (.jpg for JPEG) in their own type")
}
