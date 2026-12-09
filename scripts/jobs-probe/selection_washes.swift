import AppKit

// The selection's on-canvas display as view preferences: View ▸ Dim Outside Selection and
// Select ▸ Quick Mask Options…. Each case renders its editor's own canvas with `draw(_:)` into an
// sRGB bitmap at magnification 1 (`canvas_checkerboard.swift`'s pattern) over a uniform opaque
// 80 × 60 sRGB (200, 120, 60) document, and every expected value derives from the rendered
// pixels, ±2 codes. The cases pin the view preferences they read and restore the whole
// `ViewToolOptions` when they end, failure paths included.

private let swWidth = 80, swHeight = 60
/// The selection: x 20…59, y 15…44. `swInside` is in it and `swOutside` is not.
private let swRect = CGRect(x: 20, y: 15, width: 40, height: 30)
private let swInside = (x: 40, y: 30), swOutside = (x: 6, y: 6)

/// The rect as byte coverage, for the wash's clip branch.
private func swRectMask() -> [UInt8] {
    var mask = [UInt8](repeating: 0, count: swWidth * swHeight)
    for y in Int(swRect.minY)..<Int(swRect.maxY) {
        for x in Int(swRect.minX)..<Int(swRect.maxX) { mask[y * swWidth + x] = 255 }
    }
    return mask
}

/// Runs `body` with the preferences these cases read pinned (the wash on, the default tint, no
/// grid, no pixel grid, no clipping overlay), then restores the saved `ViewToolOptions` whole and
/// rebroadcasts it, whatever `body` did.
private func swWithViewPreferences(_ body: () throws -> Void) throws {
    let saved = ToolOptionsStore.shared.view
    defer {
        ToolOptionsStore.shared.view = saved
        NotificationCenter.default.post(name: .editorViewChromeDidChange, object: nil)
    }
    var pinned = saved
    pinned.selectionWash = true
    pinned.showGrid = false
    pinned.pixelGridIndex = 2
    pinned.showClipping = false
    QuickMaskTint().write(to: &pinned)
    ToolOptionsStore.shared.view = pinned
    NotificationCenter.default.post(name: .editorViewChromeDidChange, object: nil)
    try body()
}

/// The uniform opaque document, installed as `fixture` installs one.
private func swDocument(_ tag: String) throws -> ImageDocument {
    var bytes = [UInt8](repeating: 255, count: swWidth * swHeight * 4)
    for i in 0..<(swWidth * swHeight) {
        bytes[i * 4] = 200
        bytes[i * 4 + 1] = 120
        bytes[i * 4 + 2] = 60
    }
    guard let image = RasterImage.from(rgba: bytes, width: swWidth, height: swHeight),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "\(tag) fixture allocation")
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

/// The canvas drawn whole at magnification 1, one device pixel per image pixel, row 0 = top.
private struct SWRender {
    let bytes: [UInt8]

    func rgb(_ point: (x: Int, y: Int)) -> [Double] {
        let p = (point.y * swWidth + point.x) * 4
        return [Double(bytes[p]), Double(bytes[p + 1]), Double(bytes[p + 2])]
    }
}

private func swRender(_ canvas: ImageCanvasView, _ tag: String) throws -> SWRender {
    canvas.enclosingScrollView?.magnification = 1
    try require(canvas.bounds.size == CGSize(width: swWidth, height: swHeight),
                "\(tag) the canvas is the image's size: \(canvas.bounds.size)")
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: swWidth, height: swHeight, bitsPerComponent: 8,
                                  bytesPerRow: swWidth * 4, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        throw ProbeFailure(description: "\(tag) render context")
    }
    context.translateBy(x: 0, y: CGFloat(swHeight))
    context.scaleBy(x: 1, y: -1)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    canvas.draw(CGRect(x: 0, y: 0, width: swWidth, height: swHeight))
    NSGraphicsContext.restoreGraphicsState()
    guard let data = context.data else { throw ProbeFailure(description: "\(tag) render data") }
    let bound = data.bindMemory(to: UInt8.self, capacity: swWidth * swHeight * 4)
    return SWRender(bytes: Array(UnsafeBufferPointer(start: bound, count: swWidth * swHeight * 4)))
}

