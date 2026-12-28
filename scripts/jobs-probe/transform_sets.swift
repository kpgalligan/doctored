import AppKit

// ⌘T, ⌥⌘T, ⇧⌘T, ⌥⇧⌘T and the Ruler's Straighten Layer over a group, linked layers, several selected
// layers and an adjustment layer (alone or beside a raster), with no selection: at every depth and in every colour mode each menu item validates, each
// command is one step on the whole set, and each equals its MCP twin on the same layers.

private let setsCMYKProfile = "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc"

/// The document kinds the two cases here and "adjustment layer masks" open, by name.
let modeFixtureNames = ["rgb8", "rgb16", "rgb32", "gray8", "gray16", "gray32", "duotone",
                        "lab8", "lab16", "cmyk8", "cmyk16"]

/// A Duotone ink's 13-point curve, a straight line from `low` to `high`.
private func inkCurve(_ low: Int, _ high: Int) -> [Any] {
    [low] + [Any](repeating: NSNull(), count: 11) + [high]
}

/// A one-layer document of kind `name` (`modeFixtureNames`), its conversion left off the undo stack.
func modeFixture(_ name: String) throws -> ImageDocument {
    let document: ImageDocument
    if name.hasSuffix("32") { document = try floatFixture() }
    else if name.hasSuffix("16") { document = try precisionFixture(width: 64, height: 48) }
    else { document = try fixture(width: 64, height: 48) }
    if name.hasPrefix("gray") {
        _ = try agentOK("convert_mode", document, ["mode": "gray"])
    } else if name.hasPrefix("lab") {
        _ = try agentOK("convert_mode", document, ["mode": "lab"])
    } else if name.hasPrefix("cmyk") {
        _ = try agentOK("convert_mode", document, ["mode": "cmyk", "profile": "file",
                                                   "path": setsCMYKProfile])
    } else if name == "duotone" {
        _ = try agentOK("convert_mode", document, ["mode": "gray"])
        _ = try agentOK("convert_mode", document, ["mode": "duotone", "inks": [
            ["name": "Black", "lab": [0, 0, 0], "curve": inkCurve(0, 100)],
            ["name": "Rust", "lab": [55, 45, 55], "curve": inkCurve(10, 70)]]])
    }
    document.undoManager?.removeAllActions()
    return document
}

/// The layers' content boxes and the shown composite's bytes.
func setState(_ document: ImageDocument) throws -> (boxes: [String], pixels: Data) {
    guard let doc = document.doc, let image = PreparedDocumentEdit(doc).preview,
          let pixels = image.dataProvider?.data as Data? else {
        throw ProbeFailure(description: "no composite to compare")
    }
    let boxes = (0..<doc.layerCount).map { "\($0) \(String(describing: doc.layerBounds($0)))" }
    return (boxes, pixels)
}

