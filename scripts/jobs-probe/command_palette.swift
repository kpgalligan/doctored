import AppKit

// "palette empty query", "palette ranking", "palette duplicate titles", "palette repeated command",
// "palette pointer" and "palette recents": Tools ▸ Command Palette… over a probe main menu whose every item answers one
// recorder. The panel is shown at the normal level, transparent and off screen; a query is typed
// by setting the field and calling `controlTextDidChange`, keys go through
// `control(_:textView:doCommandBy:)`, rows are read from the table's own cells, and pointer events
// are synthesized and handed to the table, never posted.

/// Records the menu path of every item the palette runs (each item's `representedObject`).
private final class PaletteRecorder: NSObject {
    var ran: [String] = []

    @objc func paletteRecord(_ sender: Any?) {
        ran.append(((sender as? NSMenuItem)?.representedObject as? String) ?? "?")
    }

    @objc func clearRecentDocuments(_ sender: Any?) { ran.append("clear") }
}

private indirect enum PaletteEntry {
    case command(String)
    case submenu(String, [PaletteEntry])
}

/// The probe's main menu: the first item is the application menu.
private let paletteMenuSpec: [PaletteEntry] = [
    .submenu("Doctored", [.command("About Doctored"), .command("Settings…")]),
    .submenu("File", [.command("New…"), .command("Open…")]),
    .submenu("Image", [
        .command("Auto Tone"), .command("Auto Contrast"), .command("Auto Color"),
        .command("Image Size…"), .command("Calculations…"),
        .submenu("Adjustments", [.command("Levels…"), .command("Hue/Saturation…"),
                                 .command("Black & White…"), .command("Desaturate")]),
    ]),
    .submenu("Layer", [
        .submenu("New Adjustment Layer", [.command("Levels…"), .command("Hue/Saturation…"),
                                          .command("Black & White…")]),
        .submenu("Layer Style", [.command("Bevel & Emboss…")]),
        .submenu("Align", [.command("Vertical Centers")]),
    ]),
    .submenu("Select", [.command("Inverse")]),
    .submenu("View", [.command("Gamut Warning")]),
]

private func paletteBuild(_ entries: [PaletteEntry], into menu: NSMenu, parents: [String],
                          recorder: PaletteRecorder) {
    for entry in entries {
        switch entry {
        case .command(let title):
            let action = #selector(PaletteRecorder.paletteRecord(_:))
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = recorder
            item.representedObject = (parents + [title]).joined(separator: " ▸ ")
            menu.addItem(item)
        case .submenu(let title, let children):
            let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            let submenu = NSMenu(title: title)
            paletteBuild(children, into: submenu, parents: parents + [title], recorder: recorder)
            item.submenu = submenu
            menu.addItem(item)
        }
    }
}

/// One row as the palette draws it: its first label (the title) and its second (the path).
private struct PaletteRow: CustomStringConvertible {
    let title: String
    let path: String
    var description: String { "\(title) [\(path)]" }
}

/// The shared palette over the probe menu, shown off screen. `close()` orders it out and puts the
/// panel's level, alpha and hiding and the app's main menu back.
private final class PaletteHarness {
    let controller = CommandPaletteWindowController.shared
    let recorder = PaletteRecorder()
    let panel: NSWindow
    let field: NSTextField
    let table: NSTableView
    private let savedMenu: NSMenu?
    private let level: NSWindow.Level
    private let hides: Bool
    private let alpha: CGFloat
    private var closed = false

    init(_ tag: String) throws {
        guard let panel = controller.window, let content = panel.contentView else {
            throw ProbeFailure(description: "\(tag) the palette was not built")
        }
        guard let field = uiViews(content, as: NSTextField.self).first(where: { $0.isEditable }),
              let table = uiViews(content, as: NSTableView.self).first else {
            throw ProbeFailure(description: "\(tag) the palette has no query field or table")
        }
        self.panel = panel
        self.field = field
        self.table = table
        savedMenu = NSApp.mainMenu
        level = panel.level
        hides = panel.hidesOnDeactivate
        alpha = panel.alphaValue
        let menu = NSMenu(title: "Main")
        paletteBuild(paletteMenuSpec, into: menu, parents: [], recorder: recorder)
        NSApp.mainMenu = menu
        panel.hidesOnDeactivate = false
        panel.level = .normal
    }

    /// Tools ▸ Command Palette…: shown transparent, ordered behind, then moved off screen.
    func show() {
        panel.alphaValue = 0
        controller.show()
        panel.orderBack(nil)
        panel.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        panel.contentView?.layoutSubtreeIfNeeded()
    }

