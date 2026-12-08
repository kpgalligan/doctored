import AppKit

// "layer default names": a new group is "Group N" with the lowest N from 1 that no entry's name
// uses, and a new adjustment or fill layer takes its kind's name, or "<name> 2", "<name> 3"… when
// an entry already carries it — from the UI commits (New Group, a parameterless adjustment, the
// Hue/Saturation, Curves, Levels and slider sheets, New Fill Layer) and over MCP, at 8 and 16 bits
// and in a Grayscale document; an explicit MCP name is kept verbatim. A recorded Action carries the
// name each commit gave, so its replay on a document lacking those names finds every layer a later
// step names. Only the editor's own actions, its sheets' own Apply buttons and the panel's real
// table are driven; nothing is read through an API made for the probe.

/// Every entry's name, bottom first.
private func ldnNames(_ document: ImageDocument) -> [String] {
    guard let doc = document.doc else { return [] }
    return (0..<doc.layerCount).compactMap { doc.layerInfo($0)?.name }
}

/// The topmost entry named `name`.
private func ldnIndex(_ document: ImageDocument, _ name: String) throws -> Int {
    guard let doc = document.doc,
          let index = (0..<doc.layerCount).reversed().first(where: { doc.layerInfo($0)?.name == name })
    else { throw ProbeFailure(description: "no layer named \"\(name)\" in \(ldnNames(document))") }
    return index
}

/// The one name `body` added to `document`'s entries (a multiset difference, so a second entry of
/// an existing name counts).
private func ldnAdded(_ document: ImageDocument, _ what: String,
                      _ body: () throws -> Void) throws -> String {
    let before = ldnNames(document)
    try body()
    try pumpUntil({ !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 60)
    var remaining: [String: Int] = [:]
    for name in before { remaining[name, default: 0] += 1 }
    var added: [String] = []
    for name in ldnNames(document) {
        if let count = remaining[name], count > 0 { remaining[name] = count - 1 } else { added.append(name) }
    }
    guard added.count == 1, let name = added.first else {
        throw ProbeFailure(description: "\(what) added \(added), not one entry (before: \(before))")
    }
    return name
}

/// Opens a `T` through `open`, runs `prepare` on it, presses its own Apply and waits for the edit.
private func ldnApply<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                           _ what: String, prepare: (T) throws -> Void = { _ in },
                                           _ open: () -> Void) throws {
    let sheet = try dialogsPresent(controller, type, "[layer default names] \(what):", open)
    try prepare(sheet)
    guard let apply = buttons(sheet.view).first(where: {
        $0.identifier?.rawValue == "fill-layer-apply" || $0.keyEquivalent == "\r"
    }) else { throw ProbeFailure(description: "\(what): no Apply button") }
    try uiSend(apply, "\(what) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 60)
}

/// A menu item carrying `op`'s New Adjustment Layer tag (`AdjustmentMenuOrder.newOps`).
private func ldnItem(_ op: AdjustmentLayerOp) throws -> NSMenuItem {
    guard let index = AdjustmentMenuOrder.newOps.firstIndex(of: op) else {
        throw ProbeFailure(description: "no New Adjustment Layer tag for \(op.displayName)")
    }
    let item = NSMenuItem(title: op.displayName, action: nil, keyEquivalent: "")
    item.tag = index
    return item
}

/// A click on `layer`'s row in the real table, delivered to the panel's own handler as a click is.
private func ldnClick(_ panel: LayersPanelViewController, _ document: ImageDocument,
                      layer: Int) throws {
    panel.reload()
    guard let row = panel.row(forLayerIndex: layer) else {
        throw ProbeFailure(description: "layer \(layer) has no row: \(panel.rows.map(\.index))")
    }
    panel.tableView.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
    panel.tableViewSelectionDidChange(
        Notification(name: NSTableView.selectionDidChangeNotification, object: panel.tableView))
    RunLoop.main.run(until: Date().addingTimeInterval(0.02))
    try require(document.activeLayerIndex == layer,
                "the click on layer \(layer)'s row made \(document.activeLayerIndex) active")
}

/// The `$layer` symbol a recorded step's `key` argument holds: the name of an object form, or the
/// string of a string form.
private func ldnSymbol(_ step: ActionStep?, _ key: String) -> String? {
    guard let symbol = (step?.arguments[key] as? [String: Any])?["$layer"] else { return nil }
    if let name = (symbol as? [String: Any])?["name"] as? String { return "name:\(name)" }
    return (symbol as? String).map { "symbol:\($0)" }
}

private final class NameFindings {
    private var failures: [String] = []

    func expect(_ got: String?, _ want: String, _ what: String) {
        if got != want { failures.append("\(what): \(got ?? "nil"), want \(want)") }
    }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    /// Runs `body`, recording a throw as a finding so the later rows still run.
    func row(_ what: String, _ body: () throws -> Void) {
        do { try body() } catch { failures.append("\(what): \(error)") }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "[layer default names] "
                + failures.joined(separator: " ;; "))
        }
    }
}

