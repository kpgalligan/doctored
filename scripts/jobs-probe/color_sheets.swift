import AppKit

// View ▸ Show Clipping on a 32-bit document, View ▸ Proof Setup ▸ Custom…, Image ▸ Mode ▸ Convert
// to Profile… and the three Bits/Channel items, on owned documents through their own controls.
// "float clipping overlay": the marks equal those computed here from the document's own samples,
// on the document and under an Exposure layer's sheet, and a preview without its samples has none.
// "proof setup opening profile" and "proof setup preview": the sheet opens on the working CMYK
// under Color Settings' options, the canvas follows its controls, and everything but Apply puts the
// window's proof back. "convert profile color settings": the sheet opens on Color Settings' options
// and Apply is off wherever the core would change nothing. "color sheet heights": no note moves
// Apply in either sheet, in the app's fonts. "depth item titles": "…" exactly where an item opens a sheet. Private
// members are read by reflection, so the file names no product API made for it.

private let systemSRGB = "sRGB IEC61966-2.1"
/// The synthetic RGB LUT profile `verify.py` writes into the probe's printer folder
/// (`DR_PRINTERS_DIR`): a destination with no matrix/TRC model.
private let probeLUTName = "Synthetic 16-235 LUT"
/// The calibrated Exposure layer's name in "color sheet heights": long, so the core's refusal
/// naming it is the longest note the Convert to Profile sheet shows.
private let calibratedLayerName = "Calibrated Exposure for the Convert to Profile height check"

/// `document` with an Exposure layer evaluated in the document's own space (`document_v2`),
/// named `calibratedLayerName`; closed when either call fails.
private func colorCalibrated(_ document: ImageDocument) throws -> ImageDocument {
    do {
        _ = try agentOK("add_adjustment_layer", document, [
            "op": "exposure", "params": ["exposure": 1, "evaluation": "document_v2"],
        ])
        _ = try agentOK("set_layer_properties", document,
                        ["layer": document.activeLayerIndex, "name": calibratedLayerName])
    } catch {
        document.close()
        throw error
    }
    return document
}

/// `owner`'s stored property `label`, an Optional unwrapped.
private func colorMember<T>(_ owner: Any, _ label: String, as type: T.Type) throws -> T {
    let value = Mirror(reflecting: owner).children.first { $0.label == label }?.value
    let inner = value.map { Mirror(reflecting: $0) }
    let found = inner?.displayStyle == .optional ? inner?.children.first?.value : value
    guard let typed = found as? T else {
        throw ProbeFailure(description: "\(Swift.type(of: owner)) has no \(T.self) \(label)")
    }
    return typed
}

private func colorWait(_ what: String, seconds: Double = 30, _ predicate: () -> Bool) throws {
    do { try pumpUntil(predicate, seconds: seconds) } catch {
        throw ProbeFailure(description: "\(what): \(error)")
    }
}

/// Lets queued main-thread work and renders land.
private func colorSettle(_ seconds: Double = 0.3) {
    RunLoop.main.run(until: Date().addingTimeInterval(seconds))
}

private func colorChoose(_ popup: NSPopUpButton, tag: Int, _ what: String) throws {
    try require(popup.selectItem(withTag: tag), "\(what): no item has the tag \(tag)")
    try uiSend(popup, what)
}

private func colorChoose(_ popup: NSPopUpButton, title: String, _ what: String) throws {
    try require(popup.itemTitles.contains(title), "\(what): no item reads \"\(title)\"")
    popup.selectItem(withTitle: title)
    try uiSend(popup, what)
}

private func colorSet(_ box: NSButton, _ on: Bool, _ what: String) throws {
    box.state = on ? .on : .off
    try uiSend(box, what)
}

/// Runs `body` with Color Settings' intent and compensation at these values in the launcher's
/// private store, then puts both keys back.
private func withColorSettings(_ intent: RenderingIntent, compensation: Bool,
                               _ body: () throws -> Void) throws {
    let before = (ColorSettingsStore.string(forKey: ColorSettings.intentKey),
                  ColorSettingsStore.bool(forKey: ColorSettings.blackPointCompensationKey))
    defer {
        if let intent = before.0 {
            ColorSettingsStore.set(intent, forKey: ColorSettings.intentKey)
        } else {
            ColorSettingsStore.remove(forKey: ColorSettings.intentKey)
        }
        if let compensation = before.1 {
            ColorSettingsStore.set(compensation, forKey: ColorSettings.blackPointCompensationKey)
        } else {
            ColorSettingsStore.remove(forKey: ColorSettings.blackPointCompensationKey)
        }
    }
    ColorSettingsStore.set(intent.rawValue, forKey: ColorSettings.intentKey)
    ColorSettingsStore.set(compensation, forKey: ColorSettings.blackPointCompensationKey)
    try body()
}

// MARK: - Show Clipping at 32 bits

/// Red where a channel is at or above 1.0, blue at or below 0, magenta for both, nothing at alpha
/// 0: the overlay's straight RGBA8, computed here from the samples.
private func colorMarks(_ samples: [Float]) -> [UInt8] {
    stride(from: 0, to: samples.count, by: 4).flatMap { p -> [UInt8] in
        let rgb = samples[p..<(p + 3)]
        guard samples[p + 3] > 0 else { return [0, 0, 0, 0] }
        let low = rgb.contains { $0 <= 0 }, high = rgb.contains { $0 >= 1 }
        return [high ? 255 : 0, 0, low ? 255 : 0, low || high ? 255 : 0]
    }
}

