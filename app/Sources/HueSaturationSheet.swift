import AppKit

/// The Hue/Saturation dialog — the workhorse of the batch. A range popup
/// (Master plus the six editable hue bands) chooses which part of the ONE
/// params object the Hue / Saturation / Lightness trio writes into; a
/// Colorize checkbox swaps that trio for its own three, Tint hue (0…360),
/// Tint saturation (0…100) and Tint lightness (±100), named apart because
/// they set a colour rather than shift one; and a selected band also shows
/// where it sits on the wheel — Center, Inner and Falloff, the three numbers
/// behind the core's band ramp. Under the range popup the hue strip
/// (`HueRangeStrip`) draws the selected band on the spectrum, where it can be
/// dragged, over the adjustment's result for every hue.
///
/// The sheet holds still: the two trios swap one for one, and the placement
/// rows are always on screen, greyed (and reading "—" on Master) where they
/// do nothing, so neither Range nor Colorize resizes it.
///
/// Two rules the params follow, both worth stating because they are what
/// keeps the meta small and a re-commit byte-stable:
///
/// - **A band whose three edits are all zero is left out entirely.** Its
///   placement then has nothing to weight, so the picture is identical and
///   the `.rz` (and every `get_document` reply) is shorter.
/// - **The master and band values are written even while Colorize is on**,
///   where the core ignores them: unchecking the box must bring back the
///   edit the user made before checking it.
///
/// Every parameter, range and default comes from `AdjustmentSchema`; the
/// lifecycle — the captured handles, the debounced in-context preview, one
/// undo step on Apply and nothing on Cancel — is `AdjustmentSheet`'s, in all
/// three modes (Image ▸ Adjustments, Layer ▸ New Adjustment Layer, and
/// Adjustment Options… on an existing layer).
final class HueSaturationSheet: AdjustmentSheet {
    /// One range's three edits: degrees for hue, unit floats for saturation
    /// and lightness, exactly as the meta stores them.
    private struct Edits: Equatable {
        var hue: Double = 0
        var saturation: Double = 0
        var lightness: Double = 0

        /// True when the range moves nothing, which is what lets its band
        /// be dropped from the params.
        var isIdentity: Bool { hue == 0 && saturation == 0 && lightness == 0 }
    }

    /// Where a band sits on the wheel: the centre of its flat top, that
    /// top's half-width (`inner`), and the linear ramp beyond it
    /// (`falloff`) — the three numbers the core's `band_weight` reads. The
    /// factory 15°/30° pair is what makes adjacent bands sum to exactly 1,
    /// so editing all six the same way IS one master edit; a user who
    /// widens one band is deliberately leaving that property behind.
    private struct Placement {
        var center: Double
        var inner: Double
        var falloff: Double
    }

    /// The grid rows this dialog shows, hides and greys. `makeContent` builds
    /// them once, in this order — the range popup (row 0), the hue strip
    /// (row 1), the shift trio, Colorize's own trio, the Colorize checkbox
    /// (row 8), the selected band's placement (always shown, enabled for a
    /// band), then Targeted Adjustment (row 12) — so a row's index is a
    /// constant.
    private enum Row {
        static let range = 0
        static let strip = 1
        static let edits = 2...4
        static let colorize = 5...7
        static let placement = 9...11
    }

    /// The schema's hue range is the half-open [0, 360) — 360 and 0 are the
    /// same angle and the core refuses the spelling that says both — so
    /// every hue-position slider stops one degree short.
    private static let maxHue = 359.0

    private var master = Edits()
    private var bandEdits: [Edits] = []
    private var placements: [Placement] = []
    private var colorize = false
    private var colorizeHue: Double = 0
    private var colorizeSaturation = 0.25
    private var colorizeLightness: Double = 0
    /// 0 = Master, 1…6 = `AdjustmentSchema.hueBands` in order.
    private var range = 0

    private weak var grid: NSGridView?
    /// Greyed rather than hidden while Colorize is on: a disabled control
    /// says "not in effect" without the rows below it jumping.
    private weak var rangePopup: NSPopUpButton?
    private weak var strip: HueRangeStrip?
    /// The retuners for the six sliders the popup re-points: three edits,
    /// three placements. Assigned in `makeContent`, in row order; nil shows
    /// "—" and leaves the slider where it is.
    private var showEdit: [(Double?) -> Void] = []
    private var showPlacement: [(Double?) -> Void] = []
    /// Targeted Adjustment: the canvas monitor while the box is on,
    /// and the range and edits a drag started from (`x` is the press in
    /// window points, `windowX`).
    private var monitor: CanvasPointerMonitor?
    private var dragStart: (x: CGFloat, edits: Edits)?

