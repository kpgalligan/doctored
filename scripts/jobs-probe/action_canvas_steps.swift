import AppKit

// "canvas steps": the canvas a relative Action step is measured from after a command that changes
// the canvas (ActionGeometry+Canvas.swift). Each command below is recorded as the app commits it,
// with a rectangular selection after it; the selection, made relative and played on the document as
// it was, lands where it was recorded. Trim and Reveal All record the canvas they left; the others'
// arguments give it. In the Actions window, Geometry on a step after a Trim with no recorded canvas
// refuses and names the step, and applies once that step has `canvas_after`.

private let canvasCases: [(name: String, records: Bool, run: (EditorViewController) -> Void)] = [
    ("Crop", false, { $0.document?.applyEdit(
        "Crop", record: .step("crop", ["x": 4, "y": 6, "width": 40, "height": 30]),
        changesCanvasGeometry: true) { try $0.cropped(x: 4, y: 6, w: 40, h: 30) } }),
    ("Perspective Crop", false, { controller in
        controller.canvas.perspectiveCropSession.corners = [
            CGPoint(x: 5, y: 4), CGPoint(x: 50, y: 6), CGPoint(x: 52, y: 40), CGPoint(x: 6, y: 38)]
        controller.commitPerspectiveCrop()
    }),
    ("Straighten Layer with Crop", false, { $0.straightenCropWithRuler(
        RulerMeasurement(start: CGPoint(x: 0, y: 10), end: CGPoint(x: 60, y: 16))) }),
    ("Trim", true, { $0.commitTrim(basis: .topLeft, edges: [.top, .bottom, .left, .right]) }),
    ("Reveal All", true, { $0.revealAllCanvas(nil) }),
]

/// White with a dark block, on a canvas smaller than its layer.
private func canvasFixture(_ kind: String) throws -> ImageDocument {
    let document = try modeFixture(kind)
    _ = try agentOK("fill_selection", document, ["color": "#FFFFFF"])
    _ = try agentOK("select_rect", document, ["x": 16, "y": 12, "width": 24, "height": 20])
    _ = try agentOK("fill_selection", document, ["color": "#203040"])
    _ = try agentOK("deselect", document)
    _ = try agentOK("canvas_size", document, ["width": 56, "height": 44])
    return document
}

private func canvasSelection(_ document: ImageDocument) throws -> String {
    "\(try agentOK("get_selection", document)["bounds"] ?? "none")"
}

func verifyCanvasSteps() throws {
    let tag = "[canvas steps]"
    var problems: [String] = []
    for kind in ["rgb8", "rgb16"] {
        for (name, records, run) in canvasCases {
            let document = try canvasFixture(kind)
            defer { document.close() }
            let controller = try editor(document)
            ActionRecorder.shared.start()
            run(controller)
            guard let doc = document.doc, (doc.width, doc.height) != (56, 44) else {
                _ = ActionRecorder.shared.stop()
                problems.append("[\(kind) \(name)] left the canvas as it was")
                continue
            }
            let left = (width: doc.width, height: doc.height)
            _ = try agentOK("select_rect", document, [
                "x": left.width / 4, "y": left.height / 3,
                "width": left.width / 2, "height": left.height / 2])
            let want = try canvasSelection(document)
            _ = ActionRecorder.shared.stop()
            var action = ActionRecorder.shared.recording(named: "Canvas Probe")
            ActionRecorder.shared.replaceSteps([])
            guard action.steps.count == 2 else {
                problems.append("[\(kind) \(name)] recorded \(action.steps.map(\.tool))")
                continue
            }
            let kept = action.steps[0].canvasAfter
            if records ? kept.map({ $0 == left }) != true : kept != nil {
                problems.append("[\(kind) \(name)] recorded canvas_after "
                    + "\(kept.map { "\($0)" } ?? "nil"), left \(left)")
            }
            action.steps[1].geometry = .relative
            let fresh = try canvasFixture(kind)
            defer { fresh.close() }
            let report = ActionPlayer.run(action, on: fresh)
            let got = try canvasSelection(fresh)
            if !report.ok || got != want {
                problems.append("[\(kind) \(name)] played: \(report.text()), selection \(got), "
                    + "want \(want)")
            }
        }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    try canvasStepsWindow(tag)
    print("PASS: canvas steps — a relative step after Crop, Perspective Crop, Straighten Layer with "
        + "Crop, Trim and Reveal All lands where it was recorded, at 8 and 16 bits, and the Actions "
        + "window refuses one measured from a canvas nobody recorded")
}

/// Actions window ▸ a step's Geometry ▸ Relative, after a Trim with and without its canvas.
private func canvasStepsWindow(_ tag: String) throws {
    let name = "Canvas Window Probe"
    defer { try? ActionLibrary.delete(name) }
    guard let window = ActionsWindowController.shared.contentViewController
            as? ActionsViewController else {
        throw ProbeFailure(description: "\(tag) the Actions window's controller")
    }
    _ = window.view
    for known in [false, true] {
        try? ActionLibrary.delete(name)
        var trim: [String: Any] = ["tool": "trim", "arguments": [String: Any]()]
        if known { trim["canvas_after"] = ["width": 20, "height": 10] }
        let object: [String: Any] = [
            Action.fileKey: 1, "name": name, "recorded_canvas": ["width": 40, "height": 30],
            "steps": [trim, ["tool": "select_rect",
                             "arguments": ["x": 1, "y": 1, "width": 5, "height": 5]]],
        ]
        let bundle = directory.appendingPathComponent("canvas-probe.draction", isDirectory: true)
        try? FileManager.default.removeItem(at: bundle)
        try FileManager.default.createDirectory(at: bundle, withIntermediateDirectories: true)
        try JSONSerialization.data(withJSONObject: object)
            .write(to: bundle.appendingPathComponent("action.json"))
        window.importActionBundle(at: bundle)
        guard let table = uiViews(window.view, as: NSTableView.self)
            .first(where: { $0.numberOfRows == 2 }) else {
            throw ProbeFailure(description: "\(tag) the window's step table")
        }
        table.selectRowIndexes(IndexSet(integer: 1), byExtendingSelection: false)
        let item = NSMenuItem(title: "Relative", action: nil, keyEquivalent: "")
        item.representedObject = GeometryMode.relative
        AutomationAlerts.reset()
        window.setStepGeometry(item)
        let said = AutomationAlerts.recorded.map(\.informativeText).joined()
        let saved = ActionLibrary.action(named: name)?.steps.last?.geometry
        if known {
            try require(saved == .relative && said.isEmpty, "\(tag) with canvas_after: \(said)")
        } else {
            try require(saved == .absolute && said.contains("step 1 (\"trim\")")
                            && said.contains("JSON editor"), "\(tag) without canvas_after: \(said)")
        }
    }
}