    func type(_ query: String) {
        field.stringValue = query
        controller.controlTextDidChange(
            Notification(name: NSControl.textDidChangeNotification, object: field))
        panel.contentView?.layoutSubtreeIfNeeded()
    }

    func key(_ selector: Selector) {
        let editor = (field.currentEditor() as? NSTextView) ?? NSTextView()
        _ = controller.control(field, textView: editor, doCommandBy: selector)
    }

    var rows: [PaletteRow] {
        (0..<table.numberOfRows).map { row in
            let cell = controller.tableView(table, viewFor: table.tableColumns.first, row: row)
            let labels = cell.map { uiViews($0, as: NSTextField.self) } ?? []
            return PaletteRow(title: labels.first?.stringValue ?? "",
                              path: labels.count > 1 ? labels[1].stringValue : "")
        }
    }

    /// A pointer event of `type` at the middle of `row`, for the panel.
    func pointer(_ type: NSEvent.EventType, row: Int) throws -> NSEvent {
        let rect = table.rect(ofRow: row)
        let location = table.convert(NSPoint(x: rect.midX, y: rect.midY), to: nil)
        guard let event = NSEvent.mouseEvent(
            with: type, location: location, modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber,
            context: nil, eventNumber: 0, clickCount: type == .mouseMoved ? 0 : 1,
            pressure: type == .leftMouseDown ? 1 : 0) else {
            throw ProbeFailure(description: "no \(type) event at row \(row)")
        }
        return event
    }

    func close() {
        guard !closed else { return }
        closed = true
        panel.orderOut(nil)
        panel.level = level
        panel.hidesOnDeactivate = hides
        panel.alphaValue = alpha
        NSApp.mainMenu = savedMenu
    }
}

