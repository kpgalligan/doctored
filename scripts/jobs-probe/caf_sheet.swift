import AppKit

// Edit ▸ Content-Aware Fill…'s sheet through its own controls (`caf.*`), on a 1200 x 1000 ramp
// with a 100 x 100 red square at (1050, 50) that is the selection: "caf sheet fit" (one height of
// at most 668 pt, a one-line hint, a status line that holds a long refusal whole), "caf sheet
// focus" (the preview has the keyboard at open; Ignore adjustment layers is enabled only for All
// Layers), "caf preview centre" (100% opens on the selection's bounds, a mask with no outline
// included), "caf preview pan" (Space-drag and scroll pan at 100%, with the preview or Radius
// focused, and paint nothing) and "caf sheet new layer active" (Output New Layer's layer becomes
// the one selected layer, through Undo and Redo). Each case opens its own sheet on its own fixture
// and closes both before it returns. Mouse and scroll events go to the preview's own methods; key
// events go through `NSApp.sendEvent`, so the sheet's local monitors see them; nothing is posted.

private let cafWidth = 1200
private let cafHeight = 1000
private let cafSquare = CGRect(x: 1050, y: 50, width: 100, height: 100)
/// `doc_inpaint::plan_cap_message`'s Fill arm for 95 of 80 megapixels: a long refusal the status
/// line must hold whole.
private let cafLongRefusal = "the separate parts of the selection span 95 megapixels of working "
    + "area between them, with the sampling ring already as narrow as it goes; content-aware fill "
    + "works over at most 80 megapixels in one call. Each part needs buffers over its whole "
    + "bounding box, so fill fewer parts at a time, or shorter ones — thinning the selection will "
    + "not help."

/// 1200 x 1000: R = x·200/1199, G = 128, B = y·200/999, with x 1050..<1150 × y 50..<150 pure
/// red; `fixture()`'s window setup.
private func cafDocument() throws -> ImageDocument {
    var bytes = [UInt8](repeating: 255, count: cafWidth * cafHeight * 4)
    for y in 0..<cafHeight {
        for x in 0..<cafWidth {
            let p = (y * cafWidth + x) * 4
            let red = (1050..<1150).contains(x) && (50..<150).contains(y)
            bytes[p] = red ? 255 : UInt8(x * 200 / 1199)
            bytes[p + 1] = red ? 0 : 128
            bytes[p + 2] = red ? 0 : UInt8(y * 200 / 999)
        }
    }
    guard let image = RasterImage.from(rgba: bytes, width: cafWidth, height: cafHeight),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "Content-aware fill sheet fixture allocation")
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

/// Replaces the selection with `shape` on the fixture's canvas.
private func cafSelect(_ document: ImageDocument, _ shape: CanvasSelection.Shape) throws {
    guard let selection = CanvasSelection(shape: shape, canvasWidth: cafWidth,
                                          canvasHeight: cafHeight) else {
        throw ProbeFailure(description: "Content-aware fill sheet selection")
    }
    document.setCanvasSelection(selection)
    document.undoManager?.removeAllActions()
}

