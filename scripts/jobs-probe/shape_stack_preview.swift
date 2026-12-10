import AppKit

// A shape in flight in its place in the stack, and its re-edit box clear of its own paint
// (ArtworkStackPreview.swift, EditorViewController+Shapes.swift, ShapeToolPreview.chromeQuad), run
// off screen:
//
// "shape stacked preview": at 8 and 16 bits, at 32-bit float and in CMYK 8, under a Normal and a
//   Multiply shape, a Rectangle drag by canvas mouse events lands a stacked picture that is the
//   committed composite byte for byte, as a new layer 1; that layer at opacity 0.5 reopens in its
//   place (no picture of its own, the overlay stacked), and a re-box from its drawn R handle lands
//   a stacked picture that is the committed composite again. At 8 bits with Proof Colors on, a drag
//   tick makes no stack and keeps the overlay over the proof, and a reopen shows the unproofed
//   composite, stacked.
// "shape edit chrome": at 100 %, the box line and every handle of a reopened rect (14 px stroke,
//   radius 40) inside, centred and outside, rotated 30°, sheared [1, 3, 0, 1], and of a mitered
//   triangle path shape touch none of the layer's own paint; each drawn handle presses to itself,
//   and the R handle pressed where drawn and dragged 20 px along the box's own x adds exactly 20 to
//   its width. A line's box and handles are its own, on its endpoints.

private let stackGenericCMYK = "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc"

private func stackEvent(
    _ canvas: ImageCanvasView, _ type: NSEvent.EventType, _ point: CGPoint,
    _ flags: NSEvent.ModifierFlags = []
) throws -> NSEvent {
    guard let window = canvas.window, let event = NSEvent.mouseEvent(
        with: type, location: canvas.convert(point, to: nil), modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "no \(type) event at \(point)")
    }
    return event
}