func verifyFloatClippingOverlay() throws {
    let tag = "[float clipping overlay]"
    let findings = DialogFindings(tag)
    let width = 36, height = 28
    // Below 0, at 0, between, at 1.0, above 1.0, low and high in one pixel, alpha 0, part alpha.
    // Nothing doubles to exactly 1.0, so the sheet's row needs no rounding rule.
    let pixels: [[Float]] = [
        [-0.25, 0.4, 0.3, 1], [0.4, 0, 0.3, 1], [0.2, 0.4, 0.3, 1], [0.4, 0.3, 1, 1],
        [4, 0.3, 0.2, 1], [0, 2, 0.3, 1], [2, 2, 2, 0], [-1, 0, 3, 0], [0.7, 0.2, 0.3, 1],
        [0.4, 0.3, 2, 0.5], [0.3, -0.5, 0.4, 0.5], [0.999, 0.001, 0.3, 1], [0.2, 0.3, 0.1, 1],
    ]
    var samples: [Float] = []
    for i in 0..<(width * height) { samples += pixels[(i * 7) % pixels.count] }
    var doubled = samples
    for i in doubled.indices where i % 4 != 3 { doubled[i] *= 2 }
    let marks = colorMarks(samples), doubledMarks = colorMarks(doubled)
    try require(marks != doubledMarks, "\(tag) the doubled samples clip differently")

    let document = try developDocument(RasterDocument.fromRawRGBA32(
        samples, width: width, height: height, profile: RasterProfile.builtin(.sRGB)))
    defer { document.close() }
    let controller = try editor(document)
    let canvas = controller.canvas
    let shown = ToolOptionsStore.shared.view.showClipping
    defer {
        if ToolOptionsStore.shared.view.showClipping != shown { controller.toggleShowClipping(nil) }
    }
    try colorWait("\(tag) the float projection") { document.retainedPrecisionProjection != nil }
    if !shown { controller.toggleShowClipping(nil) }
    func overlay() -> [UInt8]? {
        canvas.clippingOverlay.flatMap {
            Bitmap.straightRGBA(from: $0, fitting: $0.width, height: $0.height,
                                space: ColorProfile.sRGB)
        }
    }
    func check(_ what: String, _ expected: [UInt8]) {
        try? pumpUntil({ overlay() == expected }, seconds: 10)
        let got = overlay()
        let wrong = got.map { got in
            stride(from: 0, to: expected.count, by: 4).filter {
                got[$0..<($0 + 4)] != expected[$0..<($0 + 4)]
            }.count
        }
        findings.check(got == expected, "\(what): "
            + (wrong.map { "\($0) of \(width * height) marks are wrong" } ?? "no overlay"))
    }

    let item = NSMenuItem(title: "Show Clipping",
                          action: #selector(EditorViewController.toggleShowClipping(_:)),
                          keyEquivalent: "")
    findings.check(controller.validateUserInterfaceItem(item), "the menu item is disabled")
    findings.check(item.state == .on, "the menu item is not checked")
    check("the document", marks)

    // Layer ▸ New Adjustment Layer ▸ Exposure… at +1: every value doubles.
    let exposure = NSMenuItem(title: "", action: nil, keyEquivalent: "")
    exposure.tag = AdjustmentMenuOrder.newOps.firstIndex(of: .exposure) ?? -1
    let sheet = try dialogsPresent(controller, ExposureSheet.self, tag) {
        controller.newAdjustmentLayerOp(exposure)
    }
    guard let slider = uiViews(sheet.view, as: NSSlider.self).first else {
        throw ProbeFailure(description: "\(tag) the Exposure sheet has no slider")
    }
    slider.doubleValue = 1
    try uiSend(slider, "\(tag) Exposure +1")
    check("the Exposure sheet at +1", doubledMarks)
    try dialogsDismiss(sheet, tag)
    check("after the sheet's Cancel", marks)

    // A preview that brings no samples is 8-bit display codes: never read.
    canvas.previewImage = canvas.image
    findings.check(canvas.clippingOverlay == nil, "a preview with no samples keeps an overlay")
    colorSettle()
    findings.check(canvas.clippingOverlay == nil, "a preview with no samples gets an overlay")
    canvas.previewImage = nil
    check("after the preview", marks)
    try findings.finish()
    print("PASS: float clipping overlay — View ▸ Show Clipping is enabled and checked on a 32-bit "
        + "document and marks its own samples (at or above 1.0, at or below 0, both, neither, alpha "
        + "0), an Exposure sheet at +1 marks the doubled ones, and a preview without samples clears "
        + "the marks until it ends")
}

// MARK: - Proof Setup

private func colorProofSheet(_ controller: EditorViewController, _ tag: String) throws
    -> ProofSetupSheetController {
    try dialogsPresent(controller, ProofSetupSheetController.self, tag) {
        controller.showProofSetup(nil)
    }
}