/// Each channel within 2 codes.
private func swNear(_ a: [Double], _ b: [Double]) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { abs($0 - $1) <= 2 }
}

/// `base` under `tint` at `opacity`: source-over of an opaque fill.
private func swOver(_ base: [Double], _ tint: [Double], _ opacity: Double) -> [Double] {
    zip(base, tint).map { $0 * (1 - opacity) + $1 * opacity }
}

/// The saved `view` blob, as the store wrote it.
private func swSavedView(_ tag: String) throws -> [String: Any] {
    guard let data = UserDefaults.standard.data(forKey: "toolOptions.view"),
          let blob = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
        throw ProbeFailure(description: "\(tag) no saved toolOptions.view blob")
    }
    return blob
}

/// "selection wash toggle": for a `.rect` selection (the wash's path branch) and a `.mask` one
/// (its clip branch), the wash on darkens an outside pixel to 0.65 × the inside one; after View ▸
/// Dim Outside Selection the outside pixel equals the inside one, the inside pixel is unchanged,
/// the marching ants still show, the item validates unchecked and the saved blob holds
/// `"selectionWash": false`.
func verifySelectionWashToggle() throws {
    let tag = "[selection wash toggle]"
    try swWithViewPreferences {
        let document = try swDocument(tag)
        defer { document.close() }
        let controller = try editor(document)
        let canvas: ImageCanvasView = controller.canvas
        let item = NSMenuItem(title: "Dim Outside Selection",
                              action: #selector(EditorViewController.toggleSelectionWash(_:)),
                              keyEquivalent: "")
        let shapes: [(String, CanvasSelection.Shape)] = [
            ("rect", .rect(swRect)), ("mask", .mask(swRectMask())),
        ]
        for (name, shape) in shapes {
            let label = "\(tag) \(name)"
            if !ToolOptionsStore.shared.view.selectionWash { controller.toggleSelectionWash(nil) }
            guard let selection = CanvasSelection(shape: shape, canvasWidth: swWidth,
                                                  canvasHeight: swHeight) else {
                throw ProbeFailure(description: "\(label) selection allocation")
            }
            try require((selection.path != nil) == (name == "rect"),
                        "\(label) takes the wash's \(name == "rect" ? "path" : "clip") branch")
            document.setCanvasSelection(selection)
            try require(canvas.selection != nil, "\(label) the canvas shows the selection")
            let checkedOn = controller.validateUserInterfaceItem(item)
            try require(checkedOn && item.state == .on,
                        "\(label) the item validates checked with the wash on: \(item.state)")
            let on = try swRender(canvas, label)
            let inside = on.rgb(swInside)
            try require(swNear(on.rgb(swOutside), inside.map { $0 * 0.65 }),
                        "\(label) the wash on: outside \(on.rgb(swOutside)) is 0.65 × inside \(inside)")

            controller.toggleSelectionWash(nil)
            let off = try swRender(canvas, label)
            try require(swNear(off.rgb(swOutside), inside),
                        "\(label) the wash off: outside \(off.rgb(swOutside)) equals inside \(inside)")
            try require(off.rgb(swInside) == inside,
                        "\(label) the inside is unchanged: \(off.rgb(swInside)) vs \(inside)")
            try require(canvas.marchingAntsView.map { !$0.isHidden } == true,
                        "\(label) the marching ants still show with the wash off")
            let checkedOff = controller.validateUserInterfaceItem(item)
            try require(checkedOff && item.state == .off,
                        "\(label) the item validates unchecked with the wash off: \(item.state)")
            let saved = try swSavedView(label)["selectionWash"] as? Bool
            try require(saved == false, "\(label) the saved blob holds selectionWash \(String(describing: saved))")
            document.setCanvasSelection(nil)
        }
    }
    print("PASS: \(tag) the wash darkens the outside to 0.65 × at both branches, and off draws it "
          + "as the inside with the ants showing, the item unchecked and the blob saved")
}

