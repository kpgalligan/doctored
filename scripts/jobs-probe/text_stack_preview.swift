import AppKit

// A reopened text layer previewed in its place in the stack while it is edited
// (EditorViewController+TextStack.swift, ArtworkStackPreview.swift, ArtworkEditingLayoutManager's
// `glyphsHidden`), run off screen:
//
// "text stacked preview": at 8 and 16 bits, at 32-bit float (the fixture resized to 160 × 120 so
//   the editor fits) and in CMYK 8, point text "Wo" at size 40, at opacity 0.5, Multiply, masked
//   on its right part and stroked 2 px outside, under an opaque rect over its lower half, reopens
//   with no picture of its own and no editor glyphs; each typed character shows the layer-hidden
//   picture with the editor's glyphs at once and a stacked render without them once it lands,
//   which differs from the layer-hidden picture only around the editor's glyphs and never under
//   the rect, comes back on a settled note for its own document, and is the committed composite.
//   At 8 bits: under Proof Colors a reopen shows the proof with no picture of its own and a
//   keystroke lands a proofed render equal to the commit's proof (the commit undone after); an
//   editor the clamp moved, a marked-text composition and a layer in
//   a hidden group keep the layer-hidden picture and the editor's glyphs with no render; a
//   document change under the session rebuilds the stack, a live one builds nothing until it
//   settles; the selection highlight is faint while the glyphs are hidden.

