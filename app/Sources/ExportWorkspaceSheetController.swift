import AppKit
import UniformTypeIdentifiers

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
/// Until the first preview lands, a spinner turns over the empty preview well;
/// a later re-encode keeps the previous picture and shows none. The well never
/// shows the document's own pixels.
///
/// File ▸ Export Again opens it with the recorded settings (`initial`) and
/// folder: Export… works as it does for File ▸ Export As, with the save panel
/// starting in that folder and proposing `<name>-export.<the format's own
/// extension>`. A successful export shows no dialog: the editor's status bar
/// names the file and its size for a few seconds.
final class ExportWorkspaceSheetController: NSViewController {
    private weak var document: ImageDocument?
    private let capture: ExportCapture
    private let scope: ExportScope
    /// The formats the Format popup lists, in its order (`scope.formats(for:)`).
    private let formats: [ExportFormat]
    private var settings: ExportSettings

    private let formatPopup = NSPopUpButton()
    private let qualityField = NSTextField()
    /// Quality's slider beside its field: a drag writes the field as it goes and encodes once,
    /// on the mouse-up tick (`qualitySliderMoved`).
    private let qualitySlider = NSSlider(value: 90, minValue: 1, maxValue: 100, target: nil,
                                         action: nil)
    /// The current format's deliverable depths (`ExportFormat.bitDepths(for:)`), tag = depth.
    private let depthPopup = NSPopUpButton()
    /// The sample width of a 32-bit float deliverable in TIFF or OpenEXR.
    private let samplesPopup = NSPopUpButton()
    /// The HDR encoding of a 32-bit HEIC (v1.x): gain map or PQ.
    private let hdrPopup = NSPopUpButton()
    private let ditherPopup = NSPopUpButton()
    private let sizePopup = NSPopUpButton()
    private let sizeField = NSTextField()
    /// Value's label and unit, named by the size mode (`updateVisibility`).
    private let valueLabel = fieldLabel("Value")
    private let valueUnit = NSTextField(labelWithString: "px")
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
    /// The options grid, at a fixed height whatever rows show (`ExportOptionsColumn`).
    private let options = ExportOptionsColumn()
    private var smartRows: [NSGridRow] = []
    /// The rows `updateVisibility` shows and hides, kept so they can be.
    private var formatRow: NSGridRow?
    private var qualityRow: NSGridRow?
    private var depthRow: NSGridRow?
    private var samplesRow: NSGridRow?
    private var hdrRow: NSGridRow?
    private var ditherRow: NSGridRow?
    private var valueRow: NSGridRow?
    private var resampleRow: NSGridRow?
    private var profileRow: NSGridRow?
    /// A CMYK document's note under Profile; nil for every other document.
    private var cmykNoteRow: NSGridRow?
    private var intentRow: NSGridRow?
    private var bpcRow: NSGridRow?
    private var sharpenRow: NSGridRow?
    private var methodRow: NSGridRow?
    private var radiusRow: NSGridRow?
    private var amountRow: NSGridRow?
    private var thresholdRow: NSGridRow?
    private var embedRow: NSGridRow?
    private var stripRow: NSGridRow?
    private var metadataRow: NSGridRow?
    private let embedBox = NSButton(checkboxWithTitle: "Embed colour profile", target: nil, action: nil)
    private let stripBox = NSButton(checkboxWithTitle: "Strip capture metadata", target: nil, action: nil)
    private let presetPopup = NSPopUpButton()
    private let metadataPopup = NSPopUpButton()
    private let previewView = NSImageView()
    /// Centred over `previewView` while no preview has landed yet (`showsPreviewSpinner`).
    private let previewSpinner = NSProgressIndicator()
    /// Under the preview: the encoded size, the line the sheet is read for.
    private let sizeLine = NSTextField(labelWithString: "—")
    /// Under the size: the pixels and the depth, "Encoding preview…", or a refusal.
    private let status = NSTextField(wrappingLabelWithString: "")
    private var saveButton: NSButton?
    /// Export Again's folder, where its save panel starts. Nil for File ▸ Export As.
    private let folder: URL?
    /// Whether `settings` came from a record (`initial`) rather than the scope's defaults.
    private let startsFromRecord: Bool
    /// Whether Export… was clicked while a typed value it committed was still
    /// encoding: `showPreview` opens the save panel once that encode lands, so
    /// the file is always the one the controls describe.
    private var exportPending = false
    /// Whether the encode `requestPreview` last started has not landed yet.
    private var encoding = false
    /// Why the preset just picked was not loaded: the status line keeps it when an encode started
    /// before the pick lands. `requestPreview` clears it.
    private var presetRefusal: String?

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
            let small = field === qualityField || shadowFields.contains(field)
                || highlightFields.contains(field)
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
        sizeField.setAccessibilityIdentifier("export.sizeValue")
        radiusField.setAccessibilityIdentifier("export.sharpenRadius")
        amountField.setAccessibilityIdentifier("export.sharpenAmount")
        thresholdField.setAccessibilityIdentifier("export.sharpenThreshold")
        status.setAccessibilityIdentifier("export.status")
        embedBox.setAccessibilityIdentifier("export.embedProfile")
        stripBox.setAccessibilityIdentifier("export.stripMetadata")
        qualitySlider.target = self
        qualitySlider.action = #selector(qualitySliderMoved(_:))
        qualitySlider.isContinuous = true
        qualitySlider.widthAnchor.constraint(equalToConstant: 100).isActive = true
        qualitySlider.setAccessibilityIdentifier("export.qualitySlider")
        valueLabel.setAccessibilityIdentifier("export.sizeValueLabel")
        valueUnit.font = DS.sans(13)
        valueUnit.textColor = DS.textMuted
        valueUnit.setAccessibilityIdentifier("export.sizeUnit")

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
        previewSpinner.style = .spinning
        previewSpinner.isIndeterminate = true
        previewSpinner.translatesAutoresizingMaskIntoConstraints = false
        previewSpinner.setAccessibilityIdentifier("export.previewSpinner")
        previewView.addSubview(previewSpinner)
        NSLayoutConstraint.activate([
            previewSpinner.centerXAnchor.constraint(equalTo: previewView.centerXAnchor),
            previewSpinner.centerYAnchor.constraint(equalTo: previewView.centerYAnchor),
        ])
        sizeLine.font = DS.sans(15, weight: .semibold)
        sizeLine.textColor = DS.textMuted
        sizeLine.setAccessibilityIdentifier("export.fileSize")
        status.font = DS.sans(12)
        status.textColor = DS.textMuted
        status.preferredMaxLayoutWidth = 300
        let preview = NSStackView(views: [previewView, sizeLine, status])
        preview.orientation = .vertical
        preview.alignment = .leading
        preview.spacing = 6

