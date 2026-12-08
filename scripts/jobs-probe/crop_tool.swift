import AppKit

// The Crop tool's box after a commit, Ratio and Orientation about the box's centre, the clipped
// straighten preview, the Ruler's Straighten Layer with Crop, and the options bar's tool name:
// "crop commit closes box" (no box after a commit, an Undo or a Redo that changes the canvas size,
// until a press or a box control opens one), "crop ratio centre" (Ratio keeps the box's centre and
// width; a box inside the canvas stays inside it), "crop orientation swap" (`crop.orientation`
// turns a preset tall and back, and a Free box about its centre, fitted at an angle), "crop
// straighten preview clip" (the turned picture draws nothing outside the canvas and the box),
// "ruler straighten crop" (`ruler.crop` straightens and crops to `CropFit`'s box as one step) and
// "options bar title ink" (the tool's name inks inside its label). Each case builds its own
// `fixture()`-style document and restores the crop options it changed; the ruler option is read and
// set only through its own checkbox.

private let cropWidth = 300
private let cropHeight = 200
private var cropCanvas: CGSize { CGSize(width: cropWidth, height: cropHeight) }

/// A `fixture()` document whose every pixel is (0, 255, 0, 255).
private func cropGreenFixture() throws -> ImageDocument {
    var bytes = [UInt8](repeating: 0, count: cropWidth * cropHeight * 4)
    for p in stride(from: 0, to: bytes.count, by: 4) {
        bytes[p + 1] = 255
        bytes[p + 3] = 255
    }
    guard let image = RasterImage.from(rgba: bytes, width: cropWidth, height: cropHeight),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "Green crop fixture allocation")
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

/// Each corner of `rect`, turned by ±`angle` degrees about its centre, lies in
/// [2, W − 2] × [2, H − 2] (`CropFit.margin`): the straightened crop shows no wedge.
private func cropWedgeFree(_ rect: CGRect, angle: Double, canvas: CGSize) -> Bool {
    let centre = CGPoint(x: rect.midX, y: rect.midY)
    let corners = [CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY),
                   CGPoint(x: rect.maxX, y: rect.maxY), CGPoint(x: rect.minX, y: rect.maxY)]
    for sign in [1.0, -1.0] {
        let radians = sign * angle * .pi / 180
        for corner in corners {
            let dx = Double(corner.x - centre.x), dy = Double(corner.y - centre.y)
            let x = Double(centre.x) + dx * cos(radians) - dy * sin(radians)
            let y = Double(centre.y) + dx * sin(radians) + dy * cos(radians)
            if x < 2 - 1e-6 || x > Double(canvas.width) - 2 + 1e-6
                || y < 2 - 1e-6 || y > Double(canvas.height) - 2 + 1e-6 { return false }
        }
    }
    return true
}

private func cropNear(_ a: CGRect, _ b: CGRect, _ tolerance: CGFloat = 0.5) -> Bool {
    abs(a.minX - b.minX) <= tolerance && abs(a.minY - b.minY) <= tolerance
        && abs(a.width - b.width) <= tolerance && abs(a.height - b.height) <= tolerance
}

private func cropDescribe(_ rect: CGRect?) -> String {
    guard let rect else { return "no box" }
    return String(format: "(%.2f, %.2f, %.2f × %.2f)", rect.minX, rect.minY, rect.width, rect.height)
}

private func cropFlatBytes(_ doc: RasterDocument?) throws -> [UInt8] {
    guard let image = doc?.flattened(),
          let bytes = image.withPlateBytes({
              Array(UnsafeBufferPointer(start: $0, count: image.width * image.height * 4))
          }) else { throw ProbeFailure(description: "No byte composite") }
    return bytes
}

/// A built `.leftMouseDown` in `window`, at `point` in `view`'s coordinates.
private func cropClick(_ view: NSView, at point: NSPoint, in window: NSWindow) throws -> NSEvent {
    guard let event = NSEvent.mouseEvent(
        with: .leftMouseDown, location: view.convert(point, to: nil), modifierFlags: [],
        timestamp: 0, windowNumber: window.windowNumber, context: nil, eventNumber: 0,
        clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "No click event")
    }
    return event
}

