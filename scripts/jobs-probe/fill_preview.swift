import AppKit

// Edit ▸ Fill…'s canvas preview (FillPreview.swift, FillSheetController.swift) and the 8-bit
// selection paint commit it shares with Stroke… (SelectionPaintWork.swift), run off screen:
//
// "fill preview": Edit ▸ Fill… on an 8-bit layer under an ellipse, an 8-bit trimmed layer with
//   nothing selected, an 8-bit layer mask, an 8-bit alpha channel shown alone, a 16-bit layer and
//   mask, a 32-bit float layer and a CMYK 8 layer lands a picture while the document and History
//   are untouched; Contents → Black lands a different one, and Apply leaves one "Fill" step equal
//   to the last picture (the channel's own image for the channel). On the 8-bit layer Cancel first
//   clears the picture and writes nothing, and no picture lands in the second after. Each row
//   collects its failure.
// "selection stroke twin": 8-bit Edit ▸ Stroke… over a rectangle (`applyStroke`, the band path of
//   the one selection-paint commit) on a layer, Normal and then Multiply at 60, and on a layer mask,
//   each one "Stroke" step equal to `stroke_selection` (whose commit is the MCP's own) on the same
//   document, undone after each; no alert.

/// Fill… opened on Contents 50% Gray, Normal, 100 %, so Black then changes every target.
private func fpvGrayOptions() -> FillDialogOptions {
    var options = FillDialogOptions()
    options.contents = FillContents.gray50.rawValue
    return options
}

func verifyFillPreview() throws {
    let store = ToolOptionsStore.shared
    let saved = store.fillDialog
    defer { store.fillDialog = saved }
    var failures: [String] = []
    for name in ["8 layer", "8 trimmed", "8 mask", "8 channel", "16 layer", "16 mask", "32 layer",
                 "cmyk 8 layer"] {
        store.fillDialog = fpvGrayOptions()
        do { try verifyFillPreviewRow(name) } catch { failures.append(String(describing: error)) }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: Edit ▸ Fill… previews its result on 8-bit layers, a trimmed layer, a mask and an "
          + "alpha channel shown alone, 16-bit layers and masks, a float layer and a CMYK layer; "
          + "Apply's one Fill step is the last picture and Cancel writes nothing")
}

private func verifyFillPreviewRow(_ name: String) throws {
    let tag = "[fill preview \(name)]"
    let document: ImageDocument
    switch name {
    case "16 layer", "16 mask": document = try precisionFixture(width: 160, height: 120)
    case "32 layer": document = try floatFixture()
    case "cmyk 8 layer": document = try flpCmykDocument(tag)
    default: document = try fixture(width: 160, height: 120)
    }
    let controller = try editor(document)
    defer { flpClose(controller, document) }
    let canvas: ImageCanvasView = controller.canvas
    guard let opened = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
    let (width, height) = (opened.width, opened.height)
    var channel: Int?
    switch name {
    case "8 layer":
        document.setCanvasSelection(CanvasSelection(
            shape: .ellipse(CGRect(x: 30, y: 20, width: 90, height: 70)), canvasWidth: width,
            canvasHeight: height))
    case "8 trimmed":
        var patch = [UInt8](repeating: 255, count: 30 * 20 * 4)
        for i in 0..<(30 * 20) {
            patch[i * 4] = 200
            patch[i * 4 + 1] = 80
            patch[i * 4 + 2] = 40
        }
        guard let image = RasterImage.from(rgba: patch, width: 30, height: 20) else {
            throw ProbeFailure(description: "\(tag) no trimmed layer image")
        }
        document.applyEdit("Add Trimmed", record: .notACommand) {
            try $0.addingImageLayer(above: 0, image, name: "Trimmed")?.withLayerOffset(1, 20, 15)
        }
        controller.setSelectedLayers(.single(1))
        try require(document.activeLayerIndex == 1 && document.canvasSelection == nil,
                    "\(tag) the trimmed layer is active and nothing is selected")
    case "8 mask", "16 mask":
        _ = try agentOK("add_layer_mask", document, ["layer": 0])
        controller.setPaintTarget(.mask)
        try require(document.planeEditTarget == .mask, "\(tag) the mask is the target")
    case "8 channel":
        document.setCanvasSelection(CanvasSelection(
            shape: .rect(CGRect(x: 40, y: 30, width: 70, height: 50)), canvasWidth: width,
            canvasHeight: height))
        _ = try agentOK("save_selection", document, ["name": "Probe"])
        controller.setPaintTarget(.channel(0))
        _ = controller.channelsPanel.view
        var shown = document.channelVisibility
        shown.rgb = false
        shown.channels = [0]
        controller.restoreChannelVisibility(shown)
        try require(canvas.channelDisplay?.baseKind == .channel(0)
                        && document.planeEditTarget == .channel(0),
                    "\(tag) channel 0 is the target, shown alone: "
                        + "\(String(describing: canvas.channelDisplay?.baseKind))")
        channel = 0
    default:
        break
    }
    try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil }, seconds: 30)
    guard let base = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
    let entries = document.history.entries.count
    func open() throws -> NSViewController {
        try dialogsPresent(controller, FillSheetController.self, tag) { controller.fillSelection(nil) }
    }

    if name == "8 layer" {
        let sheet = try open()
        _ = try flpLanded(canvas, other: nil, tag, "the first paint before Cancel")
        try dialogsDismiss(sheet, tag)
        try require(canvas.previewImage == nil, "\(tag) Cancel clears the picture")
        // The dismissal ends the Opacity field's editing, which asks once more: nothing lands.
        RunLoop.main.run(until: Date().addingTimeInterval(1))
        try require(canvas.previewImage == nil, "\(tag) no picture lands after Cancel")
        try require(document.doc === base && document.history.entries.count == entries,
                    "\(tag) Cancel leaves the document and History as they were")
    }
    let sheet = try open()
    let first = try flpLanded(canvas, other: nil, tag, "the first paint")
    try require(document.doc === base && document.history.entries.count == entries,
                "\(tag) the open dialog wrote nothing")
    let contents = try uiControl(sheet.view, id: "fill-contents", as: NSPopUpButton.self)
    contents.selectItem(withTitle: FillContents.black.title)
    try uiSend(contents, "\(tag) Contents")
    let black = try flpLanded(canvas, other: first, tag, "Black")
    try require(!flpSamePicture(black, first), "\(tag) Black lands a different picture")
    try flpApply(sheet, document, "fill-apply", tag)
    try require(document.history.entries.count == entries + 1
                    && document.undoManager?.undoActionName == "Fill",
                "\(tag) Apply leaves one Fill step: \(document.history.entries.count - entries) steps, "
                    + "\(document.undoManager?.undoActionName ?? "-"): \(uiAlerts())")
    let result = channel.flatMap {
        document.doc?.channelImage($0, maxSide: 0)?.makeCGImage(in: ColorProfile.sRGB)
    } ?? document.previewImage
    try require(flpSamePicture(black, result), "\(tag) Apply's result is the last picture")
}

