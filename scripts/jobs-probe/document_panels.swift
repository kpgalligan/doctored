import AppKit
import ObjectiveC.runtime

// "document panels placement", "history undone rows", "snapshots new selects" and "layer comps
// new selects": a document's History, Snapshots and Layer Comps float, first open against the
// document window's right edge, stepped past one another and past another floating panel and
// kept inside the visible frame, reopen at the last frame a panel of their kind was moved to,
// and are searched only by a run on their own document; History dims the undone states and
// explains ✎; Snapshots and Layer Comps select what New… made and enable their selection
// buttons only with a selection; Snapshots asks for a name in a sheet on its own panel. No
// window is shown over the desktop: each is transparent and ignores the mouse, and every host
// window is put back off screen.

/// A case's failed checks, collected so one run names every one of them.
private final class DocumentPanelFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// The frames each panel kind saves, in the probe's own defaults domain.
private let documentPanelFrameKeys = [
    "NSWindow Frame DoctoredHistoryPanel", "NSWindow Frame DoctoredSnapshotsPanel",
    "NSWindow Frame DoctoredLayerCompsPanel",
]

private func removeDocumentPanelFrames() {
    for key in documentPanelFrameKeys { UserDefaults.standard.removeObject(forKey: key) }
}

/// A tenth of a second of the run loop, so a notification AppKit posts late has arrived.
private func documentPanelPass() {
    RunLoop.current.run(until: Date().addingTimeInterval(0.1))
}

/// `inner` lies inside `outer`, with half a point of slack.
private func documentPanelInside(_ inner: NSRect, _ outer: NSRect) -> Bool {
    outer.insetBy(dx: -0.5, dy: -0.5).contains(inner)
}

/// A fixture document whose editor window is transparent and ignores the mouse, with its
/// content `size` and its frame's origin at `origin` when given (else off screen, where the
/// fixture puts it). `close()` puts the window back off screen and closes the document.
private final class DocumentPanelHost {
    let document: ImageDocument
    let window: NSWindow
    private var closed = false

    init(content size: NSSize? = nil, origin: NSPoint? = nil) throws {
        document = try fixture(width: 64, height: 48)
        guard let window = document.windowControllers.first?.window else {
            document.close()
            throw ProbeFailure(description: "no editor window")
        }
        self.window = window
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        if let size { window.setContentSize(size) }
        if let origin { window.setFrameOrigin(origin) }
        window.orderFront(nil)
    }

    var content: NSRect { window.contentRect(forFrameRect: window.frame) }

    func close() {
        guard !closed else { return }
        closed = true
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.alphaValue = 1
        window.ignoresMouseEvents = false
        document.close()
    }
}

private enum DocumentPanelKind: String {
    case history = "History", snapshots = "Snapshots", layerComps = "Layer Comps"
}

/// Builds the document's panel of `kind` as its menu command does, checks (when `findings` is
/// given) that it floats and hides on deactivation as built, makes it transparent, blind to the
/// mouse and not hiding (the probe is never active, so a hiding panel would never be ordered
/// in), then shows it through the command's own path.
private func showDocumentPanel(_ kind: DocumentPanelKind, of host: DocumentPanelHost,
                               _ findings: DocumentPanelFindings? = nil) throws -> NSPanel {
    let document = host.document
    let controller = try editor(document)
    let windowController: NSWindowController
    switch kind {
    case .history:
        let built = document.historyWindowController ?? HistoryWindowController(document: document)
        document.historyWindowController = built
        windowController = built
    case .snapshots:
        let built = document.snapshotsWindowController ?? SnapshotsWindowController(document: document)
        document.snapshotsWindowController = built
        windowController = built
    case .layerComps:
        let built = document.layerCompsWindowController
            ?? LayerCompsWindowController(document: document)
        document.layerCompsWindowController = built
        windowController = built
    }
    guard let panel = windowController.window as? NSPanel else {
        throw ProbeFailure(description: "\(kind.rawValue): no panel")
    }
    findings?.check(panel.isFloatingPanel && panel.hidesOnDeactivate,
                    "\(kind.rawValue) as built: floating \(panel.isFloatingPanel), hides on "
                    + "deactivation \(panel.hidesOnDeactivate)")
    panel.alphaValue = 0
    panel.ignoresMouseEvents = true
    panel.hidesOnDeactivate = false
    switch kind {
    case .history: controller.showHistory(nil)
    case .snapshots: controller.showSnapshots(nil)
    case .layerComps: controller.showLayerComps(nil)
    }
    documentPanelPass()
    return panel
}