/// The window at 2600 × 700, so the bar shows every cluster rather than folding one into More,
/// laid out.
private func cropWideBar(_ controller: EditorViewController) throws -> NSWindow {
    guard let window = controller.view.window else { throw ProbeFailure(description: "No window") }
    window.setContentSize(NSSize(width: 2600, height: 700))
    controller.view.layoutSubtreeIfNeeded()
    controller.optionsBar.layoutSubtreeIfNeeded()
    return window
}

// MARK: - crop commit closes box

/// A commit, the Undo and Redo of a size-changing crop and a straighten-only commit leave no box;
/// a press then rubber-bands a fresh one, and the Straighten field opens one. At 16 bits too.
func verifyCropCommitClosesBox() throws {
    let tag = "[crop commit closes box]"
    let saved = ToolOptionsStore.shared.crop
    defer { ToolOptionsStore.shared.crop = saved }
    var options = CropToolOptions()
    options.ratioIndex = 1  // Free
    ToolOptionsStore.shared.crop = options
    let document = try fixture(width: cropWidth, height: cropHeight)
    defer { document.close() }
    let controller = try editor(document)
    controller.selectTool(.crop)
    try require(controller.cropSession != nil, "\(tag) choosing the Crop tool opens a box")
    let box = CGRect(x: 30, y: 20, width: 200, height: 120)
    controller.cropSession?.rect = box
    controller.cropSession?.requested = box
    controller.commitCropSession()
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
    let closed = { (what: String) throws in
        try require(controller.cropSession == nil,
                    "\(tag) \(what) leaves no box: \(cropDescribe(controller.cropSession?.rect))")
        try require(controller.canvas.cropOverlay == nil, "\(tag) \(what) draws no crop overlay")
        try require(controller.currentTool == .crop, "\(tag) the Crop tool stays chosen")
        try require(controller.canvas.acceptsMarginPress,
                    "\(tag) after \(what) a drag from outside the picture can still draw a box")
    }
    try require(document.doc?.width == 200 && document.doc?.height == 120,
                "\(tag) the commit crops to 200 × 120: \(document.doc?.width ?? 0) × "
                + "\(document.doc?.height ?? 0)")
    try closed("the commit")
    document.undoManager?.undo()
    try require(document.doc?.width == cropWidth && document.doc?.height == cropHeight,
                "\(tag) Undo gives back 300 × 200")
    try closed("Undo")
    document.undoManager?.redo()
    try require(document.doc?.width == 200 && document.doc?.height == 120,
                "\(tag) Redo gives back 200 × 120")
    try closed("Redo")

    // A press opens the box and rubber-bands a new one; it never moves the fresh box.
    controller.cropMouseDown(CGPoint(x: 20, y: 20))
    controller.cropMouseDragged(CGPoint(x: 120, y: 80), .control)
    controller.cropMouseUp(CGPoint(x: 120, y: 80))
    try require(cropNear(controller.cropSession?.rect ?? .null,
                         CGRect(x: 20, y: 20, width: 100, height: 60)),
                "\(tag) a drag after the commit draws (20, 20, 100 × 60): "
                + cropDescribe(controller.cropSession?.rect))

    // Straighten only: the whole canvas turned keeps its size, and closes the box too.
    controller.cropStraightenDegrees = 3
    controller.cropSession?.rect = CGRect(x: 0, y: 0, width: 200, height: 120)
    let unturned = document.doc
    controller.commitCropSession()
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
    try require(document.doc !== unturned && document.doc?.width == 200
                && document.doc?.height == 120,
                "\(tag) the straighten-only commit publishes 200 × 120")
    try closed("a straighten-only commit")
    controller.cropStraightenDegrees = 2
    try require(controller.cropSession != nil && controller.cropSession?.angle == 2,
                "\(tag) the Straighten field opens a box at 2°: "
                + "\(String(describing: controller.cropSession?.angle))")

    // 16 bits: the gesture's publication closes the box, and so does the Undo.
    let deep = try precisionFixture(width: 64, height: 48)
    defer { deep.close() }
    let deepController = try editor(deep)
    deepController.selectTool(.crop)
    try require(deepController.cropSession?.precisionGesture != nil,
                "\(tag) the 16-bit box has its preview gesture")
    let deepBox = CGRect(x: 8, y: 6, width: 40, height: 30)
    deepController.cropSession?.rect = deepBox
    deepController.cropSession?.requested = deepBox
    deepController.commitCropSession()
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
    try require(deep.doc?.width == 40 && deep.doc?.height == 30,
                "\(tag) the 16-bit commit crops to 40 × 30: \(deep.doc?.width ?? 0) × "
                + "\(deep.doc?.height ?? 0)")
    try require(deepController.cropSession == nil && deepController.canvas.cropOverlay == nil,
                "\(tag) the 16-bit commit leaves no box: "
                + cropDescribe(deepController.cropSession?.rect))
    deep.undoManager?.undo()
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
    try require(deep.doc?.width == 64 && deep.doc?.height == 48, "\(tag) the 16-bit Undo")
    try require(deepController.cropSession == nil && deepController.canvas.cropOverlay == nil,
                "\(tag) the 16-bit Undo leaves no box: "
                + cropDescribe(deepController.cropSession?.rect))
    print("PASS: \(tag) a commit, Undo, Redo and a straighten-only commit leave no box at 8 and "
          + "16 bits; a press then draws one and the Straighten field opens one")
}

