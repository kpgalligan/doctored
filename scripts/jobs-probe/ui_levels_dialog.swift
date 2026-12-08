import AppKit

// "levels dialog fit", "levels dialog sliders" and "fine entry": the Levels dialog's content
// height in each form against the 668 pt fit target (a 1280 x 720 window's content, less the
// sheet window's frame), the input plot's Black/White/midtone markers and the sliders on its x
// scale, the Gamma slider's travel, the hint and footnote shown whole, and Fine entry (Levels,
// Curves, Threshold) opening without the keyboard focus, showing rounded text over exact stored
// values and showing every refusal. Controls are found by identifier and the editor's members by
// reflection, so the file names no product API made for it.

/// The tallest sheet content that keeps a sheet inside a 1280 x 720 window.
private let levelsFitHeight: CGFloat = 668

/// `object`'s stored property `label`, by reflection, an Optional unwrapped.
private func levelsMember<T>(_ object: Any, _ label: String, as type: T.Type) -> T? {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == label })?.value
    else { return nil }
    let mirror = Mirror(reflecting: value)
    if mirror.displayStyle == .optional { return mirror.children.first?.value as? T }
    return value as? T
}

/// A case's failed checks, collected so one run names every one of them.
private final class LevelsFindings {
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
private func levelsPresent<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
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

private func levelsDismiss(_ sheet: NSViewController, _ tag: String) throws {
    if let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) {
        try uiSend(cancel, "\(tag) Cancel")
    } else { sheet.dismiss(nil) }
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied }, seconds: 20)
}

private func levelsHas(_ root: NSView, _ id: String) -> Bool {
    uiViews(root, as: NSView.self).contains {
        $0.accessibilityIdentifier() == id || $0.identifier?.rawValue == id
    }
}

private func levelsLabels(_ root: NSView) -> [NSTextField] {
    uiViews(root, as: NSTextField.self).filter { !$0.isEditable }
}

/// The slider right of the label `label` on the label's row (the demo driver's rule).
private func levelsSlider(labeled label: String, in root: NSView) -> NSSlider? {
    let sliders = uiViews(root, as: NSSlider.self).filter { !$0.isHiddenOrHasHiddenAncestor }
        .map { ($0, $0.convert($0.bounds, to: nil)) }
    for field in levelsLabels(root) where field.stringValue == label
        && !field.isHiddenOrHasHiddenAncestor {
        let row = field.convert(field.bounds, to: nil)
        let onRow = sliders.filter {
            abs($0.1.midY - row.midY) <= max(row.height, $0.1.height) / 2 && $0.1.minX >= row.maxX - 1
        }
        if let nearest = onRow.min(by: { $0.1.minX < $1.1.minX }) { return nearest.0 }
    }
    return nil
}

/// Opens Fine entry's disclosure when the dialog has one; answers it.
@discardableResult
private func levelsOpenFine(_ root: NSView, id: String, _ tag: String) throws -> NSButton? {
    guard let disclosure = try? uiControl(root, id: "tone.\(id).disclosure", as: NSButton.self)
    else { return nil }
    if disclosure.state != .on {
        disclosure.state = .on
        try uiSend(disclosure, "\(tag) open Fine entry")
    }
    root.layoutSubtreeIfNeeded()
    return disclosure
}

/// Types `text` into the field `id` and ends the edit, as Return does.
private func levelsType(_ root: NSView, _ id: String, _ text: String, _ tag: String) throws {
    let field = try uiControl(root, id: id, as: NSTextField.self)
    field.stringValue = text
    try uiSend(field, "\(tag) \(id) ← \(text)")
}

private func levelsStage(_ sheet: LevelsAdjustmentEditor) -> LevelsStage {
    levelsMember(sheet, "stages", as: [LevelsChannel: LevelsStage].self)?[.rgb] ?? .identity
}