/// Opens the sheet over `shape` on a new fixture with the sheet's options at Ring 48, Seed 0 and
/// `sample`, waits until it is visible (and its first candidate is ready when `ready`), runs
/// `body`, then presses Cancel, closes the fixture and restores the options.
private func cafSheet(_ tag: String, sample: RetouchSampling = .current,
                      shape: CanvasSelection.Shape = .rect(cafSquare), ready: Bool,
                      _ body: (ContentAwareFillSheetController, ImageDocument,
                               EditorViewController) throws -> Void) throws {
    let saved = ToolOptionsStore.shared.contentAwareFill
    ToolOptionsStore.shared.contentAwareFill = ContentAwareFillOptions(
        ring: 48, sample: sample, ignoreAdjustments: false, seed: 0)
    defer { ToolOptionsStore.shared.contentAwareFill = saved }
    let document = try cafDocument()
    defer { document.close() }
    let controller = try editor(document)
    try cafSelect(document, shape)
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    controller.contentAwareFill(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? ContentAwareFillSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no fill sheet") }
    defer { cafClose(sheet) }
    if ready { try cafReady(sheet, "\(tag) the first candidate") }
    try body(sheet, document, controller)
}

/// Presses the sheet's Cancel and waits for it to close and its worker to drain. Run from a
/// `defer`, so it never throws; a sheet already closed is left alone.
private func cafClose(_ sheet: ContentAwareFillSheetController) {
    if sheet.view.window?.isVisible == true,
       let cancel = try? uiControl(sheet.view, id: "caf.cancel", as: NSButton.self) {
        try? uiSend(cancel, "Cancel")
        try? pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
    }
    try? pumpUntil({ !BackgroundWork.occupied && !ContentAwareFillReview.isRunning }, seconds: 30)
}

/// Waits for the sheet's candidate, pressing Prepare Final Result first when none is on its way.
private func cafReady(_ sheet: ContentAwareFillSheetController, _ what: String) throws {
    let review = try fillReview(sheet)
    if !["ready", "running"].contains(review.state) {
        try uiSend(try uiControl(sheet.view, id: "caf.prepare", as: NSButton.self), "\(what) Prepare")
    }
    try? pumpUntil({ ["ready", "failed", "cancelled"].contains(review.state) }, seconds: 30)
    try require(review.state == "ready", "\(what): the candidate is ready: \(review.state) "
                + "\"\(review.message)\"")
}

/// Selects `segment` of the segmented control `id` and sends its action.
private func cafSegment(_ sheet: ContentAwareFillSheetController, _ id: String, _ segment: Int,
                        _ tag: String) throws {
    let control = try uiControl(sheet.view, id: id, as: NSSegmentedControl.self)
    control.selectedSegment = segment
    try uiSend(control, "\(tag) \(id) segment \(segment)")
}

/// Pumps the run loop for `seconds`.
private func cafPump(_ seconds: Double) {
    let end = Date().addingTimeInterval(seconds)
    while Date() < end { RunLoop.main.run(until: min(end, Date().addingTimeInterval(0.01))) }
}

/// The sRGB colour at the centre of the preview's own drawing.
private func cafCentre(_ preview: NSView) throws -> [CGFloat] {
    preview.layoutSubtreeIfNeeded()
    guard let bitmap = preview.bitmapImageRepForCachingDisplay(in: preview.bounds) else {
        throw ProbeFailure(description: "no bitmap of the preview")
    }
    preview.cacheDisplay(in: preview.bounds, to: bitmap)
    guard let colour = bitmap.colorAt(x: bitmap.pixelsWide / 2, y: bitmap.pixelsHigh / 2)?
            .usingColorSpace(.sRGB) else {
        throw ProbeFailure(description: "no colour at the preview's centre")
    }
    return [colour.redComponent, colour.greenComponent, colour.blueComponent]
}

private func cafText(_ colour: [CGFloat]) -> String {
    "(" + colour.map { String(format: "%.3f", $0) }.joined(separator: ", ") + ")"
}

/// At least 0.05 apart in one channel.
private func cafMoved(_ before: [CGFloat], _ after: [CGFloat]) -> Bool {
    zip(before, after).contains { abs($0 - $1) >= 0.05 }
}

/// One built mouse event of `type` at `point` (view coordinates), handed to the view's own method.
private func cafMouse(_ view: NSView, _ type: NSEvent.EventType, _ point: CGPoint) throws {
    guard let window = view.window,
          let event = NSEvent.mouseEvent(
            with: type, location: view.convert(point, to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 0, clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "no mouse event")
    }
    if type == .leftMouseDown {
        view.mouseDown(with: event)
    } else if type == .leftMouseDragged {
        view.mouseDragged(with: event)
    } else {
        view.mouseUp(with: event)
    }
}

/// A press at the preview's centre, a drag `dx` pt right and the release there.
private func cafDrag(_ preview: NSView, dx: CGFloat) throws {
    let start = CGPoint(x: preview.bounds.midX, y: preview.bounds.midY)
    let end = CGPoint(x: start.x + dx, y: start.y)
    try cafMouse(preview, .leftMouseDown, start)
    try cafMouse(preview, .leftMouseDragged, end)
    try cafMouse(preview, .leftMouseUp, end)
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
}

/// A Space key event of `type` built for the sheet's window, sent through `NSApp.sendEvent` (so
/// local monitors run, as for a real key), then one pump.
private func cafSpace(_ sheet: ContentAwareFillSheetController, _ type: NSEvent.EventType) throws {
    guard let window = sheet.view.window,
          let event = NSEvent.keyEvent(
            with: type, location: .zero, modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: " ", charactersIgnoringModifiers: " ", isARepeat: false,
            keyCode: 49) else {
        throw ProbeFailure(description: "no Space event")
    }
    NSApp.sendEvent(event)
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
}

/// A two-axis pixel-unit scroll of `dx` on the second (horizontal) wheel, handed to the preview.
private func cafScroll(_ preview: NSView, dx: Int32) throws {
    guard let scroll = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
                               wheel1: 0, wheel2: dx, wheel3: 0),
          let event = NSEvent(cgEvent: scroll) else {
        throw ProbeFailure(description: "no scroll event")
    }
    preview.scrollWheel(with: event)
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
}

