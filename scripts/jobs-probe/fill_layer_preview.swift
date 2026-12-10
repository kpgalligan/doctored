import AppKit

// The fill-layer dialog's canvas preview (FillLayerPreview.swift, FillLayerSheetController.swift),
// run off screen; every row collects its failures:
//
// "fill layer preview": at 8 and 16 bits, at 32-bit float and in CMYK 8, Layer ▸ New Fill Layer ▸
//   Gradient… lands a picture unlike the document's own while the document and its History are
//   untouched, Style → Radial lands a different one, and Apply leaves one "New Gradient Fill Layer"
//   step whose composite is the last picture. The new layer reopened shows no picture while
//   unchanged, Reverse lands one and Cancel clears it, leaving the document and History as they
//   were; reopened again, Scale 50 → Apply leaves one "Edit Fill Layer" step equal to the last
//   picture. At 8 bits, as the new dialog opens and before its first picture, the Gradient Fill
//   hint is one to three lines and a half, Align with Layer's tooltip states the re-render rule and
//   the dialog's fitting height (printed) is at most 668 pt.
// "fill layer preview masks": at 8 and 16 bits with a rectangle selected, a new Gradient with Align
//   with Layer on, a new Solid Color and (8) a new Pattern each land a picture equal to Apply's
//   composite, in one step, the new layer masked.

private let flpGenericCMYK = "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc"

/// `image`'s pixels drawn into one RGBA8 sRGB context of its own size (the shape case's method).
private func flpPixels(_ image: CGImage?) -> [UInt8]? {
    guard let image, let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
    let (width, height) = (image.width, image.height)
    var bytes = [UInt8](repeating: 0, count: width * height * 4)
    let drawn = bytes.withUnsafeMutableBytes { raw -> Bool in
        guard let context = CGContext(
            data: raw.baseAddress, width: width, height: height, bitsPerComponent: 8,
            bytesPerRow: width * 4, space: space,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        return true
    }
    return drawn ? bytes : nil
}

/// Whether two pictures are the same size and the same pixels.
func flpSamePicture(_ a: CGImage?, _ b: CGImage?) -> Bool {
    guard let a, let b, a.width == b.width, a.height == b.height, let left = flpPixels(a) else {
        return false
    }
    return left == flpPixels(b)
}

/// A fresh 160 × 100 fixture converted to CMYK through Image ▸ Mode's commit.
func flpCmykDocument(_ tag: String) throws -> ImageDocument {
    let document = try fixture(width: 160, height: 100)
    let controller = try editor(document)
    let profile = try Data(contentsOf: URL(fileURLWithPath: flpGenericCMYK))
    controller.commitColorMode(.cmyk, profile: profile, destination: [:],
                               options: CmykConversionOptions(), document: document)
    guard document.doc?.isCmyk == true else {
        document.close()
        throw ProbeFailure(description: "\(tag) not CMYK")
    }
    try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil }, seconds: 30)
    return document
}

/// The canvas's picture once one lands that is not `other`; throws naming `what` when none does.
func flpLanded(_ canvas: ImageCanvasView, other: CGImage?, _ tag: String,
               _ what: String) throws -> CGImage {
    do {
        try pumpUntil({ canvas.previewImage != nil && canvas.previewImage !== other }, seconds: 20)
    } catch {
        throw ProbeFailure(description: "\(tag) \(what): no picture landed")
    }
    guard let image = canvas.previewImage else {
        throw ProbeFailure(description: "\(tag) \(what): the picture went away")
    }
    return image
}

/// Sends the sheet's Apply (the button `id`) and waits for the sheet to close and its publication
/// to settle.
func flpApply(_ sheet: NSViewController, _ document: ImageDocument, _ id: String,
              _ tag: String) throws {
    let apply = try uiControl(sheet.view, id: id, as: NSButton.self)
    try uiSend(apply, "\(tag) Apply")
    try pumpUntil({
        sheet.view.window?.isVisible != true && !BackgroundWork.occupied && DocumentJobs.active == nil
            && document.precisionProjectionTimer == nil
    }, seconds: 60)
}

/// Dismisses every sheet the editor still shows (a failed step's) and clears the canvas's picture.
func flpDismissAll(_ controller: EditorViewController) {
    for presented in controller.presentedViewControllers ?? [] where presented.view.window != nil {
        controller.dismiss(presented)
    }
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    controller.canvas.previewImage = nil
}

/// Dismisses whatever the editor still presents, then closes the document.
func flpClose(_ controller: EditorViewController, _ document: ImageDocument) {
    flpDismissAll(controller)
    document.close()
}

