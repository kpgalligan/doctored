import AppKit

/// The Indexed Color sheet's settings as its controls show them, remembered for the app session
/// from the last Apply (`IndexedModeSheetController.lastSettings`, in memory only, as
/// `IndexedPalettes.previous` is). Names are the core's wire names.
struct IndexedModeSettings {
    var palette = "uniform"
    /// The Colors field's text while a counted palette (Uniform or Adaptive) is selected.
    var colors = "256"
    var forced = "none"
    var forcedTable = IndexedColorTable(colors: [[0, 0, 0], [255, 255, 255]], transparentIndex: nil)
    /// The table Custom's Table… last committed; nil until it does, and Custom then starts from
    /// `IndexedPalettes.previous`, else black and white.
    var customTable: IndexedColorTable?
    var transparency = true
    /// The matte's wire name; nil is None.
    var matte: String?
    var dither = "diffusion"
    var amount = "75"
    var preserveExact = false
    var preview = true
}

/// Image ▸ Mode ▸ Indexed Color… (#1 Indexed phases 1a to 3d): the dialog — Palette
/// (Exact, System (Mac OS), System (Windows), Web, Uniform, Adaptive (median cut), Custom… with its
/// Table… (`ColorTableSheetController`, `.custom`), Previous (the last conversion's palette,
/// `IndexedPalettes`, disabled when there is none); both sent to the core as `palette: "custom"`
/// with a `table`; each item carries its wire name as its represented object; the Local and Master
/// palettes are not listed, and `convert_mode` refuses them by name), Colors and Forced (Uniform and
/// Adaptive; since phase 3c Custom… with its Forced
/// Table…, sent as `forced_table`; Colors shows the table's count for Custom and Previous, and
/// returning to a counted palette restores the user's own value), Transparency, Matte (None,
/// Foreground Color, Background Color, White,
/// Black, 50% Gray, Netscape Gray, resolved to the document's codes), Dither (None, Diffusion
/// with Amount and Preserve Exact Colors, since phase 3c Pattern and Noise, disabled for Exact) and
/// Preview (`IndexedModePreview`: the canvas through the current settings; off and disabled when
/// the preview could not be made). The sheet opens on the last Apply's settings this session
/// (`lastSettings`; Uniform, 256, Diffusion 75 % at first); Cancel keeps none of its changes.
/// Apply asks the core's plan of a typed (8-bit Grayscale)
/// source first: a palette refusal beeps and shows its sentence here; the conversion, its
/// "Flatten layers?" question and its one undo step are `EditorViewController+IndexedMode.swift`'s.
final class IndexedModeSheetController: NSViewController {
    private weak var editor: EditorViewController?
    private weak var document: ImageDocument?
    /// The canvas preview, made by `convertToIndexedMode`; nil when it could not be made.
    private let preview: IndexedModePreview?

    /// The settings of the last Apply this session; nil before the first.
    static var lastSettings: IndexedModeSettings?

    /// The palettes in menu order, with their wire names (each item's represented object).
    private static let palettes: [(title: String, name: String)] = [
        ("Exact", "exact"), ("System (Mac OS)", "system_mac"), ("System (Windows)", "system_windows"),
        ("Web", "web"), ("Uniform", "uniform"), ("Adaptive (median cut)", "adaptive"),
        ("Custom…", "custom"), ("Previous", "previous"),
    ]
    private static let forcedColors: [(title: String, name: String)] = [
        ("None", "none"), ("Black and White", "black_white"), ("Primaries", "primaries"), ("Web", "web"),
        ("Custom…", "custom"),
    ]
    /// The dithers in menu order, with their wire names (phase 3c adds Pattern and Noise).
    private static let dithers: [(title: String, name: String)] = [
        ("None", "none"), ("Diffusion", "diffusion"), ("Pattern", "pattern"), ("Noise", "noise"),
    ]
    /// The mattes in menu order; nil is None, and the two colour wells resolve at Apply.
    private static let mattes: [(title: String, name: String?)] = [
        ("None", nil), ("Foreground Color", "foreground"), ("Background Color", "background"),
        ("White", "white"), ("Black", "black"), ("50% Gray", "gray50"), ("Netscape Gray", "netscape_gray"),
    ]