/// "caf sheet fit": `view.fittingSize`'s height at open and once the candidate is ready, then with
/// the status line holding `cafLongRefusal`, at most 668 pt and within 0.5 pt of each other, the
/// window's frame height unmoved; the refusal fits the status line's height; the hint is one line.
func verifyCafSheetFit() throws {
    let tag = "[caf sheet fit]"
    try cafSheet(tag, ready: false) { sheet, _, _ in
        var heights: [CGFloat] = []
        var frames: [CGFloat] = []
        func record() {
            RunLoop.main.run(until: Date().addingTimeInterval(0.1))
            sheet.view.window?.layoutIfNeeded()
            heights.append(sheet.view.fittingSize.height)
            frames.append(sheet.view.window?.frame.height ?? 0)
        }
        record()
        try cafReady(sheet, tag)
        record()
        func listed(_ values: [CGFloat]) -> String {
            values.map { String(format: "%.1f", $0) }.joined(separator: "/")
        }
        // Required before the status line is looked up by identifier, so a sheet without one
        // fails on its height first.
        try require(heights.allSatisfy { $0 <= 668 },
                    "\(tag) the sheet is at most 668 pt tall at open and when ready: "
                    + listed(heights))
        let status = try uiControl(sheet.view, id: "caf.status", as: NSTextField.self)
        status.stringValue = cafLongRefusal
        record()
        print("INFO \(tag) heights open/ready/long refusal \(listed(heights)); window frame "
              + "heights \(listed(frames))")
        var problems: [String] = []
        if let tallest = heights.max(), tallest > 668 {
            problems.append("the sheet is \(String(format: "%.1f", tallest)) pt tall")
        }
        if (heights.max() ?? 0) - (heights.min() ?? 0) > 0.5 {
            problems.append("its height moves: \(listed(heights))")
        }
        if (frames.max() ?? 0) - (frames.min() ?? 0) > 0.5 {
            problems.append("its window's height moves: \(listed(frames))")
        }
        sheet.view.layoutSubtreeIfNeeded()
        let bounds = NSRect(x: 0, y: 0, width: status.frame.width, height: 10_000)
        let needed = status.cell?.cellSize(forBounds: bounds).height ?? .infinity
        print("INFO \(tag) the long refusal needs \(String(format: "%.1f", needed)) pt of the "
              + "status line's \(String(format: "%.1f", status.frame.height)) pt "
              + "(width \(String(format: "%.1f", status.frame.width)))")
        if needed > status.frame.height + 0.5 {
            problems.append("the long refusal needs \(String(format: "%.1f", needed)) pt, the "
                            + "status line is \(String(format: "%.1f", status.frame.height)) pt")
        }
        guard let hint = uiViews(sheet.view, as: NSTextField.self)
                .first(where: { $0.stringValue.contains("Before and After") }) else {
            throw ProbeFailure(description: "\(tag) no hint naming Before and After")
        }
        let line = NSLayoutManager().defaultLineHeight(for: hint.font ?? DS.sans(12))
        print("INFO \(tag) the hint is \(String(format: "%.1f", hint.frame.height)) pt tall; "
              + "one line is \(String(format: "%.1f", line)) pt")
        if hint.frame.height > 1.5 * line {
            problems.append("the hint is \(String(format: "%.1f", hint.frame.height)) pt tall, "
                            + "more than one \(String(format: "%.1f", line)) pt line")
        }
        try require(problems.isEmpty, "\(tag) \(problems.joined(separator: "; "))")
    }
    print("PASS: \(tag) one height at most 668 pt with a long refusal, a one-line hint")
}

