import AppKit

/// Image > Apply Image…: one source (a layer or Merged, one of its planes
/// or a channel, optionally inverted) blended onto the current edit target
/// with a blend mode and an opacity, previewed live.
///
/// The TARGET is not a control. Apply Image writes wherever the editor is
/// already pointed — the active layer, one of its colour planes, or the
/// selected alpha channel; the footnote names it, and the Channels panel is where it
/// changes. A layer MASK is the one target the arithmetic is not defined
/// over, so Apply is disabled and the hint says why.
///
/// The math is `ChannelMath.applyImage`, shared with the `apply_image` MCP
/// tool; this file is the dialog, its preview and its commit, nothing else.
final class ApplyImageSheetController: NSViewController {
    private weak var editor: EditorViewController?
    private weak var canvas: ImageCanvasView?
    /// The handle the preview runs on, captured when the sheet opened: the
    /// PreviewRenderer closure runs on a background queue and must never
    /// reach into live document state (`AdjustmentSheet`'s `baseDoc`
    /// rule). Apply re-runs the same math on the document's CURRENT handle.
    private let baseDoc: RasterDocument?
    /// `baseDoc`'s retained 8-bit projection, captured at open with it, so a
    /// Merged preview reads what the canvas shows instead of compositing
    /// again; nil when none is retained, and the preview flattens.
    private let mergedPreview: MergedComposite?
    private let nativeSession: NativeChannelMathSession?
    /// The editor's edit target and layer, captured at open so a panel click
    /// behind the sheet cannot move the goalposts mid-dialog.
    private let target: PaintTarget
    private let targetLayer: Int

    private let sourcePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let planePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let invertCheckbox = NSButton(
        checkboxWithTitle: "Invert", target: nil, action: nil)
    private let blendPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let opacitySlider = NSSlider(
        value: 100, minValue: 0, maxValue: 100, target: nil, action: nil)
    private let opacityField = NSTextField(string: "100")
    /// Add and Subtract's Scale (1…2) and Offset (−255…255 levels); enabled
    /// only while Blending is one of the two, and back at 1 and 0 otherwise.
    private let scaleField = NSTextField(string: "1")
    private let offsetField = NSTextField(string: "0")
    private let renderer = PreviewRenderer()
    private var didRequestInitialPreview = false

