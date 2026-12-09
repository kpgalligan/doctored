import AppKit

// "warp sheet preflight" and "warp sheet nodes and wording": Layer ▸ Warp… through the editor's
// own action and the sheet's own controls. "mesh warp chrome": Edit ▸ Puppet Warp and Perspective
// Warp, their options bars, the status bar and the tool rail. Each case collects its failed
// checks, so one run names every one of them.

private final class WarpFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: String) {
        if !passed { failures.append(message) }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

// MARK: - The sheet

/// One open Warp sheet, driven through its controls' own actions.
private struct WarpSheetDriver {
    let sheet: PersistedWarpSheetController
    let tag: String

    static func open(_ controller: EditorViewController, _ tag: String) throws -> WarpSheetDriver {
        let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
        controller.showPersistedWarp(nil)
        let opened = {
            (controller.presentedViewControllers ?? [])
                .compactMap { $0 as? PersistedWarpSheetController }
                .last { !known.contains(ObjectIdentifier($0)) }
        }
        try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
        guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Warp sheet") }
        return WarpSheetDriver(sheet: sheet, tag: tag)
    }

    var isShown: Bool { sheet.view.window?.isVisible == true }

    func control<T: NSView>(_ id: String, as type: T.Type) throws -> T {
        try uiControl(sheet.view, id: id, as: type)
    }

    /// The node pop-up's chosen index.
    func node() throws -> Int { try control("warp-node", as: NSPopUpButton.self).indexOfSelectedItem }

    func titles() throws -> [String] { try control("warp-node", as: NSPopUpButton.self).itemTitles }

    /// Chooses an item as a click does; the chosen node's typed values are saved first.
    func choose(_ id: String, _ index: Int) throws {
        let popup = try control(id, as: NSPopUpButton.self)
        popup.selectItem(at: index)
        try uiSend(popup, "\(tag) \(id) \(index)")
    }

    func type(dx: String? = nil, dy: String? = nil) throws {
        if let dx { try control("warp-dx", as: NSTextField.self).stringValue = dx }
        if let dy { try control("warp-dy", as: NSTextField.self).stringValue = dy }
    }

    /// The chosen node's two fields.
    func shown() throws -> [Double?] {
        [Double(try control("warp-dx", as: NSTextField.self).stringValue),
         Double(try control("warp-dy", as: NSTextField.self).stringValue)]
    }

    func press(_ id: String) throws { try uiSend(try control(id, as: NSButton.self), "\(tag) \(id)") }

    /// The sheet's message line.
    func note() throws -> String {
        guard let field = Mirror(reflecting: sheet).children.first(where: { $0.label == "note" })?.value
                as? NSTextField else { throw ProbeFailure(description: "\(tag) no note") }
        return field.stringValue
    }

    /// The text of every label on the card.
    func labels() -> [String] { uiViews(sheet.view, as: NSTextField.self).map(\.stringValue) }

    func waitClosed() throws { try pumpUntil({ !isShown && !BackgroundWork.occupied }, seconds: 60) }