    override func loadState() {
        bandEdits = []
        placements = []
        master = Edits(
            hue: clamped(initial.number("hue", default: 0), -180...180),
            saturation: clamped(initial.number("saturation", default: 0), -1...1),
            lightness: clamped(initial.number("lightness", default: 0), -1...1))
        colorize = initial.bool("colorize", default: false)
        colorizeHue = clamped(initial.number("colorize_hue", default: 0), 0...Self.maxHue)
        colorizeSaturation = clamped(initial.number("colorize_saturation", default: 0.25), 0...1)
        colorizeLightness = clamped(initial.number("colorize_lightness", default: 0), -1...1)
        // A band the params omit is the schema's defaults, so the two are
        // merged before reading: what the layer says wins, and every key it
        // leaves out (which is all of them for an untouched band) comes
        // back as the factory placement rather than as zero.
        let stored = initial.object("bands")
        for (index, name) in AdjustmentSchema.hueBands.enumerated() {
            var merged = AdjustmentSchema.objectDefaults(for: op, path: ["bands", name])
            if let band = stored?[name] as? [String: Any] {
                merged.merge(band) { _, new in new }
            }
            let band = AdjustmentLayerPayload(op: op, params: merged)
            bandEdits.append(
                Edits(
                    hue: clamped(band.number("hue", default: 0), -180...180),
                    saturation: clamped(band.number("saturation", default: 0), -1...1),
                    lightness: clamped(band.number("lightness", default: 0), -1...1)))
            placements.append(
                Placement(
                    center: clamped(
                        band.number("center", default: Double(index) * 60), 0...Self.maxHue),
                    inner: clamped(band.number("inner", default: 15), 0...180),
                    falloff: clamped(band.number("falloff", default: 30), 0...180)))
        }
    }

    override func makeContent() -> NSView {
        let edits = self.edits(for: range)
        let placement = self.placement(for: range)

        let rangeRow = popupRow(
            "Range:", titles: ["Master"] + AdjustmentSchema.hueBands.map { $0.capitalized },
            selected: range, id: "hue-saturation-range", changesValues: false
        ) { [weak self] index in self?.selectRange(index) }
        rangePopup = rangeRow.compactMap { $0 as? NSPopUpButton }.first

        // The trio the popup re-points. Every write goes through `edit`, so
        // the slider never needs to know which range it is editing.
        let hueRow = sliderRow(
            "Hue:", range: -180...180, value: edits.hue, format: degreeText
        ) { [weak self] value in self?.edit { $0.hue = value.rounded() } }
        let saturationRow = sliderRow(
            "Saturation:", range: -100...100, value: edits.saturation * 100, format: percentText
        ) { [weak self] value in self?.edit { $0.saturation = value.rounded() / 100 } }
        let lightnessRow = sliderRow(
            "Lightness:", range: -100...100, value: edits.lightness * 100, format: percentText
        ) { [weak self] value in self?.edit { $0.lightness = value.rounded() / 100 } }

        // Colorize's own three, in the same rows' place: separate parameters
        // the core reads instead of the shift controls (it ignores those
        // entirely, so a user who unchecks the box gets their shift edit
        // back). Their labels say they set the tint rather than shift a hue.
        let colorizeHueRow = sliderRow(
            "Tint hue:", range: 0...Self.maxHue, value: colorizeHue, format: degreeText
        ) { [weak self] value in
            self?.colorizeHue = value.rounded()
            self?.refreshStrip()
        }
        let colorizeSaturationRow = sliderRow(
            "Tint saturation:", range: 0...100, value: colorizeSaturation * 100,
            format: percentText
        ) { [weak self] value in
            self?.colorizeSaturation = value.rounded() / 100
            self?.refreshStrip()
        }
        let colorizeLightnessRow = sliderRow(
            "Tint lightness:", range: -100...100, value: colorizeLightness * 100,
            format: percentText
        ) { [weak self] value in
            self?.colorizeLightness = value.rounded() / 100
            self?.refreshStrip()
        }

        let colorizeRow = checkboxRow("Colorize", value: colorize) { [weak self] on in
            self?.setColorize(on)
        }
        let targetedRow = checkboxRow(
            "Targeted Adjustment", value: monitor != nil, changesValues: false
        ) { [weak self] on in self?.setTargeted(on) }
        // A float document has no 0…255 sample to read the hue of, and a
        // CMYK document's samples are ink, not RGB (#1).
        targetedRow.compactMap { $0 as? NSButton }.first?.isEnabled =
            document.doc?.isFloat != true && document.doc?.isCmyk != true

        let centerRow = sliderRow(
            "Center:", range: 0...Self.maxHue, value: placement.center, format: degreeText
        ) { [weak self] value in self?.place { $0.center = value.rounded() } }
        let innerRow = sliderRow(
            "Inner:", range: 0...180, value: placement.inner, format: degreeText
        ) { [weak self] value in self?.place { $0.inner = value.rounded() } }
        let falloffRow = sliderRow(
            "Falloff:", range: 0...180, value: placement.falloff, format: degreeText
        ) { [weak self] value in self?.place { $0.falloff = value.rounded() } }

        showEdit = [
            retuner(hueRow, degreeText), retuner(saturationRow, percentText),
            retuner(lightnessRow, percentText),
        ]
        showPlacement = [
            retuner(centerRow, degreeText), retuner(innerRow, degreeText),
            retuner(falloffRow, degreeText),
        ]

        let strip = HueRangeStrip(frame: .zero)
        strip.onPlacementChanged = { [weak self] in self?.stripPlaced($0) }
        self.strip = strip
        let empty = NSGridCell.emptyContentView
        let grid = AdjustmentSheet.grid([
            rangeRow, [empty, strip, empty], hueRow, saturationRow, lightnessRow,
            colorizeHueRow, colorizeSaturationRow, colorizeLightnessRow,
            colorizeRow, centerRow, innerRow, falloffRow, targetedRow,
        ])
        // The strip spans the slider and readout columns and fills them, so it
        // follows their width and never sets it.
        grid.mergeCells(
            inHorizontalRange: NSRange(location: 1, length: 2),
            verticalRange: NSRange(location: Row.strip, length: 1))
        grid.cell(atColumnIndex: 1, rowIndex: Row.strip).xPlacement = .fill
        self.grid = grid
        updateVisibility()
        if range == 0 { for show in showPlacement { show(nil) } }
        refreshStrip()
        return grid
    }

