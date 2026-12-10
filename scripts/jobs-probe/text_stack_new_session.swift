import AppKit

// A new text session previewed in its slot of the stack while it is edited
// (EditorViewController+TextStack.swift, ArtworkStackPreview.swift), run off screen:
//
// "text stacked preview new session": at 8 and 16 bits, at 32-bit float (the fixture resized to
//   160 × 120) and in CMYK 8, on the Text tool at size 40 in opaque red, with an opaque rect over
//   the canvas below y 40 and the Background active, a click at (16.4, 8.6) opens a session at its
//   whole-pixel placement (16, 9) with a stack above the Background, no picture and no editor
//   glyphs; typed "Wo" shows the editor's glyphs over the document's own picture at once and a
//   stacked render without them once it lands, which differs from the document's picture only
//   around the editor's glyphs and never under the rect, and is the committed composite (the new
//   layer 1 at (16, 9)); a box drag does the same for paragraph text. At 8 bits: the commit leaves
//   no stack behind while the session is still open; the stack follows a newly active layer;
//   under Proof Colors a keystroke lands the commit's proof; a live change builds nothing until it
//   settles; marked text keeps the editor's glyphs with no render; a new layer in a group at 0.5
//   Multiply lands the commit, and in a hidden group keeps the editor's glyphs with no render; a
//   cancel drops the stack.

/// The probe's own picture of the current document.
private func tsnDocumentPicture(_ document: ImageDocument) -> CGImage? {
    document.doc.flatMap { PreparedDocumentEdit($0).preview }
}

/// (c) `landed` differs from the document's own picture somewhere and only inside the open
/// editor's glyph bounds outset 4 px; (d) nowhere inside `rect` inset 2 px.
private func tsnAroundGlyphs(_ landed: CGImage, _ document: ImageDocument,
                             _ canvas: ImageCanvasView, rect: CGRect, _ step: String) throws {
    guard let doc = document.doc, let picture = tsnDocumentPicture(document),
          let landedPixels = stackPixels(landed), let docPixels = stackPixels(picture),
          landed.width == doc.width, landed.height == doc.height,
          picture.width == doc.width, picture.height == doc.height,
          let view = canvas.activeTextView, let manager = view.layoutManager,
          let container = view.textContainer
    else { throw ProbeFailure(description: "\(step) (c) no canvas-sized pictures to compare") }
    let (width, height) = (doc.width, doc.height)
    manager.ensureLayout(for: container)
    let glyphs = manager.boundingRect(
        forGlyphRange: NSRange(location: 0, length: manager.numberOfGlyphs), in: container)
        .offsetBy(dx: view.textContainerOrigin.x, dy: view.textContainerOrigin.y)
    let around = canvas.convert(glyphs, from: view).insetBy(dx: -4, dy: -4)
    let inside = rect.insetBy(dx: 2, dy: 2)
    var differing = 0
    var outside: [String] = []
    var underRect = 0
    for y in 0..<height {
        for x in 0..<width {
            let p = (y * width + x) * 4
            guard landedPixels[p..<(p + 4)] != docPixels[p..<(p + 4)] else { continue }
            differing += 1
            let centre = CGPoint(x: Double(x) + 0.5, y: Double(y) + 0.5)
            if !around.contains(centre), outside.count < 4 { outside.append("(\(x), \(y))") }
            if inside.contains(centre) { underRect += 1 }
        }
    }
    try require(differing > 0 && outside.isEmpty,
                "\(step) (c) the render differs from the document's picture at \(differing) "
                    + "pixels, outside \(around): \(outside)")
    try require(underRect == 0,
                "\(step) (d) the render differs under the rect above at \(underRect) pixels")
}

// MARK: - "text stacked preview new session"

func verifyTextStackedNewSession() throws {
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
            try verifyTextNewSessionRow(name, open)
        } catch {
            failures.append(String(describing: error))
        }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: a new text session (a click and a box drag) under an opaque rect opens at its "
          + "whole-pixel placement and previews in its slot above the active layer at 8, 16 and "
          + "32 bits and in CMYK 8: the editor's glyphs over the document's picture until a render "
          + "lands, then no glyphs over a render that differs only around them and never under the "
          + "rect, equal to the commit; at 8 bits the commit leaves no stack, the slot follows the "
          + "active layer, a proofed keystroke lands the commit's proof, live changes wait, marked "
          + "text and a hidden group keep the editor's glyphs with no render, a group at 0.5 "
          + "Multiply lands the commit, and a cancel drops the stack")
}

