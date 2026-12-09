import AppKit

/// File ▸ Export As, File ▸ Export Again and File ▸ Quick <format> Export. All
/// are pure deliveries: they read the captured immutable document and its warm
/// projection and write a file, and none touches undo, the dirty flag, the
/// history or the archive. A successful export shows no dialog; only an error
/// or a refusal does. It names the file it wrote and its size in the status
/// bar for `exportNoticeSeconds` (`showExportNotice`); Save does not, and the
/// MCP export tools answer with the path instead.
extension EditorViewController {
    /// How long the status bar names a written export.
    static let exportNoticeSeconds: TimeInterval = 5

    /// "Exported <name> · <size>" in the status bar, the path as its tooltip, for
    /// `exportNoticeSeconds`; a later export restarts the time. The size is the file's on disk,
    /// left out when it cannot be read.
    func showExportNotice(wrote url: URL) {
        let attributes = try? FileManager.default.attributesOfItem(atPath: url.path)
        if let size = (attributes?[.size] as? NSNumber)?.int64Value {
            statusNotice.text = "Exported \(url.lastPathComponent) · "
                + ByteCountFormatter.string(fromByteCount: size, countStyle: .file)
        } else {
            statusNotice.text = "Exported \(url.lastPathComponent)"
        }
        statusNotice.toolTip = url.path
        NSObject.cancelPreviousPerformRequests(
            withTarget: self, selector: #selector(clearExportNotice), object: nil)
        perform(#selector(clearExportNotice), with: nil, afterDelay: Self.exportNoticeSeconds)
    }

    /// Ends the export notice: the segment empties and hides.
    @objc private func clearExportNotice() {
        statusNotice.text = ""
        statusNotice.toolTip = nil
    }

    /// File ▸ Export As ▸ JPEG… … TIFF… and Other… — the export workspace
    /// sheet, scoped by the menu item's tag (`ExportScope(menuTag:)`). The
    /// command palette sends the menu item too; a nil or non-menu sender is
    /// Other….
    @IBAction func showExportWorkspace(_ sender: Any?) {
        presentExport(scope: ExportScope(menuTag: (sender as? NSMenuItem)?.tag ?? 0))
    }

    /// The export workspace sheet scoped to `scope`, starting from `initial`
    /// (the scope's defaults when nil). A `folder` makes it Export Again's
    /// sheet: Export writes straight into that folder.
    func presentExport(scope: ExportScope, initial: ExportSettings? = nil, folder: URL? = nil) {
        guard let document else {
            NSSound.beep()
            return
        }
        guard document.commitPendingCanvasSessions() else { return }
        do {
            presentAsSheet(try ExportWorkspaceSheetController(
                document: document, scope: scope, initial: initial, folder: folder))
        } catch {
            NSApp.presentError(error)
        }
    }

    /// File ▸ Export Again (<format>) — the last Export As export (`LastExport`)
    /// reopened with its options: a raster format's sheet prefilled and writing
    /// into the recorded folder, or the PSD or PDF panel starting from its
    /// choices in that folder. No record beeps.
    @IBAction func exportAgain(_ sender: Any?) {
        guard let document, let last = LastExport.load() else {
            NSSound.beep()
            return
        }
        switch last.kind {
        case .raster(let recorded):
            let (scope, settings) = ExportSettings.repeating(recorded, for: document)
            presentExport(scope: scope, initial: settings, folder: last.folderURL)
        case .psd:
            document.presentPSDExport(repeating: last)
        case .pdf:
            presentPDFExport(repeating: last)
        }
    }

    /// File ▸ Export Again's validation: hidden with no record, titled with its
    /// format with one, and enabled exactly when the item it repeats is, asked
    /// of that item's own validation through a proxy carrying its action and tag.
    func validateExportAgainItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        let record = LastExport.load()
        if let menuItem = item as? NSMenuItem {
            menuItem.isHidden = record == nil
            if let record { menuItem.title = record.menuTitle }
        }
        guard let record, let document else { return false }
        let proxy = NSMenuItem(title: "", action: nil, keyEquivalent: "")
        switch record.kind {
        case .raster(let recorded):
            proxy.action = #selector(showExportWorkspace(_:))
            proxy.tag = ExportScope(containing: recorded.format).menuTag
            return validateUserInterfaceItem(proxy)
        case .psd:
            proxy.action = #selector(ImageDocument.exportPSD(_:))
            return document.validateUserInterfaceItem(proxy)
        case .pdf:
            proxy.action = #selector(exportAsPDF(_:))
            return validateUserInterfaceItem(proxy)
        }
    }

    /// File ▸ Quick <format> Export's validation: the item's title names the format
    /// the default preset writes (`quickExportMenuTitle`), and it needs an
    /// image.
    func validateQuickExportItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        (item as? NSMenuItem)?.title = ExportPresetLibrary.quickExportMenuTitle()
        return document?.doc != nil
    }

