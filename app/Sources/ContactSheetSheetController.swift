import AppKit

/// File ▸ Contact Sheet… — compose this document's items, the open documents
/// or chosen files into a grid, as a new document or straight to a file
/// through an 11A preset.
///
/// The sheet chooses the source, the layout and the destination; `ImageDocument
/// .contactSheet` (layer items) and `ContactSheet.fromSources` (Open documents,
/// Files…) do the work, so the sheet, MCP and a replayed Action share one path
/// and one set of refusals.
final class ContactSheetSheetController: NSViewController {
    /// The Items tags past the layer items, whose tag is their index in
    /// `LayerExportItems.allCases`.
    static let openDocumentsTag = 100
    static let filesTag = 101
    /// The Preset pop-up's one, disabled item when the library holds no preset.
    static let noPresetsTitle = "No export presets saved yet."
    /// Output's "Export through a preset" tooltip while it is disabled.
    static let noPresetsTip = "Save a preset with Save Preset… in the Export window "
        + "(File ▸ Export As) to export through it."

    private weak var document: ImageDocument?
    private let itemsPopup = NSPopUpButton()
    private let orderPopup = NSPopUpButton()
    private let columnsField = NSTextField()
    private let cellWidthField = NSTextField()
    private let cellHeightField = NSTextField()
    private let gutterField = NSTextField()
    private let captionField = NSTextField()
    private let backgroundField = NSTextField()
    private let captionBox = NSButton(
        checkboxWithTitle: "Caption each cell with its name", target: nil, action: nil)
    private let outputPopup = NSPopUpButton()
    private let presetPopup = NSPopUpButton()
    private let summary = NSTextField(wrappingLabelWithString: "")
    private let message = NSTextField(wrappingLabelWithString: "")
    private var presets: [ExportPreset] = []
    /// The committed Items choice; Cancel in the Files… panel restores it.
    private var sourceTag: Int
    /// Files…'s cells (folders expanded) and how many of a folder's files were left out.
    private var files: [URL] = []
    private var leftOut = 0

    init(document: ImageDocument) throws {
        guard document.doc != nil else {
            throw DoctoredCoreError(message: "No image loaded.")
        }
        self.document = document
        sourceTag = LayerExportItems.allCases.firstIndex(of: .all) ?? 0
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ContactSheetSheetController does not support NSCoder")
    }

