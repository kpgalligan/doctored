import AppKit

// The tool rail's group menus and the tools' glyphs: "tool rail group menu" (a right-click, a
// Control-click and a hold open a grouped slot's menu; a click, a hold on a single slot and a
// triangle press open none beyond the triangle's one) and "tool glyphs" (every symbol resolves,
// none repeats, no two slots show one shape only mirrored or filled, and the Gradient bar's Linear
// segment is the tool's glyph). Synthetic events go straight to the rail's handlers, and a
// recording `PopUpMenu.show` stands in for every menu.

// MARK: - "tool rail group menu"

/// The selection slot's menu opens on a right-click, a Control-click and a 0.4 s hold without
/// selecting from the menu's own press; a press and release, a hold on Move and the triangle's
/// own press add no menu of their own.
func verifyToolRailGroupMenu() throws {
    let findings = OptionProbeFindings("[tool rail group menu]")
    let recorder = OptionMenuRecorder()
    defer { recorder.restore() }
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    guard let rail = controller.toolRail else { throw ProbeFailure(description: "no tool rail") }
    let group = EditorTool.railGroups[0]
    let titles = group.map(\.displayName)
    /// A point of the selection slot, as fractions of it from its top left.
    func slot(_ x: CGFloat = 0.5, _ y: CGFloat = 0.5) throws -> NSPoint {
        guard let point = group.lazy.compactMap({
            rail.slotPoint(for: $0, at: CGPoint(x: x, y: y))
        }).first else { throw ProbeFailure(description: "the selection slot has no point") }
        return point
    }
    /// The point `inset` pt in from the selection slot's bottom-right corner.
    func corner(_ inset: CGFloat) throws -> NSPoint {
        try slot((DS.railSlot - inset) / DS.railSlot, (DS.railSlot - inset) / DS.railSlot)
    }
    func event(_ type: NSEvent.EventType, _ point: NSPoint,
               _ modifiers: NSEvent.ModifierFlags = []) throws -> NSEvent {
        try optionMouse(rail, type, at: point, modifiers: modifiers)
    }
    func pump(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }

    findings.check("right-click") {
        controller.selectTool(.move)
        let before = recorder.menus.count
        rail.rightMouseDown(with: try event(.rightMouseDown, try slot()))
        try require(recorder.menus.count == before + 1 && recorder.lastTitles == titles
                        && controller.currentTool == .move,
                    "a right-click showed \(recorder.menus.count - before) menu(s) of "
                    + "\(recorder.lastTitles) and left \(controller.currentTool)")
    }
    findings.check("control-click") {
        controller.selectTool(.move)
        let before = recorder.menus.count
        rail.mouseDown(with: try event(.leftMouseDown, try slot(), .control))
        rail.mouseUp(with: try event(.leftMouseUp, try slot(), .control))
        try require(recorder.menus.count == before + 1 && recorder.lastTitles == titles
                        && controller.currentTool == .move,
                    "a Control-click showed \(recorder.menus.count - before) menu(s) of "
                    + "\(recorder.lastTitles) and left \(controller.currentTool)")
    }
    findings.check("hold") {
        controller.selectTool(.move)
        let before = recorder.menus.count
        let point = try slot()
        rail.mouseDown(with: try event(.leftMouseDown, point))
        defer { try? rail.mouseUp(with: event(.leftMouseUp, point)) }
        do {
            try pumpUntil({ recorder.menus.count > before }, seconds: 10)
        } catch {
            throw ProbeFailure(description: "a held press opened no menu in 10 s")
        }
        try require(recorder.lastTitles == titles, "the hold showed \(recorder.lastTitles)")
    }
    findings.check("press and release") {
        controller.selectTool(.move)
        let before = recorder.menus.count
        let point = try slot()
        rail.mouseDown(with: try event(.leftMouseDown, point))
        rail.mouseUp(with: try event(.leftMouseUp, point))
        pump(1)
        try require(recorder.menus.count == before,
                    "a click showed \(recorder.menus.count - before) menu(s)")
    }
    findings.check("triangle zone 12 pt in") {
        controller.selectTool(.move)
        let before = recorder.menus.count
        let point = try corner(12)
        rail.mouseDown(with: try event(.leftMouseDown, point))
        let shown = recorder.menus.count - before
        rail.mouseUp(with: try event(.leftMouseUp, point))
        try require(shown == 1, "a press 12 pt in from the corner showed \(shown) menu(s) at once")
    }
    findings.check("triangle press opens one menu") {
        controller.selectTool(.move)
        let before = recorder.menus.count
        let point = try corner(3)
        rail.mouseDown(with: try event(.leftMouseDown, point))
        pump(1)
        let shown = recorder.menus.count - before
        rail.mouseUp(with: try event(.leftMouseUp, point))
        try require(shown == 1, "a held press on the triangle showed \(shown) menus; want one")
    }
    findings.check("hold on Move") {
        controller.selectTool(.select)
        guard let point = rail.slotPoint(for: .move) else {
            throw ProbeFailure(description: "Move's slot has no point")
        }
        let before = recorder.menus.count
        rail.mouseDown(with: try event(.leftMouseDown, point))
        pump(1)
        rail.mouseUp(with: try event(.leftMouseUp, point))
        try require(recorder.menus.count == before,
                    "a hold on Move showed \(recorder.menus.count - before) menu(s)")
    }
    controller.selectTool(.select)
    try findings.finish()
    print("PASS: [tool rail group menu] a right-click, a Control-click and a hold open a grouped "
          + "slot's menu; a click and the triangle open no extra one")
}

