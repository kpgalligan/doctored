import AppKit

/// Select > Color Range. Preview is candidate coverage before the requested
/// combination; the captured document/selection is reused and checked on Apply.
/// The Select popup lists, in order, Sampled Colors, the six hue presets,
/// Highlights, Midtones, Shadows, Skin Tones, Out Of Gamut, then Custom
/// Lightness; the dialog's values open as the last Apply left them
/// (`ColorRangeDialogOptions`).
///
/// The grid shows only the rows the chosen range uses (`updateControls`), and
/// its right-hand column ends at the coverage well's edge. The two wells grow
/// with the editor window up to `wellMaximum` while the sheet stays inside the
/// window for every range (`fitWells`). The coverage preview computes on a copy
/// reduced to the well's pixel size (`ColorRangePreviewSource`, built once off
/// main; a request made before it is ready waits for it), keeps
/// the last coverage on screen with a spinner while the next one renders, and
/// shows one line of text in its empty well. Out Of Gamut previews at full size.
/// Apply always computes on the captured full-size document.
final class ColorRangeSheetController: NSViewController {
    private weak var editor: EditorViewController?
    let capture: SelectionCapture
    private let sourceView = SelectionPreviewView(frame: .zero)
    private let maskView = SelectionPreviewView(frame: .zero)
    private let ranges = ["sampled"] + ColorRangeParameters.hueRanges
        + ["highlights", "midtones", "shadows", ColorRangeParameters.skinTones,
           ColorRangeGamut.range, "tonal"]
    private let rangePopup = NSPopUpButton()
    private let modePopup = NSPopUpButton()
    private var samples: [[Int]] = []
    private var samples16: [[Int]] = []
    /// The canvas pixel each sample was taken at, parallel to the samples
    /// (Localized Color Clusters' points).
    private var points: [[Int]] = []
    private let invertBox = NSButton(checkboxWithTitle: "Invert", target: nil, action: nil)
    private let localizedBox = NSButton(
        checkboxWithTitle: "Localized color clusters", target: nil, action: nil)
    private var clusterRangeField: NSTextField!
    private let sampleLabel = NSTextField(labelWithString: "No colors sampled")
    private let status = NSTextField(wrappingLabelWithString: "")
    private var toleranceField: NSTextField!
    private var softnessField: NSTextField!
    private var lowerField: NSTextField!
    private var upperField: NSTextField!
    /// Skin Tones' Fuzziness (0–200), shown only for Skin Tones.
    private var fuzzinessField: NSTextField!
    private let toleranceLabel = fieldLabel("Tolerance ΔE:")
    private let softnessLabel = fieldLabel("Softness:")
    private let lowerLabel = fieldLabel("Lower L*:")
    private let upperLabel = fieldLabel("Upper L*:")
    private let fuzzinessLabel = fieldLabel("Fuzziness:")
    private let clusterRangeLabel = fieldLabel("Range %:")
    private var grid: NSGridView!
    private var applyButton: NSButton!
    private let renderer = PreviewRenderer()
    private var previewToken: RasterJobControl?
    private var previewGeneration = 0
    /// The generation whose compute last produced an image.
    private let previewStamp = RefinementPreviewStamp()
    /// The generation whose compute last returned, image or not.
    private let previewFinished = RefinementPreviewStamp()
    /// The reduced preview source, when the canvas is larger than the well's pixels.
    private var previewLoader: ProxySourceLoader<ColorRangePreviewBuild>?
    /// A request waits for the reduced source; its arrival requests again.
    private var previewHeld = false