    init(editor: EditorViewController) {
        self.editor = editor
        self.canvas = editor.canvas
        self.baseDoc = editor.document?.doc
        self.mergedPreview = editor.document?.doc.flatMap { doc in
            editor.document?.retainedByteProjection.map { MergedComposite(doc: doc, image: $0) }
        }
        nativeSession = editor.document?.doc?.isHighDepth == true ? editor.document.flatMap { try? NativeChannelMathSession($0, canvas: editor.canvas) } : nil
        self.target = editor.paintTarget
        self.targetLayer = editor.document?.activeLayerIndex ?? 0
        super.init(nibName: nil, bundle: nil)
        renderer.onRender = { [weak self] cgImage in
            guard let self else { return }
            if let native = self.nativeSession, !native.acceptsPreview() { self.canvas?.previewImage = nil; return }
            self.canvas?.previewImage = cgImage
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ApplyImageSheetController does not support NSCoder")
    }

    override func loadView() {
        ChannelMathControls.fillSources(sourcePopup, baseDoc)
        ChannelMathControls.fillPlanes(planePopup, baseDoc)
        // Onto a colour plane or an alpha channel the result is ONE plane,
        // where the four HSL modes have no triple to work on and the core
        // refuses them; onto the layer they blend the three planes as one
        // colour.
        // A CMYK layer blends its plates one at a time (#1), so it is single-plane too.
        // A Grayscale layer is one plane, its modes the Grayscale list (#1 phase 6b).
        if let baseDoc, baseDoc.isGray {
            ChannelMathControls.fillBlendModes(
                blendPopup, singlePlane: true, allowed: NativeLayerBlending.grayModes(for: baseDoc))
        } else if baseDoc?.isLab == true {
            // A Lab target blends each channel's codes alone (#1 Lab phase 6b-i).
            ChannelMathControls.fillBlendModes(
                blendPopup, singlePlane: true, allowed: LabDocument.channelMathModes)
        } else {
            ChannelMathControls.fillBlendModes(
                blendPopup, singlePlane: target.targetsPlaneOrChannel || baseDoc?.isCmyk == true)
        }
        for popup in [sourcePopup, planePopup, blendPopup] {
            popup.target = self
            popup.action = #selector(controlChanged(_:))
        }
        invertCheckbox.target = self
        invertCheckbox.action = #selector(controlChanged(_:))
        invertCheckbox.font = DS.sans(13)

        opacitySlider.target = self
        opacitySlider.action = #selector(sliderChanged(_:))
        opacityField.target = self
        opacityField.action = #selector(fieldChanged(_:))
        let opacityRow = ChannelMathControls.opacityRow(
            slider: opacitySlider, field: opacityField)
        for field in [scaleField, offsetField] {
            field.target = self
            field.action = #selector(scaleOffsetChanged(_:))
            field.widthAnchor.constraint(equalToConstant: 56).isActive = true
            DSField.style(field)
        }

        let grid = NSGridView(views: [
            [fieldLabel("Source:"), sourcePopup],
            [fieldLabel("Channel:"), planePopup],
            [NSGridCell.emptyContentView, invertCheckbox],
            [fieldLabel("Blending:"), blendPopup],
            [fieldLabel("Opacity:"), opacityRow],
            [fieldLabel("Scale:"), scaleField],
            [fieldLabel("Offset:"), offsetField],
        ])
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 106

        syncSourceEnabled()
        syncScaleOffsetEnabled()
        let cancelButton = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        let applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        applyButton.isEnabled = canApply
        view = makeSheetView(
            title: "Apply Image", hint: hintText, content: nativeSession?.content(grid) ?? grid,
            buttonRow: makeButtonRow(
                cancel: cancelButton, apply: applyButton, leading: [sheetFootnote(footnoteText)]))
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        // The defaults (Merged, RGB, Normal at 100%) are a real change, not
        // an identity like the adjustment sliders' zeroes, so what the user
        // sees on opening must already be what Apply would produce.
        guard !didRequestInitialPreview else { return }
        didRequestInitialPreview = true
        requestPreview()
    }

    // MARK: - State

    /// False for a mask target (the arithmetic has no meaning there), for a
    /// plane no write can reach — Luma and Mask are derived, and the core
    /// refuses them — and for a document that has gone out from under the
    /// sheet.
    private var canApply: Bool {
        guard baseDoc != nil, target.isPaintable else { return false }
        if case .mask = target { return false }
        return !targetsAdjustmentPixels
    }

    /// True when the target would write the PIXELS of an adjustment layer —
    /// which the compositor ignores, so the blend would land nowhere while
    /// registering a real undo step. The commit refuses it with an alert;
    /// this is the same rule, one step earlier, and the same rule the agent's
    /// apply_image already applied. A CHANNEL target is document state and is
    /// never affected.
    private var targetsAdjustmentPixels: Bool {
        guard baseDoc?.layerIsAdjustment(targetLayer) == true else { return false }
        switch target {
        case .layer, .plane, .ink: return true
        case .mask, .channel: return false
        }
    }

    /// Scale and Offset are read clamped, so a value typed without Return
    /// (a preview, or Apply) blends at the value the field would echo.
    private func parameters() -> ApplyImageParameters {
        ApplyImageParameters(
            source: ChannelMathControls.sourceLayer(sourcePopup),
            sourcePlane: ChannelMathControls.plane(planePopup),
            invert: invertCheckbox.state == .on,
            blend: ChannelMathControls.blendMode(blendPopup),
            opacity: ChannelMathControls.opacity(opacitySlider),
            target: target,
            targetLayer: targetLayer,
            scale: Self.clamped(scaleField, ApplyImageParameters.scaleRange),
            offset: Self.clamped(offsetField, ApplyImageParameters.offsetRange))
    }

    /// `field`'s value clamped into `range`; an empty field reads 0.
    private static func clamped(_ field: NSTextField, _ range: ClosedRange<Double>) -> Double {
        min(max(field.doubleValue, range.lowerBound), range.upperBound)
    }

    /// Scale and Offset are Add and Subtract's only: greyed and reset to the
    /// identity for every other mode, so the parameters never carry a pair
    /// the core would refuse.
    private func syncScaleOffsetEnabled() {
        let enabled = ApplyImageParameters.takesScaleOffset(ChannelMathControls.blendMode(blendPopup))
        scaleField.isEnabled = enabled
        offsetField.isEnabled = enabled
        if !enabled {
            scaleField.stringValue = "1"
            offsetField.stringValue = "0"
        }
    }

    /// A channel source ignores the layer popup — a channel is document
    /// state, canvas-sized already, and `ChannelMath.sourcePlane` says so —
    /// so the popup goes grey rather than sit there looking meaningful.
    private func syncSourceEnabled() {
        if case .channel = ChannelMathControls.plane(planePopup) {
            sourcePopup.isEnabled = false
        } else {
            sourcePopup.isEnabled = true
        }
    }

    private var layerName: String {
        baseDoc?.layerInfo(targetLayer)?.name ?? "the active layer"
    }

    /// The target in words: the layer, and which of its planes when one is
    /// targeted.
    private var targetName: String {
        switch target {
        case .mask: return "layer mask"
        case .layer: return layerName
        case .plane(let plane): return "\(layerName) · \(plane.displayName)"
        case .channel(let index):
            return "Channel \(baseDoc?.channelInfo(index)?.name ?? String(index))"
        case .ink(let plate): return "\(layerName) · \(plate.name)"
        }
    }

    /// The bottom-left line naming what Apply will write. Apply Image has no
    /// target control, so this is the only place the answer appears — kept
    /// short because the footnote shares its row with the buttons.
    private var footnoteText: String {
        guard baseDoc != nil else { return "no document" }
        return canApply ? "Target: \(targetName)" : "\(targetName) — Apply disabled"
    }

    /// The wrapping hint carries the refusal in full — it is the one label
    /// in the card with room for a sentence.
    private var hintText: String {
        let base = baseDoc?.isGray == true
            ? "Blends one source onto the current target — the active layer or an alpha channel."
            : baseDoc?.isLab == true
            ? "Blends one source onto the current target — the active layer, its Lightness, a or b "
                + "channel, or an alpha channel."
            : "Blends one source onto the current target — the active layer, one of its "
                + (baseDoc?.isCmyk == true ? "ink plates" : "colour planes") + ", or an alpha channel."
        guard baseDoc != nil, !canApply else { return base }
        if targetsAdjustmentPixels {
            return base + " \(layerName) is an adjustment layer: the compositor ignores its "
                + "pixels, so there is nothing to blend into. Target its mask, or another "
                + "layer."
        }
        return base + " The current target is not one of them, so Apply is disabled: pick "
            + "another row in the Channels panel first."
    }

    // MARK: - Preview

    /// The result as the canvas should show it: a layer target flattens, a
    /// plane or channel target draws its plane in grayscale — which
    /// `ChannelDisplay.drawBase` puts on screen because it draws
    /// `previewImage ?? base`, so a plane view never hides its own preview.
    private func requestPreview() {
        guard let baseDoc = baseDoc, canApply else { return }
        let parameters = self.parameters()
        let merged = mergedPreview
        if let nativeSession {
            do { try nativeSession.preview(apply: parameters, renderer: renderer) }
            catch { canvas?.previewImage = nil; nativeSession.status.stringValue = error.localizedDescription }
            return
        }
        renderer.request {
            // nil means either that the blend changed nothing (the core
            // refuses a write that moves no byte) or that a source is gone;
            // the honest preview of both is the untouched document, not a
            // blank canvas. Apply beeps on the second case.
            let result = ChannelMath.applyImage(baseDoc, parameters, merged: merged) ?? baseDoc
            switch parameters.target {
            case .layer, .mask:
                // The composite is document pixels — the document's space.
                // The two plane arms below stay grey: coverage, not colour.
                return result.flattened()?.makeCGImage(in: result.colorSpace)
            case .plane(let plane):
                guard let bytes = result.layerPlane(parameters.targetLayer, plane.dr) else {
                    return nil
                }
                return CanvasSelection.grayImage(bytes, result.width, result.height)
            case .channel(let index):
                guard let bytes = result.channelPlane(index) else { return nil }
                return CanvasSelection.grayImage(bytes, result.width, result.height)
            case .ink:
                return nil
            }
        }
    }

    // MARK: - Actions

    @objc private func controlChanged(_ sender: Any?) {
        syncSourceEnabled()
        syncScaleOffsetEnabled()
        requestPreview()
    }

    /// A typed Scale or Offset, clamped into its range and echoed back so the
    /// field never shows a value the blend does not use. The offset keeps a
    /// fraction: Subtract at Scale 2 and Offset 127.5 keeps a whole difference
    /// within half a level (`FrequencySeparation`).
    @objc private func scaleOffsetChanged(_ sender: Any?) {
        scaleField.doubleValue = Self.clamped(scaleField, ApplyImageParameters.scaleRange)
        offsetField.doubleValue = Self.clamped(offsetField, ApplyImageParameters.offsetRange)
        requestPreview()
    }

    @objc private func sliderChanged(_ sender: Any?) {
        ChannelMathControls.syncField(opacityField, to: opacitySlider)
        requestPreview()
    }

    @objc private func fieldChanged(_ sender: Any?) {
        ChannelMathControls.syncSlider(opacitySlider, to: opacityField)
        requestPreview()
    }

    @objc private func applyClicked(_ sender: Any?) {
        guard canApply else {
            NSSound.beep()
            return
        }
        let parameters = self.parameters()
        renderer.cancel()
        // The preview stays up until the publication replaces it (`AdjustmentSheet`'s rule).
        let docBeforeApply = editor?.document?.doc
        defer { if editor?.document?.doc === docBeforeApply { canvas?.previewImage = nil } }
        dismiss(self)
        if let nativeSession {
            do { try nativeSession.apply(parameters, record: .applyImage(parameters, in: nativeSession.capture.facade)) }
            catch { editor?.document?.presentError(error) }
        } else { editor?.applyImage(parameters) }
    }

    @objc private func cancelClicked(_ sender: Any?) {
        nativeSession?.cancel()
        renderer.cancel()
        canvas?.previewImage = nil
        dismiss(self)
    }
}
