import AppKit

/// Filters ▸ Lens Correction…: distortion, chromatic aberration, vignette and a
/// perspective / angle / scale transform on the active layer or plane, through one core kernel
/// (`dr_image_filter_op` "lens_correction" at 8 bits, the selected-filter request of the same name
/// at 16), so the sheet, its recorded Action step and `apply_filter` agree, as
/// `MotionLensBlurSheets.swift`'s three do. Destructive and cancellable; it takes no frame, so a
/// selection confines the result by coverage while the kernel resamples the whole target about
/// its centre. The radial model is RAW development's (`lens_model.rs`).
///
/// Every value is scale-free — the map works in units of half the longer side — so the preview's
/// proxy takes the values unchanged. The Show Grid accessory lays an alignment grid over the
/// canvas while the sheet is up (`LensGridOverlay.swift`) and adds no values.
///
/// The nine rows sit under five headings, the signed ones with the word for each end, and each
/// takes a typed value and arrow steps (`FilterSliderRows.swift`): whole units, Angle tenths of a
/// degree. Auto Scale holds Scale, disabled, at the core's fill scale for the other values and
/// the profile (`RasterLensCore.fillScale`, at the plane the kernel runs on); the params carry
/// `auto_scale` rather than a scale, so the core resolves it at the plane each run (a proxy, the
/// picture, a replay's photo) has.
///
/// The Lens Profile popup (v1-lensfun, `LensProfileAccessory`) picks a bundled Lensfun profile:
/// Auto (the match for the document's EXIF camera and lens and the target's pixel size), None, or
/// one lens. The params carry the resolved `profile` object; the recorded step carries `profile`
/// "auto" (when Auto matched) or the lens id at every depth, which `apply_filter` resolves again on
/// replay. At 16 and 32 bits the frozen slider sheet runs its edit from that step, and
/// `SelectedAdjustment.edit` resolves the string for this document (`lensResolvedParameters`).
extension SliderSheetController {
    static func lensCorrection(document: ImageDocument, canvas: ImageCanvasView) -> SliderSheetController {
        let target = document.planeEditTarget.layerEditAgentName(in: document.doc)
        let keys = [
            "distortion", "chromatic_red_cyan", "chromatic_blue_yellow", "vignette_amount",
            "vignette_midpoint", "vertical_perspective", "horizontal_perspective", "angle", "scale",
        ]
        let autoScale = FilterCheckboxAccessory(
            title: "Auto Scale", initial: false, identifier: "lens-correction.auto-scale",
            toolTip: "Sets Scale to the smallest value that leaves no empty edge")
        let lens = LensProfileAccessory(document: document)
        let plane = document.lensPlaneSize
        // The sliders' values, then Auto Scale's (1 ticked), then the popup's index (the grid
        // accessory adds none).
        let autoScaled: ([Double]) -> Bool = { $0.count > keys.count && $0[keys.count] != 0 }
        let profileIndex: ([Double]) -> Int = { $0.count > keys.count + 1 ? Int($0[keys.count + 1]) : -1 }
        // Angle in tenths of a degree, the rest whole. With Auto Scale the recorded step stores the
        // flag, not the value, so a replay fills that picture's frame; the preview and Apply send
        // the same flag and the core resolves it at the plane it runs on.
        let sliders: ([Double]) -> [String: Any] = { values in
            var result: [String: Any] = [:]
            for (key, value) in zip(keys, values) {
                result[key] = key == "angle" ? (value * 10).rounded() / 10 : Int(value.rounded())
            }
            if autoScaled(values) {
                result.removeValue(forKey: "scale")
                result["auto_scale"] = true
            }
            return result
        }
        let params: ([Double]) -> [String: Any] = { values in
            var result = sliders(values)
            if let profile = lens.profile(at: profileIndex(values)) { result["profile"] = profile }
            return result
        }
        let recorded: ([Double]) -> [String: Any] = { values in
            var result = sliders(values)
            if let argument = lens.recordedArgument(at: profileIndex(values)) { result["profile"] = argument }
            return result
        }
        // Scale while Auto Scale is ticked: the core's fill scale at the kernel's plane, or the
        // slider's own value should the core refuse; unticked, the slider keeps its last value.
        let fillScale: ([Double]) -> Double? = { values in
            guard autoScaled(values) else { return nil }
            let current = values.count > 8 ? values[8] : 100
            guard let plane, let scale = try? RasterLensCore.fillScale(
                params(values), width: plane.width, height: plane.height), scale > 0 else { return current }
            return Double(scale)
        }
        let amount: (Double) -> String = { readoutNumber($0, sign: .always) }
        func row(_ label: String, _ min: Double, _ max: Double, _ initial: Double, heading: String? = nil,
                 hints: (low: String, high: String)? = nil, pinned: (([Double]) -> Double?)? = nil,
                 _ format: @escaping (Double) -> String) -> FilterSliderDescriptor {
            FilterSliderDescriptor(label: label, min: min, max: max, initial: initial, isInteger: true,
                                   step: 1, heading: heading, hints: hints, pinned: pinned, format: format)
        }
        return SliderSheetController(
            document: document, canvas: canvas,
            title: "Lens Correction", actionName: "Lens Correction",
            sliders: [
                // Positive corrects barrel distortion (pulls the edges out); negative pincushion.
                row("Distortion:", -100, 100, 0, heading: "Distortion",
                    hints: ("Fix Pincushion", "Fix Barrel"), amount),
                // Chromatic aberration: the red and blue channels' size against green's.
                row("Red/Cyan:", -100, 100, 0, heading: "Chromatic Aberration", amount),
                row("Blue/Yellow:", -100, 100, 0, amount),
                // Vignette: positive brightens the corners, the midpoint how far in it reaches.
                row("Vignette:", -100, 100, 0, heading: "Vignette", hints: ("Darken", "Lighten"), amount),
                row("Midpoint:", 0, 100, 50, { String(format: "%.0f", $0.rounded()) }),
                // Perspective: negative Vertical widens the top, negative Horizontal the left.
                row("Vertical:", -100, 100, 0, heading: "Perspective",
                    hints: ("Widen Top", "Widen Bottom"), amount),
                row("Horizontal:", -100, 100, 0, hints: ("Widen Left", "Widen Right"), amount),
                // Positive turns the picture counterclockwise; tenths of a degree across ±180.
                FilterSliderDescriptor(label: "Angle:", min: -180, max: 180, initial: 0, isInteger: false,
                                       step: 0.1, heading: "Transform",
                                       hints: ("Clockwise", "Counterclockwise"),
                                       format: { readoutNumber($0, places: 1) + "°" }),
                row("Scale:", 50, 150, 100, pinned: fillScale, { String(format: "%.0f%%", $0.rounded()) }),
            ],
            accessories: [autoScale, lens, LensGridAccessory(canvas: canvas)],
            step: { values in .filter("lens_correction", recorded(values), target: target) },
            proxy: { values, _ in values },
            request: { ByteFilterRequest(op: "lens_correction", params: params($0)) },
            compute: { image, values, control in
                do { return try image.filterOp("lens_correction", params: params(values), control: control) ?? image }
                catch { return nil }
            })
    }
}

