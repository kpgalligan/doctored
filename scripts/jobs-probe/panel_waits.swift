import AppKit

// The progress panel's waits: a 16/32-bit layer edit made while an anonymous worker holds the slot
// waits for it at `ImageDocument`'s entry instead of failing; every display preparation and every
// main-thread typed pixel edit reveals its panel only past `DocumentJobs.panelDelay`, titled in plain
// words with the document's own depth; a job of several waits checks out ONE panel; and the bar
// never moves back. Every verdict is a count, a flag, a title or the bar's value, never a time:
// a `WorkerHolder`'s timer runs only while something pumps the run loop.

/// The checkouts made since `count`: at most `JobProgressController.checkoutRecordLimit`, newest last.
private func checkouts(since count: Int, _ tag: String) throws -> [(title: String, immediate: Bool)] {
    let made = JobProgressController.checkoutCount - count
    try require(made <= JobProgressController.checkoutRecordLimit,
                "\(tag) \(made) checkouts overflow the record of \(JobProgressController.checkoutRecordLimit)")
    return Array(JobProgressController.recentCheckouts.suffix(made))
}

/// "high depth edit waits for worker": (a) the eye and (b) a lock on a 16-bit document, each made
/// at rest in a click's grouping state while a `WorkerHolder` holds the slot, wait for it and land
/// with no alert; (c) the same edit inside an open undo group is refused at once, with no wait;
/// (d) a group's disclosure (`setGroupExpanded`) waits and lands too.
func verifyHighDepthEditWaitsForWorker() throws {
    let tag = "[high depth edit waits for worker]"
    var group = -1
    let document = try precisionFixture(width: 64, height: 48) { source in
        guard let grouped = try source.groupLayers([0], name: "Probe Group") else {
            throw ProbeFailure(description: "\(tag) the fixture could not group layer 0")
        }
        group = grouped.group
        return grouped.document
    }
    defer { document.close() }
    _ = try editor(document)
    guard let manager = document.undoManager, document.doc?.isHighDepth == true,
          document.doc?.layerIsGroup(group) == true else {
        throw ProbeFailure(description: "\(tag) a 16-bit fixture with a group and an undo manager")
    }
    guard let child = (0..<(document.doc?.layerCount ?? 0)).first(where: {
        document.doc?.layerIsGroup($0) == false
    }) else { throw ProbeFailure(description: "\(tag) the group holds no raster layer") }

    // (a) and (b): the eye and a lock, in a click's state (`groupsByEvent` on).
    let edits: [(name: String, edit: (RasterDocument) throws -> RasterDocument?,
                 landed: (RasterDocument) -> Bool, renderNeutral: Bool)] = [
        ("(a) eye", { try $0.withLayerVisible(child, false) },
         { $0.layerInfo(child)?.visible == false }, false),
        ("(b) lock", { try $0.withLockFlags(child, .position) },
         { $0.lockFlags(child).contains(.position) }, true),
    ]
    for (name, edit, landed, renderNeutral) in edits {
        let alerts = AutomationAlerts.recorded.count
        let holder = try WorkerHolder()
        holder.release(after: 0.3)
        manager.groupsByEvent = true
        document.applyEdit("Probe Edit", record: .notACommand, renderNeutral: renderNeutral) {
            try edit($0)
        }
        let takenAtReturn = holder.taken
        try? pumpUntil({ manager.groupingLevel == 0 }, seconds: 2)
        manager.groupsByEvent = false
        try holder.releaseNow()
        let said = AutomationAlerts.recorded.dropFirst(alerts).map(\.messageText)
        try require(takenAtReturn, "\(tag) \(name): the edit returned before the holder was taken")
        try require(said.isEmpty, "\(tag) \(name): the edit presented \(said)")
        try require(document.doc.map(landed) == true, "\(tag) \(name): the edit did not land")
        try require(!BackgroundWork.occupied, "\(tag) \(name): the slot is free")
    }

    // (c) Inside an open undo group the edit does not wait: it is refused at once.
    let held = try WorkerHolder()
    let requested = BackgroundWork.slotRequestedAt
    let alerts = AutomationAlerts.recorded.count
    let before = document.doc
    withUndoGroup(manager) {
        document.applyEdit("Probe Edit", record: .notACommand) { try $0.withLayerVisible(child, true) }
    }
    let waited = BackgroundWork.slotRequestedAt != requested
    let changed = document.doc !== before
    try held.releaseNow()
    let said = AutomationAlerts.recorded.dropFirst(alerts).map(\.messageText)
    try require(!waited, "\(tag) (c): an edit inside an undo group waited for the slot")
    try require(!changed, "\(tag) (c): the refused edit changed the document")
    try require(said.contains { $0.contains(BackgroundWork.preparingBusyMessage) },
                "\(tag) (c): the refusal is the busy sentence: \(said)")

    // (d) The group's disclosure, at rest.
    guard let open = document.doc?.layerOpen(group) else {
        throw ProbeFailure(description: "\(tag) (d): no group")
    }
    let disclosureAlerts = AutomationAlerts.recorded.count
    let holder = try WorkerHolder()
    holder.release(after: 0.3)
    document.setGroupExpanded(group, !open, record: .notACommand)
    let takenAtReturn = holder.taken
    try holder.releaseNow()
    let disclosureSaid = AutomationAlerts.recorded.dropFirst(disclosureAlerts).map(\.messageText)
    try require(takenAtReturn, "\(tag) (d): the disclosure returned before the holder was taken")
    try require(disclosureSaid.isEmpty, "\(tag) (d): the disclosure presented \(disclosureSaid)")
    try require(document.doc?.layerOpen(group) == !open, "\(tag) (d): the disclosure did not change")
    try require(!BackgroundWork.occupied, "\(tag) (d): the slot is free")
    print("PASS: high depth edit waits for worker — the eye, a lock and a group's disclosure on a "
        + "16-bit document wait for an anonymous worker and land with no alert; inside an open undo "
        + "group the edit is refused at once")
}

