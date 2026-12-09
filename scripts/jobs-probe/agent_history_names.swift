import AppKit

// The History names of the agent's selection edits and of 16-bit adjustment layers: each edit
// records the name its menu records, at 8 and 16 bits, over MCP and from the menu path. Every
// step starts from an emptied undo stack and reads the one step it made (`undoActionName`);
// every expected name is a literal written here. No window is shown on screen and no event is
// synthesized.

/// The name of the one History step `body` records on `document`, from an emptied undo stack.
private func historyStep(_ document: ImageDocument, _ what: String,
                         _ body: () throws -> Void) throws -> String {
    document.undoManager?.removeAllActions()
    try body()
    guard let manager = document.undoManager, manager.canUndo else {
        throw ProbeFailure(description: "\(what) recorded no History step")
    }
    return manager.undoActionName
}

/// Collects the rows whose name is not the literal one, printing every row.
private final class HistoryNameFindings {
    let tag: String
    private(set) var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func expect(_ got: String, _ want: String, _ what: String) {
        print("\(tag) \(what): \"\(got)\"")
        if got != want { failures.append("\(what) reads \"\(got)\", not \"\(want)\"") }
    }

    func finish(_ summary: String) throws {
        guard let first = failures.first else {
            print("PASS: \(summary)")
            return
        }
        for line in failures { print("\(tag) FAILED: \(line)") }
        throw ProbeFailure(description: "\(tag) \(failures.count) failures, the first: \(first)")
    }
}

/// A 96 × 72 fixture at `depth` (8 or 16) in an off-screen editor.
private func historyFixture(depth: Int) throws -> ImageDocument {
    depth == 8 ? try fixture(width: 96, height: 72) : try precisionFixture(width: 96, height: 72)
}

/// Opens the native Select ▸ Modify / Feather sheet with `open`, types a radius of 4 and applies.
private func applyNativeMorphSheet(_ controller: EditorViewController, _ what: String,
                                   _ open: () -> Void) throws {
    open()
    guard let sheet = controller.presentedViewControllers?.last as? NativeSelectionMorphSheetController
    else { throw ProbeFailure(description: "\(what): no native selection sheet") }
    _ = sheet.view
    try uiControl(sheet.view, id: "nativeSelection.radius", as: NSTextField.self).stringValue = "4"
    guard let apply = buttons(sheet.view).first(where: { $0.title == "Apply" }) else {
        throw ProbeFailure(description: "\(what): the sheet has no Apply button")
    }
    try uiSend(apply, "\(what) Apply")
    do {
        try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied }, seconds: 10)
    } catch {
        let status = Mirror(reflecting: sheet).children.first { $0.label == "status" }?.value
        throw ProbeFailure(description: "\(what): the sheet stayed open, its status "
            + "\"\((status as? NSTextField)?.stringValue ?? "?")\"")
    }
}

/// "selection history names": at 8 and 16 bits, `select_rect` records "Selection";
/// `modify_selection` invert "Invert Selection", feather "Feather Selection" and grow, shrink,
/// smooth and border "Modify Selection", each from a fresh rectangle; `load_selection` "Load
/// Selection". At 8 bits `calculations` with `result: "selection"` records "Calculations
/// Selection"; at 16 bits Select ▸ Modify ▸ Expand…'s native sheet records "Modify Selection" and
/// Feather…'s "Feather Selection".
func verifySelectionHistoryNames() throws {
    let findings = HistoryNameFindings("[selection history names]")
    let rect: [String: Any] = ["x": 12, "y": 10, "width": 70, "height": 50]
    let operations: [(String, [String: Any], String)] = [
        ("invert", [:], "Invert Selection"), ("feather", ["radius": 4], "Feather Selection"),
        ("grow", ["radius": 4], "Modify Selection"), ("shrink", ["radius": 4], "Modify Selection"),
        ("smooth", ["radius": 8], "Modify Selection"), ("border", ["width": 4], "Modify Selection"),
    ]
    for depth in [8, 16] {
        let document = try historyFixture(depth: depth)
        defer { document.close() }
        let controller = try editor(document)
        func call(_ tool: String, _ arguments: [String: Any], _ what: String) throws -> String {
            try historyStep(document, what) { _ = try agentOK(tool, document, arguments) }
        }
        findings.expect(try call("select_rect", rect, "\(depth)-bit select_rect"), "Selection",
                        "\(depth)-bit select_rect")
        for (operation, extra, want) in operations {
            _ = try agentOK("select_rect", document, rect)
            var arguments = extra
            arguments["operation"] = operation
            let what = "\(depth)-bit modify_selection \(operation)"
            findings.expect(try call("modify_selection", arguments, what), want, what)
        }
        _ = try agentOK("select_rect", document, rect)
        let load = "\(depth)-bit load_selection"
        findings.expect(try call("load_selection", ["from": "layer_alpha", "layer": 0], load),
                        "Load Selection", load)
        if depth == 8 {
            _ = try agentOK("select_rect", document, rect)
            let what = "8-bit calculations result selection"
            findings.expect(try call("calculations", ["result": "selection"], what),
                            "Calculations Selection", what)
        } else {
            let sheets: [(String, () -> Void, String)] = [
                ("Expand…", { controller.growSelection(nil) }, "Modify Selection"),
                ("Feather…", { controller.featherSelection(nil) }, "Feather Selection"),
            ]
            for (title, open, want) in sheets {
                _ = try agentOK("select_rect", document, rect)
                let what = "16-bit \(title) sheet's Apply"
                let name = try historyStep(document, what) {
                    try applyNativeMorphSheet(controller, what, open)
                }
                findings.expect(name, want, what)
            }
        }
    }
    try findings.finish("selection history names — at 8 and 16 bits select_rect records "
        + "\"Selection\", modify_selection the menu's names (Invert Selection, Feather Selection, "
        + "Modify Selection), load_selection \"Load Selection\", 8-bit calculations \"Calculations "
        + "Selection\" and the 16-bit Expand… and Feather… sheets \"Modify Selection\" and "
        + "\"Feather Selection\"")
}

