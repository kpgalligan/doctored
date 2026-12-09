import AppKit

// "remove accumulation": the Remove tool with "Remove after each stroke" OFF.
// Held strokes leave the document unchanged; ✓ on a pixel-locked layer refuses and keeps both
// strokes held (✓ stays enabled); ✓ after unlocking is exactly one undo step that restores the
// base; Return applies too; ✕ and Escape leave no step and no held strokes; a tool change
// drops them. Mode: Content-Aware, so the case needs no model.
//
// "remove running strokes": a Remove job's strokes stay marked until it ends, and come back as
// held strokes when it ends stale or failed. "remove kept model": the Model job's network is
// loaded once for the jobs after it and dropped with the model on disk (SKIP without MI-GAN in the
// fixture store).

/// The Remove options for the case, restored afterwards (`withPatchOptions`' pattern).
private func withRemoveAccumulationOptions(_ body: () throws -> Void) throws {
    let store = ToolOptionsStore.shared
    let saved = (store.remove, store.removeTool)
    defer { (store.remove, store.removeTool) = saved }
    var tip = PaintToolOptions()
    tip.sample = .current
    tip.outputToNewLayer = false
    store.remove = tip
    var options = RemoveToolOptions()
    options.mode = .contentAware
    options.removeAfterEachStroke = false
    store.removeTool = options
    try body()
}

private let accumulationStrokes = [
    RemoveSession.Result(points: [CGPoint(x: 120, y: 100), CGPoint(x: 160, y: 100)], size: 16),
    RemoveSession.Result(points: [CGPoint(x: 260, y: 200), CGPoint(x: 260, y: 230)], size: 12),
]

private func holdBoth(_ controller: EditorViewController, _ tag: String) throws {
    for stroke in accumulationStrokes { controller.removeStrokeCommitted(stroke) }
    try require(controller.canvas.removeSession.pending.count == 2 && DocumentJobs.active == nil,
                "[remove accumulation] \(tag): both strokes are held and no job started")
}

private func returnKey() -> NSEvent? {
    NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [],
                     timestamp: ProcessInfo.processInfo.systemUptime,
                     windowNumber: 0, context: nil, characters: "\r",
                     charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)
}

/// The held strokes' Apply as one job: completed, a new document, nothing held.
private func appliedJob(_ document: ImageDocument, _ controller: EditorViewController,
                        from base: RasterDocument, _ tag: String) throws {
    guard let job = DocumentJobs.active, job.title == "Remove" else {
        throw ProbeFailure(description: "[remove accumulation] \(tag) started no Remove job")
    }
    try require(!controller.canvas.removeSession.hasPending,
                "[remove accumulation] \(tag): the strokes are no longer held once the job runs")
    try pumpUntil({ job.state != "running" })
    try require(job.state == "completed" && document.doc !== base,
                "[remove accumulation] \(tag) completed: \(job.report)")
    try require(job.details["covered_pixels"] as? Int ?? 0 > 0,
                "[remove accumulation] \(tag) covered pixels: \(job.details)")
    document.undoManager?.undo()
    try require(document.doc === base && document.undoManager?.canUndo != true,
                "[remove accumulation] \(tag) is exactly one undo step restoring the base")
}

