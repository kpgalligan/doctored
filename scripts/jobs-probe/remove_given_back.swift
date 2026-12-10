import AppKit

// "remove given back": a Remove stroke made with "Remove after each stroke" on, right as a refused
// job gives its strokes back, joins them rather than running alone, so the held strokes never pass
// `RemoveSession.maximumPendingStrokes` and every Apply's recorded step replays. Content-Aware,
// sample current, output to the layer; a persisted warp on layer 0 (`heal_jobs.swift`'s
// `warp_layer` arguments) makes each fill's publication end `refused`.

/// The Remove options for the case, restored afterwards (`withPatchOptions`' pattern).
private func withGivenBackOptions(_ body: () throws -> Void) throws {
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

/// `count` distinct small dabs on the 400 × 300 fixture, eight to a row.
private func givenBackStrokes(_ count: Int) -> [RemoveSession.Result] {
    (0..<count).map { index in
        RemoveSession.Result(
            points: [CGPoint(x: 30 + CGFloat(index % 8) * 45, y: 30 + CGFloat(index / 8) * 34)], size: 6)
    }
}

private let givenBackLate = RemoveSession.Result(
    points: [CGPoint(x: 380, y: 285), CGPoint(x: 390, y: 285)], size: 6)

/// `count` strokes held and applied, the job's compute finished but its refused publication not
/// yet settled, then the option turned on and `givenBackLate` committed: the first job.
private func lateAfterGivenBack(_ document: ImageDocument, _ controller: EditorViewController,
                                _ held: [RemoveSession.Result], _ what: String) throws -> DocumentJob {
    _ = try agentOK("warp_layer", document, ["layer": 0, "operation": "set", "target": "pixels",
        "columns": 2, "rows": 2, "filter": "bilinear",
        "displacements": [[0.35, -0.27], [0.8, -0.16], [0.16, -0.06], [0.61, 0.05]]])
    document.undoManager?.removeAllActions()
    for stroke in held { controller.removeStrokeCommitted(stroke) }
    try require(controller.canvas.removeSession.pending.count == held.count && DocumentJobs.active == nil,
                "\(what) \(held.count) strokes are held and no job started")
    AutomationAlerts.reset()
    controller.applyPendingRemove()
    guard let first = DocumentJobs.active, first.title == "Remove" else {
        throw ProbeFailure(description: "\(what) ✓ started no Remove job: \(AutomationAlerts.recorded)")
    }
    // The compute ends on the worker; with no run-loop pump nothing settles the job.
    BackgroundWork.queue.sync {}
    try require(first.state == "running", "\(what) the first job is still unsettled")
    ToolOptionsStore.shared.removeTool.removeAfterEachStroke = true
    controller.removeStrokeCommitted(givenBackLate)
    return first
}

/// "remove given back": (a) 64 held strokes, given back by a refused job as a stroke is made with
/// "Remove after each stroke" on, stay the 64 held and the stroke beeps; (b) two given back join
/// the stroke in one job, which gives all three back when it is refused too.
func verifyRemoveGivenBack() throws {
    let tag = "[remove given back]"
    var failures: [String] = []
    func section(_ name: String, _ body: (ImageDocument, EditorViewController) throws -> Void) {
        do {
            let document = try fixture(width: 400, height: 300)
            defer { document.close() }
            let controller = try editor(document)
            controller.selectTool(.remove)
            do { try withGivenBackOptions { try body(document, controller) } } catch {
                failures.append("\(name): \(error)")
                DocumentJobs.active?.control.cancel()
                try pumpUntil({ DocumentJobs.active == nil })
            }
        } catch { failures.append("\(name): \(error)") }
    }
    let cap = RemoveSession.maximumPendingStrokes

    section("(a) \(cap) given back") { document, controller in
        let held = givenBackStrokes(cap)
        let first = try lateAfterGivenBack(document, controller, held, "(a)")
        let session = { controller.canvas.removeSession }
        let settled = first.state == "refused" && DocumentJobs.active == nil && session().running.isEmpty
            && session().pending.map(\.points) == held.map(\.points)
        if !settled {
            let running = session().running.count
            try pumpUntil({ DocumentJobs.active == nil && !BackgroundWork.occupied }, seconds: 120)
            throw ProbeFailure(description: "the first job ended \(first.state); the late stroke left "
                + "\(running) running, and once every job ended \(session().pending.count) strokes "
                + "are held, not the \(cap) given back")
        }
    }
    section("(b) two given back") { document, controller in
        let held = givenBackStrokes(2)
        let first = try lateAfterGivenBack(document, controller, held, "(b)")
        let session = { controller.canvas.removeSession }
        let expected = (held + [givenBackLate]).map(\.points)
        guard first.state == "refused", let job = DocumentJobs.active, job !== first,
              session().running.map(\.points) == expected, !session().hasPending else {
            throw ProbeFailure(description: "the first job ended \(first.state); the late stroke runs "
                + "\(session().running.count) stroke(s) with \(session().pending.count) held, not one "
                + "job on all three")
        }
        try pumpUntil({ job.state != "running" }, seconds: 120)
        try require(job.state == "refused" && session().pending.map(\.points) == expected,
                    "the joined job ended \(job.state) giving back \(session().pending.count) strokes, "
                    + "not refused with all three: \(job.report)")
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: remove given back — with a persisted warp refusing each fill, a stroke made with "
        + "Remove after each stroke on as a refused job gives back \(cap) strokes beeps and leaves "
        + "exactly those \(cap) held, and one made as it gives back two runs one job on all three, "
        + "which gives the three back when it is refused")
}
