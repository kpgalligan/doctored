import AppKit

// "adjustment preset reopen", "histogram plot peak" and "adjustment row alignment": an adjustment
// dialog reopened on a layer whose values differ from the op's defaults shows its Preset row on
// Custom (an older Brightness/Contrast layer keeps Use Legacy), a histogram plot scales to a peak
// that one spike or narrow plateau cannot set, and the Preset rows line up with the label and
// control columns below them. Controls are found by identifier and title and the sheets' members
// by their existing names or reflection, so the file names no product API made for it.

/// The tallest sheet content that keeps a sheet inside a 1280 x 720 window.
private let dialogsFitHeight: CGFloat = 668

/// A case's failed checks, collected so one run names every one of them.
private final class DialogFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// Opens a sheet through `open` and answers the new `T` once its window shows.
private func dialogsPresent<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                                 _ tag: String, _ open: () -> Void) throws -> T {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open()
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no \(T.self)") }
    return sheet
}

private func dialogsDismiss(_ sheet: NSViewController, _ tag: String) throws {
    if let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) {
        try uiSend(cancel, "\(tag) Cancel")
    } else { sheet.dismiss(nil) }
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied }, seconds: 20)
}

/// A menu item carrying the phase-5 tag of `op` (`AdjustmentMenuOrder.newOps`).
private func dialogsItem(_ op: AdjustmentLayerOp, _ tag: String) throws -> NSMenuItem {
    guard let index = AdjustmentMenuOrder.newOps.firstIndex(of: op) else {
        throw ProbeFailure(description: "\(tag) no menu tag for \(op.rawValue)")
    }
    let item = NSMenuItem(title: op.displayName, action: nil, keyEquivalent: "")
    item.tag = index
    return item
}

/// `view`'s frame in `root`'s coordinates.
private func dialogsFrame(_ view: NSView, in root: NSView) -> NSRect {
    view.convert(view.bounds, to: root)
}

/// The visible, non-editable label reading `text` under `root`.
private func dialogsLabel(_ text: String, in root: NSView) -> NSTextField? {
    uiViews(root, as: NSTextField.self).first {
        !$0.isEditable && $0.stringValue == text && !$0.isHiddenOrHasHiddenAncestor
    }
}

/// The selected title of the dialog's `adjustment-preset-popup`.
private func dialogsPresetTitle(_ sheet: NSViewController) -> String {
    let popup = try? uiControl(sheet.view, id: "adjustment-preset-popup", as: NSPopUpButton.self)
    return popup?.titleOfSelectedItem ?? "no adjustment-preset-popup"
}

// MARK: - adjustment preset reopen