    override func currentParams() -> [String: Any] {
        var params: [String: Any] = [
            "hue": master.hue,
            "saturation": master.saturation,
            "lightness": master.lightness,
            "colorize": colorize,
            "colorize_hue": colorizeHue,
            "colorize_saturation": colorizeSaturation,
            "colorize_lightness": colorizeLightness,
        ]
        var bands: [String: Any] = [:]
        for (index, name) in AdjustmentSchema.hueBands.enumerated() {
            guard bandEdits.indices.contains(index), placements.indices.contains(index)
            else { continue }
            let edits = bandEdits[index]
            // A band that moves nothing is left out entirely: same picture,
            // shorter meta, and a re-commit that changes no bytes.
            guard !edits.isIdentity else { continue }
            let placement = placements[index]
            bands[name] = [
                "hue": edits.hue,
                "saturation": edits.saturation,
                "lightness": edits.lightness,
                "center": placement.center,
                "inner": placement.inner,
                "falloff": placement.falloff,
            ]
        }
        if !bands.isEmpty { params["bands"] = bands }
        return params
    }

    override func viewWillDisappear() {
        super.viewWillDisappear()
        monitor?.stop()
        monitor = nil
    }

    // MARK: - Targeted Adjustment

    private func setTargeted(_ on: Bool) {
        monitor?.stop()
        monitor = nil
        dragStart = nil
        guard on, let canvas else { return }
        monitor = CanvasPointerMonitor(canvas: canvas) { [weak self] in self?.pointer($0) }
    }

