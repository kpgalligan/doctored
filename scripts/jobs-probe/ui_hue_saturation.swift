import AppKit

// "hue saturation layout" and "hue saturation strip": the Hue/Saturation dialog keeps one height
// whatever Range and Colorize show, names its Colorize trio apart from the shift trio, shows the
// placement rows greyed where they do nothing, and carries a hue strip whose band handles move
// the placement and whose two rows show the band and the core's result for every hue. Controls
// are found by identifier, title and label, the strip by its identifier as a plain view, and the
// sheet's and the strip's state by reflection, so the file names no product API made for it.

/// The tallest sheet content that keeps a sheet inside a 1280 x 720 window.
private let hueSatFitHeight: CGFloat = 668

/// A case's failed checks, collected so one run names every one of them.
private final class HueSatFindings {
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

/// Opens the Hue/Saturation dialog, Image ▸ Adjustments or New Adjustment Layer.
private func hueSatOpen(_ controller: EditorViewController, create: Bool,
                        _ tag: String) throws -> HueSaturationSheet {
    guard let index = AdjustmentMenuOrder.newOps.firstIndex(of: .hueSaturation) else {
        throw ProbeFailure(description: "\(tag) no Hue/Saturation tag")
    }
    let item = NSMenuItem(title: "Hue/Saturation…", action: nil, keyEquivalent: "")
    item.tag = index
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    if create { controller.newAdjustmentLayerOp(item) } else { controller.showAdjustmentSheet(item) }
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? HueSaturationSheet }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Hue/Saturation sheet") }
    return sheet
}

private func hueSatDismiss(_ sheet: NSViewController, _ tag: String) throws {
    if let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) {
        try uiSend(cancel, "\(tag) Cancel")
    } else { sheet.dismiss(nil) }
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied }, seconds: 20)
}

/// Range ← `index` (0 Master, 1 Reds, …), as choosing from the pop-up does.
private func hueSatRange(_ root: NSView, _ index: Int, _ tag: String) throws {
    let popup = try uiControl(root, id: "hue-saturation-range", as: NSPopUpButton.self)
    popup.selectItem(at: index)
    try uiSend(popup, "\(tag) Range \(popup.titleOfSelectedItem ?? "?")")
    root.layoutSubtreeIfNeeded()
}

/// Colorize ← `on`, as a click on the checkbox does.
private func hueSatColorize(_ root: NSView, _ on: Bool, _ tag: String) throws {
    guard let box = buttons(root).first(where: { $0.title == "Colorize" }) else {
        throw ProbeFailure(description: "\(tag) no Colorize checkbox")
    }
    box.state = on ? .on : .off
    try uiSend(box, "\(tag) Colorize \(on ? "on" : "off")")
    root.layoutSubtreeIfNeeded()
}

private func hueSatLabels(_ root: NSView) -> [NSTextField] {
    uiViews(root, as: NSTextField.self).filter { !$0.isEditable }
}

private func hueSatVisibleLabel(_ text: String, in root: NSView) -> NSTextField? {
    hueSatLabels(root).first { $0.stringValue == text && !$0.isHiddenOrHasHiddenAncestor }
}

/// The visible slider right of the visible label `label` on the label's row.
private func hueSatSlider(labeled label: String, in root: NSView) -> NSSlider? {
    let sliders = uiViews(root, as: NSSlider.self).filter { !$0.isHiddenOrHasHiddenAncestor }
        .map { ($0, $0.convert($0.bounds, to: nil)) }
    for field in hueSatLabels(root) where field.stringValue == label
        && !field.isHiddenOrHasHiddenAncestor {
        let row = field.convert(field.bounds, to: nil)
        let onRow = sliders.filter {
            abs($0.1.midY - row.midY) <= max(row.height, $0.1.height) / 2 && $0.1.minX >= row.maxX - 1
        }
        if let nearest = onRow.min(by: { $0.1.minX < $1.1.minX }) { return nearest.0 }
    }
    return nil
}

