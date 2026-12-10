import AppKit

// Filters ▸ Neural Filters ▸ Depth Blur… through its own sheet at 8 and 16 bits, with the
// depth model from the shared fixture store ($DR_JOBS_PROBE_FIXTURES/models, filled once by
// `scripts/fill_model_fixtures.py`; read only, never deleted from). Without a ready model there
// the case prints its SKIP line. "depth blur focus controls", "depth blur preview proxy" and
// "zero centred sliders" present the sheet over a synthetic capture (no model) and end with
// Cancel; the last also measures `BlockSliderCell`'s fill.

/// A case's failed checks, collected so one run names every one of them.
private final class DepthBlurFindings {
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

/// A synthetic capture over a whole `width × height` layer, no model: a 4 × 3 depth ramp and,
/// with `subject`, two masked samples.
private func syntheticDepthInput(width: Int, height: Int, subject: Bool) -> DepthBlurInput {
    DepthBlurInput(frame: CGRect(x: 0, y: 0, width: width, height: height),
                   depth: DepthMap(width: 4, height: 3, samples: (0..<12).map { Float($0) / 11 + 0.25 }),
                   subject: subject ? [0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 0] : nil)
}

/// Depth Blur's sheet over `input` on layer 0, presented and visible.
private func presentDepthBlur(_ controller: EditorViewController, _ document: ImageDocument,
                              _ input: DepthBlurInput) throws -> DepthBlurSheetController {
    let sheet = DepthBlurSheetController(document: document, canvas: controller.canvas, layer: 0, input: input)
    controller.presentAsSheet(sheet)
    try pumpUntil({ sheet.view.window?.isVisible == true }, seconds: 30)
    return sheet
}

/// The sheet's Cancel through its own action, then the sheet gone.
private func cancelDepthBlur(_ sheet: DepthBlurSheetController, _ tag: String) throws {
    guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        throw ProbeFailure(description: "\(tag) no Cancel button")
    }
    try uiSend(cancel, "\(tag) Cancel")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// A mouse-down at the unit point `at` of `view`, handed straight to the view (no posted event).
private func depthBlurClick(_ view: NSView, at unit: CGPoint, _ tag: String) throws {
    guard let window = view.window else { throw ProbeFailure(description: "\(tag) the well has no window") }
    let local = NSPoint(x: view.bounds.minX + unit.x * view.bounds.width,
                        y: view.bounds.minY + unit.y * view.bounds.height)
    guard let event = NSEvent.mouseEvent(
        with: .leftMouseDown, location: view.convert(local, to: nil), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "\(tag) could not create the click")
    }
    view.mouseDown(with: event)
}