/// `image`'s pixels drawn into one RGBA8 sRGB context of its own size.
private func stackPixels(_ image: CGImage?) -> [UInt8]? {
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
private func samePicture(_ a: CGImage?, _ b: CGImage?) -> Bool {
    guard let a, let b, a.width == b.width, a.height == b.height, let left = stackPixels(a) else {
        return false
    }
    return left == stackPixels(b)
}

/// A fresh fixture converted to CMYK through Image ▸ Mode's commit.
private func stackCmykDocument() throws -> (ImageDocument, EditorViewController) {
    let document = try fixture(width: 160, height: 100)
    let controller = try editor(document)
    controller.commitColorMode(.cmyk, profile: try Data(contentsOf: URL(fileURLWithPath: stackGenericCMYK)),
                               destination: [:], options: CmykConversionOptions(), document: document)
    guard document.doc?.isCmyk == true else {
        document.close()
        throw ProbeFailure(description: "[shape stacked preview cmyk 8] not CMYK")
    }
    return (document, controller)
}

// MARK: - "shape stacked preview"

func verifyShapeStackedPreview() throws {
    let store = ToolOptionsStore.shared
    let saved = store.shape
    defer { store.shape = saved }
    let rows: [(String, () throws -> (ImageDocument, EditorViewController))] = [
        ("8", { let document = try fixture(width: 160, height: 120); return (document, try editor(document)) }),
        ("16", {
            let document = try precisionFixture(width: 160, height: 120)
            return (document, try editor(document))
        }),
        ("32", { let document = try floatFixture(); return (document, try editor(document)) }),
        ("cmyk 8", stackCmykDocument),
    ]
    var failures: [String] = []
    for (name, open) in rows {
        do { try verifyStackedRow(name, open) } catch { failures.append(String(describing: error)) }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: a new shape's drag and a reopened shape's re-box each land a stacked picture equal to "
          + "the committed composite under a Normal and a Multiply layer, at 8, 16 and 32 bits and in "
          + "CMYK 8; under Proof Colors a drag keeps the overlay and a reopen shows the unproofed "
          + "composite")
}

private func verifyStackedRow(_ name: String,
                              _ open: () throws -> (ImageDocument, EditorViewController)) throws {
    let tag = "[shape stacked preview \(name)]"
    let (document, controller) = try open()
    defer {
        controller.cancelShapeEditSession()
        document.close()
    }
    let canvas: ImageCanvasView = controller.canvas
    guard let doc = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
    let (width, height) = (Double(doc.width), Double(doc.height))
    func at(_ x: Double, _ y: Double) -> CGPoint {
        CGPoint(x: (width * x).rounded(), y: (height * y).rounded())
    }
    func box(_ x: Double, _ y: Double, fill: String) -> [String: Any] {
        ["kind": "rect", "x": (width * x).rounded(), "y": (height * y).rounded(),
         "w": (width * 0.4).rounded(), "h": (height * 0.4).rounded(), "fill": fill]
    }
    // Two shapes over the drag area, the upper multiplied; the Background active.
    _ = try agentOK("add_shape_layer", document, box(0.15, 0.15, fill: "#3366CC"))
    let upper = try agentOK("add_shape_layer", document, box(0.35, 0.3, fill: "#CC6633"))
    guard let upperIndex = upper["layer"] as? Int else {
        throw ProbeFailure(description: "\(tag) no upper shape: \(upper)")
    }
    _ = try agentOK("set_layer_properties", document, ["index": upperIndex, "blend_mode": "multiply"])
    controller.setActiveLayer(0)
    controller.selectTool(.shapeRect)
    var options = ShapeToolOptions()
    options.strokeWidth = 2
    options.radius = 3
    ToolOptionsStore.shared.shape = options
    controller.syncCanvasShapeStyle()
    let layers = document.doc?.layerCount ?? 0

    // A new shape's drag: the stacked picture lands under the moving overlay and is the commit.
    let from = at(0.1, 0.1), to = at(0.7, 0.75)
    canvas.mouseDown(with: try stackEvent(canvas, .leftMouseDown, from))
    canvas.mouseDragged(with: try stackEvent(canvas, .leftMouseDragged, to, [.control]))
    try pumpUntil({ canvas.shapePreview?.stacked == true }, seconds: 30)
    guard let dragged = canvas.previewImage else {
        throw ProbeFailure(description: "\(tag) the stacked drag shows no picture")
    }
    canvas.mouseUp(with: try stackEvent(canvas, .leftMouseUp, to, [.control]))
    try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil }, seconds: 30)
    try require(document.doc?.layerCount == layers + 1 && document.activeLayerIndex == 1
                    && document.doc?.shapePayload(1) != nil && controller.shapeStack == nil,
                "\(tag) the drag committed shape layer 1: \(document.doc?.layerCount ?? 0) layers, "
                    + "active \(document.activeLayerIndex): \(uiAlerts())")
    try require(samePicture(dragged, document.previewImage),
                "\(tag) the drag's stacked picture is the committed composite")

    // The reopened layer at opacity 0.5: in its place at once, then re-boxed from its drawn R handle.
    _ = try agentOK("set_layer_properties", document, ["index": 1, "opacity": 0.5])
    controller.editShapeLayer(1)
    guard let session = controller.shapeEditSession, let overlay = canvas.shapeEditOverlay else {
        throw ProbeFailure(description: "\(tag) layer 1 did not reopen")
    }
    try require(canvas.previewImage == nil && overlay.stacked,
                "\(tag) the reopened layer shows in its place: picture \(canvas.previewImage != nil), "
                    + "stacked \(overlay.stacked)")
    let right = ImageCanvasView.transformHandlePoints(
        overlay.chromeQuad(magnification: canvas.magnification))[5]
    controller.shapeEditMouseDown(right)
    controller.shapeEditMouseDragged(CGPoint(x: right.x + 30, y: right.y), [.control])
    controller.shapeEditSession?.drag = nil
    try require(abs((controller.shapeEditSession?.size.width ?? 0) - session.size.width - 30) < 1e-6,
                "\(tag) the R handle added 30 to the width: \(session.size.width) → "
                    + "\(controller.shapeEditSession?.size.width ?? 0)")
    try pumpUntil({ canvas.shapeEditOverlay?.stacked == true }, seconds: 30)
    guard let reboxed = canvas.previewImage else {
        throw ProbeFailure(description: "\(tag) the stacked re-box shows no picture")
    }
    try require(controller.commitShapeEditSession(), "\(tag) the re-box commits: \(uiAlerts())")
    try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil }, seconds: 30)
    try require(controller.shapeStack == nil && samePicture(reboxed, document.previewImage),
                "\(tag) the re-box's stacked picture is the committed composite")
    guard name == "8" else { return }

    // Proof Colors on: a drag keeps the overlay over the proof, and a reopen is unproofed, stacked.
    let profile = try Data(contentsOf: URL(fileURLWithPath: stackGenericCMYK))
    let setup = ProofSetup(profile: profile, profileName: "Generic CMYK Profile", path: stackGenericCMYK)
    controller.applyProofSetup(setup, proofColors: true, gamutWarning: false)
    defer { controller.applyProofSetup(setup, proofColors: false, gamutWarning: false) }
    try pumpUntil({ canvas.proofImage != nil }, seconds: 10)
    controller.selectTool(.shapeRect)
    canvas.mouseDown(with: try stackEvent(canvas, .leftMouseDown, from))
    canvas.mouseDragged(with: try stackEvent(canvas, .leftMouseDragged, to, [.control]))
    let proofed = (stack: controller.shapeStack == nil, picture: canvas.previewImage == nil,
                   stacked: canvas.shapePreview?.stacked)
    // Back to the press: a misclick, so the release commits nothing.
    canvas.mouseDragged(with: try stackEvent(canvas, .leftMouseDragged, from, [.control]))
    canvas.mouseUp(with: try stackEvent(canvas, .leftMouseUp, from, [.control]))
    try require(proofed.stack && proofed.picture && proofed.stacked == false,
                "\(tag) a proofed drag tick keeps the overlay: no stack \(proofed.stack), no picture "
                    + "\(proofed.picture), stacked \(String(describing: proofed.stacked))")
    controller.editShapeLayer(1)
    let reopened = (picture: canvas.previewImage != nil && canvas.previewImage === canvas.image,
                    stacked: canvas.shapeEditOverlay?.stacked == true)
    controller.cancelShapeEditSession()
    try require(reopened.picture && reopened.stacked,
                "\(tag) a proofed reopen shows the unproofed composite, stacked: picture "
                    + "\(reopened.picture), stacked \(reopened.stacked)")
}

