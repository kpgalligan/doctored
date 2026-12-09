import AppKit

// The New Document card's Save Preset… (the nested `NewDocumentPresetSaveSheet`,
// `ExportPresetSaveSheet`'s shape; the window-title name is not part of a preset) and Delete Preset
// (enabled only on a listed preset, no confirmation) are the UI twins of `save_document_preset` and
// `delete_document_preset {name}`. Both are the Preset pop-up's last items, below a separator; each
// sends its own action and first puts the pop-up back on the chosen preset.

/// File ▸ New… — the modal card that collects a `NewDocumentRequest`.
///
/// A `ModalCardWindowController` rather than a document-modal sheet, for
/// `ActionParametersSheet`'s reason: there is no document to attach to yet.
///
/// It decides NOTHING about what is legal: every field goes through
/// `NewDocumentRequest`/`NewDocumentProfile`/`NewDocumentBackground`, so the
/// sheet, the MCP tool and a preset are refused by exactly the same
/// sentences. The depth popup offers 8, 16 and 32 bits/channel (float:
/// the 16-bit blank converted into float). Gray is simply not offered — it is
/// a refusal by name in the model, and a popup entry that always failed would
/// be a promise the core cannot keep.
final class NewDocumentSheetController: NSObject {
    private let nameField = NSTextField()
    private let widthField = NSTextField()
    private let heightField = NSTextField()
    private let resolutionField = NSTextField()
    private let unitPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let profilePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    /// RGB Color / CMYK Color (#1 phase 5).
    private let colorModePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    /// The installed CMYK profiles the CMYK profile popup lists after Working CMYK.
    private var cmykProfiles: [InstalledProfile] = []
    private let depthPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let backgroundPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let presetPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let pixelLabel = NSTextField(labelWithString: "")
    private let message = NSTextField(wrappingLabelWithString: "")
    private var modal: ModalCardWindowController?
    private var result: NewDocumentRequest?
    /// The presets the popup lists, in its own order, so a selection needs no
    /// name lookup.
    private var presets: [NewDocumentPreset] = []
    /// The listed preset the pop-up shows; nil = No Preset. Selection is by
    /// index from this, never by title.
    private var chosenPreset: String?
    private var brokenSection: BrokenLibraryFilesSection?
    private var deletePresetItem: NSMenuItem?
    /// The card's view controller, which Custom Colour… presents the Color Picker over.
    private var cardHost: ModalCardHost?

    private override init() {
        super.init()
    }

    /// Runs the card and answers the request, or nil when the user cancelled.
    static func run() -> NewDocumentRequest? {
        NewDocumentSheetController().present()
    }

