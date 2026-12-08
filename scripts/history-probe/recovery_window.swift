import AppKit
import ObjectiveC

// The Recover Unsaved Work window itself: the copy it chooses when it opens, its default button
// and double-click, its status line, and its close when a recover empties it. Each case starts
// from an empty list and closes what it opened.

/// Discards every copy the coordinator lists (none an open document holds), so a case starts
/// from an empty window.
private func clearListedRecoveries() throws {
    let coordinator = RecoveryCoordinator.shared
    _ = coordinator.discardAll(ids: try coordinator.available().map(\.id))
}

private struct RecoveryWindowControls {
    let window: NSWindow
    let content: NSView
    let table: NSTableView
    let recover: NSButton
}

/// The shown window's controls, the window moved off screen.
private func recoveryWindowControls() throws -> RecoveryWindowControls {
    guard let window = NSApp.windows.first(where: { $0.title == "Recover Unsaved Work" }),
          let content = window.contentView,
          let table = descendant(NSTableView.self, in: content),
          let recover = recoveryButton("Recover Copy", in: content) else {
        throw ProbeFailure(description: "Recover Unsaved Work controls missing")
    }
    window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
    return RecoveryWindowControls(window: window, content: content, table: table, recover: recover)
}

private func recoveryRowText(_ table: NSTableView, _ row: Int) -> String {
    (table.view(atColumn: 0, row: row, makeIfNecessary: true) as? NSTextField)?.stringValue ?? ""
}

private func openImageDocuments() -> Set<ObjectIdentifier> {
    Set(NSDocumentController.shared.documents.map(ObjectIdentifier.init))
}

private func imageDocuments(openedSince prior: Set<ObjectIdentifier>) -> [ImageDocument] {
    NSDocumentController.shared.documents.compactMap { $0 as? ImageDocument }
        .filter { !prior.contains(ObjectIdentifier($0)) }
}

private func hideRecoveryWindow() {
    NSApp.windows.first(where: { $0.title == "Recover Unsaved Work" })?.orderOut(nil)
}

/// Two copies and a damaged entry: the window opens on the newest copy with Recover Copy enabled
/// as its default button. A double-click on the header or empty space (clickedRow -1) or on the
/// damaged entry opens nothing and shows no error; one on the newest copy recovers it, and the
/// window stays up with the remaining copy chosen.
func verifyRecoveryWindowOpensOnNewest() throws {
    UserDefaults.standard.set(true, forKey: "RecoveryDiscoverySuppressed")
    let coordinator = RecoveryCoordinator.shared
    coordinator.start()
    try clearListedRecoveries()
    let source = try fixture()
    var opened: [ImageDocument] = []
    defer {
        opened.forEach { $0.close() }
        source.close()
        hideRecoveryWindow()
    }
    rename(source, "Older copy")
    let olderID = try abandonedRecovery(from: source, title: "Older copy")
    rename(source, "Newest copy")
    let newestID = try abandonedRecovery(from: source, title: "Newest copy")
    let damagedID = UUID().uuidString
    let damaged = try RecoveryStore.directory(root: coordinator.root, id: damagedID)
    try FileManager.default.createDirectory(at: damaged, withIntermediateDirectories: false)
    defer { try? RecoveryStore.discard(directory: damaged) }

    coordinator.showRecoveryWindow(nil)
    let controls = try recoveryWindowControls()
    let table = controls.table
    let listed = try coordinator.available().map(\.id)
    guard listed.count == 3, listed.first == newestID, listed.contains(olderID),
          let damagedRow = listed.firstIndex(of: damagedID) else {
        throw ProbeFailure(description: "The list holds the newest copy first, the older copy and the damaged entry: \(listed)")
    }
    try require(table.selectedRow == 0 && recoveryRowText(table, 0).hasPrefix("Newest copy"),
                "Recover Unsaved Work opens with its newest copy chosen: row \(table.selectedRow)")
    // While its window is not key, which the never-active probe's never is, AppKit reports the
    // default button's key equivalent as empty, so the window's default button cell is checked.
    try require(controls.recover.isEnabled && controls.window.defaultButtonCell === controls.recover.cell,
                "Recover Copy is enabled and the default button: enabled \(controls.recover.isEnabled), default \(controls.window.defaultButtonCell === controls.recover.cell)")

    guard let doubleAction = table.doubleAction else {
        throw ProbeFailure(description: "The recovery list has no double-click action")
    }
    guard let clickedMethod = class_getInstanceMethod(NSTableView.self, #selector(getter: NSTableView.clickedRow)) else {
        throw ProbeFailure(description: "NSTableView.clickedRow unavailable")
    }
    // A double-click as the table sends it: its doubleAction to its target, with clickedRow the
    // row under the pointer (-1 over the header or empty space).
    func doubleClick(_ row: Int) -> [ImageDocument] {
        let prior = openImageDocuments()
        let answer: @convention(block) (AnyObject) -> Int = { _ in row }
        let replacement = imp_implementationWithBlock(answer)
        let original = method_setImplementation(clickedMethod, replacement)
        _ = table.sendAction(doubleAction, to: table.target)
        method_setImplementation(clickedMethod, original)
        imp_removeBlock(replacement)
        let documents = imageDocuments(openedSince: prior)
        opened += documents
        return documents
    }
    AutomationAlerts.reset()
    let fromNothing = doubleClick(-1)
    let fromDamaged = doubleClick(damagedRow)
    try require(fromNothing.isEmpty && fromDamaged.isEmpty && AutomationAlerts.recorded.isEmpty,
                "A double-click on empty space or the damaged entry opens nothing and shows nothing: \(fromNothing.count), \(fromDamaged.count), \(AutomationAlerts.recorded)")
    let recovered = doubleClick(0)
    try require(recovered.count == 1 && recovered.first?.doc?.layerInfo(0)?.name == "Newest copy",
                "A double-click on the newest copy recovers it: \(recovered.map { $0.doc?.layerInfo(0)?.name ?? "none" })")
    try require(controls.window.isVisible && table.selectedRow == 0 && recoveryRowText(table, 0).hasPrefix("Older copy"),
                "The window stays up with the older copy chosen: visible \(controls.window.isVisible), row \(table.selectedRow)")
    print("PASS: Recover Unsaved Work opens on its newest copy with Recover Copy as the default button; a double-click recovers a copy and ignores empty space and a damaged entry")
}