func verifyLayerDefaultNames() throws {
    let findings = NameFindings()
    findings.row("8-bit", { try ldnByteRows(findings) })
    findings.row("16-bit", { try ldnPrecisionRows(findings) })
    findings.row("Grayscale", { try ldnGrayRows(findings) })
    findings.row("Actions", { try ldnRecordedRows(findings) })
    try findings.finish()
    print("PASS: layer default names — groups take the lowest unused Group N, adjustment and fill "
        + "layers their kind's name then \"<name> 2\", \"<name> 3\"…, from the UI and MCP at 8 "
        + "and 16 bits and in Grayscale; an explicit name is kept; a recorded Action carries "
        + "each created name and replays on a document lacking them with no failed step")
}

/// A five-leaf byte document: groups, every byte adjustment-layer commit, MCP adjustment and fill
/// layers and New Solid Color.
private func ldnByteRows(_ findings: NameFindings) throws {
    let document = try fixture(width: 96, height: 72)
    defer { document.close() }
    let controller = try editor(document)
    for name in ["L2", "L3", "L4", "L5"] { _ = try agentOK("new_layer", document, ["name": name]) }
    try require(ldnNames(document).count == 5, "the fixture holds \(ldnNames(document))")

    findings.row("groups") {
        document.selectLayer(try ldnIndex(document, "L5"))
        let first = try ldnAdded(document, "UI New Group") { controller.groupLayers(nil) }
        findings.expect(first, "Group 1", "UI New Group on a document with no group")
        let second = try ldnAdded(document, "MCP group_layers") {
            _ = try agentOK("group_layers", document, ["layers": [try ldnIndex(document, "L2")]])
        }
        findings.expect(second, "Group 2", "MCP group_layers with no name")
        _ = try agentOK("set_layer_properties", document,
                        ["index": try ldnIndex(document, first), "name": "Folder"])
        document.selectLayer(try ldnIndex(document, "L3"))
        let third = try ldnAdded(document, "UI New Group after a rename") {
            controller.groupLayers(nil)
        }
        findings.expect(third, "Group 1", "UI New Group after Group 1 was renamed")
    }
    findings.row("Invert") {
        for want in ["Invert", "Invert 2"] {
            let got = try ldnAdded(document, "UI New Invert Layer") {
                controller.newAdjustmentLayer(.invert)
            }
            findings.expect(got, want, "UI New Invert Layer")
        }
    }
    findings.row("Hue/Saturation sheet") {
        let item = try ldnItem(.hueSaturation)
        for want in ["Hue/Saturation", "Hue/Saturation 2"] {
            let got = try ldnAdded(document, "Hue/Saturation sheet") {
                try ldnApply(controller, HueSaturationSheet.self, "Hue/Saturation") {
                    controller.newAdjustmentLayerOp(item)
                }
            }
            findings.expect(got, want, "New Hue/Saturation Layer's Apply")
        }
    }
    let sheets: [(String, () -> Void, (NSViewController) -> Bool)] = [
        ("Curves", { controller.newAdjustmentLayerCurves(nil) },
         { $0 is CurvesAdjustmentSheetController }),
        ("Levels", { controller.newAdjustmentLayerLevels(nil) }, { $0 is LevelsAdjustmentEditor }),
        ("Posterize", { controller.newAdjustmentLayerPosterize(nil) },
         { $0 is AdjustmentLayerSheetController }),
    ]
    for (base, open, kind) in sheets {
        findings.row("\(base) sheet") {
            for want in [base, "\(base) 2"] {
                let got = try ldnAdded(document, "\(base) sheet") {
                    try ldnApply(controller, NSViewController.self, base, prepare: { sheet in
                        try require(kind(sheet), "\(base): the sheet is a \(type(of: sheet))")
                    }, open)
                }
                findings.expect(got, want, "New \(base) Layer's Apply")
            }
        }
    }
    findings.row("MCP adjustment layer") {
        let reply = try agentOK("add_adjustment_layer", document, ["op": "hue_saturation"])
        findings.expect(reply["name"] as? String, "Hue/Saturation 3",
                        "add_adjustment_layer's reply name beside two Hue/Saturation layers")
        let named = try ldnAdded(document, "add_adjustment_layer with a name") {
            let kept = try agentOK("add_adjustment_layer", document,
                                   ["op": "hue_saturation", "name": "Hue/Saturation"])
            findings.expect(kept["name"] as? String, "Hue/Saturation", "an explicit name's reply")
        }
        findings.expect(named, "Hue/Saturation", "an explicit name kept verbatim")
        _ = try agentOK("set_layer_properties", document,
                        ["index": try ldnIndex(document, "Invert"), "name": "Negative"])
        let again = try ldnAdded(document, "UI New Invert Layer after a rename") {
            controller.newAdjustmentLayer(.invert)
        }
        findings.expect(again, "Invert", "UI New Invert Layer after Invert was renamed")
    }
    findings.row("fill layers") {
        for want in ["Color Fill", "Color Fill 2"] {
            let reply = try agentOK("add_fill_layer", document, ["kind": "solid", "color": "#336699"])
            findings.expect(reply["name"] as? String, want, "add_fill_layer solid's reply name")
        }
        let got = try ldnAdded(document, "New Solid Color Fill Layer") {
            try ldnApply(controller, FillLayerSheetController.self, "Solid Color") {
                controller.newSolidColorFillLayer(nil)
            }
        }
        findings.expect(got, "Color Fill 3", "New Fill Layer ▸ Solid Color's Apply")
    }
}