    private let palettePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let colorsField = NSTextField(string: "256")
    private let forcedPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let transparencyBox = NSButton(checkboxWithTitle: "Transparency", target: nil, action: nil)
    private let mattePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let ditherPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let amountField = NSTextField(string: "75")
    private let preserveBox = NSButton(checkboxWithTitle: "Preserve Exact Colors", target: nil, action: nil)
    private let previewBox = NSButton(checkboxWithTitle: "Preview", target: nil, action: nil)
    private let note = NSTextField(wrappingLabelWithString: "")
    private var applyButton: NSButton!
    private var tableButton: NSButton!
    private var forcedTableButton: NSButton!
    /// The Custom palette's table: the one Table… last committed, else Previous when there is
    /// one, else black and white (set from the restored settings in `loadView`).
    private var customTable = IndexedColorTable(colors: [[0, 0, 0], [255, 255, 255]], transparentIndex: nil)
    /// The table Custom's Table… committed (this sheet's or a remembered one); nil until it does.
    private var committedCustomTable: IndexedColorTable?
    /// Forced Custom's colours (phase 3c): black and white until the user edits them.
    private var forcedTable = IndexedColorTable(colors: [[0, 0, 0], [255, 255, 255]],
                                                transparentIndex: nil)
    /// The user's Colors while a counted palette was last selected (Custom and Previous overwrite
    /// the field with their table's count).
    private var countedColors = "256"
    private var wasCounted = true

    init(editor: EditorViewController, document: ImageDocument, preview: IndexedModePreview?) {
        self.editor = editor
        self.document = document
        self.preview = preview
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("IndexedModeSheetController does not support NSCoder")
    }