// MARK: - crop ratio centre

/// Ratio re-shapes the box about its centre, keeping its width; a box inside the canvas stays on
/// it and a box past it stays past it.
func verifyCropRatioCentre() throws {
    let tag = "[crop ratio centre]"
    let saved = ToolOptionsStore.shared.crop
    defer { ToolOptionsStore.shared.crop = saved }
    ToolOptionsStore.shared.crop = CropToolOptions()
    let document = try fixture(width: cropWidth, height: cropHeight)
    defer { document.close() }
    let controller = try editor(document)
    let ratio = { (index: Int) in
        ToolOptionsStore.shared.crop.ratioIndex = index
        controller.cropRatioChanged()
    }

    // (a) The fitted Original box at 4°, then 16 : 9.
    controller.selectTool(.crop)
    controller.cropStraightenDegrees = 4
    guard let fitted = controller.cropSession?.rect else {
        throw ProbeFailure(description: "\(tag) no box at 4°")
    }
    ratio(5)
    guard let wide = controller.cropSession?.rect else {
        throw ProbeFailure(description: "\(tag) no box after 16 : 9")
    }
    try require(abs(wide.midX - fitted.midX) <= 0.5 && abs(wide.midY - fitted.midY) <= 0.5,
                "\(tag) (a) 16 : 9 keeps the centre of \(cropDescribe(fitted)): "
                + cropDescribe(wide))
    try require(abs(wide.width - fitted.width) <= 1,
                "\(tag) (a) 16 : 9 keeps the width of \(cropDescribe(fitted)): "
                + cropDescribe(wide))
    // Under 2 px: the fit rounds each edge inward to a whole pixel (`CropFit.fitted`), and the
    // 16 : 9 height of a 266 px width is not whole.
    try require(abs(wide.height - wide.width * 9 / 16) < 2,
                "\(tag) (a) the box is 16 : 9: \(cropDescribe(wide))")
    try require(cropWedgeFree(wide, angle: 4, canvas: cropCanvas),
                "\(tag) (a) the 16 : 9 box is wedge-free at 4°: \(cropDescribe(wide))")

    // (b) The whole canvas at 0°, then 1 : 1: a side past the canvas shrinks the box onto it.
    controller.selectTool(.crop)
    ratio(2)
    try require(cropNear(controller.cropSession?.rect ?? .null,
                         CGRect(x: 50, y: 0, width: 200, height: 200)),
                "\(tag) (b) 1 : 1 on the whole canvas is (50, 0, 200 × 200): "
                + cropDescribe(controller.cropSession?.rect))

    // (c) A box past the canvas keeps its centre and stays past it.
    let past = CGRect(x: -50, y: -20, width: 400, height: 240)
    controller.cropSession?.rect = past
    controller.cropSession?.requested = past
    ratio(5)
    try require(cropNear(controller.cropSession?.rect ?? .null,
                         CGRect(x: -50, y: -12.5, width: 400, height: 225)),
                "\(tag) (c) 16 : 9 on (-50, -20, 400 × 240) is 400 × 225 about (150, 100): "
                + cropDescribe(controller.cropSession?.rect))

    // (d) A box at the top edge moves down the least to stay on the canvas.
    let edge = CGRect(x: 0, y: 0, width: 120, height: 60)
    controller.cropSession?.rect = edge
    controller.cropSession?.requested = edge
    ratio(2)
    try require(cropNear(controller.cropSession?.rect ?? .null,
                         CGRect(x: 0, y: 0, width: 120, height: 120)),
                "\(tag) (d) 1 : 1 on (0, 0, 120 × 60) is (0, 0, 120 × 120): "
                + cropDescribe(controller.cropSession?.rect))
    print("PASS: \(tag) Ratio keeps the centre and width (wedge-free at 4°), shrinks onto the "
          + "canvas, keeps a box past it past it, and moves an edge box the least")
}