    private func present() -> NewDocumentRequest? {
        DSField.style(nameField)
        nameField.placeholderString = "Untitled"
        nameField.widthAnchor.constraint(equalToConstant: 220).isActive = true

        for field in [widthField, heightField, resolutionField] {
            DSField.style(field)
            field.widthAnchor.constraint(equalToConstant: 90).isActive = true
            field.target = self
            field.action = #selector(fieldsChanged(_:))
        }
        widthField.stringValue = "8"
        heightField.stringValue = "10"
        resolutionField.stringValue = "300"

        for unit in NewDocumentUnit.allCases {
            unitPopup.addItem(withTitle: unit.displayName)
            unitPopup.lastItem?.tag = NewDocumentUnit.allCases.firstIndex(of: unit) ?? 0
        }
        unitPopup.selectItem(at: NewDocumentUnit.allCases.firstIndex(of: .inches) ?? 0)
        unitPopup.target = self
        unitPopup.action = #selector(fieldsChanged(_:))

        depthPopup.addItems(withTitles: ["8 bits/channel", "16 bits/channel", "32 bits/channel (float)"])
        depthPopup.setAccessibilityIdentifier("new-document-depth")
        for mode in NewDocumentColorMode.allCases { colorModePopup.addItem(withTitle: mode.displayName) }
        colorModePopup.target = self
        colorModePopup.action = #selector(colorModeChanged(_:))
        colorModePopup.setAccessibilityIdentifier("new-document-color-mode")
        fillProfiles()
        profilePopup.target = self
        profilePopup.action = #selector(profileChanged(_:))
        profilePopup.setAccessibilityIdentifier("new-document-profile")

        backgroundPopup.addItems(
            withTitles: ["Transparent", "White", "Black", "Custom Colour…"])
        backgroundPopup.target = self
        backgroundPopup.action = #selector(backgroundChanged(_:))
        backgroundPopup.setAccessibilityIdentifier("new-document-background")

        presetPopup.target = self
        presetPopup.action = #selector(presetChanged(_:))
        presetPopup.autoenablesItems = false
        presetPopup.setAccessibilityIdentifier("new-document-preset-popup")

        pixelLabel.font = DS.mono(11)
        pixelLabel.textColor = DS.textMuted
        message.font = DS.sans(11)
        message.textColor = DS.textMuted
        message.preferredMaxLayoutWidth = 360
        message.setAccessibilityIdentifier("new-document-message")
        // Shown only while it has something to say (`showMessage`).
        message.isHidden = true

        // The library's bad files, under the popup that lists its good ones.
        // Delete File is the UI twin of delete_document_preset {file}; there
        // is no repair outside RAW.
        let broken = BrokenLibraryFilesSection(
            title: "Files that are not presets:", identifierPrefix: "new-document-preset",
            delete: { try NewDocumentPresetLibrary.delete(file: $0) }, repair: nil,
            changed: { [weak self] in self?.reloadPresets() },
            report: { [weak self] in self?.showMessage($0) })
        brokenSection = broken
        let content = NSStackView(views: [
            row("Preset", presetPopup),
            broken.view,
            row("Name", nameField),
            row("Width", widthField, unitPopup),
            row("Height", heightField),
            row("Resolution", resolutionField, NSTextField(labelWithString: "ppi")),
            row("Color Mode", tip: "A CMYK document holds ink in its CMYK profile at 8 or 16 bits: "
                    + "white is bare paper.", colorModePopup),
            row("Profile", profilePopup),
            row("Depth", tip: "A 32-bit float document holds linear light: its background is the "
                    + "colour's value decoded through the profile's tone curve.", depthPopup),
            row("Background", backgroundPopup),
            pixelLabel,
            message,
        ])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 8
        refreshPixelLabel()
        reloadPresets()

        let cancel = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        let create = StickerButton(
            title: "Create", style: .primary, target: self, action: #selector(createClicked(_:)))
        create.setAccessibilityIdentifier("new-document-create")
        let host = ModalCardHost(card: makeSheetView(
            title: "New Document",
            hint: "Pixels never change with the resolution — only the print size does.",
            content: content, buttonRow: makeButtonRow(cancel: cancel, apply: create),
            width: 460))
        cardHost = host
        modal = ModalCardWindowController(title: "New Document", card: host.view)
        guard modal?.runModal() == .OK else { return nil }
        return result
    }

    /// The Preset popup and the broken-file section, from ONE listing: "No
    /// Preset", every listed name, a separator, then Save Preset… and Delete
    /// Preset, keeping `chosenPreset` when it is still listed. A library-level
    /// fault leaves the popup with no presets, hides the section and puts the
    /// sentence in the message line.
    private func reloadPresets() {
        var broken: [PreferenceLibraryBroken] = []
        do {
            let listing = try NewDocumentPresetLibrary.listing()
            presets = listing.entries.map(\.item)
            broken = listing.broken
            showMessage("")
        } catch {
            presets = []
            showMessage(error.localizedDescription)
        }
        presetPopup.removeAllItems()
        presetPopup.addItem(withTitle: "No Preset")
        for preset in presets { presetPopup.addItem(withTitle: preset.name) }
        presetPopup.menu?.addItem(.separator())
        // The UI twins of save_document_preset and delete_document_preset {name}.
        let save = NSMenuItem(title: "Save Preset…", action: #selector(savePresetClicked(_:)),
                              keyEquivalent: "")
        save.target = self
        save.setAccessibilityIdentifier("new-document-save-preset")
        presetPopup.menu?.addItem(save)
        let delete = NSMenuItem(title: "Delete Preset", action: #selector(deletePresetClicked(_:)),
                                keyEquivalent: "")
        delete.target = self
        delete.setAccessibilityIdentifier("new-document-delete-preset")
        presetPopup.menu?.addItem(delete)
        deletePresetItem = delete
        selectChosenPreset()
        if brokenSection?.update(broken) == true { modal?.refit() }
    }

    /// Puts the popup on `chosenPreset` by its index ("No Preset" when it
    /// names no listed preset, which clears it). Delete Preset acts on a
    /// LISTED preset only; "No Preset" has nothing to delete, and a broken
    /// file has its own Delete File.
    private func selectChosenPreset() {
        let index = chosenPreset.flatMap { name in presets.firstIndex { $0.name == name } }
        if index == nil { chosenPreset = nil }
        presetPopup.selectItem(at: (index ?? -1) + 1)
        deletePresetItem?.isEnabled = index != nil
    }

    /// A row label and its controls; `tip` goes on both.
    private func row(_ title: String, tip: String? = nil, _ views: NSView...) -> NSStackView {
        let label = NSTextField(labelWithString: title)
        label.font = DS.sans(12)
        label.alignment = .right
        label.widthAnchor.constraint(equalToConstant: 90).isActive = true
        if let tip {
            label.toolTip = tip
            for view in views { view.toolTip = tip }
        }
        let stack = NSStackView(views: [label] + views)
        stack.orientation = .horizontal
        stack.spacing = 8
        stack.alignment = .firstBaseline
        return stack
    }

    /// Every write of the card's message line: the label shows only while
    /// it has text, and the card refits when that changes.
    private func showMessage(_ text: String) {
        message.stringValue = text
        let hidden = text.isEmpty
        guard message.isHidden != hidden else { return }
        message.isHidden = hidden
        modal?.refit()
    }

    // MARK: - Live state

    private var unit: NewDocumentUnit {
        let tag = unitPopup.selectedItem?.tag ?? 0
        return NewDocumentUnit.allCases.indices.contains(tag)
            ? NewDocumentUnit.allCases[tag] : .px
    }

    /// Set only after the user picks a file or a colour; the popup's other
    /// entries answer from their own titles.
    private var chosenProfilePath: String?
    private var chosenColor: NewDocumentBackground?

    private var colorMode: NewDocumentColorMode {
        let modes = NewDocumentColorMode.allCases
        let index = colorModePopup.indexOfSelectedItem
        return modes.indices.contains(index) ? modes[index] : .rgb
    }

    /// The profile popup for the colour mode: sRGB, Display P3 and Profile File… for RGB;
    /// Working CMYK, the installed CMYK profiles and Profile File… for CMYK; Working Gray, the
    /// eight Gray spaces and Profile File… for Grayscale (#1 phase 1a).
    private func fillProfiles() {
        profilePopup.removeAllItems()
        switch colorMode {
        case .rgb:
            profilePopup.addItems(withTitles: ["sRGB", "Display P3", "Profile File…"])
        case .cmyk:
            cmykProfiles = InstalledProfiles.proofable.filter { $0.description.space == "cmyk" }
            profilePopup.addItem(withTitle: WorkingCMYK.popupTitle)
            profilePopup.addItems(withTitles: cmykProfiles.map(\.name))
            profilePopup.addItem(withTitle: "Profile File…")
        case .gray:
            profilePopup.addItem(withTitle: ColorSettings.workingTitle(ColorSettings.workingGray.displayName))
            profilePopup.addItems(withTitles: GrayWorkingSpace.allCases.map(\.displayName))
            profilePopup.addItem(withTitle: "Profile File…")
        case .lab:
            // #1 Lab phase 1: one profile, the core's Lab twin (D50).
            profilePopup.addItem(withTitle: "Lab Color (D50)")
        }
        chosenProfilePath = nil
        profilePopup.selectItem(at: 0)
        syncProfileTip()
        // A CMYK or Lab Color document is 8 or 16 bits.
        let noFloat = colorMode == .cmyk || colorMode == .lab
        depthPopup.item(at: 2)?.isHidden = noFloat
        if noFloat, depthPopup.indexOfSelectedItem == 2 { depthPopup.selectItem(at: 1) }
    }

    /// The profile popup's tooltip is its selected title, whole: a narrow popup
    /// cuts a long profile name.
    private func syncProfileTip() {
        profilePopup.toolTip = profilePopup.titleOfSelectedItem
    }

    private var isProfileFileRow: Bool {
        profilePopup.indexOfSelectedItem == profilePopup.numberOfItems - 1
    }

    private var profile: NewDocumentProfile {
        let index = profilePopup.indexOfSelectedItem
        if colorMode == .lab { return .lab }
        if isProfileFileRow {
            return chosenProfilePath.map { .file($0) }
                ?? (colorMode == .cmyk ? .workingCMYK : colorMode == .gray ? .workingGray : .srgb)
        }
        switch colorMode {
        case .rgb:
            return index == 1 ? .displayP3 : .srgb
        case .cmyk:
            return cmykProfiles.indices.contains(index - 1) ? .file(cmykProfiles[index - 1].url.path)
                : .workingCMYK
        case .gray:
            let spaces = GrayWorkingSpace.allCases
            return spaces.indices.contains(index - 1) ? .graySpace(spaces[index - 1]) : .workingGray
        case .lab:
            return .lab
        }
    }

    @objc private func colorModeChanged(_ sender: Any?) {
        fillProfiles()
        refreshPixelLabel()
    }

    private var background: NewDocumentBackground {
        switch backgroundPopup.indexOfSelectedItem {
        case 1: return .white
        case 2: return .black
        case 3: return chosenColor ?? .white
        default: return .transparent
        }
    }

    @objc private func fieldsChanged(_ sender: Any?) { refreshPixelLabel() }

    private func refreshPixelLabel() {
        guard let request = try? buildRequest() else {
            pixelLabel.stringValue = ""
            return
        }
        pixelLabel.stringValue = "\(request.width) × \(request.height) px"
        showMessage("")
    }

    @objc private func presetChanged(_ sender: Any?) {
        let index = presetPopup.indexOfSelectedItem - 1
        chosenPreset = presets.indices.contains(index) ? presets[index].name : nil
        deletePresetItem?.isEnabled = chosenPreset != nil
        guard presets.indices.contains(index) else { return }
        let preset = presets[index]
        unitPopup.selectItem(at: NewDocumentUnit.allCases.firstIndex(of: preset.unit) ?? 0)
        resolutionField.stringValue = PrintSize.ppiText(preset.request.ppi)
        widthField.stringValue = lengthText(preset.request.length(preset.request.width, in: preset.unit))
        heightField.stringValue = lengthText(preset.request.length(preset.request.height, in: preset.unit))
        colorModePopup.selectItem(at: NewDocumentColorMode.allCases.firstIndex(of: preset.request.colorMode) ?? 0)
        fillProfiles()
        depthPopup.selectItem(at: preset.request.depth == 32 ? 2 : preset.request.depth == 16 ? 1 : 0)
        switch preset.request.profile {
        case .srgb, .workingCMYK, .workingGray, .lab: profilePopup.selectItem(at: 0)
        case .displayP3: profilePopup.selectItem(at: 1)
        case let .graySpace(space):
            profilePopup.selectItem(at: (GrayWorkingSpace.allCases.firstIndex(of: space) ?? -1) + 1)
        case let .file(path):
            if let index = cmykProfiles.firstIndex(where: { $0.url.path == path }) {
                profilePopup.selectItem(at: index + 1)
            } else {
                chosenProfilePath = path
                profilePopup.selectItem(at: profilePopup.numberOfItems - 1)
            }
        }
        syncProfileTip()
        switch preset.request.background {
        case .transparent: backgroundPopup.selectItem(at: 0)
        case .white: backgroundPopup.selectItem(at: 1)
        case .black: backgroundPopup.selectItem(at: 2)
        case .color:
            setCustomBackground(preset.request.background)
            backgroundPopup.selectItem(at: 3)
        }
        refreshPixelLabel()
    }

    private func lengthText(_ value: Double) -> String {
        abs(value - value.rounded()) < 0.0001 ? String(Int(value.rounded())) : String(format: "%g", value)
    }

    @objc private func profileChanged(_ sender: Any?) {
        defer { syncProfileTip() }
        guard isProfileFileRow, colorMode != .lab else {
            refreshPixelLabel()
            return
        }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.init(filenameExtension: "icc"), .init(filenameExtension: "icm")]
            .compactMap { $0 }
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let url = panel.url else {
            profilePopup.selectItem(at: 0)
            return
        }
        // The MODEL decides: a Gray or CMYK profile is refused by name here
        // exactly as it is for the MCP tool.
        do {
            switch colorMode {
            case .cmyk: _ = try NewDocumentProfile.cmyk(name: url.path)
            case .gray: _ = try NewDocumentProfile.gray(name: url.path)
            case .rgb: _ = try NewDocumentProfile(name: url.path)
            case .lab: _ = try NewDocumentProfile.lab(name: url.path)
            }
            chosenProfilePath = url.path
            profilePopup.lastItem?.title = url.lastPathComponent
            showMessage("")
        } catch {
            profilePopup.selectItem(at: 0)
            showMessage(error.localizedDescription)
        }
        refreshPixelLabel()
    }