/// "display waits reveal late": on two-layer 16-bit and 32-bit documents the eye, an arrangement
/// and an Undo check out only delayed panels, the display preparations titled with the document's
/// own depth, and no title names a captured revision.
func verifyDisplayWaitsRevealLate() throws {
    let tag = "[display waits reveal late]"
    for (bits, expected) in [(16, "Preparing 16-bit Display"), (32, "Preparing 32-bit Display")] {
        let document = try precisionFixture(width: 64, height: 48) { source in
            guard let two = try source.duplicatingLayer(0) else {
                throw ProbeFailure(description: "\(tag) the fixture could not duplicate layer 0")
            }
            return two
        }
        defer { document.close() }
        _ = try editor(document)
        if bits == 32 {
            let reply = try agentCall("convert_precision", document,
                                      ["mode": "rgba32", "structure": "preserve"])
            try require(!reply.isError, "\(tag) convert_precision rgba32 refused: \(reply.text)")
        }
        guard let doc = document.doc, doc.layerCount == 2, doc.isFloat == (bits == 32) else {
            throw ProbeFailure(description: "\(tag) a two-layer \(bits)-bit fixture")
        }
        let count = JobProgressController.checkoutCount
        withUndoGroup(document.undoManager) {
            document.applyEdit("Hide Layer", record: .notACommand) { try $0.withLayerVisible(1, false) }
        }
        withUndoGroup(document.undoManager) {
            document.applyEdit("Arrange Layer", record: .notACommand) {
                try $0.arrangeLayer(1, to: DR_ARRANGE_BACKWARD)
            }
        }
        let arranged = document.doc
        document.undoManager?.undo()
        try require(arranged !== doc && document.doc !== arranged,
                    "\(tag) \(bits): the eye and the arrangement landed and Undo took one back")
        let made = try checkouts(since: count, tag)
        print("\(tag) \(bits)-bit: \(made.map { "\($0.title)\($0.immediate ? " (at once)" : "")" })")
        let displays = made.filter { $0.title.hasPrefix("Preparing") && $0.title.hasSuffix("Display") }
        try require(displays.count == 3, "\(tag) \(bits): three display preparations: \(made)")
        try require(displays.allSatisfy { $0.title == expected },
                    "\(tag) \(bits): the display panels read \"\(expected)\": \(displays.map(\.title))")
        try require(made.allSatisfy { !$0.immediate }, "\(tag) \(bits): a panel was shown at once: \(made)")
        try require(!made.contains { $0.title.contains("Captured") },
                    "\(tag) \(bits): a title names a captured revision: \(made.map(\.title))")
    }
    print("PASS: display waits reveal late — at 16 and 32 bits the eye, an arrangement and an Undo "
        + "show only delayed panels, the displays titled \"Preparing 16-bit Display\" and "
        + "\"Preparing 32-bit Display\"")
}