/// "depth blur focus controls": the picker reads Focal Point with its own tooltip; its cross
/// shows only while a picked point drives the focus; Focal Distance is disabled while Focus
/// Subject is on and, moved, clears the picked point so the request sends the distance; without
/// a subject Focus Subject is disabled with a tooltip saying what to do instead.
func verifyDepthBlurFocusControls() throws {
    let tag = "[depth blur focus controls]"
    let findings = DepthBlurFindings(tag)
    let document = try fixture(width: 320, height: 240)
    defer { document.close() }
    let controller = try editor(document)

    let input = syntheticDepthInput(width: 320, height: 240, subject: true)
    let sheet = try presentDepthBlur(controller, document, input)
    let labels = uiViews(sheet.view, as: NSTextField.self).map(\.stringValue)
    findings.check(labels.contains("Focal Point:") && !labels.contains("Blur Center:"),
                   "the picker's label: \(labels.filter { $0.hasSuffix(":") })")
    let well = try uiControl(sheet.view, id: "blur-center", as: NSView.self)
    findings.check(well.toolTip == "Click or drag to choose the point that stays sharp",
                   "the well's tooltip is \(well.toolTip ?? "nil")")
    let focus = try uiControl(sheet.view, id: "depth-blur-focus-subject", as: NSButton.self)
    let distance = try uiControl(sheet.view, id: "depth-blur-focal_distance", as: NSSlider.self)
    findings.check(!sheet.picker.showsPoint, "at open the cross shows with no picked point")
    findings.check(!distance.isEnabled, "at open Focal Distance is enabled under Focus subject")

    try depthBlurClick(well, at: CGPoint(x: 0.25, y: 0.75), tag)
    findings.check(sheet.settings.focalPoint != nil && !sheet.settings.focusSubject && focus.state == .off,
                   "a well click: point \(String(describing: sheet.settings.focalPoint)), "
                   + "Focus subject \(sheet.settings.focusSubject)")
    findings.check(sheet.picker.showsPoint, "a picked point does not show the cross")
    findings.check(distance.isEnabled, "a picked point leaves Focal Distance disabled")

    focus.state = .on
    try uiSend(focus, "\(tag) Focus subject on")
    findings.check(!sheet.picker.showsPoint, "Focus subject on still shows the cross")
    findings.check(!distance.isEnabled, "Focus subject on leaves Focal Distance enabled")
    focus.state = .off
    try uiSend(focus, "\(tag) Focus subject off")
    findings.check(sheet.picker.showsPoint, "Focus subject off does not show the picked point again")
    findings.check(distance.isEnabled, "Focus subject off leaves Focal Distance disabled")

    distance.doubleValue = 40
    try uiSend(distance, "\(tag) Focal Distance 40")
    findings.check(sheet.settings.focalPoint == nil, "Focal Distance keeps the picked point")
    findings.check(!sheet.picker.showsPoint, "Focal Distance leaves the cross showing")
    let params = DepthBlurRun.params(sheet.settings, input, layerOrigin: .zero, scale: 1)
    findings.check(params["focal_point"] == nil && (params["focal_distance"] as? Double) == 40,
                   "the request after Focal Distance 40: focal_point "
                   + "\(String(describing: params["focal_point"])), focal_distance "
                   + "\(String(describing: params["focal_distance"]))")
    try cancelDepthBlur(sheet, tag)

    let bare = try presentDepthBlur(controller, document, syntheticDepthInput(width: 320, height: 240,
                                                                                subject: false))
    let bareFocus = try uiControl(bare.view, id: "depth-blur-focus-subject", as: NSButton.self)
    let bareDistance = try uiControl(bare.view, id: "depth-blur-focal_distance", as: NSSlider.self)
    findings.check(!bareFocus.isEnabled
                   && bareFocus.toolTip == "No subject found: pick a focal point or set Focal Distance",
                   "without a subject Focus subject is enabled \(bareFocus.isEnabled), tooltip "
                   + "\(bareFocus.toolTip ?? "nil")")
    findings.check(bareDistance.isEnabled, "without a subject Focal Distance is disabled")
    findings.check(!bare.picker.showsPoint, "without a subject the cross shows with no picked point")
    try cancelDepthBlur(bare, tag)
    try findings.finish()
    print("PASS: depth blur focus controls — the picker is labelled Focal Point with its own tooltip; "
        + "the cross shows only while a picked point drives the focus; Focal Distance is disabled under "
        + "Focus subject and, moved, clears the point so the request sends focal_distance 40 and no "
        + "focal_point; with no subject Focus subject is disabled with its tooltip")
}