    /// Custom Colour… presents the app's Color Picker as a sheet on the card, starting from the
    /// chosen colour (white before one); OK with a changed colour sets it once. Cancel, or OK
    /// with no change, leaves the item selected with the colour it had.
    @objc private func backgroundChanged(_ sender: Any?) {
        guard backgroundPopup.indexOfSelectedItem == 3 else {
            refreshPixelLabel()
            return
        }
        guard let host = cardHost else {
            NSSound.beep()
            return
        }
        var start = NSColor.white
        if case let .color(r, g, b)? = chosenColor {
            start = NSColor(srgbRed: CGFloat(r) / 255, green: CGFloat(g) / 255,
                            blue: CGFloat(b) / 255, alpha: 1)
        }
        host.presentAsSheet(ColorPickerSheetController(
            title: "Color Picker (Background Color)", color: start, intensity: nil, cmyk: nil,
            onCommit: { [weak self] picked, _ in self?.backgroundPicked(picked) },
            onSystemColors: nil))
    }

    /// The picker's colour as sRGB bytes, the background's own precision.
    private func backgroundPicked(_ color: NSColor) {
        guard let rgb = color.usingColorSpace(.sRGB) else { return }
        let byte = { (value: CGFloat) in UInt8(max(0, min(255, (value * 255).rounded()))) }
        setCustomBackground(.color(byte(rgb.redComponent), byte(rgb.greenComponent),
                                   byte(rgb.blueComponent)))
    }

