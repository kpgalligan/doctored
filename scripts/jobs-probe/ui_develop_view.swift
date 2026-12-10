import AppKit

// The Develop RAW card's view: the draggable Split divider, the 100% canvas
// sized to the region it shows, and view-only changes (100%, a pan, Clipping)
// that keep the picture, on the `develop.dng` fixture `raw_fixtures.py` writes.
// The shared helpers (`developOpen`, `developStep`, …) are `ui_develop.swift`'s.

/// A press, one drag event and a release on the Develop canvas's gesture view,
/// at fractions of the displayed picture. Master copy: `lensDevelopDrag` in
/// `ui_develop_lens.swift`.
private func viewDevelopDrag(_ controller: RawDevelopWindowController,
                             from: CGPoint, to: CGPoint) throws {
    guard let gesture = controller.localGesture, let window = gesture.window,
          let rect = gesture.mapping()?.rect else {
        throw ProbeFailure(description: "the Develop canvas shows no picture to drag on")
    }
    try require(gesture.enabled, "the source gesture is enabled for the displayed frame")
    func event(_ type: NSEvent.EventType, _ fraction: CGPoint) throws -> NSEvent {
        let point = CGPoint(x: rect.minX + fraction.x * rect.width,
                            y: rect.minY + fraction.y * rect.height)
        guard let event = NSEvent.mouseEvent(
            with: type, location: gesture.convert(point, to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
            throw ProbeFailure(description: "could not create the drag")
        }
        return event
    }
    gesture.mouseDown(with: try event(.leftMouseDown, from))
    gesture.mouseDragged(with: try event(.leftMouseDragged, to))
    gesture.mouseUp(with: try event(.leftMouseUp, to))
}

/// A press, one drag event and a release on the preview canvas itself, between
/// two points in its coordinates, sent straight to it as `viewDevelopDrag` does.
private func viewCanvasDrag(_ canvas: NSView, from: CGPoint, to: CGPoint) throws {
    guard let window = canvas.window else {
        throw ProbeFailure(description: "the preview canvas has no window")
    }
    func event(_ type: NSEvent.EventType, _ point: CGPoint) throws -> NSEvent {
        guard let event = NSEvent.mouseEvent(
            with: type, location: canvas.convert(point, to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
            throw ProbeFailure(description: "could not create the canvas drag")
        }
        return event
    }
    canvas.mouseDown(with: try event(.leftMouseDown, from))
    canvas.mouseDragged(with: try event(.leftMouseDragged, to))
    canvas.mouseUp(with: try event(.leftMouseUp, to))
}

/// Chooses segment `index` of the segmented control `id` and sends its action.
private func viewSegment(_ card: NSView, _ id: String, _ index: Int) throws {
    let control = try uiControl(card, id: id, as: NSSegmentedControl.self)
    control.selectedSegment = index
    try uiSend(control, id)
}

/// The import card's inputs for `develop.dng`. Master copy: `developImportInputs`
/// in `ui_develop_card.swift`.
private func viewImportInputs(_ tag: String)
    throws -> (probe: RawProbe, descriptor: RawSourceDescriptor, snapshot: RawSourceSnapshot) {
    let url = try developFixture("develop.dng")
    let snapshot = try RawSourceSnapshot.capture(url, maximumBytes: 256 * 1024 * 1024)
    let descriptor = try RetainedRawDecoder.capture(
        url: snapshot.url, filename: url.lastPathComponent, sha256: snapshot.sha256)
    guard let probe = RawImage.inspect(url: snapshot.url) else {
        throw ProbeFailure(description: "\(tag) develop.dng is not a camera file the app reads")
    }
    return (probe, descriptor, snapshot)
}

/// The preview panel and its canvas's pane (the view that centres it).
private func viewPane(_ develop: RawDevelopWindowController, _ tag: String)
    throws -> (panel: RawDevelopPreviewPanel, host: NSView) {
    guard let panel = develop.workflowPanel, let host = panel.canvas.superview else {
        throw ProbeFailure(description: "\(tag) the card has no preview panel or canvas pane")
    }
    return (panel, host)
}

/// "develop split divider": Split's divider drags without developing anything,
/// a drag elsewhere still pans at 100%, and over the divider a press reaches
/// the canvas rather than the brush.
func verifyDevelopSplitDivider() throws {
    let tag = "[develop split divider]"
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    var dragged: CGFloat = 0
    var panned = CGPoint.zero
    try developRun([
        developStep("Split; drag the divider") { develop, card in
            let canvas = try viewPane(develop, tag).panel.canvas
            try viewSegment(card, "raw-develop-comparison",
                            RawDevelopCanvasView.Comparison.split.rawValue)
            card.layoutSubtreeIfNeeded()
            let width = canvas.bounds.width, height = canvas.bounds.height
            try require(canvas.comparison == .split && canvas.splitFraction == 0.5,
                        "\(tag) Split starts with the divider in the middle: \(canvas.splitFraction)")
            let zone = CGRect(x: width / 2 - 5, y: 0, width: 10, height: height)
            try require(canvas.dividerGrabZone == zone,
                        "\(tag) the divider's grab zone is 5 pt either side of it, \(zone): "
                        + "\(String(describing: canvas.dividerGrabZone))")
            let shown = canvas.preview?.afterDisplay
            try require(shown != nil, "\(tag) the ready card shows a frame")
            try viewCanvasDrag(canvas, from: CGPoint(x: width / 2, y: height / 2),
                               to: CGPoint(x: 0.25 * width, y: height / 2))
            dragged = canvas.splitFraction
            try require(abs(dragged - 0.25) <= 1 / width,
                        "\(tag) the divider follows the drag to 0.25 of the canvas: \(dragged)")
            try require(canvas.preview?.afterDisplay === shown,
                        "\(tag) moving the divider keeps the same frame")
            try require(develop.previewIsReady && develop.localSession?.isUpdating == false,
                        "\(tag) moving the divider develops nothing")
            try viewCanvasDrag(canvas, from: CGPoint(x: canvas.splitX, y: height / 2),
                               to: CGPoint(x: -20, y: height / 2))
            try require(canvas.splitFraction == 0,
                        "\(tag) a drag past the left edge stops the divider at 0: "
                        + "\(canvas.splitFraction)")
            try viewSegment(card, "raw-develop-zoom", 1)
        },
        developStep("100%: a drag away from the divider pans") { develop, card in
            let panel = try viewPane(develop, tag).panel
            let canvas = panel.canvas
            card.layoutSubtreeIfNeeded()
            try require(canvas.preview?.viewport.nativeDetail == true, "\(tag) 100% is shown")
            let width = canvas.bounds.width, height = canvas.bounds.height
            let before = panel.currentViewport().center
            try viewCanvasDrag(canvas, from: CGPoint(x: 0.85 * width, y: height / 2),
                               to: CGPoint(x: 0.85 * width - 40, y: height / 2))
            panned = panel.currentViewport().center
            try require(panned != before,
                        "\(tag) a drag at 0.85 of the canvas pans: centre \(before) → \(panned)")
            try require(canvas.splitFraction == 0, "\(tag) the pan leaves the divider at 0: "
                        + "\(canvas.splitFraction)")
        },
        developStep("100%: a drag from the divider moves it") { develop, card in
            let panel = try viewPane(develop, tag).panel
            let canvas = panel.canvas
            card.layoutSubtreeIfNeeded()
            let width = canvas.bounds.width, height = canvas.bounds.height
            let centre = panel.currentViewport().center
            try viewCanvasDrag(canvas, from: CGPoint(x: canvas.splitX, y: height / 2),
                               to: CGPoint(x: 0.5 * width, y: height / 2))
            try require(panel.currentViewport().center == centre,
                        "\(tag) a drag from the divider does not pan: \(centre) → "
                        + "\(panel.currentViewport().center)")
            try require(abs(canvas.splitFraction - 0.5) <= 1 / width,
                        "\(tag) a drag from the divider at 100% moves it: \(canvas.splitFraction)")
            try developLocalTab(card)
        },
        developStep("New Empty") { _, card in try developPress(card, "raw-local-new-empty") },
        developStep("Split over the brush; Cancel") { develop, card in
            let (panel, host) = try viewPane(develop, tag)
            guard let gesture = develop.localGesture else {
                throw ProbeFailure(description: "\(tag) the card has no gesture view")
            }
            try require(gesture.tool == .add, "\(tag) New Empty leaves Mask tool on Brush Add")
            try viewSegment(card, "raw-develop-comparison",
                            RawDevelopCanvasView.Comparison.split.rawValue)
            card.layoutSubtreeIfNeeded()
            let canvas = panel.canvas
            let y = canvas.bounds.midY
            let onDivider = canvas.hitTest(canvas.convert(CGPoint(x: canvas.splitX, y: y), to: host))
            let beside = canvas.hitTest(canvas.convert(CGPoint(x: canvas.splitX + 30, y: y), to: host))
            try require(onDivider === canvas,
                        "\(tag) over the divider a press reaches the canvas: "
                        + "\(String(describing: onDivider))")
            try require(beside === gesture,
                        "\(tag) 30 pt right of it the brush takes the press: "
                        + "\(String(describing: beside))")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    try require(document.doc === source && !document.isDocumentEdited,
                "\(tag) Cancel publishes nothing")
    print("PASS: develop split divider — Split's divider starts in the middle with a 10 pt grab "
        + "zone, drags to " + String(format: "%.3f", dragged) + " of the canvas on the same frame "
        + "with nothing developing, and stops at the left edge; at 100% a drag away from it pans "
        + "(centre now " + String(format: "%.3f", panned.x) + ") and a drag from it moves it; "
        + "over a brush the divider's zone reaches the canvas and beside it the brush")
}

/// "develop detail canvas": at 100% the canvas is the region it shows, centred
/// in its pane, while the region still follows the pane; Fit fills the pane.
func verifyDevelopDetailCanvas() throws {
    let tag = "[develop detail canvas]"
    let inputs = try viewImportInputs(tag)
    var pane = CGSize.zero
    var region = CGSize.zero
    try developRun([
        developStep("Fit fills the pane; 100%") { develop, card in
            let (panel, host) = try viewPane(develop, tag)
            card.layoutSubtreeIfNeeded()
            try require(panel.canvas.frame == host.bounds,
                        "\(tag) at Fit the canvas fills its pane: \(panel.canvas.frame) in "
                        + "\(host.bounds)")
            pane = host.bounds.size
            try viewSegment(card, "raw-develop-zoom", 1)
        },
        developStep("100%: the canvas is the region; X 0.3") { develop, card in
            let (panel, host) = try viewPane(develop, tag)
            let canvas = panel.canvas
            guard let frame = canvas.preview, frame.viewport.nativeDetail else {
                throw ProbeFailure(description: "\(tag) the 100% frame is not shown")
            }
            card.layoutSubtreeIfNeeded()
            let scale = canvas.window?.backingScaleFactor ?? 1
            region = CGSize(width: frame.afterDisplay.width, height: frame.afterDisplay.height)
            try require(abs(canvas.bounds.width * scale - region.width) <= 0.5
                        && abs(canvas.bounds.height * scale - region.height) <= 0.5,
                        "\(tag) at 100% the canvas is the \(region) px region it shows: "
                        + "\(canvas.bounds.size) pt at \(scale)x")
            try require(abs(canvas.frame.midX - host.bounds.midX) <= 0.5
                        && abs(canvas.frame.midY - host.bounds.midY) <= 0.5,
                        "\(tag) the canvas is centred in its pane: \(canvas.frame) in \(host.bounds)")
            let backing = panel.currentViewport().backingSize
            try require(backing == CGSize(width: host.bounds.width * scale,
                                          height: host.bounds.height * scale),
                        "\(tag) the 100% region follows the pane, not the canvas: \(backing)")
            let x = try uiControl(card, id: "raw-develop-center-x", as: NSSlider.self)
            x.doubleValue = 0.3
            try uiSend(x, "\(tag) X 0.3")
        },
        developStep("X 0.3 keeps the region's size; Fit") { develop, card in
            let canvas = try viewPane(develop, tag).panel.canvas
            guard let frame = canvas.preview, frame.viewport.center.x == 0.3 else {
                throw ProbeFailure(description: "\(tag) the X 0.3 frame is not shown")
            }
            card.layoutSubtreeIfNeeded()
            let scale = canvas.window?.backingScaleFactor ?? 1
            try require(CGFloat(frame.afterDisplay.width) == region.width
                        && CGFloat(frame.afterDisplay.height) == region.height,
                        "\(tag) a pan keeps the region's size \(region): "
                        + "\(frame.afterDisplay.width) × \(frame.afterDisplay.height)")
            try require(abs(canvas.bounds.width * scale - region.width) <= 0.5
                        && abs(canvas.bounds.height * scale - region.height) <= 0.5,
                        "\(tag) and the canvas its size: \(canvas.bounds.size)")
            try viewSegment(card, "raw-develop-zoom", 0)
        },
        developStep("Fit fills the pane again; Cancel") { develop, card in
            let (panel, host) = try viewPane(develop, tag)
            card.layoutSubtreeIfNeeded()
            try require(panel.canvas.preview?.viewport.nativeDetail == false,
                        "\(tag) the Fit frame is shown")
            try require(panel.canvas.frame == host.bounds,
                        "\(tag) back at Fit the canvas fills its pane: \(panel.canvas.frame) in "
                        + "\(host.bounds)")
            try developCancel(card)
        },
    ]) {
        _ = RawDevelopWindowController.runImport(inputs.probe, descriptor: inputs.descriptor,
                                                 snapshot: inputs.snapshot)
    }
    print("PASS: develop detail canvas — at Fit the canvas fills its \(Int(pane.width)) x "
        + "\(Int(pane.height)) pt pane; at 100% it is the \(Int(region.width)) x "
        + "\(Int(region.height)) px region it shows, centred, while the region still follows the "
        + "pane's backing size; a pan keeps both sizes; Fit fills the pane again")
}

/// The same-step checks after a view-only change: the frame stays up, dimmed,
/// the status line says only the view updates, and Apply waits.
private func viewHeld(_ develop: RawDevelopWindowController, _ card: NSView,
                      _ tag: String, _ what: String) throws {
    let panel = try viewPane(develop, tag).panel
    let status = try developStatus(card)
    try require(panel.canvas.preview != nil, "\(tag) \(what) keeps the frame")
    try require(panel.showsStaleFrame, "\(tag) \(what): the kept frame is dimmed")
    try require(status == RawDevelopPreviewSession.redisplayStatus,
                "\(tag) \(what): the status line says only the view updates: \"\(status)\"")
    try require(!develop.previewIsReady && develop.applyButton?.isEnabled == false,
                "\(tag) \(what): Apply waits for the new frame")
}

/// "develop view keeps frame": 100%, a pan and Clipping keep the picture on
/// both cards and, with the same local and Mask overlay, its overlay; a change
/// of local, of Mask overlay or to the Global tab clears the overlay at once.
func verifyDevelopViewKeepsFrame() throws {
    let tag = "[develop view keeps frame]"
    let inputs = try viewImportInputs(tag)
    try developRun([
        developStep("import: 100%") { develop, card in
            try viewSegment(card, "raw-develop-zoom", 1)
            try viewHeld(develop, card, tag, "import 100%")
        },
        developStep("import: Clipping") { develop, card in
            let clipping = try uiControl(card, id: "raw-develop-clipping", as: NSButton.self)
            clipping.state = .on
            try uiSend(clipping, "\(tag) Clipping")
            try viewHeld(develop, card, tag, "import Clipping")
        },
        developStep("import: Cancel") { _, card in try developCancel(card) },
    ]) {
        _ = RawDevelopWindowController.runImport(inputs.probe, descriptor: inputs.descriptor,
                                                 snapshot: inputs.snapshot)
    }

    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    func overlay(_ develop: RawDevelopWindowController) -> CGImage? { develop.localGesture?.overlay }
    func held(_ develop: RawDevelopWindowController, _ card: NSView, _ what: String) throws {
        try viewHeld(develop, card, tag, what)
        try require(overlay(develop) != nil, "\(tag) \(what) keeps the selected local's overlay")
    }
    func shownFrame(_ develop: RawDevelopWindowController) throws -> RawDevelopPreviewFrame {
        guard let frame = develop.workflowPanel?.canvas.preview else {
            throw ProbeFailure(description: "\(tag) the ready card shows no frame")
        }
        return frame
    }
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Radial") { _, card in try developPress(card, "raw-local-new-radial") },
        developStep("the radial drag") { develop, _ in
            try viewDevelopDrag(develop, from: CGPoint(x: 0.38, y: 0.38),
                                to: CGPoint(x: 0.62, y: 0.62))
        },
        developStep("redevelop: 100%") { develop, card in
            try require(overlay(develop) != nil, "\(tag) the drawn radial shows its overlay")
            try viewSegment(card, "raw-develop-zoom", 1)
            try held(develop, card, "100%")
        },
        developStep("redevelop: X 0.3") { develop, card in
            let frame = try shownFrame(develop)
            try require(frame.viewport.nativeDetail && overlay(develop) != nil,
                        "\(tag) the 100% frame lands with its overlay")
            let x = try uiControl(card, id: "raw-develop-center-x", as: NSSlider.self)
            x.doubleValue = 0.3
            try uiSend(x, "\(tag) X 0.3")
            try held(develop, card, "a pan")
        },
        developStep("redevelop: Clipping") { develop, card in
            let frame = try shownFrame(develop)
            try require(frame.viewport.center.x == 0.3 && overlay(develop) != nil,
                        "\(tag) the panned frame lands with its overlay")
            let clipping = try uiControl(card, id: "raw-develop-clipping", as: NSButton.self)
            clipping.state = .on
            try uiSend(clipping, "\(tag) Clipping")
            try held(develop, card, "Clipping")
        },
        developStep("redevelop: Mask overlay off") { develop, card in
            let frame = try shownFrame(develop)
            try require(frame.viewport.clipping != 0 && overlay(develop) != nil,
                        "\(tag) the Clipping frame lands with its overlay")
            let toggle = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            toggle.state = .off
            try uiSend(toggle, "\(tag) Mask overlay off")
            try require(overlay(develop) == nil, "\(tag) Mask overlay off clears the overlay at once")
            try require(develop.workflowPanel?.canvas.preview != nil,
                        "\(tag) Mask overlay off keeps the frame")
            let status = try developStatus(card)
            try require(status == RawDevelopPreviewSession.redisplayStatus,
                        "\(tag) Mask overlay off only updates the view: \"\(status)\"")
        },
        developStep("redevelop: Mask overlay on") { _, card in
            let toggle = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            toggle.state = .on
            try uiSend(toggle, "\(tag) Mask overlay on")
        },
        developStep("redevelop: the Global tab") { develop, card in
            try require(overlay(develop) != nil, "\(tag) Mask overlay on draws the overlay again")
            try viewSegment(card, "raw-develop-section", 0)
            try require(overlay(develop) == nil, "\(tag) the Global tab clears the overlay at once")
        },
        developStep("redevelop: the Local Masks tab again") { _, card in
            try developLocalTab(card)
        },
        developStep("redevelop: No local selected") { develop, card in
            try require(overlay(develop) != nil, "\(tag) the Local Masks tab draws the overlay again")
            let list = try uiControl(card, id: "raw-local-list", as: NSPopUpButton.self)
            list.selectItem(at: 0)
            try uiSend(list, "\(tag) No local selected")
            try require(overlay(develop) == nil,
                        "\(tag) No local selected clears the overlay at once")
        },
        developStep("redevelop: Cancel") { _, card in try developCancel(card) },
    ]) { controller.redevelopRaw(nil) }
    try require(document.doc === source && !document.isDocumentEdited,
                "\(tag) Cancel publishes nothing")
    print("PASS: develop view keeps frame — on the import card 100% and Clipping, and on the "
        + "redevelop card 100%, a pan and Clipping, keep the frame up, dimmed, with the selected "
        + "local's overlay, under \"\(RawDevelopPreviewSession.redisplayStatus)\" with Apply off; "
        + "Mask overlay off, the Global tab and No local selected clear the overlay at once")
}

/// "develop comparison keeps frame": the decoder comparison's 100% keeps its
/// frame up, dimmed, until the detail frame lands.
func verifyDevelopComparisonKeepsFrame() throws {
    let tag = "[develop comparison keeps frame]"
    let master = try developOpen(try developFixture("develop.dng")).sourceMaster(0)
    func parts(_ card: NSView) throws -> (panel: RawDevelopPreviewPanel, apply: NSButton) {
        guard let panel = uiViews(card, as: RawDevelopPreviewPanel.self).first else {
            throw ProbeFailure(description: "\(tag) the comparison has no preview panel")
        }
        return (panel, try uiControl(card, id: "raw-migration-apply", as: NSButton.self))
    }
    try ModalSteps(title: "Probe Comparison", timeout: 120, steps: [
        ("the first frame; 100%", { window in
            guard let card = window.contentView else { return false }
            let (panel, apply) = try parts(card)
            guard apply.isEnabled else { return false }
            try require(panel.canvas.preview != nil, "\(tag) the ready comparison shows a frame")
            try viewSegment(card, "raw-develop-zoom", 1)
            try require(panel.canvas.preview != nil, "\(tag) 100% keeps the frame while it updates")
            try require(panel.showsStaleFrame && panel.canvas.alphaValue < 1,
                        "\(tag) the kept frame is dimmed: alpha \(panel.canvas.alphaValue)")
            let status = try developStatus(card)
            try require(status == RawDevelopPreviewSession.redisplayStatus,
                        "\(tag) the status line says only the view updates: \"\(status)\"")
            try require(!apply.isEnabled, "\(tag) Apply waits for the new frame")
            return true
        }),
        ("the detail frame; Keep Saved Rendering", { window in
            guard let card = window.contentView else { return false }
            let (panel, apply) = try parts(card)
            guard apply.isEnabled else { return false }
            try require(panel.canvas.preview?.viewport.nativeDetail == true,
                        "\(tag) the 100% frame lands")
            try require(!panel.showsStaleFrame && panel.canvas.alphaValue == 1,
                        "\(tag) the new frame is not dimmed: alpha \(panel.canvas.alphaValue)")
            try uiSend(try uiControl(card, id: "raw-migration-keep", as: NSButton.self),
                       "\(tag) Keep Saved Rendering")
            return true
        }),
    ]).run {
        _ = RawDevelopComparisonController.run(before: master, after: master,
                                               title: "Probe Comparison",
                                               hint: "The jobs probe's decoder comparison.")
    }
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 30)
    print("PASS: develop comparison keeps frame — in the decoder comparison 100% keeps the frame "
        + "up, dimmed, under \"\(RawDevelopPreviewSession.redisplayStatus)\" with Apply off, until "
        + "the 100% frame lands undimmed")
}