/// The window setup of `fixture` over zeroed bytes: nothing visible to measure.
private func levelsTransparentFixture() throws -> ImageDocument {
    let width = 64, height = 48
    guard let image = RasterImage.from(rgba: [UInt8](repeating: 0, count: width * height * 4),
                                       width: width, height: height),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "Transparent fixture allocation")
    }
    document.undoManager?.groupsByEvent = false
    document.updateChangeCount(.changeCleared)
    NSDocumentController.shared.addDocument(document)
    document.makeWindowControllers()
    if let window = document.windowControllers.first?.window {
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.orderFront(nil)
    }
    document.undoManager?.removeAllActions()
    return document
}

/// Whether a label's text fits its laid-out bounds (within 1 pt) at its own width. The cell's
/// size is constrained to the width it is given, so a one-line label is also measured unwrapped.
private func levelsFitsWhole(_ label: NSTextField) -> Bool {
    guard let cell = label.cell else { return false }
    let size = cell.cellSize(forBounds: NSRect(x: 0, y: 0, width: label.bounds.width, height: 10000))
    let lineFits = cell.wraps || label.attributedStringValue.size().width <= label.bounds.width
    return lineFits && size.width <= label.bounds.width + 1 && size.height <= label.bounds.height + 1
}

private func levelsFitForm(depth: Int, create: Bool, _ findings: LevelsFindings) throws {
    let form = "\(depth)-bit \(create ? "New Adjustment Layer" : "Image ▸ Adjustments")"
    let tag = "[levels dialog fit] [\(form)]"
    let document = depth == 8
        ? try fixture(width: 160, height: 120) : try precisionFixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try levelsPresent(controller, LevelsAdjustmentEditor.self, tag) {
        if create { controller.newAdjustmentLayerLevels(nil) } else { controller.showLevels(nil) }
    }
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    let ids = ["levels-channel", "levels-histogram", "levels-after-histogram", "levels-black",
               "levels-white", "levels-output-black", "levels-output-white", "levels-auto-tone",
               "levels-auto-color", "levels-auto-status", "tone.levels.units", "tone.levels.black",
               "tone.levels.white", "tone.levels.gamma", "tone.levels.output_black",
               "tone.levels.output_white"]
    for id in ids { findings.check(levelsHas(view, id), "[\(form)] \(id) is missing") }
    findings.check(buttons(view).contains { $0.title == "Reset" }, "[\(form)] Reset is missing")
    findings.check(levelsSlider(labeled: "Gamma:", in: view) != nil,
                   "[\(form)] no slider on the \"Gamma:\" row")
    let disclosure = try? uiControl(view, id: "tone.levels.disclosure", as: NSButton.self)
    findings.check(disclosure != nil, "[\(form)] no Fine entry disclosure (tone.levels.disclosure)")
    if let disclosure {
        findings.check(disclosure.state == .off, "[\(form)] Fine entry opens open")
    }
    if let status = try? uiControl(view, id: "levels-auto-status", as: NSTextField.self) {
        findings.check(status.isHiddenOrHasHiddenAncestor || !status.stringValue.isEmpty,
                       "[\(form)] levels-auto-status shows while empty")
    }
    let closed = view.fittingSize.height
    let closedWindow = view.window?.frame.height ?? 0
    try levelsOpenFine(view, id: "levels", tag)
    let open = view.fittingSize.height
    let feedback = levelsMember(sheet, "feedback", as: ToneSheetFeedback.self)?.isActive == true
    print("INFO: levels dialog fit [\(form)]: content \(closed) pt with Fine entry closed, "
        + "\(open) pt open; sheet window \(closedWindow) pt; After/⌥ display "
        + (feedback ? "active" : "inactive"))
    findings.check(closed <= levelsFitHeight,
                   "[\(form)] content \(closed) pt with Fine entry closed, over \(levelsFitHeight)")
    findings.check(open <= levelsFitHeight,
                   "[\(form)] content \(open) pt with Fine entry open, over \(levelsFitHeight)")
    if create, let reset = buttons(view).first(where: { $0.title == "Reset" }),
       let auto = try? uiControl(view, id: "levels-auto-tone", as: NSButton.self) {
        let resetFrame = reset.convert(reset.bounds, to: view)
        let autoFrame = auto.convert(auto.bounds, to: view)
        findings.check(abs(resetFrame.midY - autoFrame.midY) <= 1,
                       "[\(form)] Reset (midY \(resetFrame.midY)) is not on the Auto row "
                       + "(midY \(autoFrame.midY))")
    }
    if let footnote = levelsLabels(view).first(where: { $0.stringValue.hasPrefix("gamma > 1") }) {
        let width = footnote.attributedStringValue.size().width
        findings.check(width <= footnote.bounds.width,
                       "[\(form)] the footnote \"\(footnote.stringValue)\" needs \(width) pt and "
                       + "has \(footnote.bounds.width) pt")
    } else {
        findings.check(false, "[\(form)] no footnote starting \"gamma > 1\"")
    }
    if feedback {
        findings.check(levelsLabels(view).contains {
            $0.stringValue == "⌥-drag Black or White to see clipping."
                && !$0.isHiddenOrHasHiddenAncestor
        }, "[\(form)] no visible \"⌥-drag Black or White to see clipping.\" hint")
    }
    try levelsDismiss(sheet, tag)
}