/// "adjustment preset reopen": Adjustment Options… on a Levels, Curves or Hue/Saturation layer
/// whose values differ from the op's defaults opens with the Preset row on Custom, on one with
/// empty params on Default, and New Adjustment Layer ▸ Hue/Saturation on Default; an older
/// Brightness/Contrast layer (no `legacy` key) reopens with Use Legacy on, `legacy` true and
/// the row on Custom.
func verifyAdjustmentPresetReopen() throws {
    let tag = "[adjustment preset reopen]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let layers: [(String, [String: Any], String)] = [
        ("levels", ["black": 0.1, "white": 0.9], "Custom"),
        ("curves", ["rgb": [[0, 0], [64, 40], [255, 255]]], "Custom"),
        ("hue_saturation", ["hue": 30], "Custom"),
        ("levels", [:], "Default"),
        ("curves", [:], "Default"),
        ("hue_saturation", [:], "Default"),
    ]
    for (op, params, want) in layers {
        _ = try agentOK("add_adjustment_layer", document, ["op": op, "params": params])
        let sheet = try dialogsPresent(controller, NSViewController.self, tag) {
            controller.editAdjustmentLayer(document.activeLayerIndex)
        }
        let shown = dialogsPresetTitle(sheet)
        print("INFO: adjustment preset reopen: \(op) \(params) reopens on \(shown)")
        findings.check(shown == want, "\(op) \(params) reopens on \(shown), not \(want)")
        try dialogsDismiss(sheet, tag)
    }

    let item = try dialogsItem(.hueSaturation, tag)
    let create = try dialogsPresent(controller, HueSaturationSheet.self, tag) {
        controller.newAdjustmentLayerOp(item)
    }
    let created = dialogsPresetTitle(create)
    findings.check(created == "Default",
                   "New Adjustment Layer ▸ Hue/Saturation opens on \(created), not Default")
    try dialogsDismiss(create, tag)

    // An older Brightness/Contrast layer: its meta has no `legacy` key, which means legacy.
    _ = try agentOK("add_adjustment_layer", document, ["op": "bcs", "params": ["brightness": 0.2]])
    let index = document.activeLayerIndex
    let stored = document.doc?.adjustmentPayload(index)?.params
    findings.check(stored != nil && stored?["legacy"] == nil,
                   "the bcs layer's meta \(stored ?? [:]) is not an older layer's (no legacy key)")
    let bcs = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.editAdjustmentLayer(index)
    }
    let box = buttons(bcs.view).first { $0.title == "Use Legacy" }
    findings.check(box?.state == .on, "the older bcs layer reopens with Use Legacy "
                   + (box == nil ? "missing" : "off"))
    let legacy = bcs.currentParams()["legacy"] as? Bool
    findings.check(legacy == true, "the older bcs layer reopens with legacy \(String(describing: legacy))")
    let bcsTitle = dialogsPresetTitle(bcs)
    findings.check(bcsTitle == "Custom", "the older bcs layer reopens on \(bcsTitle), not Custom")
    try dialogsDismiss(bcs, tag)
    try findings.finish()
    print("PASS: adjustment preset reopen — Levels, Curves and Hue/Saturation layers off their "
        + "defaults reopen on Custom, empty ones on Default, New Adjustment Layer ▸ Hue/Saturation "
        + "on Default; an older Brightness/Contrast layer reopens with Use Legacy on, legacy true "
        + "and Custom")
}

// MARK: - histogram plot peak

/// "histogram plot peak": `HistogramBins.plotPeak` on synthetic bins (R = G = B = luma) — a
/// smooth hill draws at its own peak, a spike or a plateau of up to four bins (mid-range or
/// against either end) cannot set it, a lone mid-range bin still does, the end bins never do,
/// and empty bins scale to 1.
func verifyHistogramPlotPeak() throws {
    let tag = "[histogram plot peak]"
    let findings = DialogFindings(tag)
    var hill = [Double](repeating: 0, count: 256)
    for i in 1...254 { hill[i] = 1000 * exp(-pow((Double(i) - 128) / 30, 2)) }
    let hillMax = hill.max() ?? 0
    func peak(_ plane: [Double]) -> Double? {
        HistogramBins(values: plane + plane + plane + plane, total: plane.reduce(0, +),
                      sampled: false)?.plotPeak
    }
    func with(_ bins: ClosedRange<Int>, _ value: Double, over base: [Double]) -> [Double] {
        var plane = base
        for i in bins { plane[i] = value }
        return plane
    }
    let alone = peak(hill)
    findings.check(alone == hillMax, "the hill alone peaks at \(String(describing: alone)), not \(hillMax)")
    for spike in [200...200, 199...201, 252...254, 251...254, 1...3] {
        let found = peak(with(spike, 200000, over: hill))
        print("INFO: histogram plot peak: hill + \(spike) at 200000 → \(String(describing: found))")
        findings.check(found.map { $0 >= hillMax && $0 <= 3 * hillMax } == true,
                       "hill + bins \(spike) at 200000 peaks at \(String(describing: found)), "
                       + "outside [\(hillMax), \(3 * hillMax)]")
    }
    let lone = peak(with(100...100, 500, over: [Double](repeating: 0, count: 256)))
    findings.check(lone == 500, "a lone bin 100 at 500 peaks at \(String(describing: lone))")
    let black = peak(with(0...0, 1_000_000, over: hill))
    findings.check(black == hillMax,
                   "hill + bin 0 at 10^6 peaks at \(String(describing: black)), not \(hillMax)")
    let empty = peak([Double](repeating: 0, count: 256))
    findings.check(empty == 1, "empty bins peak at \(String(describing: empty)), not 1")
    try findings.finish()
    print("PASS: histogram plot peak — the hill draws at \(hillMax); spikes and plateaus at "
        + "200, 199…201, 252…254, 251…254 and 1…3 leave the peak within [hill, 3 × hill]; a lone "
        + "bin sets it, bin 0 never does, empty bins give 1")
}