/// "caf sheet focus": with Current Layer the preview is the first responder after 0.2 s and
/// Ignore adjustment layers is disabled; with All Layers it is enabled, and choosing Current Layer
/// disables it.
func verifyCafSheetFocus() throws {
    let tag = "[caf sheet focus]"
    var problems: [String] = []
    func ignore(_ sheet: ContentAwareFillSheetController) throws -> NSButton {
        guard let box = buttons(sheet.view).first(where: { $0.title == "Ignore adjustment layers" })
        else { throw ProbeFailure(description: "\(tag) no Ignore adjustment layers checkbox") }
        return box
    }
    try cafSheet(tag, sample: .current, ready: false) { sheet, _, _ in
        cafPump(0.2)
        let preview = try uiControl(sheet.view, id: "caf.source", as: NSView.self)
        let responder = sheet.view.window?.firstResponder
        let named = responder.map { String(describing: type(of: $0)) } ?? "none"
        print("INFO \(tag) first responder at open: \(named)")
        if responder !== preview { problems.append("the first responder at open is \(named)") }
        if try ignore(sheet).isEnabled {
            problems.append("Ignore adjustment layers is enabled with Current Layer")
        }
    }
    try cafSheet(tag, sample: .all, ready: false) { sheet, _, _ in
        let box = try ignore(sheet)
        if !box.isEnabled { problems.append("Ignore adjustment layers is disabled with All Layers") }
        let sample = try uiControl(sheet.view, id: "caf.sample", as: NSPopUpButton.self)
        sample.selectItem(at: RetouchSampling.allCases.firstIndex(of: .current) ?? 0)
        try uiSend(sample, "\(tag) Sample Current Layer")
        if box.isEnabled {
            problems.append("Ignore adjustment layers stays enabled after choosing Current Layer")
        }
    }
    try require(problems.isEmpty, "\(tag) \(problems.joined(separator: "; "))")
    print("PASS: \(tag) the preview has the keyboard; Ignore follows All Layers")
}

/// "caf preview centre": Before at 100% shows the red square at the preview's centre for (i) the
/// rect selection and (ii) a byte-100 mask over the same box, which has no outline.
func verifyCafPreviewCentre() throws {
    let tag = "[caf preview centre]"
    var problems: [String] = []
    let mask: [UInt8] = (0..<(cafWidth * cafHeight)).map { index in
        cafSquare.contains(CGPoint(x: index % cafWidth, y: index / cafWidth)) ? 100 : 0
    }
    let variants: [(String, CanvasSelection.Shape)] = [
        ("(i) rect", .rect(cafSquare)), ("(ii) byte-100 mask", .mask(mask)),
    ]
    for (name, shape) in variants {
        try cafSheet(tag, shape: shape, ready: false) { sheet, _, controller in
            if name.hasPrefix("(ii)") {
                try require(controller.canvas.selection?.marqueePath == nil,
                            "\(tag) \(name): the selection has no outline")
            }
            try cafSegment(sheet, "caf.compare", 1, tag)
            try cafSegment(sheet, "caf.zoom", 1, tag)
            let colour = try cafCentre(try uiControl(sheet.view, id: "caf.source", as: NSView.self))
            print("INFO \(tag) \(name) centre at 100% \(cafText(colour))")
            if colour[0] - colour[1] < 0.4 {
                problems.append("\(name): the centre at 100% is \(cafText(colour)), not the red square")
            }
        }
    }
    try require(problems.isEmpty, "\(tag) \(problems.joined(separator: "; "))")
    print("PASS: \(tag) 100% opens on the selection's bounds")
}