/// The create dialog on a fully transparent document: Auto Tone's refusal shows whole.
private func levelsTransparentForm(_ findings: LevelsFindings) throws {
    let form = "8-bit New Adjustment Layer, transparent"
    let tag = "[levels dialog fit] [\(form)]"
    let document = try levelsTransparentFixture()
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try levelsPresent(controller, LevelsAdjustmentEditor.self, tag) {
        controller.newAdjustmentLayerLevels(nil)
    }
    let view = sheet.view
    try uiSend(try uiControl(view, id: "levels-auto-tone", as: NSButton.self), "\(tag) Auto Tone")
    view.layoutSubtreeIfNeeded()
    let status = try uiControl(view, id: "levels-auto-status", as: NSTextField.self)
    findings.check(!status.isHiddenOrHasHiddenAncestor, "[\(form)] levels-auto-status is hidden")
    findings.check(status.stringValue == LevelsAuto.nothingToMeasure,
                   "[\(form)] levels-auto-status reads \"\(status.stringValue)\"")
    findings.check(levelsFitsWhole(status),
                   "[\(form)] levels-auto-status is cut off in \(status.bounds.size)")
    let height = view.fittingSize.height
    print("INFO: levels dialog fit [\(form)]: content \(height) pt with the Auto status showing "
        + "and Fine entry closed")
    findings.check(height <= levelsFitHeight,
                   "[\(form)] content \(height) pt with the Auto status showing, over \(levelsFitHeight)")
    try levelsDismiss(sheet, tag)
}

/// "levels dialog fit": every form of the Levels dialog fits the 668 pt target with Fine entry
/// closed and open, keeps every control, puts Reset on the Auto row, and shows its hint,
/// footnote and Auto status whole.
func verifyLevelsDialogFit() throws {
    let findings = LevelsFindings("[levels dialog fit]")
    for depth in [8, 16] {
        for create in [true, false] { try levelsFitForm(depth: depth, create: create, findings) }
    }
    try levelsTransparentForm(findings)
    try findings.finish()
    print("PASS: levels dialog fit — at 8 and 16 bits, New Adjustment Layer and Image ▸ "
        + "Adjustments: every control present, Fine entry closed behind its disclosure, content "
        + "at most \(levelsFitHeight) pt closed and open, Reset on the Auto row, the footnote and "
        + "the ⌥ hint whole, the Auto status hidden while empty and shown whole when Auto refuses")
}

