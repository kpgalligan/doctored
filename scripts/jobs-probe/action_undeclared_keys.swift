import AppKit

// "action undeclared keys": an Action step key its tool does not declare, in the Actions
// window (ActionJSONSheetController, ActionsViewController.importActionBundle(at:)). The Edit
// JSON sheet applies a baseline whose step 1 is `add_layer_mask {layer, kind, mode}` unchanged;
// refuses a new `brush_stroke {colr}` step 2 as `step 2: brush_stroke has no argument "colr"` and
// a changed step 1 as `step 1: add_layer_mask has no argument "mode"`; applies new
// `migrate_raw_decoder {migration}` and `add_layer_mask {index}` steps; and applies a Repair that
// removes a step 2 `Action.decode` refuses while leaving step 1 as the file held it. Import… of a
// bundle holding that step 1 installs it with `mode` kept and says
// `Imported “…” — step 1: add_layer_mask has no argument "mode" (kept as written; a run ignores
// it)`; a clean bundle says only `Imported “…”`.

/// An action file's text: `steps` under the probe's name, keys sorted.
private func aukJSON(_ steps: [[String: Any]]) throws -> String {
    let object: [String: Any] = [
        Action.fileKey: 1, "name": "Undeclared Keys Probe", "steps": steps,
    ]
    let data = try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
    return String(decoding: data, as: UTF8.self)
}

/// The step an earlier build may have saved: `add_layer_mask` with the undeclared `mode`.
private func aukStrayStep(kind: String = "hide_all") -> [String: Any] {
    ["tool": "add_layer_mask", "arguments": ["layer": 0, "kind": kind, "mode": "reveal_all"]]
}

/// A fresh Edit JSON sheet opened on `initial` over `host`'s window, its text replaced by
/// `edited` and Apply clicked: the action Apply handed on (nil when it was refused) and the
/// visible refusal ("" for none). A refused sheet is dismissed after it is read.
private func aukApply(_ host: NSViewController, initial: String, edited: String) throws
    -> (Action?, String) {
    var applied: Action?
    let sheet = ActionJSONSheetController(title: "Probe", hint: "probe", json: initial) {
        action, _ in
        applied = action
        return nil
    }
    host.presentAsSheet(sheet)
    try pumpUntil({ host.view.window?.attachedSheet != nil }, seconds: 5)
    guard let text = uiViews(sheet.view, as: NSTextView.self).first,
          let apply = buttons(sheet.view).first(where: { $0.title == "Apply" }) else {
        throw ProbeFailure(description: "[action undeclared keys] the sheet's text and Apply")
    }
    text.string = edited
    apply.performClick(nil)
    let refusal = uiViews(sheet.view, as: NSTextField.self)
        .first(where: { !$0.isHidden && $0.stringValue.hasPrefix("step ") })?.stringValue ?? ""
    // An applied sheet dismissed itself; a refused one stays up with its reason.
    if applied == nil { host.dismiss(sheet) }
    try pumpUntil({ host.view.window?.attachedSheet == nil }, seconds: 5)
    return (applied, refusal)
}

// MARK: - "action undeclared keys"

func verifyActionUndeclaredKeys() throws {
    let tag = "[action undeclared keys]"
    let points: [[Int]] = [[5, 5], [50, 30]]
    let baseline = try aukJSON([aukStrayStep()])
    var failures: [String] = []
    // The sheets present over a fixture's editor window, as the Actions window presents them.
    let host = try fixture(width: 40, height: 30)
    defer { host.close() }
    let hostEditor = try editor(host)

    // The Edit JSON sheet: (initial text, edited text, the refusal expected or nil to apply).
    let sheetCases: [(String, String, String, String?)] = [
        ("the baseline unchanged", baseline, baseline, nil),
        ("a new step 2 with colr", baseline,
         try aukJSON([aukStrayStep(), ["tool": "brush_stroke", "arguments": [
             "points": points, "size": 5, "colr": "#ff0000"]]]),
         "step 2: brush_stroke has no argument \"colr\""),
        ("a changed step 1", baseline, try aukJSON([aukStrayStep(kind: "reveal_all")]),
         "step 1: add_layer_mask has no argument \"mode\""),
        ("new recorded-only and other-spelling steps", baseline,
         try aukJSON([
             aukStrayStep(),
             ["tool": "migrate_raw_decoder", "arguments": [
                 "layer": 0, "migration": ["before": "{}", "after": "{}"]]],
             ["tool": "add_layer_mask", "arguments": ["index": 0, "kind": "hide_all"]],
         ]), nil),
        ("a Repair that removes a step Action.decode refuses",
         try aukJSON([aukStrayStep(), ["tool": "no_such_tool"]]), baseline, nil),
    ]
    for (what, initial, edited, refusal) in sheetCases {
        let (applied, shown) = try aukApply(hostEditor, initial: initial, edited: edited)
        if let refusal {
            if applied != nil || !shown.hasPrefix(refusal) {
                failures.append("\(tag) Edit JSON \(what) is refused as \"\(refusal)\": applied "
                                + "\(applied != nil), shown \"\(shown)\"")
            }
        } else if applied == nil || !shown.isEmpty {
            failures.append("\(tag) Edit JSON \(what) is applied: applied \(applied != nil), "
                            + "shown \"\(shown)\"")
        }
    }

    // Import…: a bundle holding the stray step, then a clean one.
    guard let window = ActionsWindowController.shared.contentViewController
            as? ActionsViewController else {
        throw ProbeFailure(description: "\(tag) the Actions window's controller")
    }
    _ = window.view
    let bundles = directory.appendingPathComponent("action-undeclared-keys", isDirectory: true)
    func importBundle(_ name: String, _ step: [String: Any]) throws -> String {
        try? ActionLibrary.delete(name)
        let bundle = bundles.appendingPathComponent(
            ActionLibrary.slug(for: name) + ".draction", isDirectory: true)
        try FileManager.default.createDirectory(at: bundle, withIntermediateDirectories: true)
        let object: [String: Any] = [Action.fileKey: 1, "name": name, "steps": [step]]
        try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
            .write(to: bundle.appendingPathComponent("action.json"))
        window.importActionBundle(at: bundle)
        return uiViews(window.view, as: NSTextField.self)
            .first(where: { $0.stringValue.hasPrefix("Imported") })?.stringValue ?? ""
    }
    let stray = "Stray Keys Probe"
    let strayStatus = try importBundle(stray, aukStrayStep())
    let expected = "Imported “\(stray)” — step 1: add_layer_mask has no argument \"mode\" "
        + "(kept as written; a run ignores it)"
    let kept = ActionLibrary.action(named: stray)?.steps.first?.arguments["mode"] as? String
    if strayStatus != expected || kept != "reveal_all" {
        failures.append("\(tag) Import… installs the stray step as written and names it: status "
                        + "\"\(strayStatus)\", mode kept \(kept ?? "-")")
    }
    let clean = "Clean Keys Probe"
    let cleanStatus = try importBundle(
        clean, ["tool": "add_layer_mask", "arguments": ["layer": 0, "kind": "hide_all"]])
    if cleanStatus != "Imported “\(clean)”" {
        failures.append("\(tag) a clean bundle's status names nothing: \"\(cleanStatus)\"")
    }
    try ActionLibrary.delete(stray)
    try ActionLibrary.delete(clean)

    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: \(tag) Edit JSON applies an unchanged step holding an undeclared key, refuses a "
          + "new or changed one by step number, accepts a recorded migration and the other layer "
          + "spelling, and applies a Repair around such a step; Import… installs it as written "
          + "and names it in the status line, and a clean bundle's status names nothing")
}
