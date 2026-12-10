import AppKit

// The Develop RAW card's Local Masks brush: its footprint under the pointer at
// the source's scale, its default radius and the Hardness note, and a new local
// that stays selected through its first evaluation, on the `develop.dng`
// fixture `raw_fixtures.py` writes. The shared helpers (`developOpen`,
// `developStep`, …) are `ui_develop.swift`'s.

/// A press, one drag event and a release on the Develop canvas's gesture view,
/// at fractions of the displayed picture. Master copy: `lensDevelopDrag` in
/// `ui_develop_lens.swift`.
private func brushDevelopDrag(_ controller: RawDevelopWindowController,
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

/// A pointer move, or with `.mouseExited` the pointer leaving, at `point` in
/// `view`'s coordinates, for sending straight to the view (nothing is posted).
private func brushPointerEvent(_ type: NSEvent.EventType, _ point: CGPoint,
                               in view: NSView) throws -> NSEvent {
    guard let window = view.window else {
        throw ProbeFailure(description: "the gesture view has no window")
    }
    let location = view.convert(point, to: nil)
    let time = ProcessInfo.processInfo.systemUptime
    let event = type == .mouseExited
        ? NSEvent.enterExitEvent(with: type, location: location, modifierFlags: [],
            timestamp: time, windowNumber: window.windowNumber, context: nil,
            eventNumber: 0, trackingNumber: 0, userData: nil)
        : NSEvent.mouseEvent(with: type, location: location, modifierFlags: [],
            timestamp: time, windowNumber: window.windowNumber, context: nil,
            eventNumber: 1, clickCount: 0, pressure: 0)
    guard let event else { throw ProbeFailure(description: "could not create the pointer event") }
    return event
}

/// The alpha of `view`'s own drawing (a flipped view, so row 0 is its top) at a
/// point in its coordinates, from one `cacheDisplay` render; -1 off the render.
/// After `navigatorLayoutRender` in `navigator_layout.swift`.
private func brushAlpha(_ view: NSView) throws -> (CGPoint) -> CGFloat {
    guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
        throw ProbeFailure(description: "no bitmap for the gesture view")
    }
    view.cacheDisplay(in: view.bounds, to: rep)
    let scale = CGFloat(rep.pixelsWide) / max(1, view.bounds.width)
    return { point in
        let column = Int((point.x * scale).rounded(.down))
        let row = Int((point.y * scale).rounded(.down))
        guard column >= 0, row >= 0, column < rep.pixelsWide, row < rep.pixelsHigh else { return -1 }
        return rep.colorAt(x: column, y: row)?.alphaComponent ?? -1
    }
}