// MARK: - crop orientation swap

/// `crop.orientation` turns a preset tall and back (the stored choice survives reselecting the
/// tool), swaps a Free box about its centre, fits the swapped box at an angle so a later angle
/// keeps it tall, and does nothing at 1 : 1.
func verifyCropOrientationSwap() throws {
    let tag = "[crop orientation swap]"
    let saved = ToolOptionsStore.shared.crop
    defer { ToolOptionsStore.shared.crop = saved }
    var options = CropToolOptions()
    options.ratioIndex = 4  // 3 : 2
    ToolOptionsStore.shared.crop = options
    let document = try fixture(width: cropWidth, height: cropHeight)
    defer { document.close() }
    let controller = try editor(document)
    controller.selectTool(.crop)
    let window = try cropWideBar(controller)
    let click = { (index: Int) throws in
        controller.view.layoutSubtreeIfNeeded()
        controller.optionsBar.layoutSubtreeIfNeeded()
        let control = try uiControl(controller.optionsBar, id: "crop.orientation",
                                    as: OptionSegmentedControl.self)
        let cell = control.bounds.width / 2
        control.mouseDown(with: try cropClick(
            control, at: NSPoint(x: cell * (CGFloat(index) + 0.5), y: control.bounds.midY),
            in: window))
    }
    let centred = { (rect: CGRect, tolerance: CGFloat) in
        abs(rect.midX - 150) <= tolerance && abs(rect.midY - 100) <= tolerance
    }

    // 3 : 2 → portrait: 2 : 3 about the centre, on the canvas.
    try click(1)
    guard let tall = controller.cropSession?.rect, let tallRatio = controller.cropSession?.ratio
    else { throw ProbeFailure(description: "\(tag) no box or ratio after Portrait") }
    try require(abs(tallRatio - 2.0 / 3) <= 0.01, "\(tag) Portrait reads 3 : 2 as 2 : 3: \(tallRatio)")
    try require(abs(tall.width / tall.height - 2.0 / 3) <= 0.01 && centred(tall, 0.5)
                && CGRect(origin: .zero, size: cropCanvas).insetBy(dx: -0.5, dy: -0.5)
                    .contains(tall),
                "\(tag) the portrait box is 2 : 3 about (150, 100) on the canvas: "
                + cropDescribe(tall))
    controller.selectTool(.crop)
    try require(abs((controller.cropSession?.ratio ?? 0) - 2.0 / 3) <= 0.01,
                "\(tag) reselecting the tool keeps 2 : 3: "
                + "\(String(describing: controller.cropSession?.ratio))")

    // Portrait → landscape: 3 : 2 again, 200 × 133.3 about the centre of the whole-canvas box.
    try click(0)
    try require(abs((controller.cropSession?.ratio ?? 0) - 1.5) <= 0.01,
                "\(tag) Landscape reads 3 : 2: \(String(describing: controller.cropSession?.ratio))")
    try require(cropNear(controller.cropSession?.rect ?? .null,
                         CGRect(x: 50, y: 100 - 200.0 / 3, width: 200, height: 400.0 / 3)),
                "\(tag) the landscape box is 200 × 133.3 about (150, 100): "
                + cropDescribe(controller.cropSession?.rect))

    // Free at 0°: the box's width and height exchange about its centre.
    ToolOptionsStore.shared.crop.ratioIndex = 1
    controller.cropRatioChanged()
    let free = CGRect(x: 20, y: 40, width: 100, height: 50)
    controller.cropSession?.rect = free
    controller.cropSession?.requested = free
    try click(1)
    try require(cropNear(controller.cropSession?.rect ?? .null,
                         CGRect(x: 45, y: 15, width: 50, height: 100))
                && controller.cropSession?.ratio == nil,
                "\(tag) the Free swap of (20, 40, 100 × 50) is (45, 15, 50 × 100) with no ratio: "
                + cropDescribe(controller.cropSession?.rect))

    // Free at 10°: the swapped box is fitted inside the turned picture, and 11° keeps it tall.
    controller.selectTool(.crop)
    controller.cropStraightenDegrees = 10
    guard let level = controller.cropSession?.rect, level.width > level.height else {
        throw ProbeFailure(description: "\(tag) the fitted Free box at 10° is landscape: "
                           + cropDescribe(controller.cropSession?.rect))
    }
    try click(1)
    for angle in [10.0, 11.0] {
        if angle == 11 { controller.cropStraightenDegrees = 11 }
        guard let turned = controller.cropSession?.rect else {
            throw ProbeFailure(description: "\(tag) no box at \(angle)°")
        }
        try require(turned.height > turned.width && centred(turned, 1)
                    && cropWedgeFree(turned, angle: angle, canvas: cropCanvas),
                    "\(tag) the swapped Free box at \(angle)° is tall, about (150, 100) and "
                    + "wedge-free: \(cropDescribe(turned)) (from \(cropDescribe(level)))")
    }

    // 1 : 1 has no orientation: the click changes nothing.
    ToolOptionsStore.shared.crop.ratioIndex = 2
    controller.cropRatioChanged()
    let square = controller.cropSession?.rect
    let squareRatio = controller.cropSession?.ratio
    let stored = ToolOptionsStore.shared.crop
    try click(1)
    try require(controller.cropSession?.rect == square && controller.cropSession?.ratio == squareRatio
                && ToolOptionsStore.shared.crop == stored,
                "\(tag) at 1 : 1 the click changes nothing: \(cropDescribe(square)) → "
                + cropDescribe(controller.cropSession?.rect))
    print("PASS: \(tag) Orientation turns 3 : 2 tall and back about the centre, swaps a Free box "
          + "at 0° and fitted at 10° and 11°, and does nothing at 1 : 1")
}