// MARK: - "tool glyphs"

/// A symbol's shape: its name without the fill tokens, left and right read as one.
private func glyphShape(_ symbol: String) -> String {
    symbol.split(separator: ".").map(String.init)
        .filter { !["fill", "filled", "halffull"].contains($0) }
        .map { $0.replacingOccurrences(of: "left", with: "right") }
        .joined(separator: ".")
}

/// Every tool's symbol resolves; no two tools share one; tools in different rail slots never
/// share a shape (members of one slot may differ by fill alone); the Gradient bar's Linear
/// segment draws the tool's own glyph.
func verifyToolGlyphs() throws {
    let findings = OptionProbeFindings("[tool glyphs]")
    findings.check("every symbol resolves") {
        let missing = EditorTool.allCases.filter {
            NSImage(systemSymbolName: $0.symbol, accessibilityDescription: nil) == nil
        }
        try require(missing.isEmpty, "unresolved: " + missing.map { "\($0) \($0.symbol)" }
            .joined(separator: ", "))
    }
    findings.check("no shared symbol") {
        let shared = Dictionary(grouping: EditorTool.allCases, by: \.symbol).filter { $0.value.count > 1 }
        try require(shared.isEmpty, "shared: " + shared.map { "\($0.key) by \($0.value)" }
            .sorted().joined(separator: "; "))
    }
    findings.check("no shape across slots") {
        let clashes = Dictionary(grouping: EditorTool.allCases) { glyphShape($0.symbol) }
            .filter { Set($0.value.map(\.railGroupIndex)).count > 1 }
        try require(clashes.isEmpty, "one shape in several slots: " + clashes.map { shape, tools in
            "\(shape) by " + tools.map { "\($0) \($0.symbol)" }.joined(separator: ", ")
        }.sorted().joined(separator: "; "))
    }
    findings.check("linear segment is the tool's glyph") {
        let document = try fixture(width: 200, height: 160)
        defer { document.close() }
        let controller = try editor(document)
        controller.selectTool(.gradient)
        let type = try uiControl(controller.optionsBar, id: "gradient.type",
                                 as: OptionSegmentedControl.self)
        let linear = type.segments.first?.symbol
        controller.selectTool(.select)
        try require(linear == EditorTool.gradient.symbol,
                    "the Linear segment draws \(String(describing: linear)); the tool is "
                    + EditorTool.gradient.symbol)
    }
    try findings.finish()
    print("PASS: [tool glyphs] every tool has its own glyph, no slot mirrors or fills another's, and "
          + "Linear wears the Gradient's")
}