/// "palette empty query": the empty palette lists no application-menu command, New… first, with
/// no row selected; Return runs nothing and keeps the palette up, and Down selects the first row.
func verifyPaletteEmptyQuery() throws {
    let tag = "[palette empty query]"
    let harness = try PaletteHarness(tag)
    defer { harness.close() }
    harness.show()
    let rows = harness.rows
    try require(rows.first?.title == "New…", "\(tag) the first row is not New…: \(rows)")
    try require(!rows.contains { ["About Doctored", "Settings…"].contains($0.title) },
                "\(tag) an application-menu command is listed: \(rows)")
    try require(harness.table.selectedRow == -1,
                "\(tag) row \(harness.table.selectedRow) is selected before any key")
    harness.key(#selector(NSResponder.insertNewline(_:)))
    try require(harness.recorder.ran.isEmpty, "\(tag) Return ran \(harness.recorder.ran)")
    try require(harness.panel.isVisible, "\(tag) Return with no selection closed the palette")
    harness.key(#selector(NSResponder.moveDown(_:)))
    try require(harness.table.selectedRow == 0,
                "\(tag) Down selects row \(harness.table.selectedRow), not 0")
    print("PASS: \(tag) \(rows.count) rows from New…, none from the application menu, none "
          + "selected; Return runs nothing, Down selects the first")
}

/// "palette ranking": "auto" and "aut" list exactly the three Auto commands, "levels" exactly the
/// two Levels… (Image's first), and "is", which no title contains, Image Size… then Inverse first.
func verifyPaletteRanking() throws {
    let tag = "[palette ranking]"
    let harness = try PaletteHarness(tag)
    defer { harness.close() }
    harness.show()
    let auto = ["Image ▸ Auto Tone", "Image ▸ Auto Color", "Image ▸ Auto Contrast"]
    for query in ["auto", "aut"] {
        harness.type(query)
        let paths = harness.rows.map(\.path)
        try require(paths == auto, "\(tag) \"\(query)\" lists \(harness.rows)")
    }
    harness.type("levels")
    let levels = harness.rows.map(\.path)
    let twoLevels = ["Image ▸ Adjustments ▸ Levels…", "Layer ▸ New Adjustment Layer ▸ Levels…"]
    try require(levels == twoLevels, "\(tag) \"levels\" lists \(harness.rows)")
    harness.type("is")
    let scattered = harness.rows.map(\.path)
    try require(Array(scattered.prefix(2)) == ["Image ▸ Image Size…", "Select ▸ Inverse"],
                "\(tag) \"is\" lists \(harness.rows)")
    print("PASS: \(tag) auto and aut: the three Auto commands only; levels: the two Levels…, "
          + "Image's first; is: Image Size…, Inverse, then \(scattered.dropFirst(2).prefix(3))")
}

/// "palette duplicate titles": the two Levels… rows name their parent menus, the Auto rows are
/// unqualified.
func verifyPaletteDuplicateTitles() throws {
    let tag = "[palette duplicate titles]"
    let harness = try PaletteHarness(tag)
    defer { harness.close() }
    harness.show()
    harness.type("levels")
    let levels = harness.rows.map(\.title)
    try require(levels == ["Levels… — Adjustments", "Levels… — New Adjustment Layer"],
                "\(tag) \"levels\" rows read \(levels)")
    harness.type("auto")
    let auto = harness.rows.map(\.title)
    try require(auto == ["Auto Tone", "Auto Color", "Auto Contrast"],
                "\(tag) \"auto\" rows read \(auto)")
    // Two rows that share the menu above them too are told apart by its whole path; a unique
    // title and a row with no menu above it stay as they are.
    let item = NSMenuItem()
    func made(_ title: String, _ parents: [String], _ order: Int) -> CommandPaletteItem {
        CommandPaletteItem(title: title, parents: parents, shortcut: "", order: order,
                           menuItem: item)
    }
    let shown = CommandPalette.displayTitles(for: [
        made("Levels…", ["Image", "Adjustments"], 0), made("Levels…", ["Layer", "Adjustments"], 1),
        made("Levels…", ["Layer", "New Adjustment Layer"], 2), made("Crop", ["Image"], 3),
        made("Orphan", [], 4), made("Orphan", ["Window"], 5),
    ])
    let expected = ["Levels… — Image ▸ Adjustments", "Levels… — Layer ▸ Adjustments",
                    "Levels… — New Adjustment Layer", "Crop", "Orphan", "Orphan — Window"]
    try require(shown == expected, "\(tag) displayTitles gives \(shown), not \(expected)")
    print("PASS: \(tag) \(levels); \(auto) unqualified; a shared menu gives the whole path: "
          + "\(shown.prefix(2))")
}

/// "palette repeated command": File ▸ Open Recent holding two Clear Menu items, as AppKit can leave
/// it, lists one, and Return runs it; two recent files of one name stay two rows.
func verifyPaletteRepeatedCommand() throws {
    let tag = "[palette repeated command]"
    let harness = try PaletteHarness(tag)
    defer { harness.close() }
    let recent = NSMenu(title: "Open Recent")
    let file = #selector(PaletteRecorder.paletteRecord(_:))
    let clear = #selector(PaletteRecorder.clearRecentDocuments(_:))
    for (title, action) in [("sunset.jpg", file), ("sunset.jpg", file),
                            ("Clear Menu", clear), ("Clear Menu", clear)] {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
        item.target = harness.recorder
        recent.addItem(item)
    }
    let parent = NSMenuItem(title: "Open Recent", action: nil, keyEquivalent: "")
    parent.submenu = recent
    guard let fileMenu = NSApp.mainMenu?.item(withTitle: "File")?.submenu else {
        throw ProbeFailure(description: "\(tag) the probe menu has no File menu")
    }
    fileMenu.addItem(parent)
    harness.show()
    harness.type("sunset")
    try require(harness.rows.count == 2, "\(tag) two recent files of one name list \(harness.rows)")
    harness.type("clear menu")
    let rows = harness.rows
    try require(rows.map(\.title) == ["Clear Menu"], "\(tag) two Clear Menu items list \(rows)")
    harness.key(#selector(NSResponder.insertNewline(_:)))
    try require(harness.recorder.ran == ["clear"], "\(tag) Return ran \(harness.recorder.ran)")
    print("PASS: \(tag) two Clear Menu items are one row; two files of one name stay two")
}

/// "palette pointer": the table owns a mouse-moved tracking area; a move selects the row under the
/// pointer, a reload under a resting pointer keeps the typed selection, and a press and release on
/// one row runs it while a release on another row runs nothing.
func verifyPalettePointer() throws {
    let tag = "[palette pointer]"
    let harness = try PaletteHarness(tag)
    defer { harness.close() }
    let table = harness.table
    // A plain NSTableView's mouseDown runs its own tracking loop, which would block the probe.
    try require(type(of: table) != NSTableView.self,
                "\(tag) the palette's table is a plain NSTableView")
    try require(table.trackingAreas.contains {
        ($0.owner as AnyObject?) === table && $0.options.contains(.mouseMoved)
    }, "\(tag) the table owns no mouse-moved tracking area")
    harness.show()
    harness.type("auto")
    try table.mouseMoved(with: harness.pointer(.mouseMoved, row: 2))
    try require(table.selectedRow == 2, "\(tag) a move to row 2 selects \(table.selectedRow)")
    harness.type("aut")
    try require(table.selectedRow == 0, "\(tag) a typed reload selects \(table.selectedRow)")
    try table.mouseMoved(with: harness.pointer(.mouseMoved, row: 2))
    try require(table.selectedRow == 0,
                "\(tag) a move to the resting point selects \(table.selectedRow)")
    try table.mouseMoved(with: harness.pointer(.mouseMoved, row: 1))
    try require(table.selectedRow == 1, "\(tag) a move to row 1 selects \(table.selectedRow)")
    try table.mouseDown(with: harness.pointer(.leftMouseDown, row: 2))
    try table.mouseUp(with: harness.pointer(.leftMouseUp, row: 2))
    try require(harness.recorder.ran == ["Image ▸ Auto Contrast"],
                "\(tag) a click on row 2 ran \(harness.recorder.ran)")
    try require(!harness.panel.isVisible, "\(tag) the palette stayed up after its click")
    harness.show()
    harness.type("auto")
    try table.mouseDown(with: harness.pointer(.leftMouseDown, row: 0))
    try table.mouseUp(with: harness.pointer(.leftMouseUp, row: 1))
    try require(harness.recorder.ran == ["Image ▸ Auto Contrast"],
                "\(tag) a press on row 0 released on row 1 ran \(harness.recorder.ran)")
    print("PASS: \(tag) moves select rows 2 and 1, a typed reload and a still pointer keep row "
          + "0, a click runs Auto Contrast and a press released on another row runs nothing")
}

/// "palette recents": recents are off in an automated run; the store keeps eight paths, the latest
/// first, with no copy; seeded with Auto Color, Settings… and a removed command, the empty palette
/// lists Auto Color and Settings… first, then New…, with no second Auto Color and no About; Down
/// and Return run Auto Color, and a run from a typed query records its path first. Only a scratch
/// suite is written, and the palette's own defaults are put back.
func verifyPaletteRecents() throws {
    let tag = "[palette recents]"
    try require(!CommandPaletteRecents.isEnabled, "\(tag) recents are enabled in an automated run")
    let suite = "doctored.jobs-probe.palette-recents.\(ProcessInfo.processInfo.processIdentifier)"
    guard let defaults = UserDefaults(suiteName: suite) else {
        throw ProbeFailure(description: "\(tag) no scratch defaults suite")
    }
    defaults.removePersistentDomain(forName: suite)
    defer { defaults.removePersistentDomain(forName: suite) }

    for index in 0..<10 { CommandPaletteRecents.record("Menu ▸ Item \(index)", in: defaults) }
    let kept = CommandPaletteRecents.paths(in: defaults)
    let latest = (2..<10).reversed().map { "Menu ▸ Item \($0)" }
    try require(kept == latest, "\(tag) ten records keep \(kept), not \(latest)")
    CommandPaletteRecents.record("Menu ▸ Item 5", in: defaults)
    let moved = CommandPaletteRecents.paths(in: defaults)
    try require(moved.first == "Menu ▸ Item 5" && moved.count == 8 && Set(moved).count == 8,
                "\(tag) recording Item 5 again keeps \(moved)")

    defaults.set(["Image ▸ Auto Color", "Doctored ▸ Settings…", "Gone ▸ Removed"],
                 forKey: CommandPaletteRecents.defaultsKey)
    let harness = try PaletteHarness(tag)
    let saved = harness.controller.recentsDefaults
    harness.controller.recentsDefaults = defaults
    defer {
        harness.controller.recentsDefaults = saved
        harness.close()
    }
    harness.show()
    let titles = harness.rows.map(\.title)
    try require(Array(titles.prefix(3)) == ["Auto Color", "Settings…", "New…"],
                "\(tag) the empty palette lists \(titles)")
    try require(titles.filter { $0 == "Auto Color" }.count == 1
                    && !titles.contains("About Doctored"),
                "\(tag) the empty palette repeats Auto Color or lists About Doctored: \(titles)")
    harness.key(#selector(NSResponder.moveDown(_:)))
    harness.key(#selector(NSResponder.insertNewline(_:)))
    try require(harness.recorder.ran == ["Image ▸ Auto Color"],
                "\(tag) Down and Return ran \(harness.recorder.ran)")
    harness.show()
    harness.type("levels")
    harness.key(#selector(NSResponder.insertNewline(_:)))
    let after = CommandPaletteRecents.paths(in: defaults)
    try require(harness.recorder.ran.last == "Image ▸ Adjustments ▸ Levels…"
                    && after.first == "Image ▸ Adjustments ▸ Levels…",
                "\(tag) \"levels\" and Return ran \(harness.recorder.ran) and left \(after)")
    print("PASS: \(tag) the store keeps eight, latest first, no copies; the empty palette starts "
          + "\(titles.prefix(3)); Return records \(after.prefix(2))")
}
