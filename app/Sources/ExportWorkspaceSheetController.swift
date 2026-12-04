import AppKit

// The export sheet's preview is decoded from the bytes it is about to write and Save is disabled
// while a preview is pending or failed, so the picture on screen and the file on disk are the same
// bytes.

/// File ▸ Export As — the export workspace, scoped to one format (JPEG…, PNG…) or to the
/// formats the submenu does not name (Other…). A row that does not apply to the current
/// format and depth is hidden, not disabled (`updateVisibility`).
///
/// The preview is rendered from the ACTUAL ENCODED BYTES of the current
/// settings (`RasterExportResult.preview()` decodes what would be written),
/// and Save writes that very result, so the picture on screen and the file on
/// disk are the same bytes rather than two encodes that ought to agree.
/// Save is disabled whenever a preview is pending or failed, because there is
/// then no result to write.
///
/// File ▸ Export Again opens it with the recorded settings (`initial`) and
/// folder: Export then writes `<folder>/<name>.<extension>` with no save panel,
/// under the first free `-2`, `-3`, … name, so it never replaces a file, and
/// Choose Location… opens the save panel in that folder. A successful export
/// shows no dialog.
final class ExportWorkspaceSheetController: NSViewController {
    private weak var document: ImageDocument?
    private let capture: ExportCapture
    private let scope: ExportScope
    /// The formats the Format popup lists, in its order (`scope.formats(for:)`).
    private let formats: [ExportFormat]
    private var settings: ExportSettings

    private let formatPopup = NSPopUpButton()
    private let qualityField = NSTextField()
    /// The current format's deliverable depths (`ExportFormat.bitDepths(for:)`), tag = depth.
    private let depthPopup = NSPopUpButton()
    /// The sample width of a 32-bit float deliverable in TIFF or OpenEXR.
    private let samplesPopup = NSPopUpButton()
    /// The HDR encoding of a 32-bit HEIC (v1.x): gain map or PQ.
    private let hdrPopup = NSPopUpButton()
    private let ditherPopup = NSPopUpButton()
    private let sizePopup = NSPopUpButton()
    private let sizeField = NSTextField()
    private let filterPopup = NSPopUpButton()
    private let profilePopup = NSPopUpButton()
    /// The rows `profilePopup` shows, in order: the three built-ins then the
    /// installed RGB profiles an export can convert into at every depth
    /// (`InstalledProfiles.exportDestinations`), plus an installed
    /// file whose bytes are the document's own profile, so it stays selectable.
    private var profileChoices: [OutputProfile] = OutputProfile.builtins
    private let intentPopup = NSPopUpButton()
    private let bpcBox = NSButton(checkboxWithTitle: "Black point compensation",
                                  target: nil, action: nil)
    private let sharpenBox = NSButton(checkboxWithTitle: "Output sharpening", target: nil, action: nil)
    /// Unsharp Mask or Smart Sharpen. Radius and Amount are both
    /// methods' fields (Amount in percent under Smart Sharpen); Threshold is
    /// Unsharp Mask's; the rows in `smartRows` are Smart Sharpen's.
    private let sharpenMethodPopup = NSPopUpButton()
    private let radiusField = NSTextField()
    private let amountField = NSTextField()
    private let amountLabel = fieldLabel("Amount")
    private let thresholdField = NSTextField()
    private let noiseField = NSTextField()
    private let removePopup = NSPopUpButton()
    private let angleField = NSTextField()
    /// Fade, tonal width and radius of the Shadows, then of the Highlights.
    private let shadowFields = [NSTextField(), NSTextField(), NSTextField()]
    private let highlightFields = [NSTextField(), NSTextField(), NSTextField()]
    private var smartRows: [NSView] = []
    /// The rows `updateVisibility` shows and hides, kept so they can be.
    private var formatRow = NSView()
    private var qualityRow = NSView()
    private var depthRow = NSView()
    private var samplesRow = NSView()
    private var hdrRow = NSView()
    private var ditherRow = NSView()
    private var valueRow = NSView()
    private var resampleRow = NSView()
    private var profileRow = NSView()
    private var cmykNote: NSView?
    private var intentRow = NSView()
    private var methodRow = NSView()
    private var radiusRow = NSView()
    private var amountRow = NSView()
    private var thresholdRow = NSView()
    private var metadataRow = NSView()
    private let embedBox = NSButton(checkboxWithTitle: "Embed colour profile", target: nil, action: nil)
    private let stripBox = NSButton(checkboxWithTitle: "Strip capture metadata", target: nil, action: nil)
    private let presetPopup = NSPopUpButton()
    private let metadataPopup = NSPopUpButton()
    private let previewView = NSImageView()
    private let status = NSTextField(wrappingLabelWithString: "")
    private var saveButton: NSButton?
    /// Export Again's folder: the direct write's destination. Nil for File ▸ Export As.
    private let folder: URL?
    /// Whether `settings` came from a record (`initial`) rather than the scope's defaults.
    private let startsFromRecord: Bool
    /// Export Again's "Saves to <path>" line, under the status line.
    private let destinationLine = NSTextField(wrappingLabelWithString: "")
    /// Export Again's save-panel button, enabled as `saveButton` is.
    private var chooseButton: NSButton?
    /// Whether the last `refreshDestination` named a file the direct write can take.
    private var destinationResolved = false
    /// What a click on Export or Choose Location… asks while a typed value it
    /// committed is still encoding: `showPreview` carries it out once that
    /// encode lands, so the file is always the one the controls describe.
    private enum PendingWrite { case export, chooseLocation }
    private var pendingWrite: PendingWrite?
    /// Whether the encode `requestPreview` last started has not landed yet.
    private var encoding = false