/// "document panels placement": History, then Snapshots, then Layer Comps of one document float,
/// hide on deactivation as built, and open History against the content's right edge and the
/// panels column's top, the other two 22 and 44 pt left of and below it, saving no frame; a run on
/// another document's window does not search them; a frame History is moved to is saved and
/// reopened by another document's History, a saved frame past every screen opens inside one; over
/// a short window at the screen's foot the three stay inside the visible frame without sharing a
/// title bar's height; a probe floating panel at the same anchor steps History past it.
func verifyDocumentPanelsPlacement() throws {
    let tag = "[document panels placement]"
    let findings = DocumentPanelFindings(tag)
    let historyKey = documentPanelFrameKeys[0]
    removeDocumentPanelFrames()
    defer { removeDocumentPanelFrames() }
    guard let visible = NSScreen.main?.visibleFrame else {
        throw ProbeFailure(description: "\(tag) no main screen")
    }
    let size = NSSize(width: min(900, visible.width - 160), height: min(600, visible.height - 160))
    let origin = NSPoint(x: visible.minX + 60, y: visible.minY + 60)
    var hosts: [DocumentPanelHost] = []
    defer { hosts.forEach { $0.close() } }
    func host(content: NSSize? = nil, origin: NSPoint? = nil) throws -> DocumentPanelHost {
        let made = try DocumentPanelHost(content: content, origin: origin)
        hosts.append(made)
        return made
    }

    // First show beside A.
    let a = try host(content: size, origin: origin)
    let history = try showDocumentPanel(.history, of: a, findings)
    let content = a.content
    let top = content.maxY - DS.optionsBarHeight
    findings.check(abs(history.frame.maxX - content.maxX) <= 1,
                   "History's right edge is \(history.frame.maxX), the content's \(content.maxX)")
    findings.check(abs(history.frame.maxY - top) <= 1,
                   "History's top is \(history.frame.maxY), not \(top) (the content's top less "
                   + "the options bar)")
    findings.check(UserDefaults.standard.object(forKey: historyKey) == nil,
                   "History saved \(historyKey) without being moved")
    let snapshots = try showDocumentPanel(.snapshots, of: a, findings)
    let comps = try showDocumentPanel(.layerComps, of: a, findings)
    for (name, panel, step) in [("Snapshots", snapshots, CGFloat(22)), ("Layer Comps", comps, 44)] {
        findings.check(abs(panel.frame.maxX - (history.frame.maxX - step)) <= 1
                       && abs(panel.frame.maxY - (history.frame.maxY - step)) <= 1,
                       "\(name) at \(panel.frame) is not \(step) pt left of and below History "
                       + "at \(history.frame)")
    }
    print("INFO \(tag) content \(content), History \(history.frame), Snapshots "
          + "\(snapshots.frame), Layer Comps \(comps.frame)")

    // Another document's run does not search A's panel.
    findings.check(DemoDriverTargets.isPanel(history, of: a.window),
                   "A's History is not a panel of A's window")
    let b = try host(content: size, origin: origin)
    let other = try showDocumentPanel(.history, of: b)
    findings.check(!DemoDriverTargets.isPanel(history, of: b.window),
                   "another document's panel: A's History is a panel of B's window")
    findings.check(DemoDriverTargets.isPanel(other, of: b.window),
                   "B's History is not a panel of B's window")

    // A moved frame is saved and reopened by the next document's History.
    let moved = history.frame.offsetBy(dx: -60, dy: -40)
    history.setFrame(moved, display: false)
    documentPanelPass()
    findings.check(UserDefaults.standard.object(forKey: historyKey) != nil,
                   "moving History saved no \(historyKey)")
    a.close()
    b.close()
    let c = try host()
    let reopened = try showDocumentPanel(.history, of: c)
    findings.check(abs(reopened.frame.minX - moved.minX) <= 0.5
                   && abs(reopened.frame.minY - moved.minY) <= 0.5
                   && abs(reopened.frame.width - moved.width) <= 0.5
                   && abs(reopened.frame.height - moved.height) <= 0.5,
                   "C's History opened at \(reopened.frame), not the saved \(moved)")
    let farX = NSScreen.screens.map(\.frame.maxX).max() ?? visible.maxX
    reopened.setFrame(NSRect(origin: NSPoint(x: farX + 2000, y: reopened.frame.minY),
                             size: reopened.frame.size), display: false)
    documentPanelPass()
    c.close()
    let d = try host()
    let recovered = try showDocumentPanel(.history, of: d)
    findings.check(NSScreen.screens.contains { documentPanelInside(recovered.frame, $0.visibleFrame) },
                   "a frame saved past every screen reopened at \(recovered.frame), inside no "
                   + "screen's visible frame")
    d.close()

    // Clamped: a short window on the visible frame's foot.
    removeDocumentPanelFrames()
    let e = try host(content: NSSize(width: size.width, height: 240),
                     origin: NSPoint(x: visible.minX + 60, y: visible.minY))
    let clamped = [
        ("History", try showDocumentPanel(.history, of: e)),
        ("Snapshots", try showDocumentPanel(.snapshots, of: e)),
        ("Layer Comps", try showDocumentPanel(.layerComps, of: e)),
    ]
    for (name, panel) in clamped {
        findings.check(documentPanelInside(panel.frame, visible),
                       "clamped: \(name) at \(panel.frame) is outside the visible \(visible)")
    }
    for i in clamped.indices {
        for j in clamped.indices where j > i {
            let (one, first) = clamped[i], (two, second) = clamped[j]
            let apart = abs(first.frame.maxY - second.frame.maxY) >= 21.5
            let disjoint = first.frame.maxX <= second.frame.minX
                || second.frame.maxX <= first.frame.minX
            findings.check(apart || disjoint,
                           "clamped: \(one) at \(first.frame) and \(two) at \(second.frame) share "
                           + "a title bar's height")
        }
    }
    print("INFO \(tag) clamped beside \(e.content): "
          + clamped.map { "\($0.0) \($0.1.frame)" }.joined(separator: ", "))
    e.close()

    // Another floating panel at the same anchor.
    removeDocumentPanelFrames()
    let f = try host(content: size, origin: origin)
    let floating = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 300, height: 400),
                           styleMask: [.titled, .utilityWindow], backing: .buffered, defer: false)
    floating.isReleasedWhenClosed = false
    floating.isFloatingPanel = true
    floating.hidesOnDeactivate = false
    floating.alphaValue = 0
    floating.ignoresMouseEvents = true
    let fContent = f.content
    floating.setFrame(NSRect(x: fContent.maxX - 300, y: fContent.maxY - DS.optionsBarHeight - 420,
                             width: 300, height: 420), display: false)
    floating.orderFront(nil)
    defer { floating.orderOut(nil) }
    let stepped = try showDocumentPanel(.history, of: f)
    findings.check(abs(stepped.frame.maxX - (fContent.maxX - 22)) <= 1
                   && abs(stepped.frame.maxY - (floating.frame.maxY - 22)) <= 1,
                   "another floating panel: History at \(stepped.frame) is not 22 pt left of the "
                   + "content's right edge \(fContent.maxX) and below the floating panel's top "
                   + "\(floating.frame.maxY)")
    floating.orderOut(nil)
    f.close()
    try findings.finish()
    print("PASS: \(tag) the three panels float, open beside their window stepped past each other "
          + "and another floating panel, keep inside the visible frame, reopen where one was left, "
          + "and are not another document's run's panels")
}