func verifyProofSetupOpeningProfile() throws {
    let tag = "[proof setup opening profile]"
    let findings = DialogFindings(tag)
    WorkingCMYK.install()
    guard let working = WorkingCMYK.installedData, let name = WorkingCMYK.installedName else {
        throw ProbeFailure(description: "\(tag) no working CMYK is installed")
    }
    func check(_ sheet: ProofSetupSheetController, _ what: String) {
        findings.check(sheet.chosen?.data == working,
                       "\(what) opens on \"\(sheet.chosen?.name ?? "nothing")\", not \"\(name)\"")
        findings.check(sheet.profilePopup.titleOfSelectedItem == name,
                       "\(what): Simulate reads \"\(sheet.profilePopup.titleOfSelectedItem ?? "")\"")
        findings.check(sheet.intentPopup.titleOfSelectedItem == "Perceptual",
                       "\(what): Intent reads \"\(sheet.intentPopup.titleOfSelectedItem ?? "")\"")
        findings.check(sheet.bpcBox.state == .off, "\(what): compensation is on")
        findings.check(sheet.proofBox.state == .off, "\(what): Proof Colors is on")
        do {
            let setup = try sheet.setup.map { try ProofPreset(name: "Probe", setup: $0) }
            findings.check(setup != nil, "\(what): the sheet holds no setup")
        } catch { findings.check(false, "\(what): Save… would refuse: \(error)") }
    }
    try withColorSettings(.perceptual, compensation: false) {
        let document = try fixture(width: 64, height: 48)
        defer { document.close() }
        let controller = try editor(document)
        let sheet = try colorProofSheet(controller, tag)
        check(sheet, "an RGB window")
        try dialogsDismiss(sheet, tag)
        findings.check(controller.proofDisplay.setup == nil, "Cancel left a setup on the window")

        guard let row = colourModeRows().first(where: { $0.name == "CMYK 8" }) else {
            throw ProbeFailure(description: "\(tag) no CMYK 8 row")
        }
        let cmyk = try openColourModeRow(row, tag: tag)
        defer { cmyk.document.close() }
        let cmykSheet = try colorProofSheet(cmyk.controller, tag)
        check(cmykSheet, "a CMYK window")
        findings.check(cmykSheet.preserveBox.state == .on,
                       "a CMYK window: Preserve CMYK numbers is off")
        try dialogsDismiss(cmykSheet, tag)
    }
    try findings.finish()
    print("PASS: proof setup opening profile — with no setup on the window the sheet opens on the "
        + "working CMYK at Color Settings' intent and compensation, Proof Colors off, on a setup a "
        + "preset can save; on a CMYK document Preserve CMYK numbers is on")
}

private func colorProofBytes(_ controller: EditorViewController) -> Data? {
    controller.canvas.proofImage?.dataProvider?.data as Data?
}