/// A 16-bit document: UI and MCP groups, MCP adjustment layers (the typed reply's name) and the
/// typed New Invert Layer.
private func ldnPrecisionRows(_ findings: NameFindings) throws {
    let document = try precisionFixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    findings.row("16-bit groups") {
        let first = try ldnAdded(document, "16-bit UI New Group") { controller.groupLayers(nil) }
        findings.expect(first, "Group 1", "16-bit UI New Group")
        let second = try ldnAdded(document, "16-bit MCP group_layers") {
            _ = try agentOK("group_layers", document, ["layers": [try ldnIndex(document, first)]])
        }
        findings.expect(second, "Group 2", "16-bit MCP group_layers with no name")
    }
    try ldnTypedAdjustments(document, controller, findings, "16-bit")
}

/// A byte document converted to Grayscale: MCP Levels and the typed New Invert Layer.
private func ldnGrayRows(_ findings: NameFindings) throws {
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    _ = try agentOK("convert_mode", document, ["mode": "gray"])
    try pumpUntil({ !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 60)
    try require(document.doc?.isHighDepth == true, "convert_mode gray left a byte document")
    try ldnTypedAdjustments(document, controller, findings, "Grayscale")
}

/// MCP Levels twice (the reply's and the stack's names) and UI New Invert Layer twice.
private func ldnTypedAdjustments(_ document: ImageDocument, _ controller: EditorViewController,
                                 _ findings: NameFindings, _ tag: String) throws {
    findings.row("\(tag) MCP Levels") {
        for want in ["Levels", "Levels 2"] {
            var reply: [String: Any] = [:]
            let got = try ldnAdded(document, "\(tag) add_adjustment_layer levels") {
                reply = try agentOK("add_adjustment_layer", document, ["op": "levels"])
            }
            findings.expect(got, want, "\(tag) add_adjustment_layer levels")
            findings.expect(reply["name"] as? String, want, "\(tag) add_adjustment_layer's reply name")
        }
    }
    findings.row("\(tag) Invert") {
        for want in ["Invert", "Invert 2"] {
            let got = try ldnAdded(document, "\(tag) UI New Invert Layer") {
                controller.newAdjustmentLayer(.invert)
            }
            findings.expect(got, want, "\(tag) UI New Invert Layer")
        }
    }
}

/// Records Hue/Saturation, two row clicks, New Group and an aligned New Gradient Fill Layer on a
/// document already holding each base name, then plays the steps on one holding none of them.
private func ldnRecordedRows(_ findings: NameFindings) throws {
    let recorded = try fixture(width: 96, height: 72)
    defer { recorded.close() }
    let controller = try editor(recorded)
    _ = try agentOK("add_adjustment_layer", recorded, ["op": "hue_saturation"])
    _ = try agentOK("new_layer", recorded, ["name": "Leaf"])
    _ = try agentOK("group_layers", recorded,
                    ["layers": [try ldnIndex(recorded, "Leaf")], "name": "Group 1"])
    let gradient: [String: Any] = [
        "stops": [["position": 0, "color": "#203040"], ["position": 1, "color": "#e0d0c0"]],
        "angle": 90,
    ]
    _ = try agentOK("add_fill_layer", recorded, ["kind": "gradient", "gradient": gradient])
    try require(Set(ldnNames(recorded)).isSuperset(of: ["Hue/Saturation", "Group 1", "Gradient Fill"]),
                "recorded document: \(ldnNames(recorded))")
    _ = try select(recorded, side: 30)
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    try require(controller.canvas.selection != nil, "the canvas shows no selection")
    guard let panel = controller.layersPanel else { throw ProbeFailure(description: "no Layers panel") }
    _ = panel.view
    let item = try ldnItem(.hueSaturation)
    var created: [String] = []
    let steps = try uiRecorded {
        let adjustment = try ldnAdded(recorded, "recorded Hue/Saturation") {
            try ldnApply(controller, HueSaturationSheet.self, "recorded Hue/Saturation") {
                controller.newAdjustmentLayerOp(item)
            }
        }
        created.append(adjustment)
        try ldnClick(panel, recorded, layer: 0)
        try ldnClick(panel, recorded, layer: try ldnIndex(recorded, adjustment))
        created.append(try ldnAdded(recorded, "recorded New Group") { controller.groupLayers(nil) })
        created.append(try ldnAdded(recorded, "recorded Gradient Fill") {
            try ldnApply(controller, FillLayerSheetController.self, "recorded Gradient Fill",
                         prepare: { sheet in
                try uiControl(sheet.view, id: "fill-layer-align", as: NSButton.self).state = .on
            }) { controller.newGradientFillLayer(nil) }
        })
    }
    findings.check(created == ["Hue/Saturation 2", "Group 2", "Gradient Fill 2"],
                   "the recorded commits made \(created)")
    let tools = steps.map(\.tool)
    func last(_ tool: String) -> ActionStep? { steps.last { $0.tool == tool } }
    findings.expect(last("add_adjustment_layer")?.arguments["name"] as? String, "Hue/Saturation 2",
                    "the recorded add_adjustment_layer's name (steps \(tools))")
    findings.expect(ldnSymbol(last("set_active_layer"), "index"), "name:Hue/Saturation 2",
                    "the recorded row click's layer")
    findings.expect(last("group_layers")?.arguments["name"] as? String, "Group 2",
                    "the recorded group_layers' name")
    findings.expect(last("add_fill_layer")?.arguments["name"] as? String, "Gradient Fill 2",
                    "the recorded add_fill_layer's name")
    findings.expect(ldnSymbol(last("edit_fill_layer"), "layer"), "symbol:active",
                    "the recorded edit_fill_layer's layer")

    let replay = try fixture(width: 96, height: 72)
    defer { replay.close() }
    _ = try editor(replay)
    _ = try select(replay, side: 30)
    try require(Set(ldnNames(replay)).isDisjoint(with: ["Hue/Saturation", "Hue/Saturation 2",
                                                        "Group 1", "Group 2", "Gradient Fill",
                                                        "Gradient Fill 2"]),
                "replay document: \(ldnNames(replay))")
    let report = ActionPlayer.run(Action(name: "Default names", steps: steps), on: replay)
    try pumpUntil({ !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 60)
    findings.check(report.failures.isEmpty && report.stoppedAt == nil,
                   "the replay failed: \(report.jsonObject())")
    let names = Set(ldnNames(replay))
    findings.check(names.isSuperset(of: ["Hue/Saturation 2", "Group 2", "Gradient Fill 2"]),
                   "the replayed document holds \(ldnNames(replay))")
}