// MARK: - crop straighten preview clip

/// The canvas drawn into an sRGB RGBA8 context 60 px larger on every side: premultiplied bytes,
/// row 0 at the top, view point (x, y) at pixel (x + 60, y + 60).
private func cropCanvasRender(_ canvas: ImageCanvasView) throws -> (bytes: [UInt8], width: Int) {
    let width = Int(canvas.bounds.width) + 120
    let height = Int(canvas.bounds.height) + 120
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        throw ProbeFailure(description: "No render context")
    }
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: 1, y: -1)
    context.translateBy(x: 60, y: 60)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    canvas.draw(canvas.bounds)
    NSGraphicsContext.restoreGraphicsState()
    guard let data = context.data else { throw ProbeFailure(description: "No render bytes") }
    let count = width * height * 4
    return (Array(UnsafeBufferPointer(start: data.assumingMemoryBound(to: UInt8.self),
                                      count: count)), width)
}

/// Counts the rendered pixels whose centre satisfies `region` and whose colour `colour` accepts
/// (r, g, b, a).
private func cropCount(_ render: (bytes: [UInt8], width: Int),
                       where region: (CGPoint) -> Bool,
                       _ colour: (UInt8, UInt8, UInt8, UInt8) -> Bool) -> Int {
    var count = 0
    let height = render.bytes.count / (render.width * 4)
    for y in 0..<height {
        for x in 0..<render.width {
            guard region(CGPoint(x: Double(x) - 60 + 0.5, y: Double(y) - 60 + 0.5)) else { continue }
            let p = (y * render.width + x) * 4
            if colour(render.bytes[p], render.bytes[p + 1], render.bytes[p + 2], render.bytes[p + 3]) {
                count += 1
            }
        }
    }
    return count
}