func verifyProofSetupPreview() throws {
    let tag = "[proof setup preview]"
    let findings = DialogFindings(tag)
    WorkingCMYK.install()
    guard let setup = ProofSetup.workingCMYK(plate: nil) else {
        throw ProbeFailure(description: "\(tag) no working CMYK is installed")
    }
    var absolute = setup
    absolute.intent = .absolute
    let absoluteTag = Int(RenderingIntent.absolute.code)

    /// One window: its document, and what must be unchanged when the sheet is gone.
    func window(_ what: String, _ body: (ImageDocument, EditorViewController) throws -> Void) throws {
        let document = try fixture(width: 160, height: 120)
        defer { document.close() }
        let controller = try editor(document)
        let source = document.doc
        do { try body(document, controller) } catch { findings.check(false, "\(what): \(error)") }
        findings.check(document.doc === source && document.undoManager?.canUndo != true
                       && !document.isDocumentEdited, "\(what): an undo step or a dirty document")
    }
    func state(_ controller: EditorViewController) -> NSDictionary {
        NSDictionary(dictionary: controller.proofDisplay.json)
    }
    /// The canvas proof of `setup` applied without the sheet.
    func applied(_ setup: ProofSetup) throws -> Data {
        var bytes: Data?
        try window("the reference") { _, controller in
            controller.applyProofSetup(setup, proofColors: true, gamutWarning: false)
            try colorWait("\(tag) the applied proof") { controller.canvas.proofImage != nil }
            bytes = colorProofBytes(controller)
        }
        guard let bytes else { throw ProbeFailure(description: "\(tag) no reference proof") }
        return bytes
    }
    let first = try applied(setup), second = try applied(absolute)
    try require(first != second, "\(tag) the two intents proof differently")

    /// Waits up to 10 s for the canvas proof to be `bytes`.
    func shows(_ controller: EditorViewController, _ bytes: Data?, _ what: String) {
        try? pumpUntil({ colorProofBytes(controller) == bytes }, seconds: 10)
        findings.check(colorProofBytes(controller) == bytes, "\(what)")
    }
    func restored(_ controller: EditorViewController, _ before: NSDictionary, _ bytes: Data?,
                  _ what: String) {
        shows(controller, bytes, "\(what) does not put the window's proof image back")
        colorSettle()
        findings.check(state(controller).isEqual(before), "\(what) leaves \(state(controller))")
        shows(controller, bytes, "\(what): a late render replaced the window's proof image")
    }

    // A window already proofing: Cancel, then a plain dismiss, then Apply.
    try window("a proofing window") { _, controller in
        controller.applyProofSetup(setup, proofColors: true, gamutWarning: false)
        shows(controller, first, "the window's own proof is not drawn")
        let before = state(controller)
        for closing in ["Cancel", "a plain dismiss"] {
            let sheet = try colorProofSheet(controller, tag)
            findings.check(state(controller).isEqual(before), "opening the sheet changes the window")
            try colorChoose(sheet.intentPopup, tag: absoluteTag, "\(tag) Absolute")
            shows(controller, second, "before \(closing) an intent change is not drawn")
            findings.check(controller.proofDisplay.setup?.intent == .absolute,
                           "before \(closing) the window proofs at another intent")
            if closing == "Cancel" {
                try dialogsDismiss(sheet, tag)
            } else {
                sheet.dismiss(nil)
                try colorWait("\(tag) the dismiss") { sheet.view.window?.isVisible != true }
            }
            restored(controller, before, first, closing)
            // The colour panel can send its colour after the sheet has gone.
            sheet.gamutWell.color = .red
            if let action = sheet.gamutWell.action {
                _ = NSApp.sendAction(action, to: sheet.gamutWell.target, from: sheet.gamutWell)
            }
            restored(controller, before, first, "the colour well after \(closing)")
            findings.check(!sheet.gamutWell.isActive, "the colour well is active after \(closing)")
        }
        let sheet = try colorProofSheet(controller, tag)
        try colorChoose(sheet.intentPopup, tag: absoluteTag, "\(tag) Absolute")
        let apply = try colorMember(sheet, "applyButton", as: NSButton.self)
        try uiSend(apply, "\(tag) Apply")
        try colorWait("\(tag) Apply") { sheet.view.window?.isVisible != true }
        shows(controller, second, "Apply does not draw the chosen setup")
        colorSettle()
        findings.check(controller.proofDisplay.setup == absolute && controller.proofDisplay.proofColors,
                       "Apply leaves \(state(controller))")
    }

    // A proof that cannot be drawn: the box and Apply stay, the note says why, Cancel restores.
    try window("a failing preview") { _, controller in
        controller.applyProofSetup(setup, proofColors: true, gamutWarning: false)
        shows(controller, first, "the window's own proof is not drawn")
        let before = state(controller)
        let sheet = try colorProofSheet(controller, tag)
        let note = try colorMember(sheet, "note", as: NSTextField.self)
        let apply = try colorMember(sheet, "applyButton", as: NSButton.self)
        sheet.chosen = (RasterProfile.builtin(.sRGB), "sRGB", nil)
        try colorChoose(sheet.intentPopup, tag: absoluteTag, "\(tag) Absolute through sRGB")
        let lead = "The proof could not be drawn: "
        try? pumpUntil({ note.stringValue.hasPrefix(lead) }, seconds: 10)
        findings.check(note.stringValue.hasPrefix(lead) && note.stringValue.count > lead.count + 10,
                       "a failing preview's note reads \"\(note.stringValue)\"")
        findings.check(sheet.proofBox.state == .on, "a failing preview unchecks Proof Colors")
        findings.check(apply.isEnabled, "a failing preview disables Apply")
        // A profile that proofs again clears the sentence.
        sheet.chosen = (setup.profile, setup.profileName, setup.path)
        try colorChoose(sheet.intentPopup, tag: absoluteTag, "\(tag) Absolute again")
        shows(controller, second, "the preview does not come back after a failure")
        findings.check(!note.stringValue.contains(lead), "the failure's note stays: \(note.stringValue)")
        sheet.chosen = (RasterProfile.builtin(.sRGB), "sRGB", nil)
        try colorChoose(sheet.intentPopup, tag: absoluteTag, "\(tag) Absolute through sRGB again")
        try? pumpUntil({ note.stringValue.hasPrefix(lead) }, seconds: 10)
        try dialogsDismiss(sheet, tag)
        restored(controller, before, first, "Cancel after a failing preview")
    }

    // A window with no proof, one that failed earlier: Proof Colors draws, Cancel leaves nothing.
    try window("a window with no proof") { _, controller in
        controller.proofDisplay.failure = "an earlier reason"
        let before = state(controller)
        let sheet = try colorProofSheet(controller, tag)
        findings.check(state(controller).isEqual(before) && controller.canvas.proofImage == nil,
                       "opening the sheet on a window with no proof changes the window")
        try colorSet(sheet.proofBox, true, "\(tag) Proof Colors")
        shows(controller, first, "Proof Colors is not drawn on a window with no proof")
        try dialogsDismiss(sheet, tag)
        restored(controller, before, nil, "Cancel on a window with no proof")
        findings.check(controller.proofDisplay.setup == nil, "Cancel leaves a setup on the window")
    }

    // A default preset is preloaded with Proof Colors on, so the sheet opens drawing it.
    let preset = "Probe proof preview \(getpid())"
    absolute.setProfile(setup.profile, name: setup.profileName,
                        path: WorkingCMYK.install()?.path)
    _ = try ProofPresetLibrary.save(ProofPreset(name: preset, setup: absolute))
    defer { try? ProofPresetLibrary.delete(name: preset) }
    try ProofPresetLibrary.setDefault(name: preset)
    defer { try? ProofPresetLibrary.setDefault(name: nil) }
    try window("a default preset") { _, controller in
        let before = state(controller)
        let sheet = try colorProofSheet(controller, tag)
        findings.check(sheet.proofBox.state == .on, "the default preset opens with Proof Colors off")
        shows(controller, second, "the sheet opens on the default preset without drawing it")
        try dialogsDismiss(sheet, tag)
        restored(controller, before, nil, "Cancel on a preloaded preset")
    }
    try findings.finish()
    print("PASS: proof setup preview — an intent, Proof Colors and a preloaded default preset draw "
        + "what Apply draws; Cancel and a plain dismiss put the window's fields and image back; a "
        + "proof that fails keeps the box and Apply and names its reason; the colour well sends "
        + "nothing after a close; no undo step and no dirty flag")
}

// MARK: - Convert to Profile

/// The Convert to Profile sheet and its private controls.
private struct ConvertSheet {
    let sheet: ConvertProfileSheetController
    let profile, intent, adjustments: NSPopUpButton
    let compensation, rasterize, apply: NSButton
    let note: NSTextField
    let tag: String

    init(_ controller: EditorViewController, _ tag: String) throws {
        let sheet = try dialogsPresent(controller, ConvertProfileSheetController.self, tag) {
            controller.convertToProfile(nil)
        }
        self.sheet = sheet
        self.tag = tag
        profile = try colorMember(sheet, "profilePopup", as: NSPopUpButton.self)
        intent = try colorMember(sheet, "intentPopup", as: NSPopUpButton.self)
        adjustments = try colorMember(sheet, "adjustmentsPopup", as: NSPopUpButton.self)
        compensation = try colorMember(sheet, "bpcBox", as: NSButton.self)
        rasterize = try colorMember(sheet, "rasterizeBox", as: NSButton.self)
        apply = try colorMember(sheet, "applyButton", as: NSButton.self)
        note = try colorMember(sheet, "note", as: NSTextField.self)
    }