        // A control cell holding several views side by side.
        let inline = { (views: [NSView], spacing: CGFloat) -> NSStackView in
            let stack = NSStackView(views: views)
            stack.spacing = spacing
            return stack
        }
        formatRow = options.addRow(fieldLabel("Format"), formatPopup)
        qualityRow = options.addRow(fieldLabel("Quality"), inline([qualityField, qualitySlider], 8))
        depthRow = options.addRow(fieldLabel("Bit depth"), depthPopup)
        samplesRow = options.addRow(fieldLabel("Float samples"), samplesPopup)
        hdrRow = options.addRow(fieldLabel("HDR encoding"), hdrPopup)
        ditherRow = options.addRow(fieldLabel("Dither"), ditherPopup)
        options.addRow(fieldLabel("Size"), sizePopup)
        valueRow = options.addRow(valueLabel, inline([sizeField, valueUnit], 4))
        resampleRow = options.addRow(fieldLabel("Resample"), filterPopup)
        profileRow = options.addRow(fieldLabel("Profile"), profilePopup)
        if isCmyk {
            let note = NSTextField(wrappingLabelWithString:
                "Document profile keeps CMYK for JPEG and TIFF (8 or 16 bits, never dithered); "
                    + "other formats convert to sRGB.")
            note.font = DS.sans(11)
            note.textColor = DS.textMuted
            note.preferredMaxLayoutWidth = 280
            note.setAccessibilityIdentifier("export.cmykNote")
            cmykNoteRow = options.addSpanningRow(note)
        }
        intentRow = options.addRow(fieldLabel("Intent"), intentPopup)
        bpcRow = options.addRow(nil, bpcBox)
        sharpenRow = options.addRow(nil, sharpenBox)
        methodRow = options.addRow(fieldLabel("Method"), sharpenMethodPopup)
        radiusRow = options.addRow(fieldLabel("Radius"), radiusField)
        amountRow = options.addRow(amountLabel, amountField)
        thresholdRow = options.addRow(fieldLabel("Threshold"), thresholdField)
        smartRows = [options.addRow(fieldLabel("Reduce Noise"), noiseField),
                     options.addRow(fieldLabel("Remove"), removePopup),
                     options.addRow(fieldLabel("Angle"), angleField),
                     options.addRow(fieldLabel("Shadows"), inline(shadowFields, 4)),
                     options.addRow(fieldLabel("Highlights"), inline(highlightFields, 4))]
        embedRow = options.addRow(nil, embedBox)
        stripRow = options.addRow(nil, stripBox)
        metadataRow = options.addRow(fieldLabel("Metadata policy"), metadataPopup)
        options.addRow(fieldLabel("Preset"), presetPopup)