/// One pixel's samples.
private func levelsPixel(_ rep: NSBitmapImageRep, _ x: Int, _ y: Int) -> [Int] {
    var sample = [Int](repeating: 0, count: max(rep.samplesPerPixel, 4))
    rep.getPixel(&sample, atX: x, y: y)
    return Array(sample.prefix(rep.samplesPerPixel))
}

/// "levels dialog sliders": the Black and White knobs sit on the input plot's x for their
/// value, the plot draws Black, White and midtone markers, the Gamma slider has travel around 1
/// and an unmoved Gamma slider never rewrites a gamma.
func verifyLevelsDialogSliders() throws {
    let tag = "[levels dialog sliders]"
    let findings = LevelsFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try levelsPresent(controller, LevelsAdjustmentEditor.self, tag) {
        controller.newAdjustmentLayerLevels(nil)
    }
    let view = sheet.view
    guard let plot = levelsMember(sheet, "plot", as: HistogramView.self),
          let gamma = levelsMember(sheet, "gammaSlider", as: NSSlider.self) else {
        throw ProbeFailure(description: "\(tag) the editor's plot or gammaSlider is missing")
    }
    let black = try uiControl(view, id: "levels-black", as: NSSlider.self)
    let white = try uiControl(view, id: "levels-white", as: NSSlider.self)
    view.layoutSubtreeIfNeeded()
    if let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
        view.cacheDisplay(in: view.bounds, to: rep)
    }
    let inner = plot.bounds.insetBy(dx: 1, dy: 1)
    func plotX(_ value: Double) -> CGFloat { inner.minX + CGFloat(value) * inner.width }
    print("INFO: levels dialog sliders: plot \(plot.bounds.width) pt wide, sliders "
        + "\(black.bounds.width) pt, knobThickness \(black.knobThickness)")
    for (slider, name, value) in [(black, "Black", 0.0), (black, "Black", 0.24), (black, "Black", 0.99),
                                  (white, "White", 0.01), (white, "White", 0.93), (white, "White", 1.0)] {
        slider.doubleValue = value
        try uiSend(slider, "\(tag) \(name) \(value)")
        guard let cell = slider.cell as? NSSliderCell else {
            throw ProbeFailure(description: "\(tag) \(name) has no slider cell")
        }
        let knob = cell.knobRect(flipped: slider.isFlipped)
        let centre = plot.convert(NSPoint(x: knob.midX, y: knob.midY), from: slider).x
        print("INFO: levels dialog sliders: \(name) \(value): knob centre \(centre) pt in the plot, "
            + "plot x \(plotX(value)) pt")
        findings.check(abs(centre - plotX(value)) <= 1,
                       "\(name) at \(value): knob centre \(centre) pt, the plot's x \(plotX(value)) pt")
    }

    // An interior stage with gamma ≠ 1, so no marker sits on the plot's frame.
    black.doubleValue = 0.24
    try uiSend(black, "\(tag) Black 0.24")
    white.doubleValue = 0.93
    try uiSend(white, "\(tag) White 0.93")
    try levelsOpenFine(view, id: "levels", tag)
    try levelsType(view, "tone.levels.gamma", "0.75", tag)
    let stage = levelsStage(sheet)
    findings.check(abs(stage.black - 0.24) <= 1e-12 && abs(stage.white - 0.93) <= 1e-12
                   && abs(stage.gamma - 0.75) <= 1e-12,
                   "the stage is \(stage.black) / \(stage.white) / \(stage.gamma), not 0.24 / 0.93 / 0.75")
    try pumpUntil({ plot.bins != nil || plot.unavailableReason != nil }, seconds: 30)
    plot.bins = nil
    plot.unavailableReason = nil
    guard let rep = plot.bitmapImageRepForCachingDisplay(in: plot.bounds) else {
        throw ProbeFailure(description: "\(tag) the plot has no bitmap")
    }
    plot.cacheDisplay(in: plot.bounds, to: rep)
    let scale = CGFloat(rep.pixelsWide) / plot.bounds.width
    let firstRow = Int((inner.minY * scale).rounded(.up))
    let lastRow = Int((inner.maxY * scale).rounded(.down)) - 1
    let background = levelsPixel(rep, Int(plotX(0.10) * scale), (firstRow + lastRow) / 2)
    /// Inner rows where the ±1 pt band at `value` differs from the background, of all inner rows.
    func rowsMarked(at value: Double) -> (Int, Int) {
        let low = max(Int(((plotX(value) - 1) * scale).rounded(.down)), Int((inner.minX * scale).rounded(.up)))
        let high = min(Int(((plotX(value) + 1) * scale).rounded(.up)) - 1,
                       Int((inner.maxX * scale).rounded(.down)) - 1)
        var marked = 0
        for row in firstRow...lastRow {
            let differs = (low...max(low, high)).contains { column in
                zip(levelsPixel(rep, column, row), background).contains { abs($0 - $1) > 3 }
            }
            if differs { marked += 1 }
        }
        return (marked, lastRow - firstRow + 1)
    }
    let midtone = 0.24 + 0.69 * pow(0.5, 0.75)
    for (name, value) in [("Black", 0.24), ("White", 0.93), ("midtone", midtone)] {
        let (marked, rows) = rowsMarked(at: value)
        findings.check(Double(marked) >= 0.4 * Double(rows),
                       "the \(name) marker band at \(value) differs from the ground in \(marked) of \(rows) rows")
    }
    let (stray, rows) = rowsMarked(at: 0.40)
    findings.check(stray == 0, "the band at 0.40 differs from the ground in \(stray) of \(rows) rows")

    // Gamma's travel around 1.
    try levelsType(view, "tone.levels.gamma", "0.75", tag)
    let low = gamma.doubleValue
    try levelsType(view, "tone.levels.gamma", "1.33", tag)
    let high = gamma.doubleValue
    let range = gamma.maxValue - gamma.minValue
    print("INFO: levels dialog sliders: the Gamma slider sits at \(low) for gamma 0.75 and at "
        + "\(high) for 1.33, of \(gamma.minValue)…\(gamma.maxValue)")
    findings.check(abs(high - low) >= 0.25 * range,
                   "gamma 0.75 and 1.33 are \(abs(high - low) / range * 100) % of the Gamma slider apart")

    // An unmoved slider never rewrites the gamma it shows.
    try levelsType(view, "tone.levels.gamma", "7.3", tag)
    try uiSend(gamma, "\(tag) the unmoved Gamma slider")
    let kept = levelsStage(sheet).gamma
    findings.check(kept == 7.3, "the unmoved Gamma slider rewrote gamma 7.3 as \(kept)")
    try levelsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: levels dialog sliders — the Black and White knobs sit within 1 pt of the plot's x "
        + "for 0, 0.24, 0.99 / 0.01, 0.93, 1; the plot marks Black 0.24, White 0.93 and the gamma "
        + "0.75 midtone and nothing at 0.40; gamma 0.75 and 1.33 are at least a quarter of the "
        + "Gamma slider apart; an unmoved Gamma slider keeps gamma 7.3")
}

