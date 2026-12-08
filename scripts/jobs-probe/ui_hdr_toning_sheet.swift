import AppKit

// Image ▸ Adjustments ▸ HDR Toning…'s sheet through its own controls: "hdr toning sheet fit" (on
// a 32-bit document, so Mode shows, the sheet fits a 1280 x 720 window with every control in
// view, its height never moves as the Preset pop-up goes from Default through each look to
// Custom, the caption always shows its line, the rows keep the house columns, the hint is one
// line and every Method item has a tooltip) and "hdr toning slider scale" (Radius and Strength
// travel on a logarithmic track: their knobs, ends, middle and round trips against an oracle
// written here, and a knob sent unmoved never turns Default or a look into Custom). Controls are
// found by identifier or label and the sheet's values by reflection over its `settings`, so the
// file names no product API made for it; the helpers and the fit height (`dialogsFitHeight`) are
// `ui_adjustment_dialogs.swift`'s.

/// The sheet's values, by reflection.
private func hdrSheetSettings(_ sheet: HdrToningSheetController) throws -> HdrToningSettings {
    guard let settings = Mirror(reflecting: sheet).children
            .first(where: { $0.label == "settings" })?.value as? HdrToningSettings else {
        throw ProbeFailure(description: "the HDR Toning sheet has no settings")
    }
    return settings
}

/// The visible card row whose label reads `label`.
private func hdrSheetRow(_ root: NSView, _ label: String) throws -> CardControlRow {
    guard let row = uiViews(root, as: CardControlRow.self).first(where: {
        !$0.isHiddenOrHasHiddenAncestor
            && ($0.arrangedSubviews.first as? NSTextField)?.stringValue == label
    }) else {
        throw ProbeFailure(description: "no visible \(label) row")
    }
    return row
}

private func hdrSheetSlider(_ row: CardControlRow, _ label: String) throws -> NSSlider {
    guard let slider = row.slider else {
        throw ProbeFailure(description: "the \(label) row has no slider")
    }
    return slider
}

/// Where the knob sits along its track, 0 at the left end and 1 at the right.
private func hdrSheetFraction(_ slider: NSSlider) -> Double {
    (slider.doubleValue - slider.minValue) / (slider.maxValue - slider.minValue)
}

/// The oracle: a logarithmic track puts `value` at (ln v − ln lo) / (ln hi − ln lo).
private func hdrSheetLogFraction(_ value: Double, _ low: Double, _ high: Double) -> Double {
    (log(value) - log(low)) / (log(high) - log(low))
}

private func hdrSheetListed(_ values: [CGFloat]) -> String {
    values.map { String(format: "%.1f", $0) }.joined(separator: "/")
}