private func renameFirstLayer(_ document: ImageDocument, _ name: String) {
    withUndoGroup(document.undoManager) {
        document.applyEdit("Rename", record: .notACommand) { try $0.withLayerName(0, name) }
    }
}

/// "history undone rows": after two renames and one Undo, the undone state's label is muted and
/// the done states' are not; the History Brush source's row explains ✎ in its tooltip and the
/// panel's hint explains ✎ too.
func verifyHistoryUndoneRows() throws {
    let tag = "[history undone rows]"
    let findings = DocumentPanelFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    renameFirstLayer(document, "First")
    renameFirstLayer(document, "Second")
    controller.undo(nil)
    let history = document.history
    try require(history.entries.count == 3 && history.cursor == 1,
                "\(tag) two renames and an Undo: \(history.entries.count) states, cursor "
                + "\(history.cursor)")
    let panel = HistoryWindowController(document: document)
    defer { panel.close() }
    guard let content = panel.window?.contentView,
          let table = uiViews(content, as: NSTableView.self).first else {
        throw ProbeFailure(description: "\(tag) the History table")
    }
    func label(_ row: Int) -> NSTextField? {
        panel.tableView(table, viewFor: table.tableColumns.first, row: row) as? NSTextField
    }
    for row in 0..<3 {
        guard let text = label(row) else {
            findings.check(false, "row \(row) has no label")
            continue
        }
        let muted = text.textColor == DS.textMuted
        if row == 2 {
            findings.check(muted, "the undone row 2 (\(text.stringValue)) is not muted")
        } else {
            findings.check(!muted, "the done row \(row) (\(text.stringValue)) is muted")
        }
    }
    if let source = history.entries.firstIndex(where: { $0.id == history.brushSource()?.id }),
       let text = label(source) {
        findings.check(text.toolTip?.contains("History Brush") == true,
                       "the ✎ row \(source)'s tooltip is \(text.toolTip ?? "none")")
    } else {
        findings.check(false, "no row is the History Brush's source")
    }
    let hint = uiViews(content, as: NSTextField.self).first {
        $0.stringValue.hasPrefix("Choose a state") && !$0.isDescendant(of: table)
    }
    findings.check(hint?.stringValue.contains("✎") == true
                   && hint?.stringValue.contains("History Brush") == true,
                   "the hint does not explain ✎: \(hint?.stringValue ?? "no hint")")
    try findings.finish()
    print("PASS: \(tag) the undone state is muted, ✎ is explained in its row's tooltip and the hint")
}