/// The readout right of `slider` on its row.
private func hueSatReadout(of slider: NSSlider, in root: NSView) -> String? {
    let frame = slider.convert(slider.bounds, to: nil)
    return hueSatLabels(root).filter { !$0.isHiddenOrHasHiddenAncestor }
        .map { ($0, $0.convert($0.bounds, to: nil)) }
        .filter { abs($0.1.midY - frame.midY) <= max(frame.height, $0.1.height) / 2
            && $0.1.minX >= frame.maxX - 1 }
        .min { $0.1.minX < $1.1.minX }?.0.stringValue
}

/// The strip, found by its identifier as a plain view.
private func hueSatStrip(_ root: NSView) -> NSView? {
    uiViews(root, as: NSView.self).first {
        $0.accessibilityIdentifier() == "hue-saturation-strip" && !$0.isHiddenOrHasHiddenAncestor
    }
}

/// `value` with one level of Optional removed (nil for an empty one).
private func hueSatUnwrapped(_ value: Any) -> Any? {
    let mirror = Mirror(reflecting: value)
    guard mirror.displayStyle == .optional else { return value }
    return mirror.children.first?.value
}

/// The stored property `label` of `value` (its class's or a superclass's), unwrapped.
private func hueSatMember(_ value: Any, _ label: String) -> Any? {
    var mirror: Mirror? = Mirror(reflecting: value)
    while let current = mirror {
        if let child = current.children.first(where: { $0.label == label }) {
            return hueSatUnwrapped(child.value)
        }
        mirror = current.superclassMirror
    }
    return nil
}

/// The sheet's Reds placement (`placements[0]`), by reflection.
private func hueSatRedsPlacement(_ sheet: HueSaturationSheet, _ key: String) -> Double? {
    guard let placements = hueSatMember(sheet, "placements"),
          let reds = Mirror(reflecting: placements).children.first?.value else { return nil }
    return hueSatMember(reds, key) as? Double
}

/// The strip's own placement value `key`, by reflection; nil when it has none.
private func hueSatStripPlacement(_ strip: NSView, _ key: String) -> Double? {
    guard let placement = hueSatMember(strip, "placement") else { return nil }
    return hueSatMember(placement, key) as? Double
}

/// One synthesized mouse event delivered straight to `view` at `point` (view coordinates).
private func hueSatMouse(_ view: NSView, _ type: NSEvent.EventType, _ point: NSPoint,
                         _ tag: String) throws {
    guard let window = view.window, let event = NSEvent.mouseEvent(
        with: type, location: view.convert(point, to: nil), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "\(tag) could not create the \(type) event")
    }
    switch type {
    case .leftMouseDown: view.mouseDown(with: event)
    case .leftMouseDragged: view.mouseDragged(with: event)
    default: view.mouseUp(with: event)
    }
}

/// The angle between two hues, 0…180.
private func hueSatAngle(_ a: Double, _ b: Double) -> Double {
    let d = abs(a - b).truncatingRemainder(dividingBy: 360)
    return min(d, 360 - d)
}

// MARK: - hue saturation layout

