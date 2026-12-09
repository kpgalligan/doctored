import AppKit

// What the retouching tools say about themselves: "output option labels" (the output pop-up reads
// Output), "clone source hint" (the status bar's way to set a source) and "source overlay
// opacity" (the strength of the source shown inside the brush). Mouse events are synthesized and
// sent straight to the canvas, never through the window server, and every case puts back the tool
// options it changes.

/// A press and release at canvas point `point` with `flags` down, sent straight to `canvas`.
private func retouchClick(_ canvas: ImageCanvasView, _ point: CGPoint,
                          _ flags: NSEvent.ModifierFlags = []) throws {
    for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        guard let window = canvas.window, let event = NSEvent.mouseEvent(
            with: type, location: canvas.convert(point, to: nil), modifierFlags: flags,
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
            throw ProbeFailure(description: "could not create a \(type) event at \(point)")
        }
        if type == .leftMouseDown { canvas.mouseDown(with: event) } else { canvas.mouseUp(with: event) }
    }
}

// MARK: - "output option labels"

/// The options bar labels the output pop-up of Remove, the Clone Stamp and the two healing
/// brushes OUTPUT, never TO, and the More panel Output; at a 1280 pt window the longer label
/// still leaves Remove's ✓ and ✕ in the bar.
func verifyOutputOptionLabels() throws {
    let tag = "[output option labels]"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    controller.view.window?.setContentSize(NSSize(width: 1280, height: 800))
    var failures: [String] = []
    for tool in [EditorTool.remove, .clone, .heal, .spotHeal] {
        controller.selectTool(tool)
        controller.view.layoutSubtreeIfNeeded()
        controller.optionsBar.layoutSubtreeIfNeeded()
        let labels = uiViews(controller.optionsBar, as: NSTextField.self).map(\.stringValue)
        if !labels.contains("OUTPUT") || labels.contains("TO") {
            failures.append("\(tool)'s bar labels are \(labels)")
        }
        if tool == .remove {
            for id in ["remove.apply", "remove.cancel"]
            where try uiControl(controller.optionsBar, id: id, as: NSView.self).isHidden {
                failures.append("\(id) folded into More at a \(controller.optionsBar.frame.width) pt bar")
            }
        } else {
            let output = controller.paintClusters(tool).flatMap(\.descriptors).first { $0.id == "paint.output" }
            if output?.overflowLabel != "Output" {
                failures.append("\(tool)'s More row reads \(output?.overflowLabel ?? "nothing")")
            }
        }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) Remove, the Clone Stamp and the healing brushes label the pop-up OUTPUT in the "
        + "bar and Output in More; Remove's ✓ and ✕ stay in the bar at a 1280 pt window")
}

// MARK: - "clone source hint"

/// The status bar's tool segment says how to set a source while the Clone Stamp or the Healing
/// Brush has none. The expected strings are literals.
func verifyCloneSourceHint() throws {
    let tag = "[clone source hint]"
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    let canvas = controller.canvas
    let segment = try uiControl(controller.view, id: "status-tool", as: StatusSegment.self)
    let hinted = [(EditorTool.clone, "Clone Stamp (S) · Option-click to set the source"),
                  (.heal, "Healing Brush (J) · Option-click to set the source")]
    let plain = [(EditorTool.clone, "Clone Stamp (S)"), (.heal, "Healing Brush (J)")]
    var failures: [String] = []
    func reads(_ rows: [(EditorTool, String)], _ when: String) {
        for (tool, text) in rows {
            controller.selectTool(tool)
            if segment.text != text { failures.append("\(when), \(tool) reads \"\(segment.text)\"") }
        }
    }
    reads(hinted, "with no source")
    reads([(.spotHeal, "Spot Healing Brush (J)")], "with no source")

    // A plain press with no source starts no stroke and leaves the hint.
    let base = document.doc
    for tool in [EditorTool.clone, .heal] {
        controller.selectTool(tool)
        try retouchClick(canvas, CGPoint(x: 200, y: 150))
        if document.isLiveEditing || DocumentJobs.active != nil || document.doc !== base
            || document.undoManager?.canUndo == true || canvas.cloneSource != nil {
            failures.append("a press with no source changed something under \(tool)")
        }
    }
    reads(hinted, "after a press with no source")

    // Quick Mask has no source to set.
    controller.selectTool(.clone)
    controller.toggleQuickMask(nil)
    if segment.text.contains("Option-click") { failures.append("in Quick Mask it reads \"\(segment.text)\"") }
    controller.toggleQuickMask(nil)

    // Each tool's Option-click sets the one source both use; a canvas resize clears it.
    for (tool, hint) in hinted {
        controller.selectTool(tool)
        if segment.text != hint { failures.append("before its Option-click \(tool) reads \"\(segment.text)\"") }
        try retouchClick(canvas, CGPoint(x: 120, y: 90), .option)
        let set = segment.text
        if set.contains("Option-click") { failures.append("after its Option-click \(tool) reads \"\(set)\"") }
        reads(plain, "with a source set by \(tool)")
        reads([(.spotHeal, "Spot Healing Brush (J)")], "with a source")
        controller.selectTool(tool)
        withUndoGroup(document.undoManager) {
            document.applyEdit("Canvas Size", record: .notACommand, changesCanvasGeometry: true) {
                try $0.canvasResized(w: $0.width + 10, h: $0.height, originX: 0, originY: 0)
            }
        }
        if segment.text != hint { failures.append("after a resize \(tool) reads \"\(segment.text)\"") }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) with no source the Clone Stamp and the Healing Brush read \"Option-click to set "
        + "the source\" and a press starts no stroke; an Option-click with either removes the hint for "
        + "both, a canvas resize brings it back, and Spot Healing and Quick Mask never show it")
}

