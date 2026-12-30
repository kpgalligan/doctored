import AppKit

// A layer mask reaches the whole canvas after the canvas grew: a Reveal All mask, from the menu and
// from `add_layer_mask`, hides nothing there, and a stroke, a fill or a gradient on any mask changes
// it there. In every kind of document, on a raster layer, a group and an adjustment layer.

/// The kind of entry that holds the mask; one case each, so they can run side by side.
enum GrownMaskEntry: String { case raster, group, adjustment }

/// "raster / group / adjustment masks reach a grown canvas" (the header). The oracle is the same
/// document with the canvas grown before the mask was made, so its mask covers the new area already.
func verifyMasksReachGrownCanvas(_ entry: GrownMaskEntry) throws {
    var problems: [String] = []
    for kind in modeFixtureNames {
        do { try checkGrownMasks(kind, entry) { problems.append("[\(kind)] \($0)") } }
        catch { problems.append("[\(kind)] \(error)") }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  " + problems.joined(separator: "\n  "))
    print("PASS: \(entry) masks reach a grown canvas — Reveal All from the menu and add_layer_mask hides "
        + "nothing in the new area, and strokes, fills and gradients change the mask there as if it had "
        + "been made afterwards, in " + modeFixtureNames.joined(separator: ", "))
}

/// One document per kind: every step returns to its start by undo.
private func checkGrownMasks(_ kind: String, _ entry: GrownMaskEntry,
                             problem: (String) -> Void) throws {
    let document = try modeFixture(kind)
    defer { document.close() }
    let controller = try editor(document)
    let index = entry == .raster ? 0 : 1
    switch entry {
    case .raster: break
    case .group: _ = try agentOK("group_layers", document, ["layers": [0]])
    case .adjustment:
        _ = try agentOK("add_adjustment_layer", document, ["op": "levels", "params": ["gamma": 2.5]])
        _ = try agentOK("remove_layer_mask", document, ["layer": 1])
    }
    _ = try agentOK("set_active_layer", document, ["index": index])
    guard let start = document.doc else { throw ProbeFailure(description: "no document") }

    func restore(_ to: RasterDocument) throws {
        while document.doc !== to, document.undoManager?.canUndo == true { document.undoManager?.undo() }
        try require(document.doc === to, "undo restores the document")
    }
    func pixels() throws -> Data { try setState(document).pixels }
    func grow() throws {
        _ = try agentOK("canvas_size", document, ["width": 128, "height": 96, "anchor": "top-left"])
        _ = try agentOK("select_all", document)
        _ = try agentOK("fill_selection", document, ["layer": 0, "color": "#808080"])
        _ = try agentOK("deselect", document)
        _ = try agentOK("set_active_layer", document, ["index": index])
    }
    func mask(_ kind: String) throws {
        _ = try agentOK("add_layer_mask", document, ["layer": index, "kind": kind])
    }

    try grow()
    let bare = try pixels()
    try restore(start)
    controller.addLayerMaskRevealAll(nil)
    try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
    try require(document.doc.layerHasMask(index), "the menu made a mask: \(uiAlerts())")
    try grow()
    if try pixels() != bare { problem("Reveal All from the menu hides part of the new area") }
    try restore(start)

    // Each edit in the new area alone, white over Hide All and black over Reveal All. A group and
    // an adjustment layer share the raster's write paths, so they take one edit of each path.
    let names = entry == .raster ? ["stroke", "canvas", "fill", "bucket", "gradient"] : ["stroke", "fill"]
    func edit(_ name: String, white: Bool) throws {
        let gray = white ? "#ffffff" : "#000000"
        func selected(_ tool: String, _ arguments: [String: Any]) throws {
            _ = try agentOK("select_rect", document, ["x": 70, "y": 54, "width": 40, "height": 30])
            _ = try agentOK(tool, document,
                            arguments.merging(["layer": index, "target": "mask"]) { first, _ in first })
            _ = try agentOK("deselect", document)
        }
        switch name {
        case "stroke":
            _ = try agentOK(white ? "brush_stroke" : "eraser_stroke", document,
                            ["layer": index, "target": "mask", "points": [[80, 70], [120, 70]], "size": 16])
        case "canvas":
            controller.setPaintTarget(.mask)
            try grownMaskStroke(controller, erase: !white)
        case "fill": try selected("fill_selection", ["color": gray])
        case "bucket": try selected("fill", ["x": 90, "y": 70, "color": gray])
        default: try selected("gradient", ["x0": 70, "y0": 0, "x1": 110, "y1": 0,
                                           "start_color": "#404040", "end_color": "#c0c0c0"])
        }
    }
    for (made, white) in [("hide_all", true), ("reveal_all", false)] {
        /// The picture before any edit, then after each one.
        func pictures(growFirst: Bool) throws -> [Data] {
            if growFirst { try grow(); try mask(made) } else { try mask(made); try grow() }
            guard let settled = document.doc else { throw ProbeFailure(description: "no document") }
            var out = [try pixels()]
            for name in names {
                try edit(name, white: white)
                out.append(try pixels())
                try restore(settled)
            }
            try restore(start)
            return out
        }
        let got = try pictures(growFirst: false), want = try pictures(growFirst: true)
        if made == "reveal_all", got[0] != bare { problem("Reveal All from add_layer_mask hides part of the new area") }
        if made == "hide_all", got[0] == bare { problem("Hide All hides nothing") }
        for (i, name) in names.enumerated() {
            if got[i + 1] == got[0] { problem("\(name) on a \(made) mask does nothing in the new area") }
            else if got[i + 1] != want[i + 1] { problem("\(name) on a \(made) mask differs from one made afterwards") }
        }
    }
}

/// A Brush or Eraser drag on the canvas in the new area, waited for.
private func grownMaskStroke(_ controller: EditorViewController, erase: Bool) throws {
    controller.selectTool(erase ? .eraser : .brush)
    let canvas: ImageCanvasView = controller.canvas
    canvas.brushSize = 16
    canvas.brushOpacity = 1
    canvas.beginStroke(at: CGPoint(x: 80, y: 70))
    try require(canvas.strokeActive, "the \(canvas.tool) stroke began: \(uiAlerts())")
    canvas.continueStroke(to: CGPoint(x: 120, y: 70), pressure: nil)
    canvas.endStroke()
    try floatToolSettle()
}