    func choose(_ destination: String) throws {
        try colorChoose(profile, title: destination, "\(tag) \(destination)")
        try idle()
    }

    func set(_ chosen: RenderingIntent) throws {
        try colorChoose(intent, tag: Int(chosen.code), "\(tag) \(chosen.displayName)")
        try idle()
    }

    func set(compensation on: Bool) throws {
        try colorSet(compensation, on, "\(tag) compensation \(on)")
        try idle()
    }

    func set(_ policy: AdjustmentPolicy) throws {
        try colorChoose(adjustments, tag: AdjustmentPolicy.allCases.firstIndex(of: policy) ?? 0,
                        "\(tag) \(policy.displayName)")
        try idle()
    }

    /// The preflight of a change has ended.
    func idle() throws {
        try colorWait("\(tag) the preflight") { !BackgroundWork.isWaiting && !BackgroundWork.occupied }
    }

    func cancel() throws { try dialogsDismiss(sheet, tag) }

    /// The sheet opened on `intent` and `compensation`.
    func opens(_ intent: RenderingIntent, _ on: Bool, _ what: String, _ findings: DialogFindings) {
        findings.check(self.intent.selectedTag() == Int(intent.code) && (compensation.state == .on) == on,
                       "\(what) opens at \(self.intent.titleOfSelectedItem ?? ""), compensation "
                       + (compensation.state == .on ? "on" : "off"))
        findings.check(!apply.isEnabled, "\(what) opens with Apply on")
    }

    /// Apply is off and the note reads `words`.
    func refuses(_ words: String, _ what: String, _ findings: DialogFindings) {
        findings.check(!apply.isEnabled, "\(what): Apply is on")
        findings.check(note.stringValue.contains(words), "\(what): the note reads \"\(note.stringValue)\"")
    }

    /// Presses Apply: one undo step, the document in `profile`. Answers what it recorded.
    func applies(_ document: ImageDocument, _ profile: Data, _ what: String,
                 _ findings: DialogFindings) throws -> [ActionStep] {
        try require(apply.isEnabled, "\(what): Apply is off: \(note.stringValue)")
        let before = document.doc
        let entries = document.history.entries.count
        let steps = try uiRecorded {
            try uiSend(apply, "\(tag) Apply")
            try colorWait("\(what): Apply") {
                sheet.view.window?.isVisible != true && !BackgroundWork.occupied
                    && !BackgroundWork.isWaiting
            }
        }
        findings.check(document.doc !== before && document.history.entries.count == entries + 1,
                       "\(what): Apply made \(document.history.entries.count - entries) steps")
        findings.check(document.doc?.iccProfile == profile, "\(what): the document's profile is "
                       + "\(document.doc?.profileName ?? "none")")
        return steps
    }
}

