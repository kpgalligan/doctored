import AppKit

// "layers panel lock badge": a row's lock badge draws a closed padlock for every lock (the outline
// one for a partial lock, the filled one for Lock All), takes a click inside its lock glyph and
// nowhere else, and its click offers Layer ▸ Lock's own menu acting on the clicked row's layer:
// that layer becomes the primary (the whole selection, or the primary of a selection that already
// holds it), the menu's checkmark describes it, its item unlocks only it, and the menu's anchor is
// the row's CURRENT cell after a reload. The case calls the methods the click calls and never
// `showLockBadgeMenu`, whose pop-up would track modally; no event is posted.

private final class LockBadgeFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func row(_ what: String, _ body: () throws -> Void) {
        do { try body() } catch { failures.append("\(what): \(error)") }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// Row `idx`'s current cell, made if need be and laid out.
private func lplCell(_ panel: LayersPanelViewController, _ idx: Int) throws -> LayerCellView {
    guard let row = panel.row(forLayerIndex: idx),
          let cell = panel.tableView.view(atColumn: 0, row: row, makeIfNecessary: true)
            as? LayerCellView
    else { throw ProbeFailure(description: "layer \(idx) has no cell") }
    cell.layoutSubtreeIfNeeded()
    return cell
}

/// The `$layer` name a recorded argument carries.
private func lplName(_ value: Any?) -> String? {
    ((value as? [String: Any])?["$layer"] as? [String: Any])?["name"] as? String
}

/// The badge menu's item titled `title`, validated by the editor as AppKit validates it.
private func lplItem(_ menu: NSMenu, _ title: String) throws -> NSMenuItem {
    guard let item = menu.items.first(where: { $0.title == title }) else {
        throw ProbeFailure(description: "the badge menu has no \(title): \(menu.items.map(\.title))")
    }
    return item
}

func verifyLayersPanelLockBadge() throws {
    let tag = "[layers panel lock badge]"
    let findings = LockBadgeFindings(tag)
    defer { if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() } }

    findings.row("glyphs") {
        let cases: [(String, LockFlags, LockFlags, String?)] = [
            ("own Position", .position, [], "lock"), ("own Lock All", .all, [], "lock.fill"),
            ("inherited Transparency", [], .transparency, "lock"),
            ("inherited Lock All", [], .all, "lock.fill"), ("none", [], [], nil),
        ]
        for (name, own, inherited, want) in cases {
            let got = LayerBadgeView.lockGlyph(locks: own, inherited: inherited)?.symbol
            findings.check(got == want, "\(name) draws \(got ?? "nothing"), want \(want ?? "nothing")")
        }
    }

    findings.row("a standalone badge") {
        let host = NSView(frame: NSRect(x: 0, y: 0, width: 120, height: 40))
        let badge = LayerBadgeView(frame: NSRect(x: 60, y: 10, width: 31, height: 20))
        badge.locks = .position
        badge.linked = true
        host.addSubview(badge)
        badge.onLockClick = {}
        guard let box = badge.lockBadgeRect else {
            throw ProbeFailure(description: "a position-locked badge has no lock box")
        }
        let lock = host.convert(NSPoint(x: box.midX, y: box.midY), from: badge)
        // The link glyph's box: one 14 pt side and the 3 pt gap after the lock's.
        let link = host.convert(NSPoint(x: box.maxX + 3 + box.width / 2, y: box.midY), from: badge)
        findings.check(badge.hitTest(lock) === badge, "the lock glyph does not take the click")
        findings.check(badge.hitTest(link) == nil, "the link glyph takes the click")
        badge.onLockClick = nil
        findings.check(badge.hitTest(lock) == nil, "an unwired lock glyph takes the click")
    }

    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let bottom = document.activeLayerIndex
    let added = try agentOK("new_layer", document, ["name": "Top"])
    guard let top = added["layer"] as? Int, let bottomName = document.doc?.layerInfo(bottom)?.name
    else { throw ProbeFailure(description: "\(tag) new_layer gave no layer: \(added)") }
    _ = try agentOK("set_layer_lock", document, ["layer": top, "locks": ["position"]])
    guard let panel = controller.layersPanel else { throw ProbeFailure(description: "\(tag) no panel") }
    _ = panel.view
    panel.reload()
    document.undoManager?.removeAllActions()

    findings.row("(a) wiring") {
        let cell = try lplCell(panel, top)
        let badge = cell.statusBadge
        guard let box = badge.lockBadgeRect, let superview = cell.superview else {
            throw ProbeFailure(description: "Top's row has no lock box or no superview")
        }
        let point = superview.convert(NSPoint(x: box.midX, y: box.midY), from: badge)
        findings.check(cell.hitTest(point) === badge,
                       "Top's row answers \(String(describing: cell.hitTest(point))) at its lock glyph")
    }