/// What the sheet interceptor saw and answered.
private final class NameSheetAnswers {
    var text = ""
    var messages: [String] = []
    var windows: [NSWindow] = []
    var fieldFirst: [Bool] = []
    var answered = 0
}

/// Answers every NSAlert sheet begun inside `body` with OK after typing `answers.text` into its
/// accessory field, without attaching a sheet: a temporary IMP over the CURRENT one
/// (`selected-tone-probe/info.swift`'s `answerAlertSheets`), restored afterwards.
private func answerNameSheets(_ answers: NameSheetAnswers, _ body: () throws -> Void) throws {
    let selector = #selector(NSAlert.beginSheetModal(for:completionHandler:))
    guard let method = class_getInstanceMethod(NSAlert.self, selector) else {
        throw ProbeFailure(description: "NSAlert sheet interception unavailable")
    }
    let interceptor: @convention(block) (NSAlert, NSWindow, (@convention(block) (Int) -> Void)?)
        -> Void = { alert, window, handler in
            answers.messages.append(alert.messageText)
            answers.windows.append(window)
            answers.fieldFirst.append(alert.accessoryView != nil
                && alert.window.initialFirstResponder === alert.accessoryView)
            (alert.accessoryView as? NSTextField)?.stringValue = answers.text
            RunLoop.main.perform(inModes: [.common]) {
                handler?(NSApplication.ModalResponse.alertFirstButtonReturn.rawValue)
                answers.answered += 1
            }
        }
    let replacement = imp_implementationWithBlock(interceptor)
    let original = method_setImplementation(method, replacement)
    defer {
        method_setImplementation(method, original)
        imp_removeBlock(replacement)
    }
    try body()
}

/// Pumps the run loop until `done` or `seconds` pass; whether `done` held.
private func documentPanelWait(_ seconds: Double, _ done: () -> Bool) -> Bool {
    let deadline = Date().addingTimeInterval(seconds)
    while !done(), Date() < deadline {
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    }
    return done()
}

/// "snapshots new selects": Restore, Rename…, Remove and Save… are disabled with no selection
/// and New…/Load… are not; New… asks "New Snapshot" in a sheet on the Snapshots panel with its
/// field first, runs no modal alert, and selects the new snapshot with the four enabled;
/// Rename… keeps it selected; clearing the selection disables the four, and Remove of the last
/// snapshot leaves them disabled.
func verifySnapshotsNewSelects() throws {
    let tag = "[snapshots new selects]"
    let findings = DocumentPanelFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    _ = try editor(document)
    let controller = SnapshotsWindowController(document: document)
    document.snapshotsWindowController = controller
    guard let panel = controller.window, let content = panel.contentView,
          let table = uiViews(content, as: NSTableView.self).first else {
        throw ProbeFailure(description: "\(tag) the Snapshots panel and its table")
    }
    func button(_ title: String) throws -> NSButton {
        guard let found = buttons(content).first(where: { $0.title == title }) else {
            throw ProbeFailure(description: "\(tag) no \(title) button")
        }
        return found
    }
    let selectionTitles = ["Restore", "Rename…", "Remove", "Save…"]
    func selectionButtons(enabled: Bool, _ when: String) throws {
        let wrong = try selectionTitles.filter { try button($0).isEnabled != enabled }
        findings.check(wrong.isEmpty, "\(when): \(wrong.joined(separator: ", ")) "
                       + (enabled ? "disabled" : "enabled"))
    }
    func selectedName() -> String? {
        let entries = document.namedSnapshots.entries
        return entries.indices.contains(table.selectedRow) ? entries[table.selectedRow].name : nil
    }
    try selectionButtons(enabled: false, "with no snapshot")
    findings.check(try button("New…").isEnabled && button("Load…").isEnabled,
                   "New… or Load… is disabled")

    let answers = NameSheetAnswers()
    let modalAlerts = AutomationAlerts.recorded.filter { $0.kind == .alertModal }.count
    try answerNameSheets(answers) {
        answers.text = "Warm"
        try button("New…").performClick(nil)
        findings.check(documentPanelWait(3) { answers.answered >= 1 },
                       "New… began no name sheet")
        findings.check(answers.messages.first == "New Snapshot" && answers.windows.first === panel,
                       "New…'s sheet asked \(answers.messages.first ?? "nothing") on "
                       + "\(answers.windows.first?.title ?? "no window")")
        findings.check(answers.fieldFirst.first == true,
                       "the name field is not the sheet's first responder")
        findings.check(selectedName() == "Warm",
                       "after New… the selection is \(selectedName() ?? "none"), not Warm")
        try selectionButtons(enabled: true, "after New…")

        answers.text = "Warmer"
        try button("Rename…").performClick(nil)
        findings.check(documentPanelWait(3) { answers.answered >= 2 },
                       "Rename… began no name sheet")
        findings.check(selectedName() == "Warmer",
                       "after Rename… the selection is \(selectedName() ?? "none"), not Warmer")
    }
    findings.check(AutomationAlerts.recorded.filter { $0.kind == .alertModal }.count == modalAlerts,
                   "a name question ran as a modal alert: \(uiAlerts())")

    table.deselectAll(nil)
    try selectionButtons(enabled: false, "with the selection cleared")
    table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
    try button("Remove").performClick(nil)
    findings.check(document.namedSnapshots.entries.isEmpty,
                   "Remove left \(document.namedSnapshots.entries.count) snapshots")
    try selectionButtons(enabled: false, "after Remove of the last snapshot")
    try findings.finish()
    print("PASS: \(tag) New… asks in a sheet on the panel and selects Warm; the four buttons "
          + "follow the selection")
}