    private let renderer = PreviewRenderer()
    private let mailbox = ExportPreviewMailbox()
    private var serial = 0
    private var encoded: RasterExportResult?
    private var presets: [ExportPreset] = []
    private var policies: [NamedMetadataPolicy] = []

    private let isTyped: Bool
    /// A CMYK document (#1): Document profile keeps CMYK for JPEG and TIFF (`cmyk_export`), a
    /// TIFF at 8 or 16 bits.
    private let isCmyk: Bool

    /// True when these settings keep CMYK: the core resizes, sharpens, changes the TIFF depth and
    /// applies the metadata policy on ink, and its 16 → 8 step never dithers.
    private func keepsCmyk(_ settings: ExportSettings) -> Bool {
        isCmyk && settings.profile == .document && (settings.format == .jpeg || settings.format == .tiff)
    }

    init(document: ImageDocument, scope: ExportScope, initial: ExportSettings? = nil,
         folder: URL? = nil) throws {
        self.document = document
        self.scope = scope
        self.folder = folder
        startsFromRecord = initial != nil
        capture = try ExportCapture(document)
        formats = scope.formats(for: capture.source)
        settings = initial ?? ExportSettings.defaults(for: document, scope: scope)
        isTyped = capture.source.precision != nil
        isCmyk = capture.source.isCmyk
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ExportWorkspaceSheetController does not support NSCoder")
    }