// MARK: - "selection stroke twin"

func verifySelectionStrokeTwin() throws {
    let tag = "[selection stroke twin]"
    let (width, height) = (160, 120)
    let document = try fixture(width: width, height: height)
    let controller = try editor(document)
    defer { flpClose(controller, document) }
    document.setCanvasSelection(CanvasSelection(
        shape: .rect(CGRect(x: 30, y: 25, width: 90, height: 60)), canvasWidth: width,
        canvasHeight: height))
    let alerts = AutomationAlerts.recorded.count
    let blue = NSColor(srgbRed: 0, green: 0, blue: 1, alpha: 1)
    func rect(_ doc: RasterDocument?) -> [Int] {
        doc?.layerInfo(0).map { [$0.offsetX, $0.offsetY, $0.width, $0.height] } ?? []
    }
    var failures: [String] = []

    // A layer, Normal at 100 % and Multiply at 60 %.
    let strokes: [(String, DrBlendMode, Double, [String: Any])] = [
        ("Normal", DR_BLEND_NORMAL, 100, [:]),
        ("Multiply 60", DR_BLEND_MULTIPLY, 60, ["blend_mode": "multiply", "opacity": 0.6]),
    ]
    for (label, mode, opacity, arguments) in strokes {
        guard let base = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
        let entries = document.history.cursor
        controller.applyStroke(StrokeSettings(
            width: 6, color: blue, location: .center, mode: mode, opacity: opacity,
            preserveTransparency: false))
        let ui = (rect: rect(document.doc), pixels: document.doc?.layerPixels(0))
        if document.history.cursor != entries + 1 || document.undoManager?.undoActionName != "Stroke"
            || document.doc === base {
            failures.append("\(label): Stroke… left \(document.history.cursor - entries) steps "
                            + "named \(document.undoManager?.undoActionName ?? "-"): \(uiAlerts())")
        }
        document.undoManager?.undo()
        if document.doc !== base { failures.append("\(label): undo did not restore the document") }
        var call: [String: Any] = ["layer": 0, "width": 6, "location": "center", "color": "#0000FF"]
        call.merge(arguments) { $1 }
        let reply = try agentOK("stroke_selection", document, call)
        if reply["changed"] as? Bool != true { failures.append("\(label): stroke_selection \(reply)") }
        if rect(document.doc) != ui.rect || document.doc?.layerPixels(0) != ui.pixels {
            failures.append("\(label): Stroke… \(ui.rect) differs from stroke_selection "
                            + "\(rect(document.doc))")
        }
        document.undoManager?.undo()
        if document.doc !== base { failures.append("\(label): undo did not restore stroke_selection") }
    }

    // The layer's mask, Inside.
    _ = try agentOK("add_layer_mask", document, ["layer": 0])
    controller.setPaintTarget(.mask)
    guard let masked = document.doc, document.planeEditTarget == .mask else {
        throw ProbeFailure(description: "\(tag) the mask is not the target")
    }
    let entries = document.history.cursor
    controller.applyStroke(StrokeSettings(
        width: 4, color: NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 1), location: .inside,
        mode: DR_BLEND_NORMAL, opacity: 100, preserveTransparency: false))
    let uiMask = document.doc?.layerMaskCoverage(0)
    if document.history.cursor != entries + 1 || document.undoManager?.undoActionName != "Stroke"
        || document.doc === masked {
        failures.append("mask: Stroke… left \(document.history.cursor - entries) steps named "
                        + "\(document.undoManager?.undoActionName ?? "-"): \(uiAlerts())")
    }
    document.undoManager?.undo()
    if document.doc !== masked { failures.append("mask: undo did not restore the document") }
    let reply = try agentOK("stroke_selection", document,
                            ["target": "mask", "color": "#000000", "location": "inside", "width": 4])
    if reply["changed"] as? Bool != true { failures.append("mask: stroke_selection \(reply)") }
    if uiMask == nil || document.doc?.layerMaskCoverage(0) != uiMask {
        failures.append("mask: Stroke…'s mask differs from stroke_selection's")
    }
    document.undoManager?.undo()
    if AutomationAlerts.recorded.count != alerts { failures.append("an alert: \(uiAlerts())") }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) 8-bit Stroke… over a rectangle on a layer (Normal, Multiply 60 %) and on its "
          + "mask is one Stroke step equal to stroke_selection's")
}