/// "layer comps new selects": Apply, Update, Options… and Delete are disabled with no selection
/// and New…, ◀ and ▶ are not; New… "First" selects First with the four enabled; clearing the
/// selection disables them; New… "Second" selects Second.
func verifyLayerCompsNewSelects() throws {
    let tag = "[layer comps new selects]"
    let findings = DocumentPanelFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    _ = try editor(document)
    let controller = LayerCompsWindowController(document: document)
    document.layerCompsWindowController = controller
    guard let content = controller.window?.contentView,
          let table = uiViews(content, as: NSTableView.self).first else {
        throw ProbeFailure(description: "\(tag) the Layer Comps panel and its table")
    }
    func button(_ title: String) throws -> NSButton {
        guard let found = buttons(content).first(where: { $0.title == title }) else {
            throw ProbeFailure(description: "\(tag) no \(title) button")
        }
        return found
    }
    let selectionTitles = ["Apply", "Update", "Options…", "Delete"]
    func selectionButtons(enabled: Bool, _ when: String) throws {
        let wrong = try selectionTitles.filter { try button($0).isEnabled != enabled }
        findings.check(wrong.isEmpty, "\(when): \(wrong.joined(separator: ", ")) "
                       + (enabled ? "disabled" : "enabled"))
    }
    func selectedName() -> String? {
        let comps = (try? document.requireLayerComps()) ?? []
        return comps.indices.contains(table.selectedRow) ? comps[table.selectedRow].name : nil
    }
    func newComp(_ name: String) throws {
        try ModalSteps(title: "New Layer Comp", steps: [
            ("name \(name); Save Layer Comp", { window in
                guard let card = window.contentView else { return false }
                let field = try uiControl(card, id: "layer-comp-name", as: NSTextField.self)
                field.stringValue = name
                try uiSend(try uiControl(card, id: "layer-comp-apply", as: NSButton.self),
                           "Save Layer Comp")
                return true
            }),
        ]).run { try button("New…").performClick(nil) }
    }
    try selectionButtons(enabled: false, "with no comp")
    let always = try ["New…", "◀", "▶"].filter { try !button($0).isEnabled }
    findings.check(always.isEmpty, "\(always.joined(separator: ", ")) disabled")

    try newComp("First")
    findings.check(selectedName() == "First",
                   "after New… the selection is \(selectedName() ?? "none"), not First")
    try selectionButtons(enabled: true, "after New…")
    table.deselectAll(nil)
    try selectionButtons(enabled: false, "with the selection cleared")
    try newComp("Second")
    findings.check(selectedName() == "Second",
                   "after a second New… the selection is \(selectedName() ?? "none"), not Second")
    try findings.finish()
    print("PASS: \(tag) New… selects its comp; Apply, Update, Options… and Delete follow the "
          + "selection")
}