/// The 8-bit straighten preview at 10° draws nothing outside the canvas and the box: a fitted
/// box shows the turned picture undimmed inside it, and a box past the canvas keeps the picture
/// inside it (dimmed past the canvas) with its outline on `cropExtentLayer`.
func verifyCropStraightenPreviewClip() throws {
    let tag = "[crop straighten preview clip]"
    let saved = ToolOptionsStore.shared.crop
    defer { ToolOptionsStore.shared.crop = saved }
    ToolOptionsStore.shared.crop = CropToolOptions()
    let document = try cropGreenFixture()
    defer { document.close() }
    let controller = try editor(document)
    let canvas: ImageCanvasView = controller.canvas
    controller.selectTool(.crop)
    controller.cropStraightenDegrees = 10
    let bounds = canvas.bounds
    // "Green" survives the overlay's 50 % black dim; "bright green" is undimmed.
    let green = { (r: UInt8, g: UInt8, b: UInt8, a: UInt8) in a >= 128 && g >= 90 && r <= 40 && b <= 40 }
    let bright = { (r: UInt8, g: UInt8, b: UInt8, _: UInt8) in g >= 200 && r <= 40 && b <= 40 }

    // (i) The fitted box.
    guard let fitted = controller.cropSession?.rect else {
        throw ProbeFailure(description: "\(tag) no box at 10°")
    }
    let first = try cropCanvasRender(canvas)
    let outside = cropCount(first, where: { !bounds.contains($0) }, green)
    let inside = cropCount(first, where: { fitted.contains($0) }, bright)
    try require(outside == 0, "\(tag) (i) no green outside the canvas: \(outside) pixels")
    try require(inside > 0, "\(tag) (i) the turned picture shows undimmed inside the box")

    // (ii) A box past the canvas.
    let past = CGRect(x: -40, y: -40, width: 380, height: 280)
    controller.cropSession?.rect = past
    controller.cropSession?.requested = past
    controller.cropStraightenDegrees = 10
    try require(controller.cropSession?.rect == past,
                "\(tag) (ii) the box past the canvas is kept: "
                + cropDescribe(controller.cropSession?.rect))
    let second = try cropCanvasRender(canvas)
    let beyond = cropCount(second, where: { !bounds.contains($0) && !past.contains($0) }, green)
    let margin = cropCount(second, where: { !bounds.contains($0) && past.contains($0) }, green)
    try require(beyond == 0, "\(tag) (ii) no green outside the canvas and the box: \(beyond) pixels")
    try require(margin > 0, "\(tag) (ii) the turned picture shows in the box past the canvas")
    guard let extent = canvas.cropExtentLayer, !extent.isHidden, let path = extent.path else {
        throw ProbeFailure(description: "\(tag) (ii) the extended box's outline layer is shown")
    }
    try require(cropNear(path.boundingBox, past),
                "\(tag) (ii) the outline layer draws the box: \(cropDescribe(path.boundingBox))")
    print("PASS: \(tag) at 10° nothing draws outside the canvas and the box; a box past the "
          + "canvas keeps the picture and its outline (\(inside) undimmed, \(margin) dimmed px)")
}

// MARK: - ruler straighten crop