/// "depth blur preview proxy": the sheet's preview has a proxy stage above 1 MP at 8 and 16 bits
/// (none at 320 × 240), and every request carries the capture's once-encoded depth and subject.
func verifyDepthBlurPreviewProxy() throws {
    let tag = "[depth blur preview proxy]"
    let findings = DepthBlurFindings(tag)
    let cases: [(String, () throws -> ImageDocument, Int, Int, Bool)] = [
        ("8-bit 1600×1200", { try fixture(width: 1600, height: 1200) }, 1600, 1200, true),
        ("16-bit 1600×1200", { try precisionFixture(width: 1600, height: 1200) }, 1600, 1200, true),
        ("8-bit 320×240", { try fixture(width: 320, height: 240) }, 320, 240, false),
        ("16-bit 320×240", { try precisionFixture(width: 320, height: 240) }, 320, 240, false),
    ]
    for (name, make, width, height, proxied) in cases {
        let document = try make()
        defer { document.close() }
        let controller = try editor(document)
        let sheet = try presentDepthBlur(controller, document,
                                         syntheticDepthInput(width: width, height: height, subject: true))
        findings.check(sheet.previewIsProxied == proxied,
                       "\(name): previewIsProxied \(sheet.previewIsProxied), expected \(proxied)")
        try cancelDepthBlur(sheet, "\(tag) \(name)")
    }

    let input = syntheticDepthInput(width: 320, height: 240, subject: true)
    var plain = DepthBlurSettings()
    plain.focusSubject = false
    var picked = plain
    picked.blurStrength = 90
    picked.focalPoint = CGPoint(x: 100, y: 80)
    for (name, settings, scale) in [("defaults", plain, 1.0), ("a picked point at a proxy's 3×", picked, 3.0)] {
        let depth = DepthBlurRun.params(settings, input, layerOrigin: .zero, scale: scale)["depth"]
            as? [String: Any]
        let sent = depth?["samples"] as? String
        findings.check(sent == input.encodedSamples, "\(name): the samples are not the capture's encoded string")
        let words = (sent.flatMap { Data(base64Encoded: $0) }).map { data in
            stride(from: 0, to: data.count - 3, by: 4).map { i in
                UInt32(data[i]) | UInt32(data[i + 1]) << 8 | UInt32(data[i + 2]) << 16 | UInt32(data[i + 3]) << 24
            }
        }
        findings.check(words == input.depth.samples.map(\.bitPattern),
                       "\(name): the sent samples do not decode to the depth map bit for bit")
    }
    var subject = DepthBlurSettings()
    subject.focusSubject = true
    let depth = DepthBlurRun.params(subject, input, layerOrigin: .zero, scale: 1)["depth"] as? [String: Any]
    findings.check(input.encodedSubject != nil && depth?["subject"] as? String == input.encodedSubject,
                   "with Focus subject on the subject is not the capture's encoded string")
    try findings.finish()
    print("PASS: depth blur preview proxy — the preview has a proxy stage at 1600×1200 at 8 and 16 bits "
        + "and none at 320×240; two settings (one at a proxy's 3×) send the capture's one encoded "
        + "samples string, which decodes to the depth map bit for bit, and Focus subject sends its "
        + "encoded subject")
}