// MARK: - "source overlay opacity"

/// A document whose left half is one flat colour and whose right half another.
private func twoColourFixture() throws -> ImageDocument {
    let width = 400, height = 300
    var bytes = [UInt8](repeating: 255, count: width * height * 4)
    for y in 0..<height {
        for x in 0..<width {
            let colour: [UInt8] = x < width / 2 ? [200, 60, 40] : [40, 90, 180]
            for c in 0..<3 { bytes[(y * width + x) * 4 + c] = colour[c] }
        }
    }
    let document = try fixture(width: width, height: height)
    guard let image = RasterImage.from(rgba: bytes, width: width, height: height) else {
        throw ProbeFailure(description: "Two-colour fixture")
    }
    withUndoGroup(document.undoManager) {
        document.applyEdit("Two Colours", record: .notACommand) { _ in RasterDocument.from(image: image) }
    }
    return document
}

/// `canvas` drawn by `cacheDisplay`, read at `points`: each one's red, green and blue, 0…255.
private func drawnColours(_ canvas: ImageCanvasView, _ points: [CGPoint]) throws -> [[Double]] {
    guard let rep = canvas.bitmapImageRepForCachingDisplay(in: canvas.bounds) else {
        throw ProbeFailure(description: "No canvas bitmap")
    }
    canvas.cacheDisplay(in: canvas.bounds, to: rep)
    let scale = CGFloat(rep.pixelsWide) / canvas.bounds.width
    return try points.map { point in
        guard let colour = rep.colorAt(x: Int(point.x * scale), y: Int(point.y * scale)) else {
            throw ProbeFailure(description: "No drawn colour at \(point)")
        }
        return [colour.redComponent, colour.greenComponent, colour.blueComponent].map { Double($0) * 255 }
    }
}

/// The source shown inside the brush is drawn at the tool's Overlay opacity: with the source on one
/// flat colour and the brush on another, its centre is midway between them when the option is
/// unset, and the source's own colour at 100 %. The two colours are read from the same drawing.
func verifySourceOverlayOpacity() throws {
    let tag = "[source overlay opacity]"
    let store = ToolOptionsStore.shared
    let saved = (store.clone, store.heal)
    defer { (store.clone, store.heal) = saved }
    let document = try twoColourFixture()
    defer { document.close() }
    let controller = try editor(document)
    let canvas = controller.canvas
    let brush = CGPoint(x: 300, y: 150)
    // Each colour away from the source's marker and the brush.
    let sourceColour = CGPoint(x: 40, y: 260), brushColour = CGPoint(x: 380, y: 20)
    var failures: [String] = []
    for tool in [EditorTool.clone, .heal] {
        var options = PaintToolOptions()
        options.size = 80
        options.tipVersion = 1
        store.setPaintOptions(options, for: tool)
        controller.selectTool(tool)
        controller.syncCanvasPaintState()
        try retouchClick(canvas, CGPoint(x: 100, y: 150), .option)
        guard let opacity = controller.paintClusters(tool).flatMap(\.descriptors)
                .first(where: { $0.id == "paint.sourceOverlayOpacity" }),
              case let .field(_, unit, _, low, high, _, read, write, _) = opacity.kind else {
            failures.append("\(tool) has no Overlay opacity field")
            continue
        }
        if read() != 50 || unit != "%" || low != 10 || high != 100 || !opacity.isEnabled() {
            failures.append("\(tool)'s unset field reads \(read())\(unit), \(low)…\(high)")
        }
        for percent in [nil, 100.0, 50] {
            if let percent { write(percent) }
            canvas.setHoverPoint(brush)
            let drawn = try drawnColours(canvas, [sourceColour, brushColour, brush])
            let share = (percent ?? 50) / 100
            let wanted = zip(drawn[0], drawn[1]).map { $0 * share + $1 * (1 - share) }
            if zip(drawn[2], wanted).contains(where: { abs($0 - $1) > 3 }) {
                failures.append("\(tool) at \(percent.map { "\(Int($0)) %" } ?? "unset") draws \(drawn[2]), "
                    + "not \(wanted), between the source \(drawn[0]) and the picture \(drawn[1])")
            }
        }
        options.sourceOverlay = false
        store.setPaintOptions(options, for: tool)
        if opacity.isEnabled() { failures.append("\(tool)'s field is enabled with Source overlay off") }
    }
    for (percent, alpha) in [(1.0, 0.1), (500, 1)] {
        store.clone.sourceOverlayOpacity = percent
        if EditorViewController.sourceOverlayAlpha(for: .clone) != CGFloat(alpha) {
            failures.append("a stored \(percent) % draws at \(EditorViewController.sourceOverlayAlpha(for: .clone))")
        }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) the Clone Stamp and the Healing Brush draw the source at half strength when the "
        + "option is unset and at full strength at 100 %; the field is 10…100 %, reads 50 % when unset "
        + "and is disabled with Source overlay off")
}