    func cancel() throws {
        guard isShown else { return }
        try press("warp-cancel")
        try waitClosed()
    }
}

/// The bound for one moved node of a 3 × 3 grid over `width` × `height` with every other node
/// still, worked out here: each cell that touches it has a row sum of |v| (2/w + 2/h), at most 0.5.
private func loneNodeBound(width: Int, height: Int) -> Double {
    0.5 / (2 / Double(width) + 2 / Double(height))
}

/// `value` cut to `decimals` places toward 0.
private func cut(_ value: Double, _ decimals: Int) -> String {
    let unit = pow(10, Double(decimals))
    return String(format: "%.\(decimals)f", (value * unit).rounded(.towardZero) / unit)
}

/// "warp sheet preflight": a field past the core's bound, and a plan the core refuses, leave the
/// sheet open with every value; a field in range applies as one step.
func verifyWarpSheetPreflight() throws {
    let tag = "[warp sheet preflight]"
    let findings = WarpFindings(tag)
    let (width, height) = (1025, 1107)
    let bound = loneNodeBound(width: width, height: height)
    let depths: [(name: String, make: () throws -> ImageDocument)] = [
        ("8-bit", { try fixture(width: width, height: height) }),
        ("16-bit", { try precisionFixture(width: width, height: height) }),
    ]
    for (name, make) in depths {
        let document = try make()
        defer { document.close() }
        let controller = try editor(document)
        let base = document.doc

        // The agent's set is refused in band with the node, its range and nothing changed.
        var displacements = [[Double]](repeating: [0, 0], count: 9)
        displacements[4] = [0, -150]
        let refused = try agentCall("warp_layer", document, [
            "operation": "set", "layer": 0, "target": "pixels", "columns": 3, "rows": 3,
            "displacements": displacements, "filter": "bicubic"])
        let agentSentence = "Node 4 (row 2, column 2) is moved too far: with the other nodes unchanged "
            + "its dy must be from -\(cut(bound, 3)) to \(cut(bound, 3))."
        findings.check(refused.isError && refused.text.contains(agentSentence) && document.doc === base,
                       "\(name): warp_layer answered \"\(refused.text)\", not \"\(agentSentence)\"")

        // Node 4 is at fault, but node 2 is the one chosen at Apply.
        let alerts = AutomationAlerts.recorded.count
        let driver = try WarpSheetDriver.open(controller, "\(tag) \(name)")
        try driver.choose("warp-node", 4)
        try driver.type(dy: "-150")
        try driver.choose("warp-node", 2)
        try driver.type(dx: "10")
        try driver.press("warp-apply")
        try pumpUntil({ !BackgroundWork.occupied }, seconds: 60)
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        guard driver.isShown else {
            findings.check(false, "\(name): Apply past the bound closed the sheet: \(uiAlerts())")
            continue
        }
        let sentence = "Row 2, Column 2 is moved too far. With the other nodes where they are, its "
            + "Move Y can be from -\(cut(bound, 1)) to \(cut(bound, 1))."
        findings.check(try driver.note() == sentence,
                       "\(name): the note reads \"\(try driver.note())\", not \"\(sentence)\"")
        findings.check(try driver.node() == 4, "\(name): node \(try driver.node()) is chosen, not 4")
        findings.check(try driver.shown() == [0, -150],
                       "\(name): node 4 shows \(try driver.shown())")
        try driver.choose("warp-node", 2)
        findings.check(try driver.shown() == [10, 0],
                       "\(name): node 2 shows \(try driver.shown())")
        findings.check(AutomationAlerts.recorded.count == alerts && document.doc === base,
                       "\(name): Apply past the bound showed an alert or edited: \(uiAlerts())")
        guard name == "8-bit" else {
            try driver.cancel()
            continue
        }

        // A refusal of the plan's own: a mask target on a layer with no mask.
        try driver.choose("warp-node", 4)
        try driver.type(dy: "-120")
        try driver.choose("warp-target", 1)
        try driver.press("warp-apply")
        try pumpUntil({ !BackgroundWork.occupied }, seconds: 60)
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        guard driver.isShown else {
            findings.check(false, "\(name): Apply on a missing mask closed the sheet: \(uiAlerts())")
            continue
        }
        findings.check(try driver.note() == "warp target has no mask",
                       "\(name): the missing mask's note reads \"\(try driver.note())\"")
        findings.check(try driver.node() == 4 && driver.shown() == [0, -120],
                       "\(name): after the missing mask node \(try driver.node()) shows \(try driver.shown())")
        try driver.choose("warp-node", 2)
        findings.check(try driver.shown() == [10, 0],
                       "\(name): after the missing mask node 2 shows \(try driver.shown())")
        findings.check(AutomationAlerts.recorded.count == alerts && document.doc === base,
                       "\(name): the missing mask showed an alert or edited: \(uiAlerts())")

        // In range: one step, and no lattice left on the canvas.
        let entries = document.history.entries.count
        try driver.choose("warp-target", 0)
        try driver.press("warp-apply")
        findings.check(controller.canvas.warpLatticeOverlay == nil,
                       "\(name): the lattice is still drawn when Apply returns")
        try driver.waitClosed()
        findings.check(document.doc !== base && document.history.entries.count == entries + 1
                       && document.undoManager?.undoActionName == "Warp Layer",
                       "\(name): Apply in range made \(document.history.entries.count - entries) steps: "
                       + uiAlerts())
        findings.check(controller.canvas.warpLatticeOverlay == nil,
                       "\(name): the lattice is still drawn after Apply")
    }
    try findings.finish()
    print("PASS: warp sheet preflight — at 8 and 16 bits a node past the bound keeps the sheet open on that "
        + "node with every value and its range (±\(cut(bound, 1)) px), and warp_layer refuses with the same "
        + "node and ±\(cut(bound, 3)); a missing mask shows in the open sheet; Apply in range is one step")
}

/// "warp sheet nodes and wording": moved nodes are marked, the sheet opens on the first, the
/// lattice draws while it is up, the words are plain and an Indexed document is applied at once.
func verifyWarpSheetNodes() throws {
    let tag = "[warp sheet nodes and wording]"
    let findings = WarpFindings(tag)
    func expect(_ actual: String, _ expected: String, _ what: String) {
        findings.check(actual == expected, "\(what) reads \"\(actual)\", not \"\(expected)\"")
    }
    let plain = (1...3).flatMap { row in (1...3).map { "Row \(row), Column \($0)" } }

    do {
        let document = try fixture(width: 1025, height: 1107)
        defer { document.close() }
        let controller = try editor(document)
        let canvas: ImageCanvasView = controller.canvas
        var displacements = [[Double]](repeating: [0, 0], count: 9)
        displacements[4] = [0, -120]
        displacements[5] = [3, 0]
        _ = try agentOK("warp_layer", document, [
            "operation": "set", "layer": 0, "target": "pixels", "columns": 3, "rows": 3,
            "displacements": displacements, "filter": "bicubic"])

        let driver = try WarpSheetDriver.open(controller, tag)
        driver.sheet.view.layoutSubtreeIfNeeded()
        var marked = plain
        marked[4] += " (moved)"
        marked[5] += " (moved)"
        findings.check(try driver.node() == 4, "the sheet opened on node \(try driver.node()), not 4")
        findings.check(try driver.shown() == [0, -120], "it opened showing \(try driver.shown())")
        findings.check(try driver.titles() == marked, "the nodes are titled \(try driver.titles())")
        if let overlay = canvas.warpLatticeOverlay {
            findings.check(overlay.columns == 3 && overlay.rows == 3 && overlay.nodes.count == 9
                           && overlay.selected == 4,
                           "the lattice is \(overlay.columns) × \(overlay.rows) on node \(overlay.selected)")
            findings.check(overlay.nodes.count == 9 && overlay.nodes[4] == CGPoint(x: 512.5, y: 433.5)
                           && overlay.nodes[0] == .zero && overlay.nodes[8] == CGPoint(x: 1025, y: 1107),
                           "the lattice's nodes are \(overlay.nodes)")
            findings.check(overlay.moved.enumerated().filter(\.element).map(\.offset) == [4, 5],
                           "the lattice marks \(overlay.moved)")
        } else {
            findings.check(false, "no lattice on the canvas while the sheet is up")
        }

        // The words.
        let labels = driver.labels()
        let hint = "Bend the layer or its mask by moving the nodes of a grid. The warp stays with the "
            + "layer; reopen Layer ▸ Warp… to change or remove it."
        findings.check(labels.contains(hint), "no hint \"\(hint)\" among \(labels)")
        findings.check(labels.contains("Move X:") && labels.contains("Move Y:"), "the labels are \(labels)")
        expect(try driver.note(), "Move X and Move Y shift the chosen node, in canvas pixels. Changing "
               + "Columns or Rows clears the moved nodes.", "the note")
        expect(try driver.control("warp-reset", as: NSButton.self).title, "Reset Nodes", "the reset button")
        for id in ["warp-dx", "warp-dy"] {
            let field = try driver.control(id, as: NSTextField.self)
            findings.check(abs(field.frame.width - 96) <= 0.5, "\(id) is \(field.frame.width) pt wide, not 96")
            // Behind the sheets' 22 pt inset, 106 pt label column and 12 pt gap, whatever the nodes' titles.
            let x = field.convert(field.bounds, to: driver.sheet.view).minX
            findings.check(abs(x - 140) <= 1, "\(id) starts at \(x) pt, not 140")
        }

        // A typed value marks its node and moves the lattice; a bad one is named and kept out.
        try driver.choose("warp-node", 0)
        try driver.type(dx: "5")
        try driver.choose("warp-node", 1)
        marked[0] += " (moved)"
        findings.check(try driver.titles() == marked, "after a move the nodes are titled \(try driver.titles())")
        findings.check(canvas.warpLatticeOverlay?.nodes.first == CGPoint(x: 5, y: 0)
                       && canvas.warpLatticeOverlay?.selected == 1,
                       "after a move the lattice is \(String(describing: canvas.warpLatticeOverlay))")
        try driver.type(dx: "wide")
        try driver.choose("warp-node", 3)
        expect(try driver.note(), "Move X and Move Y must each be a number from -30000 to 30000.",
               "a bad value's note")
        findings.check(try driver.node() == 1, "a bad value moved the choice to node \(try driver.node())")
        try driver.choose("warp-columns", 2)
        findings.check(try driver.control("warp-columns", as: NSPopUpButton.self).indexOfSelectedItem == 1
                       && driver.titles().count == 9, "a bad value left Columns off the grid's own count")
        try driver.type(dx: "0")

        // Columns clears every node, and Reset Nodes the moved ones.
        try driver.choose("warp-columns", 2)
        expect(try driver.note(), "Changing Columns or Rows cleared the moved nodes.", "the cleared note")
        findings.check(try driver.titles().count == 12 && !driver.titles().contains { $0.contains("moved") }
                       && canvas.warpLatticeOverlay?.nodes.count == 12,
                       "4 columns left \(try driver.titles()) and "
                       + "\(String(describing: canvas.warpLatticeOverlay?.nodes.count)) lattice nodes")
        try driver.type(dy: "4")
        try driver.choose("warp-node", 1)
        findings.check(try driver.titles().first == "Row 1, Column 1 (moved)",
                       "node 0 of 4 columns is titled \(try driver.titles().first ?? "nothing")")
        try driver.press("warp-reset")
        findings.check(!(try driver.titles().contains { $0.contains("moved") })
                       && canvas.warpLatticeOverlay?.moved.contains(true) == false,
                       "Reset Nodes left \(try driver.titles())")
        findings.check(try driver.note().hasPrefix("Move X and Move Y shift"),
                       "Reset Nodes left the note \"\(try driver.note())\"")
        // Cancel with a value still being typed: the field ends its editing as the sheet goes.
        let field = try driver.control("warp-dy", as: NSTextField.self)
        findings.check(field.window?.makeFirstResponder(field) == true && field.currentEditor() != nil,
                       "Move Y took no editing")
        field.currentEditor()?.string = "7"
        try driver.cancel()
        field.window?.makeFirstResponder(nil)
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        findings.check(canvas.warpLatticeOverlay == nil, "the lattice is still drawn after Cancel")
    }

    // Indexed Color keeps no warp: applied at once, with nothing to remove or bake.
    do {
        let document = try precisionFixture(width: 64, height: 48) { source in
            guard let precision = source.precision else {
                throw ProbeFailure(description: "\(tag) no typed source")
            }
            let context = try PrecisionWorkContext()
            return try RasterDocument(precision: precision.convertToIndexed(
                options: ["palette": "uniform", "colors": 16, "transparency": false, "dither": "none"],
                workingLimit: context.limit, otherRetained: context.otherRetained, control: nil))
        }
        defer { document.close() }
        let controller = try editor(document)
        guard let base = document.doc, base.isIndexed else {
            throw ProbeFailure(description: "\(tag) the fixture is not Indexed Color")
        }
        let driver = try WarpSheetDriver.open(controller, "\(tag) Indexed")
        let labels = driver.labels()
        let hint = "Bend the layer by moving the nodes of a grid. In an Indexed Color document the bend "
            + "goes into the pixels at once and cannot be reopened."
        findings.check(labels.contains(hint), "Indexed: no hint \"\(hint)\" among \(labels)")
        expect(try driver.note(), "Move X and Move Y shift the chosen node, in canvas pixels. Each Apply "
               + "bends the current pixels again; use Edit ▸ Undo to adjust or remove it.", "Indexed: the note")
        for id in ["warp-clear", "warp-bake"] {
            findings.check(try !driver.control(id, as: NSButton.self).isEnabled, "Indexed: \(id) is enabled")
        }
        try driver.press("warp-apply")
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        findings.check(driver.isShown && document.doc === base, "Indexed: an Apply that moves no node closed")
        if driver.isShown {
            expect(try driver.note(), "This warp is already in the pixels, and moving no node changes nothing. "
                   + "Use Edit ▸ Undo to remove it.", "Indexed: the identity note")
            try driver.cancel()
        }
        findings.check(controller.canvas.warpLatticeOverlay == nil, "Indexed: the lattice is still drawn")
    }
    try findings.finish()
    print("PASS: warp sheet nodes and wording — a reopened warp is on its first moved node, marks each moved "
        + "node and draws its lattice until the sheet closes; the hint, labels, notes and 96 pt fields; an "
        + "Indexed document is applied at once")
}

// MARK: - The mesh warp sessions' chrome

/// The rail's fill at the left edge of `tool`'s slot, clear of its icon.
private func railFill(_ rail: ToolRailView, _ tool: EditorTool) throws -> NSColor {
    rail.display()
    guard let point = rail.slotPoint(for: tool, at: CGPoint(x: 0.12, y: 0.5)),
          let rep = rail.bitmapImageRepForCachingDisplay(in: rail.bounds) else {
        throw ProbeFailure(description: "no slot for \(tool)")
    }
    rail.cacheDisplay(in: rail.bounds, to: rep)
    let scale = CGFloat(rep.pixelsWide) / rail.bounds.width
    guard let color = rep.colorAt(x: Int(point.x * scale), y: Int(point.y * scale)) else {
        throw ProbeFailure(description: "no pixel in \(tool)'s slot")
    }
    return color
}

/// "mesh warp chrome": while Puppet or Perspective Warp is open the status bar names it, the rail
/// shows no tool as current, and Commit and Cancel are in the bar at 1280 pt (Perspective Warp's, whose
/// bar is shorter, at 900 and 800 pt too); closing gives the tool back.
func verifyMeshWarpChrome() throws {
    let tag = "[mesh warp chrome]"
    let findings = WarpFindings(tag)
    let document = try fixture(width: 240, height: 180)
    defer { document.close() }
    let controller = try editor(document)
    let canvas: ImageCanvasView = controller.canvas
    guard let rail = controller.toolRail, let window = controller.view.window else {
        throw ProbeFailure(description: "\(tag) no rail or window")
    }
    let status = try uiControl(controller.view, id: "status-tool", as: StatusSegment.self)
    controller.selectTool(.select)
    let selectStatus = status.text

    /// The bar's hidden option ids at a `width` pt content size.
    func hidden(_ width: CGFloat) -> [String] {
        window.setContentSize(NSSize(width: width, height: 800))
        controller.view.layoutSubtreeIfNeeded()
        controller.optionsBar.layoutSubtreeIfNeeded()
        return controller.optionsBar.subviews.filter(\.isHidden).compactMap { $0.identifier?.rawValue }
    }
    /// The rail: `.select`'s slot looks like `.move`'s (no current tool), or is filled as current.
    func railIsNeutral() throws -> Bool { try railFill(rail, .select) == railFill(rail, .move) }
    findings.check(try !railIsNeutral(), "the rail fills no slot for .select before a session")

    let sessions: [(name: String, prefix: String, widths: [CGFloat], open: () -> Void, isOpen: () -> Bool,
                    cancel: () -> Void)] = [
        ("Puppet Warp", "puppet", [1280], { controller.showPuppetWarp(nil) },
         { canvas.puppetWarpSession != nil }, { controller.cancelPuppetWarp() }),
        ("Perspective Warp", "perspective", [1280, 900, 800], { controller.showPerspectiveWarp(nil) },
         { canvas.perspectiveWarpSession != nil }, { controller.cancelPerspectiveWarp() }),
    ]
    for session in sessions {
        session.open()
        guard session.isOpen() else {
            throw ProbeFailure(description: "\(tag) \(session.name) did not open: \(uiAlerts())")
        }
        let want = "\(session.name) · Return commits, Esc cancels"
        findings.check(status.text == want, "\(session.name): the status bar reads \"\(status.text)\"")
        findings.check(rail.isSuspended, "\(session.name): the rail is not suspended")
        findings.check(try railIsNeutral(), "\(session.name): the rail fills .select's slot as current")
        findings.check(rail.selectedTool == .select && controller.currentTool == .select,
                       "\(session.name): the tool became \(rail.selectedTool)")
        for width in session.widths {
            let ids = hidden(width)
            print("INFO: \(tag) \(session.name) at \(Int(width)) pt (a \(Int(controller.optionsBar.frame.width)) "
                + "pt bar) hides \(ids.isEmpty ? "nothing" : ids.joined(separator: ", "))")
            for id in ["\(session.prefix).cancel", "\(session.prefix).commit"] where ids.contains(id) {
                findings.check(false, "\(session.name): \(id) is in More at \(Int(width)) pt")
            }
        }
        session.cancel()
        findings.check(!session.isOpen() && !rail.isSuspended, "\(session.name): Cancel left the rail suspended")
        findings.check(try !railIsNeutral(), "\(session.name): Cancel left no slot filled")
        findings.check(status.text == selectStatus && status.text == EditorTool.select.displayNameWithKey,
                       "\(session.name): Cancel left the status bar at \"\(status.text)\"")
    }

    controller.freeTransform(nil)
    if controller.isTransforming {
        let ids = hidden(1280)
        print("INFO: \(tag) Free Transform at 1280 pt hides \(ids.isEmpty ? "nothing" : ids.joined(separator: ", "))")
        controller.endTransformSession()
    } else {
        print("INFO: \(tag) Free Transform did not open: \(uiAlerts())")
    }
    try findings.finish()
    print("PASS: mesh warp chrome — Puppet and Perspective Warp name themselves in the status bar, leave the "
        + "rail with no current tool and keep Cancel and Commit in the bar; closing restores the tool")
}