/// "caf preview pan", Before from a ready candidate: (a) a Space-drag at 100% and (b) a scroll pan
/// with no source operation and the same candidate; (c) a Space-drag at Fit adds no operation;
/// (d) a plain drag at 100% paints one and drops the candidate; (e) after Radius 24 is entered
/// and its field keeps the keyboard, a Space-drag pans, Radius stays 24 and nothing is painted.
func verifyCafPreviewPan() throws {
    let tag = "[caf preview pan]"
    var problems: [String] = []
    try cafSheet(tag, ready: true) { sheet, _, _ in
        let preview = try uiControl(sheet.view, id: "caf.source", as: ContentAwareFillCanvasView.self)
        let review = try fillReview(sheet)
        /// Runs one sub-case from a ready candidate at Before and `zoom`; what fails is recorded and
        /// the next sub-case still runs. A Space that reached Ring's editor (no Space monitor) left
        /// it unreadable, and no later sub-case could prepare, so each starts from Ring 48.
        func sub(_ name: String, zoom: Int, _ body: (_ check: (Bool, String) -> Void) throws -> Void) {
            do {
                let ring = try uiControl(sheet.view, id: "caf.ring", as: NSTextField.self)
                if ring.stringValue != "48" {
                    sheet.view.window?.makeFirstResponder(nil)
                    ring.stringValue = "48"
                    try uiSend(ring, "\(tag) \(name) Ring 48")
                }
                try cafReady(sheet, "\(tag) \(name)")
                try cafSegment(sheet, "caf.compare", 1, tag)
                try cafSegment(sheet, "caf.zoom", zoom, tag)
                try body { ok, message in if !ok { problems.append("\(name): \(message)") } }
            } catch {
                problems.append("\(name): \(error)")
            }
        }
        sub("(a) Space-drag at 100%", zoom: 1) { check in
            let operations = preview.sourceMask.operations.count
            let candidate = review.candidate?.prepared.document
            let before = try cafCentre(preview)
            try cafSpace(sheet, .keyDown)
            try cafDrag(preview, dx: 200)
            try cafSpace(sheet, .keyUp)
            let after = try cafCentre(preview)
            check(preview.sourceMask.operations.count == operations, "a source operation was added")
            check(candidate != nil && review.candidate?.prepared.document === candidate,
                  "the candidate was dropped")
            check(cafMoved(before, after), "the centre stayed \(cafText(before)) → \(cafText(after))")
        }
        sub("(b) scroll at 100%", zoom: 1) { check in
            let operations = preview.sourceMask.operations.count
            let candidate = review.candidate?.prepared.document
            let before = try cafCentre(preview)
            try cafScroll(preview, dx: -200)
            let after = try cafCentre(preview)
            check(preview.sourceMask.operations.count == operations, "a source operation was added")
            check(candidate != nil && review.candidate?.prepared.document === candidate,
                  "the candidate was dropped")
            check(cafMoved(before, after), "the centre stayed \(cafText(before)) → \(cafText(after))")
        }
        sub("(c) Space-drag at Fit", zoom: 0) { check in
            let operations = preview.sourceMask.operations.count
            try cafSpace(sheet, .keyDown)
            try cafDrag(preview, dx: 200)
            try cafSpace(sheet, .keyUp)
            check(preview.sourceMask.operations.count == operations, "a source operation was added")
        }
        sub("(d) plain drag at 100%", zoom: 1) { check in
            let operations = preview.sourceMask.operations.count
            try cafDrag(preview, dx: 200)
            check(preview.sourceMask.operations.count == operations + 1,
                  "the drag added \(preview.sourceMask.operations.count - operations) operations")
            check(review.candidate == nil, "the candidate survived a painted exclusion")
        }
        sub("(e) Space-drag with Radius focused", zoom: 1) { check in
            let radius = try uiControl(sheet.view, id: "caf.radius", as: NSTextField.self)
            radius.stringValue = "24"
            try uiSend(radius, "\(tag) Radius 24")
            guard let window = sheet.view.window, window.makeFirstResponder(radius),
                  radius.currentEditor() != nil else {
                throw ProbeFailure(description: "Radius could not take the keyboard")
            }
            let operations = preview.sourceMask.operations.count
            let candidate = review.candidate?.prepared.document
            let before = try cafCentre(preview)
            try cafSpace(sheet, .keyDown)
            try cafDrag(preview, dx: 200)
            try cafSpace(sheet, .keyUp)
            let after = try cafCentre(preview)
            check(radius.stringValue == "24", "Radius reads \"\(radius.stringValue)\"")
            check(preview.sourceMask.operations.count == operations, "a source operation was added")
            check(candidate != nil && review.candidate?.prepared.document === candidate,
                  "the candidate was dropped")
            check(cafMoved(before, after), "the centre stayed \(cafText(before)) → \(cafText(after))")
        }
    }
    try require(problems.isEmpty, "\(tag) \(problems.joined(separator: "; "))")
    print("PASS: \(tag) Space-drag and scroll pan at 100% and paint nothing")
}

/// "caf sheet new layer active": Output New Layer, Prepare and Apply leave two layers with the new
/// one the active, only selected layer; Undo gives back layer 0 and Redo the new layer.
func verifyCafSheetNewLayerActive() throws {
    let tag = "[caf sheet new layer active]"
    var problems: [String] = []
    try cafSheet(tag, ready: true) { sheet, document, _ in
        let output = try uiControl(sheet.view, id: "caf.output", as: NSPopUpButton.self)
        output.selectItem(withTitle: RetouchOutput.newLayer.displayName)
        try uiSend(output, "\(tag) Output New Layer")
        try cafReady(sheet, "\(tag) New Layer")
        try uiSend(try uiControl(sheet.view, id: "caf.apply", as: NSButton.self), "\(tag) Apply")
        try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
        func state(_ when: String, count: Int, active: Int, selected: [Int]) {
            let now = (document.doc?.layerCount ?? 0, document.activeLayerIndex,
                       document.selectedLayerIndices)
            if now.0 != count || now.1 != active || now.2 != selected {
                problems.append("\(when): \(now.0) layers, active \(now.1), selected \(now.2) "
                                + "(want \(count), \(active), \(selected))")
            }
        }
        state("after Apply", count: 2, active: 1, selected: [1])
        document.undoManager?.undo()
        state("after Undo", count: 1, active: 0, selected: [0])
        document.undoManager?.redo()
        state("after Redo", count: 2, active: 1, selected: [1])
    }
    try require(problems.isEmpty, "\(tag) \(problems.joined(separator: "; "))")
    print("PASS: \(tag) the new layer is active through Undo and Redo")
}