    /// Every write of the custom colour: the Background popup's item 3 names it.
    private func setCustomBackground(_ background: NewDocumentBackground) {
        chosenColor = background
        backgroundPopup.item(at: 3)?.title = background.name
    }

    // MARK: - Preset library

    /// Save Preset… — the fields as they stand, under a name the nested card
    /// asks for. The window-title name is not part of a preset (as
    /// `save_document_preset` builds it). A library write is a preference: no
    /// Undo step, no Action step.
    @objc private func savePresetClicked(_ sender: Any?) {
        // Choosing the item selected it in the popup; the popup shows the chosen preset.
        selectChosenPreset()
        let preset: NewDocumentRequest
        do {
            let request = try buildRequest()
            preset = try NewDocumentRequest(
                width: request.width, height: request.height, ppi: request.ppi,
                profile: request.profile, depth: request.depth, background: request.background,
                colorMode: request.colorMode)
        } catch {
            showMessage(error.localizedDescription)
            NSSound.beep()
            return
        }
        guard let saved = NewDocumentPresetSaveSheet.run(request: preset, unit: unit) else { return }
        chosenPreset = saved
        reloadPresets()
    }

    /// Delete Preset — the chosen listed preset, with no confirmation (the
    /// export preset manager's rule).
    @objc private func deletePresetClicked(_ sender: Any?) {
        // Choosing the item selected it in the popup; the popup shows the chosen preset.
        selectChosenPreset()
        guard let name = chosenPreset else {
            NSSound.beep()
            return
        }
        do {
            try NewDocumentPresetLibrary.delete(name: name)
            chosenPreset = nil
            reloadPresets()
        } catch {
            showMessage(error.localizedDescription)
            NSSound.beep()
        }
    }