private func verifyTextNewSessionRow(
    _ name: String, _ open: () throws -> (ImageDocument, EditorViewController)
) throws {
    let tag = "[text stacked preview new session \(name)]"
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

    // At 100 %: at a zoom whose device pixels do not divide the box (the float row's 1.43 on a 2×
    // backing), AppKit widens a box session's text view to a whole device pixel once it draws, and
    // the commit takes that width; that is the editor's, not the stack's.
    canvas.enclosingScrollView?.magnification = 1
    try require(canvas.magnification == 1, "\(tag) the canvas is at 100 %: \(canvas.magnification)")
    // The Text tool at size 40 in opaque red; an opaque rect below y 40; the Background active.
    controller.selectTool(.text)
    controller.fontSize = 40
    ToolOptionsStore.shared.text.size = 40
    controller.toolOptionsEdited()
    controller.setPaintColor(NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
    let rect = CGRect(x: 0, y: 40, width: width, height: height - 40)
    let shape = try agentOK("add_shape_layer", document, [
        "kind": "rect", "x": 0, "y": 40, "w": Double(width), "h": Double(height - 40),
        "fill": "#2A7F3A",
    ])
    guard let rectIndex = shape["layer"] as? Int, rectIndex == 1 else {
        throw fail("the rect is not layer 1: \(shape)")
    }
    controller.setActiveLayer(0)
    document.undoManager?.removeAllActions()
    guard let base = document.doc else { throw fail("no document under the rect") }
    let click = CGPoint(x: 16.4, y: 8.6)
    let whole = CGPoint(x: 16, y: 9)

    /// Commits the open session: the new text layer 1 under the rect holds `string` in `box` at
    /// `whole`, the stack is gone and `landed` is the committed composite; then it is undone.
    func commitNew(_ step: String, _ landed: CGImage, string: String, box: TextBox) throws {
        try require(canvas.commitTextSession(), "\(tag) \(step) the commit was refused: \(uiAlerts())")
        try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil },
                      seconds: 30)
        let committed = document.doc
        let payload = committed?.textPayload(1)
        let anchor = committed?.describedAnchor(1)
        try require(committed?.layerCount == base.layerCount + 1 && payload?.string == string
                        && payload?.box == box && anchor == whole
                        && committed?.shapePayload(2) != nil && controller.textStack == nil
                        && samePicture(landed, document.previewImage),
                    "\(tag) \(step) the stacked picture is the commit's: layers "
                        + "\(committed?.layerCount ?? 0), string \(payload?.string ?? "-"), box "
                        + "\(payload.map { "\($0.box)" } ?? "-"), anchor "
                        + "\(anchor.map { "\($0)" } ?? "-"), rect above "
                        + "\(committed?.shapePayload(2) != nil), no stack "
                        + "\(controller.textStack == nil), same "
                        + "\(samePicture(landed, document.previewImage))")
        document.undoManager?.undo()
        controller.setActiveLayer(0)
        try require(document.doc === base, "\(tag) \(step) undo puts the document back")
    }

    // (a) A click opens at its whole-pixel placement with a stack above the Background: the
    // document's own picture and no editor glyphs.
    controller.textPressed(.click(click))
    try require(canvas.hasActiveTextSession && canvas.textSessionOrigin == whole
                    && controller.textStack?.slot == .insert(above: 0)
                    && canvas.previewImage == nil && ink() == 0,
                "\(tag) (a) a click at \(click) opens at \(whole) with a stack above the Background "
                    + "and no picture: origin \(canvas.textSessionOrigin.map { "\($0)" } ?? "-"), "
                    + "slot \(controller.textStack.map { "\($0.slot)" } ?? "none"), picture "
                    + "\(canvas.previewImage != nil), ink \(ink())")

    // (b) Typed: the editor's glyphs over the document's own picture at once, then the render.
    try tspTypeAtEnd(canvas, "Wo")
    try require(ink() > 0 && canvas.previewImage == nil,
                "\(tag) (b) typed \"Wo\" shows the editor's glyphs over the document's picture at "
                    + "once: ink \(ink()), picture \(canvas.previewImage != nil)")
    let clicked = try tspLanded(canvas, "\(tag) (b)")
    // (c), (d) Only around the glyphs, never under the rect above.
    try tsnAroundGlyphs(clicked, document, canvas, rect: rect, "\(tag) (b)")
    // (e) The commit is the picture.
    try commitNew("(e)", clicked, string: "Wo", box: .point)

    // (f) A box drag: the same at its whole-pixel placement, for paragraph text.
    controller.textPressed(.box(origin: click, width: 120.5))
    try require(canvas.hasActiveTextSession && canvas.textSessionOrigin == whole
                    && controller.textStack?.slot == .insert(above: 0) && ink() == 0,
                "\(tag) (f) a box drag at \(click) opens at \(whole) with a stack above the "
                    + "Background: origin \(canvas.textSessionOrigin.map { "\($0)" } ?? "-"), slot "
                    + "\(controller.textStack.map { "\($0.slot)" } ?? "none"), ink \(ink())")
    try tspTypeAtEnd(canvas, "Wo Wo")
    try require(ink() > 0 && canvas.previewImage == nil,
                "\(tag) (f) typed \"Wo Wo\" shows the editor's glyphs at once: ink \(ink())")
    let boxed = try tspLanded(canvas, "\(tag) (f)")
    try tsnAroundGlyphs(boxed, document, canvas, rect: rect, "\(tag) (f)")
    try commitNew("(f)", boxed, string: "Wo Wo", box: .width(120.5))
    guard name == "8" else { return }
    try verifyTextNewSessionAtEight(document, controller, tag, base: base, rect: rectIndex,
                                    click: click)
}