    findings.row("(b) another row") {
        document.setLayerSelection(.single(bottom))
        panel.reload()
        ActionRecorder.shared.start()
        let menu = panel.lockBadgeMenu(forLayer: top)
        let steps = ActionRecorder.shared.stop()
        guard let menu else { throw ProbeFailure(description: "Top's badge offers no menu") }
        findings.check(document.layerSelection == .single(top),
                       "the badge left the selection \(document.layerSelection)")
        findings.check(steps.map(\.tool) == ["set_active_layer"]
                       && lplName(steps.first?.arguments["index"]) == "Top",
                       "the badge recorded \(steps.map(\.tool)) \(steps.first?.arguments ?? [:])")
        let reference = AppDelegate.lockMenu()
        findings.check(menu.items.map(\.title) == reference.items.map(\.title)
                       && menu.items.map(\.action) == reference.items.map(\.action)
                       && menu.items.map(\.keyEquivalent) == reference.items.map(\.keyEquivalent),
                       "the badge menu is \(menu.items.map(\.title)), Layer ▸ Lock "
                       + "\(reference.items.map(\.title))")
        let position = try lplItem(menu, "Position")
        findings.check(controller.validateUserInterfaceItem(position) && position.state == .on,
                       "Position validates with state \(position.state.rawValue) for Top")
        let entries = document.history.cursor
        if let action = position.action {
            findings.check(NSApp.sendAction(action, to: controller, from: position),
                           "Position was not delivered")
        }
        findings.check(document.doc?.lockFlags(top).contains(.position) == false
                       && document.doc?.lockFlags(bottom).isEmpty == true,
                       "Position left Top \(document.doc?.lockFlags(top).names ?? []) and the bottom "
                       + "layer \(document.doc?.lockFlags(bottom).names ?? [])")
        findings.check(document.history.cursor == entries + 1,
                       "Position made \(document.history.cursor - entries) steps")
    }

    findings.row("(c) a selected row") {
        _ = try agentOK("set_layer_lock", document, ["layer": top, "locks": ["position"]])
        guard let topRow = panel.row(forLayerIndex: top), let bottomRow = panel.row(forLayerIndex: bottom)
        else { throw ProbeFailure(description: "the rows are gone") }
        document.setLayerSelection(LayerSelection(primary: bottom, others: [top]))
        panel.isReloading = true
        panel.tableView.selectRowIndexes(IndexSet([topRow, bottomRow]), byExtendingSelection: false)
        panel.isReloading = false
        ActionRecorder.shared.start()
        let menu = panel.lockBadgeMenu(forLayer: top)
        let steps = ActionRecorder.shared.stop()
        guard let menu else { throw ProbeFailure(description: "Top's badge offers no menu") }
        findings.check(panel.tableView.selectedRowIndexes == IndexSet([topRow, bottomRow]),
                       "the badge left rows \(Array(panel.tableView.selectedRowIndexes)) selected")
        findings.check(document.layerSelection == LayerSelection(primary: top, others: [bottom]),
                       "the badge left the selection \(document.layerSelection)")
        findings.check(steps.map(\.tool) == ["set_selected_layers"]
                       && lplName(steps.first?.arguments["primary"]) == "Top",
                       "the badge recorded \(steps.map(\.tool)) \(steps.first?.arguments ?? [:])")
        let position = try lplItem(menu, "Position")
        findings.check(controller.validateUserInterfaceItem(position) && position.state == .on,
                       "Position validates with state \(position.state.rawValue) for a selected Top")
        // Top is the primary now: a second click changes and records nothing.
        let selection = document.layerSelection
        ActionRecorder.shared.start()
        _ = panel.lockBadgeMenu(forLayer: top)
        let again = ActionRecorder.shared.stop()
        findings.check(document.layerSelection == selection && again.isEmpty,
                       "a click on the primary's badge moved the selection to "
                       + "\(document.layerSelection) and recorded \(again.map(\.tool))")
    }

    findings.row("(d) the anchor after a reload") {
        _ = try agentOK("set_layer_lock", document, ["layer": bottom, "locks": ["transparency"]])
        panel.reload()
        let before = try lplCell(panel, top).statusBadge
        try require(before.window != nil, "Top's badge has no window before the reload")
        guard panel.lockBadgeMenu(forLayer: bottom) != nil else {
            throw ProbeFailure(description: "\(bottomName)'s badge offers no menu")
        }
        // The reload a committed transform causes when the selection moves.
        panel.reload()
        findings.check(before.window == nil, "the reload kept Top's old badge in the window")
        guard let anchor = panel.lockBadgeAnchor(forLayer: bottom) else {
            throw ProbeFailure(description: "\(bottomName)'s badge has no anchor after the reload")
        }
        let current = try lplCell(panel, bottom).statusBadge
        findings.check(anchor.badge.window != nil && anchor.badge === current,
                       "the anchor is a badge \(anchor.badge.window == nil ? "without" : "with") a "
                       + "window, \(anchor.badge === current ? "" : "not ")the row's current one")
    }
    try findings.finish()
    print("PASS: layers panel lock badge — own and inherited partial locks draw lock, Lock All "
        + "lock.fill, none nothing; the badge takes a click at its lock glyph only while wired, and "
        + "a real row's lock glyph takes it; the click makes another row the whole selection "
        + "(set_active_layer) and a selected row the primary (set_selected_layers), its menu is "
        + "Layer ▸ Lock's with Position checked for that layer and unlocking only it in one step, "
        + "and the anchor is the row's current badge after a reload")
}