    // MARK: - Commit

    private func buildRequest() throws -> NewDocumentRequest {
        let ppi = Double(resolutionField.stringValue.trimmingCharacters(in: .whitespaces)) ?? 300
        guard let width = Double(widthField.stringValue.trimmingCharacters(in: .whitespaces)),
              let height = Double(heightField.stringValue.trimmingCharacters(in: .whitespaces)) else {
            throw DoctoredCoreError(message: "Width and height must be numbers.")
        }
        let name = nameField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        return try NewDocumentRequest(
            name: name.isEmpty ? nil : name,
            width: NewDocumentRequest.pixels(width, unit: unit, ppi: ppi),
            height: NewDocumentRequest.pixels(height, unit: unit, ppi: ppi),
            ppi: ppi, profile: profile,
            depth: [8, 16, 32][max(0, min(2, depthPopup.indexOfSelectedItem))],
            background: background, colorMode: colorMode)
    }

    @objc private func cancelClicked(_ sender: Any?) { modal?.end(.cancel) }

    @objc private func createClicked(_ sender: Any?) {
        do {
            result = try buildRequest()
            modal?.end(.OK)
        } catch {
            showMessage(error.localizedDescription)
            NSSound.beep()
        }
    }
}

/// File ▸ New… ▸ Save Preset… — names the sheet's current fields as a document
/// preset. Nested inside the New Document card, `ExportPresetSaveSheet`'s shape.
final class NewDocumentPresetSaveSheet: NSObject {
    private let request: NewDocumentRequest
    private let unit: NewDocumentUnit
    private let name = NSTextField()
    private let replace = NSButton(
        checkboxWithTitle: "Replace a preset with this name", target: nil, action: nil)
    private let message = NSTextField(wrappingLabelWithString: "")
    private var modal: ModalCardWindowController?
    private var saved: String?