/// "fine entry": Levels, Curves and Threshold open without the keyboard focus in a field, show
/// rounded text over exact stored values, and show every refusal.
func verifyFineEntry() throws {
    let tag = "[fine entry]"
    let findings = LevelsFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)

    // Focus, once each dialog shows.
    let focusForms: [(String, () throws -> NSViewController)] = [
        ("Levels create", { try levelsPresent(controller, LevelsAdjustmentEditor.self, tag) {
            controller.newAdjustmentLayerLevels(nil) } }),
        ("Curves create", { try levelsPresent(controller, CurvesAdjustmentSheetController.self, tag) {
            controller.newAdjustmentLayerCurves(nil) } }),
        ("Threshold", { try levelsPresent(controller, SliderSheetController.self, tag) {
            controller.showThreshold(nil) } }),
        ("Threshold create", { try levelsPresent(controller, AdjustmentLayerSheetController.self, tag) {
            controller.newAdjustmentLayerThreshold(nil) } }),
    ]
    for (name, open) in focusForms {
        let sheet = try open()
        let settled = Date().addingTimeInterval(0.2)
        while Date() < settled { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
        let responder = sheet.view.window?.firstResponder
        print("INFO: fine entry [\(name)]: first responder "
            + (responder.map { String(describing: type(of: $0)) } ?? "none"))
        findings.check(!(responder is NSText), "\(name) opens with the keyboard focus in a field")
        try levelsDismiss(sheet, tag)
    }

    // Levels: rounded text, exact stored values, then its refusals.
    let levels = try levelsPresent(controller, LevelsAdjustmentEditor.self, tag) {
        controller.newAdjustmentLayerLevels(nil)
    }
    let view = levels.view
    let disclosure = try levelsOpenFine(view, id: "levels", tag)
    let exact = 0.24209677419354844
    let blackSlider = try uiControl(view, id: "levels-black", as: NSSlider.self)
    blackSlider.doubleValue = exact
    try uiSend(blackSlider, "\(tag) Black slider")
    let blackField = try uiControl(view, id: "tone.levels.black", as: NSTextField.self)
    findings.check(blackField.stringValue == "0.2421", "Levels Black shows \"\(blackField.stringValue)\"")
    let units = try uiControl(view, id: "tone.levels.units", as: NSPopUpButton.self)
    units.selectItem(at: 1)
    try uiSend(units, "\(tag) native codes")
    findings.check(blackField.stringValue == "61.73",
                   "Levels Black in 8-bit codes shows \"\(blackField.stringValue)\"")
    units.selectItem(at: 0)
    try uiSend(units, "\(tag) normalized")
    let gammaText = "0.7430721450571741"
    try levelsType(view, "tone.levels.gamma", gammaText, tag)
    let gammaField = try uiControl(view, id: "tone.levels.gamma", as: NSTextField.self)
    findings.check(gammaField.stringValue == "0.743", "Levels Gamma shows \"\(gammaField.stringValue)\"")
    findings.check(levelsStage(levels).gamma == 0.7430721450571741,
                   "Levels stored gamma \(levelsStage(levels).gamma) for \(gammaText)")
    try levelsType(view, "tone.levels.white", "0.9", tag)
    findings.check(levelsStage(levels).black == exact,
                   "typing White changed the stored Black to \(levelsStage(levels).black)")

    let error = try uiControl(view, id: "tone.levels.error", as: NSTextField.self)
    let whiteField = try uiControl(view, id: "tone.levels.white", as: NSTextField.self)
    findings.check(error.isHiddenOrHasHiddenAncestor, "tone.levels.error shows while empty")
    try levelsType(view, "tone.levels.white", "0.1", tag)
    findings.check(!error.isHiddenOrHasHiddenAncestor && !error.stringValue.isEmpty,
                   "White 0.1 below Black is refused with no visible message")
    if let disclosure {
        disclosure.state = .off
        try uiSend(disclosure, "\(tag) close Fine entry over a refused White")
        findings.check(disclosure.state == .on, "Fine entry closed over a refused White")
        findings.check(!whiteField.isHiddenOrHasHiddenAncestor, "the refused White field is hidden")
        findings.check(!error.isHiddenOrHasHiddenAncestor, "the refusal hid when Fine entry was closed")
    } else {
        findings.check(false, "Levels has no Fine entry disclosure to close")
    }
    try levelsType(view, "tone.levels.white", "0.9", tag)
    findings.check(error.isHiddenOrHasHiddenAncestor, "a valid White left tone.levels.error showing")
    if let disclosure, let fine = uiViews(view, as: FineToneControls.self).first {
        disclosure.state = .off
        try uiSend(disclosure, "\(tag) close Fine entry")
        findings.check(disclosure.state == .off, "a valid Fine entry did not close")
        whiteField.stringValue = "0.1"
        findings.check(!fine.accept(), "accept() took White 0.1 below Black")
        findings.check(disclosure.state == .on, "a refusal while closed left Fine entry closed")
        findings.check(!error.isHiddenOrHasHiddenAncestor && !error.stringValue.isEmpty,
                       "a refusal while closed shows no message")
    }
    try levelsDismiss(levels, tag)

    // 16-bit Levels in native codes.
    let deep = try precisionFixture(width: 160, height: 120)
    defer { deep.close() }
    let deepController = try editor(deep)
    let deepLevels = try levelsPresent(deepController, LevelsAdjustmentEditor.self, tag) {
        deepController.newAdjustmentLayerLevels(nil)
    }
    try levelsOpenFine(deepLevels.view, id: "levels", tag)
    let deepBlack = try uiControl(deepLevels.view, id: "levels-black", as: NSSlider.self)
    deepBlack.doubleValue = exact
    try uiSend(deepBlack, "\(tag) 16-bit Black slider")
    let deepUnits = try uiControl(deepLevels.view, id: "tone.levels.units", as: NSPopUpButton.self)
    deepUnits.selectItem(at: 1)
    try uiSend(deepUnits, "\(tag) 16-bit native codes")
    let deepField = try uiControl(deepLevels.view, id: "tone.levels.black", as: NSTextField.self)
    findings.check(deepField.stringValue == "15865.81",
                   "16-bit Levels Black in codes shows \"\(deepField.stringValue)\"")
    try levelsDismiss(deepLevels, tag)

    // Threshold: rounded text, then its out-of-range refusal.
    let threshold = try levelsPresent(controller, SliderSheetController.self, tag) {
        controller.showThreshold(nil)
    }
    guard let level = uiViews(threshold.view, as: NSSlider.self).first else {
        throw ProbeFailure(description: "\(tag) Threshold has no slider")
    }
    level.doubleValue = 0.5234567
    try uiSend(level, "\(tag) Threshold slider")
    let levelField = try uiControl(threshold.view, id: "tone.threshold.level", as: NSTextField.self)
    findings.check(levelField.stringValue == "0.5235", "Threshold Level shows \"\(levelField.stringValue)\"")
    let thresholdError = try uiControl(threshold.view, id: "tone.threshold.error", as: NSTextField.self)
    findings.check(thresholdError.isHiddenOrHasHiddenAncestor, "tone.threshold.error shows while empty")
    try levelsType(threshold.view, "tone.threshold.level", "2", tag)
    findings.check(!thresholdError.isHiddenOrHasHiddenAncestor && !thresholdError.stringValue.isEmpty,
                   "Threshold 2 is refused with no visible message")
    try levelsDismiss(threshold, tag)

    // Curves: point 2's input.
    let curves = try levelsPresent(controller, CurvesAdjustmentSheetController.self, tag) {
        controller.newAdjustmentLayerCurves(nil)
    }
    let point = try uiControl(curves.view, id: "tone.curves.point", as: NSPopUpButton.self)
    point.selectItem(at: 1)
    try uiSend(point, "\(tag) Curves point 2")
    let input = try uiControl(curves.view, id: "tone.curves.input", as: NSTextField.self)
    findings.check(input.stringValue == "1.0000", "Curves point 2 input shows \"\(input.stringValue)\"")
    try levelsDismiss(curves, tag)
    try findings.finish()
    print("PASS: fine entry — Levels, Curves and Threshold (both forms) open with no field focused; "
        + "Levels shows 0.2421 / 61.73 / 0.743 (16-bit 15865.81), Threshold 0.5235 and Curves "
        + "1.0000 over exact stored values; the Levels and Threshold refusals show their message, a "
        + "refused block stays open and a refusal opens a closed one")
}