    override func loadView() {
        let popups: [(NSPopUpButton, [String], String)] = [
            (palettePopup, Self.palettes.map(\.title), "indexed-mode-palette"),
            (forcedPopup, Self.forcedColors.map(\.title), "indexed-mode-forced"),
            (mattePopup, Self.mattes.map(\.title), "indexed-mode-matte"),
            (ditherPopup, Self.dithers.map(\.title), "indexed-mode-dither"),
        ]
        for (popup, titles, identifier) in popups {
            popup.addItems(withTitles: titles)
            popup.font = DS.sans(13)
            popup.target = self
            popup.action = #selector(optionsChanged(_:))
            popup.setAccessibilityIdentifier(identifier)
        }
        for (index, palette) in Self.palettes.enumerated() {
            palettePopup.item(at: index)?.representedObject = palette.name
        }
        palettePopup.autoenablesItems = false
        paletteItem("previous")?.isEnabled = IndexedPalettes.previous != nil
        tableButton = NSButton(title: "Table…", target: self, action: #selector(tableClicked(_:)))
        tableButton.setAccessibilityIdentifier("indexed-mode-table")
        forcedTableButton = NSButton(title: "Forced Table…", target: self,
                                     action: #selector(forcedTableClicked(_:)))
        forcedTableButton.setAccessibilityIdentifier("indexed-mode-forced-table")
        ditherPopup.autoenablesItems = false
        for (field, identifier) in [(colorsField, "indexed-mode-colors"), (amountField, "indexed-mode-amount")] {
            field.font = DS.sans(13)
            field.alignment = .right
            field.widthAnchor.constraint(equalToConstant: 64).isActive = true
            field.target = self
            field.action = #selector(optionsChanged(_:))
            field.delegate = self
            field.setAccessibilityIdentifier(identifier)
            DSField.disableTextAssistance(field)
        }
        for box in [transparencyBox, preserveBox] {
            box.font = DS.sans(13)
            box.target = self
            box.action = #selector(optionsChanged(_:))
        }
        transparencyBox.setAccessibilityIdentifier("indexed-mode-transparency")
        preserveBox.setAccessibilityIdentifier("indexed-mode-preserve")
        previewBox.font = DS.sans(13)
        previewBox.target = self
        previewBox.action = #selector(previewToggled(_:))
        previewBox.setAccessibilityIdentifier("indexed-mode-preview")
        restore(Self.lastSettings ?? IndexedModeSettings())
        note.font = DS.sans(12)
        note.textColor = DS.textMuted
        note.preferredMaxLayoutWidth = sheetWidth - sheetInset * 2
        note.setAccessibilityIdentifier("indexed-mode-note")

        let amountRow = NSStackView(views: [amountField, fieldLabel("%")])
        amountRow.spacing = 4
        let paletteRow = NSStackView(views: [palettePopup, tableButton])
        paletteRow.spacing = 8
        let forcedRow = NSStackView(views: [forcedPopup, forcedTableButton])
        forcedRow.spacing = 8
        let grid = NSGridView(views: [
            [fieldLabel("Palette:"), paletteRow],
            [fieldLabel("Colors:"), colorsField],
            [fieldLabel("Forced:"), forcedRow],
            [NSGridCell.emptyContentView, transparencyBox],
            [fieldLabel("Matte:"), mattePopup],
            [fieldLabel("Dither:"), ditherPopup],
            [fieldLabel("Amount:"), amountRow],
            [NSGridCell.emptyContentView, preserveBox],
            [NSGridCell.emptyContentView, previewBox],
        ])
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 106
        let content = NSStackView(views: [grid, note])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 12

        let cancelButton = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        cancelButton.setAccessibilityIdentifier("indexed-mode-cancel")
        applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        applyButton.setAccessibilityIdentifier("indexed-mode-apply")
        syncControls()
        view = makeSheetView(
            title: "Indexed Color",
            hint: "Converts the image to one layer of at most 256 palette colours. The palette, "
                + "its transparent index and every pixel's index are kept in the document.",
            content: content,
            buttonRow: makeButtonRow(cancel: cancelButton, apply: applyButton,
                                     leading: [sheetFootnote("one undo step")]))
        refreshPreview()
    }

    /// Sets every control from `settings` (before `syncControls`): Previous with no previous
    /// palette selects Uniform, and the Colors text becomes the counted value.
    private func restore(_ settings: IndexedModeSettings) {
        let palette = settings.palette == "previous" && IndexedPalettes.previous == nil
            ? "uniform" : settings.palette
        if let item = paletteItem(palette) ?? paletteItem("uniform") { palettePopup.select(item) }
        colorsField.stringValue = settings.colors
        countedColors = settings.colors
        wasCounted = true
        forcedPopup.selectItem(at: Self.forcedColors.firstIndex { $0.name == settings.forced } ?? 0)
        forcedTable = settings.forcedTable
        committedCustomTable = settings.customTable
        customTable = settings.customTable ?? IndexedPalettes.previous
            ?? IndexedColorTable(colors: [[0, 0, 0], [255, 255, 255]], transparentIndex: nil)
        transparencyBox.state = settings.transparency ? .on : .off
        mattePopup.selectItem(at: Self.mattes.firstIndex { $0.name == settings.matte } ?? 0)
        ditherPopup.selectItem(at: Self.dithers.firstIndex { $0.name == settings.dither } ?? 1)
        amountField.stringValue = settings.amount
        preserveBox.state = settings.preserveExact ? .on : .off
        previewBox.isEnabled = preview != nil
        previewBox.state = preview != nil && settings.preview ? .on : .off
    }

    /// The settings the controls show, as the next sheet restores them.
    private var currentSettings: IndexedModeSettings {
        IndexedModeSettings(
            palette: paletteName, colors: counted ? colorsField.stringValue : countedColors,
            forced: forcedName, forcedTable: forcedTable, customTable: committedCustomTable,
            transparency: transparencyBox.state == .on, matte: matteName, dither: ditherName,
            amount: amountField.stringValue, preserveExact: preserveBox.state == .on,
            // With no preview to show, the box is disabled and keeps the remembered choice.
            preview: preview == nil ? (Self.lastSettings ?? IndexedModeSettings()).preview
                : previewBox.state == .on)
    }

    /// The palette item whose represented object is `name`.
    private func paletteItem(_ name: String) -> NSMenuItem? {
        palettePopup.itemArray.first { $0.representedObject as? String == name }
    }

    private var paletteName: String {
        palettePopup.selectedItem?.representedObject as? String ?? "uniform"
    }

    private var matteName: String? {
        let index = mattePopup.indexOfSelectedItem
        return Self.mattes.indices.contains(index) ? Self.mattes[index].name : nil
    }

    private var ditherName: String {
        let index = ditherPopup.indexOfSelectedItem
        return Self.dithers.indices.contains(index) ? Self.dithers[index].name : "diffusion"
    }

    private var diffusion: Bool { ditherName == "diffusion" }

    private var forcedName: String {
        let index = forcedPopup.indexOfSelectedItem
        return Self.forcedColors.indices.contains(index) ? Self.forcedColors[index].name : "none"
    }

    /// The palettes that take Colors and Forced: Uniform and Adaptive.
    private var counted: Bool { ["uniform", "adaptive"].contains(paletteName) }

    /// The table Custom or Previous sends; nil for every other palette.
    private var tableColors: [[UInt8]]? {
        switch paletteName {
        case "custom": return customTable.colors
        case "previous": return IndexedPalettes.previous?.colors
        default: return nil
        }
    }

    private func syncControls() {
        if wasCounted && !counted { countedColors = colorsField.stringValue }
        if !wasCounted && counted { colorsField.stringValue = countedColors }
        wasCounted = counted
        colorsField.isEnabled = counted
        forcedPopup.isEnabled = counted
        if !counted { forcedPopup.selectItem(at: 0) }
        tableButton.isEnabled = paletteName == "custom"
        forcedTableButton.isEnabled = counted && forcedName == "custom"
        if let colors = tableColors { colorsField.stringValue = "\(colors.count)" }
        // Exact gives every pixel its own entry, so the ordered dithers do not apply to it.
        let ordered = paletteName != "exact"
        for (index, dither) in Self.dithers.enumerated() where ["pattern", "noise"].contains(dither.name) {
            ditherPopup.item(at: index)?.isEnabled = ordered
        }
        if !ordered, ["pattern", "noise"].contains(ditherName) {
            ditherPopup.selectItem(at: Self.dithers.firstIndex { $0.name == "none" } ?? 0)
        }
        amountField.isEnabled = diffusion
        preserveBox.isEnabled = diffusion
        note.stringValue = "Adaptive builds the palette from the image's own colours, and Exact "
            + "keeps every colour when the image holds 256 or fewer. Uniform, Web and the System "
            + "palettes are fixed tables; Custom maps each pixel to its nearest table entry, and "
            + "Previous reuses the last conversion's palette. Diffusion spreads each pixel's error "
            + "to its neighbours to hide banding; Pattern and Noise are ordered dithers. The Local "
            + "and Master palettes are not offered: use Adaptive."
    }

    /// The matte's 8-bit codes in the document's space: the named greys as they are, Foreground
    /// and Background through the document's colour space; nil for None.
    private func matteCodes() -> [Int]? {
        let index = mattePopup.indexOfSelectedItem
        guard Self.mattes.indices.contains(index), let name = Self.mattes[index].name else { return nil }
        if let codes = IndexedDocument.mattes[name] { return codes }
        guard let editor, let doc = document?.doc else { return nil }
        let color = name == "foreground" ? editor.paintColor : editor.backgroundColor
        let space = NSColorSpace(cgColorSpace: doc.colorSpace) ?? .sRGB
        let converted = color.usingColorSpace(space) ?? color.usingColorSpace(.sRGB) ?? color
        let code = { (value: CGFloat) in Int((min(max(value, 0), 1) * 255).rounded()) }
        if converted.numberOfComponents < 3 {
            let white = code(converted.whiteComponent)
            return [white, white, white]
        }
        return [code(converted.redComponent), code(converted.greenComponent), code(converted.blueComponent)]
    }

    /// The core's options for the current settings (`indexed_convert`), without Flatten.
    private func coreOptions() -> [String: Any] {
        var options: [String: Any] = [
            "palette": paletteName, "transparency": transparencyBox.state == .on,
            "dither": ditherName,
        ]
        if let colors = tableColors {
            options["palette"] = "custom"
            options["table"] = colors.map { $0.map { Int($0) } }
        }
        if counted {
            options["colors"] = min(max(colorsField.integerValue, 2), 256)
            options["forced"] = forcedName
            if forcedName == "custom" {
                options["forced_table"] = forcedTable.colors.map { $0.map { Int($0) } }
            }
        }
        if diffusion {
            options["amount"] = min(max(amountField.integerValue, 1), 100)
            options["preserve_exact"] = preserveBox.state == .on
        }
        if let matte = matteCodes() { options["matte"] = matte }
        return options
    }

    @objc private func optionsChanged(_ sender: Any?) {
        syncControls()
        refreshPreview()
    }

    @objc private func previewToggled(_ sender: Any?) {
        refreshPreview()
    }

    /// The canvas through the current settings while Preview is on; cleared while it is off.
    private func refreshPreview() {
        guard let preview else { return }
        preview.request(previewBox.state == .on ? coreOptions() : nil)
    }

    /// Custom's Table…: the Color Table dialog over the Custom palette (any 2…256 entries).
    @objc private func tableClicked(_ sender: Any?) {
        presentAsSheet(ColorTableSheetController(
            table: customTable, purpose: .custom,
            space: ColorTableSheetController.tableSpace(for: document?.doc), refusal: { _ in nil },
            commit: { [weak self] in self?.customTableChosen($0) }))
    }

    private func customTableChosen(_ table: IndexedColorTable) {
        customTable = table
        committedCustomTable = table
        syncControls()
        refreshPreview()
    }

    /// Forced Custom's Forced Table… (phase 3c): the Color Table dialog over the forced colours
    /// (any 2…256 entries), which lead the Uniform or Adaptive palette in order.
    @objc private func forcedTableClicked(_ sender: Any?) {
        presentAsSheet(ColorTableSheetController(
            table: forcedTable, purpose: .custom,
            space: ColorTableSheetController.tableSpace(for: document?.doc), refusal: { _ in nil },
            commit: { [weak self] in self?.forcedTableChosen($0) }))
    }

    private func forcedTableChosen(_ table: IndexedColorTable) {
        forcedTable = table
        syncControls()
        refreshPreview()
    }

    @objc private func applyClicked(_ sender: Any?) {
        guard let document, let editor, let doc = document.doc else { NSSound.beep(); return }
        let options = coreOptions()
        // A typed source is planned here, so a palette refusal stays in the sheet; a flatten the
        // conversion asks about itself.
        if doc.precision != nil {
            do {
                let plan = try CmykModeConversion.plan(source: doc, target: .indexed, profile: nil,
                                                       options: CmykConversionOptions(), indexed: options)
                if let refusal = plan["refusal"] as? String, plan["flatten_required"] as? Bool != true {
                    NSSound.beep()
                    note.stringValue = refusal
                    return
                }
            } catch {
                NSSound.beep()
                note.stringValue = error.localizedDescription
                return
            }
        }
        Self.lastSettings = currentSettings
        // Waits out a render already running, so its lease has left the registry before the
        // conversion admits; the picture stays on the canvas until the conversion has published.
        preview?.stop()
        dismiss(self)
        defer { preview?.end() }
        editor.commitIndexed(document: document, options: options, flatten: false)
    }

    @objc private func cancelClicked(_ sender: Any?) {
        preview?.end()
        dismiss(self)
    }
}

extension IndexedModeSheetController: NSTextFieldDelegate {
    /// Colors and Amount as they are typed: the preview only (Return still syncs the controls).
    func controlTextDidChange(_ obj: Notification) {
        refreshPreview()
    }
}