// MARK: - "shape edit chrome"

/// How many of layer `index`'s painted pixels (alpha above 0) the chrome drawn on `quad` touches
/// at 100 %: the 3-pt box line and the eight 8-pt handle squares with their 1-pt edge,
/// rasterized antialiased the way the canvas draws them.
private func chromeTouches(_ quad: [CGPoint], layer index: Int, in document: ImageDocument) throws -> Int {
    guard let doc = document.doc, let info = doc.layerInfo(index), let pixels = doc.layerPixels(index),
          pixels.count == info.width * info.height * 4 else {
        throw ProbeFailure(description: "[shape edit chrome] no pixels for layer \(index)")
    }
    let (width, height) = (info.width, info.height)
    var mask = [UInt8](repeating: 0, count: width * height)
    let drawn = mask.withUnsafeMutableBytes { raw -> Bool in
        guard let context = CGContext(
            data: raw.baseAddress, width: width, height: height, bitsPerComponent: 8,
            bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return false }
        // Row 0 is the layer's top row, and the canvas's y runs down.
        context.translateBy(x: 0, y: CGFloat(height))
        context.scaleBy(x: 1, y: -1)
        context.translateBy(x: CGFloat(-info.offsetX), y: CGFloat(-info.offsetY))
        context.setFillColor(gray: 1, alpha: 1)
        context.setStrokeColor(gray: 1, alpha: 1)
        let line = CGMutablePath()
        line.addLines(between: quad)
        line.closeSubpath()
        context.addPath(line)
        context.setLineWidth(3)
        context.setLineJoin(.miter)
        context.setMiterLimit(10)
        context.strokePath()
        context.setLineWidth(1)
        let side = ImageCanvasView.transformHandleSize
        for point in ImageCanvasView.transformHandlePoints(quad) {
            let square = CGRect(x: point.x - side / 2, y: point.y - side / 2, width: side, height: side)
            context.fill(square)
            context.stroke(square)
        }
        return true
    }
    guard drawn else { throw ProbeFailure(description: "[shape edit chrome] no mask context") }
    return mask.indices.filter { mask[$0] > 0 && pixels[$0 * 4 + 3] > 0 }.count
}