/// The Quick Mask Options sheet `showQuickMaskOptions(_:)` just presented.
private func swOpenOptions(_ controller: EditorViewController, _ tag: String) throws
    -> QuickMaskOptionsSheetController {
    try dialogsPresent(controller, QuickMaskOptionsSheetController.self, tag) {
        controller.showQuickMaskOptions(nil)
    }
}

/// Presses the sheet's Apply and waits for it to close.
private func swApply(_ sheet: QuickMaskOptionsSheetController, _ tag: String) throws {
    guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(tag) no Apply button")
    }
    try uiSend(apply, "\(tag) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 20)
}

/// "quick mask tint options": Quick Mask over a centre rect, the sheet opened by its own action.
/// (a) the well set to sRGB (0, 64, 255) and Opacity 80 by the slider, Apply: outside = 0.2 × base
/// + 0.8 × tint and inside = base, and the store and the saved blob hold the three values. (b)
/// reopened, Selected Areas, Apply: the inside tinted at 80 and the outside base. (c) reopened,
/// 30 typed into the Opacity field with no Return (the slider still 80), then Apply: the store
/// holds 30 and inside = 0.7 × base + 0.3 × tint.
func verifyQuickMaskTintOptions() throws {
    let tag = "[quick mask tint options]"
    try swWithViewPreferences {
        let document = try swDocument(tag)
        defer { document.close() }
        let controller = try editor(document)
        let canvas: ImageCanvasView = controller.canvas
        let plain = try swRender(canvas, tag)
        let base = plain.rgb(swInside)
        try require(swNear(plain.rgb(swOutside), base), "\(tag) the document renders uniform: \(base)")
        document.setCanvasSelection(CanvasSelection(shape: .rect(swRect), canvasWidth: swWidth,
                                                    canvasHeight: swHeight))
        controller.toggleQuickMask(nil)
        try require(document.quickMaskActive && canvas.quickMaskActive, "\(tag) Quick Mask is on")
        try require(uiValidates(controller, "showQuickMaskOptions:"),
                    "\(tag) Quick Mask Options… validates in Quick Mask")
        defer { if document.quickMaskActive { controller.toggleQuickMask(nil) } }
        let tint: [Double] = [0, 64, 255]

        // (a) colour and opacity.
        let first = try swOpenOptions(controller, "\(tag) (a)")
        let well = try uiControl(first.view, id: "quick-mask-options-color", as: NSColorWell.self)
        well.color = NSColor(srgbRed: 0, green: 64.0 / 255, blue: 1, alpha: 1)
        let slider = try uiControl(first.view, id: "quick-mask-options-opacity", as: NSSlider.self)
        slider.doubleValue = 80
        try uiSend(slider, "\(tag) (a) the Opacity slider")
        try swApply(first, "\(tag) (a)")
        let a = try swRender(canvas, "\(tag) (a)")
        try require(swNear(a.rgb(swOutside), swOver(base, tint, 0.8)),
                    "\(tag) (a) outside \(a.rgb(swOutside)) is 0.2 × base + 0.8 × tint")
        try require(swNear(a.rgb(swInside), base), "\(tag) (a) inside \(a.rgb(swInside)) is base")
        let view = ToolOptionsStore.shared.view
        try require(view.quickMaskColor == "#0040FF" && abs(view.quickMaskOpacity - 80) < 1e-9
                    && !view.quickMaskMarksSelected,
                    "\(tag) (a) the store: \(view.quickMaskColor) \(view.quickMaskOpacity) "
                    + "\(view.quickMaskMarksSelected)")
        let blob = try swSavedView("\(tag) (a)")
        try require(blob["quickMaskColor"] as? String == "#0040FF"
                    && (blob["quickMaskOpacity"] as? Double).map({ abs($0 - 80) < 1e-9 }) == true
                    && blob["quickMaskMarksSelected"] as? Bool == false,
                    "\(tag) (a) the saved blob: \(blob["quickMaskColor"] ?? "nil") "
                    + "\(blob["quickMaskOpacity"] ?? "nil") \(blob["quickMaskMarksSelected"] ?? "nil")")

        // (b) the other side.
        let second = try swOpenOptions(controller, "\(tag) (b)")
        let selected = try uiControl(second.view, id: "quick-mask-options-selected",
                                     as: NSButton.self)
        try uiSend(selected, "\(tag) (b) Selected Areas")
        try swApply(second, "\(tag) (b)")
        let b = try swRender(canvas, "\(tag) (b)")
        try require(swNear(b.rgb(swInside), swOver(base, tint, 0.8)),
                    "\(tag) (b) inside \(b.rgb(swInside)) is tinted at 80")
        try require(swNear(b.rgb(swOutside), base), "\(tag) (b) outside \(b.rgb(swOutside)) is base")
        try require(ToolOptionsStore.shared.view.quickMaskMarksSelected,
                    "\(tag) (b) the store marks Selected Areas")

        // (c) a typed Opacity with no Return.
        let third = try swOpenOptions(controller, "\(tag) (c)")
        let thirdSlider = try uiControl(third.view, id: "quick-mask-options-opacity", as: NSSlider.self)
        try require(abs(thirdSlider.doubleValue - 80) < 1e-9,
                    "\(tag) (c) the sheet opens at 80: \(thirdSlider.doubleValue)")
        let field = try uiControl(third.view, id: "quick-mask-options-opacity-field",
                                  as: NSTextField.self)
        guard let window = third.view.window, window.makeFirstResponder(field),
              let typing = field.currentEditor() as? NSTextView else {
            throw ProbeFailure(description: "\(tag) (c) the Opacity field is not being edited")
        }
        typing.selectAll(nil)
        typing.insertText("30", replacementRange: NSRange(location: NSNotFound, length: 0))
        try require(abs(thirdSlider.doubleValue - 80) < 1e-9,
                    "\(tag) (c) typing alone moved the slider to \(thirdSlider.doubleValue)")
        try swApply(third, "\(tag) (c)")
        try require(abs(ToolOptionsStore.shared.view.quickMaskOpacity - 30) < 1e-9,
                    "\(tag) (c) the typed Opacity reached the store: "
                    + "\(ToolOptionsStore.shared.view.quickMaskOpacity)")
        let c = try swRender(canvas, "\(tag) (c)")
        try require(swNear(c.rgb(swInside), swOver(base, tint, 0.3)),
                    "\(tag) (c) inside \(c.rgb(swInside)) is 0.7 × base + 0.3 × tint")
    }
    print("PASS: \(tag) the tint takes the well's colour and the slider's opacity, Selected Areas "
          + "tints the other side, a typed Opacity reaches Apply, and the store and blob hold them")
}

