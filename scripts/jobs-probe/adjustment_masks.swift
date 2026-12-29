import AppKit

// A new adjustment layer always has a mask, at every depth and in every colour mode: revealing all
// with no selection, else the selection's. It comes with the layer in one step from the dialog, the
// parameterless items and `add_adjustment_layer`, the Brush and Eraser aim at it, and a layer whose
// mask was removed refuses a stroke by naming the mask it needs.

/// "adjustment layer masks" (the header).
func verifyAdjustmentLayerMasks() throws {
    var problems: [String] = []
    for kind in modeFixtureNames {
        do { try checkAdjustmentMasks(kind, problems: &problems) }
        catch { problems.append("[\(kind)] \(error)") }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    print("PASS: adjustment layer masks — the dialog, a parameterless item and add_adjustment_layer "
        + "give every new layer a mask (revealing all, or the selection's) in one step, the paint "
        + "target moves to it, it covers a grown canvas and pixels beyond it, brush_stroke and eraser_stroke paint it, add_layer_mask replaces it, "
        + "and without one both strokes name the mask, in " + modeFixtureNames.joined(separator: ", "))
}

private func checkAdjustmentMasks(_ kind: String, problems: inout [String]) throws {
    var found: [String] = []
    defer { problems += found.map { "[\(kind)] \($0)" } }
    let document = try modeFixture(kind)
    defer { document.close() }
    let controller = try editor(document)
    guard let base = document.doc else { throw ProbeFailure(description: "no document") }
    let params: [String: Any] = ["gamma": 1.6]
    let plain = try setState(document).pixels

    /// The layer just added, checked for its mask, its step and where the Brush aims, then undone.
    func check(_ what: String, _ add: () throws -> Void) throws -> Data {
        let cursor = document.history.cursor
        try add()
        try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
        guard let doc = document.doc, doc !== base, doc.layerCount == 2, doc.layerIsAdjustment(1) else {
            throw ProbeFailure(description: "\(what) added no layer: \(uiAlerts())")
        }
        if document.history.cursor != cursor + 1 { found.append("\(what) is not one step") }
        if !doc.layerHasMask(1) { found.append("\(what): the layer has no mask") }
        if controller.paintTarget != .mask { found.append("\(what): the Brush aims at \(controller.paintTarget)") }
        let pixels = try setState(document).pixels
        return pixels
    }
    func undo() throws {
        document.undoManager?.undo()
        try require(document.doc === base, "one undo removes the layer and its mask")
    }
    func dialog(_ selection: [UInt8]?) throws {
        if document.doc.isHighDepth {
            guard let session = PrecisionAdjustmentSession(document, canvas: controller.canvas,
                                                           mode: .create(selection: selection)) else {
                throw ProbeFailure(description: "no dialog session")
            }
            session.commit(op: .levels, params: params,
                           onCommitted: { controller.didCommitAdjustmentLayer($0) })
        } else {
            _ = try agentOK("add_adjustment_layer", document, ["op": "levels", "params": params])
        }
    }

    // Revealing all: the picture is the unmasked adjustment's.
    let sheet = try check("the dialog") { try dialog(nil) }
    if sheet == plain { found.append("the dialog's layer changes nothing") }
    try undo()
    let agent = try check("add_adjustment_layer") {
        _ = try agentOK("add_adjustment_layer", document, ["op": "levels", "params": params])
    }
    if agent != sheet { found.append("add_adjustment_layer differs from the dialog") }
    if document.doc.layerHasMask(1) {
        _ = try agentOK("set_layer_mask_enabled", document, ["layer": 1, "enabled": false])
        if try setState(document).pixels != agent { found.append("the reveal-all mask hides something") }
        document.undoManager?.undo()
    }
    // The layer covers a canvas that grows, and pixels past the canvas in Merge Down, as an
    // unmasked one does.
    guard let settled = document.doc else { throw ProbeFailure(description: "no document") }
    func restore() throws {
        while document.doc !== settled, document.undoManager?.canUndo == true { document.undoManager?.undo() }
        try require(document.doc === settled, "undo restores the layer")
    }
    _ = try agentOK("canvas_size", document, ["width": settled.width * 2, "height": settled.height * 2,
                                              "anchor": "top-left"])
    _ = try agentOK("select_all", document)
    _ = try agentOK("fill_selection", document, ["layer": 0, "color": "#404040"])
    _ = try agentOK("deselect", document)
    let grown = try setState(document).pixels
    _ = try agentOK("remove_layer_mask", document, ["layer": 1])
    if try setState(document).pixels != grown { found.append("the layer stops at the old canvas edge") }
    try restore()
    /// The merged layer moved back onto the canvas after half of it was left outside.
    func mergedOffCanvas(masked: Bool) throws -> Data {
        _ = try agentOK("move_layers", document, ["layers": [0], "dx": -settled.width / 2, "dy": 0])
        if !masked { _ = try agentOK("remove_layer_mask", document, ["layer": 1]) }
        _ = try agentOK("merge_down", document, ["index": 1])
        _ = try agentOK("move_layers", document, ["layers": [0], "dx": settled.width / 2, "dy": 0])
        let pixels = try setState(document).pixels
        try restore()
        return pixels
    }
    if try mergedOffCanvas(masked: true) != mergedOffCanvas(masked: false) {
        found.append("Merge Down leaves pixels beyond the canvas unadjusted")
    }
    // A stroke with each tool paints the mask: the eraser hides, the brush reveals.
    let line: [[Double]] = [[4, 24], [60, 24]]
    var last = agent
    for tool in ["eraser_stroke", "brush_stroke"] {
        let stroke = try agentCall(tool, document, ["layer": 1, "points": line, "size": 20])
        if stroke.isError { found.append("\(tool): \(stroke.text)"); continue }
        let painted = try setState(document).pixels
        if painted == last { found.append("\(tool) did not paint the mask") }
        last = painted
    }
    // Add Layer Mask replaces the mask the layer came with.
    _ = try agentOK("add_layer_mask", document, ["layer": 1, "kind": "hide_all"])
    if try setState(document).pixels != plain { found.append("a hide-all mask did not replace the first") }
    // With the mask removed both strokes name what is missing.
    if document.doc.layerHasMask(1) { _ = try agentOK("remove_layer_mask", document, ["layer": 1]) }
    for tool in ["eraser_stroke", "brush_stroke"] {
        let refused = try agentCall(tool, document, ["layer": 1, "points": line, "size": 20])
        if !refused.isError || !refused.text.contains("has no mask")
            || !refused.text.contains("add_layer_mask") || refused.text.contains("16-bit")
            || refused.text.contains("deleted") {
            found.append("\(tool) without a mask answers: \(refused.text)")
        }
    }
    while document.doc !== base, document.undoManager?.canUndo == true { document.undoManager?.undo() }

    // A 32-bit document has no Invert layer.
    if document.doc?.isFloat != true {
        _ = try check("New Adjustment Layer ▸ Invert") { controller.newAdjustmentLayerInvert(nil) }
        try undo()
    }

    // A selection still makes the mask, and stays.
    _ = try agentOK("select_rect", document, ["x": 0, "y": 0, "width": 16, "height": 16])
    let selected = try check("the dialog over a selection") {
        try dialog(controller.canvas.selection?.maskBytes())
    }
    if selected == sheet || selected == plain { found.append("the selection does not gate the layer") }
    if document.canvasSelection == nil { found.append("the selection was dropped") }
}

/// "adjustment layer items": in every kind of document an item of Layer ▸ New Adjustment Layer and
/// of the Layers panel's adjustment menu is enabled exactly when the document takes a layer of its operation, and an enabled item with no
/// dialog adds the layer.
func verifyAdjustmentLayerItems() throws {
    var problems: [String] = []
    guard let main = AppDelegate().buildMainMenu().item(withTitle: "Layer")?.submenu?
        .item(withTitle: "New Adjustment Layer")?.submenu else {
        throw ProbeFailure(description: "no New Adjustment Layer menu")
    }
    // Settings for the operations that have no default of their own.
    let lookup = FileManager.default.temporaryDirectory.appendingPathComponent("items-identity.cube")
    let corners = (0..<8).map { "\($0 & 1) \($0 >> 1 & 1) \($0 >> 2)" }.joined(separator: "\n")
    try "LUT_3D_SIZE 2\n\(corners)\n".write(to: lookup, atomically: true, encoding: .utf8)
    defer { try? FileManager.default.removeItem(at: lookup) }
    let needed: [AdjustmentLayerOp: [String: Any]] = [
        .posterize: ["levels": 4], .colorLookup: ["file": lookup.path],
        .replaceColor: ["colors": ["#404040"]],
    ]
    let stops: [[String: Any]] = [["position": 0, "color": "#203040"], ["position": 1, "color": "#e0d0c0"]]
    let inkStops: [[String: Any]] = [["position": 0, "ink": [0, 0, 0, 1]], ["position": 1, "ink": [0, 0, 0, 0]]]
    for kind in modeFixtureNames {
        let document = try modeFixture(kind)
        defer { document.close() }
        let controller = try editor(document)
        guard let base = document.doc else { throw ProbeFailure(description: "no document") }
        for item in main.items + LayersPanelViewController().newAdjustmentMenu().items {
            guard let action = item.action, let op = adjustmentOp(of: item) else { continue }
            var params = needed[op] ?? [:]
            if op == .gradientMap { params = ["gradient": ["stops": base.isCmyk ? inkStops : stops]] }
            let reply = try agentCall("add_adjustment_layer", document,
                                      ["op": op.rawValue, "params": params])
            if !reply.isError { document.undoManager?.undo() }
            try require(document.doc === base, "[\(kind)] \(op.rawValue): the source is back")
            let enabled = controller.validateUserInterfaceItem(item)
            if enabled == reply.isError {
                problems.append("[\(kind)] \(item.title) is \(enabled ? "enabled" : "disabled"), and "
                    + "add_adjustment_layer \(op.rawValue) \(reply.isError ? "refuses: \(reply.text)" : "adds it")")
            }
            guard enabled, op.isParameterless else { continue }
            AutomationAlerts.reset()
            _ = controller.perform(action, with: item)
            try pumpUntil({ !BackgroundWork.occupied }, seconds: 20)
            if document.doc === base { problems.append("[\(kind)] \(item.title) added nothing: \(uiAlerts())") }
            else { document.undoManager?.undo() }
        }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    print("PASS: adjustment layer items — each of the Layer menu and the Layers panel's menu is enabled exactly when add_adjustment_layer takes "
        + "its operation, in " + modeFixtureNames.joined(separator: ", "))
}

/// The operation a New Adjustment Layer item makes a layer of; nil for From Photoshop Preset….
private func adjustmentOp(of item: NSMenuItem) -> AdjustmentLayerOp? {
    guard let action = item.action else { return nil }
    if action == #selector(EditorViewController.newAdjustmentLayerOp(_:)) {
        return AdjustmentMenuOrder.op(for: item.tag)
    }
    return CmykAdjustFilter.legacySelectors[NSStringFromSelector(action)]
        .flatMap { AdjustmentLayerOp(rawValue: $0.op) }
}

/// "add layer mask replaces": over a mask, add_layer_mask makes the one it names and enables it,
/// and the selection's own mask applied again changes nothing, in every kind of document.
func verifyAddLayerMaskReplaces() throws {
    var problems: [String] = []
    for kind in modeFixtureNames {
        let document = try modeFixture(kind)
        defer { document.close() }
        func mask(_ arguments: [String: Any]) throws -> [String: Any] {
            try agentOK("add_layer_mask", document, arguments.merging(["layer": 0]) { first, _ in first })
        }
        do {
            let plain = try setState(document).pixels
            _ = try mask([:])
            _ = try agentOK("set_mask_properties", document, ["layer": 0, "density": 0.5])
            _ = try agentOK("set_layer_mask_enabled", document, ["layer": 0, "enabled": false])
            let cursor = document.history.cursor
            _ = try mask(["kind": "hide_all"])
            let hidden = try setState(document).pixels
            let density = document.doc.layerMaskProperties(0)?.density
            if hidden == plain { problems.append("[\(kind)] hide_all over a mask hid nothing") }
            if !document.doc.layerMaskEnabled(0) { problems.append("[\(kind)] the new mask is disabled") }
            if density != 1 { problems.append("[\(kind)] the new mask kept the old density \(String(describing: density))") }
            if document.history.cursor != cursor + 1 { problems.append("[\(kind)] not one step") }
            _ = try agentOK("select_rect", document, ["x": 0, "y": 0, "width": 16, "height": 16])
            _ = try mask(["kind": "from_selection"])
            let gated = try setState(document).pixels
            if gated == hidden || gated == plain { problems.append("[\(kind)] from_selection did not replace the mask") }
            guard let settled = document.doc else { throw ProbeFailure(description: "no document") }
            let again = try mask(["kind": "from_selection"])
            if again["changed"] as? Bool != false || document.doc !== settled {
                problems.append("[\(kind)] the same selection again answers changed \(again["changed"] ?? "-")")
            }
        } catch { problems.append("[\(kind)] \(error)") }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    print("PASS: add layer mask replaces — hide_all over a disabled half-density mask is one enabled "
        + "full-density mask, from_selection replaces it, and again changes nothing, in "
        + modeFixtureNames.joined(separator: ", "))
}