    private init(request: NewDocumentRequest, unit: NewDocumentUnit) {
        self.request = request
        self.unit = unit
        super.init()
    }

    /// Answers the saved preset's name, or nil when the user cancelled.
    static func run(request: NewDocumentRequest, unit: NewDocumentUnit) -> String? {
        NewDocumentPresetSaveSheet(request: request, unit: unit).run()
    }

    private func run() -> String? {
        DSField.style(name)
        name.widthAnchor.constraint(equalToConstant: 330).isActive = true
        name.placeholderString = "Preset name"
        name.setAccessibilityIdentifier("new-document-preset-name")
        replace.font = DS.sans(12)
        message.font = DS.sans(11)
        message.textColor = DS.textMuted
        message.preferredMaxLayoutWidth = 340

        let width = String(format: "%g", request.length(request.width, in: unit))
        let height = String(format: "%g", request.length(request.height, in: unit))
        let summary = NSTextField(wrappingLabelWithString:
            "\(width) × \(height) \(unit.rawValue) · \(PrintSize.ppiText(request.ppi)) ppi · "
            + "\(request.profile.name) · "
            + (request.depth == 32 ? "32-bit float" : "\(request.depth)-bit")
            + " · \(request.background.name)")
        summary.font = DS.sans(11)
        summary.preferredMaxLayoutWidth = 340
        let content = NSStackView(views: [name, summary, replace, message])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 10

        let cancel = sheetCancelButton(target: self, action: #selector(cancel(_:)))
        let save = StickerButton(title: "Save Preset", style: .primary,
                                 target: self, action: #selector(save(_:)))
        save.setAccessibilityIdentifier("new-document-preset-save")
        modal = ModalCardWindowController(title: "Save Document Preset", card: makeSheetView(
            title: "Save Document Preset",
            hint: "A preset stores the size, unit, resolution, profile, depth and background — "
                + "not the document name.",
            content: content, buttonRow: makeButtonRow(cancel: cancel, apply: save)))
        guard modal?.runModal() == .OK else { return nil }
        return saved
    }

    @objc private func cancel(_ sender: Any?) { modal?.end(.cancel) }

    @objc private func save(_ sender: Any?) {
        do {
            let preset = try NewDocumentPresetLibrary.save(
                NewDocumentPreset(name: name.stringValue, request: request, unit: unit),
                replace: replace.state == .on)
            saved = preset.name
            modal?.end(.OK)
        } catch {
            message.stringValue = error.localizedDescription
            NSSound.beep()
        }
    }
}