private func hueSatLayoutForm(create: Bool, _ findings: HueSatFindings) throws {
    let form = create ? "New Adjustment Layer" : "Image ▸ Adjustments"
    let tag = "[hue saturation layout] [\(form)]"
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try hueSatOpen(controller, create: create, tag)
    let view = sheet.view
    view.layoutSubtreeIfNeeded()
    var heights: [(String, CGFloat)] = []

    func state(_ name: String, colorize: Bool, band: Bool) {
        view.layoutSubtreeIfNeeded()
        heights.append((name, view.fittingSize.height))
        for label in ["Hue:", "Saturation:", "Lightness:"] {
            let shown = hueSatVisibleLabel(label, in: view) != nil
            findings.check(shown == !colorize,
                           "[\(form)] [\(name)] \"\(label)\" is \(shown ? "shown" : "hidden")")
        }
        for label in ["Tint hue:", "Tint saturation:", "Tint lightness:"] {
            let shown = hueSatVisibleLabel(label, in: view) != nil
            findings.check(shown == colorize,
                           "[\(form)] [\(name)] \"\(label)\" is \(shown ? "shown" : "hidden")")
        }
        if !colorize {
            let tints = hueSatLabels(view).filter {
                $0.stringValue.hasPrefix("Tint") && !$0.isHiddenOrHasHiddenAncestor
            }
            findings.check(tints.isEmpty, "[\(form)] [\(name)] shows \(tints.map(\.stringValue))")
        }
        for (label, value) in [("Center:", "0°"), ("Inner:", "15°"), ("Falloff:", "30°")] {
            guard let slider = hueSatSlider(labeled: label, in: view) else {
                findings.check(false, "[\(form)] [\(name)] no visible \"\(label)\" row")
                continue
            }
            let readout = hueSatReadout(of: slider, in: view) ?? "none"
            let enabled = band && !colorize
            findings.check(slider.isEnabled == enabled, "[\(form)] [\(name)] \"\(label)\" is "
                           + (slider.isEnabled ? "enabled" : "disabled"))
            if !band {
                findings.check(readout == "—", "[\(form)] [\(name)] \"\(label)\" reads \(readout)")
            } else if !colorize {
                findings.check(readout == value,
                               "[\(form)] [\(name)] \"\(label)\" reads \(readout), not \(value)")
            }
        }
    }

    state("Master", colorize: false, band: false)
    try hueSatRange(view, 1, tag)
    state("Reds", colorize: false, band: true)
    try hueSatColorize(view, true, tag)
    state("Reds + Colorize", colorize: true, band: true)
    try hueSatColorize(view, false, tag)
    try hueSatRange(view, 0, tag)
    try hueSatColorize(view, true, tag)
    state("Master + Colorize", colorize: true, band: false)

    print("INFO: hue saturation layout [\(form)]: content "
        + heights.map { "\($0.0) \($0.1) pt" }.joined(separator: ", "))
    let tallest = heights.map(\.1).max() ?? 0, shortest = heights.map(\.1).min() ?? 0
    findings.check(tallest - shortest <= 0.5, "[\(form)] the content moves between \(shortest) and "
                   + "\(tallest) pt: \(heights.map { "\($0.0) \($0.1)" })")
    findings.check(tallest <= hueSatFitHeight, "[\(form)] content \(tallest) pt, over \(hueSatFitHeight)")
    findings.check(!hueSatLabels(view).contains { $0.stringValue == "Colorize replaces, not shifts" },
                   "[\(form)] still carries the footnote \"Colorize replaces, not shifts\"")
    findings.check(hueSatLabels(view).contains { $0.stringValue == "one undo step" },
                   "[\(form)] no footnote \"one undo step\"")
    try hueSatDismiss(sheet, tag)
}

/// "hue saturation layout": in both forms the dialog's content keeps one height (within 0.5 pt,
/// inside the fit target) on Master, Reds, Reds + Colorize and Master + Colorize; the shift
/// trio reads Hue/Saturation/Lightness and Colorize's own trio Tint hue/saturation/lightness,
/// one at a time; Center, Inner and Falloff show in every state, enabled only for a band without
/// Colorize (0°/15°/30° on Reds) and reading "—" on Master; the footnote is "one undo step".
func verifyHueSaturationLayout() throws {
    let findings = HueSatFindings("[hue saturation layout]")
    for create in [false, true] { try hueSatLayoutForm(create: create, findings) }
    try findings.finish()
    print("PASS: hue saturation layout — Image ▸ Adjustments and New Adjustment Layer keep one "
        + "content height on Master, Reds, Reds + Colorize and Master + Colorize inside "
        + "\(hueSatFitHeight) pt; the Tint trio replaces Hue/Saturation/Lightness under Colorize; "
        + "Center, Inner and Falloff always show, greyed on Master (—) and under Colorize, "
        + "0°/15°/30° on Reds; the footnote is \"one undo step\"")
}

// MARK: - hue saturation strip