// MARK: - "fill layer preview"

func verifyFillLayerPreview() throws {
    var failures: [String] = []
    for name in ["8", "16", "32", "cmyk 8"] {
        do { try verifyFillLayerPreviewRow(name) } catch { failures.append(String(describing: error)) }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: the Gradient Fill dialog, new and reopened, previews the would-be composite on the "
          + "canvas at 8, 16 and 32 bits and in CMYK 8, writes nothing until Apply, clears on Cancel, "
          + "and Apply's one step is the last picture; its hint fits three lines and the dialog 668 pt")
}

/// The new Gradient Fill dialog as it opens, before any picture: its hint (laid out) is one to three
/// and a half lines, Align with Layer's tooltip states the re-render rule, and its fitting height
/// (printed) is at most 668 pt. Every failure is collected, so a base run names each.
private func flpCheckGradientSheet(_ sheet: NSViewController, _ tag: String) throws {
    var failures: [String] = []
    sheet.view.layoutSubtreeIfNeeded()
    let rule = "a Radial reaches the edge along Angle"
    if let hint = uiViews(sheet.view, as: NSTextField.self).first(where: {
        $0.stringValue.contains(rule)
    }), let font = hint.font {
        let line = NSLayoutManager().defaultLineHeight(for: font)
        let height = hint.frame.height
        print("\(tag) the Gradient Fill hint: \(height) pt, lines of \(line) pt")
        if height < line || height > 3.5 * line {
            failures.append(
                "the hint is \(height) pt, not one to three and a half lines of \(line) pt")
        }
    } else {
        failures.append("no hint states the Radial rule")
    }
    let align = try uiControl(sheet.view, id: "fill-layer-align", as: NSButton.self)
    if align.toolTip?.contains("re-rendered") != true {
        failures.append("Align with Layer's tooltip does not state the re-render rule: "
                            + (align.toolTip ?? "none"))
    }
    let fitting = sheet.view.fittingSize.height
    print("\(tag) the Gradient Fill dialog's fitting height: \(fitting) pt")
    if fitting > 668 { failures.append("the dialog is \(fitting) pt tall, over 668") }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
}

private func verifyFillLayerPreviewRow(_ name: String) throws {
    let tag = "[fill layer preview \(name)]"
    let document: ImageDocument
    switch name {
    case "16": document = try precisionFixture(width: 160, height: 120)
    case "32": document = try floatFixture()
    case "cmyk 8": document = try flpCmykDocument(tag)
    default: document = try fixture(width: 160, height: 120)
    }
    let controller = try editor(document)
    defer { flpClose(controller, document) }
    let canvas: ImageCanvasView = controller.canvas
    guard let base = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
    let entries = document.history.entries.count

    // A new gradient: the would-be document, nothing written.
    let sheet = try dialogsPresent(controller, FillLayerSheetController.self, tag) {
        controller.newGradientFillLayer(nil)
    }
    if name == "8" { try flpCheckGradientSheet(sheet, tag) }
    let first = try flpLanded(canvas, other: nil, tag, "the new gradient's first paint")
    try require(!flpSamePicture(first, document.previewImage),
                "\(tag) the picture is not the document's own composite")
    try require(document.doc === base && document.history.entries.count == entries,
                "\(tag) the open dialog wrote nothing")
    let style = try uiControl(sheet.view, id: "fill-layer-style", as: NSPopUpButton.self)
    style.selectItem(at: 1)
    try uiSend(style, "\(tag) Style")
    let radial = try flpLanded(canvas, other: first, tag, "Radial")
    try require(!flpSamePicture(radial, first), "\(tag) Radial lands a different picture")
    try flpApply(sheet, document, "fill-layer-apply", tag)
    try require(document.history.entries.count == entries + 1
                    && document.undoManager?.undoActionName == "New Gradient Fill Layer",
                "\(tag) Apply leaves one New Gradient Fill Layer step: "
                    + "\(document.history.entries.count - entries) steps, "
                    + "\(document.undoManager?.undoActionName ?? "-"): \(uiAlerts())")
    try require(flpSamePicture(radial, document.previewImage),
                "\(tag) Apply's composite is the last picture")

    // Reopened: nothing while unchanged; Reverse previews; Cancel clears and writes nothing.
    let layer = document.activeLayerIndex
    guard let made = document.doc, made.fillPayload(layer) != nil else {
        throw ProbeFailure(description: "\(tag) the active layer is not the new fill layer")
    }
    let madeEntries = document.history.entries.count
    let reopened = try dialogsPresent(controller, FillLayerSheetController.self, tag) {
        controller.editFillLayer(layer)
    }
    RunLoop.main.run(until: Date().addingTimeInterval(0.4))
    try require(canvas.previewImage == nil, "\(tag) the unchanged reopen shows no picture")
    let reverse = try uiControl(reopened.view, id: "fill-layer-reverse", as: NSButton.self)
    reverse.state = .on
    try uiSend(reverse, "\(tag) Reverse")
    _ = try flpLanded(canvas, other: nil, tag, "Reverse")
    try dialogsDismiss(reopened, tag)
    try require(canvas.previewImage == nil, "\(tag) Cancel clears the picture")
    try require(document.doc === made && document.history.entries.count == madeEntries,
                "\(tag) Cancel leaves the document and History as they were")

    // Reopened again: Scale 50 → Apply is one Edit Fill Layer step equal to the last picture.
    let again = try dialogsPresent(controller, FillLayerSheetController.self, tag) {
        controller.editFillLayer(layer)
    }
    let scale = try uiControl(again.view, id: "fill-layer-scale", as: NSTextField.self)
    scale.doubleValue = 50
    try uiSend(scale, "\(tag) Scale")
    let scaled = try flpLanded(canvas, other: nil, tag, "Scale 50")
    try flpApply(again, document, "fill-layer-apply", tag)
    try require(document.history.entries.count == madeEntries + 1
                    && document.undoManager?.undoActionName == "Edit Fill Layer",
                "\(tag) Apply leaves one Edit Fill Layer step: "
                    + "\(document.history.entries.count - madeEntries) steps, "
                    + "\(document.undoManager?.undoActionName ?? "-"): \(uiAlerts())")
    try require(flpSamePicture(scaled, document.previewImage),
                "\(tag) the edit's composite is the last picture")
}