extension ImageDocument {
    /// The pixel size Lens Correction's kernel runs at for this document's target: a saved
    /// channel's, the canvas; otherwise the active layer's own size, or the canvas for a sizeless
    /// layer. The Lens Profile's Auto match and Auto Scale's Scale are computed for it.
    fileprivate var lensPlaneSize: (width: Int, height: Int)? {
        guard let doc else { return nil }
        if case .channel = planeEditTarget { return (doc.width, doc.height) }
        if let layer = doc.layerInfo(activeLayerIndex), layer.width > 0, layer.height > 0 {
            return (layer.width, layer.height)
        }
        return (doc.width, doc.height)
    }
}

extension EditorViewController {
    @objc func showLensCorrection(_ sender: Any?) {
        guard !refuseOperationScope(.filter) else { return }
        guard let document else { NSSound.beep(); return }
        presentAsSheet(SliderSheetController.lensCorrection(document: document, canvas: canvas))
    }
}

/// Lens Correction's Lens Profile row (v1-lensfun): a popup of Auto (the bundled Lensfun
/// database's match for the document's EXIF camera and lens, refused for a target whose aspect is
/// not the camera frame's), None, the candidate lenses and, after a separator, every other lens on
/// the camera's mount family; and under it the match's one-sentence summary. Its value is the
/// selected item's index; `profile(at:)` resolves the item to the `profile` object.
final class LensProfileAccessory: NSObject, FilterSheetAccessory {
    let view: NSView
    var onChange: (() -> Void)?
    private let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let status = NSTextField(wrappingLabelWithString: "")
    private let identity: LensIdentity
    private let dimensions: (width: Int, height: Int)?
    /// The popup's items in order; nil for the separator.
    private var choices: [LensProfileChoice?] = []
    private var matches: [Int: LensProfileMatch] = [:]