// MARK: - adjustment row alignment

/// One row's label and control, as the alignment checks read them.
private struct DialogRow {
    let name: String
    let label: NSView?
    let control: NSView?
}

/// Checks every row's label right edge within 1 pt of `reference`'s and its control's left edge
/// within 4 pt of `reference`'s (bezels differ by a few points).
private func dialogsAligned(_ rows: [DialogRow], to reference: DialogRow, in root: NSView,
                            _ form: String, _ findings: DialogFindings) {
    guard let refLabel = reference.label, let refControl = reference.control else {
        findings.check(false, "[\(form)] the \(reference.name) row is missing its label or control")
        return
    }
    let labelEdge = dialogsFrame(refLabel, in: root).maxX
    let controlEdge = dialogsFrame(refControl, in: root).minX
    for row in rows {
        guard let label = row.label, let control = row.control else {
            findings.check(false, "[\(form)] the \(row.name) row is missing its label or control")
            continue
        }
        let labelX = dialogsFrame(label, in: root).maxX
        let controlX = dialogsFrame(control, in: root).minX
        print("INFO: adjustment row alignment [\(form)]: \(row.name) label ends at \(labelX), "
            + "control starts at \(controlX); \(reference.name) \(labelEdge) / \(controlEdge)")
        findings.check(abs(labelX - labelEdge) <= 1,
                       "[\(form)] the \(row.name) label ends at \(labelX) pt, the \(reference.name) "
                       + "label at \(labelEdge) pt")
        findings.check(abs(controlX - controlEdge) <= 4,
                       "[\(form)] the \(row.name) control starts at \(controlX) pt, the "
                       + "\(reference.name) control at \(controlEdge) pt")
    }
}

/// The preset row of the pop-up `id`: its "Preset:" label (in the pop-up's row) and the pop-up.
private func dialogsPresetRow(_ root: NSView, id: String) -> DialogRow {
    let popup = try? uiControl(root, id: id, as: NSPopUpButton.self)
    let label = popup?.superview.flatMap { dialogsLabel("Preset:", in: $0) }
    return DialogRow(name: "Preset", label: label, control: popup)
}

private func dialogsRow(_ root: NSView, label: String, id: String) -> DialogRow {
    DialogRow(name: label, label: dialogsLabel(label, in: root),
              control: try? uiControl(root, id: id, as: NSView.self))
}

/// The readout right of `slider` on its row: the nearest visible label starting at or after it.
private func dialogsReadout(of slider: NSSlider, in root: NSView) -> NSTextField? {
    let frame = dialogsFrame(slider, in: root)
    return uiViews(root, as: NSTextField.self)
        .filter { !$0.isEditable && !$0.isHiddenOrHasHiddenAncestor }
        .map { ($0, dialogsFrame($0, in: root)) }
        .filter { abs($0.1.midY - frame.midY) <= max(frame.height, $0.1.height) / 2
            && $0.1.minX >= frame.maxX - 1 }
        .min { $0.1.minX < $1.1.minX }?.0
}