/// `ruler.crop` on: Straighten Layer crops the whole picture to `CropFit`'s box for the line, the
/// `straightenedCrop` at that window, as one step recorded with `crop`; off: the canvas keeps its
/// size and the step has no `crop`.
func verifyRulerStraightenCrop() throws {
    let tag = "[ruler straighten crop]"
    let document = try fixture(width: cropWidth, height: cropHeight)
    defer { document.close() }
    let controller = try editor(document)
    defer { _ = ActionRecorder.shared.stop() }
    controller.selectTool(.ruler)
    let window = try cropWideBar(controller)
    let checkbox = { () throws -> OptionCheckboxControl in
        controller.view.layoutSubtreeIfNeeded()
        controller.optionsBar.layoutSubtreeIfNeeded()
        return try uiControl(controller.optionsBar, id: "ruler.crop", as: OptionCheckboxControl.self)
    }
    let set = { (on: Bool) throws in
        let box = try checkbox()
        if box.isOn != on { box.mouseDown(with: try cropClick(box, at: .zero, in: window)) }
        let now = try checkbox().isOn
        try require(now == on, "\(tag) the Crop checkbox turns \(on ? "on" : "off")")
    }
    let initial = try checkbox().isOn
    defer { try? set(initial) }
    let line = RulerMeasurement(start: CGPoint(x: 20, y: 40), end: CGPoint(x: 280, y: 66))
    let draw = {
        controller.canvas.rulerSession = RulerSession(line: line, canvasSize: cropCanvas)
    }
    guard let angle = line.straightenRotation(), let source = document.doc else {
        throw ProbeFailure(description: "\(tag) the line turns nothing")
    }
    let fit = CropFit.fitted(CGRect(origin: .zero, size: cropCanvas), angle: angle,
                             canvas: cropCanvas)
    let centre = CGPoint(x: fit.midX, y: fit.midY)
    let matrix = CGAffineTransform(translationX: centre.x, y: centre.y)
        .rotated(by: CGFloat(-angle) * .pi / 180)
        .translatedBy(x: -centre.x, y: -centre.y)
    guard let expected = try source.straightenedCrop(
        matrix, sampler: controller.transformSampler, x: Int(fit.minX), y: Int(fit.minY),
        w: Int(fit.width), h: Int(fit.height), described: [])?.document else {
        throw ProbeFailure(description: "\(tag) the expected straightened crop refused")
    }
    try require(cropWedgeFree(fit, angle: angle, canvas: cropCanvas),
                "\(tag) CropFit's box is wedge-free: \(cropDescribe(fit))")

    // Crop on.
    try set(true)
    draw()
    let cropped = try uiRecorded { controller.straightenLayerWithRuler() }
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
    try require(document.doc?.width == Int(fit.width) && document.doc?.height == Int(fit.height),
                "\(tag) the canvas becomes CropFit's \(cropDescribe(fit)): "
                + "\(document.doc?.width ?? 0) × \(document.doc?.height ?? 0)")
    let committed = try cropFlatBytes(document.doc)
    let reference = try cropFlatBytes(expected)
    try require(committed == reference, "\(tag) the pixels are the straightened crop at that window")
    try require(cropped.count == 1 && cropped[0].tool == "straighten_layers"
                && (cropped[0].arguments["crop"] as? Bool) == true,
                "\(tag) one straighten_layers step with crop true: "
                + "\(cropped.map { "\($0.tool) \($0.arguments)" })")
    document.undoManager?.undo()
    try require(document.doc === source && document.undoManager?.canUndo != true,
                "\(tag) one Undo gives back the source, and it was the one step")

    // Crop off.
    try set(false)
    draw()
    let turned = try uiRecorded { controller.straightenLayerWithRuler() }
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
    try require(document.doc !== source && document.doc?.width == cropWidth
                && document.doc?.height == cropHeight,
                "\(tag) with Crop off the layers turn and the canvas keeps 300 × 200")
    try require(turned.count == 1 && turned[0].tool == "straighten_layers"
                && turned[0].arguments["crop"] == nil,
                "\(tag) the step without Crop has no crop: "
                + "\(turned.map { "\($0.tool) \($0.arguments)" })")
    document.undoManager?.undo()
    print("PASS: \(tag) Crop on crops to CropFit's \(Int(fit.width)) × \(Int(fit.height)) box at "
          + "\(String(format: "%.3f", angle))° as one recorded step; off keeps the canvas")
}