func verifyConvertProfileColorSettings() throws {
    let tag = "[convert profile color settings]"
    let findings = DialogFindings(tag)
    let already = "already in", same = "already describe the same colour space"
    guard let installed = InstalledProfiles.named(systemSRGB) else {
        throw ProbeFailure(description: "\(tag) no installed \(systemSRGB)")
    }
    let systemBytes = try Data(contentsOf: installed.url)
    let sRGB = RasterProfile.builtin(.sRGB), p3 = RasterProfile.builtin(.displayP3)
    try require(systemBytes != sRGB && RasterProfile.describesSameSpace(systemBytes, sRGB),
                "\(tag) the installed sRGB is the built-in's space in other bytes")
    func row(_ what: String, _ body: (String) throws -> Void) {
        do { try body(what) } catch { findings.check(false, "\(what): \(error)") }
    }

    // 8 bits: the opening values, and no Apply where the core would change nothing.
    try withColorSettings(.relative, compensation: true) {
        row("8 bits at Relative, compensation on") { what in
            let document = try fixture(width: 64, height: 48)
            defer { document.close() }
            let sheet = try ConvertSheet(try editor(document), tag)
            sheet.opens(.relative, true, what, findings)
            sheet.refuses(already, what, findings)
            for intent in RenderingIntent.allCases {
                for on in [false, true] {
                    try sheet.set(intent)
                    try sheet.set(compensation: on)
                    sheet.refuses(already, "\(what), its own profile at \(intent.displayName), "
                                  + "compensation \(on)", findings)
                }
            }
            try sheet.set(.relative)
            try sheet.choose(systemSRGB)
            sheet.refuses(same, "\(what), the installed sRGB", findings)
            try sheet.set(compensation: false)
            sheet.refuses(same, "\(what), the installed sRGB, compensation off", findings)
            try sheet.set(.preserveAppearance)
            sheet.refuses(same, "\(what), the installed sRGB, Preserve appearance", findings)
            try sheet.set(.keep)
            try sheet.set(compensation: true)
            try sheet.choose("Display P3")
            let steps = try sheet.applies(document, p3, "\(what), Display P3", findings)
            findings.check(steps.count == 1 && steps.first?.tool == "convert_profile"
                           && steps.first?.arguments["profile"] as? String == "display_p3"
                           && steps.first?.arguments["black_point_compensation"] as? Bool == true
                           && steps.first?.arguments["intent"] == nil,
                           "\(what) recorded \(steps.map { "\($0.tool) \($0.arguments)" })")
        }
        row("a 16-bit Generative Layer") { what in
            let generated = #"{"type":"generated","version":1,"feature":"generative_fill","#
                + #""provider":"openai","model":"gpt-image-2.5-sunburst","prompt":"a red boat"}"#
            let document = try precisionFixture(width: 64, height: 48) { source in
                guard let tagged = source.withLayerMeta(0, generated) else {
                    throw ProbeFailure(description: "\(what): the tag was not set")
                }
                return tagged
            }
            defer { document.close() }
            try require(document.doc?.isGeneratedLayer(0) == true, "\(what): the fixture's layer")
            let sheet = try ConvertSheet(try editor(document), tag)
            sheet.opens(.relative, true, what, findings)
            try sheet.choose("Display P3")
            let steps = try sheet.applies(document, p3, what, findings)
            findings.check(steps.first?.arguments["black_point_compensation"] as? Bool == true,
                           "\(what) recorded \(steps.map { "\($0.tool) \($0.arguments)" })")
            findings.check(document.doc?.isGeneratedLayer(0) == true,
                           "\(what) is an ordinary layer after Convert")
            findings.check(document.doc?.layerMeta(0) == generated, "\(what) lost its description")
        }
        // Compensation refuses every destination at 32 bits and rasterizes RAW layers, so neither
        // opens on it.
        row("32 bits") { what in
            let document = try floatFixture()
            defer { document.close() }
            let sheet = try ConvertSheet(try editor(document), tag)
            sheet.opens(.relative, false, what, findings)
            findings.check(!(sheet.compensation.toolTip ?? "").isEmpty,
                           "\(what): the compensation box does not say why it is off")
            let own = document.doc?.iccProfile
            let other = own == p3 ? "sRGB" : "Display P3"
            try sheet.choose(other)
            findings.check(sheet.apply.isEnabled, "\(what), \(other): Apply is off: \(sheet.note.stringValue)")
            try sheet.cancel()
        }
        row("a RAW document") { what in
            let document = try developDocument(developOpen(developFixture("develop.dng")))
            defer { document.close() }
            try require(document.doc?.retainedSourceIndices.isEmpty == false, "\(what): a RAW layer")
            let sheet = try ConvertSheet(try editor(document), tag)
            sheet.opens(.relative, false, what, findings)
            findings.check(!(sheet.compensation.toolTip ?? "").isEmpty,
                           "\(what): the compensation box does not say why it is off")
            colorSettle()
            findings.check(sheet.rasterize.isHidden, "\(what): Rasterize shows as the sheet opens")
            try sheet.choose(document.doc?.iccProfile == p3 ? "sRGB" : "Display P3")
            colorSettle()
            findings.check(sheet.apply.isEnabled, "\(what): Apply is off: \(sheet.note.stringValue)")
            findings.check(sheet.rasterize.isHidden, "\(what): Rasterize is offered at the opening values")
            try sheet.set(compensation: true)
            findings.check(!sheet.rasterize.isHidden && !sheet.apply.isEnabled,
                           "\(what): compensation does not offer Rasterize")
            try sheet.cancel()
        }
    }

    // Another profile of the document's own space, 16 bits and Indexed: a retag at exactly the
    // core's defaults, nothing at another intent with compensation off.
    try withColorSettings(.perceptual, compensation: false) {
        let indexed = colourModeRows().first { $0.name == "Indexed" }
        let kinds: [(String, () throws -> ImageDocument)] = [
            ("16 bits", { try precisionFixture(width: 64, height: 48) }),
            ("Indexed", {
                guard let indexed else { throw ProbeFailure(description: "\(tag) no Indexed row") }
                return try openColourModeRow(indexed, tag: tag).document
            }),
        ]
        for (what, open) in kinds {
            row(what) { what in
                let document = try open()
                defer { document.close() }
                try require(document.doc?.iccProfile == sRGB, "\(what): the fixture is in sRGB")
                let sheet = try ConvertSheet(try editor(document), tag)
                sheet.opens(.perceptual, false, what, findings)
                sheet.refuses(already, what, findings)
                try sheet.choose(systemSRGB)
                sheet.refuses(same, "\(what), the installed sRGB at Perceptual", findings)
                try sheet.set(.relative)
                try sheet.set(.preserveAppearance)
                sheet.refuses(same, "\(what), the installed sRGB, Preserve appearance", findings)
                try sheet.set(.keep)
                _ = try sheet.applies(document, systemBytes, "\(what), the installed sRGB at Relative",
                                      findings)
            }
        }
    }
    try findings.finish()
    print("PASS: convert profile color settings — the sheet opens on Color Settings' intent and "
        + "compensation (Relative with none at 32 bits and with RAW layers, saying why); Apply is off "
        + "for the document's own profile at any option and for another profile of its space where the "
        + "core changes nothing, at 8 and 16 bits and Indexed; Display P3 is one step recorded with the "
        + "values and keeps a Generative Layer's tag; a 16-bit and an Indexed retag at Relative land")
}

// MARK: - Both sheets' heights

