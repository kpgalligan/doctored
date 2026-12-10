import AppKit

// `LevelsAdjustmentEditor` is the Levels dialog in all three `AdjustmentSheetMode`s — Image ▸
// Adjustments ▸ Levels… (⌘L, `showLevels`) and the adjustment layer's create/edit
// (`AdjustmentLayerSheetController.make` routes `.levels` there; `opHasDialog` names it) — on
// `CurvesAdjustmentSheetController`'s lifecycle and per-mode commit: a Channel popup (hidden for a
// destructive scalar target), then one tone grid — the input histogram (its display follows the
// channel; Black, White and midtone markers from the stage), the After plot, input Black/White
// (`ClipTrackingSlider`, ⌥-drag clipping, 0…1 so each knob sits on the plot's x for its value)
// and Gamma (`LevelsGammaScale`: fine around 1; an unmoved knob never rewrites the gamma), Output
// Black/White — then `FineToneControls(id: "levels")` over the current stage, closed behind its
// disclosure (`tone.levels.disclosure`), then one action row: the Auto buttons (create/edit only:
// Auto Tone / Auto Color, ids `levels-auto-tone`, `levels-auto-color`, disabled at float; on a Lab
// Color layer Auto Tone stretches Lightness alone and Auto Color is disabled, #1 Lab phase 2f —
// `LevelsAuto` over the scoped-analysis `auto`, whose scope the editor captures at init beside
// `Histogram.sheetPlan`) with Reset at its trailing end, and under it the Auto status on its own
// wrapping line (`levels-auto-status`, hidden while empty); the 8-bit destructive commit is
// `capture.adjustmentImage(op: "levels")` recorded as the flat `apply_filter` levels step, 16 bits
// the precision session.
//
// The editor's members `plot`, `precisionSession`, `renderer`, `blackLabel`, `whiteLabel`,
// `gammaLabel`, `stages`, `gammaSlider`, `feedback` and the ids `levels-*` and `tone.levels.*` are
// what `scripts/selected-tone-probe`, `native-selection-probe` and
// `jobs-probe/ui_levels_dialog.swift` read; `levels-histogram` (the input plot) is the demo
// driver's.

/// The Levels dialog, in all three of `AdjustmentSheetMode`'s modes: Image ▸
/// Adjustments ▸ Levels… (`.destructive`) and the adjustment layer's create
/// and edit dialogs. A Channel popup picks the stage — RGB (the
/// composite) or Red, Green, Blue — and the input Black/White/Gamma and the
/// Output Black/White sliders edit that stage; the core applies each
/// channel's stage before the composite's (`core/src/adjust_levels.rs`).
///
/// The lifecycle and the per-mode commit are `CurvesAdjustmentSheetController`'s
/// verbatim: the plane capture taken at init (destructive), the histogram of
/// the tones Apply rewrites (the layer, or the backdrop below an adjustment
/// layer), the captured in-context preview of the exact op Apply commits,
/// one undo step, Cancel = drop the preview — and at 16 bits the precision
/// session. The destructive commit is recorded as the flat `apply_filter`
/// levels step (`r`/`g`/`b` as objects beside the scalars).
///
/// A scalar target (a mask, a colour plane, an alpha channel) has one gray
/// value per pixel, so the popup is hidden there and only the composite
/// stage is edited.
///
/// The create and edit modes also carry Auto Tone / Auto Color
/// (`LevelsAuto`): measured once per click over the backdrop the plot shows,
/// they replace all four stages; Apply commits them like any slider edit.
final class LevelsAdjustmentEditor: NSViewController {
    private let document: ImageDocument
    private weak var canvas: ImageCanvasView?
    private let mode: AdjustmentSheetMode
    private let baseDoc: RasterDocument?
    /// The destructive arm's plane capture (nil in `.create` / `.edit`).
    private let capture: OperationCapture?
    private let aboveIndex: Int
    private let renderer = PreviewRenderer()
    private let precisionSession: PrecisionAdjustmentSession?
    /// The 8-bit reduced interims a drag shows (`AdjustmentInterim`): the create and edit
    /// stack's divisor, and the destructive arm's reduced capture; nil where the dialog
    /// previews at full size only.
    private let interimDivisor: Int?
    private let reducedCapture: ProxySourceLoader<OperationCapture>?
    /// The ⌥-drag Black/White display and the After plot.
    private let feedback: ToneSheetFeedback
    var onCommitted: ((Int) -> Void)?