/// "develop brush footprint": New Empty's brush starts at a fiftieth of the
/// source's long side, the Hardness row carries its note, and the pointer over
/// the picture draws the brush's footprint at the preview's scale, on After only.
func verifyDevelopBrushFootprint() throws {
    let tag = "[develop brush footprint]"
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    var radius = 0.0
    var longSide = 0
    var ring = CGRect.zero
    var ringAlpha: CGFloat = 0
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Empty") { _, card in try developPress(card, "raw-local-new-empty") },
        developStep("the default radius and the Hardness note; Mask overlay off") { develop, card in
            guard let state = develop.localSession?.state, state.nodes.count == 1,
                  let gesture = develop.localGesture,
                  let slider = try developRow(card, "raw-local-radius").slider else {
                throw ProbeFailure(description: "\(tag) New Empty made no local, or the card has "
                    + "no Radius slider or gesture view")
            }
            longSide = max(state.width, state.height)
            radius = (Double(longSide) / 50).rounded()
            try require(slider.doubleValue == radius,
                        "\(tag) Radius px starts at a fiftieth of the \(longSide) px long side, "
                        + "\(radius): \(slider.doubleValue)")
            try require(gesture.radius == radius,
                        "\(tag) the canvas brush starts at the same \(radius): \(gesture.radius)")
            try require(gesture.tool == .add, "\(tag) New Empty leaves Mask tool on Brush Add")
            card.layoutSubtreeIfNeeded()
            let hardness = try developRow(card, "raw-local-hardness")
            let note = try uiControl(card, id: "raw-local-hardness-note", as: NSTextField.self)
            guard let stack = hardness.superview as? NSStackView,
                  let row = stack.arrangedSubviews.firstIndex(of: hardness) else {
                throw ProbeFailure(description: "\(tag) the Hardness row is not in a stack")
            }
            try require(stack.arrangedSubviews.firstIndex(of: note) == row + 1,
                        "\(tag) the Hardness note directly follows the Hardness row")
            let rowFrame = hardness.convert(hardness.bounds, to: nil)
            let noteFrame = note.convert(note.bounds, to: nil)
            try require(!note.isHiddenOrHasHiddenAncestor && noteFrame.maxY <= rowFrame.minY + 0.5,
                        "\(tag) the note shows below the row: \(noteFrame) under \(rowFrame)")
            let toggle = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            toggle.state = .off
            try uiSend(toggle, "\(tag) Mask overlay off")
        },
        developStep("the footprint under the pointer; Before; Cancel") { develop, card in
            guard let gesture = develop.localGesture, let map = gesture.mapping() else {
                throw ProbeFailure(description: "\(tag) the canvas shows no picture")
            }
            try require(gesture.overlay == nil, "\(tag) Mask overlay off draws no overlay")
            card.layoutSubtreeIfNeeded()
            let center = CGPoint(x: map.rect.midX, y: map.rect.midY)
            let diameter = 2 * CGFloat(radius) * map.rect.width / map.source.width
            let expected = CGRect(x: center.x - diameter / 2, y: center.y - diameter / 2,
                                  width: diameter, height: diameter)
            gesture.mouseMoved(with: try brushPointerEvent(.mouseMoved, center, in: gesture))
            guard let shown = gesture.brushOutlineRect() else {
                throw ProbeFailure(description: "\(tag) the pointer over the picture shows no "
                    + "brush footprint")
            }
            ring = shown
            try require(abs(shown.minX - expected.minX) <= 0.5
                        && abs(shown.minY - expected.minY) <= 0.5
                        && abs(shown.width - expected.width) <= 0.5
                        && abs(shown.height - expected.height) <= 0.5,
                        "\(tag) the footprint is the brush's \(radius) px radius at the "
                        + "preview's scale, \(expected): \(shown)")
            let right = CGPoint(x: expected.maxX, y: center.y)
            let drawn = try brushAlpha(gesture)
            ringAlpha = drawn(right)
            try require(ringAlpha >= 0.4, "\(tag) the ring is drawn at its right point \(right): "
                        + "alpha \(ringAlpha)")
            try require(drawn(center) <= 0.05,
                        "\(tag) the ring is hollow: alpha \(drawn(center)) at its centre")
            gesture.mouseExited(with: try brushPointerEvent(.mouseExited, center, in: gesture))
            let left = try brushAlpha(gesture)
            try require(gesture.brushOutlineRect() == nil && left(right) <= 0.05,
                        "\(tag) the ring goes when the pointer leaves: alpha \(left(right))")
            gesture.mouseMoved(with: try brushPointerEvent(.mouseMoved, center, in: gesture))
            try require(gesture.brushOutlineRect() != nil, "\(tag) the ring comes back with the pointer")
            let comparison = try uiControl(card, id: "raw-develop-comparison",
                                           as: NSSegmentedControl.self)
            comparison.selectedSegment = RawDevelopCanvasView.Comparison.before.rawValue
            try uiSend(comparison, "\(tag) Before")
            try require(gesture.brushOutlineRect() == nil,
                        "\(tag) Before shows no footprint: the brush draws on After only")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    try require(document.doc === source && !document.isDocumentEdited,
                "\(tag) Cancel publishes nothing")
    print("PASS: develop brush footprint — New Empty's brush starts at \(Int(radius)) px, a "
        + "fiftieth of the \(longSide) px long side, on the slider and the canvas; the Hardness "
        + "note follows the Hardness row; the pointer over the picture draws a "
        + String(format: "%.1f", ring.width) + " pt footprint ring (alpha "
        + String(format: "%.2f", ringAlpha) + " at its edge, clear inside) that goes when the "
        + "pointer leaves, and none on Before")
}

/// "develop new local stays selected": a radial drag's new local is selected,
/// with its name, from the drag through its first evaluation.
func verifyDevelopNewLocalStaysSelected() throws {
    let tag = "[develop new local stays selected]"
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    func shown(_ card: NSView) throws -> (row: Int, title: String, name: String) {
        let list = try uiControl(card, id: "raw-local-list", as: NSPopUpButton.self)
        let name = try uiControl(card, id: "raw-local-name", as: NSTextField.self)
        return (list.indexOfSelectedItem, list.titleOfSelectedItem ?? "", name.stringValue)
    }
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Radial") { _, card in try developPress(card, "raw-local-new-radial") },
        developStep("the radial drag; Local 1 at once") { develop, card in
            try brushDevelopDrag(develop, from: CGPoint(x: 0.38, y: 0.38),
                                 to: CGPoint(x: 0.62, y: 0.62))
            try require(!develop.previewIsReady && develop.applyButton?.isEnabled == false,
                        "\(tag) the drag starts the first evaluation with Apply off")
            let now = try shown(card)
            try require(now.row == 1 && now.title == "Local 1",
                        "\(tag) the list selects the new local at once: row \(now.row), "
                        + "\"\(now.title)\"")
            try require(now.name == "Local 1", "\(tag) the name field shows it: \"\(now.name)\"")
        },
        developStep("Local 1 after its evaluation; Cancel") { develop, card in
            guard let session = develop.localSession, session.state.nodes.count == 1,
                  let node = session.state.nodes.first else {
                throw ProbeFailure(description: "\(tag) the drag made no local")
            }
            let now = try shown(card)
            try require(now.row == 1 && now.title == "Local 1" && now.name == "Local 1",
                        "\(tag) the evaluated local stays selected: row \(now.row), "
                        + "\"\(now.title)\", name \"\(now.name)\"")
            try require(develop.localControls?.selectedID == node.id,
                        "\(tag) the selection is the state's local")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    try require(document.doc === source && !document.isDocumentEdited,
                "\(tag) Cancel publishes nothing")
    print("PASS: develop new local stays selected — right after a radial drag the list selects "
        + "\"Local 1\" and the name field reads it while the first evaluation runs with Apply off, "
        + "and the evaluated local is the same selection")
}