/// "transform layer sets" (the header).
func verifyTransformLayerSets() throws {
    var problems: [String] = []
    let kinds = ["rgb8", "rgb16", "rgb32", "gray16", "lab16", "cmyk8"]
    for kind in kinds {
        // A CMYK document has no layer links.
        for set in ["one", "group", "linked", "several", "adjustment", "mixed"] where !(kind == "cmyk8" && set == "linked") {
            let tag = "[\(kind) \(set)]"
            do { try checkTransformSet(kind, set, tag: tag, problems: &problems) }
            catch { problems.append("\(tag) \(error)") }
        }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    print("PASS: transform layer sets — with no selection ⌘T, ⌥⌘T, ⇧⌘T, ⌥⇧⌘T and Straighten Layer "
        + "validate on a group, linked layers, two selected layers and an adjustment layer, move the whole set in one "
        + "step and equal transform_layers, transform_again and straighten_layers, in "
        + kinds.joined(separator: ", "))
}

private func checkTransformSet(_ kind: String, _ set: String, tag: String,
                               problems: inout [String]) throws {
    var found: [String] = []
    defer { problems += found.map { "\(tag) \($0)" } }
    let cropped = ToolOptionsStore.shared.ruler.crop
    ToolOptionsStore.shared.ruler.crop = false
    defer { ToolOptionsStore.shared.ruler.crop = cropped }
    let document = try modeFixture(kind)
    defer { document.close() }
    let controller = try editor(document)
    _ = try agentOK("duplicate_layer", document, ["index": 0])
    // The top layer hides the one below, so the lone and linked cases act from it.
    var roots = [1]
    switch set {
    case "group":
        _ = try agentOK("group_layers", document, ["layers": [0, 1]])
        guard let doc = document.doc, let group = (0..<doc.layerCount).first(where: doc.layerIsGroup)
        else { throw ProbeFailure(description: "no group") }
        roots = [group]
    case "linked": _ = try agentOK("link_layers", document, ["layers": [0, 1]])
    case "several": roots = [0, 1]
    // An adjustment layer alone, whose mask is what turns, and as the active one of two.
    case "adjustment", "mixed":
        _ = try agentOK("select_rect", document, ["x": 12, "y": 10, "width": 24, "height": 20])
        _ = try agentOK("add_adjustment_layer", document, ["op": "levels", "params": ["gamma": 1.6]])
        _ = try agentOK("deselect", document)
        roots = set == "mixed" ? [2, 1] : [2]
    default: break
    }
    _ = try agentOK("set_selected_layers", document, ["layers": roots])
    guard let base = document.doc else { throw ProbeFailure(description: "no document") }
    let before = try setState(document)
    let size = CGSize(width: base.width, height: base.height)

    /// Runs a UI command, and its twin on the same source; both must be one step and agree.
    func compare(_ what: String, step: String, twin: String, _ arguments: [String: Any],
                 _ command: () throws -> Void) throws {
        let cursor = document.history.cursor
        try command()
        try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
        guard document.doc !== base else { found.append("\(what) changed nothing"); return }
        if document.history.cursor != cursor + 1 || document.undoManager?.undoActionName != step {
            found.append("\(what) is not one \"\(step)\" step: "
                         + "\(document.undoManager?.undoActionName ?? "-")")
        }
        let ui = try setState(document)
        if ui.pixels == before.pixels { found.append("\(what) left the picture as it was") }
        document.undoManager?.undo()
        try require(document.doc === base, "\(what): one undo restores the source")
        _ = try agentOK("set_selected_layers", document, ["layers": roots])
        _ = try agentOK(twin, document, arguments)
        let agent = try setState(document)
        if ui.boxes != agent.boxes { found.append("\(what) boxes \(ui.boxes) vs \(agent.boxes)") }
        if ui.pixels != agent.pixels { found.append("\(what) pixels differ from \(twin)") }
        document.undoManager?.undo()
        try require(document.doc === base, "\(twin): one undo restores the source")
        _ = try agentOK("set_selected_layers", document, ["layers": roots])
    }

    let matrix = CGAffineTransform(translationX: size.width / 2, y: size.height / 2)
        .rotated(by: .pi / 12).translatedBy(x: -size.width / 2, y: -size.height / 2)
    let values = [matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty].map(Double.init)
    let sampler = EditorViewController.samplerAgentName(controller.transformSampler)
    _ = try agentOK("transform_layers", document,
                    ["layers": roots, "matrix": values, "sampler": sampler])
    document.undoManager?.undo()
    try require(document.doc === base && document.lastFreeTransform != nil, "the memory is set")
    _ = try agentOK("set_selected_layers", document, ["layers": roots])

    for selector in ["freeTransform:", "freeTransformCopy:", "transformAgain:", "transformAgainWithCopy:"]
    where !uiValidates(controller, selector) { found.append("\(selector) is disabled") }

    try compare("⇧⌘T", step: RepeatableTransform.actionName, twin: "transform_again",
                [:]) { controller.transformAgain(nil) }
    try compare("⌥⇧⌘T", step: RepeatableTransform.copyActionName, twin: "transform_again",
                ["duplicate": true]) { controller.transformAgainWithCopy(nil) }
    let start = CGPoint(x: size.width * 0.2, y: size.height * 0.5)
    let end = CGPoint(x: size.width * 0.8, y: size.height * 0.6)
    try compare("Straighten Layer", step: "Straighten Layer", twin: "straighten_layers",
                ["layers": roots, "x0": Double(start.x), "y0": Double(start.y),
                 "x1": Double(end.x), "y1": Double(end.y), "sampler": sampler]) {
        controller.canvas.rulerSession = RulerSession(
            line: RulerMeasurement(start: start, end: end), canvasSize: size)
        controller.straightenLayerWithRuler()
    }

    // ⌘T and ⌥⌘T last: their twin takes the matrix the session committed.
    for copy in [false, true] {
        let what = copy ? "⌥⌘T" : "⌘T"
        if copy { controller.freeTransformCopy(nil) } else { controller.freeTransform(nil) }
        controller.transformDegrees = 15
        guard let session = controller.transformSession else {
            found.append("\(what) opened no session")
            continue
        }
        let turned = session.transform.matrix
        var arguments: [String: Any] = [
            "layers": roots, "sampler": sampler,
            "matrix": [turned.a, turned.b, turned.c, turned.d, turned.tx, turned.ty].map(Double.init)]
        if copy { arguments["duplicate"] = true }
        try compare(what, step: copy ? DuplicateTransform.actionName : "Transform Layer",
                    twin: "transform_layers", arguments) {
            if !controller.commitTransformSession() { found.append("\(what) did not commit: \(uiAlerts())") }
        }
    }
}