/// "one panel per action": each job of several waits checks out exactly one delayed panel, titled
/// for the action. Each row computes only and publishes nothing.
func verifyOnePanelPerAction() throws {
    let tag = "[one panel per action]"
    var failures: [String] = []
    func row(_ name: String, title: String, _ body: () throws -> Void) throws {
        let count = JobProgressController.checkoutCount
        try body()
        let made = try checkouts(since: count, tag)
        print("\(tag) \(name): \(made.map { "\($0.title)\($0.immediate ? " (at once)" : "")" })")
        if made.count != 1 {
            failures.append("\(name) checked out \(made.count) panels \(made.map(\.title))")
        } else if made[0].immediate {
            failures.append("\(name)'s panel was shown at once")
        } else if made[0].title != title {
            failures.append("\(name)'s panel reads \"\(made[0].title)\", not \"\(title)\"")
        }
    }
    let rgb = try fixture(width: 64, height: 48)
    defer { rgb.close() }
    _ = try editor(rgb)
    let grayscale = try CmykModeConversion(rgb, target: .gray, profile: nil, options: CmykConversionOptions())
    try row("Grayscale", title: "Converting to Grayscale") { _ = try grayscale.compute() }
    let sixteen = try PrecisionModeConversion(rgb, mode: .rgba16, dither: .none, structure: .preserve)
    try row("16 Bits/Channel", title: "Converting to 16 Bits/Channel") { _ = try sixteen.prepare() }

    let indexed = try fixture(width: 64, height: 48)
    defer { indexed.close() }
    _ = try editor(indexed)
    let made = try agentCall("convert_mode", indexed, ["mode": "indexed", "palette": "uniform", "dither": "none"])
    try require(!made.isError, "\(tag) convert_mode indexed refused: \(made.text)")
    guard let palette = indexed.doc?.precision, indexed.doc?.isIndexed == true else {
        throw ProbeFailure(description: "\(tag) no Indexed document")
    }
    var table = try palette.indexedColorTable()
    try require(table.colors.count >= 2 && table.colors[0] != table.colors[1],
                "\(tag) the uniform palette has two distinct first entries")
    table.colors.swapAt(0, 1)
    let tableEdit = try IndexedColorTableEdit(indexed, table: table)
    try require(tableEdit.changes && tableEdit.refusal == nil, "\(tag) the swapped table changes the document")
    try row("Color Table", title: "Color Table") { _ = try tableEdit.compute() }

    let gray = try fixture(width: 64, height: 48)
    defer { gray.close() }
    _ = try editor(gray)
    let converted = try agentCall("convert_mode", gray, ["mode": "gray"])
    try require(!converted.isError, "\(tag) convert_mode gray refused: \(converted.text)")
    let curve: [Double?] = [0, 5, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 100]
    let inks = DuotoneOptions(inks: [DuotoneInk(name: "Black", lab: [0, 0, 0], curve: curve),
                                     DuotoneInk(name: "Brown", lab: [45, 18, 30], curve: curve)],
                              overprints: [:])
    let duotone = try DuotoneEdit(gray, options: inks)
    try row("Duotone", title: "Duotone") { _ = try duotone.compute() }
    let depth = try GrayProfileEdit(gray, kind: .depth(16), profile: nil, space: nil, destination: [:],
                                    options: CmykConversionOptions())
    try require(depth.changes, "\(tag) 16 Bits/Channel changes the 8-bit Grayscale document")
    try row("Grayscale 16 Bits/Channel", title: "16 Bits/Channel") { _ = try depth.compute() }

    guard let source = rgb.doc else { throw ProbeFailure(description: "\(tag) no RGB document") }
    let toning = try HdrToningRun(rgb, settings: .defaults(for: source))
    try row("HDR Toning", title: HdrToning.title) { _ = try toning.compute() }
    try require(!BackgroundWork.occupied, "\(tag) the slot is free")
    try require(failures.isEmpty, "\(tag) \(failures.count) rows: " + failures.joined(separator: "; "))
    print("PASS: one panel per action — Grayscale, 16 Bits/Channel, Color Table, Duotone, a Grayscale "
        + "depth edit and HDR Toning each check out one delayed panel titled for the action")
}