func verifyColorSheetHeights() throws {
    let tag = "[color sheet heights]"
    let findings = DialogFindings(tag)
    WorkingCMYK.install()

    /// One sheet's heights over a walk: `record` after each change, `finish` once.
    final class Walk {
        let what: String, view: NSView, apply: NSButton
        private var heights: [CGFloat: String] = [:]
        private var frames: [String: String] = [:]
        private var steps = 0

        init(_ what: String, _ view: NSView, _ apply: NSButton) {
            self.what = what
            self.view = view
            self.apply = apply
        }

        func record(_ step: String) {
            RunLoop.main.run(until: Date().addingTimeInterval(0.005))
            view.window?.layoutIfNeeded()
            view.layoutSubtreeIfNeeded()
            steps += 1
            let height = view.window?.frame.height ?? 0
            let frame = NSStringFromRect(apply.convert(apply.bounds, to: nil))
            if heights[height] == nil { heights[height] = step }
            if frames[frame] == nil { frames[frame] = step }
        }

        func finish(_ findings: DialogFindings) {
            let seen = heights.sorted { $0.key < $1.key }
            print("INFO: [color sheet heights] \(what): \(steps) states, heights "
                + seen.map { "\($0.key)" }.joined(separator: ", "))
            findings.check(heights.count == 1, "\(what) is " + seen.map { "\($0.key) pt at \($0.value)" }
                .joined(separator: ", "))
            findings.check(frames.count == 1, "\(what): Apply stands in \(frames.count) places")
            findings.check((seen.last?.key ?? 0) <= 720, "\(what) is \(seen.last?.key ?? 0) pt tall")
        }
    }
    /// The shortest and the longest of `names`, and `more`, each once.
    func several(_ names: [String], _ more: [String]) -> [String] {
        let sorted = names.sorted { $0.count < $1.count }
        var out: [String] = []
        for name in more + [sorted.first, sorted.last].compactMap({ $0 })
        where names.contains(name) && !out.contains(name) { out.append(name) }
        return out
    }

    func proof(_ font: String) throws {
        let document = try fixture(width: 64, height: 48)
        defer { document.close() }
        let sheet = try colorProofSheet(try editor(document), tag)
        let walk = Walk("Proof Setup (\(font))", sheet.view,
                        try colorMember(sheet, "applyButton", as: NSButton.self))
        let warning = try colorMember(sheet, "warningBox", as: NSButton.self)
        walk.record("open")
        let names = several(sheet.available.map(\.name), [WorkingCMYK.installedName ?? ""])
        for name in names {
            try colorChoose(sheet.profilePopup, title: name, "\(tag) \(name)")
            walk.record(name)
            for intent in RenderingIntent.allCases {
                try colorChoose(sheet.intentPopup, tag: Int(intent.code), "\(tag) \(intent.displayName)")
                walk.record("\(name), \(intent.displayName)")
                for on in [true, false] {
                    for box in [sheet.paperBox, sheet.inkBox, warning, sheet.bpcBox, sheet.proofBox] {
                        try colorSet(box, on, "\(tag) \(box.title) \(on)")
                        walk.record("\(name), \(intent.displayName), \(box.title) \(on)")
                    }
                }
            }
        }
        try dialogsDismiss(sheet, tag)
        walk.finish(findings)
    }

    /// `calibrated`, when set, names the document's calibrated Exposure layer: the walk then takes
    /// `probeLUTName` too and must meet the core's refusal naming that layer.
    func convert(_ what: String, _ font: String, _ calibrated: String?,
                 _ open: () throws -> ImageDocument) throws {
        let document = try open()
        defer { document.close() }
        let sheet = try ConvertSheet(try editor(document), tag)
        let walk = Walk("Convert to Profile, \(what) (\(font))", sheet.sheet.view, sheet.apply)
        walk.record("open")
        let listed = sheet.profile.itemArray
            .filter { !$0.isSeparatorItem && $0.isEnabled && $0.title != "Load from file…" }
            .map(\.title)
        var more = ["sRGB", "Display P3", systemSRGB]
        let refusal = calibrated.map {
            ConvertProfileSheetController.calibratedNote(layer: $0, profile: probeLUTName,
                                                         offerBake: true)
        }
        var refused = false
        if calibrated != nil {
            findings.check(listed.contains(probeLUTName),
                           "Convert to Profile, \(what): no destination reads \(probeLUTName)")
            more.append(probeLUTName)
        }
        func record(_ step: String) {
            walk.record(step)
            if let refusal, sheet.note.stringValue == refusal { refused = true }
        }
        for name in several(listed, more) {
            try sheet.choose(name)
            record(name)
            for intent in RenderingIntent.allCases {
                try sheet.set(intent)
                for on in [true, false] {
                    try sheet.set(compensation: on)
                    for policy in [AdjustmentPolicy.preserveAppearance, .keep] {
                        try sheet.set(policy)
                        let step = "\(name), \(intent.displayName), compensation \(on), \(policy.displayName)"
                        record(step)
                        guard !sheet.rasterize.isHidden else { continue }
                        for consent in [true, false] {
                            try colorSet(sheet.rasterize, consent, "\(tag) Rasterize \(consent)")
                            try sheet.idle()
                            record("\(step), Rasterize \(consent)")
                        }
                    }
                }
            }
        }
        try sheet.cancel()
        walk.finish(findings)
        if let refusal {
            findings.check(refused, "Convert to Profile, \(what): no step's note reads \"\(refusal)\"")
        }
    }

    func everySheet(_ font: String) {
        do { try proof(font) } catch { findings.check(false, "Proof Setup (\(font)): \(error)") }
        let kinds: [(String, String?, () throws -> ImageDocument)] = [
            ("8 bits", nil, { try fixture(width: 64, height: 48) }),
            ("8 bits with a Curves layer", nil, {
                let document = try fixture(width: 64, height: 48)
                _ = try agentOK("add_adjustment_layer", document, [
                    "op": "curves", "params": ["rgb": [[0, 0], [128, 160], [255, 255]]],
                ])
                return document
            }),
            ("8 bits with a calibrated Exposure layer", calibratedLayerName, {
                try colorCalibrated(try fixture(width: 64, height: 48))
            }),
            ("16 bits", nil, { try precisionFixture(width: 64, height: 48) }),
            ("16 bits with a calibrated Exposure layer", calibratedLayerName, {
                try colorCalibrated(try precisionFixture(width: 64, height: 48))
            }),
            ("32 bits", nil, { try floatFixture() }),
            ("RAW", nil, { try developDocument(developOpen(developFixture("develop.dng"))) }),
        ]
        for (what, calibrated, open) in kinds {
            do { try convert(what, font, calibrated, open) } catch {
                findings.check(false, "Convert to Profile, \(what) (\(font)): \(error)")
            }
        }
    }
    everySheet("Source Sans 3")
    try findings.finish()
    print("PASS: color sheet heights — Proof Setup and Convert to Profile (8 bits, with an adjustment "
        + "layer, with a calibrated Exposure layer at 8 and 16 bits, 16 bits, 32 bits, RAW) keep one "
        + "height of at most 720 pt and Apply in one place through every intent, box, policy and "
        + "several profiles, \(probeLUTName) and the core's refusal naming the calibrated layer "
        + "among them, in the app's fonts")
}