    override func loadView() {
        for field in [qualityField, sizeField, radiusField, amountField, thresholdField,
                      noiseField, angleField] + shadowFields + highlightFields {
            DSField.style(field)
            field.target = self
            field.action = #selector(controlChanged(_:))
            // Tab or a click elsewhere commits a typed value, not only Return.
            field.cell?.sendsActionOnEndEditing = true
            let small = shadowFields.contains(field) || highlightFields.contains(field)
            field.widthAnchor.constraint(equalToConstant: small ? 44 : 72).isActive = true
        }
        sharpenMethodPopup.addItems(withTitles: ["Unsharp Mask", "Smart Sharpen"])
        removePopup.addItems(withTitles: SmartSharpenRemove.allCases.map(\.title))
        formatPopup.addItems(withTitles: formats.map(\.displayName))
        // The depth items are the current format's, rebuilt when it changes
        // (`syncFittedControls`).
        samplesPopup.addItems(withTitles: ["32-bit float", "16-bit half"])
        hdrPopup.addItems(withTitles: [ExportSettings.HDREncoding.gainMap.displayName,
                                       ExportSettings.HDREncoding.pq.displayName])
        hdrPopup.setAccessibilityIdentifier("export.hdrEncoding")
        ditherPopup.addItems(withTitles: ["No dither", "Ordered dither"])
        sizePopup.addItems(withTitles: ["Original size", "Width", "Height", "Long edge", "Scale %"])
        filterPopup.addItems(withTitles: ExportSettings.filterNames.map(\.2))
        let ownBytes = capture.source.iccProfile
        profileChoices = OutputProfile.builtins + InstalledProfiles.rgb.filter {
            $0.description.exportDestinationRefusal == nil
                || (ownBytes != nil
                    && (try? Data(contentsOf: $0.url)) == ownBytes)
        }.map {
            OutputProfile.file(path: $0.path, name: $0.name)
        }
        profilePopup.addItems(withTitles: profileChoices.map(\.displayName))
        for intent in RenderingIntent.allCases {
            intentPopup.addItem(withTitle: intent.displayName)
            intentPopup.lastItem?.tag = Int(intent.code)
        }
        for popup in [formatPopup, depthPopup, samplesPopup, hdrPopup, ditherPopup, sizePopup,
                      filterPopup, profilePopup, intentPopup, sharpenMethodPopup, removePopup] {
            popup.target = self
            popup.action = #selector(controlChanged(_:))
            popup.widthAnchor.constraint(equalToConstant: 150).isActive = true
        }
        for box in [sharpenBox, embedBox, stripBox, bpcBox] {
            box.font = DS.sans(12)
            box.target = self
            box.action = #selector(controlChanged(_:))
        }
        formatPopup.setAccessibilityIdentifier("export.format")
        qualityField.setAccessibilityIdentifier("export.quality")
        depthPopup.setAccessibilityIdentifier("export.depth")
        samplesPopup.setAccessibilityIdentifier("export.floatSamples")
        ditherPopup.setAccessibilityIdentifier("export.dither")
        sizePopup.setAccessibilityIdentifier("export.size")
        profilePopup.setAccessibilityIdentifier("export.profile")
        sharpenBox.setAccessibilityIdentifier("export.sharpen")
        sharpenMethodPopup.setAccessibilityIdentifier("export.sharpenMethod")

        metadataPopup.widthAnchor.constraint(equalToConstant: 150).isActive = true
        metadataPopup.target = self
        metadataPopup.action = #selector(metadataPolicyChosen(_:))
        metadataPopup.setAccessibilityIdentifier("export.metadata")

        presetPopup.widthAnchor.constraint(equalToConstant: 150).isActive = true
        presetPopup.target = self
        presetPopup.action = #selector(presetChosen(_:))
        presetPopup.setAccessibilityIdentifier("export.presets")
        let savePreset = StickerButton(title: "Save Preset…", style: .secondary,
                                       target: self, action: #selector(savePreset(_:)))
        let managePresets = StickerButton(title: "Manage…", style: .secondary,
                                          target: self, action: #selector(managePresets(_:)))

        previewView.imageScaling = .scaleProportionallyUpOrDown
        previewView.widthAnchor.constraint(equalToConstant: 300).isActive = true
        previewView.heightAnchor.constraint(equalToConstant: 260).isActive = true
        previewView.setAccessibilityIdentifier("export.preview")
        status.font = DS.mono(11)
        status.textColor = DS.textMuted
        status.preferredMaxLayoutWidth = 300
        var previewViews: [NSView] = [previewView, status]
        if folder != nil {
            destinationLine.font = DS.mono(11)
            destinationLine.textColor = DS.textMuted
            destinationLine.preferredMaxLayoutWidth = 300
            destinationLine.widthAnchor.constraint(equalToConstant: 300).isActive = true
            destinationLine.setAccessibilityIdentifier("export.destination")
            previewViews.append(destinationLine)
        }
        let preview = NSStackView(views: previewViews)
        preview.orientation = .vertical
        preview.alignment = .leading
        preview.spacing = 8

        formatRow = row("Format", formatPopup)
        qualityRow = row("Quality", qualityField)
        depthRow = row("Bit depth", depthPopup)
        samplesRow = row("Float samples", samplesPopup)
        hdrRow = row("HDR encoding", hdrPopup)
        ditherRow = row("Dither", ditherPopup)
        var rows: [NSView] = [formatRow, qualityRow, depthRow, samplesRow, hdrRow, ditherRow]
        rows.append(row("Size", sizePopup))
        valueRow = row("Value", sizeField)
        resampleRow = row("Resample", filterPopup)
        profileRow = row("Profile", profilePopup)
        rows += [valueRow, resampleRow, profileRow]
        if isCmyk {
            let note = NSTextField(wrappingLabelWithString:
                "Document profile keeps CMYK for JPEG and TIFF (8 or 16 bits, never dithered); "
                    + "other formats convert to sRGB.")
            note.font = DS.sans(11)
            note.textColor = DS.textMuted
            note.preferredMaxLayoutWidth = 250
            note.setAccessibilityIdentifier("export.cmykNote")
            cmykNote = note
            rows.append(note)
        }
        intentRow = row("Intent", intentPopup)
        rows += [intentRow, bpcBox, sharpenBox]
        methodRow = row("Method", sharpenMethodPopup)
        radiusRow = row("Radius", radiusField)
        let amountStack = NSStackView(views: [amountLabel, amountField])
        amountStack.spacing = 8
        amountRow = amountStack
        thresholdRow = row("Threshold", thresholdField)
        rows += [methodRow, radiusRow, amountRow, thresholdRow]
        let triple: ([NSTextField]) -> NSStackView = { fields in
            let stack = NSStackView(views: fields)
            stack.spacing = 4
            return stack
        }
        smartRows = [row("Reduce Noise", noiseField), row("Remove", removePopup),
                     row("Angle", angleField), row("Shadows", triple(shadowFields)),
                     row("Highlights", triple(highlightFields))]
        rows.append(contentsOf: smartRows)
        rows.append(embedBox)
        rows.append(stripBox)
        metadataRow = row("Metadata policy", metadataPopup)
        rows.append(metadataRow)
        rows.append(row("Preset", presetPopup))
        let presetRow = NSStackView(views: [savePreset, managePresets])
        presetRow.spacing = 8
        rows.append(presetRow)
        let options = NSStackView(views: rows)
        options.orientation = .vertical
        options.alignment = .leading
        options.spacing = 8
        options.widthAnchor.constraint(equalToConstant: 260).isActive = true

        let columns = NSStackView(views: [preview, options])
        columns.orientation = .horizontal
        columns.alignment = .top
        columns.spacing = 24

        // Export Again writes straight into its folder (Export); Export As asks
        // where (Export…).
        let save = StickerButton(title: folder == nil ? "Export…" : "Export", style: .primary,
                                 target: self, action: #selector(exportClicked(_:)))
        save.setAccessibilityIdentifier("export.save")
        save.isEnabled = false
        saveButton = save
        var leading: [NSView] = []
        if folder != nil {
            let choose = StickerButton(title: "Choose Location…", style: .secondary,
                                       target: self, action: #selector(chooseLocation(_:)))
            choose.setAccessibilityIdentifier("export.chooseLocation")
            choose.isEnabled = false
            chooseButton = choose
            leading.append(choose)
        }
        view = makeSheetView(
            title: scope.sheetTitle,
            hint: "The preview is decoded from the bytes that will be written, so the file is "
                + "exactly what you see. The document is not changed.",
            content: columns,
            buttonRow: makeButtonRow(
                cancel: sheetCancelButton(target: self, action: #selector(cancelClicked(_:))),
                apply: save, leading: leading),
            width: 640)
        applySettingsToControls()
        // A recorded value a control cannot show (a profile file no longer
        // installed) becomes what the control shows.
        if startsFromRecord { settings = readControls() }
        reloadPolicies()
        reloadPresets()
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        requestPreview()
    }

    private func row(_ label: String, _ control: NSView) -> NSStackView {
        let row = NSStackView(views: [fieldLabel(label), control])
        row.orientation = .horizontal
        row.spacing = 8
        return row
    }

    // MARK: - Controls <-> settings

    private func applySettingsToControls() {
        formatPopup.selectItem(at: formats.firstIndex(of: settings.format) ?? 0)
        qualityField.stringValue = "\(settings.jpegQuality)"
        syncFittedControls()
        ditherPopup.selectItem(at: settings.dither == "ordered" ? 1 : 0)
        switch settings.size {
        case .none: sizePopup.selectItem(at: 0); sizeField.stringValue = ""
        case .width(let value): sizePopup.selectItem(at: 1); sizeField.stringValue = "\(value)"
        case .height(let value): sizePopup.selectItem(at: 2); sizeField.stringValue = "\(value)"
        case .longEdge(let value): sizePopup.selectItem(at: 3); sizeField.stringValue = "\(value)"
        case .scale(let value): sizePopup.selectItem(at: 4)
            sizeField.stringValue = String(format: "%g", value * 100)
        }
        filterPopup.selectItem(
            at: ExportSettings.filterNames.firstIndex { $0.0 == settings.filter } ?? 3)
        profilePopup.selectItem(
            at: profileChoices.firstIndex(of: settings.profile) ?? 0)
        intentPopup.selectItem(withTag: Int(settings.intent.code))
        bpcBox.state = settings.blackPointCompensation ? .on : .off
        sharpenBox.state = settings.sharpen != nil ? .on : .off
        loadSharpenFields(settings.sharpen ?? .unsharpDefault)
        embedBox.state = settings.embedProfile ? .on : .off
        stripBox.state = settings.stripMetadata ? .on : .off
        updateVisibility()
    }

    /// Sets the controls `fitted` decides: the depth popup holds the current
    /// format's depths with the fitted one selected, and the sample-width and
    /// HDR popups show the fitted choice. Profile and sharpening are never
    /// written here, so a hidden control keeps what was last chosen in it.
    private func syncFittedControls() {
        let depths = settings.format.bitDepths(for: capture.source)
        if depthPopup.itemArray.map(\.tag) != depths {
            depthPopup.removeAllItems()
            for depth in depths {
                depthPopup.addItem(withTitle: depth == 32 ? "32-bit float" : "\(depth)-bit")
                depthPopup.lastItem?.tag = depth
            }
        }
        depthPopup.selectItem(withTag: settings.bitDepth)
        samplesPopup.selectItem(at: settings.floatSamples == .f16 ? 1 : 0)
        hdrPopup.selectItem(at: settings.hdrEncoding == .pq ? 1 : 0)
    }

    /// Shows `sharpen`'s method and values; the other method's own fields
    /// keep their defaults, so switching to it starts there.
    private func loadSharpenFields(_ sharpen: OutputSharpen) {
        let format = { (value: Double) in String(format: "%g", value) }
        var smart = SmartSharpenSettings()
        var threshold = 0.02
        switch sharpen {
        case let .unsharpMask(radius, amount, unsharpThreshold):
            sharpenMethodPopup.selectItem(at: 0)
            radiusField.stringValue = format(radius)
            amountField.stringValue = format(amount)
            threshold = unsharpThreshold
        case .smartSharpen(let settings):
            sharpenMethodPopup.selectItem(at: 1)
            smart = settings
            radiusField.stringValue = format(settings.radius)
            amountField.stringValue = format(settings.amount)
        }
        thresholdField.stringValue = format(threshold)
        noiseField.stringValue = format(smart.noise)
        removePopup.selectItem(at: SmartSharpenRemove.allCases.firstIndex(of: smart.remove) ?? 1)
        angleField.stringValue = format(smart.angle)
        for (field, value) in zip(shadowFields, [smart.shadowFade, smart.shadowTonalWidth,
                                                 Double(smart.shadowRadius)]) {
            field.stringValue = format(value)
        }
        for (field, value) in zip(highlightFields, [smart.highlightFade, smart.highlightTonalWidth,
                                                    Double(smart.highlightRadius)]) {
            field.stringValue = format(value)
        }
    }

    /// The sharpen the fields describe; an unreadable number falls back to
    /// the method's default and the core refuses an out-of-range one.
    private func readSharpen() -> OutputSharpen {
        guard sharpenMethodPopup.indexOfSelectedItem == 1 else {
            return .unsharpMask(radius: Double(radiusField.stringValue) ?? 0,
                                amount: Double(amountField.stringValue) ?? 0,
                                threshold: Double(thresholdField.stringValue) ?? 0)
        }
        var smart = SmartSharpenSettings()
        let read = { (field: NSTextField, fallback: Double) -> Double in
            guard let value = Double(field.stringValue), value.isFinite else { return fallback }
            return value
        }
        // A whole-pixel radius; the core refuses one out of range.
        let whole = { (field: NSTextField, fallback: Int) -> Int in
            Int(min(max(read(field, Double(fallback)).rounded(), -1e6), 1e6))
        }
        smart.radius = read(radiusField, smart.radius)
        smart.amount = read(amountField, smart.amount)
        smart.noise = read(noiseField, smart.noise)
        smart.remove = SmartSharpenRemove.allCases[
            min(max(removePopup.indexOfSelectedItem, 0), SmartSharpenRemove.allCases.count - 1)]
        smart.angle = read(angleField, smart.angle)
        smart.shadowFade = read(shadowFields[0], smart.shadowFade)
        smart.shadowTonalWidth = read(shadowFields[1], smart.shadowTonalWidth)
        smart.shadowRadius = whole(shadowFields[2], smart.shadowRadius)
        smart.highlightFade = read(highlightFields[0], smart.highlightFade)
        smart.highlightTonalWidth = read(highlightFields[1], smart.highlightTonalWidth)
        smart.highlightRadius = whole(highlightFields[2], smart.highlightRadius)
        return .smartSharpen(smart)
    }

    /// The visibility pass: a row that does not apply to the current format and
    /// depth is hidden (a hidden arranged subview collapses), and a hidden
    /// control keeps its value, so it comes back as it was left.
    private func updateVisibility() {
        let source = capture.source
        let format = settings.format
        let depth = settings.bitDepth
        let keeps = keepsCmyk(settings)
        formatRow.isHidden = formats.count <= 1
        // JPEG, HEIC and AVIF are lossy and take the quality dial; WebP and
        // JPEG XL are written lossless.
        qualityRow.isHidden = !format.takesQuality
        depthRow.isHidden = format.bitDepths(for: source).count <= 1
        // Half samples are a 32-bit TIFF's or OpenEXR's; Radiance has one form.
        samplesRow.isHidden = !(depth == 32 && (format == .tiff || format == .exr))
        // A 32-bit HEIC is the HDR photo deliverable (v1.x).
        hdrRow.isHidden = !(depth == 32 && format == .heic)
        // A kept-CMYK JPEG or TIFF (#1) resizes, sharpens, takes either TIFF depth and follows
        // the metadata policy, but its 16 → 8 step is the save's rounding: the core refuses a
        // dithered 8-bit TIFF of a 16-bit document, so it has no dither row.
        ditherRow.isHidden = !(isTyped && depth == 8 && !keeps)
        valueRow.isHidden = settings.size == .none
        resampleRow.isHidden = settings.size == .none
        // A 32-bit float export writes the document profile unsharpened
        // (`fitted` pins both), so neither the profile nor sharpening is shown.
        let full = depth != 32
        profileRow.isHidden = !full
        cmykNote?.isHidden = !full
        sharpenBox.isHidden = !full
        // "Document profile" never converts, so the core ignores intent and
        // BPC there; their values stay in `settings`.
        let converts = settings.profile != .document || (isCmyk && !keeps)
        intentRow.isHidden = !(full && converts)
        bpcBox.isHidden = !(full && converts)
        let sharpening = full && sharpenBox.state == .on
        let smart = sharpenMethodPopup.indexOfSelectedItem == 1
        for row in [methodRow, radiusRow, amountRow] { row.isHidden = !sharpening }
        thresholdRow.isHidden = !(sharpening && !smart)
        amountLabel.stringValue = smart ? "Amount (%)" : "Amount"
        for row in smartRows { row.isHidden = !(sharpening && smart) }
        embedBox.isHidden = !ExportCapabilities.canEmbedProfile(format)
        let carries = ExportCapabilities.canCarryMetadata(format)
        stripBox.isHidden = !carries
        metadataRow.isHidden = !carries
    }

    /// The controls' current value as one settings object, `fitted` to the
    /// source. Ranges belong to the core, so a nonsense number simply becomes
    /// the refusal the encode reports in the status line.
    private func readControls() -> ExportSettings {
        var next = settings
        next.format = formats[min(max(formatPopup.indexOfSelectedItem, 0), formats.count - 1)]
        next.jpegQuality = Int(qualityField.stringValue) ?? settings.jpegQuality
        // The depth popup still holds the previous format's depths when the
        // format just changed; `fitted` takes the nearest one the new format has.
        next.bitDepth = depthPopup.selectedItem?.tag ?? settings.bitDepth
        next.dither = ditherPopup.indexOfSelectedItem == 1 ? "ordered" : "none"
        let value = Double(sizeField.stringValue) ?? 0
        switch sizePopup.indexOfSelectedItem {
        case 1: next.size = .width(Int(value))
        case 2: next.size = .height(Int(value))
        case 3: next.size = .longEdge(Int(value))
        case 4: next.size = .scale(value / 100)
        default: next.size = .none
        }
        next.filter = ExportSettings.filterNames[
            min(max(filterPopup.indexOfSelectedItem, 0), ExportSettings.filterNames.count - 1)].0
        next.profile = profileChoices[
            min(max(profilePopup.indexOfSelectedItem, 0), profileChoices.count - 1)]
        next.intent = RenderingIntent.allCases
            .first { Int($0.code) == intentPopup.selectedTag() } ?? .relative
        next.blackPointCompensation = bpcBox.state == .on
        next.sharpen = sharpenBox.state == .on ? readSharpen() : nil
        next.embedProfile = embedBox.state == .on
        next.stripMetadata = stripBox.state == .on
        next.floatSamples = samplesPopup.indexOfSelectedItem == 1 ? .f16 : .f32
        next.hdrEncoding = hdrPopup.indexOfSelectedItem == 1 ? .pq : .gainMap
        // The popup only CHOOSES; `settings.metadata` carries the resolved
        // policy, so the recorded step and the request never name a library
        // entry that could later be edited or deleted. Every pin the core's
        // request validation implies is applied AFTER every read (Phase 11F),
        // so the sheet cannot offer a combination the core would only reject.
        return next.fitted(to: capture.source)
    }

    // MARK: - Metadata policies

    private func reloadPolicies() {
        let chosen = metadataPopup.titleOfSelectedItem
        metadataPopup.removeAllItems()
        metadataPopup.addItem(withTitle: "Custom")
        do {
            policies = try MetadataPolicyLibrary.entries()
            metadataPopup.addItems(withTitles: policies.map(\.name))
        } catch {
            policies = []
            status.stringValue = error.localizedDescription
        }
        metadataPopup.addItem(withTitle: "Manage…")
        if let chosen, metadataPopup.itemTitles.contains(chosen), chosen != "Manage…" {
            metadataPopup.selectItem(withTitle: chosen)
        } else {
            metadataPopup.selectItem(at: 0)
        }
    }

    @objc private func metadataPolicyChosen(_ sender: Any?) {
        let index = metadataPopup.indexOfSelectedItem
        if metadataPopup.titleOfSelectedItem == "Manage…" {
            let current = settings.metadata ?? .defaults
            if let chosen = MetadataPolicyManageSheet.run(current: current) {
                settings.metadata = chosen.isDefault ? nil : chosen
            }
            reloadPolicies()
            requestPreview()
            return
        }
        settings.metadata = policies.indices.contains(index - 1)
            ? policies[index - 1].policy : nil
        requestPreview()
    }

    @objc private func controlChanged(_ sender: Any?) {
        // Choosing the other method starts from that method's defaults.
        if let popup = sender as? NSPopUpButton, popup === sharpenMethodPopup {
            loadSharpenFields(popup.indexOfSelectedItem == 1
                ? .smartSharpen(SmartSharpenSettings()) : .unsharpDefault)
        }
        let next = readControls()
        // A field's end of editing sends its action even when its text did
        // not change; re-encoding then would only delay a pending write.
        if sender is NSTextField, next == settings { return }
        settings = next
        // Only what `fitted` decides is written back: the depth (the popup is
        // rebuilt for a new format), the sample width and the HDR encoding.
        // Profile and sharpening are never written back, so while they are
        // hidden at 32 bits they keep their values, and 8 or 16 bits shows
        // them as they were left.
        syncFittedControls()
        updateVisibility()
        requestPreview()
    }

    // MARK: - Presets

    private func reloadPresets() {
        presetPopup.removeAllItems()
        presetPopup.addItem(withTitle: "Custom")
        do {
            // Only the presets this sheet's scope can deliver.
            presets = try ExportPresetLibrary.entries()
                .filter { formats.contains($0.settings.format) }
            presetPopup.addItems(withTitles: presets.map(\.name))
        } catch {
            presets = []
            status.stringValue = error.localizedDescription
        }
        presetPopup.selectItem(at: 0)
    }

    @objc private func presetChosen(_ sender: Any?) {
        let index = presetPopup.indexOfSelectedItem - 1
        guard presets.indices.contains(index) else { return }
        settings = presets[index].settings.fitted(to: capture.source)
        applySettingsToControls()
        requestPreview()
    }

    @objc private func savePreset(_ sender: Any?) {
        guard commitEdits() else {
            NSSound.beep()
            return
        }
        ExportPresetSaveSheet.run(settings: readControls())
        reloadPresets()
    }

    @objc private func managePresets(_ sender: Any?) {
        guard commitEdits() else {
            NSSound.beep()
            return
        }
        if let chosen = ExportPresetManagerSheet.run(current: readControls()) {
            if formats.contains(chosen.settings.format) {
                settings = chosen.settings.fitted(to: capture.source)
                applySettingsToControls()
                requestPreview()
            } else {
                // A preset of a format this scope does not list changes nothing.
                status.stringValue = "\u{201C}\(chosen.name)\u{201D} is a "
                    + "\(chosen.settings.format.menuName) preset. Open it from File ▸ Export As."
            }
        }
        reloadPresets()
    }

    // MARK: - The encoded preview

    private func requestPreview() {
        refreshDestination()
        serial += 1
        encoded = nil
        encoding = false
        // A write asked for before this change would no longer be the one asked for.
        pendingWrite = nil
        saveButton?.isEnabled = false
        chooseButton?.isEnabled = false
        renderer.onRender = { [weak self] image in self?.showPreview(image) }
        let settings = self.settings
        let capture = self.capture
        let mailbox = self.mailbox
        let version = serial
        let space = ColorProfile.space(for: settings.profile.profileData(for: capture.source))
        do {
            _ = try RasterResources.shared.admit(scratch: try capture.scratchEstimate(settings),
                                                 own: capture.ownRetainedBytes,
                                                 remedy: capture.refusalRemedy(for: settings))
        } catch {
            status.stringValue = error.localizedDescription
            previewView.image = nil
            return
        }
        status.stringValue = "Encoding preview…"
        encoding = true
        renderer.request {
            do {
                let result = try capture.encode(settings, control: nil)
                let image = try result.preview()
                mailbox.put(version, result)
                return image.makeCGImage(in: space)
            } catch {
                mailbox.fail(version, error.localizedDescription)
                return nil
            }
        }
    }

    private func showPreview(_ image: CGImage?) {
        guard let taken = mailbox.take(serial) else { return }
        switch taken {
        case .failed(let message):
            encoded = nil
            encoding = false
            pendingWrite = nil
            previewView.image = nil
            saveButton?.isEnabled = false
            chooseButton?.isEnabled = false
            status.stringValue = message
        case .encoded(let result):
            encoded = result
            encoding = false
            // Export Again's direct write also needs a destination; with a
            // refusal showing, Choose Location… is the way out.
            saveButton?.isEnabled = folder == nil || destinationResolved
            chooseButton?.isEnabled = true
            if let image {
                previewView.image = NSImage(cgImage: image,
                                            size: NSSize(width: image.width, height: image.height))
            }
            let info = (try? result.info()) ?? [:]
            let width = (info["width"] as? NSNumber)?.intValue ?? 0
            let height = (info["height"] as? NSNumber)?.intValue ?? 0
            let bytes = (info["bytes"] as? NSNumber)?.intValue ?? 0
            let depth = (info["bit_depth"] as? NSNumber)?.intValue ?? 8
            status.stringValue = "\(width)×\(height) px · \(depth)-bit · "
                + ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
                + " encoded"
            if let pending = pendingWrite {
                pendingWrite = nil
                switch pending {
                // A destination refusal keeps Export disabled, so it writes nothing.
                case .export: if saveButton?.isEnabled == true { exportClicked(nil) }
                case .chooseLocation: chooseLocation(nil)
                }
            }
        }
    }

    /// Ends a field's editing so its action runs first: a value typed but not
    /// committed with Return or Tab is still the one used. False while a field
    /// refuses its text, which keeps the focus.
    private func commitEdits() -> Bool {
        guard let window = view.window else { return true }
        return window.makeFirstResponder(nil)
    }

    // MARK: - Writing

    /// Export Again's destination line: the file the direct write would take
    /// for the current format, or the core's refusal of the document's name.
    /// Called only as `requestPreview`'s first statement, which every control,
    /// preset and policy change ends in.
    private func refreshDestination() {
        guard let folder else { return }
        do {
            guard let document else { throw DoctoredCoreError(message: "The document is closed.") }
            let url = try LastExport.destination(in: folder, for: document,
                                                 format: settings.format)
            destinationResolved = true
            destinationLine.maximumNumberOfLines = 1
            destinationLine.lineBreakMode = .byTruncatingMiddle
            destinationLine.stringValue =
                "Saves to " + (url.path as NSString).abbreviatingWithTildeInPath
            destinationLine.toolTip = url.path
        } catch {
            destinationResolved = false
            destinationLine.maximumNumberOfLines = 0
            destinationLine.lineBreakMode = .byWordWrapping
            destinationLine.stringValue = error.localizedDescription
            destinationLine.toolTip = nil
        }
    }

    /// Export… asks where in the save panel; Export Again's Export writes
    /// straight into its folder.
    @objc private func exportClicked(_ sender: Any?) {
        guard let document, commitEdits() else {
            NSSound.beep()
            return
        }
        guard let result = encoded else {
            // The commit changed a value and started a new encode: write once it lands.
            if encoding { pendingWrite = .export } else { NSSound.beep() }
            return
        }
        guard let folder else {
            presentSavePanel(result, directory: nil,
                             name: ExportNaming.baseName(of: document) + "-export")
            return
        }
        let settings = self.settings
        do {
            let url = try LastExport.destination(in: folder, for: document,
                                                 format: settings.format)
            // A taken name became `-2`, `-3`, …, so the direct write never replaces a file.
            try result.write(to: url, overwrite: false)
            finishExport(settings, wrote: url)
        } catch {
            document.presentError(error)
        }
        renderer.cancel()
        dismiss(self)
    }

    /// Export Again's Choose Location…: the save panel in the recorded folder.
    @objc private func chooseLocation(_ sender: Any?) {
        guard let document, commitEdits() else {
            NSSound.beep()
            return
        }
        guard let result = encoded else {
            if encoding { pendingWrite = .chooseLocation } else { NSSound.beep() }
            return
        }
        presentSavePanel(result, directory: folder, name: ExportNaming.baseName(of: document))
    }

    private func presentSavePanel(_ result: RasterExportResult, directory: URL?, name: String) {
        guard let document, let window = view.window else {
            NSSound.beep()
            return
        }
        let settings = self.settings
        let panel = NSSavePanel()
        panel.canCreateDirectories = true
        panel.allowedContentTypes = [settings.format.utType]
        if let directory { panel.directoryURL = directory }
        panel.nameFieldStringValue = name
        panel.beginSheetModal(for: window) { [weak self] response in
            guard let self else { return }
            guard response == .OK, let url = panel.url else { return }
            do {
                // The panel already confirmed any replacement, so this one
                // caller — and only this one — writes over an existing file.
                try result.write(to: url, overwrite: true)
                self.finishExport(settings, wrote: url)
            } catch {
                document.presentError(error)
            }
            self.renderer.cancel()
            self.dismiss(self)
        }
    }

    /// The tail of a written export. No dialog: a successful export says nothing.
    private func finishExport(_ settings: ExportSettings, wrote url: URL) {
        guard let document else { return }
        // The two deleted export commands were the only UI writers of
        // the five per-document save preferences `CapturedSave` reads
        // for every Save/Save As, so a successful export writes them
        // back exactly as they did. No `updateChangeCount`: an export
        // is not an edit, and `refreshCurrentViewState` keeps Undo
        // from reverting the preference.
        document.jpegExportQuality = settings.jpegQuality
        document.embedColorProfile = settings.embedProfile
        document.stripMetadata = settings.stripMetadata
        if capture.source.precision != nil {
            document.exportBitDepth = settings.bitDepth
            document.exportDither = settings.dither
        }
        document.history.refreshCurrentViewState()
        LastExport.record(.raster(settings), wrote: url)
    }

    @objc private func cancelClicked(_ sender: Any?) {
        renderer.cancel()
        dismiss(self)
    }
}

/// The preview worker's result, handed to the main thread beside the CGImage
/// `PreviewRenderer` already carries. A locked mailbox rather than a shared
/// property: the compute closure runs on the renderer's own queue.
private final class ExportPreviewMailbox {
    enum Outcome {
        case encoded(RasterExportResult)
        case failed(String)
    }

    private let lock = NSLock()
    private var value: (Int, Outcome)?

    func put(_ version: Int, _ result: RasterExportResult) {
        lock.lock()
        value = (version, .encoded(result))
        lock.unlock()
    }

    func fail(_ version: Int, _ message: String) {
        lock.lock()
        value = (version, .failed(message))
        lock.unlock()
    }

    /// Only the CURRENT request's outcome is delivered; a stale one is
    /// dropped, exactly as the preview stamps elsewhere do.
    func take(_ version: Int) -> Outcome? {
        lock.lock()
        defer { lock.unlock() }
        guard let current = value, current.0 == version else { return nil }
        value = nil
        return current.1
    }
}