    init(editor: EditorViewController, document: ImageDocument) throws {
        self.editor = editor
        capture = try SelectionCapture(document: document)
        super.init(nibName: nil, bundle: nil)
        sourceView.image = capture.source?.makeCGImage(in: capture.doc.colorSpace)
        sourceView.onPoint = { [weak self] point in self?.sample(point) }
        sourceView.onOptionPoint = { [weak self] point in self?.removeSample(near: point) }
        sourceView.identifier = NSUserInterfaceItemIdentifier("colorRange.source")
        maskView.identifier = NSUserInterfaceItemIdentifier("colorRange.coverage")
        renderer.onRender = { [weak self] image in self?.previewLanded(image) }
    }
    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("ColorRangeSheetController does not support NSCoder") }

    override func loadView() {
        let stored = ToolOptionsStore.shared.colorRangeDialog
        rangePopup.addItems(withTitles: ["Sampled Colors", "Reds", "Yellows", "Greens", "Cyans", "Blues",
                                         "Magentas", "Highlights", "Midtones", "Shadows", "Skin Tones",
                                         "Out Of Gamut", "Custom Lightness"])
        rangePopup.identifier = NSUserInterfaceItemIdentifier("colorRange.range")
        rangePopup.target = self
        rangePopup.action = #selector(rangeChanged(_:))
        rangePopup.selectItem(at: ranges.firstIndex(of: stored.range) ?? 0)
        modePopup.addItems(withTitles: ["Replace", "Add", "Subtract", "Intersect"])
        modePopup.identifier = NSUserInterfaceItemIdentifier("colorRange.mode")
        modePopup.selectItem(at: (0..<4).contains(stored.modeIndex) ? stored.modeIndex : 0)
        toleranceField = selectionSheetField(stored.tolerance, identifier: "colorRange.tolerance", target: self, action: #selector(valueChanged(_:)))
        softnessField = selectionSheetField(stored.softness, identifier: "colorRange.softness", target: self, action: #selector(valueChanged(_:)))
        lowerField = selectionSheetField(stored.lower, identifier: "colorRange.lower", target: self, action: #selector(valueChanged(_:)))
        upperField = selectionSheetField(stored.upper, identifier: "colorRange.upper", target: self, action: #selector(valueChanged(_:)))
        clusterRangeField = selectionSheetField(stored.clusterRange, identifier: "colorRange.clusterRange", target: self, action: #selector(valueChanged(_:)))
        fuzzinessField = selectionSheetField(stored.fuzziness, identifier: "colorRange.fuzziness", target: self, action: #selector(valueChanged(_:)))
        for (box, id, on) in [(invertBox, "colorRange.invert", stored.invert),
                              (localizedBox, "colorRange.localized", stored.localized)] {
            box.identifier = NSUserInterfaceItemIdentifier(id)
            box.target = self
            box.action = #selector(valueChanged(_:))
            box.state = on ? .on : .off
        }
        setToolTips()
        let selectLabel = fieldLabel("Select:"), combineLabel = fieldLabel("Combine:")
        let grid = NSGridView(views: [
            [selectLabel, rangePopup, combineLabel, modePopup],
            [toleranceLabel, toleranceField, softnessLabel, softnessField],
            [lowerLabel, lowerField, upperLabel, upperField],
            [fuzzinessLabel, fuzzinessField, NSGridCell.emptyContentView, NSGridCell.emptyContentView],
            [invertBox, localizedBox, clusterRangeLabel, clusterRangeField],
        ])
        grid.rowSpacing = 10
        grid.columnSpacing = 10
        // Fixed label, label and field columns; the control column takes the
        // slack, so the right-hand column always ends at the previews' edge.
        for (index, width) in [(0, CGFloat(106)), (2, 76), (3, 110)] {
            grid.column(at: index).width = width
            grid.column(at: index).xPlacement = .trailing
        }
        grid.cell(for: invertBox)?.xPlacement = .leading
        self.grid = grid
        let clear = StickerButton(title: "Clear Samples", style: .secondary,
                                  target: self, action: #selector(clearSamples(_:)))
        clear.identifier = NSUserInterfaceItemIdentifier("colorRange.clear")
        clear.setContentHuggingPriority(.required, for: .horizontal)
        clear.setContentCompressionResistancePriority(.required, for: .horizontal)
        sampleLabel.font = DS.mono(11)
        sampleLabel.lineBreakMode = .byTruncatingTail
        sampleLabel.setContentHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        sampleLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let samplesRow = NSStackView(views: [sampleLabel, clear])
        samplesRow.orientation = .horizontal
        samplesRow.distribution = .fill
        status.font = DS.sans(11)
        status.textColor = DS.textMuted
        status.preferredMaxLayoutWidth = 510
        let previews = selectionPreviewRow(sourceView, maskView)
        let content = NSStackView(views: [previews, samplesRow, grid, status])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 12
        grid.widthAnchor.constraint(equalTo: previews.widthAnchor).isActive = true
        samplesRow.widthAnchor.constraint(equalTo: previews.widthAnchor).isActive = true
        applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        updateReadout()
        updateControls()
        view = makeSheetView(title: "Color Range",
            hint: "Click the image to sample a color; Option-click removes the nearest sample.",
            content: content, buttonRow: makeButtonRow(
                cancel: sheetCancelButton(target: self, action: #selector(cancelClicked(_:))),
                apply: applyButton), width: 556)
        fitWells()
        startPreviewLoader()
        requestPreview()
    }

    /// The largest wells: twice the default on each side.
    static let wellMaximum = CGSize(width: 500, height: 376)

    /// The wells for `room` (the editor window's room for a sheet) when the card outside them
    /// takes `chrome`: the scale s = min((room.width − chrome.width) / 2 / 250, (room.height −
    /// chrome.height) / 188), clamped to 1…2 (2 is `wellMaximum`), gives (⌊250 s⌋, ⌊188 s⌋).
    static func wellSize(room: CGSize, chrome: CGSize) -> CGSize {
        let base = SelectionPreviewView.size
        let across = (room.width - chrome.width) / 2 / base.width
        let down = (room.height - chrome.height) / base.height
        let scale = min(max(min(across, down), 1), wellMaximum.width / base.width)
        return CGSize(width: floor(base.width * scale), height: floor(base.height * scale))
    }

    /// Sizes both wells for the editor window (`LiquifySheetController.sheetRoom(in:)`, a
    /// 1280 × 720 window's room when there is none). The chrome's height is the card's tallest
    /// fitting height over the 13 ranges with a three-line status, less the default well, so the
    /// sheet fits the window whichever range is chosen; its width is the card's insets and the
    /// previews' 12 pt gap (`selectionPreviewRow`). The card then takes the wells' width and its
    /// fitting height at the stored range.
    private func fitWells() {
        guard let card = view as? SheetCardView else { return }
        let stored = rangePopup.indexOfSelectedItem
        status.stringValue = "M\nM\nM"
        var tallest: CGFloat = 0
        for index in 0..<rangePopup.numberOfItems {
            rangePopup.selectItem(at: index)
            updateControls()
            card.layoutSubtreeIfNeeded()
            tallest = max(tallest, card.fittingSize.height)
        }
        let chrome = CGSize(width: 2 * sheetInset + 12,
                            height: tallest - SelectionPreviewView.size.height)
        let well = Self.wellSize(room: LiquifySheetController.sheetRoom(in: editor?.view.window),
                                 chrome: chrome)
        sourceView.wellSize = well
        maskView.wellSize = well
        card.cardWidth = 2 * well.width + chrome.width
        status.preferredMaxLayoutWidth = 2 * well.width + 12
        rangePopup.selectItem(at: stored)
        updateControls()
        status.stringValue = ""
        card.layoutSubtreeIfNeeded()
        card.setFrameSize(NSSize(width: card.cardWidth, height: card.fittingSize.height))
    }

    /// The reduced preview source at twice the coverage well's size, built off main once the well
    /// has its size; none when the canvas already fits.
    private func startPreviewLoader() {
        guard let size = ColorRangePreviewSource.size(
            width: capture.doc.width, height: capture.doc.height, well: maskView.wellSize) else { return }
        let capture = capture
        previewLoader = ProxySourceLoader(
            build: {
                ColorRangePreviewBuild(source: try? ColorRangePreviewSource(
                    capture: capture, width: size.width, height: size.height))
            },
            onReady: { [weak self] in self?.previewSourceReady() })
    }

    /// The detail a one-line hint leaves out, on the controls it describes.
    private func setToolTips() {
        sourceView.toolTip = "Click to sample a color, up to 32 samples. Option-click removes the "
            + "sample nearest the clicked color."
        maskView.toolTip = "Candidate coverage before combining with the existing selection: white "
            + "selects fully, gray partially."
        rangePopup.toolTip = "Sampled colors, a hue preset, a lightness range, Skin Tones, Out Of "
            + "Gamut or Custom Lightness."
        if let gamut = ranges.firstIndex(of: ColorRangeGamut.range) {
            rangePopup.item(at: gamut)?.toolTip =
                "What View ▸ Gamut Warning flags for the window's proof profile."
        }
        modePopup.toolTip = "How the candidate coverage combines with the existing selection."
        let tips: [(views: [NSView], tip: String)] = [
            ([toleranceLabel, toleranceField],
             "Lab ΔE76 distance from a sampled color, in the document profile (0–200)."),
            ([softnessLabel, softnessField], "A soft edge past Tolerance or the L* bounds (0–100)."),
            ([lowerLabel, lowerField, upperLabel, upperField], "Custom Lightness: the L* range selected (0–100)."),
            ([fuzzinessLabel, fuzzinessField], "Skin Tones: Lab ΔE76 within 18 of a skin color, then a "
                + "soft edge 0.25 × Fuzziness wide (0–200)."),
            ([localizedBox, clusterRangeLabel, clusterRangeField], "Weights each sample by distance from "
                + "where it was taken, within Range % of the longer side."),
        ]
        for (views, tip) in tips { for view in views { view.toolTip = tip } }
    }

    var parameters: ColorRangeParameters {
        let range = ranges[max(0, rangePopup.indexOfSelectedItem)]
        return ColorRangeParameters(range: range, samples: samples,
            samples16: capture.doc.isHighDepth ? samples16 : nil,
            tolerance: Double(toleranceField.stringValue) ?? .nan,
            softness: Double(softnessField.stringValue) ?? .nan,
            lower: Double(lowerField.stringValue) ?? .nan, upper: Double(upperField.stringValue) ?? .nan,
            invert: invertBox.state == .on,
            localized: range == "sampled" && localizedBox.state == .on,
            clusterRange: Double(clusterRangeField.stringValue) ?? .nan, points: points,
            fuzziness: Double(fuzzinessField.stringValue) ?? .nan)
    }

    /// Appends one (colour, point) pair; an exact repeat of both is skipped.
    private func appendSample(_ value: [Int], at point: CGPoint, to list: inout [[Int]]) {
        let pixel = [Int(point.x), Int(point.y)]
        guard !zip(list, points).contains(where: { $0 == value && $1 == pixel }) else { return }
        list.append(value)
        points.append(pixel)
    }

    /// The colour a click at `point` reads: native codes at high depth, RGB at 8 bits; nil for a
    /// transparent pixel or a failed read (whose sentence goes to the status line).
    private func sampledValue(at point: CGPoint) -> [Int]? {
        if capture.doc.isHighDepth {
            do {
                // The retained projection of the captured document, never
                // another document's. A float document reads its own
                // render: the sample reply's `center_display_codes` is the R1
                // display copy Color Range compares.
                let float = capture.doc.isFloat
                let read = try ScopedAnalysisRead(source: capture.doc, scope: .composite, selection: nil,
                    point: (Int(point.x), Int(point.y)),
                    projection: float ? nil : editor?.document.flatMap {
                        capture.isCurrent(in: $0) ? $0.retainedPrecisionProjection : nil
                    })
                let report = try read.run()
                let key = float ? "center_display_codes" : "center_rgba_codes"
                guard let rgba = report[key] as? [NSNumber], rgba.count == 4, rgba[3].intValue > 0 else { return nil }
                return rgba.prefix(3).map(\.intValue)
            } catch {
                status.stringValue = error.localizedDescription
                return nil
            }
        }
        guard let rgba = capture.source?.pixelRGBA(x: Int(point.x), y: Int(point.y)), rgba.a > 0 else { return nil }
        return [Int(rgba.r), Int(rgba.g), Int(rgba.b)]
    }

    func sample(_ point: CGPoint) {
        let highDepth = capture.doc.isHighDepth
        guard (highDepth ? samples16 : samples).count < 32, let value = sampledValue(at: point) else {
            NSSound.beep()
            return
        }
        if highDepth {
            appendSample(value, at: point, to: &samples16)
        } else {
            appendSample(value, at: point, to: &samples)
        }
        rangePopup.selectItem(at: 0)
        updateReadout()
        requestPreview()
    }

    /// An Option-click on the Captured image: removes the sample whose colour is nearest the
    /// clicked pixel's (the latest of a tie) with its point. Beeps when there is no sample or the
    /// pixel cannot be read.
    func removeSample(near point: CGPoint) {
        let highDepth = capture.doc.isHighDepth
        let list = highDepth ? samples16 : samples
        guard !list.isEmpty, let value = sampledValue(at: point) else {
            NSSound.beep()
            return
        }
        var nearest = 0, best = Int.max
        for (index, entry) in list.enumerated() {
            let distance = zip(entry, value).reduce(0) { $0 + ($1.0 - $1.1) * ($1.0 - $1.1) }
            if distance <= best { best = distance; nearest = index }
        }
        if highDepth { samples16.remove(at: nearest) } else { samples.remove(at: nearest) }
        if nearest < points.count { points.remove(at: nearest) }
        rangePopup.selectItem(at: 0)
        updateReadout()
        requestPreview()
    }

    /// "No colors sampled", or the count and the last sample's codes.
    private func updateReadout() {
        let highDepth = capture.doc.isHighDepth
        let list = highDepth ? samples16 : samples
        guard let last = list.last, last.count == 3 else {
            sampleLabel.stringValue = "No colors sampled"
            return
        }
        let count = list.count == 1 ? "1 color" : "\(list.count) colors"
        let codes = highDepth ? (capture.doc.isLab ? "L*a*b* codes" : "native RGB") : "last RGB"
        sampleLabel.stringValue = "\(count); \(codes) \(last[0]), \(last[1]), \(last[2])"
    }

    /// Shows only the rows the chosen range uses: Tolerance and Localized
    /// Color Clusters for Sampled Colors; Softness for Sampled Colors,
    /// Highlights, Midtones, Shadows and Custom Lightness (`coreParameters`
    /// sends it for each); the L* bounds for Custom Lightness; Fuzziness for
    /// Skin Tones.
    private func updateControls() {
        let range = ranges[max(0, rangePopup.indexOfSelectedItem)]
        let sampled = range == "sampled", lightness = range == "tonal"
        let skin = range == ColorRangeParameters.skinTones
        let softness = sampled || lightness || ["highlights", "midtones", "shadows"].contains(range)
        let cells: [(views: [NSView], shown: Bool)] = [
            ([toleranceLabel, toleranceField], sampled),
            ([softnessLabel, softnessField], softness),
            ([lowerLabel, lowerField, upperLabel, upperField], lightness),
            ([fuzzinessLabel, fuzzinessField], skin),
            ([localizedBox, clusterRangeLabel, clusterRangeField], sampled),
        ]
        // Rows first: a grid row's hidden flag sets its views' too.
        grid.row(at: 1).isHidden = !(sampled || softness)
        grid.row(at: 2).isHidden = !lightness
        grid.row(at: 3).isHidden = !skin
        for (views, shown) in cells { for view in views { view.isHidden = !shown } }
        clusterRangeField.isEnabled = sampled && localizedBox.state == .on
        applyButton.isEnabled = (try? parameters.validated()) != nil
    }

    /// The well is busy and, while it has no image, says so.
    private func showComputing() {
        maskView.isBusy = true
        maskView.emptyText = "Computing coverage…"
    }

    func requestPreview() {
        previewGeneration += 1
        let generation = previewGeneration, stamp = previewStamp, finished = previewFinished
        previewHeld = false
        updateControls()
        previewToken?.cancel()
        maskView.isBusy = false
        guard let parameters = try? parameters.validated(), let source = capture.source else {
            maskView.image = nil
            let range = ranges[max(0, rangePopup.indexOfSelectedItem)]
            if range == "sampled", (capture.doc.isHighDepth ? samples16 : samples).isEmpty {
                maskView.emptyText = "Click the image to sample a color"
                status.stringValue = ""
            } else {
                maskView.emptyText = "Enter valid values to see coverage"
                status.stringValue = "Choose valid values and sample at least one color for Sampled Colors."
            }
            return
        }
        do {
            if parameters.isOutOfGamut {
                try requestOutOfGamutPreview(parameters, generation: generation, stamp: stamp,
                                             finished: finished)
                return
            }
            if let loader = previewLoader, loader.source == nil {
                previewHeld = true
                showComputing()
                return
            }
            // The reduced copy when there is one; its scaled points stay local to this request.
            let reduced = previewLoader?.source?.source
            let scaled = reduced?.scaled(parameters, canvasWidth: capture.doc.width,
                                         canvasHeight: capture.doc.height) ?? parameters
            let doc = reduced?.doc ?? capture.doc
            let width = reduced?.width ?? capture.doc.width, height = reduced?.height ?? capture.doc.height
            if let native = doc.precision {
                let work = try NativeSelectionWork(source: native, width: width, height: height,
                    operation: ["kind": "color_range", "params": scaled.nativeCoreParameters])
                let reservation = try SelectionWorkBudget.reservePreview(bytes: work.scratchEstimate + UInt64(work.width * work.height) * 4,
                    outputBytes: UInt64(work.width * work.height) * 4)
                let token = reservation.control; previewToken = token; renderer.cancelCompute = { token.cancel() }
                let own = work.scratchEstimate + UInt64(work.width * work.height) * 4
                renderer.request {
                    defer { finished.set(generation) }
                    return reservation.run { token in
                        guard let mask = try? work.compute(control: token, ownReservation: own), !token.isCancelled else { return nil }
                        stamp.set(generation)
                        return CanvasSelection.grayImage(mask.map { UInt8((UInt32($0) + 128) / 257) }, work.width, work.height)
                    }
                }
                showComputing()
                status.stringValue = "Native samples and 65,536-level coverage; this mask image is a display preview."
                return
            }
            let image = reduced?.source ?? source
            let reservation = try SelectionWorkBudget.reservePreview(
                bytes: UInt64(width * height) * 6 + 262_144,
                outputBytes: UInt64(width * height))
            let token = reservation.control
            previewToken = token
            renderer.cancelCompute = { token.cancel() }
            let core = scaled.coreParameters
            renderer.request {
                defer { finished.set(generation) }
                return reservation.run { token in
                    guard let mask = try? doc.colorRange(source: image, parameters: core, control: token),
                          !token.isCancelled else { return nil }
                    stamp.set(generation)
                    return CanvasSelection.grayImage(mask, width, height)
                }
            }
            showComputing()
            status.stringValue = "White selects fully; gray selects partially. Transparent pixels remain outside."
        } catch {
            maskView.image = nil
            maskView.isBusy = false
            maskView.emptyText = "Coverage preview unavailable"
            applyButton.isEnabled = false
            status.stringValue = error.localizedDescription
        }
    }

    /// Main: a render was delivered. Only the current request's own return ends
    /// the spinner; its image is shown, or the well says it could not be computed.
    private func previewLanded(_ image: CGImage?) {
        let current = previewGeneration
        let finished = previewFinished.value == current
        if finished { maskView.isBusy = false }
        guard previewStamp.value == current else {
            if finished {
                maskView.image = nil
                maskView.emptyText = "Coverage could not be computed"
            }
            return
        }
        guard let document = editor?.document, capture.isCurrent(in: document) else {
            maskView.image = nil; maskView.isBusy = false; applyButton?.isEnabled = false
            maskView.emptyText = "Coverage preview unavailable"
            status.stringValue = "The image, target or selection changed. Reopen Color Range."
            return
        }
        maskView.image = image
        if image == nil { maskView.emptyText = "Coverage could not be computed" }
    }

    /// Main: the reduced source arrived; a request held for it runs now.
    private func previewSourceReady() {
        guard previewHeld else { return }
        requestPreview()
    }

    /// Out Of Gamut's preview: the final's own input and core call, reserved through
    /// `SelectionWorkBudget` and run as its own lease, since the export charges its scratch.
    private func requestOutOfGamutPreview(_ parameters: ColorRangeParameters, generation: Int,
                                          stamp: RefinementPreviewStamp,
                                          finished: RefinementPreviewStamp) throws {
        guard let document = editor?.document else { return }
        try capture.requireCurrent(in: document)
        let setup = try ColorRangeGamut.setup(window: editor?.proofDisplay.setup)
        let input = try ColorRangeGamutInput(capture: capture, document: document, setup: setup)
        let width = capture.doc.width, height = capture.doc.height, invert = parameters.invert
        let reservation = try SelectionWorkBudget.reservePreview(
            bytes: input.reservationBytes, outputBytes: UInt64(width * height))
        let token = reservation.control
        previewToken = token
        renderer.cancelCompute = { token.cancel() }
        renderer.request {
            defer { finished.set(generation) }
            return reservation.runAsOwnLease { token in
                guard case .mask(let mask)? = try? input.coverage(invert: invert, control: token),
                      !token.isCancelled else { return nil }
                stamp.set(generation)
                return CanvasSelection.grayImage(mask, width, height)
            }
        }
        showComputing()
        status.stringValue = input.isCmyk
            ? "Proof profile: \(setup.profileName). A CMYK document is all in gamut, so nothing is selected."
            : "Proof profile: \(setup.profileName). White is out of gamut, as View ▸ Gamut Warning flags it."
    }

    @objc private func rangeChanged(_ sender: Any?) { requestPreview() }
    @objc private func valueChanged(_ sender: Any?) { requestPreview() }
    @objc private func clearSamples(_ sender: Any?) {
        samples = []; samples16 = []; points = []
        updateReadout()
        requestPreview()
    }
    @objc func applyClicked(_ sender: Any?) {
        // End a typed value's edit while the sheet owns its renderer, so the cancel below
        // drops the preview its action asks for.
        view.window?.makeFirstResponder(nil)
        guard let parameters = try? parameters.validated() else { NSSound.beep(); return }
        let mode: SelectionCombineMode = [.replace, .add, .subtract, .intersect][max(0, modePopup.indexOfSelectedItem)]
        saveDialogOptions()
        renderer.cancel()
        dismiss(self)
        editor?.applyColorRange(capture, parameters: parameters, mode: mode)
    }
    @objc func cancelClicked(_ sender: Any?) {
        view.window?.makeFirstResponder(nil)
        renderer.cancel()
        dismiss(self)
    }

    /// The dialog's values for the next open; a disabled field left
    /// unparsable keeps its stored value.
    private func saveDialogOptions() {
        var options = ToolOptionsStore.shared.colorRangeDialog
        options.range = ranges[max(0, rangePopup.indexOfSelectedItem)]
        options.modeIndex = max(0, modePopup.indexOfSelectedItem)
        options.invert = invertBox.state == .on
        options.localized = localizedBox.state == .on
        let value = { (field: NSTextField, kept: Double) in Double(field.stringValue).flatMap { $0.isFinite ? $0 : nil } ?? kept }
        options.tolerance = value(toleranceField, options.tolerance)
        options.softness = value(softnessField, options.softness)
        options.lower = value(lowerField, options.lower)
        options.upper = value(upperField, options.upper)
        options.clusterRange = value(clusterRangeField, options.clusterRange)
        options.fuzziness = value(fuzzinessField, options.fuzziness)
        ToolOptionsStore.shared.colorRangeDialog = options
    }
}