        let columns = NSStackView(views: [preview, options.view])
        columns.orientation = .horizontal
        columns.alignment = .top
        columns.spacing = 24

        let save = StickerButton(title: "Export…", style: .primary,
                                 target: self, action: #selector(exportClicked(_:)))
        save.setAccessibilityIdentifier("export.save")
        save.isEnabled = false
        saveButton = save
        view = makeSheetView(
            title: scope.sheetTitle,
            hint: "The preview is decoded from the bytes that will be written, so the file is "
                + "exactly what you see. The document is not changed.",
            content: columns,
            buttonRow: makeButtonRow(
                cancel: sheetCancelButton(target: self, action: #selector(cancelClicked(_:))),
                apply: save, leading: [savePreset, managePresets]),
            width: 680)
        applySettingsToControls()
        // A recorded value a control cannot show (a profile file no longer
        // installed) becomes what the control shows.
        if startsFromRecord { settings = readControls() }
        reloadPolicies()
        reloadPresets()
        // No picture yet: the first encode starts at `viewDidAppear`.
        showsPreviewSpinner(true)
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        requestPreview()
    }

    // MARK: - Controls <-> settings

    private func applySettingsToControls() {
        formatPopup.selectItem(at: formats.firstIndex(of: settings.format) ?? 0)
        qualityField.stringValue = "\(settings.jpegQuality)"
        qualitySlider.integerValue = settings.jpegQuality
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
        // "inf" and "nan" parse as Doubles the request's JSON cannot hold, so they are
        // unreadable too.
        let read = { (field: NSTextField, fallback: Double) -> Double in
            guard let value = Double(field.stringValue), value.isFinite else { return fallback }
            return value
        }
        if sharpenMethodPopup.indexOfSelectedItem != 1,
           case let .unsharpMask(radius, amount, threshold) = OutputSharpen.unsharpDefault {
            return .unsharpMask(radius: read(radiusField, radius),
                                amount: read(amountField, amount),
                                threshold: read(thresholdField, threshold))
        }
        var smart = SmartSharpenSettings()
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
    /// depth is hidden (a hidden grid row collapses inside the fixed-height
    /// options column), and a hidden control keeps its value, so it comes back
    /// as it was left.
    private func updateVisibility() {
        let source = capture.source
        let format = settings.format
        let depth = settings.bitDepth
        let keeps = keepsCmyk(settings)
        options.setShown(formats.count > 1, formatRow)
        // JPEG, HEIC and AVIF are lossy and take the quality dial; WebP and
        // JPEG XL are written lossless.
        options.setShown(format.takesQuality, qualityRow)
        options.setShown(format.bitDepths(for: source).count > 1, depthRow)
        // Half samples are a 32-bit TIFF's or OpenEXR's; Radiance has one form.
        options.setShown(depth == 32 && (format == .tiff || format == .exr), samplesRow)
        // A 32-bit HEIC is the HDR photo deliverable (v1.x).
        options.setShown(depth == 32 && format == .heic, hdrRow)
        // A kept-CMYK JPEG or TIFF (#1) resizes, sharpens, takes either TIFF depth and follows
        // the metadata policy, but its 16 → 8 step is the save's rounding: the core refuses a
        // dithered 8-bit TIFF of a 16-bit document, so it has no dither row.
        options.setShown(isTyped && depth == 8 && !keeps, ditherRow)
        options.setShown(settings.size != .none, valueRow)
        options.setShown(settings.size != .none, resampleRow)
        // Value is named by its mode, with its unit beside the field.
        let modes = [1: ("Width", "px"), 2: ("Height", "px"), 3: ("Long edge", "px"),
                     4: ("Scale", "%")]
        if let (name, unit) = modes[sizePopup.indexOfSelectedItem] {
            valueLabel.stringValue = name
            valueUnit.stringValue = unit
        }
        // A 32-bit float export writes the document profile unsharpened
        // (`fitted` pins both), so neither the profile nor sharpening is shown.
        let full = depth != 32
        options.setShown(full, profileRow)
        options.setShown(full, cmykNoteRow)
        options.setShown(full, sharpenRow)
        // "Document profile" never converts, so the core ignores intent and
        // BPC there; their values stay in `settings`.
        let converts = settings.profile != .document || (isCmyk && !keeps)
        options.setShown(full && converts, intentRow)
        options.setShown(full && converts, bpcRow)
        let sharpening = full && sharpenBox.state == .on
        let smart = sharpenMethodPopup.indexOfSelectedItem == 1
        for row in [methodRow, radiusRow, amountRow] { options.setShown(sharpening, row) }
        options.setShown(sharpening && !smart, thresholdRow)
        amountLabel.stringValue = smart ? "Amount (%)" : "Amount"
        for row in smartRows { options.setShown(sharpening && smart, row) }
        options.setShown(ExportCapabilities.canEmbedProfile(format), embedRow)
        let carries = ExportCapabilities.canCarryMetadata(format)
        options.setShown(carries, stripRow)
        options.setShown(carries, metadataRow)
    }

    /// The controls' current value as one settings object, `fitted` to the
    /// source. The sheet checks Value and Quality itself (`refusal(for:)`);
    /// every other range is the core's, so a nonsense number there becomes the
    /// refusal the encode reports in the status line.
    private func readControls() -> ExportSettings {
        var next = settings
        next.format = formats[min(max(formatPopup.indexOfSelectedItem, 0), formats.count - 1)]
        next.jpegQuality = Int(qualityField.stringValue) ?? settings.jpegQuality
        // The depth popup still holds the previous format's depths when the
        // format just changed; `fitted` takes the nearest one the new format has.
        next.bitDepth = depthPopup.selectedItem?.tag ?? settings.bitDepth
        next.dither = ditherPopup.indexOfSelectedItem == 1 ? "ordered" : "none"
        // An unreadable Value (empty, "inf", "nan") reads as 0, which the sheet refuses. A pixel
        // count is clamped before it becomes an Int, which traps on a non-finite or huge Double;
        // a clamped count past the format's cap is the core's refusal.
        let typed = Double(sizeField.stringValue) ?? 0
        let value = typed.isFinite ? typed : 0
        let pixels = Int(min(max(value, 0), Double(Int32.max)))
        switch sizePopup.indexOfSelectedItem {
        case 1: next.size = .width(pixels)
        case 2: next.size = .height(pixels)
        case 3: next.size = .longEdge(pixels)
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

    /// Item 0 (None), one row per library policy, then Manage…. The row selected is the one whose
    /// policy equals `settings.metadata`, the policy in force (the row called `name` when several
    /// do), else item 0. Rows are chosen by index, never by a title, so a policy called "None" or
    /// "Manage…" is its own row.
    private func reloadPolicies(named name: String? = nil) {
        metadataPopup.removeAllItems()
        metadataPopup.addItem(withTitle: "None")
        do {
            policies = try MetadataPolicyLibrary.entries()
        } catch {
            policies = []
            status.stringValue = error.localizedDescription
        }
        appendItems(policies.map(\.name) + ["Manage…"], to: metadataPopup)
        let equal = policies.indices.filter { policies[$0].policy == settings.metadata }
        let row = equal.first { policies[$0].name == name } ?? equal.first
        metadataPopup.selectItem(at: row.map { $0 + 1 } ?? 0)
        updatePolicyItemTitle()
    }

    @objc private func metadataPolicyChosen(_ sender: Any?) {
        let index = metadataPopup.indexOfSelectedItem
        // Manage… is the last item, whatever a policy is called.
        if index == metadataPopup.numberOfItems - 1 {
            let current = settings.metadata ?? .defaults
            if let chosen = MetadataPolicyManageSheet.run(current: current) {
                settings.metadata = chosen.isDefault ? nil : chosen
            }
            reloadPolicies()
        } else {
            settings.metadata = policies.indices.contains(index - 1)
                ? policies[index - 1].policy : nil
            updatePolicyItemTitle()
        }
        requestPreview()
    }

    /// Item 0 reads "None" (the export writes the default packets), or "Custom" while it stands
    /// for a policy no row names: one Manage… returned, or one a record or a preset carried.
    private func updatePolicyItemTitle() {
        // Empty before the first `reloadPolicies`, and `item(at:)` raises past the end.
        guard metadataPopup.numberOfItems > 0 else { return }
        let custom = metadataPopup.indexOfSelectedItem == 0
            && settings.metadata.map { !$0.isDefault } == true
        metadataPopup.item(at: 0)?.title = custom ? "Custom" : "None"
    }

    /// Appends `titles` to `popup`'s menu as they are. `addItems(withTitles:)` removes an earlier
    /// item of the same title, so a library entry named "None" would take item 0's place and
    /// every row after it would choose the wrong entry.
    private func appendItems(_ titles: [String], to popup: NSPopUpButton) {
        for title in titles {
            popup.menu?.addItem(withTitle: title, action: nil, keyEquivalent: "")
        }
    }

    @objc private func controlChanged(_ sender: Any?) {
        // Choosing the other method starts from that method's defaults.
        if let popup = sender as? NSPopUpButton, popup === sharpenMethodPopup {
            loadSharpenFields(popup.indexOfSelectedItem == 1
                ? .smartSharpen(SmartSharpenSettings()) : .unsharpDefault)
        }
        if let popup = sender as? NSPopUpButton, popup === sizePopup { prefillSizeValue() }
        let next = readControls()
        // A field's end of editing sends its action even when its text did
        // not change, and so may a slider's last tick; re-encoding then would
        // only delay a pending write.
        if sender is NSTextField || sender is NSSlider, next == settings { return }
        settings = next
        qualitySlider.integerValue = settings.jpegQuality
        // Only what `fitted` decides is written back: the depth (the popup is
        // rebuilt for a new format), the sample width and the HDR encoding.
        // Profile and sharpening are never written back, so while they are
        // hidden at 32 bits they keep their values, and 8 or 16 bits shows
        // them as they were left.
        syncFittedControls()
        updateVisibility()
        requestPreview()
    }

    /// Quality's slider writes the rounded value into the field as it moves; a drag
    /// encodes once, on its mouse-up tick (the opacity slider's rule), and a click or a
    /// key encodes at once.
    @objc private func qualitySliderMoved(_ sender: NSSlider) {
        qualityField.stringValue = "\(Int(sender.doubleValue.rounded()))"
        let type = NSApp.currentEvent?.type
        if type == .leftMouseDragged || type == .leftMouseDown { return }
        controlChanged(sender)
    }

    /// A size mode chosen over an empty Value starts from the picture's own size in that
    /// mode (its width, height or long edge; 100 for Scale %). An empty Value reads as 0,
    /// which the sheet refuses, so without this the status line would ask for a number
    /// until one was typed. A Value already there is kept.
    private func prefillSizeValue() {
        guard (Double(sizeField.stringValue) ?? 0) <= 0 else { return }
        let width = capture.source.width, height = capture.source.height
        switch sizePopup.indexOfSelectedItem {
        case 1: sizeField.stringValue = "\(width)"
        case 2: sizeField.stringValue = "\(height)"
        case 3: sizeField.stringValue = "\(max(width, height))"
        case 4: sizeField.stringValue = "100"
        default: break
        }
    }

    // MARK: - Presets

    private func reloadPresets() {
        presetPopup.removeAllItems()
        presetPopup.addItem(withTitle: "None")
        do {
            // Only the presets this sheet's scope can deliver.
            presets = try ExportPresetLibrary.entries()
                .filter { formats.contains($0.settings.format) }
            appendItems(presets.map(\.name), to: presetPopup)
        } catch {
            presets = []
            status.stringValue = error.localizedDescription
        }
        presetPopup.selectItem(at: 0)
    }

    @objc private func presetChosen(_ sender: Any?) {
        let index = presetPopup.indexOfSelectedItem - 1
        guard presets.indices.contains(index) else { return }
        load(presets[index])
    }

    /// Fills the sheet with `preset`'s settings and the metadata policy it names. A policy no
    /// longer in the library is a refusal: exporting without it would write the metadata the
    /// preset is there to drop.
    private func load(_ preset: ExportPreset) {
        do {
            settings = try preset.resolvedSettings().fitted(to: capture.source)
        } catch {
            presetPopup.selectItem(at: 0)
            refusePreset("\u{201C}\(preset.name)\u{201D} was not loaded. "
                + error.localizedDescription)
            return
        }
        applySettingsToControls()
        reloadPolicies(named: preset.metadataPolicy)
        requestPreview()
    }

    /// The status line says why a preset was not loaded; the settings stay as they were.
    private func refusePreset(_ message: String) {
        // An export waiting for its encode would write settings the person has moved on from.
        exportPending = false
        presetRefusal = message
        status.stringValue = message
        NSSound.beep()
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
                load(chosen)
            } else {
                // A preset of a format this scope does not list changes nothing.
                refusePreset("\u{201C}\(chosen.name)\u{201D} is a "
                    + "\(chosen.settings.format.menuName) preset. Open it from File ▸ Export As.")
            }
        }
        reloadPresets()
    }

    // MARK: - The encoded preview

    /// The largest Scale % the sheet takes. The core's `MAX_OUTPUT_SCALE` (16,
    /// `core/src/doc_export.rs`) is the master copy.
    private static let maxScalePercent: Double = 1600

    /// The sheet's own check of Value and Quality, in its own words, or nil. Checked before
    /// any encode, so an empty or zero Value never reaches the core's refusal.
    private static func refusal(for settings: ExportSettings) -> String? {
        switch settings.size {
        case .none: break
        case .width(let value):
            if value < 1 { return "Enter a width of at least 1 px." }
        case .height(let value):
            if value < 1 { return "Enter a height of at least 1 px." }
        case .longEdge(let value):
            if value < 1 { return "Enter a long edge of at least 1 px." }
        case .scale(let scale):
            if !(scale > 0 && scale <= maxScalePercent / 100) {
                return String(format: "Enter a scale above 0%% and at most %g%%.", maxScalePercent)
            }
        }
        if settings.format.takesQuality && !(1...100).contains(settings.jpegQuality) {
            return "Enter a quality from 1 to 100."
        }
        return nil
    }

    /// `message` with its first character capitalised: the core's refusals start in lower case.
    private static func sentence(_ message: String) -> String {
        message.prefix(1).uppercased() + message.dropFirst()
    }

    /// No result to write: Export… is disabled, the size line reads "—" and the status line
    /// carries `message`. The last preview stays, dimmed, so a refusal never blanks the picture.
    private func showNoResult(_ message: String) {
        encoded = nil
        encoding = false
        exportPending = false
        saveButton?.isEnabled = false
        previewView.alphaValue = 0.4
        showsPreviewSpinner(false)
        sizeLine.stringValue = "—"
        sizeLine.textColor = DS.textMuted
        status.stringValue = message
    }

    /// The one writer of the preview spinner's visibility and animation. It stays displayed
    /// when stopped (AppKit's default), so shown means drawn.
    private func showsPreviewSpinner(_ shows: Bool) {
        if shows {
            previewSpinner.isHidden = false
            previewSpinner.startAnimation(nil)
        } else {
            previewSpinner.stopAnimation(nil)
            previewSpinner.isHidden = true
        }
    }

    private func requestPreview() {
        serial += 1
        encoded = nil
        encoding = false
        presetRefusal = nil
        // An export asked for before this change would no longer be the one asked for.
        exportPending = false
        saveButton?.isEnabled = false
        if let refusal = Self.refusal(for: settings) {
            showNoResult(refusal)
            return
        }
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
            // The core's size and plan refusals arrive here as well as the memory refusal.
            showNoResult(Self.sentence(error.localizedDescription))
            return
        }
        status.stringValue = "Encoding preview…"
        // Only over an empty well: a re-encode keeps the previous picture.
        if previewView.image == nil { showsPreviewSpinner(true) }
        sizeLine.textColor = DS.textMuted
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
            showNoResult(Self.sentence(message))
        case .encoded(let result):
            encoded = result
            encoding = false
            saveButton?.isEnabled = true
            showsPreviewSpinner(false)
            if let image {
                previewView.image = NSImage(cgImage: image,
                                            size: NSSize(width: image.width, height: image.height))
            }
            previewView.alphaValue = 1
            let info = (try? result.info()) ?? [:]
            let width = (info["width"] as? NSNumber)?.intValue ?? 0
            let height = (info["height"] as? NSNumber)?.intValue ?? 0
            let bytes = (info["bytes"] as? NSNumber)?.intValue ?? 0
            let depth = (info["bit_depth"] as? NSNumber)?.intValue ?? 8
            sizeLine.stringValue = ByteCountFormatter.string(fromByteCount: Int64(bytes),
                                                             countStyle: .file)
            sizeLine.textColor = DS.textStrong
            status.stringValue = presetRefusal ?? "\(width)×\(height) px · \(depth)-bit"
            if exportPending {
                exportPending = false
                exportClicked(nil)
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

    /// Export… asks where in the save panel; Export Again's starts in the
    /// folder of the export it repeats. The proposed name carries the format's
    /// own extension (`fileExtension`: `.jpg` for JPEG), which the panel keeps.
    @objc private func exportClicked(_ sender: Any?) {
        guard let document, commitEdits() else {
            NSSound.beep()
            return
        }
        guard let result = encoded else {
            // The commit changed a value and started a new encode: ask once it lands.
            if encoding { exportPending = true } else { NSSound.beep() }
            return
        }
        presentSavePanel(result, directory: folder,
                         name: ExportNaming.baseName(of: document) + "-export."
                             + settings.format.fileExtension)
    }

    /// Asks where to write, as a sheet on `window`: the save panel for `type`, starting in
    /// `directory` when given and proposing `name`; answers the chosen URL, or nil when
    /// cancelled. Probes replace it: a headless probe process cannot create a save panel.
    /// A video take's panel starts in the take's own folder (`DemoDriver.saveDirectory`) when
    /// no folder is given, never in the person's.
    static var askDestination: (_ window: NSWindow, _ type: UTType, _ directory: URL?,
                                _ name: String, _ answer: @escaping (URL?) -> Void) -> Void = {
        window, type, directory, name, answer in
        let panel = NSSavePanel()
        panel.canCreateDirectories = true
        panel.allowedContentTypes = [type]
        if let directory = directory ?? DemoDriver.saveDirectory { panel.directoryURL = directory }
        panel.nameFieldStringValue = name
        panel.beginSheetModal(for: window) { response in
            // A video take's `panel` step may end the sheet itself (DemoDriver.endPanel).
            let forced = DemoDriver.takeForcedSave(panel)
            answer(response == .OK ? forced ?? panel.url : nil)
        }
    }

    private func presentSavePanel(_ result: RasterExportResult, directory: URL?, name: String) {
        guard let document, let window = view.window else {
            NSSound.beep()
            return
        }
        let settings = self.settings
        Self.askDestination(window, settings.format.utType, directory, name) { [weak self] url in
            guard let self, let url else { return }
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

    /// The tail of a written export. No dialog: the editor's status bar names
    /// the file and its size for a few seconds (`showExportNotice`).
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
        (presentingViewController as? EditorViewController)?.showExportNotice(wrote: url)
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