func verifyRemoveAccumulation() throws {
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    controller.selectTool(.remove)
    try withRemoveAccumulationOptions {
        guard let base = document.doc else { throw ProbeFailure(description: "No Remove base") }

        // (a) Held strokes change nothing and record nothing.
        try holdBoth(controller, "(a)")
        try require(document.doc === base && document.undoManager?.canUndo != true,
                    "[remove accumulation] (a) held strokes leave the document unchanged")

        // (b) ✓ on a pixel-locked layer refuses and keeps both strokes held.
        _ = try agentOK("set_layer_lock", document, ["layer": 0, "locks": ["pixels"]])
        guard let locked = document.doc else { throw ProbeFailure(description: "Lock fixture") }
        AutomationAlerts.reset()
        controller.applyPendingRemove()
        try require(document.doc === locked && DocumentJobs.active == nil,
                    "[remove accumulation] (b) ✓ on a locked layer starts nothing")
        try require(AutomationAlerts.recorded.count == 1,
                    "[remove accumulation] (b) the lock refusal is one alert: "
                        + "\(AutomationAlerts.recorded)")
        try require(controller.canvas.removeSession.pending.count == 2,
                    "[remove accumulation] (b) the refused ✓ keeps both strokes held (✓ enabled)")

        // (c) ✓ after unlocking: one job, one undo step back to the unlocked base.
        _ = try agentOK("set_layer_lock", document, ["layer": 0, "locks": [String]()])
        guard let unlocked = document.doc else { throw ProbeFailure(description: "Unlock") }
        document.undoManager?.removeAllActions()
        controller.applyPendingRemove()
        try appliedJob(document, controller, from: unlocked, "(c) ✓")

        // (d) Return applies the held strokes the same way.
        try holdBoth(controller, "(d)")
        guard let enter = returnKey(), let escape = escapeKey() else {
            throw ProbeFailure(description: "Key fixtures")
        }
        controller.canvas.keyDown(with: enter)
        try appliedJob(document, controller, from: unlocked, "(d) Return")

        // (e) ✕ and Escape drop the strokes, leaving no step.
        try holdBoth(controller, "(e)")
        controller.cancelPendingRemove()
        try require(!controller.canvas.removeSession.hasPending && document.doc === unlocked
                    && document.undoManager?.canUndo != true,
                    "[remove accumulation] (e) ✕ leaves no step and no held strokes")
        try holdBoth(controller, "(e) Escape")
        controller.canvas.keyDown(with: escape)
        try require(!controller.canvas.removeSession.hasPending && document.doc === unlocked
                    && document.undoManager?.canUndo != true,
                    "[remove accumulation] (e) Escape leaves no step and no held strokes")

        // (f) A tool change drops them.
        try holdBoth(controller, "(f)")
        controller.selectTool(.select)
        try require(!controller.canvas.removeSession.hasPending && document.doc === unlocked,
                    "[remove accumulation] (f) a tool change drops the held strokes")
        controller.selectTool(.remove)
    }
    print("PASS: remove accumulation — with Remove after each stroke off two held strokes leave "
        + "the document unchanged; ✓ on a locked layer refuses and keeps both held; ✓ after "
        + "unlocking and Return are each exactly one undo step restoring the base; ✕ and Escape "
        + "leave no step and no held strokes; a tool change drops them")
}

// MARK: - "remove running strokes"

/// The alpha `removeSession` draws at `point`, 0…255, in a clear bitmap of the fixture's size:
/// about 128 under a held stroke, less under a stroke whose job runs, 0 for no mark.
private func removeMark(_ controller: EditorViewController, _ point: CGPoint) throws -> Int {
    let width = 400, height = 300
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        throw ProbeFailure(description: "No mark bitmap")
    }
    // Canvas coordinates: row 0 is the top.
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: 1, y: -1)
    controller.canvas.removeSession.draw(in: context, magnification: 1)
    guard let data = context.data else { throw ProbeFailure(description: "No mark bytes") }
    return Int(data.load(fromByteOffset: (Int(point.y) * width + Int(point.x)) * 4 + 3, as: UInt8.self))
}

private let heldMark = 110...145
private let runningMark = 30...90
private let noMark = 0...0

private let lateStroke = RemoveSession.Result(
    points: [CGPoint(x: 70, y: 250), CGPoint(x: 90, y: 250)], size: 14)
/// Canvas points under the middle of `accumulationStrokes`' two strokes and of `lateStroke`.
private let firstCentre = CGPoint(x: 140, y: 100), secondCentre = CGPoint(x: 260, y: 215)
private let lateCentre = CGPoint(x: 80, y: 250)

private func requireMark(_ controller: EditorViewController, _ point: CGPoint,
                         _ expected: ClosedRange<Int>, _ what: String) throws {
    let mark = try removeMark(controller, point)
    try require(expected.contains(mark),
                "\(what): the mark's alpha at \(point) is \(mark), not in \(expected)")
}

/// The Remove job `body` starts.
private func startedRemove(_ body: () -> Void) throws -> DocumentJob {
    AutomationAlerts.reset()
    body()
    guard let job = DocumentJobs.active, job.title == "Remove" else {
        throw ProbeFailure(description: "no Remove job started: \(AutomationAlerts.recorded)")
    }
    return job
}