    /// File ▸ Quick <format> Export — the default preset and no dialog. With
    /// no default set it uses the built-in preset: a PNG named after the
    /// document, beside the document's file or in ~/Downloads
    /// (`QuickExportDefaults.swift`). A name that is already a file is never
    /// overwritten; the export lands beside it as `-2`, `-3`, ….
    @IBAction func quickExport(_ sender: Any?) {
        guard let document else {
            NSSound.beep()
            return
        }
        guard document.commitPendingCanvasSessions() else { return }
        do {
            let preset = try ExportPresetLibrary.quickExportPreset(for: document)
            let outcome = try document.quickExport(preset: preset, collision: .suffix)
            showExportNotice(wrote: outcome.url)
        } catch {
            NSApp.presentError(error)
        }
    }

    /// File ▸ Export Layers… — the per-item delivery sheet (Phase 11B).
    @IBAction func exportLayers(_ sender: Any?) {
        guard let document else {
            NSSound.beep()
            return
        }
        guard document.commitPendingCanvasSessions() else { return }
        do { presentAsSheet(try LayerExportSheetController(document: document)) }
        catch { NSApp.presentError(error) }
    }

    /// File ▸ Export As ▸ PDF… — one flattened page at the document's own
    /// print size (Phase 11D).
    @IBAction func exportAsPDF(_ sender: Any?) {
        presentPDFExport(repeating: nil)
    }

    /// The PDF save panel. Its accessory asks the page's depth and
    /// compression; every other setting is the document's current export
    /// preference, exactly as Quick Export's is. With a `.pdf` record (File ▸
    /// Export Again) the accessory starts from its options and the panel in its
    /// folder. A written PDF is recorded as the last export.
    func presentPDFExport(repeating last: LastExport?) {
        guard let document, document.doc != nil else {
            NSSound.beep()
            return
        }
        guard document.commitPendingCanvasSessions() else { return }
        do {
            let capture = try ExportCapture(document)
            let offersDepth = document.doc?.precision != nil
            var start = PDFExportOptions.defaults(for: document)
            var folder: URL?
            if let last, case .pdf(let recorded) = last.kind {
                start = recorded
                // A byte document's page is 8-bit; its accessory offers no depth.
                if !offersDepth { start.bitDepth = 8 }
                folder = last.folderURL
            }
            let accessory = PDFExportAccessoryController(defaults: start, offersDepth: offersDepth)
            let base = document.displayName ?? "Untitled"
            let panel = NSSavePanel()
            panel.allowedContentTypes = [.pdf]
            panel.nameFieldStringValue = (base as NSString).deletingPathExtension + ".pdf"
            panel.canCreateDirectories = true
            panel.accessoryView = accessory.view
            if let folder { panel.directoryURL = folder }
            let response = document.windowForSheet.map { window -> NSApplication.ModalResponse in
                var result: NSApplication.ModalResponse = .cancel
                panel.beginSheetModal(for: window) { result = $0; NSApp.stopModal() }
                NSApp.runModal(for: panel)
                return result
            } ?? panel.runModal()
            guard response == .OK, let url = panel.url else { return }
            let options = accessory.options
            try options.validate()
            var settings = ExportSettings.defaults(for: document)
            // A 16-bit page reduces nothing, so there is nothing to dither.
            if options.bitDepth == 16 { settings.dither = "none" }
            let (data, _) = try PDFExport.run(
                capture, settings: settings, options: options, title: base)
            // The panel already asked about an existing file.
            try PDFExport.write(data, to: url, overwrite: true)
            LastExport.record(.pdf(options), wrote: url)
            showExportNotice(wrote: url)
        } catch {
            NSApp.presentError(error)
        }
    }

    /// File ▸ Contact Sheet… — the grid sheet (Phase 11B).
    @IBAction func showContactSheet(_ sender: Any?) {
        guard let document else {
            NSSound.beep()
            return
        }
        guard document.commitPendingCanvasSessions() else { return }
        do { presentAsSheet(try ContactSheetSheetController(document: document)) }
        catch { NSApp.presentError(error) }
    }
}