/// The open session's own glyph ink: its layout manager's `drawGlyphs` over the whole glyph range
/// into a clear RGBA8 bitmap of the text view's size, the pixels with alpha above 0; -1 without a
/// session.
private func tspInk(_ canvas: ImageCanvasView) -> Int {
    guard let view = canvas.activeTextView, let manager = view.layoutManager,
          let container = view.textContainer,
          let space = CGColorSpace(name: CGColorSpace.sRGB) else { return -1 }
    let width = max(Int(view.bounds.width.rounded(.up)), 1)
    let height = max(Int(view.bounds.height.rounded(.up)), 1)
    var bytes = [UInt8](repeating: 0, count: width * height * 4)
    let drawn = bytes.withUnsafeMutableBytes { raw -> Bool in
        guard let context = CGContext(
            data: raw.baseAddress, width: width, height: height, bitsPerComponent: 8,
            bytesPerRow: width * 4, space: space,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
        context.translateBy(x: 0, y: CGFloat(height))
        context.scaleBy(x: 1, y: -1)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
        manager.ensureLayout(for: container)
        manager.drawGlyphs(forGlyphRange: NSRange(location: 0, length: manager.numberOfGlyphs),
                           at: view.textContainerOrigin)
        NSGraphicsContext.restoreGraphicsState()
        return true
    }
    guard drawn else { return -1 }
    return stride(from: 3, to: bytes.count, by: 4).filter { bytes[$0] > 0 }.count
}

/// The alpha the session's layout manager fills a background rect with for an opaque colour set
/// in a clear RGBA8 bitmap (`fillBackgroundRectArray`, the selection highlight's draw); -1
/// without a session.
private func tspHighlightAlpha(_ canvas: ImageCanvasView) -> Int {
    guard let manager = canvas.activeTextView?.layoutManager,
          let space = CGColorSpace(name: CGColorSpace.sRGB) else { return -1 }
    var bytes = [UInt8](repeating: 0, count: 4 * 4 * 4)
    let drawn = bytes.withUnsafeMutableBytes { raw -> Bool in
        guard let context = CGContext(
            data: raw.baseAddress, width: 4, height: 4, bitsPerComponent: 8, bytesPerRow: 16,
            space: space,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
        let color = NSColor(srgbRed: 0.2, green: 0.4, blue: 0.9, alpha: 1)
        color.set()
        var rect = NSRect(x: 0, y: 0, width: 4, height: 4)
        manager.fillBackgroundRectArray(&rect, count: 1,
                                        forCharacterRange: NSRange(location: 0, length: 1),
                                        color: color)
        NSGraphicsContext.restoreGraphicsState()
        return true
    }
    return drawn ? Int(bytes[(1 * 4 + 1) * 4 + 3]) : -1
}

/// The probe's own picture of the current document with layer `index` hidden.
private func tspLayerHidden(_ document: ImageDocument, _ index: Int) -> CGImage? {
    (try? document.doc?.withLayerVisible(index, false))
        .flatMap { PreparedDocumentEdit($0).preview }
}

/// Types `text` at the end of the open session's string.
private func tspTypeAtEnd(_ canvas: ImageCanvasView, _ text: String) throws {
    guard let view = canvas.activeTextView else {
        throw ProbeFailure(description: "no session to type into")
    }
    view.setSelectedRange(NSRange(location: (view.string as NSString).length, length: 0))
    view.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
}

/// The text layer whose string starts with "Wo".
private func tspMainText(_ document: ImageDocument) throws -> Int {
    guard let doc = document.doc, let index = (0..<doc.layerCount).first(where: {
        doc.textPayload($0)?.string.hasPrefix("Wo") == true
    }) else { throw ProbeFailure(description: "no \"Wo…\" text layer") }
    return index
}

/// Runs until the open session's editor draws no glyphs (a stacked render landed); the canvas's
/// picture then.
private func tspLanded(_ canvas: ImageCanvasView, _ step: String) throws -> CGImage {
    do {
        try pumpUntil({ tspInk(canvas) == 0 }, seconds: 30)
    } catch {
        throw ProbeFailure(description: "\(step) no stacked render landed: ink \(tspInk(canvas))")
    }
    guard let picture = canvas.previewImage else {
        throw ProbeFailure(description: "\(step) the landed render shows no picture")
    }
    return picture
}

// MARK: - "text stacked preview"

func verifyTextStackedPreview() throws {
    let text = ToolOptionsStore.shared.text
    let shared = ToolOptionsStore.shared.sharedState
    defer {
        ToolOptionsStore.shared.text = text
        ToolOptionsStore.shared.sharedState = shared
    }
    let rows: [(String, () throws -> (ImageDocument, EditorViewController))] = [
        ("8", {
            let document = try fixture(width: 160, height: 120)
            return (document, try editor(document))
        }),
        ("16", {
            let document = try precisionFixture(width: 160, height: 120)
            return (document, try editor(document))
        }),
        ("32", {
            let document = try floatFixture()
            let controller = try editor(document)
            _ = try agentOK("image_size", document, ["width": 160, "height": 120])
            document.undoManager?.removeAllActions()
            return (document, controller)
        }),
        ("cmyk 8", stackCmykDocument),
    ]
    var failures: [String] = []
    for (name, open) in rows {
        do {
            try verifyTextStackRow(name, open)
        } catch {
            failures.append(String(describing: error))
        }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: a reopened text layer at opacity 0.5, Multiply, masked and stroked under an "
          + "opaque rect previews in its slot at 8, 16 and 32 bits and in CMYK 8: no editor glyphs "
          + "over a landed render, the layer-hidden picture with them until it lands, only around "
          + "the glyphs and never under the rect, kept through a settled note, equal to the "
          + "commit; at 8 bits a proofed keystroke lands the commit's proof, the clamp, marked "
          + "text and a hidden group keep the editor's glyphs with no render, document changes "
          + "rebuild and live ones wait, and the highlight is faint")
}

private func verifyTextStackRow(
    _ name: String, _ open: () throws -> (ImageDocument, EditorViewController)
) throws {
    let tag = "[text stacked preview \(name)]"
    let (document, controller) = try open()
    let canvas: ImageCanvasView = controller.canvas
    defer {
        canvas.cancelTextSession()
        document.close()
    }
    func fail(_ message: String) -> ProbeFailure { ProbeFailure(description: "\(tag) \(message)") }
    func ink() -> Int { tspInk(canvas) }
    guard let doc = document.doc else { throw fail("no document") }
    let (width, height) = (doc.width, doc.height)

    // Point text at opacity 0.5, Multiply, masked on its right part, stroked 2 px outside.
    let made = try agentOK("add_text_layer", document,
                           ["text": "Wo", "x": 16, "y": 16, "size": 40, "wrap_width": 0])
    guard let textIndex = made["layer"] as? Int else { throw fail("no text layer: \(made)") }
    _ = try agentOK("set_layer_properties", document,
                    ["index": textIndex, "opacity": 0.5, "blend_mode": "multiply"])
    _ = try agentOK("select_rect", document, ["x": 0, "y": 0, "width": 56, "height": height])
    _ = try agentOK("add_layer_mask", document, ["layer": textIndex, "kind": "from_selection"])
    _ = try agentOK("deselect", document)
    let stroke: [String: Any] = ["type": "stroke", "size": 2, "position": "outside",
                                 "color": "#000000"]
    _ = try agentOK("set_layer_style", document,
                    ["layer": textIndex, "style": ["effects": [stroke]]])
    // An opaque Normal rect above it over its lower half.
    guard let info = document.doc?.layerInfo(textIndex),
          document.doc?.textPayload(textIndex) != nil
    else { throw fail("the styled, masked layer lost its text") }
    let upper = CGRect(x: 0, y: info.offsetY + info.height / 2, width: width,
                       height: info.height - info.height / 2 + 6)
    controller.setActiveLayer(textIndex)
    let shape = try agentOK("add_shape_layer", document, [
        "kind": "rect", "x": Double(upper.minX), "y": Double(upper.minY),
        "w": Double(upper.width), "h": Double(upper.height), "fill": "#2A7F3A",
    ])
    guard let shapeIndex = shape["layer"] as? Int, shapeIndex > textIndex else {
        throw fail("the rect is not above the text: \(shape)")
    }
    document.undoManager?.removeAllActions()

    // (a) Reopened: the document's own composite and no editor glyphs.
    controller.editTextLayer(textIndex)
    try require(canvas.hasActiveTextSession, "\(tag) (a) the layer did not reopen")
    try require(canvas.previewImage == nil && ink() == 0,
                "\(tag) (a) the reopened layer shows in its place: picture "
                    + "\(canvas.previewImage != nil), ink \(ink())")

    // (b) Typed: the layer-hidden picture with the editor's glyphs, then the stacked render.
    try tspTypeAtEnd(canvas, "s")
    try require(ink() > 0
                    && samePicture(canvas.previewImage, tspLayerHidden(document, textIndex)),
                "\(tag) (b) a typed character shows the layer-hidden picture under the editor's "
                    + "glyphs at once: ink \(ink())")
    let kept = try tspLanded(canvas, "\(tag) (b)")

    // (b2) A settled note for the same document puts the landed picture back.
    NotificationCenter.default.post(name: .imageDocumentImageDidChange, object: document,
                                    userInfo: ["isLive": false])
    try require(canvas.previewImage != nil && samePicture(canvas.previewImage, kept) && ink() == 0,
                "\(tag) (b2) a settled note keeps the landed picture: picture "
                    + "\(canvas.previewImage != nil), same "
                    + "\(samePicture(canvas.previewImage, kept)), ink \(ink())")

    // (c) The render differs from the layer-hidden picture only around the editor's glyphs;
    // (d) never under the rect above.
    guard let hidden = tspLayerHidden(document, textIndex),
          let keptPixels = stackPixels(kept), let hiddenPixels = stackPixels(hidden),
          kept.width == width, kept.height == height,
          hidden.width == width, hidden.height == height,
          let view = canvas.activeTextView, let manager = view.layoutManager,
          let container = view.textContainer
    else { throw fail("(c) no canvas-sized pictures to compare") }
    manager.ensureLayout(for: container)
    let glyphs = manager.boundingRect(
        forGlyphRange: NSRange(location: 0, length: manager.numberOfGlyphs), in: container)
        .offsetBy(dx: view.textContainerOrigin.x, dy: view.textContainerOrigin.y)
    let around = canvas.convert(glyphs, from: view).insetBy(dx: -4, dy: -4)
    let inside = upper.insetBy(dx: 2, dy: 2)
    var differing = 0
    var outside: [String] = []
    var underRect = 0
    for y in 0..<height {
        for x in 0..<width {
            let p = (y * width + x) * 4
            guard keptPixels[p..<(p + 4)] != hiddenPixels[p..<(p + 4)] else { continue }
            differing += 1
            let centre = CGPoint(x: Double(x) + 0.5, y: Double(y) + 0.5)
            if !around.contains(centre), outside.count < 4 { outside.append("(\(x), \(y))") }
            if inside.contains(centre) { underRect += 1 }
        }
    }
    try require(differing > 0 && outside.isEmpty,
                "\(tag) (c) the render differs from the layer-hidden picture at \(differing) "
                    + "pixels, outside \(around): \(outside)")
    try require(underRect == 0,
                "\(tag) (d) the render differs under the rect above at \(underRect) pixels")

    // (e) Typed again: the layer-hidden picture with the glyphs at once, the render once it lands.
    try tspTypeAtEnd(canvas, "t")
    try require(ink() > 0
                    && samePicture(canvas.previewImage, tspLayerHidden(document, textIndex)),
                "\(tag) (e) a second character shows the layer-hidden picture under the editor's "
                    + "glyphs at once: ink \(ink())")
    let typed = try tspLanded(canvas, "\(tag) (e)")

    // (f) The commit is the last picture.
    try require(canvas.commitTextSession(), "\(tag) (f) the commit was refused: \(uiAlerts())")
    try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil },
                  seconds: 30)
    let committed = document.doc?.layerInfo(textIndex)
    let string = document.doc?.textPayload(textIndex)?.string
    try require(samePicture(typed, document.previewImage) && controller.textStack == nil
                    && string == "Wost" && committed?.opacity == 0.5
                    && committed?.blendMode == DR_BLEND_MULTIPLY,
                "\(tag) (f) the stacked picture is the committed composite: same "
                    + "\(samePicture(typed, document.previewImage)), no stack "
                    + "\(controller.textStack == nil), string \(string ?? "-"), opacity "
                    + "\(committed?.opacity ?? -1)")
    guard name == "8" else { return }
    try verifyTextStackAtEight(document, controller, tag)
}