private func requireEnd(_ job: DocumentJob, _ state: String, alerts: Int = 0) throws {
    try pumpUntil({ job.state != "running" })
    try require(job.state == state, "the job ended \(job.state), not \(state): \(job.report)")
    try require(AutomationAlerts.recorded.count == alerts,
                "\(alerts) alert(s) expected: \(AutomationAlerts.recorded)")
}

/// Changes the document under the running job, so that it ends `stale`.
private func renameUnderJob(_ document: ImageDocument) {
    let name = "Changed \(document.revision)"
    withUndoGroup(document.undoManager) {
        document.applyEdit("Rename", record: .notACommand) { try $0.withLayerName(0, name) }
    }
}

private func heldPoints(_ controller: EditorViewController) -> [[CGPoint]] {
    controller.canvas.removeSession.pending.map(\.points)
}

/// The job completes as one undo step back to `base`, leaving no mark and nothing held.
private func requireOneStep(_ document: ImageDocument, _ controller: EditorViewController,
                            _ job: DocumentJob, from base: RasterDocument) throws {
    try requireEnd(job, "completed")
    for centre in [firstCentre, secondCentre, lateCentre] {
        try requireMark(controller, centre, noMark, "once the fill has landed")
    }
    try require(heldPoints(controller).isEmpty, "nothing is held once the fill has landed")
    try require(document.doc !== base, "the fill changed the document")
    document.undoManager?.undo()
    try require(document.doc === base && document.undoManager?.canUndo != true,
                "the fill is exactly one undo step")
}

/// A scratch store where the Remove model reads as ready (its marker and an empty compiled
/// folder), so a Model job starts and fails when it loads the model.
private func unloadableRemoveStore() throws -> ModelStore {
    let store = ModelStore(
        directory: directory.appendingPathComponent("model-stores/remove-unloadable"),
        catalog: ModelCatalog.entries)
    guard let entry = ModelCatalog.entry(capability: RemoveModelRun.capability),
          let package = entry.packages.first else {
        throw ProbeFailure(description: "No Remove model in the catalogue")
    }
    try FileManager.default.createDirectory(
        at: store.compiledLocation(entry, package: package), withIntermediateDirectories: true)
    try JSONSerialization.data(withJSONObject: [
        "version": entry.version, "files": entry.files.map(\.sha256),
    ]).write(to: store.versionDirectory(entry).appendingPathComponent("verified.json"))
    try require(store.state(entry.id) == .ready,
                "the hand-made store is ready: \(store.state(entry.id))")
    return store
}