private func dialogsHueSaturationAlignment(_ findings: DialogFindings) throws {
    let form = "Hue/Saturation"
    let tag = "[adjustment row alignment] [\(form)]"
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let item = try dialogsItem(.hueSaturation, tag)
    let sheet = try dialogsPresent(controller, HueSaturationSheet.self, tag) {
        controller.showAdjustmentSheet(item)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    dialogsAligned([dialogsPresetRow(view, id: "adjustment-preset-popup")],
                   to: dialogsRow(view, label: "Range:", id: "hue-saturation-range"),
                   in: view, form, findings)
    let sliders = uiViews(view, as: NSSlider.self).filter { !$0.isHiddenOrHasHiddenAncestor }
    findings.check(!sliders.isEmpty, "[\(form)] no visible slider")
    for slider in sliders {
        guard let readout = dialogsReadout(of: slider, in: view) else {
            findings.check(false, "[\(form)] a slider at \(dialogsFrame(slider, in: view)) has no readout")
            continue
        }
        let gap = dialogsFrame(readout, in: view).minX - dialogsFrame(slider, in: view).maxX
        print("INFO: adjustment row alignment [\(form)]: readout \"\(readout.stringValue)\" "
            + "starts \(gap) pt after its slider, alignment \(readout.alignment.rawValue)")
        findings.check(readout.alignment == .left,
                       "[\(form)] the readout \"\(readout.stringValue)\" is not left-aligned")
        findings.check(gap <= 13,
                       "[\(form)] the readout \"\(readout.stringValue)\" starts \(gap) pt after its slider")
    }
    try dialogsDismiss(sheet, tag)
}

private func dialogsLevelsAlignment(_ findings: DialogFindings) throws {
    let form = "Levels"
    let tag = "[adjustment row alignment] [\(form)]"
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, LevelsAdjustmentEditor.self, tag) {
        controller.showLevels(nil)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    dialogsAligned([dialogsPresetRow(view, id: "adjustment-preset-popup"),
                    dialogsRow(view, label: "Channel:", id: "levels-channel")],
                   to: dialogsRow(view, label: "Black:", id: "levels-black"),
                   in: view, form, findings)
    try dialogsDismiss(sheet, tag)
}

private func dialogsCurvesAlignment(_ findings: DialogFindings) throws {
    let form = "Curves"
    let tag = "[adjustment row alignment] [\(form)]"
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, CurvesAdjustmentSheetController.self, tag) {
        controller.showCurves(nil)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    dialogsAligned([dialogsRow(view, label: "Channel:", id: "curves-channel"),
                    dialogsRow(view, label: "Edit:", id: "curves-edit-mode")],
                   to: dialogsPresetRow(view, id: "adjustment-preset-popup"),
                   in: view, form, findings)
    try dialogsDismiss(sheet, tag)
}

private func dialogsHdrAlignment(_ findings: DialogFindings) throws {
    let form = "HDR Toning"
    let tag = "[adjustment row alignment] [\(form)]"
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, HdrToningSheetController.self, tag) {
        controller.showHdrToning(nil)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    let method = dialogsRow(view, label: "Method:", id: "hdr-toning-method")
    dialogsAligned([dialogsPresetRow(view, id: "hdr-toning-preset-popup")], to: method,
                   in: view, form, findings)
    let popup = try uiControl(view, id: "hdr-toning-preset-popup", as: NSPopUpButton.self)
    let caption = try uiControl(view, id: "hdr-toning-preset-purpose", as: NSTextField.self)
    findings.check(popup.titleOfSelectedItem == HdrToningPreset.defaultName,
                   "[\(form)] the preset opens on \(popup.titleOfSelectedItem ?? "nil")")
    findings.check(caption.isHiddenOrHasHiddenAncestor, "[\(form)] the purpose shows with Default")
    if let line = popup.superview, let row = line.superview {
        let rowHeight = row.fittingSize.height, lineHeight = line.fittingSize.height
        print("INFO: adjustment row alignment [\(form)]: preset row \(rowHeight) pt, its line "
            + "\(lineHeight) pt with Default chosen")
        findings.check(abs(rowHeight - lineHeight) <= 0.5,
                       "[\(form)] with Default the preset row is \(rowHeight) pt, its line \(lineHeight) pt")
    } else {
        findings.check(false, "[\(form)] the preset pop-up has no row")
    }
    popup.selectItem(at: 1)
    try uiSend(popup, "\(tag) the first built-in look")
    view.layoutSubtreeIfNeeded()
    findings.check(!caption.isHiddenOrHasHiddenAncestor,
                   "[\(form)] the purpose is hidden with \(popup.titleOfSelectedItem ?? "nil")")
    if let methodPopup = method.control {
        let captionX = dialogsFrame(caption, in: view).minX
        let methodX = dialogsFrame(methodPopup, in: view).minX
        print("INFO: adjustment row alignment [\(form)]: purpose starts at \(captionX), Method's "
            + "pop-up at \(methodX)")
        findings.check(abs(captionX - methodX) <= 4,
                       "[\(form)] the purpose starts at \(captionX) pt, Method's pop-up at \(methodX) pt")
    }
    try dialogsDismiss(sheet, tag)
}

private func dialogsDevelopAlignment(_ findings: DialogFindings) throws {
    let form = "Develop Filter"
    let tag = "[adjustment row alignment] [\(form)]"
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, SliderSheetController.self, tag) {
        controller.showDevelopFilter(nil)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    // The slider sheet's card is 420 pt wide while this panel needs about 814 pt (the controls
    // beside the Masks section), so its rows are squeezed and their frames say nothing about
    // the columns. The preset row is checked by kind instead: the same house card row as the
    // slider rows, whose label and control columns it then shares.
    let first = try uiControl(view, id: "develop-filter-temperature", as: CardControlRow.self)
    let popup = try uiControl(view, id: "develop-filter-preset-popup", as: NSPopUpButton.self)
    let row = popup.superview
    print("INFO: adjustment row alignment [\(form)]: the preset row is "
        + (row.map { "\(type(of: $0))" } ?? "missing") + ", the Temp row \(type(of: first)); "
        + "the panel needs \(view.subviews.map(\.fittingSize.width).max() ?? 0) pt of a "
        + "\(view.bounds.width) pt card")
    findings.check(row is CardControlRow && dialogsLabel("Preset:", in: row ?? popup) != nil,
                   "[\(form)] the preset row is \(row.map { "\(type(of: $0))" } ?? "missing"), "
                   + "not a card row labelled \"Preset:\" like the Temp row")
    try dialogsDismiss(sheet, tag)
}

private func dialogsColorLookup(_ findings: DialogFindings) throws {
    let form = "Color Lookup"
    let tag = "[adjustment row alignment] [\(form)]"
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let item = try dialogsItem(.colorLookup, tag)
    let sheet = try dialogsPresent(controller, AdjustmentSheet.self, tag) {
        controller.showAdjustmentSheet(item)
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    findings.check((try? uiControl(view, id: "adjustment-preset-popup", as: NSView.self)) == nil,
                   "[\(form)] has a Preset row")
    let height = view.fittingSize.height
    print("INFO: adjustment row alignment [\(form)]: content \(height) pt")
    findings.check(height <= dialogsFitHeight, "[\(form)] content \(height) pt, over \(dialogsFitHeight)")
    try dialogsDismiss(sheet, tag)
}

/// "adjustment row alignment": the Preset rows of Hue/Saturation, Levels, Curves and HDR Toning
/// end their label and start their control where the rows below do (the Develop Filter's is the
/// same card row as its slider rows), HDR Toning's purpose caption sits under the control column
/// and takes no space while hidden, Hue/Saturation's readouts sit left-aligned beside their
/// sliders, and Color Lookup (no preset row) still opens inside the fit target.
func verifyAdjustmentRowAlignment() throws {
    let findings = DialogFindings("[adjustment row alignment]")
    try dialogsHueSaturationAlignment(findings)
    try dialogsLevelsAlignment(findings)
    try dialogsCurvesAlignment(findings)
    try dialogsHdrAlignment(findings)
    try dialogsDevelopAlignment(findings)
    try dialogsColorLookup(findings)
    try findings.finish()
    print("PASS: adjustment row alignment — the Preset rows of Hue/Saturation, Levels, Curves and "
        + "HDR Toning share the label and control columns of the rows below, and the Develop "
        + "Filter's is the card row its slider rows are; "
        + "HDR Toning's purpose sits under the control column and leaves no gap while hidden; "
        + "Hue/Saturation's readouts are left-aligned beside their sliders; Color Lookup opens "
        + "with no Preset row inside \(dialogsFitHeight) pt")
}