/// "adjustment history names": over MCP at 8 and 16 bits, `add_adjustment_layer` levels records
/// "New Levels Layer", `edit_adjustment_layer` on it "Edit Levels Layer" and `apply_filter`
/// levels on layer 0 "Levels". At 16 bits from the menu path, Layer ▸ New Adjustment Layer ▸
/// Invert records "New Invert Layer", and the Levels session's commit "Edit Levels Layer" (edit),
/// "New Levels Layer" (create) and "Levels" (destructive).
func verifyAdjustmentHistoryNames() throws {
    let findings = HistoryNameFindings("[adjustment history names]")
    let levels: [String: Any] = ["black": 0.04, "white": 0.94, "gamma": 1.1]
    let edited: [String: Any] = ["black": 0.08, "white": 0.9, "gamma": 1.2]
    let menu: [String: Any] = ["black": 0.1, "white": 0.85, "gamma": 1.5]
    for depth in [8, 16] {
        let document = try historyFixture(depth: depth)
        defer { document.close() }
        let controller = try editor(document)
        var layer = -1
        let add = "\(depth)-bit add_adjustment_layer levels"
        findings.expect(try historyStep(document, add) {
            let reply = try agentOK("add_adjustment_layer", document, ["op": "levels", "params": levels])
            layer = (reply["layer"] as? NSNumber)?.intValue ?? -1
        }, "New Levels Layer", add)
        let edit = "\(depth)-bit edit_adjustment_layer levels"
        findings.expect(try historyStep(document, edit) {
            _ = try agentOK("edit_adjustment_layer", document, ["layer": layer, "params": edited])
        }, "Edit Levels Layer", edit)
        let apply = "\(depth)-bit apply_filter levels"
        findings.expect(try historyStep(document, apply) {
            _ = try agentOK("apply_filter", document, ["filter": "levels", "layer": 0, "gamma": 1.3])
        }, "Levels", apply)
        guard depth == 16 else { continue }
        guard let original = document.doc?.adjustmentPayload(layer) else {
            throw ProbeFailure(description: "\(findings.tag) layer \(layer) is no adjustment layer")
        }
        func session(_ mode: AdjustmentSheetMode, _ what: String) throws -> PrecisionAdjustmentSession {
            guard let session = PrecisionAdjustmentSession(document, canvas: controller.canvas, mode: mode)
            else { throw ProbeFailure(description: "\(findings.tag) \(what): no 16-bit session") }
            return session
        }
        let sessionEdit = "16-bit Levels session (edit)"
        findings.expect(try historyStep(document, sessionEdit) {
            try session(.edit(layer: layer, original: original), sessionEdit)
                .commit(op: .levels, params: menu)
        }, "Edit Levels Layer", sessionEdit)
        document.selectLayer(0)
        let sessionCreate = "16-bit Levels session (create)"
        findings.expect(try historyStep(document, sessionCreate) {
            try session(.create(selection: nil), sessionCreate).commit(op: .levels, params: menu)
        }, "New Levels Layer", sessionCreate)
        document.selectLayer(0)
        let invert = "16-bit Layer ▸ New Adjustment Layer ▸ Invert"
        findings.expect(try historyStep(document, invert) { controller.newAdjustmentLayer(.invert) },
                        "New Invert Layer", invert)
        document.selectLayer(0)
        let destructive = "16-bit Levels session (destructive)"
        findings.expect(try historyStep(document, destructive) {
            try session(.destructive, destructive).commit(op: .levels, params: menu)
        }, "Levels", destructive)
    }
    try findings.finish("adjustment history names — add_adjustment_layer, edit_adjustment_layer "
        + "and apply_filter levels record \"New Levels Layer\", \"Edit Levels Layer\" and "
        + "\"Levels\" at 8 and 16 bits; at 16 bits New Adjustment Layer ▸ Invert records \"New "
        + "Invert Layer\" and the Levels session's edit, create and destructive commits \"Edit "
        + "Levels Layer\", \"New Levels Layer\" and \"Levels\"")
}