/// "remove running strokes": a Remove job's strokes stay marked, quieter than held ones, until
/// it ends, and come back as held strokes when it ends stale or failed. Each section has its own
/// document and reports its own failure. Content-Aware but for "Model job fails".
func verifyRemoveRunningStrokes() throws {
    var failures: [String] = []
    func section(_ name: String, _ body: (ImageDocument, EditorViewController) throws -> Void) {
        do {
            let document = try fixture(width: 400, height: 300)
            defer { document.close() }
            let controller = try editor(document)
            controller.selectTool(.remove)
            do { try withRemoveAccumulationOptions { try body(document, controller) } } catch {
                failures.append("\(name): \(error)")
                DocumentJobs.active?.control.cancel()
                try pumpUntil({ DocumentJobs.active == nil })
            }
        } catch { failures.append("\(name): \(error)") }
    }
    func removeAfterEachStroke() { ToolOptionsStore.shared.removeTool.removeAfterEachStroke = true }
    func base(_ document: ImageDocument) throws -> RasterDocument {
        document.undoManager?.removeAllActions()
        guard let doc = document.doc else { throw ProbeFailure(description: "No base") }
        return doc
    }
    let first = accumulationStrokes[0], second = accumulationStrokes[1]

    section("one stroke completes") { document, controller in
        removeAfterEachStroke()
        let before = try base(document)
        let job = try startedRemove { controller.removeStrokeCommitted(first) }
        try requireMark(controller, firstCentre, runningMark, "while the job runs")
        try require(heldPoints(controller).isEmpty, "a running stroke is not held")
        try requireOneStep(document, controller, job, from: before)
    }
    section("two held strokes complete") { document, controller in
        let before = try base(document)
        try holdBoth(controller, "running")
        try requireMark(controller, firstCentre, heldMark, "while held")
        let job = try startedRemove { controller.applyPendingRemove() }
        try requireMark(controller, firstCentre, runningMark, "while the job runs")
        try requireMark(controller, secondCentre, runningMark, "while the job runs")
        try require(heldPoints(controller).isEmpty, "running strokes are not held")
        try requireOneStep(document, controller, job, from: before)
    }
    // A single stroke that comes back is a held stroke: ✓ retries it, and the next stroke joins it.
    for joins in [false, true] {
        section(joins ? "one stale stroke and the next" : "one stale stroke and ✓") { document, controller in
            removeAfterEachStroke()
            let job = try startedRemove { controller.removeStrokeCommitted(first) }
            renameUnderJob(document)
            try requireMark(controller, firstCentre, runningMark, "while the job runs")
            try requireEnd(job, "stale", alerts: 1)
            try require(heldPoints(controller) == [first.points], "the stale stroke is held again")
            try requireMark(controller, firstCentre, heldMark, "once the stroke is held again")
            let before = try base(document)
            let retry = try startedRemove {
                if joins { controller.removeStrokeCommitted(second) } else { controller.applyPendingRemove() }
            }
            try requireMark(controller, firstCentre, runningMark, "on the retry")
            try requireMark(controller, secondCentre, joins ? runningMark : noMark, "on the retry")
            try requireOneStep(document, controller, retry, from: before)
        }
    }
    section("held strokes go stale") { document, controller in
        try holdBoth(controller, "stale")
        let job = try startedRemove { controller.applyPendingRemove() }
        controller.removeStrokeCommitted(lateStroke)
        try requireMark(controller, firstCentre, runningMark, "while the job runs")
        try requireMark(controller, lateCentre, heldMark, "a stroke painted while the job runs")
        renameUnderJob(document)
        try requireEnd(job, "stale", alerts: 1)
        try require(heldPoints(controller) == [first.points, second.points, lateStroke.points],
                    "the job's strokes are held again, before the one held meanwhile: "
                    + "\(heldPoints(controller))")
        for centre in [firstCentre, secondCentre, lateCentre] {
            try requireMark(controller, centre, heldMark, "once the strokes are held again")
        }
        let before = try base(document)
        let retry = try startedRemove { controller.applyPendingRemove() }
        try requireOneStep(document, controller, retry, from: before)
    }
    section("tool change") { document, controller in
        removeAfterEachStroke()
        let job = try startedRemove { controller.removeStrokeCommitted(first) }
        controller.selectTool(.select)
        try requireMark(controller, firstCentre, runningMark, "under another tool while the job runs")
        controller.selectTool(.remove)
        try requireMark(controller, firstCentre, runningMark, "under Remove again while the job runs")
        renameUnderJob(document)
        try requireEnd(job, "stale", alerts: 1)
        try requireMark(controller, firstCentre, noMark, "once the job ended after a tool change")
        try require(heldPoints(controller).isEmpty, "a tool change drops the running strokes for good")
    }
    section("canvas size change") { document, controller in
        try holdBoth(controller, "resize")
        let job = try startedRemove { controller.applyPendingRemove() }
        controller.removeStrokeCommitted(lateStroke)
        try requireMark(controller, firstCentre, runningMark, "while the job runs")
        withUndoGroup(document.undoManager) {
            document.applyEdit("Canvas Size", record: .notACommand, changesCanvasGeometry: true) {
                try $0.canvasResized(w: 420, h: 300, originX: 0, originY: 0)
            }
        }
        for centre in [firstCentre, secondCentre, lateCentre] {
            try requireMark(controller, centre, noMark, "as soon as the canvas changed size")
        }
        try requireEnd(job, "stale", alerts: 1)
        try requireMark(controller, firstCentre, noMark, "once the job ended on the resized canvas")
        try require(heldPoints(controller).isEmpty, "nothing is held on the resized canvas")
    }
    section("cancel") { document, controller in
        let before = try base(document)
        try holdBoth(controller, "cancel")
        let job = try startedRemove { controller.applyPendingRemove() }
        try requireMark(controller, firstCentre, runningMark, "while the job runs")
        job.control.cancel()
        try requireEnd(job, "cancelled")
        try requireMark(controller, firstCentre, noMark, "once cancelled")
        try require(heldPoints(controller).isEmpty && document.doc === before,
                    "a cancelled job drops its strokes and changes nothing")
    }
    section("Model job fails") { _, controller in
        let previous = ModelStore.shared
        ModelStore.shared = try unloadableRemoveStore()
        defer { ModelStore.shared = previous }
        removeAfterEachStroke()
        ToolOptionsStore.shared.removeTool.mode = .model
        let job = try startedRemove { controller.removeStrokeCommitted(first) }
        try requireMark(controller, firstCentre, runningMark, "while the Model job runs")
        try requireEnd(job, "failed", alerts: 1)
        try require(heldPoints(controller) == [first.points], "the failed job's stroke is held again")
        try requireMark(controller, firstCentre, heldMark, "once the failed job's stroke is held again")
    }
    // The 64-stroke cap counts the running strokes, which a job may give back.
    var session = RemoveSession()
    session.beginRun(Array(repeating: first, count: RemoveSession.maximumPendingStrokes), held: false)
    if session.hold(second) || session.hasPending {
        failures.append("the cap: a stroke was held beside \(session.running.count) running ones")
    }
    session.endRun(givingBack: false)
    if !session.hold(second) { failures.append("the cap: no stroke was held once the job had ended") }
    try require(failures.isEmpty, "[remove running strokes] " + failures.joined(separator: "; "))
    print("PASS: remove running strokes — one stroke and two held ones stay marked, quieter than held "
        + "strokes, until their one-step fill lands; a stale job and a failed Model job give them back "
        + "as held strokes, before one held meanwhile, with one alert, and ✓ or the next stroke fills "
        + "them; after a tool change the mark goes with the job for good; a canvas size change drops it "
        + "at once; a cancel drops the strokes; no stroke is held beside 64 running ones")
}

