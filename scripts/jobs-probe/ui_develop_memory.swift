import AppKit

// The Develop card's working memory on its own limit, through the card's controls: a
// shown frame keeps no native image, each local is charged once, and an edit the limit refuses
// is taken back so the card returns to the work before it. `proxy.dng` is `raw_fixtures.py`'s;
// "develop large brush" (opt-in) runs the Develop Local video's steps on a 48 MP camera file.
// The shared helpers (`developOpen`, `developStep`, …) are `ui_develop.swift`'s.

/// A press, drags and a release on the Develop canvas along `path`, in fractions of the source.
/// `lensDevelopDrag` in `ui_develop_lens.swift` is the two-point twin.
private func memoryGesture(_ controller: RawDevelopWindowController, _ path: [CGPoint]) throws {
    guard let gesture = controller.localGesture, let window = gesture.window,
          let map = gesture.mapping(), let first = path.first, let last = path.last else {
        throw ProbeFailure(description: "the Develop canvas shows no picture to draw on")
    }
    try require(gesture.enabled, "the source gesture is enabled for the displayed frame")
    func event(_ type: NSEvent.EventType, _ fraction: CGPoint) throws -> NSEvent {
        let point = CGPoint(x: map.rect.minX + fraction.x * map.rect.width,
                            y: map.rect.minY + fraction.y * map.rect.height)
        guard let event = NSEvent.mouseEvent(
            with: type, location: gesture.convert(point, to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
            throw ProbeFailure(description: "could not create the gesture")
        }
        return event
    }
    gesture.mouseDown(with: try event(.leftMouseDown, first))
    for point in path.dropFirst() {
        gesture.mouseDragged(with: try event(.leftMouseDragged, point))
    }
    gesture.mouseUp(with: try event(.leftMouseUp, last))
}

/// Every live owner's bytes after the disposable caches are evicted, as a refusing admission
/// measures them.
private func memoryRetained() throws -> UInt64 {
    let report = try RasterResources.shared.report(evict: true)
    guard let bytes = (report["unique_retained_bytes"] as? NSNumber)?.uint64Value else {
        throw ProbeFailure(description: "the resource report gives no retained bytes")
    }
    return bytes
}

/// "develop charges each local once": `RawLocalWork.chargeShape` over the operations the card
/// sends, whose every update carries Camera EV and White balance.
func verifyDevelopChargesLocalsOnce() throws {
    let tag = "[develop charges each local once]"
    let source = try developOpen(try developFixture("develop.dng"))
    let tone: [String: Any] = ["exposure": 0.5]
    func create(_ id: String) -> [String: Any] {
        ["op": "create", "id": id, "name": id, "mask": ["op": "full"], "tone": tone]
    }
    func update(_ id: String, camera: Double = 0, white: String = "inherit") -> [String: Any] {
        ["op": "update", "id": id, "name": id, "enabled": true, "density": 1.0, "feather": 0.0,
         "exposure_offset": camera, "white_balance": white, "range": NSNull(), "tone": tone]
    }
    func locals(_ state: RawLocalState, _ operations: [[String: Any]]) throws -> (Int, Int) {
        let shape = RawLocalWork.chargeShape(captured: state, desired: state.descriptor.recipe,
            operations: try RawLocalOperations.capture(operations))
        return (shape.locals, shape.toneLocals)
    }
    let bare = try RawLocalWork.state(source, layer: 0)
    let brush: [String: Any] = ["op": "mask", "id": "b", "command": ["op": "invert"]]
    let card = try locals(bare, [create("a"), update("a"), create("b"), update("b"), brush])
    try require(card == (2, 2), "\(tag) two locals, each updated, are charged as two: \(card)")
    let cameras = try locals(bare, [create("a"), update("a", camera: 1), create("b"),
                                    update("b", white: "as_shot"), update("a", camera: 2)])
    try require(cameras == (2, 2), "\(tag) two camera locals are charged as two: \(cameras)")
    let six = try locals(bare, ["a", "b", "c", "d", "e", "f"].map { create($0) })
    try require(six == (4, 6), "\(tag) six creates stay at the four camera locals' cap: \(six)")
    guard let developed = try RawLocalWork.prepare(source: source, layer: 0,
                                                   operations: [create("a"), create("b")]) else {
        throw ProbeFailure(description: "\(tag) two locals developed nothing")
    }
    let saved = try RawLocalWork.state(developed, layer: 0)
    let cases: [(String, [[String: Any]], Int)] = [
        ("a tone update", [update("a")], 0),
        ("a Camera EV update", [update("a", camera: 0.5)], 1),
        ("two on one local", [update("a", camera: 0.5), brush, update("a", camera: 1)], 1),
        ("a white balance update", [update("a", white: "as_shot")], 1),
        ("one on each local", [update("a", camera: 0.5), update("b", camera: 0.5)], 2),
        ("a tone update and a create", [update("a"), create("c")], 1),
    ]
    for (name, operations, want) in cases {
        let got = try locals(saved, operations).0
        try require(got == want, "\(tag) \(name) over two saved tone locals: \(got), not \(want)")
    }
    print("PASS: develop charges each local once — two new locals with their updates are charged "
        + "as two, six at the cap of four; over two saved tone locals a tone update adds none, a "
        + "Camera EV or White balance change one per local")
}

/// "develop brush at the limit": with room for one more development and no second master, a
/// stroke over a shown development is admitted; a second local, which needs more, is refused,
/// taken back, and the card returns to the work before it.
func verifyDevelopBrushAtLimit() throws {
    let tag = "[develop brush at the limit]"
    let source = try developOpen(try developFixture("proxy.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    let master = UInt64(source.width * source.height * 8)
    var ballast: PrecisionEditPayload?
    var charge: UInt64 = 0
    var landed = 0
    var mask = ""
    func session(_ develop: RawDevelopWindowController) throws -> RawLocalDevelopSession {
        guard let session = develop.localSession else {
            throw ProbeFailure(description: "\(tag) the card has no local session")
        }
        return session
    }
    /// What the session asks for its next exact development (`RawLocalDevelopSession.poll`).
    func next(_ develop: RawDevelopWindowController,
              _ operations: [[String: Any]]) throws -> UInt64 {
        let state = try RawLocalWork.state(source, layer: 0)
        let request = try RawLocalWork.request(source: source, layer: 0,
            settings: develop.pendingSettings(), operations: operations, captured: state)
        let divisor = RawDevelopProxy.divisor(width: state.width, height: state.height)
        let pick = RawDevelopProxy.size(width: state.width, height: state.height, divisor: divisor)
        return request.scratchEstimate + 64 * 1024 * 1024
            + RawDevelopProxy.keptBytes(width: pick.width, height: pick.height, locals: 0, float: false)
    }
    var opened: UInt64 = 0
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Radial, over the saved development") { _, card in
            opened = try memoryRetained()
            try developPress(card, "raw-local-new-radial")
        },
        developStep("the radial drag") { develop, _ in
            try memoryGesture(develop, [CGPoint(x: 0.3, y: 0.3), CGPoint(x: 0.6, y: 0.6)])
        },
        developStep("Exposure, so the shown development is an image of its own") { _, card in
            try developSlide(card, "raw-local-tone-exposure", 1)
        },
        developStep("a stroke with no room for a second master") { develop, card in
            let operations = try session(develop).operations
            landed = operations.count
            mask = try session(develop).state.masks.first?.sha256() ?? ""
            charge = try next(develop, operations)
            let retained = try memoryRetained()
            let coverage = UInt64(source.width * source.height * 2)
            try require(retained >= opened + coverage + master,
                        "\(tag) the shown development is an image of its own: \(opened) to \(retained)")
            // The next job drops the candidate's image and keeps the local's coverage, so this
            // leaves it half an image of room; a frame that kept the image is half an image over.
            let limit = RasterResources.shared.workingLimit
            ballast = try .admitted(bytes: limit - charge - (opened + coverage) - master / 2)
            try developChoose(card, "raw-local-tool", 1)
            try memoryGesture(develop, (0...6).map { CGPoint(x: 0.7, y: 0.3 + 0.05 * Double($0)) })
        },
        ("the stroke lands; New Linear", { window in
            guard let develop = developController(window), let card = window.contentView,
                  try !session(develop).isUpdating else { return false }
            let status = try developStatus(card)
            try require(develop.previewIsReady, "\(tag) the stroke is developed: \(status)")
            let count = try session(develop).operations.count
            let painted = try session(develop).state.masks.first?.sha256() ?? ""
            try require(count == landed + 1 && painted != mask,
                        "\(tag) the stroke changed the local's mask")
            mask = painted
            landed = count
            try developPress(card, "raw-local-new-linear")
            return true
        }),
        developStep("a second local past the limit") { develop, _ in
            try memoryGesture(develop, [CGPoint(x: 0.5, y: 0.6), CGPoint(x: 0.5, y: 0.9)])
            let count = try session(develop).operations.count
            try require(count == landed + 1, "\(tag) the linear is asked for")
        },
        ("the refusal takes it back", { window in
            guard let develop = developController(window), let card = window.contentView,
                  try !session(develop).isUpdating else { return false }
            let status = try developStatus(card)
            try require(develop.previewIsReady && develop.applyButton?.isEnabled == true
                        && develop.workflowPanel?.canvas.preview != nil
                        && develop.workflowPanel?.showsStaleFrame == false,
                        "\(tag) the card is ready on the work before it: \(status)")
            try require(status.hasPrefix("This job needs more working memory")
                        && status.contains(RawLocalDevelopSession.takenBack),
                        "\(tag) the status says what was refused and taken back: \(status)")
            let state = try session(develop).state, count = try session(develop).operations.count
            let kept = try state.masks.first?.sha256()
            try require(count == landed && state.nodes.count == 1 && kept == mask,
                        "\(tag) the first local and its stroke are kept: \(state.nodes.count) locals")
            ballast = nil
            let list = try uiControl(card, id: "raw-local-list", as: NSPopUpButton.self)
            try require(list.isEnabled && list.numberOfItems == 2, "\(tag) the list holds Local 1")
            list.selectItem(at: 1)
            try uiSend(list, "raw-local-list")
            return true
        }),
        developStep("the next stroke") { develop, card in
            try developChoose(card, "raw-local-tool", 1)
            try memoryGesture(develop, [CGPoint(x: 0.2, y: 0.7), CGPoint(x: 0.3, y: 0.8)])
        },
        developStep("it lands, and the notice goes; Cancel") { develop, card in
            let status = try developStatus(card), count = try session(develop).operations.count
            try require(count == landed + 1 && !status.contains(RawLocalDevelopSession.takenBack),
                        "\(tag) the card takes the next stroke: \(status)")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    try require(document.doc === source && !document.isDocumentEdited,
                "\(tag) Cancel publishes nothing")
    print("PASS: develop brush at the limit — with room for one \(charge / 1_048_576) MiB "
        + "development and half a \(master / 1_048_576) MiB image, a stroke over a shown "
        + "development lands; a second local is refused and taken back, the card is ready on the "
        + "first local and its stroke, and the next stroke lands")
}

/// "develop stroke limit keeps the card": a stroke past what one session takes (256 KiB of
/// operations here, or 4,096 dabs) is refused with a sentence that asks for Apply, while the
/// frame, Apply and the strokes before it stand.
func verifyDevelopStrokeLimitKeepsCard() throws {
    let tag = "[develop stroke limit keeps the card]"
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    var strokes = 0
    /// One stroke across the picture at the smallest brush: about 1,640 dabs on 512 px.
    func stroke(_ develop: RawDevelopWindowController, _ y: Double) throws {
        try memoryGesture(develop, [CGPoint(x: 0.1, y: y), CGPoint(x: 0.9, y: y)])
        strokes += 1
    }
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Empty") { _, card in try developPress(card, "raw-local-new-empty") },
        developStep("the first stroke") { develop, card in
            try developSlide(card, "raw-local-radius", 0.5)
            try stroke(develop, 0.3)
        },
        developStep("the second") { develop, _ in try stroke(develop, 0.5) },
        developStep("the one past the limit; Cancel") { develop, card in
            guard let session = develop.localSession, let frame = develop.workflowPanel?.canvas.preview
            else { throw ProbeFailure(description: "\(tag) the card shows no frame") }
            let operations = session.operations.count
            try require(operations == 3, "\(tag) New Empty and two strokes landed: \(operations)")
            try stroke(develop, 0.7)
            try require(session.operations.count == operations, "\(tag) the third is not taken")
            let status = try developStatus(card)
            try require(status.hasPrefix("This Develop session exceeds its ")
                        && status.contains("Apply and reopen"), "\(tag) the sentence: \(status)")
            try require(develop.previewIsReady && develop.applyButton?.isEnabled == true
                        && session.result != nil && develop.localGesture?.enabled == true
                        && develop.workflowPanel?.canvas.preview?.afterDisplay === frame.afterDisplay,
                        "\(tag) the frame, Apply and the canvas stay as they were")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    print("PASS: develop stroke limit keeps the card — stroke \(strokes) passes the session's limit: it "
        + "is refused on the status line, and the frame, Apply and the two strokes before it stand")
}

/// A slider dragged and released: two moving values, a wait for the proxy frame, the release.
private func memoryDrag(_ id: String, _ value: Double) -> [ModalSteps.Step] {
    [
        developStep("\(id) moves") { develop, card in
            develop.motionOverride = true
            try developSlide(card, id, value / 2)
            try developSlide(card, id, value)
        },
        ("\(id) is released", { window in
            guard let develop = developController(window), let card = window.contentView,
                  let session = develop.localSession, !session.isUpdating else { return false }
            try require(session.showsProxy, "\(id) shows the proxy while it moves: "
                        + (try developStatus(card)))
            develop.motionOverride = false
            try developSlide(card, id, value)
            return true
        }),
    ]
}

/// "develop large brush" (opt-in: `DR_JOBS_PROBE_LARGE_RAW` names a 48 MP camera file and
/// `DR_WORKING_LIMIT_BYTES` is 8589934592, a 16 GB Mac's): the Develop Local video's steps, a
/// radial, a linear, two tone sliders on each and one Brush Add stroke, then Mask overlay off.
func verifyDevelopLargeBrush() throws {
    let tag = "[develop large brush]"
    guard let path = ProcessInfo.processInfo.environment["DR_JOBS_PROBE_LARGE_RAW"],
          !path.isEmpty else {
        throw ProbeFailure(description: "\(tag) DR_JOBS_PROBE_LARGE_RAW names no camera file")
    }
    try require(RasterResources.shared.workingLimit == 8 << 30,
                "\(tag) runs at an 8 GiB limit: \(RasterResources.shared.workingLimit)")
    let source = try developOpen(URL(fileURLWithPath: path))
    try require(source.width * source.height > 40_000_000,
                "\(tag) the file is over 40 MP: \(source.width) x \(source.height)")
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    var steps: [ModalSteps.Step] = [
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Radial") { _, card in try developPress(card, "raw-local-new-radial") },
        developStep("the radial") { develop, _ in
            try memoryGesture(develop, [CGPoint(x: 0.39, y: 0.12), CGPoint(x: 0.68, y: 0.5)])
        },
    ]
    steps += memoryDrag("raw-local-tone-exposure", -1.2)
    steps += memoryDrag("raw-local-tone-highlights", 80)
    steps += [
        developStep("New Linear") { _, card in try developPress(card, "raw-local-new-linear") },
        developStep("the linear") { develop, _ in
            try memoryGesture(develop, [CGPoint(x: 0.5, y: 0.71), CGPoint(x: 0.5, y: 0.96)])
        },
    ]
    steps += memoryDrag("raw-local-tone-exposure", 0.7)
    steps += memoryDrag("raw-local-tone-shadows", 50)
    var operations = 0
    steps += [
        developStep("Brush Add, one stroke") { develop, card in
            operations = develop.localSession?.operations.count ?? 0
            try developChoose(card, "raw-local-tool", 1)
            try developSlide(card, "raw-local-radius", 320)
            try memoryGesture(develop, (0..<12).map {
                CGPoint(x: 0.81, y: 0.49 + 0.28 * Double($0) / 11)
            })
        },
        ("the stroke lands; Mask overlay off", { window in
            guard let develop = developController(window), let card = window.contentView,
                  develop.localSession?.isUpdating == false else { return false }
            let status = try developStatus(card)
            try require(develop.previewIsReady
                        && develop.localSession?.operations.count == operations + 1,
                        "\(tag) the stroke is developed: \(status)")
            let overlay = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            overlay.state = .off
            try uiSend(overlay, "raw-local-overlay")
            return true
        }),
        developStep("Cancel") { _, card in try developCancel(card) },
    ]
    try ModalSteps(title: "Develop RAW", timeout: 180, steps: steps).run { controller.redevelopRaw(nil) }
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 60)
    print("PASS: develop large brush — on a \(source.width) x \(source.height) RAW at 8 GiB a "
        + "radial, a linear, two tone drags on each and a Brush Add stroke all develop")
}