    /// The params Apply merges into: an edited layer's own (so keys this
    /// build does not read survive), a preset's, or none.
    private let original: [String: Any]
    private var stages: [LevelsChannel: LevelsStage]
    private var channel: LevelsChannel = .rgb
    /// A mask, colour-plane or channel target: the composite stage only.
    private let scalarTarget: Bool
    /// #1: a CMYK document — the CMYK, Cyan, Magenta, Yellow and Black
    /// stages on ink, with the histogram of L per ink, Auto and Auto Options,
    /// the three eyedroppers and CMYK presets (phase 5, `CmykToneTools.swift`).
    private let cmyk: Bool
    private let channels: [LevelsChannel]
    /// #1 phase 5: a CMYK document's histogram and its tool row.
    private var cmykHistogram: CmykHistogram?
    private var cmykTools: CmykToneControls?

    /// What the Auto buttons measure, captured at init beside the
    /// plot's own plan (`Histogram.sheetPlan`); nil in `.destructive`.
    private struct AutoScope {
        let source: RasterDocument
        let below: Int
        let insert: (anchor: Int, position: LayerInsertPosition)?
        let selection: CanvasSelection?
        let coverage: [UInt8]?
    }
    private let autoScope: AutoScope?

    private let channelPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let plot = HistogramView(frame: .zero)
    // Black and White run 0…1, the plot's own input scale, so each knob sits
    // over the plot's x for its value; `sliderChanged` stops Black at 0.99
    // and White at 0.01.
    private let blackSlider = ClipTrackingSlider(value: 0, minValue: 0, maxValue: 1,
                                                 target: nil, action: nil)
    private let whiteSlider = ClipTrackingSlider(value: 1, minValue: 0, maxValue: 1,
                                                 target: nil, action: nil)
    // Gamma's position, −1…1 through `LevelsGammaScale`: 0.1, 1 and 10 at
    // the left edge, the centre and the right edge, most travel near 1.
    private let gammaSlider = NSSlider(value: 0, minValue: -1, maxValue: 1, target: nil, action: nil)
    /// The position `showStage` last put on `gammaSlider`: a slider action at
    /// that position is a click that moved nothing, so it never rewrites a
    /// gamma the scale cannot show exactly.
    private var shownGammaPosition: Double = 0
    private let outputBlackSlider = NSSlider(value: 0, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let outputWhiteSlider = NSSlider(value: 1, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let blackLabel = NSTextField(labelWithString: "0.00")
    private let whiteLabel = NSTextField(labelWithString: "1.00")
    private let gammaLabel = NSTextField(labelWithString: "1.00")
    private let outputBlackLabel = NSTextField(labelWithString: "0.00")
    private let outputWhiteLabel = NSTextField(labelWithString: "1.00")
    private var fineControls: FineToneControls?
    private var didRequestInitialPreview = false
    /// The saved-preset row.
    private var presetControl: AdjustmentPresetControl?
    private lazy var autoToneButton = StickerButton(
        title: LevelsAutoMode.tone.displayName, style: .secondary, target: self,
        action: #selector(autoClicked(_:)))
    private lazy var autoColorButton = StickerButton(
        title: LevelsAutoMode.color.displayName, style: .secondary, target: self,
        action: #selector(autoClicked(_:)))
    /// Auto Tone and Auto Color, at the leading end of the action row.
    private let autoGroup = NSStackView()
    private let autoStatus = NSTextField(wrappingLabelWithString: "")

    /// The content's width: the sheet less its insets, which the tone grid fills.
    private static let contentWidth = sheetWidth - 2 * sheetInset
    /// The tone grid's slider column: the content less the 106 pt label
    /// column, the 52 pt readouts and the grid's two 12 pt column gaps.
    private static let toneSliderWidth = contentWidth - 106 - 52 - 2 * 12

    /// `preset` prefills a `.create` dialog (Layer ▸ New Adjustment Layer ▸
    /// From Photoshop Preset…); it is ignored in every other mode and when it
    /// is not a levels payload.
    init(
        document: ImageDocument, canvas: ImageCanvasView,
        mode: AdjustmentSheetMode, preset: AdjustmentLayerPayload? = nil
    ) {
        self.document = document
        self.canvas = canvas
        self.mode = mode
        self.baseDoc = document.doc
        self.aboveIndex = document.activeLayerIndex
        let destructive: Bool
        switch mode {
        case .destructive:
            destructive = true
            capture = document.captureOperation(previewBase: canvas.channelDisplay?.baseKind)
            original = [:]
        case .create:
            destructive = false
            capture = nil
            original = preset?.op == AdjustmentLayerOp.levels.rawValue ? preset?.params ?? [:] : [:]
        case .edit(_, let payload):
            destructive = false
            capture = nil
            original = payload.params
        }
        stages = LevelsMeta.stages(in: original)
        precisionSession = PrecisionAdjustmentSession(document, canvas: canvas, mode: mode)
        interimDivisor = precisionSession == nil && !destructive ? AdjustmentInterim.divisor(for: baseDoc) : nil
        reducedCapture = precisionSession == nil ? AdjustmentInterim.reducedCapture(of: capture) : nil
        let target = capture?.target ?? precisionSession?.histogramCapture.target
        scalarTarget = destructive && target.map { $0 != .layer } == true
        // A mask is gray coverage at every mode, so it keeps the gray channel, histogram and Auto.
        cmyk = document.doc?.isCmyk == true && !scalarTarget
        // A Lab layer lists Lightness, a and b (#1 Lab phase 2c).
        channels = LevelsChannel.cases(cmyk: cmyk,
                                       lab: document.doc?.isLab == true && !scalarTarget)
        channel = channels[0]
        let composite = canvas.channelDisplay?.replacesComposite != true
        let byteComposite = !destructive || (capture?.previewBase == .composite && capture?.target == .layer)
        feedback = ToneSheetFeedback(active: composite
            && (precisionSession.map(\.supportsCompositeFeedback) ?? byteComposite))
        autoScope = Self.autoScope(document, mode: mode, above: aboveIndex,
            source: precisionSession?.histogramCapture.facade ?? baseDoc,
            precisionSelection: precisionSession?.histogramCapture.selection,
            typed: precisionSession != nil)
        super.init(nibName: nil, bundle: nil)
        precisionSession?.feedback = feedback
        // The tones the sliders move, captured once and OFF the main thread
        // (`Histogram.loadForSheet`): the layer Apply rewrites, or the
        // backdrop below an adjustment layer rather than the composite that
        // already carries its correction. A CMYK document's is the core's
        // histogram of L per ink (`CmykToneControls`), read in `loadView`.
        if cmyk {
            let scope = CmykTone.scope(document, mode: mode, activeLayer: aboveIndex)
            cmykTools = CmykToneControls(document: document, canvas: canvas, scope: scope.request,
                                         coverage: scope.coverage)
        } else { Histogram.loadForSheet(
            document, mode: mode, destructiveLayer: destructive ? document.activeLayerIndex : nil,
            destructiveSource: capture?.source, precisionCapture: precisionSession?.histogramCapture
        ) { [weak self] bins in
            self?.plot.bins = bins
        } onFailure: { [weak self] reason in
            self?.plot.unavailableReason = reason
        } }
        renderer.onRender = { [weak self] cgImage in
            self?.feedback.present(cgImage, on: self?.canvas)
        }
    }

    /// The backdrop the plot counts (create: where the new layer lands, gated
    /// by the selection it captured — the typed capture's at 16 bits, the
    /// mode's bytes at 8; edit: below the layer, which brings its own mask).
    private static func autoScope(
        _ document: ImageDocument, mode: AdjustmentSheetMode, above: Int,
        source: RasterDocument?, precisionSelection: CanvasSelection?, typed: Bool
    ) -> AutoScope? {
        if case .destructive = mode { return nil }
        let plan = Histogram.sheetPlan(document, mode: mode, destructiveLayer: nil)
        guard let source,
              let below = LevelsAuto.backdrop(plan.source, layerCount: source.layerCount)
        else { return nil }
        guard case .create(let captured) = mode else {
            return AutoScope(source: source, below: below, insert: nil, selection: nil, coverage: nil)
        }
        return AutoScope(source: source, below: below, insert: (above, .above),
            selection: typed ? precisionSelection : nil, coverage: typed ? nil : captured)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("LevelsAdjustmentEditor does not support NSCoder")
    }

    override func loadView() {
        channelPopup.addItems(withTitles: channels.map { $0.title(lab: labLayer) })
        channelPopup.font = DS.sans(13)
        channelPopup.target = self
        channelPopup.action = #selector(channelChanged(_:))
        channelPopup.setAccessibilityIdentifier("levels-channel")
        let channelRow = cardRow(label: "Channel:", control: channelPopup)
        channelRow.isHidden = scalarTarget || document.doc?.isGray == true

        let tone = toneGrid()
        for slider in [blackSlider, whiteSlider] {
            slider.onTrackingEnded = { [weak self] in self?.clipTrackingEnded() }
            if feedback.isActive { slider.toolTip = "⌥-drag to see clipped pixels" }
        }
        blackSlider.setAccessibilityIdentifier("levels-black")
        whiteSlider.setAccessibilityIdentifier("levels-white")
        outputBlackSlider.setAccessibilityIdentifier("levels-output-black")
        outputWhiteSlider.setAccessibilityIdentifier("levels-output-white")
        feedback.afterPlot.setAccessibilityIdentifier("levels-after-histogram")
        plot.setAccessibilityIdentifier("levels-histogram")

        let fine = FineToneControls(
            id: "levels", native: document.doc.isHighDepth,
            parameters: [
                .init(key: "black", title: "Black", range: 0...1),
                .init(key: "white", title: "White", range: 0...1),
                .init(key: "gamma", title: "Gamma", range: 0.1...10, isCode: false),
                .init(key: "output_black", title: "Output black", range: 0...1),
                .init(key: "output_white", title: "Output white", range: 0...1),
            ],
            rows: [.init(title: "Input", count: 3), .init(title: "Output", count: 2)],
            collapsible: true,
            read: { [weak self] in self?.fineValues() ?? [] },
            write: { [weak self] in self?.fineEntered($0) ?? false })
        fineControls = fine

        let resetButton = StickerButton(
            title: "Reset", style: .secondary, target: self, action: #selector(resetClicked(_:)))

        autoToneButton.setAccessibilityIdentifier("levels-auto-tone")
        autoColorButton.setAccessibilityIdentifier("levels-auto-color")
        autoStatus.setAccessibilityIdentifier("levels-auto-status")
        autoStatus.font = DS.sans(12)
        autoStatus.textColor = DS.textMuted
        autoStatus.preferredMaxLayoutWidth = Self.contentWidth
        autoStatus.widthAnchor.constraint(equalToConstant: Self.contentWidth).isActive = true
        let canAuto = document.doc?.isFloat != true && !cmyk
        // A Lab Color layer (#1 Lab phase 2f, `scoped_auto`): Auto Tone stretches Lightness
        // alone; Auto Color refuses.
        let lab = document.doc?.isLab == true
        autoToneButton.isEnabled = canAuto
        autoColorButton.isEnabled = canAuto && !lab
        let what = autoScope?.insert != nil
            ? "the backdrop below the new layer, within the selection that becomes its mask"
            : "the backdrop below this layer, within its mask"
        let points = lab ? "Lightness" : "Per-channel"
        autoToneButton.toolTip = canAuto ? "\(points) black and white points from \(what)"
            : "Auto is unavailable in a 32-bit document"
        autoColorButton.toolTip = lab
            ? "Auto Color is unavailable in a Lab Color document."
            : canAuto ? "Auto Tone plus neutral midtones, from \(what)" : autoToneButton.toolTip
        for button in [autoToneButton, autoColorButton] { autoGroup.addArrangedSubview(button) }
        autoGroup.orientation = .horizontal
        autoGroup.alignment = .centerY
        autoGroup.spacing = 8
        autoGroup.isHidden = autoScope == nil || cmyk
        showAutoStatus("")
        // Reset shares the Auto row, at its trailing end; with the Auto
        // buttons hidden it stands alone there.
        let actionSpacer = NSView()
        actionSpacer.setContentHuggingPriority(.defaultLow - 1, for: .horizontal)
        let actionRow = NSStackView(views: [autoGroup, actionSpacer, resetButton])
        actionRow.orientation = .horizontal
        actionRow.alignment = .centerY
        actionRow.spacing = 8
        actionRow.widthAnchor.constraint(equalToConstant: Self.contentWidth).isActive = true

        // A destructive or new dialog opens on the identity; a reopened layer or a Photoshop
        // preset may not.
        let presets = AdjustmentPresetControl(
            op: .levels, cmyk: cmyk, startsCustom: !LevelsMeta.sameEffect(params, [:]),
            current: { [weak self] in self?.params ?? [:] },
            load: { [weak self] in self?.loadPreset($0) })
        presetControl = presets
        // #1 phase 5: a CMYK document's Auto, Options… and eyedroppers, every mode.
        cmykTools?.onAuto = { [weak self] in self?.cmykAuto($0) }
        cmykTools?.onEyedropper = { [weak self] in self?.cmykEyedropper($0, sample: $1, target: $2) }
        let cmykRow = cmykTools?.row ?? NSStackView()
        let cmykStatus = cmykTools?.statusLabel ?? NSTextField(labelWithString: "")
        cmykRow.isHidden = !cmyk
        cmykStatus.isHidden = !cmyk
        let content = NSStackView(views: [
            presets.row, channelRow, tone, fine, cmykRow, cmykStatus, actionRow, autoStatus,
        ])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 10
        if cmyk {
            cmykHistogram = cmykTools?.loadHistogram()
            if cmykHistogram == nil { plot.unavailableReason = cmykTools?.statusLabel.stringValue }
        }
        showStage()

        let title: String
        switch mode {
        case .destructive: title = AdjustmentLayerOp.levels.displayName
        case .create: title = "New \(AdjustmentLayerOp.levels.displayName) Layer"
        case .edit: title = "\(AdjustmentLayerOp.levels.displayName) Options"
        }
        let cancelButton = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        let applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        // The ⌥ hint is a line of its own: the footnote has about 210 pt beside
        // Cancel and Apply, too little for it.
        view = makeSheetView(
            title: title,
            hint: feedback.isActive ? "⌥-drag Black or White to see clipping." : nil,
            content: precisionSession?.content(content) ?? content,
            buttonRow: makeButtonRow(
                cancel: cancelButton, apply: applyButton,
                leading: [sheetFootnote("gamma > 1 brightens · one undo")]))
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        // The defaults are the identity, but the preview still runs once so a
        // plane target shows its plane and an edited layer its own result.
        guard !didRequestInitialPreview else { return }
        didRequestInitialPreview = true
        FineToneControls.releaseInitialFocus(in: view.window)
        requestPreview()
    }

    /// The input plot, the After plot and the five sliders in one grid. The
    /// plots sit centred in the slider column, `knobThickness` − 2 narrower
    /// than the sliders, so the plot's bars rect (`markerX`) spans exactly the
    /// knob centre's travel: a knob at v sits over the plot's x for v.
    private func toneGrid() -> NSGridView {
        let plotWidth = Self.toneSliderWidth - blackSlider.knobThickness + 2
        let afterPlot = feedback.afterPlot
        for histogram in [plot, afterPlot] {
            histogram.translatesAutoresizingMaskIntoConstraints = false
        }
        NSLayoutConstraint.activate([
            plot.widthAnchor.constraint(equalToConstant: plotWidth),
            plot.heightAnchor.constraint(equalToConstant: 72),
            afterPlot.widthAnchor.constraint(equalToConstant: plotWidth),
            afterPlot.heightAnchor.constraint(equalToConstant: 48),
        ])
        let afterCaption = NSTextField(labelWithString: "After")
        afterCaption.font = DS.sans(11)
        afterCaption.textColor = DS.textMuted
        let empty = NSGridCell.emptyContentView
        let sliders: [(String, NSSlider, NSTextField)] = [
            ("Black:", blackSlider, blackLabel),
            ("White:", whiteSlider, whiteLabel),
            ("Gamma:", gammaSlider, gammaLabel),
            ("Output black:", outputBlackSlider, outputBlackLabel),
            ("Output white:", outputWhiteSlider, outputWhiteLabel),
        ]
        zeroCentred(gammaSlider)
        let sliderRows = sliders.map { label, slider, readout -> [NSView] in
            slider.isContinuous = true
            slider.target = self
            slider.action = #selector(sliderChanged(_:))
            slider.widthAnchor.constraint(equalToConstant: Self.toneSliderWidth).isActive = true
            readout.font = DS.mono(12)
            readout.textColor = DS.textMuted
            readout.alignment = .left
            readout.widthAnchor.constraint(equalToConstant: 52).isActive = true
            return [fieldLabel(label), slider, readout]
        }
        let plotRows: [[NSView]] = [[empty, plot, empty], [afterCaption, afterPlot, empty]]
        let grid = AdjustmentSheet.grid(plotRows + sliderRows)
        for row in 0...1 { grid.cell(atColumnIndex: 1, rowIndex: row).xPlacement = .center }
        // No After plot on a CMYK document: its ⌥ display is the ink's own clipping.
        grid.row(at: 1).isHidden = !feedback.isActive || cmyk
        return grid
    }

    /// The input plot's markers for `stage`: Black, White, and the input its
    /// gamma maps to 0.5 (output = ((x − black) / (white − black))^(1/gamma)).
    private static func markers(_ stage: LevelsStage) -> HistogramView.LevelMarkers {
        HistogramView.LevelMarkers(
            black: stage.black, white: stage.white,
            midtone: stage.black + (stage.white - stage.black) * pow(0.5, stage.gamma))
    }

    /// The Auto status line: hidden while empty, and whenever the Auto buttons are.
    private func showAutoStatus(_ text: String) {
        autoStatus.stringValue = text
        autoStatus.isHidden = text.isEmpty || autoGroup.isHidden
    }

    private var stage: LevelsStage {
        get { stages[channel.slot] ?? .identity }
        set { stages[channel.slot] = newValue }
    }

    /// What the preview runs and Apply commits.
    private var params: [String: Any] { LevelsMeta.merged(stages, into: original) }

    /// A saved preset (or Default) replaces all four stages.
    private func loadPreset(_ payload: AdjustmentLayerPayload) {
        stages = LevelsMeta.stages(in: payload.params)
        showStage()
        requestPreview()
    }

    /// A Lab Color layer's dialog (#1 Lab phase 2c): Lightness, a and b; a mask keeps its gray.
    private var labLayer: Bool { document.doc?.isLab == true && !scalarTarget }

    /// The current stage onto the sliders, readouts, fine fields and plot.
    private func showStage() {
        let stage = self.stage
        blackSlider.doubleValue = stage.black
        whiteSlider.doubleValue = stage.white
        gammaSlider.doubleValue = LevelsGammaScale.position(ofGamma: stage.gamma)
        shownGammaPosition = gammaSlider.doubleValue
        outputBlackSlider.doubleValue = stage.outputBlack
        outputWhiteSlider.doubleValue = stage.outputWhite
        plot.levelMarkers = Self.markers(stage)
        // A Lab layer plots the plane of the codes that holds the stage (Lightness red, a green,
        // b blue); a mask keeps its gray plot.
        plot.display = labLayer && channel == .rgb ? .red : channel.histogramDisplay
        if let cmykHistogram { plot.bins = cmykHistogram.bins(for: channel.rawValue, inkAxis: false) }
        updateValueLabels()
        fineControls?.refresh()
    }

    private func updateValueLabels() {
        let stage = self.stage
        blackLabel.stringValue = String(format: "%.2f", stage.black)
        whiteLabel.stringValue = String(format: "%.2f", stage.white)
        gammaLabel.stringValue = String(format: "%.2f", stage.gamma)
        outputBlackLabel.stringValue = String(format: "%.2f", stage.outputBlack)
        outputWhiteLabel.stringValue = String(format: "%.2f", stage.outputWhite)
    }

    private func fineValues() -> [Double] {
        let stage = self.stage
        return [stage.black, stage.white, stage.gamma, stage.outputBlack, stage.outputWhite]
    }

    /// A fine entry, in the stage's own units; the input points must stay
    /// ordered (the FineToneControls message says so).
    private func fineEntered(_ values: [Double]) -> Bool {
        guard values.count == 5, values[0] < values[1] else { return false }
        var entered = LevelsStage()
        entered.black = values[0]
        entered.white = values[1]
        entered.gamma = values[2]
        entered.outputBlack = values[3]
        entered.outputWhite = values[4]
        stage = entered
        showStage()
        presetControl?.markCustom()
        requestPreview()
        return true
    }

    private func requestPreview() {
        let params = self.params
        if let precisionSession { precisionSession.request(op: .levels, params: params); return }
        guard let baseDoc else { return }
        let mode = mode
        let above = aboveIndex
        let name = AdjustmentLayerOp.levels.displayName
        let clip = feedback.clip, box = feedback.isActive ? feedback.box : nil
        if case .destructive = mode {
            guard let capture else { return }
            // A drag shows the same op on the reduced capture once it is built.
            let reduced = reducedCapture?.source
            renderer.request({
                capture.preview({ capture.adjustmentImage($0, op: "levels", params: params) },
                                clip: clip, box: box)
            }, interim: reduced.map { proxy in {
                proxy.preview({ proxy.adjustmentImage($0, op: "levels", params: params) },
                              clip: clip, box: box)
            } })
            return
        }
        guard let meta = AdjustmentLayerPayload(op: .levels, params: params).json() else { return }
        let compose: () -> RasterDocument? = {
            switch mode {
            case .create(let selection):
                return baseDoc.addingAdjustmentLayer(
                    active: above, name: name, meta: meta, selection: selection)
            case .edit(let idx, _):
                return baseDoc.withLayerMeta(idx, meta)
            case .destructive:
                return nil
            }
        }
        // A drag shows the same stack at the reduced divisor first.
        let limit = RasterResources.shared.workingLimit
        renderer.request({
            ToneSheetFeedback.byteFrame(compose()?.flattened(), colorSpace: baseDoc.colorSpace,
                                        clip: clip, box: box)
        }, interim: interimDivisor.map { divisor in {
            ToneSheetFeedback.byteFrame(
                AdjustmentInterim.composite(compose(), divisor: divisor, maxOutputBytes: limit),
                colorSpace: baseDoc.colorSpace, clip: clip, box: box)
        } })
    }

    @objc private func sliderChanged(_ sender: Any?) {
        let source = sender as AnyObject
        var stage = self.stage
        if source === blackSlider {
            stage.black = min(blackSlider.doubleValue, 0.99)
            // Keep black < white by pushing the OTHER point along.
            if stage.white <= stage.black { stage.white = min(stage.black + 0.01, 1) }
        } else if source === whiteSlider {
            stage.white = max(whiteSlider.doubleValue, 0.01)
            if stage.black >= stage.white { stage.black = max(stage.white - 0.01, 0) }
        } else if source === gammaSlider {
            // Only a moved knob writes: a click where `showStage` left it keeps
            // the exact gamma (one outside 0.1…10 included).
            if gammaSlider.doubleValue != shownGammaPosition {
                stage.gamma = LevelsGammaScale.gamma(atPosition: gammaSlider.doubleValue)
                shownGammaPosition = gammaSlider.doubleValue
            }
        } else if source === outputBlackSlider {
            stage.outputBlack = outputBlackSlider.doubleValue
        } else if source === outputWhiteSlider {
            stage.outputWhite = outputWhiteSlider.doubleValue
        }
        self.stage = stage
        blackSlider.doubleValue = stage.black
        whiteSlider.doubleValue = stage.white
        plot.levelMarkers = Self.markers(stage)
        // White ⌥-drag shows highlights, Black shadows; the rest none.
        let event = NSApp.currentEvent
        feedback.setClip(source === whiteSlider ? ClippingDrag.active(.highlights, event: event)
            : source === blackSlider ? ClippingDrag.active(.shadows, event: event) : nil)
        updateValueLabels()
        fineControls?.refresh()
        presetControl?.markCustom()
        requestPreview()
    }

    private func clipTrackingEnded() {
        if feedback.setClip(nil) { requestPreview() }
    }

    @objc private func channelChanged(_ sender: Any?) {
        let index = channelPopup.indexOfSelectedItem
        guard channels.indices.contains(index) else { return }
        channel = channels[index]
        // Switching stages changes nothing in the params — no new preview.
        showStage()
    }

    /// Auto Tone / Auto Color — the derived stages replace all four,
    /// the shown channel refreshes and the preview reruns. Dialog state only;
    /// Apply records the numbers.
    @objc private func autoClicked(_ sender: Any?) {
        guard let scope = autoScope else { return }
        let mode: LevelsAutoMode = (sender as AnyObject) === autoColorButton ? .color : .tone
        do {
            guard let derived = try LevelsAuto.derive(
                source: scope.source, below: scope.below, insert: scope.insert,
                selection: scope.selection, coverage: scope.coverage, mode: mode)
            else {
                NSSound.beep()
                showAutoStatus(LevelsAuto.nothingToMeasure)
                return
            }
            showAutoStatus("")
            stages = derived
            showStage()
            presetControl?.markCustom()
            requestPreview()
        } catch is JobCancelled {
            return
        } catch {
            showAutoStatus(error.localizedDescription)
        }
    }

    /// #1 phase 5: Auto on a CMYK document — the derived stages replace every stage.
    private func cmykAuto(_ auto: [String: Any]) {
        guard let derived = CmykToneTools.levelsStages(fromAuto: auto) else { NSSound.beep(); return }
        stages = derived
        showStage()
        presetControl?.markCustom()
        requestPreview()
    }

    /// #1 phase 5: an eyedropper click on a CMYK document — the per-ink stages move.
    private func cmykEyedropper(_ kind: CmykEyedropper, sample: [Double], target: [Double]) {
        stages = CmykToneTools.levelsStages(kind, sample: sample, target: target, onto: stages)
        showStage()
        presetControl?.markCustom()
        requestPreview()
    }

    override func viewWillDisappear() {
        super.viewWillDisappear()
        cmykTools?.stop()
    }

    /// Resets the CURRENT stage to identity; the others keep their values.
    @objc private func resetClicked(_ sender: Any?) {
        stage = .identity
        showStage()
        presetControl?.markCustom()
        requestPreview()
    }

    @objc private func applyClicked(_ sender: Any?) {
        guard fineControls?.accept() != false else { return }
        let params = self.params
        renderer.cancel()
        // The preview stays up until the publication replaces it, and a new layer publishes
        // before the sheet is dismissed (`AdjustmentSheet`'s rules).
        let docBeforeApply = document.doc
        defer { if document.doc === docBeforeApply { canvas?.previewImage = nil } }
        if case .create = mode {
            commit(params)
            dismiss(self)
            return
        }
        dismiss(self)
        commit(params)
    }

    /// What Apply publishes: nothing for an unchanged edit, the precision session's commit at
    /// high depth, else the 8-bit arm of the mode.
    private func commit(_ params: [String: Any]) {
        // Closing the dialog with an unchanged adjustment must not register
        // an undo step or dirty the file, at either depth.
        if case .edit(_, let payload) = mode, LevelsMeta.sameEffect(params, payload.params) {
            precisionSession?.cancel()
            return
        }
        if let precisionSession {
            precisionSession.commit(op: .levels, params: params, onCommitted: onCommitted)
            return
        }
        let name = AdjustmentLayerOp.levels.displayName
        switch mode {
        case .destructive:
            // The DESTRUCTIVE half is `apply_filter` "levels" with its
            // arguments flat — the shape `levelsFilterParams` reads back on
            // replay.
            let capture = capture
            document.applyCapturedOperation(capture, name,
                record: .filter("levels", params, target: capture?.agentTarget ?? "layer")
            ) {
                capture?.adjustmentImage($0, op: "levels", params: params)
            }
        case .create(let selection):
            guard let meta = AdjustmentLayerPayload(op: .levels, params: params).json() else {
                NSSound.beep()
                return
            }
            // Compose on the document's CURRENT doc and active layer, not the
            // captured preview base, so any edit that slipped in while the
            // dialog was open (an agent's) survives.
            let below = document.activeLayerIndex
            let before = document.doc
            let layerName = before?.unusedLayerName(name) ?? name
            // An active GROUP takes the new entry as its top child,
            // so the core answers where it went (§4.5).
            let landing = before?.newEntryLandingIndex(active: below) ?? below + 1
            document.applyEdit(
                "New \(name) Layer", record: .addAdjustmentLayer(
                    meta: meta, name: layerName,
                    position: before?.newEntryPosition(active: below) ?? .above)
            ) {
                $0.addingAdjustmentLayer(
                    active: below, name: layerName, meta: meta, selection: selection)
            }
            guard document.doc !== before, let doc = document.doc else { return }
            onCommitted?(min(landing, doc.layerCount - 1))
        case .edit(let idx, _):
            guard let meta = AdjustmentLayerPayload(op: .levels, params: params).json() else {
                NSSound.beep()
                return
            }
            document.applyEdit(
                "Edit \(name) Layer",
                record: .editAdjustmentLayer(meta: meta, layer: document.doc?.layerRef(idx))
            ) { doc in
                // The layer must still BE an adjustment layer (only an agent
                // edit can move the stack under an open dialog).
                guard doc.layerIsAdjustment(idx) else { return nil }
                return doc.withLayerMeta(idx, meta)
            }
            onCommitted?(idx)
        }
    }

    @objc private func cancelClicked(_ sender: Any?) {
        precisionSession?.cancel()
        renderer.cancel()
        canvas?.previewImage = nil
        dismiss(self)
    }
}