func verifyShapeEditChrome() throws {
    let tag = "[shape edit chrome]"
    let store = ToolOptionsStore.shared
    let saved = store.shape
    defer { store.shape = saved }
    let document = try fixture(width: 760, height: 620)
    defer {
        if let controller = try? editor(document) { controller.cancelShapeEditSession() }
        document.close()
    }
    let controller = try editor(document)
    let canvas: ImageCanvasView = controller.canvas
    canvas.enclosingScrollView?.magnification = 1
    try require(canvas.magnification == 1, "\(tag) the canvas is at 100 %: \(canvas.magnification)")
    let turn = Double.pi / 6
    let style: [String: Any] = ["fill": "#3366CC", "stroke": "#000000", "stroke_width": 14]
    let rect = style.merging(["kind": "rect", "x": 200, "y": 160, "w": 240, "h": 160, "radius": 40]) { $1 }
    let shapes: [(String, [String: Any])] = [
        ("inside", rect.merging(["stroke_align": "inside"]) { $1 }),
        ("center", rect.merging(["stroke_align": "center"]) { $1 }),
        ("outside", rect.merging(["stroke_align": "outside"]) { $1 }),
        ("rotated 30°", rect.merging([
            "stroke_align": "center", "transform": [cos(turn), -sin(turn), sin(turn), cos(turn)],
        ]) { $1 }),
        ("sheared", style.merging([
            "kind": "rect", "x": 100, "y": 200, "w": 120, "h": 80, "stroke_align": "center",
            "transform": [1, 3, 0, 1],
        ]) { $1 }),
        // Apex ≈ 30°: its miter tip ≈ 27 px above the apex, past a half-width outset.
        ("triangle", style.merging([
            "kind": "path",
            "subpaths": [["closed": true, "anchors": [[380, 160], [460, 460], [300, 460]]]],
        ]) { $1 }),
    ]
    var wrong: [String] = []
    for (name, arguments) in shapes {
        let made = try agentOK("add_shape_layer", document, arguments)
        guard let index = made["layer"] as? Int else {
            throw ProbeFailure(description: "\(tag) no \(name) shape: \(made)")
        }
        controller.editShapeLayer(index)
        guard let session = controller.shapeEditSession, let overlay = canvas.shapeEditOverlay else {
            throw ProbeFailure(description: "\(tag) the \(name) shape did not reopen")
        }
        let quad = overlay.chromeQuad(magnification: canvas.magnification)
        let touched = try chromeTouches(quad, layer: index, in: document)
        if touched > 0 { wrong.append("\(name): the chrome covers \(touched) painted pixels") }
        let handles = ImageCanvasView.transformHandlePoints(quad)
        for (expected, point) in handles.enumerated() {
            controller.shapeEditMouseDown(point)
            guard case let .handle(hit, _)? = controller.shapeEditSession?.drag, hit == expected else {
                wrong.append("\(name): handle \(expected) drawn at \(point) presses to "
                             + "\(String(describing: controller.shapeEditSession?.drag))")
                break
            }
            controller.shapeEditSession?.drag = nil
        }
        if controller.shapeEditSession == nil { controller.editShapeLayer(index) }
        // R pressed where it is drawn and dragged 20 px along the box's own x.
        let map = session.placement
        controller.shapeEditMouseDown(handles[5])
        controller.shapeEditMouseDragged(
            CGPoint(x: handles[5].x + 20 * map.a, y: handles[5].y + 20 * map.b), [.control])
        let grown = controller.shapeEditSession?.size.width ?? 0
        if abs(grown - session.size.width - 20) > 1e-6 {
            wrong.append("\(name): R dragged 20 px made the width \(session.size.width) → \(grown)")
        }
        controller.cancelShapeEditSession()
    }

    // A line's box and handles are its own: TL and BR on its endpoints.
    let line = try agentOK("add_shape_layer", document, [
        "kind": "line", "x": 100, "y": 480, "w": 300, "h": 100, "stroke": "#000000", "stroke_width": 14,
    ])
    guard let lineIndex = line["layer"] as? Int else {
        throw ProbeFailure(description: "\(tag) no line: \(line)")
    }
    controller.editShapeLayer(lineIndex)
    guard let session = controller.shapeEditSession, let overlay = canvas.shapeEditOverlay else {
        throw ProbeFailure(description: "\(tag) the line did not reopen")
    }
    let quad = overlay.chromeQuad(magnification: canvas.magnification)
    let handles = ImageCanvasView.transformHandlePoints(quad)
    let end = CGPoint(x: session.anchor.x + session.size.width, y: session.anchor.y + session.size.height)
    if quad != session.quad || handles[0] != session.anchor || handles[2] != end {
        wrong.append("the line's chrome \(quad) is not its box \(session.quad) with TL \(session.anchor) "
                     + "and BR \(end)")
    }
    controller.cancelShapeEditSession()
    try require(wrong.isEmpty, "\(tag) \(wrong.joined(separator: "; "))")
    print("PASS: \(tag) the box and handles of inside, centred, outside, rotated, sheared and mitered "
          + "shapes clear the layer's paint, each handle is hit where drawn, R adds exactly what it "
          + "is dragged, and a line's handles sit on its endpoints")
}