// MARK: - The Bits/Channel items

func verifyDepthItemTitles() throws {
    let tag = "[depth item titles]"
    let findings = DialogFindings(tag)
    // "…" where the item opens a sheet, or would on the modes that disable it.
    let expected: [String: [Int: Bool]] = [
        "RGB 8": [8: true, 16: true, 32: true],
        "RGB 16": [8: true, 16: true, 32: true],
        "RGB 32": [8: true, 16: true, 32: true],
        "Grayscale 8": [8: false, 16: false, 32: false],
        "Grayscale 16": [8: false, 16: false, 32: false],
        "Grayscale 32": [8: true, 16: true, 32: false],
        "Duotone 8": [8: false, 16: false, 32: false],
        "Duotone 16": [8: false, 16: false, 32: false],
        "Lab 8": [8: false, 16: false, 32: true],
        "Lab 16": [8: false, 16: false, 32: true],
        "CMYK 8": [8: false, 16: false, 32: true],
        "CMYK 16": [8: false, 16: false, 32: true],
        "Indexed": [8: true, 16: true, 32: true],
        "Bitmap": [8: true, 16: true, 32: true],
    ]
    let selectors = [8: "convertToEightBits:", 16: "convertToSixteenBits:", 32: "convertToFloatPrecision:"]
    let depths = [8, 16, 32]
    let rows = colourModeRows()
    try require(Set(rows.map(\.name)) == Set(expected.keys), "\(tag) the table names every row")
    let mode = AppDelegate().imageMenu().items.compactMap(\.submenu).first { $0.title == "Mode" }
    for bits in depths {
        let title = "\(bits) Bits/Channel"
        findings.check(CommandPalette.normalize(title) == CommandPalette.normalize(title + "…"),
                       "the palette reads \(title) and \(title)… as two commands")
        let launch = mode?.items.first { $0.action == NSSelectorFromString(selectors[bits] ?? "") }
        findings.check(launch?.title == title + "…",
                       "at launch the item reads \"\(launch?.title ?? "nothing")\"")
    }
    var ran = 0
    for row in rows {
        guard let want = expected[row.name] else { continue }
        var enabled: [(bits: Int, title: String)] = []
        do {
            let (document, controller, _) = try openColourModeRow(row, tag: tag)
            defer { document.close() }
            for bits in depths {
                let title = "\(bits) Bits/Channel" + (want[bits] == true ? "…" : "")
                // Validation sets the title whatever the last document left there.
                let item = NSMenuItem(title: "\(bits) Bits/Channel" + (want[bits] == true ? "" : "…"),
                                      action: NSSelectorFromString(selectors[bits] ?? ""),
                                      keyEquivalent: "")
                if controller.validateUserInterfaceItem(item) { enabled.append((bits, item.title)) }
                findings.check(item.title == title, "\(row.name) reads \"\(item.title)\", not \"\(title)\"")
            }
        }
        print("INFO: \(tag) \(row.name): enabled \(enabled.map(\.title))")
        // Each enabled item, run on a document of its own: a sheet exactly when the title says so.
        for (bits, title) in enabled {
            let (document, controller, _) = try openColourModeRow(row, tag: tag)
            defer { document.close() }
            let before = document.doc
            let alerts = AutomationAlerts.recorded.count
            let sheets = { (controller.presentedViewControllers ?? []).filter { $0.view.window?.isVisible == true } }
            _ = controller.perform(NSSelectorFromString(selectors[bits] ?? ""), with: nil)
            try? pumpUntil({
                !sheets().isEmpty || document.doc !== before || AutomationAlerts.recorded.count > alerts
            }, seconds: 20)
            try colorWait("\(tag) \(row.name) \(title)") {
                !BackgroundWork.occupied && !BackgroundWork.isWaiting
            }
            let opened = sheets().first
            findings.check((opened != nil) == title.hasSuffix("…"), "\(row.name) \"\(title)\" "
                           + (opened.map { "opens \(Swift.type(of: $0))" } ?? "opens no sheet")
                           + (AutomationAlerts.recorded.count > alerts ? ", alert \(uiAlerts(1))" : ""))
            ran += 1
            if let opened { try dialogsDismiss(opened, tag) }
        }
    }
    try findings.finish()
    print("PASS: depth item titles — 8, 16 and 32 Bits/Channel carry \"…\" exactly where they open a "
        + "sheet, for every colour mode and depth, at launch and from a wrong title; \(ran) enabled "
        + "items run, each presenting a sheet exactly when its title says so; the command palette "
        + "reads both spellings as one command")
}