// MARK: - "remove kept model"

/// Two Model jobs from the canvas and one `remove_stroke` load the model once in all, and deleting
/// the model in the store drops the kept one. The fixture store's MI-GAN is copied first: the
/// fixture is read in place and never deleted from.
func verifyRemoveKeptModel() throws {
    let tag = "[remove kept model]"
    let fixtures = URL(fileURLWithPath: ProcessInfo.processInfo.environment["DR_JOBS_PROBE_FIXTURES"]
        ?? (NSHomeDirectory() + "/devel/doctored-fixtures")).appendingPathComponent("models")
    let source = ModelStore(directory: fixtures, catalog: ModelCatalog.entries)
    guard let entry = ModelCatalog.entry(capability: RemoveModelRun.capability),
          source.state(entry.id) == .ready else {
        print("SKIP: remove kept model — no ready Remove model in the fixture store at \(fixtures.path)")
        return
    }
    let store = ModelStore(directory: directory.appendingPathComponent("model-stores/remove-kept"),
                           catalog: ModelCatalog.entries)
    let folder = source.modelDirectory(entry.id)
    try FileManager.default.createDirectory(at: store.directory, withIntermediateDirectories: true)
    try FileManager.default.copyItem(
        at: folder, to: store.directory.appendingPathComponent(folder.lastPathComponent))
    let previous = ModelStore.shared
    ModelStore.shared = store
    defer { ModelStore.shared = previous }
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    controller.selectTool(.remove)
    try withRemoveAccumulationOptions {
        ToolOptionsStore.shared.removeTool.mode = .model
        ToolOptionsStore.shared.removeTool.removeAfterEachStroke = true
        let loads = RemoveModelRun.modelLoads
        for stroke in accumulationStrokes {
            let job = try startedRemove { controller.removeStrokeCommitted(stroke) }
            try requireEnd(job, "completed")
        }
        let afterCanvas = RemoveModelRun.modelLoads - loads
        _ = try agentOK("remove_stroke", document, ["points": [[70, 250], [90, 250]], "size": 14,
                                                    "mode": "model"])
        let afterAgent = RemoveModelRun.modelLoads - loads
        try require(afterCanvas == 1 && afterAgent == 1,
                    "\(tag) two canvas jobs loaded the model \(afterCanvas) time(s), and \(afterAgent) "
                    + "with a remove_stroke after them, not once")
        try require(RemoveModelRun.keepsModel, "\(tag) the model is kept after the jobs")
        try store.delete(entry.id)
        try require(!RemoveModelRun.keepsModel, "\(tag) deleting the model drops the kept one")
    }
    print("PASS: \(tag) two canvas jobs and one remove_stroke loaded the model once, and deleting it in "
        + "the store dropped the kept one")
}