/// With no off-notices, the status line names Recover Copy, the checkpoint interval and that
/// undo history is not kept, in plain words.
func verifyRecoveryWindowStatusLine() throws {
    UserDefaults.standard.set(true, forKey: "RecoveryDiscoverySuppressed")
    let coordinator = RecoveryCoordinator.shared
    coordinator.start()
    try clearListedRecoveries()
    defer { hideRecoveryWindow() }
    try require(coordinator.offNotices.isEmpty, "No open document's recovery is off: \(coordinator.offNotices)")
    coordinator.showRecoveryWindow(nil)
    let controls = try recoveryWindowControls()
    let texts = recoveryLabels(controls.content).map(\.stringValue)
    let seconds = Int(coordinator.interval)
    try require(texts.contains {
        $0.contains("Recover Copy opens") && $0.contains("Undo history is not kept")
            && $0.contains("about every \(seconds) seconds")
    }, "The status line names Recover Copy, the \(seconds) s interval and the lost undo history: \(texts)")
    try require(!texts.contains { $0.contains("native editing state") }, "The status line drops \"native editing state\": \(texts)")
    print("PASS: the Recover Unsaved Work status line names Recover Copy, the checkpoint interval and that undo history is not kept")
}

/// The window stays up while the app is inactive; a Recover Copy that empties the list closes
/// it, and File ▸ Recover Unsaved Work… shows it again.
func verifyRecoveryWindowClosesWhenEmptied() throws {
    UserDefaults.standard.set(true, forKey: "RecoveryDiscoverySuppressed")
    let coordinator = RecoveryCoordinator.shared
    coordinator.start()
    try clearListedRecoveries()
    let source = try fixture()
    var opened: [ImageDocument] = []
    defer {
        opened.forEach { $0.close() }
        source.close()
        hideRecoveryWindow()
    }
    rename(source, "Emptied copy")
    _ = try abandonedRecovery(from: source, title: "Emptied copy")
    coordinator.showRecoveryWindow(nil)
    let controls = try recoveryWindowControls()
    try require(!controls.window.hidesOnDeactivate, "Recover Unsaved Work stays up while the app is inactive")
    try require(controls.table.numberOfRows == 1, "One copy is listed: \(controls.table.numberOfRows)")
    controls.table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
    let prior = openImageDocuments()
    controls.recover.performClick(nil)
    opened = imageDocuments(openedSince: prior)
    try require(opened.count == 1 && opened.first?.doc?.layerInfo(0)?.name == "Emptied copy",
                "Recover Copy opens the copy: \(opened.count) documents")
    try require(!controls.window.isVisible, "A Recover Copy that empties the list closes the window")
    coordinator.showRecoveryWindow(nil)
    try require(controls.window.isVisible, "Recover Unsaved Work shows again after the close")
    print("PASS: Recover Unsaved Work stays up while inactive, closes when a recover empties it, and shows again")
}
