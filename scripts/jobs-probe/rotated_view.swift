import AppKit

// The canvas's own subviews in a zoomed, rotated view. AppKit's layout engine resolves a subview's
// frame through the canvas's rotation, and for one with a flexible size the answer can be NaN,
// which stops the app. Each case lets the window lay out and compares the frames.

/// "rotated view subviews" (the header). A regression ends the probe with "Invalid view geometry".
func verifyRotatedViewSubviews() throws {
    var problems: [String] = []
    for zoom in [0.5, 2.0, 4.0] {
        for degrees in [10.0, 30, 45, 90, 135, -45] {
            let tag = "[\(zoom)x \(degrees)°]"
            let document = try fixture(width: 2000, height: 1500)
            defer { document.close() }
            let controller = try editor(document)
            let canvas = controller.canvas
            _ = try agentOK("set_view", document, ["zoom": zoom, "center": ["x": 1100, "y": 800]])
            _ = try agentOK("set_view", document, ["rotation": degrees])
            func settle(_ what: String) {
                RunLoop.main.run(until: Date().addingTimeInterval(0.05))
                controller.view.window?.layoutIfNeeded()
                canvas.layoutSubtreeIfNeeded()
                guard let ants = canvas.marchingAntsView, !ants.isHidden else {
                    problems.append("\(tag) \(what): no marching ants")
                    return
                }
                if ants.frame != canvas.bounds {
                    problems.append("\(tag) \(what): the ants' frame \(ants.frame) is not \(canvas.bounds)")
                }
            }
            // The first selection, made with the view already rotated.
            _ = try agentOK("select_rect", document, ["x": 1080, "y": 780, "width": 40, "height": 40])
            settle("the first selection")
            // The canvas changes size under the rotation.
            _ = try agentOK("canvas_size", document, ["width": 2100, "height": 1400])
            _ = try agentOK("select_rect", document, ["x": 1000, "y": 700, "width": 90, "height": 40])
            settle("a new canvas size")
            // And turns again, back to upright and round once more.
            for turn in [0, degrees] {
                _ = try agentOK("set_view", document, ["rotation": turn])
                settle("turned to \(turn)°")
            }
            // The Type tool's host is a canvas subview too.
            _ = try agentOK("deselect", document)
            controller.selectTool(.text)
            canvas.beginTextSession(at: CGPoint(x: 1050, y: 700))
            let host = canvas.textSessionHost?.frame
            RunLoop.main.run(until: Date().addingTimeInterval(0.05))
            controller.view.window?.layoutIfNeeded()
            canvas.layoutSubtreeIfNeeded()
            let laidOut = canvas.textSessionHost?.frame
            if host == nil || laidOut != host {
                problems.append("\(tag) the text host moved from \(String(describing: host)) to "
                                + "\(String(describing: laidOut))")
            }
            canvas.cancelTextSession()
        }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  " + problems.joined(separator: "\n  "))
    print("PASS: rotated view subviews — at 50, 200 and 400 % and six angles the first selection's "
        + "marching ants cover the canvas, follow a new canvas size and another turn, and the Type "
        + "tool's box keeps its frame")
}