/// "hdr toning sheet fit": on a uniform 1.5 float document the sheet's content and its window
/// keep one height, at most 668 pt, from Default through the eight looks to Custom, the caption
/// showing Default's line, each look's purpose, then Custom's; the sheet is at most 1280 pt wide,
/// every visible card row keeps its 106 pt label and 180 pt slider, the hint is one line, every
/// Method item has a tooltip, and every control is in view at once.
func verifyHdrToningSheetFit() throws {
    let tag = "[hdr toning sheet fit]"
    let findings = DialogFindings(tag)
    let document = try uniformFloat(1.5)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, HdrToningSheetController.self, tag) {
        controller.showHdrToning(nil)
    }
    let view = sheet.view
    let popup = try uiControl(view, id: "hdr-toning-preset-popup", as: NSPopUpButton.self)
    let caption = try uiControl(view, id: "hdr-toning-preset-purpose", as: NSTextField.self)
    var heights: [CGFloat] = []
    var frames: [CGFloat] = []
    func record(_ step: String, caption expected: String) {
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        view.window?.layoutIfNeeded()
        view.layoutSubtreeIfNeeded()
        heights.append(view.fittingSize.height)
        frames.append(view.window?.frame.height ?? 0)
        print("INFO: \(tag) \(step): content \(view.fittingSize.height) pt, window "
            + "\(view.window?.frame.height ?? 0) pt; caption "
            + (caption.isHiddenOrHasHiddenAncestor ? "hidden" : "shown")
            + " \"\(caption.stringValue)\"")
        findings.check(!caption.isHiddenOrHasHiddenAncestor, "the caption is hidden with \(step)")
        findings.check(caption.stringValue == expected,
                       "with \(step) the caption reads \"\(caption.stringValue)\", not "
                       + "\"\(expected)\"")
    }
    record("Default", caption: "Local Adaptation at its defaults.")

    // Every control in view at once, the house columns, the hint and the Method tooltips: at open.
    for label in ["Preset:", "Method:", "Mode:", "Radius:", "Strength:", "Gamma:", "Exposure:",
                  "Detail:", "Shadow:", "Highlight:", "Vibrance:", "Saturation:"] {
        findings.check(dialogsLabel(label, in: view) != nil, "no visible \(label) label at open")
    }
    let smooth = buttons(view).first { $0.title == "Smooth Edges" }
    findings.check(smooth.map { !$0.isHiddenOrHasHiddenAncestor } == true,
                   "the Smooth Edges checkbox is not visible at open")
    for id in ["hdr-toning-preset-popup", "hdr-toning-preset-purpose", "hdr-toning-method",
               "hdr-toning-mode", "hdr-toning-curve"] {
        let control = try? uiControl(view, id: id, as: NSView.self)
        findings.check(control.map { !$0.isHiddenOrHasHiddenAncestor } == true,
                       "\(id) is not visible at open")
    }
    let width = view.frame.width
    print("INFO: \(tag) the sheet is \(width) pt wide")
    findings.check(width <= 1280, "the sheet is \(width) pt wide, over 1280")
    for row in uiViews(view, as: CardControlRow.self) where !row.isHiddenOrHasHiddenAncestor {
        let label = row.arrangedSubviews.first
        let name = (label as? NSTextField)?.stringValue ?? "?"
        let labelWidth = label.map(dialogsWidth) ?? 0
        findings.check(abs(labelWidth - 106) <= 0.5,
                       "the \"\(name)\" row's label is \(labelWidth) pt wide, not 106")
        if let slider = row.slider {
            let sliderWidth = dialogsWidth(slider)
            findings.check(abs(sliderWidth - 180) <= 0.5,
                           "the \"\(name)\" row's slider is \(sliderWidth) pt wide, not 180")
        }
    }
    if let hint = uiViews(view, as: NSTextField.self)
        .first(where: { $0.stringValue.contains("flattens it") }) {
        let line = NSLayoutManager().defaultLineHeight(for: hint.font ?? DS.sans(12))
        print("INFO: \(tag) the hint is \(hint.frame.height) pt tall; one line is \(line) pt.")
        findings.check(hint.frame.height <= 1.5 * line,
                       "the hint is \(hint.frame.height) pt tall, more than one \(line) pt line")
    } else {
        findings.check(false, "no hint saying the document flattens")
    }
    let method = try uiControl(view, id: "hdr-toning-method", as: NSPopUpButton.self)
    for item in method.itemArray {
        findings.check(!(item.toolTip ?? "").isEmpty, "the Method item \(item.title) has no tooltip")
    }

    // The eight looks, then Custom.
    let looks = Array(HdrToningPreset.builtIns.dropFirst())
    for (offset, look) in looks.enumerated() {
        popup.selectItem(at: offset + 1)
        try uiSend(popup, "\(tag) \(look.name)")
        findings.check(popup.titleOfSelectedItem == look.name,
                       "item \(offset + 1) chose \(popup.titleOfSelectedItem ?? "nil"), not \(look.name)")
        record(look.name, caption: look.purpose ?? "")
    }
    let detail = try hdrSheetRow(view, "Detail:")
    let detailSlider = try hdrSheetSlider(detail, "Detail:")
    detailSlider.doubleValue = detail.sliderValue == 100 ? 120 : 100
    try uiSend(detailSlider, "\(tag) Detail moved")
    findings.check(popup.titleOfSelectedItem == "Custom",
                   "moving Detail chose \(popup.titleOfSelectedItem ?? "nil"), not Custom")
    record("Custom", caption: "Your own values; Save Preset… keeps them.")

    print("INFO: \(tag) content heights \(hdrSheetListed(heights)); window heights "
        + "\(hdrSheetListed(frames))")
    if let tallest = heights.max() {
        findings.check(tallest <= dialogsFitHeight,
                       "the content is up to \(tallest) pt tall, over \(dialogsFitHeight)")
    }
    if let low = heights.min(), let high = heights.max() {
        findings.check(high - low <= 0.5, "the content's height moves: \(hdrSheetListed(heights))")
    }
    if let low = frames.min(), let high = frames.max() {
        findings.check(high - low <= 0.5, "the window's height moves: \(hdrSheetListed(frames))")
    }
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: hdr toning sheet fit — on a 32-bit document the sheet's content is "
        + "\(String(format: "%.1f", heights.max() ?? 0)) pt tall (at most \(dialogsFitHeight)) "
        + "and \(String(format: "%.1f", width)) pt wide, one height from Default through the "
        + "eight looks to Custom with the caption always showing its line; every control is in "
        + "view, the rows keep their 106 / 180 pt columns, the hint is one line and every Method "
        + "item has a tooltip")
}