/// One stroke across the canvas with a fixed, deterministic tip.
private func swStroke(_ controller: EditorViewController, _ tool: EditorTool) {
    let canvas: ImageCanvasView = controller.canvas
    controller.selectTool(tool)
    canvas.brushSize = 8
    canvas.brushOpacity = 1
    canvas.brushHardness = 1
    canvas.brushFlow = 1
    canvas.brushSmoothing = 0
    canvas.brushAirbrush = false
    canvas.brushPressureSize = false
    canvas.brushPressureOpacity = false
    canvas.brushDynamics = nil
    canvas.beginStroke(at: CGPoint(x: 10.5, y: 30.5))
    canvas.continueStroke(to: CGPoint(x: 70.5, y: 30.5), pressure: nil)
    canvas.endStroke()
}

/// Sets the tint's side as the sheet's Apply does.
private func swSide(_ controller: EditorViewController, selected: Bool) {
    var tint = QuickMaskTint(view: ToolOptionsStore.shared.view)
    tint.marksSelected = selected
    controller.applyQuickMaskOptions(tint)
}

/// The stroke's coverage under Masked Areas, then (undone) under Selected Areas.
private func swCoverages(_ controller: EditorViewController, _ document: ImageDocument,
                         _ tool: EditorTool, _ tag: String) throws -> ([UInt16], [UInt16]) {
    var out: [[UInt16]] = []
    for selected in [false, true] {
        swSide(controller, selected: selected)
        let before = document.canvasSelection?.maskSamples16()
        swStroke(controller, tool)
        guard let coverage = document.canvasSelection?.maskSamples16(), coverage != before else {
            throw ProbeFailure(description: "\(tag) the \(tool) stroke under "
                + "\(selected ? "Selected" : "Masked") Areas changed no coverage")
        }
        out.append(coverage)
        document.undoManager?.undo()
        try require(document.canvasSelection?.maskSamples16() == before,
                    "\(tag) undo restored the coverage before the \(tool) stroke")
    }
    return (out[0], out[1])
}