    /// A press picks the range under the pointer from the adjustment's
    /// input — Master for a near-neutral (chroma under 0.05, the core's band
    /// gate), else the band whose centre is nearest, re-centred on the
    /// sampled hue — and a drag moves its Saturation (1 pt = 1 %), or its Hue
    /// with ⌘ (1 pt = 1°). Colorize has no range to target, so it beeps.
    private func pointer(_ event: CanvasPointerEvent) {
        switch event.phase {
        case .down:
            dragStart = nil
            guard !colorize else { NSSound.beep(); return }
            // In the kernel's space: a Lab document's ProPhoto RGB (#1 phase 2d).
            guard let rgb = CanvasSample.kernelRGB(
                document, mode: mode, destructiveLayer: aboveIndex, at: event.point,
                op: "hue_saturation")
            else { NSSound.beep(); return }
            let unit = rgb.map { $0 / 255 }
            let high = unit.max() ?? 0, low = unit.min() ?? 0
            // A press alone changes the adjustment only when it re-centres
            // a band; picking a range is a view of it, and reporting a
            // change then would flip a chosen preset to Custom.
            var recentred = false
            if high - low < 0.05 {
                range = 0
            } else {
                let hue = Self.hue(unit, high: high, low: low)
                let nearest = placements.indices.min {
                    Self.angle(placements[$0].center, hue) < Self.angle(placements[$1].center, hue)
                } ?? 0
                let center = min(max(hue.rounded(), 0), Self.maxHue)
                recentred = placements[nearest].center != center
                placements[nearest].center = center
                range = nearest + 1
            }
            rangePopup?.selectItem(at: range)
            selectRange(range)
            dragStart = (windowX(event.point), edits(for: range))
            if recentred { valuesChanged() }
        case .dragged, .up:
            guard let start = dragStart else { return }
            let dx = Double(windowX(event.point) - start.x)
            var edits = start.edits
            if event.modifiers.contains(.command) {
                edits.hue = min(max((start.edits.hue + dx).rounded(), -180), 180)
            } else {
                edits.saturation = min(max(((start.edits.saturation * 100) + dx).rounded(), -100), 100) / 100
            }
            // A drag that has not moved a value yet (and the release of a
            // plain click) changes nothing, so it reports nothing.
            if edits != self.edits(for: range) {
                edit { $0 = edits }
                selectRange(range)
                valuesChanged()
            }
            if event.phase == .up { dragStart = nil }
        }
    }

    /// A canvas point's x in the WINDOW (screen points). The drag is measured
    /// there, not in canvas units (document pixels), so one point is one
    /// percent or one degree at every zoom.
    private func windowX(_ point: CGPoint) -> CGFloat {
        canvas?.convert(point, to: nil).x ?? point.x
    }

    /// The HSL hue of a unit RGB triple, in [0, 360).
    private static func hue(_ rgb: [Double], high: Double, low: Double) -> Double {
        let delta = high - low
        let (r, g, b) = (rgb[0], rgb[1], rgb[2])
        var hue: Double
        if high == r {
            hue = (g - b) / delta
        } else if high == g {
            hue = (b - r) / delta + 2
        } else {
            hue = (r - g) / delta + 4
        }
        hue *= 60
        return hue < 0 ? hue + 360 : hue
    }

    /// The angle between two hues, 0…180.
    private static func angle(_ a: Double, _ b: Double) -> Double {
        let d = abs(a - b).truncatingRemainder(dividingBy: 360)
        return min(d, 360 - d)
    }

    // MARK: - The selected range

    private func edits(for range: Int) -> Edits {
        guard range > 0, bandEdits.indices.contains(range - 1) else { return master }
        return bandEdits[range - 1]
    }

    /// Master has no placement of its own; its placement rows are greyed and
    /// read "—", and this answers with the first band's so the accessor stays
    /// total (the factory 15°/30° pair when there is no band at all).
    private func placement(for range: Int) -> Placement {
        let index = max(range - 1, 0)
        guard placements.indices.contains(index) else {
            return Placement(center: 0, inner: 15, falloff: 30)
        }
        return placements[index]
    }

    private func edit(_ change: (inout Edits) -> Void) {
        defer { refreshStrip() }
        guard range > 0 else {
            change(&master)
            return
        }
        guard bandEdits.indices.contains(range - 1) else { return }
        change(&bandEdits[range - 1])
    }

    private func place(_ change: (inout Placement) -> Void) {
        defer { refreshStrip() }
        guard range > 0, placements.indices.contains(range - 1) else { return }
        change(&placements[range - 1])
    }

    private func selectRange(_ index: Int) {
        range = min(max(index, 0), AdjustmentSchema.hueBands.count)
        let edits = self.edits(for: range)
        let values = [edits.hue, edits.saturation * 100, edits.lightness * 100]
        for (show, value) in zip(showEdit, values) { show(value) }
        if range > 0 {
            let placement = self.placement(for: range)
            let values = [placement.center, placement.inner, placement.falloff]
            for (show, value) in zip(showPlacement, values) { show(value) }
        } else {
            for show in showPlacement { show(nil) }
        }
        updateVisibility()
        refreshStrip()
    }