/// "hdr toning slider scale": Radius (1…500 px) and Strength (0.1…4) on a logarithmic track,
/// against the oracle `hdrSheetLogFraction`: their defaults' knobs; a knob sent unmoved changes
/// nothing; the ends report the range's ends exactly and the middle its geometric mean; set
/// values come back exactly; and Natural's 32 / 0.4 sit at their places and survive an unmoved
/// send with the pop-up still on Natural.
func verifyHdrToningSliderScale() throws {
    let tag = "[hdr toning slider scale]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, HdrToningSheetController.self, tag) {
        controller.showHdrToning(nil)
    }
    let view = sheet.view
    let popup = try uiControl(view, id: "hdr-toning-preset-popup", as: NSPopUpButton.self)
    let radius = try hdrSheetRow(view, "Radius:")
    let strength = try hdrSheetRow(view, "Strength:")
    let radiusSlider = try hdrSheetSlider(radius, "Radius:")
    let strengthSlider = try hdrSheetSlider(strength, "Strength:")
    let rows: [(name: String, row: CardControlRow, slider: NSSlider, low: Double, high: Double,
                key: WritableKeyPath<HdrLocalAdaptation, Double>)] = [
        ("Radius", radius, radiusSlider, 1, 500, \.radius),
        ("Strength", strength, strengthSlider, 0.1, 4, \.strength),
    ]

    // The defaults' knobs, then each knob sent unmoved.
    let opening = try hdrSheetSettings(sheet)
    for (name, _, slider, low, high, key) in rows {
        let seeded = opening.local[keyPath: key]
        let fraction = hdrSheetFraction(slider)
        let oracle = hdrSheetLogFraction(seeded, low, high)
        print("INFO: \(tag) \(name) \(seeded) sits at \(fraction) of the track; the oracle "
            + "\(oracle)")
        findings.check(abs(fraction - oracle) < 1e-9,
                       "\(name) \(seeded) sits at \(fraction) of the track, not \(oracle)")
        try uiSend(slider, "\(tag) \(name) unmoved")
    }
    let unmoved = try hdrSheetSettings(sheet)
    findings.check(popup.titleOfSelectedItem == HdrToningPreset.defaultName,
                   "the knobs sent unmoved left the pop-up on \(popup.titleOfSelectedItem ?? "nil")")
    findings.check(unmoved == opening, "the knobs sent unmoved changed the settings")

    // The ends, the middle and set values' round trips.
    for (name, row, slider, low, high, key) in rows {
        slider.doubleValue = slider.minValue
        try uiSend(slider, "\(tag) \(name) at its left end")
        let atLow = try hdrSheetSettings(sheet).local[keyPath: key]
        findings.check(atLow == low, "\(name)'s left end reports \(atLow), not \(low)")
        slider.doubleValue = slider.maxValue
        try uiSend(slider, "\(tag) \(name) at its right end")
        let atHigh = try hdrSheetSettings(sheet).local[keyPath: key]
        findings.check(atHigh == high, "\(name)'s right end reports \(atHigh), not \(high)")
        slider.doubleValue = slider.minValue + 0.5 * (slider.maxValue - slider.minValue)
        try uiSend(slider, "\(tag) \(name) at the middle")
        let atMiddle = try hdrSheetSettings(sheet).local[keyPath: key]
        let mean = (low * high).squareRoot()
        print("INFO: \(tag) \(name) ends \(atLow) / \(atHigh), middle \(atMiddle) (oracle \(mean))")
        findings.check(abs(atMiddle - mean) < 1e-9,
                       "\(name)'s middle reports \(atMiddle), not \(mean)")
        let seeds = name == "Radius" ? [1.0, 16, 500] : [0.1, 0.52, 4]
        for value in seeds {
            row.setValue(value)
            try uiSend(slider, "\(tag) \(name) set to \(value) and sent unmoved")
            let back = try hdrSheetSettings(sheet).local[keyPath: key]
            findings.check(back == value, "\(name) set to \(value) comes back \(back)")
        }
    }

    // Natural: its values at their places, and an unmoved send keeps it chosen.
    guard let natural = HdrToningPreset.builtIns.first(where: { $0.name == "Natural" }) else {
        throw ProbeFailure(description: "\(tag) no built-in Natural")
    }
    popup.selectItem(withTitle: natural.name)
    try uiSend(popup, "\(tag) Natural")
    findings.check(popup.titleOfSelectedItem == natural.name,
                   "choosing Natural left the pop-up on \(popup.titleOfSelectedItem ?? "nil")")
    for (name, row, slider, low, high, key) in rows {
        let want = natural.local[keyPath: key]
        findings.check(row.sliderValue == want, "with Natural \(name) holds \(row.sliderValue), not \(want)")
        let fraction = hdrSheetFraction(slider)
        let oracle = hdrSheetLogFraction(want, low, high)
        findings.check(abs(fraction - oracle) < 1e-9,
                       "with Natural \(name) \(want) sits at \(fraction) of the track, not \(oracle)")
        try uiSend(slider, "\(tag) \(name) unmoved with Natural")
    }
    let kept = try hdrSheetSettings(sheet)
    findings.check(popup.titleOfSelectedItem == natural.name,
                   "the knobs sent unmoved turned Natural into \(popup.titleOfSelectedItem ?? "nil")")
    findings.check(kept.local == natural.local, "the knobs sent unmoved changed Natural's values")
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: hdr toning slider scale — Radius 1…500 px and Strength 0.1…4 travel on a "
        + "logarithmic track (16 px at \(String(format: "%.4f", hdrSheetLogFraction(16, 1, 500))) "
        + "of it): their ends report 1 / 500 and 0.1 / 4 exactly, their middles √500 and √0.4, "
        + "set values come back exactly, and a knob sent unmoved keeps Default and Natural chosen")
}