/// "zero centred sliders": Depth Blur's −50…50 sliders fill from 0 on macOS 26 (`neutralValue`),
/// and `BlockSliderCell` fills from the position of 0 on a straddling range, from the start on
/// an unsigned one.
func verifyZeroCentredSliders() throws {
    let tag = "[zero centred sliders]"
    let findings = DepthBlurFindings(tag)
    let document = try fixture(width: 320, height: 240)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try presentDepthBlur(controller, document, syntheticDepthInput(width: 320, height: 240,
                                                                                 subject: true))
    if #available(macOS 26, *) {
        for key in ["warmth", "brightness", "saturation"] {
            let slider = try uiControl(sheet.view, id: "depth-blur-\(key)", as: NSSlider.self)
            findings.check(slider.neutralValue == 0, "\(key)'s neutralValue is \(slider.neutralValue)")
        }
        let fresh = NSSlider(value: 0, minValue: -50, maxValue: 50, target: nil, action: nil)
        print("INFO: zero centred sliders: a fresh −50…50 NSSlider's neutralValue is \(fresh.neutralValue)")
        findings.check(fresh.neutralValue != 0, "a fresh −50…50 NSSlider already fills from 0")
    } else {
        print("INFO: zero centred sliders: macOS 15 has no neutralValue; the system sliders are not checked")
    }
    try cancelDepthBlur(sheet, tag)

    func block(_ low: Double, _ high: Double, _ value: Double) throws -> (BlockSlider, BlockSliderCell, NSRect) {
        let slider = BlockSlider(frame: NSRect(x: 0, y: 0, width: 180, height: 21))
        slider.minValue = low
        slider.maxValue = high
        slider.doubleValue = value
        guard let cell = slider.cell as? BlockSliderCell else {
            throw ProbeFailure(description: "\(tag) a BlockSlider without its cell")
        }
        // Drawing once gives the cell its track, which `knobRect(flipped:)` reads.
        if let rep = slider.bitmapImageRepForCachingDisplay(in: slider.bounds) {
            slider.cacheDisplay(in: slider.bounds, to: rep)
        }
        return (slider, cell, cell.barRect(flipped: slider.isFlipped))
    }
    let (signed, cell, track) = try block(-50, 50, 0)
    let zeroX = track.minX + cell.knobThickness / 2 + 0.5 * (track.width - cell.knobThickness)
    let atZero = cell.accentRect(inTrack: track, flipped: signed.isFlipped)
    print("INFO: zero centred sliders: track \(track), zero at \(zeroX), knob centre at 0 "
        + "\(cell.knobRect(flipped: signed.isFlipped).midX), fill \(atZero)")
    findings.check(atZero.isEmpty, "a BlockSlider at 0 of −50…50 fills \(atZero)")
    signed.doubleValue = 25
    let atQuarter = cell.accentRect(inTrack: track, flipped: signed.isFlipped)
    let knob = cell.knobRect(flipped: signed.isFlipped)
    findings.check(abs(atQuarter.minX - zeroX) <= 1 && abs(atQuarter.maxX - knob.midX) <= 0.01,
                   "a BlockSlider at 25 of −50…50 fills \(atQuarter); zero at \(zeroX), knob centre "
                   + "\(knob.midX)")
    let (unsigned, unsignedCell, unsignedTrack) = try block(0, 1, 0.5)
    let half = unsignedCell.accentRect(inTrack: unsignedTrack, flipped: unsigned.isFlipped)
    findings.check(half.minX == unsignedTrack.minX && !half.isEmpty,
                   "a BlockSlider at 0.5 of 0…1 fills \(half) in the track \(unsignedTrack)")
    try findings.finish()
    print("PASS: zero centred sliders — Depth Blur's Warmth, Brightness and Saturation fill from 0 "
        + "(neutralValue 0 on macOS 26, a fresh slider's is its minimum); a BlockSlider on −50…50 "
        + "shows no fill at 0 and fills from the position of 0 to the knob at 25; one on 0…1 fills "
        + "from the track's start")
}

private func depthBlurSheet(_ controller: EditorViewController, _ tag: String) throws -> DepthBlurSheetController {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    controller.showDepthBlur(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? DepthBlurSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 120)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Depth Blur sheet") }
    return sheet
}

