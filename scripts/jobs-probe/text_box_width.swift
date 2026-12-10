import AppKit

// A box text session keeps its declared width at a fractional zoom (ImageCanvasView+TextSession's
// `TextSessionHostView.boxWidth`), run off screen:
//
// "text box width at a fractional zoom": at 8 bits and at 32-bit float (the fixture resized to
//   160 × 120), at a zoom of 43/30 where 120.5 image px is not a whole number of device pixels, a
//   Text-tool box 120.5 wide at (16.4, 8.6) typed "Wo Wo" keeps a 120.5 box and text container
//   after 2 s of run loop, whatever width AppKit gives the text view's frame; its commit's layer
//   stores a 120.5 box; reopened and committed unchanged after 2 s, the box is still 120.5 and the
//   commit leaves the same document, no undo step and a clean file.

// MARK: - "text box width at a fractional zoom"

func verifyTextBoxWidth() throws {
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
        ("32", {
            let document = try floatFixture()
            let controller = try editor(document)
            _ = try agentOK("image_size", document, ["width": 160, "height": 120])
            document.undoManager?.removeAllActions()
            return (document, controller)
        }),
    ]
    var failures: [String] = []
    for (name, open) in rows {
        do {
            try verifyTextBoxWidthRow(name, open)
        } catch {
            failures.append(String(describing: error))
        }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: a Text-tool box 120.5 wide at a zoom of 43/30 keeps a 120.5 box and text "
          + "container after 2 s at 8 and 32 bits, commits a 120.5 box, and reopened and "
          + "committed unchanged keeps the same document with no undo step and a clean file")
}

private func verifyTextBoxWidthRow(
    _ name: String, _ open: () throws -> (ImageDocument, EditorViewController)
) throws {
    let tag = "[text box width at a fractional zoom \(name)]"
    let (document, controller) = try open()
    let canvas: ImageCanvasView = controller.canvas
    defer {
        canvas.cancelTextSession()
        document.close()
    }
    func fail(_ message: String) -> ProbeFailure { ProbeFailure(description: "\(tag) \(message)") }
    func settle() throws {
        try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil },
                      seconds: 30)
    }
    let declared: CGFloat = 120.5

    // A zoom whose device pixels do not divide the box: otherwise the case proves nothing.
    let zoom: CGFloat = 43.0 / 30.0
    canvas.enclosingScrollView?.magnification = zoom
    guard let window = canvas.window else { throw fail("no window") }
    let device = declared * canvas.magnification * window.backingScaleFactor
    try require(abs(canvas.magnification - zoom) < 1e-6
                    && abs(device - device.rounded()) > 1e-6,
                "\(tag) the canvas is at 43/30 and the box is not whole device pixels: zoom "
                    + "\(canvas.magnification), backing \(window.backingScaleFactor), device "
                    + "\(device)")

    /// (a) The open session's payload box and its text container are the declared width.
    func requireDeclaredBox(_ step: String) throws {
        guard let view = canvas.activeTextView, let payload = canvas.textSessionPayload() else {
            throw fail("\(step) no session")
        }
        let container = view.textContainer?.size.width ?? -1
        try require(payload.box == .width(Double(declared)) && container == declared,
                    "\(tag) \(step) the session keeps its \(declared) box after 2 s: box "
                        + "\(payload.box), container \(container), frame \(view.frame.width)")
    }

    controller.selectTool(.text)
    controller.textPressed(.box(origin: CGPoint(x: 16.4, y: 8.6), width: declared))
    try require(canvas.hasActiveTextSession, "\(tag) the box press opened no session")
    try tspTypeAtEnd(canvas, "Wo Wo")
    RunLoop.main.run(until: Date().addingTimeInterval(2))
    try requireDeclaredBox("(a)")

    // (b) The commit stores the declared box.
    guard let base = document.doc else { throw fail("no document") }
    try require(canvas.commitTextSession(), "\(tag) (b) the commit was refused: \(uiAlerts())")
    try settle()
    guard let committed = document.doc,
          let layer = (0..<committed.layerCount).first(where: { committed.textPayload($0) != nil })
    else { throw fail("(b) no text layer after the commit") }
    let box = committed.textPayload(layer)?.box
    try require(committed.layerCount == base.layerCount + 1 && box == .width(Double(declared)),
                "\(tag) (b) the commit stores a \(declared) box: layers \(committed.layerCount), "
                    + "box \(box.map { "\($0)" } ?? "-")")

    // (c) Reopened and committed unchanged: the same box, the same document, no edit.
    document.updateChangeCount(.changeCleared)
    document.undoManager?.removeAllActions()
    controller.openTextSession(layer: layer, selectAll: false)
    try require(canvas.hasActiveTextSession, "\(tag) (c) the layer did not reopen")
    RunLoop.main.run(until: Date().addingTimeInterval(2))
    try requireDeclaredBox("(c)")
    try require(canvas.commitTextSession(), "\(tag) (c) the commit was refused: \(uiAlerts())")
    try settle()
    let canUndo = document.undoManager?.canUndo ?? true
    try require(document.doc === committed && !canUndo && !document.isDocumentEdited,
                "\(tag) (c) an unchanged reopen commits nothing: same document "
                    + "\(document.doc === committed), can undo \(canUndo), edited "
                    + "\(document.isDocumentEdited)")
}