// MARK: - "fill layer preview masks"

func verifyFillLayerPreviewMasks() throws {
    var failures: [String] = []
    for name in ["8", "16"] {
        do {
            try verifyFillLayerPreviewMasksRow(name)
        } catch {
            failures.append(String(describing: error))
        }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: with a selection, a new aligned Gradient, Solid Color and (8) Pattern fill layer each "
          + "preview the masked layer Apply publishes, at 8 and 16 bits")
}

private func verifyFillLayerPreviewMasksRow(_ name: String) throws {
    let tag = "[fill layer preview masks \(name)]"
    let document = name == "16" ? try precisionFixture(width: 160, height: 120)
        : try fixture(width: 160, height: 120)
    let controller = try editor(document)
    defer { flpClose(controller, document) }
    let canvas: ImageCanvasView = controller.canvas
    document.setCanvasSelection(CanvasSelection(
        shape: .rect(CGRect(x: 40, y: 30, width: 70, height: 50)), canvasWidth: 160, canvasHeight: 120))
    try require(controller.canvas.selection != nil, "\(tag) the rectangle is selected")
    var kinds: [(String, () -> Void, Bool)] = [
        ("aligned Gradient", { controller.newGradientFillLayer(nil) }, true),
        ("Solid Color", { controller.newSolidColorFillLayer(nil) }, false),
    ]
    if name == "8" { kinds.append(("Pattern", { controller.newPatternFillLayer(nil) }, false)) }
    var failures: [String] = []
    for (kind, open, aligns) in kinds {
        do {
            try require(canvas.previewImage == nil, "no picture before the dialog opens")
            let entries = document.history.entries.count
            let sheet = try dialogsPresent(
                controller, FillLayerSheetController.self, "\(tag) \(kind)", open)
            var picture = try flpLanded(canvas, other: nil, tag, "\(kind)'s first paint")
            if aligns {
                let align = try uiControl(sheet.view, id: "fill-layer-align", as: NSButton.self)
                align.state = .on
                try uiSend(align, "\(tag) Align with Layer")
                picture = try flpLanded(canvas, other: picture, tag, "Align with Layer")
            }
            try flpApply(sheet, document, "fill-layer-apply", tag)
            try require(document.history.entries.count == entries + 1,
                        "one step: \(document.history.entries.count - entries): \(uiAlerts())")
            try require(flpSamePicture(picture, document.previewImage),
                        "the picture is Apply's composite")
            try require(document.doc?.layerHasMask(document.activeLayerIndex) == true,
                        "the new layer is masked")
        } catch {
            failures.append("\(kind): \(error)")
            flpDismissAll(controller)
        }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
}