/// "hue saturation strip": the strip shows in every state; on Reds its handles move the band's
/// Center, Falloff and Inner (the sliders and the Preset row follow), a centre drag ending just
/// left of 0° reads 0° (never "-0°"), the Center slider moves
/// the strip, and with the band at 60° and Hue +120 the lower row turns 60° into 180° and leaves
/// 240° alone while the upper row dims the hues outside the band; on Master nothing is dimmed and
/// a drag moves nothing.
func verifyHueSaturationStrip() throws {
    let tag = "[hue saturation strip]"
    let findings = HueSatFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)

    // Present in every state.
    let survey = try hueSatOpen(controller, create: false, tag)
    let states: [(String, () throws -> Void)] = [
        ("Master", {}),
        ("Reds", { try hueSatRange(survey.view, 1, tag) }),
        ("Reds + Colorize", { try hueSatColorize(survey.view, true, tag) }),
        ("Master + Colorize", {
            try hueSatColorize(survey.view, false, tag)
            try hueSatRange(survey.view, 0, tag)
            try hueSatColorize(survey.view, true, tag)
        }),
    ]
    for (name, enter) in states {
        try enter()
        findings.check(hueSatStrip(survey.view) != nil, "[\(name)] no visible hue-saturation-strip")
    }
    try hueSatDismiss(survey, tag)

    let sheet = try hueSatOpen(controller, create: false, tag)
    let view = sheet.view
    try hueSatRange(view, 1, tag)
    guard let strip = hueSatStrip(view) else {
        findings.check(false, "[Reds] no hue-saturation-strip to drag")
        try hueSatDismiss(sheet, tag)
        try findings.finish()
        return
    }
    view.layoutSubtreeIfNeeded()
    let width = strip.bounds.width
    print("INFO: hue saturation strip: \(width) x \(strip.bounds.height) pt")
    func x(_ hue: Double) -> CGFloat { strip.bounds.minX + CGFloat(hue / 360) * width }
    func drag(_ from: Double, _ to: Double) throws {
        let y = strip.bounds.midY
        try hueSatMouse(strip, .leftMouseDown, NSPoint(x: x(from), y: y), tag)
        try hueSatMouse(strip, .leftMouseDragged, NSPoint(x: x((from + to) / 2), y: y), tag)
        try hueSatMouse(strip, .leftMouseDragged, NSPoint(x: x(to), y: y), tag)
        try hueSatMouse(strip, .leftMouseUp, NSPoint(x: x(to), y: y), tag)
    }
    func slider(_ label: String) -> NSSlider? { hueSatSlider(labeled: label, in: view) }

    try drag(1, 51)
    let center = hueSatRedsPlacement(sheet, "center")
    findings.check(center == 50, "the centre drag 1° → 51° leaves Reds' centre at \(String(describing: center))")
    let centerSlider = slider("Center:")
    findings.check(centerSlider?.doubleValue == 50,
                   "the Center slider reads \(String(describing: centerSlider?.doubleValue)) after the drag")
    let centerText = centerSlider.flatMap { hueSatReadout(of: $0, in: view) }
    findings.check(centerText == "50°", "the Center readout reads \(centerText ?? "none")")
    let preset = (try? uiControl(view, id: "adjustment-preset-popup", as: NSPopUpButton.self))?
        .titleOfSelectedItem
    findings.check(preset == "Custom", "the Preset row reads \(preset ?? "none") after the drag")

    try drag(95, 110)
    let falloff = hueSatRedsPlacement(sheet, "falloff")
    findings.check(falloff == 45, "the outer drag 95° → 110° leaves Falloff \(String(describing: falloff))")
    findings.check(slider("Falloff:")?.doubleValue == 45,
                   "the Falloff slider reads \(String(describing: slider("Falloff:")?.doubleValue))")
    try drag(65, 75)
    let inner = hueSatRedsPlacement(sheet, "inner")
    findings.check(inner == 25, "the inner drag 65° → 75° leaves Inner \(String(describing: inner))")
    // A centre drag from 50° that ends at −0.3° rounds to zero: it is 0°, never −0.
    try drag(50, -0.3)
    let zero = hueSatRedsPlacement(sheet, "center")
    findings.check(zero == 0 && zero?.sign == .plus,
                   "the centre drag 50° → −0.3° leaves Reds' centre at \(String(describing: zero))")
    let zeroText = centerSlider.flatMap { hueSatReadout(of: $0, in: view) }
    findings.check(zeroText == "0°", "after the drag to −0.3° the Center readout reads \(zeroText ?? "none")")

    if let centerSlider {
        centerSlider.doubleValue = 60
        try uiSend(centerSlider, "\(tag) Center 60")
    }
    let stripCenter = hueSatStripPlacement(strip, "center")
    findings.check(stripCenter == 60,
                   "the Center slider at 60 leaves the strip's centre at \(String(describing: stripCenter))")
    if let hue = slider("Hue:") {
        hue.doubleValue = 120
        try uiSend(hue, "\(tag) Reds Hue +120")
    } else {
        findings.check(false, "no visible Hue slider on Reds")
    }

    /// One capture of the strip; `color` reads a hue's column at `row` pt from the top, in sRGB.
    /// The samples are read raw and converted from the capture's own colour space
    /// (`NSBitmapImageRep.colorAt` names its colour in the generic calibrated space, which on a
    /// wide-gamut screen turns pure blue into 229°).
    func capture() -> ((Double, CGFloat) -> NSColor?)? {
        strip.layoutSubtreeIfNeeded()
        guard let rep = strip.bitmapImageRepForCachingDisplay(in: strip.bounds) else { return nil }
        strip.cacheDisplay(in: strip.bounds, to: rep)
        let scale = CGFloat(rep.pixelsWide) / width
        let top = CGFloat((1 << rep.bitsPerSample) - 1)
        let first = rep.bitmapFormat.contains(.alphaFirst) ? 1 : 0
        print("INFO: hue saturation strip: capture \(rep.pixelsWide) x \(rep.pixelsHigh) px in "
            + "\(rep.colorSpace.localizedName ?? "an unnamed space")")
        return { hue, row in
            let column = Int(((hue + 0.5) / 360 * Double(width) * Double(scale)).rounded(.down))
            var sample = [Int](repeating: 0, count: max(rep.samplesPerPixel, 4))
            rep.getPixel(&sample, atX: column, y: Int(row * scale))
            let components = (first..<(first + 3)).map { CGFloat(sample[$0]) / top } + [1]
            return NSColor(colorSpace: rep.colorSpace, components: components, count: 4)
                .usingColorSpace(.sRGB)
        }
    }
    // The upper row is 18 pt, the lower 10 pt with 2 pt between: their middles are 9 pt and
    // 25 pt from the top.
    let upper: CGFloat = 9, lower: CGFloat = 25
    if let color = capture() {
        for (hue, want) in [(60.0, 180.0), (240.0, 240.0)] {
            let seen = color(hue, lower).map { Double($0.hueComponent) * 360 }
            print("INFO: hue saturation strip: lower row at \(hue)° has hue \(String(describing: seen))")
            findings.check(seen.map { hueSatAngle($0, want) <= 10 } == true,
                           "the lower row at \(hue)° has hue \(String(describing: seen)), not \(want) ± 10")
        }
        let inside = color(50, upper).map { Double($0.brightnessComponent) }
        let outside = color(240, upper).map { Double($0.brightnessComponent) }
        print("INFO: hue saturation strip: upper row brightness \(String(describing: inside)) at 50°, "
            + "\(String(describing: outside)) at 240°")
        findings.check(inside.map { $0 >= 0.9 } == true,
                       "the upper row at 50° (inside the band) has brightness \(String(describing: inside))")
        findings.check(outside.map { $0 <= 0.3 } == true,
                       "the upper row at 240° (outside the band) has brightness \(String(describing: outside))")
    } else {
        findings.check(false, "the strip gives no capture")
    }

    try hueSatRange(view, 0, tag)
    if let color = capture() {
        let master = color(240, upper).map { Double($0.brightnessComponent) }
        findings.check(master.map { $0 >= 0.9 } == true,
                       "on Master the upper row at 240° has brightness \(String(describing: master))")
    }
    let placements = String(describing: hueSatMember(sheet, "placements"))
    try drag(1, 51)
    try drag(200, 240)
    let after = String(describing: hueSatMember(sheet, "placements"))
    findings.check(after == placements, "a drag on Master moved a placement: \(placements) → \(after)")
    try hueSatDismiss(sheet, tag)
    try findings.finish()
    print("PASS: hue saturation strip — present on Master, Reds and under Colorize; on Reds the "
        + "centre drag sets Center 50 (slider and readout, Preset Custom), the outer drag Falloff "
        + "45, the inner drag Inner 25, a centre drag to −0.3° reads 0°, and the Center slider "
        + "moves the strip; with Hue +120 the "
        + "lower row turns 60° to 180° and keeps 240°, the upper row dims 240° and not 50°; on "
        + "Master nothing is dimmed and a drag moves nothing")
}