// MARK: - options bar title ink

/// `label` drawn by `cacheDisplay` at its current frame: its raw bytes, pixel width and height,
/// bytes per pixel and row, and its last column holding any ink (alpha > 0), -1 for none.
private func titleRender(_ label: NSTextField) throws
    -> (bytes: [UInt8], width: Int, height: Int, pixel: Int, row: Int, lastInk: Int)
{
    guard let rep = label.bitmapImageRepForCachingDisplay(in: label.bounds) else {
        throw ProbeFailure(description: "No cache bitmap for \"\(label.stringValue)\"")
    }
    label.cacheDisplay(in: label.bounds, to: rep)
    guard let data = rep.bitmapData else {
        throw ProbeFailure(description: "No bitmap bytes for \"\(label.stringValue)\"")
    }
    let bytes = Array(UnsafeBufferPointer(start: data, count: rep.bytesPerRow * rep.pixelsHigh))
    var lastInk = -1
    for x in 0..<rep.pixelsWide {
        for y in 0..<rep.pixelsHigh where (rep.colorAt(x: x, y: y)?.alphaComponent ?? 0) > 0 {
            lastInk = x
            break
        }
    }
    return (bytes, rep.pixelsWide, rep.pixelsHigh, rep.bitsPerPixel / 8, rep.bytesPerRow, lastInk)
}

/// The options bar's tool name inks inside its laid-out label: drawn 24 pt wider, its last ink
/// column is inside the laid-out width and every column there matches the laid-out drawing.
func verifyOptionsBarTitleInk() throws {
    let tag = "[options bar title ink]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    _ = try cropWideBar(controller)
    var widths: [String] = []
    for tool in [EditorTool.gradient, .select, .ruler, .colorSampler] {
        controller.selectTool(tool)
        controller.view.layoutSubtreeIfNeeded()
        controller.optionsBar.layoutSubtreeIfNeeded()
        guard let label = uiViews(controller.optionsBar, as: NSTextField.self)
            .first(where: { $0.stringValue == tool.displayName }) else {
            throw ProbeFailure(description: "\(tag) no title label \"\(tool.displayName)\"")
        }
        let laid = label.frame
        let narrow = try titleRender(label)
        label.setFrameSize(NSSize(width: laid.width + 24, height: laid.height))
        let wide = try titleRender(label)
        label.frame = laid
        let scale = CGFloat(narrow.width) / max(laid.width, 1)
        widths.append(String(format: "%@ %.1f pt, ink to %.1f pt", tool.displayName, laid.width,
                             CGFloat(wide.lastInk + 1) / scale))
        try require(wide.lastInk >= 0, "\(tag) \"\(tool.displayName)\" draws ink")
        try require(wide.lastInk < narrow.width,
                    "\(tag) \"\(tool.displayName)\" inks to column \(wide.lastInk) of a "
                    + "\(narrow.width)-pixel label")
        try require(narrow.height == wide.height && narrow.pixel == wide.pixel,
                    "\(tag) \"\(tool.displayName)\" renders the same rows either way")
        for y in 0..<narrow.height {
            let a = y * narrow.row, b = y * wide.row
            let span = narrow.width * narrow.pixel
            guard narrow.bytes[a..<(a + span)] == wide.bytes[b..<(b + span)] else {
                throw ProbeFailure(description: "\(tag) \"\(tool.displayName)\" row \(y) differs "
                    + "inside the laid-out width: the label clips its ink")
            }
        }
    }
    print("INFO: \(tag) " + widths.joined(separator: "; "))
    print("PASS: \(tag) Gradient, Rectangle Select, Ruler and Color Sampler ink inside their labels")
}