/// "quick mask tint strokes": a Brush stroke in Quick Mask over no selection, and an Eraser
/// stroke over Select All, change the coverage identically under Masked and Selected Areas.
func verifyQuickMaskTintStrokes() throws {
    let tag = "[quick mask tint strokes]"
    try swWithViewPreferences {
        let document = try swDocument(tag)
        defer { document.close() }
        let controller = try editor(document)
        defer { if document.quickMaskActive { controller.toggleQuickMask(nil) } }
        controller.toggleQuickMask(nil)
        try require(document.quickMaskActive && document.canvasSelection == nil,
                    "\(tag) Quick Mask over no selection")
        let (brushMasked, brushSelected) = try swCoverages(controller, document, .brush, tag)
        try require(brushMasked.contains { $0 != 0 } && brushMasked == brushSelected,
                    "\(tag) the Brush stroke's coverage is the same under both sides")

        controller.toggleQuickMask(nil)
        document.setCanvasSelection(CanvasSelection(
            shape: .mask([UInt8](repeating: 255, count: swWidth * swHeight)),
            canvasWidth: swWidth, canvasHeight: swHeight))
        controller.toggleQuickMask(nil)
        try require(document.quickMaskActive, "\(tag) Quick Mask over Select All")
        let (eraserMasked, eraserSelected) = try swCoverages(controller, document, .eraser, tag)
        try require(eraserMasked.contains { $0 != 0 } && eraserMasked.contains { $0 != 65535 }
                    && eraserMasked == eraserSelected,
                    "\(tag) the Eraser stroke's coverage is the same under both sides")
    }
    print("PASS: \(tag) Brush and Eraser strokes in Quick Mask change the coverage identically "
          + "under Masked and Selected Areas")
}

/// "view wash items validate": View ▸ Dim Outside Selection and Select ▸ Quick Mask Options…
/// validate on 8-bit, 16-bit, 32-bit and 8-bit Grayscale documents.
func verifyViewWashItemsValidate() throws {
    let tag = "[view wash items validate]"
    let byte = try fixture(width: 40, height: 30)
    defer { byte.close() }
    let deep = try precisionFixture(width: 40, height: 30)
    defer { deep.close() }
    let float = try floatFixture()
    defer { float.close() }
    let gray = try fixture(width: 40, height: 30)
    defer { gray.close() }
    _ = try editor(gray)
    _ = try agentOK("convert_mode", gray, ["mode": "gray"])
    try require(gray.doc?.isGray == true, "\(tag) the Grayscale fixture converted")
    try require(deep.doc?.isHighDepth == true && float.doc?.isFloat == true,
                "\(tag) the 16-bit and 32-bit fixtures")
    let documents: [(String, ImageDocument)] = [
        ("8-bit", byte), ("16-bit", deep), ("32-bit", float), ("Grayscale", gray),
    ]
    for (name, document) in documents {
        let controller = try editor(document)
        for selector in ["toggleSelectionWash:", "showQuickMaskOptions:"] {
            try require(uiValidates(controller, selector), "\(tag) \(selector) validates on \(name)")
        }
    }
    print("PASS: \(tag) both items validate at 8, 16 and 32 bits and on Grayscale")
}