/// The 8-bit row's steps (g)–(m).
private func verifyTextStackAtEight(_ document: ImageDocument, _ controller: EditorViewController,
                                    _ tag: String) throws {
    let canvas: ImageCanvasView = controller.canvas
    func fail(_ message: String) -> ProbeFailure { ProbeFailure(description: "\(tag) \(message)") }
    func ink() -> Int { tspInk(canvas) }
    func reservations() -> Int { controller.textStack?.outstandingReservations ?? 0 }

    // (g) Proof Colors: a reopen shows the proof with no picture of its own; a keystroke lands a
    // proofed render, the commit's proof. The commit is undone, so (h)–(m) see the document as
    // before.
    do {
        let main = try tspMainText(document)
        let before = document.doc
        let profile = try Data(contentsOf: URL(fileURLWithPath: stackGenericCMYK))
        let setup = ProofSetup(profile: profile, profileName: "Generic CMYK Profile",
                               path: stackGenericCMYK)
        controller.applyProofSetup(setup, proofColors: true, gamutWarning: false)
        defer {
            canvas.cancelTextSession()
            controller.applyProofSetup(setup, proofColors: false, gamutWarning: false)
        }
        try pumpUntil({ canvas.proofImage != nil }, seconds: 10)
        controller.editTextLayer(main)
        try require(canvas.previewImage == nil && ink() == 0,
                    "\(tag) (g) a proofed reopen shows the proof in its place: picture "
                        + "\(canvas.previewImage != nil), ink \(ink())")
        try tspTypeAtEnd(canvas, "x")
        let proofed = try tspLanded(canvas, "\(tag) (g)")
        let held = canvas.proofImage
        try require(canvas.commitTextSession(), "\(tag) (g) the commit was refused: \(uiAlerts())")
        do {
            try pumpUntil({
                !BackgroundWork.occupied && document.precisionProjectionTimer == nil
                    && canvas.proofImage != nil && canvas.proofImage !== held
            }, seconds: 30)
        } catch {
            throw fail("(g) the commit's proof never landed")
        }
        try require(samePicture(proofed, canvas.proofImage),
                    "\(tag) (g) the proofed render is the commit's proof")
        document.undoManager?.undo()
        try require(document.doc === before, "\(tag) (g) undo puts the document back")
    }

    // (h) An editor the clamp moved off its anchor: no render.
    do {
        let edge = try agentOK("add_text_layer", document,
                               ["text": "Edge", "x": 130, "y": 30, "size": 40, "wrap_width": 0])
        guard let edgeIndex = edge["layer"] as? Int else {
            throw fail("(h) no overhanging layer: \(edge)")
        }
        defer { canvas.cancelTextSession() }
        controller.editTextLayer(edgeIndex)
        try require(canvas.textSessionOrigin != document.doc?.describedAnchor(edgeIndex),
                    "\(tag) (h) the overhanging layer's editor was not clamped")
        try tspTypeAtEnd(canvas, "s")
        try require(samePicture(canvas.previewImage, tspLayerHidden(document, edgeIndex))
                        && ink() > 0 && reservations() == 0,
                    "\(tag) (h) a clamped editor keeps the layer-hidden picture under its "
                        + "glyphs: ink \(ink()), reservations \(reservations())")
    }

    // (i) A document change under the session rebuilds the stack on the new document.
    do {
        let main = try tspMainText(document)
        controller.editTextLayer(main)
        try tspTypeAtEnd(canvas, "!")
        _ = try tspLanded(canvas, "\(tag) (i)")
        document.applyEdit("Probe Layer Opacity", record: .notACommand) {
            try $0.withLayerOpacity(main, 0.75)
        }
        try require(ink() > 0, "\(tag) (i) a document change draws the editor's glyphs at once")
        let rebuilt = try tspLanded(canvas, "\(tag) (i)")
        try require(canvas.commitTextSession(),
                    "\(tag) (i) the commit was refused: \(uiAlerts())")
        try pumpUntil({ !BackgroundWork.occupied }, seconds: 30)
        try require(samePicture(rebuilt, document.previewImage),
                    "\(tag) (i) the rebuilt stack's picture is the committed composite")
    }

    // (j) The selection highlight is faint while the glyphs are hidden.
    do {
        controller.editTextLayer(try tspMainText(document))
        defer { canvas.cancelTextSession() }
        let faint = tspHighlightAlpha(canvas)
        canvas.textSessionGlyphsHidden = false
        let full = tspHighlightAlpha(canvas)
        try require(faint >= 0 && faint <= 102 && full == 255,
                    "\(tag) (j) the highlight's alpha is \(faint) while hidden and \(full) when "
                        + "not")
    }

    // (k) A live change builds nothing; the settled change rebuilds.
    do {
        let main = try tspMainText(document)
        controller.editTextLayer(main)
        guard let view = canvas.activeTextView else { throw fail("(k) the layer did not reopen") }
        let length = (view.string as NSString).length
        view.setSelectedRange(NSRange(location: length - 1, length: 1))
        view.insertText("?", replacementRange: NSRange(location: NSNotFound, length: 0))
        _ = try tspLanded(canvas, "\(tag) (k)")
        guard let base = document.doc, let first = try base.withLayerOpacity(main, 0.6),
              let second = try base.withLayerOpacity(main, 0.65) else {
            throw fail("(k) no opacity documents")
        }
        document.beginLiveEdit()
        for live in [first, second] {
            document.updateLiveEdit(live)
            try require(ink() > 0 && canvas.previewImage == nil && reservations() == 0,
                        "\(tag) (k) a live tick draws the glyphs over the live composite and "
                            + "renders nothing: ink \(ink()), picture "
                            + "\(canvas.previewImage != nil), reservations \(reservations())")
        }
        document.endLiveEdit("Layer Opacity", record: [])
        let settled = try tspLanded(canvas, "\(tag) (k)")
        try require(canvas.commitTextSession(),
                    "\(tag) (k) the commit was refused: \(uiAlerts())")
        try pumpUntil({ !BackgroundWork.occupied }, seconds: 30)
        let opacity = document.doc?.layerInfo(main)?.opacity ?? -1
        try require(samePicture(settled, document.previewImage) && abs(opacity - 0.65) < 1e-4,
                    "\(tag) (k) the settled stack's picture is the committed composite at "
                        + "opacity 0.65: opacity \(opacity)")
    }

    // (l) An input method's composition keeps the editor's glyphs and renders nothing.
    do {
        let main = try tspMainText(document)
        controller.editTextLayer(main)
        defer { canvas.cancelTextSession() }
        try tspTypeAtEnd(canvas, "x")
        _ = try tspLanded(canvas, "\(tag) (l)")
        guard let view = canvas.activeTextView else { throw fail("(l) no session") }
        view.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0),
                           replacementRange: NSRange(location: NSNotFound, length: 0))
        controller.pushTextStack()
        let hidden = tspLayerHidden(document, main)
        func composing() -> Bool {
            ink() > 0 && samePicture(canvas.previewImage, hidden) && reservations() == 0
        }
        try require(composing(), "\(tag) (l) marked text shows the layer-hidden picture under "
                    + "the editor's glyphs: ink \(ink()), reservations \(reservations())")
        RunLoop.main.run(until: Date().addingTimeInterval(2))
        try require(composing(), "\(tag) (l) marked text still shows the editor's glyphs after 2 s")
        view.unmarkText()
        controller.pushTextStack()
        _ = try tspLanded(canvas, "\(tag) (l)")
    }

    // (m) A layer in a hidden group: the editor's glyphs, no render.
    do {
        let main = try tspMainText(document)
        var group = -1
        document.applyEdit("Probe Group", record: .notACommand) { doc in
            guard let grouped = try doc.groupLayers([main], name: "G") else { return nil }
            group = grouped.group
            return grouped.document
        }
        guard group >= 0 else { throw fail("(m) the text layer was not grouped") }
        document.applyEdit("Probe Hide Group", record: .notACommand) {
            try $0.withLayerVisible(group, false)
        }
        guard let doc = document.doc, let child = (0..<doc.layerCount).first(where: {
            doc.textPayload($0) != nil && doc.layerTree.ancestors(of: $0).contains(group)
        }) else { throw fail("(m) no text layer in the hidden group") }
        controller.editTextLayer(child)
        defer { canvas.cancelTextSession() }
        try tspTypeAtEnd(canvas, "x")
        try require(ink() > 0 && reservations() == 0,
                    "\(tag) (m) a layer in a hidden group keeps the editor's glyphs: ink "
                        + "\(ink()), reservations \(reservations())")
        RunLoop.main.run(until: Date().addingTimeInterval(2))
        try require(ink() > 0 && reservations() == 0,
                    "\(tag) (m) a layer in a hidden group still keeps the editor's glyphs after "
                        + "2 s: ink \(ink()), reservations \(reservations())")
    }
}