private func verifyDepthBlurSheet(depth: Int) throws {
    let tag = "[depth blur sheet \(depth)-bit]"
    let document = depth == 8
        ? try fixture(width: 320, height: 240) : try precisionFixture(width: 320, height: 240)
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        document.close()
    }
    let controller = try editor(document)
    let canvas: ImageCanvasView = controller.canvas
    guard let base = document.doc, base.isHighDepth == (depth == 16) else {
        throw ProbeFailure(description: "\(tag) the fixture's depth")
    }
    try require(uiValidates(controller, "showDepthBlur:"), "\(tag) Depth Blur… validates")
    let entries = document.history.entries.count
    let alerts = AutomationAlerts.recorded.count
    let recorded = try uiRecorded {
        let sheet = try depthBlurSheet(controller, tag)
        let strength = try uiControl(sheet.view, id: "depth-blur-blur_strength", as: NSSlider.self)
        strength.doubleValue = 90
        try uiSend(strength, "\(tag) Blur Strength")
        try require(sheet.settings.blurStrength == 90, "\(tag) the slider sets Blur Strength")
        try pumpUntil({ canvas.previewImage != nil }, seconds: 120)
        try require(document.doc === base && document.undoManager?.canUndo != true,
                    "\(tag) the preview leaves the document untouched")
        guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
            throw ProbeFailure(description: "\(tag) no Apply button")
        }
        try uiSend(apply, "\(tag) Apply")
        try pumpUntil({ document.doc !== base && sheet.view.window?.isVisible != true
                        && !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 120)
    }
    try require(canvas.previewImage == nil, "\(tag) Apply leaves no preview")
    try require(document.history.entries.count == entries + 1
                && document.undoManager?.undoActionName == "Depth Blur",
                "\(tag) one \"Depth Blur\" step: \(document.history.entries.map(\.name))")
    let number = { (key: String) in (recorded.first?.arguments[key] as? NSNumber)?.doubleValue }
    try require(recorded.count == 1 && recorded[0].tool == "depth_blur" && number("blur_strength") == 90
                && recorded[0].arguments["depth"] == nil && recorded[0].arguments["output"] as? String == "layer",
                "\(tag) one recorded depth_blur step with the settings and no depth map: "
                + "\(recorded.map { "\($0.tool) \($0.arguments.keys.sorted())" })")
    try require(AutomationAlerts.recorded.count == alerts, "\(tag) no alert: \(uiAlerts())")
    document.undoManager?.undo()
    try require(document.doc === base, "\(tag) one undo restores the document")
}

/// "depth blur sheet": Filters ▸ Neural Filters ▸ Depth Blur… at 8 and 16 bits with the fixture
/// store's model: the sheet runs the model once, Blur Strength previews with the document
/// untouched, and Apply is one "Depth Blur" step recording the settings and no depth map.
func verifyDepthBlurSheet() throws {
    // The sheet captures Vision's subject whenever it finds one; the request carries it only
    // with Focus Subject on, as the recorded step's replay does (`needsSubject: focus_subject`).
    let input = DepthBlurInput(frame: CGRect(x: 0, y: 0, width: 2, height: 2),
                               depth: DepthMap(width: 2, height: 2, samples: [0, 1, 2, 3]),
                               subject: [255, 0, 0, 0])
    var settings = DepthBlurSettings()
    for focus in [true, false] {
        settings.focusSubject = focus
        let depth = DepthBlurRun.params(settings, input, layerOrigin: .zero, scale: 1)["depth"] as? [String: Any]
        try require((depth?["subject"] != nil) == focus,
                    "[depth blur sheet] the subject mask is sent only with Focus subject on (focus \(focus))")
    }
    let folder = URL(fileURLWithPath: ProcessInfo.processInfo.environment["DR_JOBS_PROBE_FIXTURES"]
        ?? (NSHomeDirectory() + "/devel/doctored-fixtures")).appendingPathComponent("models")
    let store = ModelStore(directory: folder, catalog: ModelCatalog.entries)
    guard let entry = ModelCatalog.entry(capability: "depth"), store.state(entry.id) == .ready else {
        print("SKIP: depth blur sheet — no fixture model store at \(folder.path)")
        return
    }
    let previous = ModelStore.shared
    ModelStore.shared = store
    defer { ModelStore.shared = previous }
    try verifyDepthBlurSheet(depth: 8)
    try verifyDepthBlurSheet(depth: 16)
    print("PASS: depth blur sheet — at 8 and 16 bits Filters ▸ Neural Filters ▸ Depth Blur… runs the fixture "
        + "store's model once and opens the sheet; Blur Strength 90 previews with the document untouched; "
        + "Apply is one \"Depth Blur\" step, one recorded depth_blur step carrying the settings and no depth "
        + "map, and one undo; the request carries the subject mask only with Focus subject on")
}