/// "warp panel forward": Layer ▸ Warp's job checks out one delayed panel whose last frame is the
/// whole bar under the `finishingLine` stage line, its title shown once (the card's heading; the
/// window hides its title text).
func verifyWarpPanelForward() throws {
    let tag = "[warp panel forward]"
    let title = "Warp Layer"
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    _ = try editor(document)
    guard let source = document.doc else { throw ProbeFailure(description: "\(tag) no source") }
    var field = PersistedWarpField.identity()
    field.displacements[0] = [0.35, -0.27]
    let work = PersistedWarpWork(source: source, request: .set(layer: 0, target: .pixels, field: field))
    let count = JobProgressController.checkoutCount
    let prepared = try work.wait(in: document, title: title)
    let made = try checkouts(since: count, tag)
    try require(prepared != nil, "\(tag) the warp prepared a result")
    try require(made.count == 1 && made[0].title == title && !made[0].immediate,
                "\(tag) one delayed \"\(title)\" panel: \(made)")
    let panels = NSApp.windows.filter { $0.title == title }
    try require(!panels.isEmpty, "\(tag) no \"\(title)\" panel")
    for panel in panels {
        guard let content = panel.contentView,
              let bar = uiViews(content, as: NSProgressIndicator.self).first else {
            throw ProbeFailure(description: "\(tag) the panel has no bar")
        }
        let lines = uiViews(content, as: NSTextField.self).map(\.stringValue)
        try require(panel.titleVisibility == .hidden,
                    "\(tag) the panel shows its title text above the card's \"\(title)\" heading")
        try require(bar.doubleValue == 1 && !bar.isIndeterminate,
                    "\(tag) the last frame's bar reads \(bar.doubleValue)")
        try require(lines.contains(JobProgressController.finishingLine),
                    "\(tag) the last frame's line is \"\(JobProgressController.finishingLine)\": \(lines)")
    }
    print("PASS: warp panel forward — one delayed \"Warp Layer\" panel ends on the whole bar reading "
        + "\"\(JobProgressController.finishingLine)\"")
}

/// "panel bar forward": a later control of one checkout never moves the bar back, and a frame
/// with no control after progress holds it, reading `finishingLine`.
func verifyPanelBarForward() throws {
    let tag = "[panel bar forward]"
    let panel = JobProgressController.checkout(title: "Forward Probe", cancel: nil, hidden: true)
    defer { JobProgressController.checkin(panel) }
    guard let content = panel.window.contentView,
          let bar = uiViews(content, as: NSProgressIndicator.self).first else {
        throw ProbeFailure(description: "\(tag) the panel has no bar")
    }
    let first = try RasterJobControl()
    try first.beginCompoundOperation()
    try first.withChildOperation(from: 0, to: 0.75) { _ in }
    let second = try RasterJobControl()
    try second.beginCompoundOperation()
    try second.withChildOperation(from: 0, to: 0.2) { _ in }
    var frames: [(value: Double, determinate: Bool)] = []
    for control in [first, second, nil] {
        panel.update(control: control)
        frames.append((bar.doubleValue, !bar.isIndeterminate))
    }
    let lines = uiViews(content, as: NSTextField.self).map(\.stringValue)
    try require(frames.allSatisfy { $0.value == 0.75 && $0.determinate },
                "\(tag) the bar holds 0.75, determinate, through every frame: \(frames)")
    try require(lines.contains(JobProgressController.finishingLine),
                "\(tag) the frame with no control reads \"\(JobProgressController.finishingLine)\": \(lines)")
    print("PASS: panel bar forward — a 0…0.2 control after a 0…0.75 one and a frame with no control "
        + "keep the bar at 0.75, the last reading \"\(JobProgressController.finishingLine)\"")
}