/// The 8-bit row's steps (g)–(m), each starting from `base` with the Background active.
private func verifyTextNewSessionAtEight(
    _ document: ImageDocument, _ controller: EditorViewController, _ tag: String,
    base: RasterDocument, rect rectIndex: Int, click: CGPoint
) throws {
    let canvas: ImageCanvasView = controller.canvas
    func fail(_ message: String) -> ProbeFailure { ProbeFailure(description: "\(tag) \(message)") }
    func ink() -> Int { tspInk(canvas) }
    func reservations() -> Int { controller.textStack?.outstandingReservations ?? 0 }
    func settle() throws {
        try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil },
                      seconds: 30)
    }
    func undone(_ step: String, _ steps: Int = 1) throws {
        for _ in 0..<steps { document.undoManager?.undo() }
        controller.setActiveLayer(0)
        try require(document.doc === base, "\(tag) \(step) undo puts the document back")
    }

    // (g) The commit detaches its stack before it publishes: called while the session is still
    // open, as the canvas's `onCommitText` is, it leaves no stack for the publication to rebuild.
    do {
        controller.textPressed(.click(click))
        defer { canvas.cancelTextSession() }
        try tspTypeAtEnd(canvas, "Wo")
        _ = try tspLanded(canvas, "\(tag) (g)")
        guard let payload = canvas.textSessionPayload(), let origin = canvas.textSessionOrigin else {
            throw fail("(g) no session to commit")
        }
        let committed = controller.commitTextLayer(payload, origin: origin, editing: nil)
        let layers = document.doc?.layerCount ?? 0
        let stackLeft = controller.textStack != nil
        canvas.cancelTextSession()
        try settle()
        try require(committed && layers == base.layerCount + 1 && !stackLeft,
                    "\(tag) (g) a commit under the open session leaves no stack: committed "
                        + "\(committed), layers \(layers), stack left \(stackLeft)")
        try undone("(g)")
    }

    // (h) The slot follows the active layer: activated, the rect puts the render above it.
    do {
        controller.textPressed(.click(click))
        defer { canvas.cancelTextSession() }
        try tspTypeAtEnd(canvas, "Wo")
        _ = try tspLanded(canvas, "\(tag) (h)")
        controller.setActiveLayer(rectIndex)
        try tspTypeAtEnd(canvas, "r")
        let reslotted = try tspLanded(canvas, "\(tag) (h)")
        let slot = controller.textStack?.slot
        try require(canvas.commitTextSession(), "\(tag) (h) the commit was refused: \(uiAlerts())")
        try settle()
        let string = document.doc?.textPayload(rectIndex + 1)?.string
        try require(slot == .insert(above: rectIndex) && string == "Wor"
                        && samePicture(reslotted, document.previewImage),
                    "\(tag) (h) the render follows the active rect and is the commit above it: "
                        + "slot \(slot.map { "\($0)" } ?? "none"), string \(string ?? "-"), same "
                        + "\(samePicture(reslotted, document.previewImage))")
        try undone("(h)")
    }

    // (i) Proof Colors: a new session shows the proof; a keystroke lands the commit's proof.
    do {
        let profile = try Data(contentsOf: URL(fileURLWithPath: stackGenericCMYK))
        let setup = ProofSetup(profile: profile, profileName: "Generic CMYK Profile",
                               path: stackGenericCMYK)
        controller.applyProofSetup(setup, proofColors: true, gamutWarning: false)
        defer {
            canvas.cancelTextSession()
            controller.applyProofSetup(setup, proofColors: false, gamutWarning: false)
        }
        try pumpUntil({ canvas.proofImage != nil }, seconds: 10)
        controller.textPressed(.click(click))
        try require(canvas.previewImage == nil && ink() == 0,
                    "\(tag) (i) a proofed new session shows the proof: picture "
                        + "\(canvas.previewImage != nil), ink \(ink())")
        try tspTypeAtEnd(canvas, "Wo")
        let proofed = try tspLanded(canvas, "\(tag) (i)")
        let held = canvas.proofImage
        try require(canvas.commitTextSession(), "\(tag) (i) the commit was refused: \(uiAlerts())")
        do {
            try pumpUntil({
                !BackgroundWork.occupied && document.precisionProjectionTimer == nil
                    && canvas.proofImage != nil && canvas.proofImage !== held
            }, seconds: 30)
        } catch {
            throw fail("(i) the commit's proof never landed")
        }
        try require(samePicture(proofed, canvas.proofImage),
                    "\(tag) (i) the proofed render is the commit's proof")
        try undone("(i)")
    }

    // (j) A live change under the session builds nothing; the settled change lands again.
    do {
        controller.textPressed(.click(click))
        defer { canvas.cancelTextSession() }
        try tspTypeAtEnd(canvas, "Wo")
        _ = try tspLanded(canvas, "\(tag) (j)")
        guard let first = try base.withLayerOpacity(rectIndex, 0.6),
              let second = try base.withLayerOpacity(rectIndex, 0.65) else {
            throw fail("(j) no opacity documents")
        }
        document.beginLiveEdit()
        for live in [first, second] {
            document.updateLiveEdit(live)
            try require(ink() > 0 && canvas.previewImage == nil && reservations() == 0,
                        "\(tag) (j) a live tick draws the glyphs over the live composite and "
                            + "renders nothing: ink \(ink()), picture "
                            + "\(canvas.previewImage != nil), reservations \(reservations())")
        }
        document.endLiveEdit("Layer Opacity", record: [])
        let settled = try tspLanded(canvas, "\(tag) (j)")
        try require(canvas.commitTextSession(), "\(tag) (j) the commit was refused: \(uiAlerts())")
        try settle()
        let opacity = document.doc?.layerInfo(rectIndex + 1)?.opacity ?? -1
        try require(samePicture(settled, document.previewImage) && abs(opacity - 0.65) < 1e-4,
                    "\(tag) (j) the settled render is the committed composite under the rect at "
                        + "0.65: opacity \(opacity)")
        try undone("(j)", 2)
    }

    // (k) An input method's composition keeps the editor's glyphs and renders nothing.
    do {
        controller.textPressed(.click(click))
        defer { canvas.cancelTextSession() }
        try tspTypeAtEnd(canvas, "Wo")
        _ = try tspLanded(canvas, "\(tag) (k)")
        guard let view = canvas.activeTextView else { throw fail("(k) no session") }
        view.setMarkedText("か", selectedRange: NSRange(location: 1, length: 0),
                           replacementRange: NSRange(location: NSNotFound, length: 0))
        controller.pushTextStack()
        func composing() -> Bool {
            ink() > 0 && canvas.previewImage == nil && reservations() == 0
        }
        try require(composing(), "\(tag) (k) marked text shows the editor's glyphs over the "
                    + "document's picture: ink \(ink()), reservations \(reservations())")
        RunLoop.main.run(until: Date().addingTimeInterval(2))
        try require(composing(), "\(tag) (k) marked text still shows the editor's glyphs after 2 s")
        view.unmarkText()
        controller.pushTextStack()
        _ = try tspLanded(canvas, "\(tag) (k)")
    }

    // (l) A new layer in a group at 0.5 Multiply lands the commit inside the group; in the group
    // hidden, the editor's glyphs and no render.
    do {
        let made = try agentOK("new_layer", document, ["name": "Inside"])
        guard let raster = made["layer"] as? Int else { throw fail("(l) no new layer: \(made)") }
        _ = try agentOK("group_layers", document, ["layers": [raster]])
        guard let grouped = document.doc, let child = (0..<grouped.layerCount).first(where: {
            grouped.layerInfo($0)?.name == "Inside"
        }), let group = grouped.layerTree.ancestors(of: child).first else {
            throw fail("(l) the new layer was not grouped")
        }
        _ = try agentOK("set_layer_properties", document,
                        ["index": group, "opacity": 0.5, "blend_mode": "multiply"])
        controller.setActiveLayer(child)
        guard let inGroup = document.doc else { throw fail("(l) no grouped document") }
        do {
            controller.textPressed(.click(click))
            defer { canvas.cancelTextSession() }
            try tspTypeAtEnd(canvas, "Wo")
            let landed = try tspLanded(canvas, "\(tag) (l)")
            try require(canvas.commitTextSession(),
                        "\(tag) (l) the commit was refused: \(uiAlerts())")
            try settle()
            let text = document.activeLayerIndex
            let enclosing = document.doc?.layerTree.ancestors(of: text).count ?? 0
            try require(document.doc?.textPayload(text)?.string == "Wo" && enclosing == 1
                            && samePicture(landed, document.previewImage),
                        "\(tag) (l) the render in the group is the commit: enclosing groups "
                            + "\(enclosing), same \(samePicture(landed, document.previewImage))")
            document.undoManager?.undo()
            controller.setActiveLayer(child)
            try require(document.doc === inGroup, "\(tag) (l) undo puts the document back")
        }
        document.applyEdit("Probe Hide Group", record: .notACommand) {
            try $0.withLayerVisible(group, false)
        }
        controller.setActiveLayer(child)
        controller.textPressed(.click(click))
        defer { canvas.cancelTextSession() }
        try tspTypeAtEnd(canvas, "Wo")
        try require(ink() > 0 && reservations() == 0,
                    "\(tag) (l) a new layer in a hidden group keeps the editor's glyphs: ink "
                        + "\(ink()), reservations \(reservations())")
        RunLoop.main.run(until: Date().addingTimeInterval(2))
        try require(ink() > 0 && reservations() == 0,
                    "\(tag) (l) a new layer in a hidden group still keeps the editor's glyphs "
                        + "after 2 s: ink \(ink()), reservations \(reservations())")
    }

    // (m) A cancel drops the stack and its picture.
    do {
        controller.setActiveLayer(0)
        controller.textPressed(.click(click))
        try tspTypeAtEnd(canvas, "Wo")
        _ = try tspLanded(canvas, "\(tag) (m)")
        let opened = controller.textStack != nil
        canvas.cancelTextSession()
        try require(opened && controller.textStack == nil && canvas.previewImage == nil,
                    "\(tag) (m) a cancel drops the stack: opened \(opened), stack "
                        + "\(controller.textStack != nil), picture \(canvas.previewImage != nil)")
    }
}