    override func loadView() {
        for (index, item) in LayerExportItems.allCases.enumerated() {
            itemsPopup.addItem(withTitle: item.displayName)
            itemsPopup.lastItem?.tag = index
        }
        itemsPopup.menu?.addItem(.separator())
        for (title, tag) in [("Open documents", Self.openDocumentsTag), ("Files…", Self.filesTag)] {
            itemsPopup.addItem(withTitle: title)
            itemsPopup.lastItem?.tag = tag
        }
        itemsPopup.selectItem(withTag: sourceTag)
        orderPopup.addItems(withTitles: ContactSheetOrder.allCases.map(\.displayName))
        orderPopup.toolTip = "Panel order puts the top layer first, as the Layers panel lists "
            + "them; Stack order puts the bottom layer first, which is name order for a folder "
            + "loaded with Load Files into Stack."
        outputPopup.addItems(withTitles: ["New document", "Export through a preset"])
        // The library decides which Output and Preset items are enabled (`reloadPresets`).
        outputPopup.autoenablesItems = false
        presetPopup.autoenablesItems = false
        for popup in [itemsPopup, orderPopup, outputPopup, presetPopup] {
            popup.widthAnchor.constraint(equalToConstant: 200).isActive = true
            popup.target = self
            popup.action = #selector(controlChanged(_:))
        }
        // Items has its own action: only choosing Files… opens a panel, and
        // every field also sends `controlChanged` when its edit ends.
        itemsPopup.action = #selector(itemsChanged(_:))
        itemsPopup.setAccessibilityIdentifier("contact-sheet.items")
        orderPopup.setAccessibilityIdentifier("contact-sheet.order")
        outputPopup.setAccessibilityIdentifier("contact-sheet.output")
        presetPopup.setAccessibilityIdentifier("contact-sheet.preset")

        let defaults = ContactSheetLayout.defaults
        for (field, value, identifier) in [
            (columnsField, "\(defaults.columns)", "columns"),
            (cellWidthField, "\(defaults.cellWidth)", "cell-width"),
            (cellHeightField, "\(defaults.cellHeight)", "cell-height"),
            (gutterField, "\(defaults.gutter)", "gutter"),
            (captionField, "\(defaults.captionHeight)", "caption-height"),
        ] {
            DSField.style(field)
            field.stringValue = value
            field.widthAnchor.constraint(equalToConstant: 72).isActive = true
            field.target = self
            field.action = #selector(controlChanged(_:))
            // A field made in code sends its action only on Return, which is
            // Build Sheet's key here, so the summary would keep the old size
            // until a pop-up changed: send it when the edit ends (Tab, a click).
            field.cell?.sendsActionOnEndEditing = true
            field.setAccessibilityIdentifier("contact-sheet.\(identifier)")
        }
        DSField.style(backgroundField)
        backgroundField.stringValue = defaults.background
        backgroundField.widthAnchor.constraint(equalToConstant: 110).isActive = true
        backgroundField.target = self
        backgroundField.action = #selector(controlChanged(_:))
        backgroundField.cell?.sendsActionOnEndEditing = true
        backgroundField.setAccessibilityIdentifier("contact-sheet.background")
        captionBox.font = DS.sans(12)
        captionBox.state = .on
        captionBox.target = self
        captionBox.action = #selector(controlChanged(_:))

        for label in [summary, message] {
            label.font = DS.sans(11)
            label.textColor = DS.textMuted
            label.preferredMaxLayoutWidth = 380
        }

        let grid = NSStackView(views: [row("Columns", columnsField),
                                       row("Cell width", cellWidthField),
                                       row("Cell height", cellHeightField)])
        grid.spacing = 12
        let spacing = NSStackView(views: [row("Gutter", gutterField),
                                          row("Caption strip", captionField),
                                          row("Background", backgroundField)])
        spacing.spacing = 12

        let content = NSStackView(views: [
            row("Items", itemsPopup), row("Order", orderPopup), grid, spacing, captionBox,
            row("Output", outputPopup), row("Preset", presetPopup), summary, message,
        ])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 10

        let build = StickerButton(title: "Build Sheet", style: .primary,
                                  target: self, action: #selector(buildClicked(_:)))
        build.setAccessibilityIdentifier("contact-sheet.run")
        view = makeSheetView(
            title: "Contact Sheet",
            hint: "Cells are 8-bit sRGB and are never upscaled; a transparent item shows the "
                + "background colour. The sources are not changed.",
            content: content,
            buttonRow: makeButtonRow(
                cancel: sheetCancelButton(target: self, action: #selector(cancelClicked(_:))),
                apply: build),
            width: 540)
        reloadPresets()
        controlChanged(nil)
    }

    private func row(_ label: String, _ control: NSView) -> NSStackView {
        let row = NSStackView(views: [fieldLabel(label), control])
        row.orientation = .horizontal
        row.spacing = 8
        return row
    }

    /// The layer items Items names; nil for Open documents and Files….
    private var layerItems: LayerExportItems? {
        LayerExportItems.allCases.indices.contains(sourceTag)
            ? LayerExportItems.allCases[sourceTag] : nil
    }

    private var order: ContactSheetOrder {
        let index = orderPopup.indexOfSelectedItem
        return ContactSheetOrder.allCases.indices.contains(index)
            ? ContactSheetOrder.allCases[index] : .panel
    }

    private var layout: ContactSheetLayout {
        var layout = ContactSheetLayout.defaults
        layout.columns = Int(columnsField.stringValue) ?? layout.columns
        layout.cellWidth = Int(cellWidthField.stringValue) ?? layout.cellWidth
        layout.cellHeight = Int(cellHeightField.stringValue) ?? layout.cellHeight
        layout.gutter = Int(gutterField.stringValue) ?? layout.gutter
        layout.captionHeight = Int(captionField.stringValue) ?? layout.captionHeight
        layout.captions = captionBox.state == .on
        layout.background = backgroundField.stringValue
        return layout
    }

    /// The library's presets; with none (or an unreadable library) one disabled
    /// `noPresetsTitle` item, and Output's "Export through a preset" disabled
    /// with `noPresetsTip`, since there is nothing to export through.
    private func reloadPresets() {
        presetPopup.removeAllItems()
        do {
            presets = try ExportPresetLibrary.entries()
        } catch {
            presets = []
            message.stringValue = error.localizedDescription
        }
        if presets.isEmpty {
            presetPopup.addItem(withTitle: Self.noPresetsTitle)
            presetPopup.lastItem?.isEnabled = false
        } else {
            presetPopup.addItems(withTitles: presets.map(\.name))
        }
        let exportItem = outputPopup.item(at: 1)
        exportItem?.isEnabled = !presets.isEmpty
        exportItem?.toolTip = presets.isEmpty ? Self.noPresetsTip : nil
        if presets.isEmpty, outputPopup.indexOfSelectedItem == 1 { outputPopup.selectItem(at: 0) }
    }

    /// Items' own action. Files… opens the panel (again each time it is
    /// chosen); Cancel there, or a choice with no file a sheet opens, puts
    /// the previous choice back. Any other item is the new source.
    @objc private func itemsChanged(_ sender: Any?) {
        let tag = itemsPopup.selectedItem?.tag ?? sourceTag
        guard tag == Self.filesTag else {
            sourceTag = tag
            controlChanged(nil)
            return
        }
        // A demo run may have chosen ahead (`panel {ahead}`): no panel, whose sidebar would
        // show the person's own folders in a public video.
        if let folder = DemoDriver.takeChoiceAhead() {
            if !useFiles([folder]) { itemsPopup.selectItem(withTag: sourceTag) }
            return
        }
        let panel = NSOpenPanel()
        panel.title = ContactSheet.title
        panel.prompt = "Choose"
        panel.message = "Choose image files or folders. A folder adds its images in name order."
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.allowedContentTypes = ContactSheet.fileTypes
        if panel.runModal() != .OK || !useFiles(panel.urls) {
            itemsPopup.selectItem(withTag: sourceTag)
        }
    }

    /// The Files… panel's completion, and a probe's way in: `chosen` in name
    /// order, each folder replaced in place by its files in name order
    /// (`ContactSheet.expandingFolders`). With a file a sheet opens, Items
    /// shows Files…, the summary counts the cells and the files left out, and
    /// it returns true; with none, a message and a beep, Items and the stored
    /// files unchanged, and false.
    func useFiles(_ chosen: [URL]) -> Bool {
        let named = chosen.sorted {
            $0.lastPathComponent.localizedStandardCompare($1.lastPathComponent) == .orderedAscending
        }
        let expanded = ContactSheet.expandingFolders(named)
        guard !expanded.files.isEmpty else {
            message.stringValue = ContactSheet.noFilesRefusal
            NSSound.beep()
            return false
        }
        files = expanded.files
        leftOut = expanded.skipped.count
        sourceTag = Self.filesTag
        itemsPopup.selectItem(withTag: Self.filesTag)
        controlChanged(nil)
        return true
    }

    @objc private func controlChanged(_ sender: Any?) {
        presetPopup.isEnabled = outputPopup.indexOfSelectedItem == 1 && !presets.isEmpty
        orderPopup.isEnabled = layerItems != nil
        guard let document else { return }
        let count: Int
        switch sourceTag {
        case Self.openDocumentsTag: count = ContactSheet.openDocuments().count
        case Self.filesTag: count = files.count
        default: count = layerItems.map { LayerExport.items(document, $0).count } ?? 0
        }
        let tail = sourceTag == Self.filesTag && leftOut > 0 ? " · \(leftOut) left out" : ""
        let cells = "\(count) cell\(count == 1 ? "" : "s")"
        // The CORE owns the geometry; ask it so the readout and the sheet
        // cannot disagree, and show its refusal when the layout is impossible.
        do {
            let (w, h, rows) = try RasterExport.contactSheetSize(request: layout.requestJSON,
                                                                 count: count)
            summary.stringValue = "\(cells) · \(rows) row\(rows == 1 ? "" : "s") · \(w)×\(h) px"
                + tail
            message.stringValue = ""
        } catch {
            summary.stringValue = cells + tail
            message.stringValue = error.localizedDescription
        }
    }

    @objc private func buildClicked(_ sender: Any?) {
        guard let document else {
            NSSound.beep()
            return
        }
        var output = ContactSheetOutput.document
        if outputPopup.indexOfSelectedItem == 1 {
            let index = presetPopup.indexOfSelectedItem
            guard presets.indices.contains(index) else {
                message.stringValue = "Choose an export preset, or output a new document."
                NSSound.beep()
                return
            }
            let preset = presets[index]
            let settings: ExportSettings
            do { settings = try preset.resolvedSettings() } catch {
                message.stringValue = error.localizedDescription
                NSSound.beep()
                return
            }
            output = .export(settings: settings, destination: preset.destination,
                             pattern: preset.pattern, preset: preset.name)
        }
        do {
            let outcome: ContactSheetOutcome
            switch sourceTag {
            case Self.openDocumentsTag:
                let documents = ContactSheet.openDocuments()
                if let refusal = ContactSheet.pendingSessionRefusal(documents) {
                    throw DoctoredCoreError(message: refusal)
                }
                outcome = try ContactSheet.fromSources(.documents(documents), layout: layout,
                                                       output: output)
            case Self.filesTag:
                outcome = try ContactSheet.fromSources(.files(files), layout: layout,
                                                       output: output)
            default:
                outcome = try document.contactSheet(items: layerItems ?? .all, order: order,
                                                    layout: layout, output: output)
            }
            dismiss(self)
            if let url = outcome.url {
                let cells = "\(outcome.cells) cell\(outcome.cells == 1 ? "" : "s")"
                document.presentExportNotice(
                    "Wrote \(url.path)\n\(cells) · \(outcome.width)×\(outcome.height) px")
            }
        } catch is JobCancelled {
            // Cancel in the progress panel: the dialog stays up as it was.
            message.stringValue = ""
        } catch {
            message.stringValue = error.localizedDescription
            NSSound.beep()
        }
    }

    @objc private func cancelClicked(_ sender: Any?) { dismiss(self) }
}