    private func setColorize(_ on: Bool) {
        colorize = on
        updateVisibility()
        refreshStrip()
    }

    /// The strip dragged the selected band to `placement`: the same writer
    /// the Center, Inner and Falloff sliders use, those sliders retuned, and
    /// one preview.
    private func stripPlaced(_ placement: HueRangeStrip.Placement) {
        place {
            $0 = Placement(
                center: placement.center, inner: placement.inner, falloff: placement.falloff)
        }
        let values = [placement.center, placement.inner, placement.falloff]
        for (show, value) in zip(showPlacement, values) { show(value) }
        valuesChanged()
    }

    /// The strip shows the selected band (none on Master), dims under
    /// Colorize, and redraws the adjustment's result for every hue.
    private func refreshStrip() {
        guard let strip else { return }
        if range > 0 {
            let placement = self.placement(for: range)
            strip.placement = HueRangeStrip.Placement(
                center: placement.center, inner: placement.inner, falloff: placement.falloff)
        } else {
            strip.placement = nil
        }
        strip.dimmed = colorize
        strip.showAdjustment(currentParams())
    }

    /// Colorize swaps the shift trio for its own and greys the range popup:
    /// the core ignores both while it is on, so leaving them live would
    /// promise an edit that does not happen. The placement rows belong to a
    /// band, so they are greyed on Master and under Colorize, and stay on
    /// screen so the sheet never resizes.
    private func updateVisibility() {
        rangePopup?.isEnabled = !colorize
        for index in Row.edits { setRow(index, visible: !colorize) }
        for index in Row.colorize { setRow(index, visible: colorize) }
        for index in Row.placement { setRow(index, enabled: !colorize && range > 0) }
    }

    private func setRow(_ index: Int, visible: Bool) {
        guard let grid = grid, index < grid.numberOfRows else { return }
        grid.row(at: index).isHidden = !visible
    }

    /// Enables or greys a house slider row (`CardControlRow.isEnabled`'s
    /// colours): the slider, its label and its readout.
    private func setRow(_ index: Int, enabled: Bool) {
        guard let grid = grid, index < grid.numberOfRows else { return }
        let row = grid.row(at: index)
        for column in 0..<row.numberOfCells {
            switch row.cell(at: column).contentView {
            case let slider as NSSlider:
                slider.isEnabled = enabled
            case let label as NSTextField:
                // Column 0 is the label, the last the readout.
                label.textColor = enabled ? (column == 0 ? DS.textStrong : DS.textMuted) : DS.textFaint
            default:
                break
            }
        }
    }
}

/// Degrees, whole ones: what the rows write is `rounded()`, so the readout
/// and the stored parameter are the same number.
private let degreeText: (Double) -> String = { String(format: "%.0f°", $0) }

/// The ±100 readout for a slider whose stored value is that over
/// 100 (the phase's numeric convention).
private let percentText: (Double) -> String = { String(format: "%.0f%%", $0) }

/// A setter that shows a value in the house slider row it was built from.
/// `AdjustmentSheet.sliderRow` returns the row as `[label, slider,
/// readout]` and hands back no handles, and this dialog retunes the SAME
/// three sliders when the range popup moves rather than building a set per
/// range — so it takes the two controls back out of the array. Setting the
/// slider's value fires no action, which is what the caller wants: it
/// retunes several rows and previews once at the end. nil (a placement row
/// on Master, which has none) shows "—" and leaves the slider where it is.
private func retuner(
    _ row: [NSView], _ format: @escaping (Double) -> String
) -> (Double?) -> Void {
    let slider = row.compactMap { $0 as? NSSlider }.first
    let readout = row.compactMap { $0 as? NSTextField }.last
    return { value in
        guard let value else {
            readout?.stringValue = "—"
            return
        }
        slider?.doubleValue = value
        readout?.stringValue = format(value)
    }
}

/// Prefill defence. A meta may hold anything a host wrote, and a slider
/// silently clamps its own position while this dialog's stored state would
/// not — so both are built from the one clamped value here.
private func clamped(_ value: Double, _ range: ClosedRange<Double>) -> Double {
    min(max(value, range.lowerBound), range.upperBound)
}