    init(document: ImageDocument) {
        identity = document.doc?.lensIdentity ?? LensIdentity()
        dimensions = document.lensPlaneSize
        let auto = try? LensProfileMatch.resolve(identity, .auto, all: true, dimensions: dimensions)
        let autoTitle = auto?.profile != nil ? auto?.selected.map { "Auto \u{2014} \($0.model)" } : nil
        popup.addItem(withTitle: autoTitle ?? "Auto \u{2014} no match")
        choices.append(.auto)
        popup.addItem(withTitle: "None")
        choices.append(LensProfileChoice.none)
        let candidates = auto?.candidates ?? []
        for lens in candidates {
            popup.addItem(withTitle: lens.model)
            popup.lastItem?.representedObject = lens.id
            choices.append(.lens(lens.id))
        }
        let others = (auto?.mountLenses ?? []).filter { lens in !candidates.contains { $0.id == lens.id } }
        if !others.isEmpty {
            popup.menu?.addItem(.separator())
            choices.append(nil)
            for lens in others {
                popup.addItem(withTitle: lens.id)
                choices.append(.lens(lens.id))
            }
        }
        if let auto { matches[0] = auto }
        popup.selectItem(at: auto?.profile != nil ? 0 : 1)
        popup.setAccessibilityIdentifier("lens-correction.profile")
        status.font = DS.sans(11)
        status.textColor = DS.textMuted
        status.preferredMaxLayoutWidth = 300
        status.setAccessibilityIdentifier("lens-correction.profile-status")
        let grid = NSGridView(views: [[fieldLabel("Lens Profile:"), popup], [NSView(), status]])
        grid.rowSpacing = 6
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 106
        view = grid
        super.init()
        popup.target = self
        popup.action = #selector(changed(_:))
        refreshStatus()
    }

    var values: [Double] { [Double(max(0, popup.indexOfSelectedItem))] }

    /// The `profile` object item `index` applies, nil for None, an Auto with no match or a lens
    /// that resolves to no profile.
    func profile(at index: Int) -> [String: Any]? { match(at: index)?.profile }

    /// What a recorded step carries for item `index`: "auto" when Auto matched, the lens id, or
    /// nil (nothing applied).
    func recordedArgument(at index: Int) -> String? {
        guard let match = match(at: index), match.profile != nil,
              let choice = choices.indices.contains(index) ? choices[index] : nil else { return nil }
        return choice.argument
    }

    private func match(at index: Int) -> LensProfileMatch? {
        guard choices.indices.contains(index), let choice = choices[index], choice != .none else { return nil }
        if let cached = matches[index] { return cached }
        let resolved = try? LensProfileMatch.resolve(identity, choice, dimensions: dimensions)
        matches[index] = resolved
        return resolved
    }

    private func refreshStatus() {
        let index = popup.indexOfSelectedItem
        if choices.indices.contains(index), choices[index] == LensProfileChoice.none {
            status.stringValue = "No lens profile."
        } else {
            status.stringValue = match(at: index)?.summary ?? "The lens database could not be read."
        }
    }

    @objc private func changed(_ sender: Any?) {
        refreshStatus()
        onChange?()
    }
}
