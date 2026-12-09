import AppKit

// File ▸ Merge to HDR… past its open panel and Layer ▸ Merge Layers to HDR…,
// each through its exposure card. The frames are three exposures of
// one value-noise scene: its linear light at gains 1/4, 1 and 4, clipped at
// white (`uiStackFrame`'s `gain`). "merge hdr card scale" runs the card alone
// on hand-made frames; "merge layers to hdr refined" shifts the outer two
// exposures, so the estimate is taken again once Align has registered them.

private let hdrSize = (width: 400, height: 300)

/// The bracket's EVs on the card's scale, darkest first: two stops apart
/// around the middle exposure.
private let hdrTruth: [Double] = [-2, 0, 2]

/// The card's field values, or nil when one does not parse.
private func hdrValues(_ texts: [String]) -> [Double]? {
    let values = texts.compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
    return values.count == texts.count ? values : nil
}

/// The three exposures, darkest first by name.
private func hdrFrames(_ folder: URL) throws -> [URL] {
    try [("bracket 1", 0.25), ("bracket 2", 1.0), ("bracket 3", 4.0)].map { name, gain in
        try uiStackFrame(folder, name, width: hdrSize.width, height: hdrSize.height, gain: gain)
    }
}

/// Puts `text` in an EV field the way typing does: the field's own
/// `textDidChange(_:)`, so its delegate hears the change.
private func hdrType(_ field: NSTextField, _ text: String, in window: NSWindow) {
    field.stringValue = text
    let editor: Any = window.fieldEditor(true, for: field) ?? field
    field.textDidChange(Notification(name: NSText.didChangeNotification, object: editor))
}

private func hdrFields(_ card: NSView, _ tag: String) throws -> [NSTextField] {
    try (0..<3).map { try uiControl(card, id: "merge-hdr-ev-\($0)", as: NSTextField.self) }
}

/// The alerts a merge may show, against what was recorded since `count`:
/// nothing, or exactly `notice` under `MergeHDR.title`.
private func hdrRequireReport(_ notice: String?, since count: Int, _ tag: String) throws {
    let raised = Array(AutomationAlerts.recorded.dropFirst(count))
    if let notice {
        try require(raised.count == 1 && raised[0].messageText == MergeHDR.title
                    && raised[0].informativeText == notice,
                    "\(tag) exactly the merge's notice is shown: \(uiAlerts())")
    } else {
        try require(raised.isEmpty, "\(tag) no alert: \(uiAlerts())")
    }
}

/// "merge to hdr sheet": the action past its open panel, through the card.
func verifyMergeToHDRSheet() throws {
    let tag = "[merge to hdr sheet]"
    let folder = try uiCaseFolder("ui-merge-hdr")
    let urls = try hdrFrames(folder)
    let bytes = try urls.map { try Data(contentsOf: $0) }
    // What building this stack discloses, which the merge reports afterwards.
    let notice = try StackLoad.build(urls).notice
    let delegate = AppDelegate()
    var opened: [ImageDocument] = []
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        for document in opened { document.close() }
    }

    var before = NSDocumentController.shared.documents
    var alerts = AutomationAlerts.recorded.count
    var shown: [String] = []
    let merge = ModalSteps(title: MergeHDR.title, steps: [
        ("the card's fields", { window in
            guard let card = window.contentView else { return false }
            let fields = try hdrFields(card, tag)
            let button = try uiControl(card, id: "merge-hdr-merge", as: NSButton.self)
            shown = fields.map(\.stringValue)
            if shown.contains("") {
                // The estimate paired nothing: the card asks for every value.
                try require(!button.isEnabled, "\(tag) Merge waits for the unknown EVs")
                for (field, ev) in zip(fields, ["-2", "0", "2"]) {
                    hdrType(field, ev, in: window)
                }
            } else {
                // The card's scale: each EV less the middle exposure's.
                let values = hdrValues(shown) ?? []
                try require(values.count == 3 && zip(values, hdrTruth).allSatisfy {
                    abs($0 - $1) <= 0.1 } && shown[1] == "0.00",
                            "\(tag) the fields read about -2, 0 and +2, the middle exactly "
                            + "\"0.00\": \(shown)")
            }
            try require(button.isEnabled, "\(tag) Merge is enabled with three EVs: \(shown)")
            let kept = fields[1].stringValue
            hdrType(fields[1], "", in: window)
            try require(!button.isEnabled, "\(tag) emptying an EV disables Merge")
            hdrType(fields[1], "x", in: window)
            try require(!button.isEnabled, "\(tag) a non-number keeps Merge disabled")
            hdrType(fields[1], kept, in: window)
            try require(button.isEnabled, "\(tag) the EV put back enables Merge")
            // An edited value: the darkest frame a tenth of a stop lower.
            let edited = (Double(fields[0].stringValue) ?? -2) - 0.1
            hdrType(fields[0], String(format: "%.2f", edited), in: window)
            try require(button.isEnabled, "\(tag) an edited EV keeps Merge enabled")
            return true
        }),
        ("options, then Merge", { window in
            guard let card = window.contentView else { return false }
            let align = try uiControl(card, id: "merge-hdr-align", as: NSButton.self)
            let deghost = try uiControl(card, id: "merge-hdr-deghost", as: NSButton.self)
            try require(align.state == .on && deghost.state == .off,
                        "\(tag) the card opens with Align on and Remove Ghosts off")
            align.performClick(nil)
            deghost.performClick(nil)
            try require(align.state == .off && deghost.state == .on,
                        "\(tag) Align unticked and Remove Ghosts ticked")
            let button = try uiControl(card, id: "merge-hdr-merge", as: NSButton.self)
            try uiSend(button, "\(tag) Merge")
            return true
        }),
    ])
    let steps = try uiRecorded {
        try merge.run { delegate.mergeToHDR(urls: [urls[2], urls[0], urls[1]]) }
    }
    var made = uiNewDocuments(since: before)
    opened += made
    made.forEach(uiSettle)
    try require(made.count == 1 && made.first?.doc?.isFloat == true,
                "\(tag) one new 32-bit float document: \(made.count); \(uiAlerts())")
    guard let merged = made.first?.doc else { throw ProbeFailure(description: "\(tag) no merge") }
    try require(merged.width == hdrSize.width && merged.height == hdrSize.height
                && merged.layerCount == 1,
                "\(tag) the merge is one \(hdrSize.width) × \(hdrSize.height) layer: "
                + "\(merged.width) × \(merged.height), \(merged.layerCount) layers")
    let title = made.first?.displayName ?? ""
    try require(title == "bracket 1 HDR",
                "\(tag) the merge is titled after its first file: \"\(title)\"")
    // A merge whose EVs were unknown reports no notice (`MergeHDR.merge`).
    let expected = shown.contains("") ? nil : notice
    try hdrRequireReport(expected, since: alerts, tag)
    try require(steps.isEmpty, "\(tag) the files form records no Action step: \(steps.map(\.tool))")
    let after = try urls.map { try Data(contentsOf: $0) }
    try require(after == bytes, "\(tag) the files' bytes are unchanged")

    // Cancel on the card: nothing opens.
    before = NSDocumentController.shared.documents
    alerts = AutomationAlerts.recorded.count
    let cancel = ModalSteps(title: MergeHDR.title, steps: [
        ("Cancel", { window in
            guard let card = window.contentView,
                  let button = buttons(card).first(where: { $0.keyEquivalent == "\u{1b}" })
            else { return false }
            try uiSend(button, "\(tag) Cancel")
            return true
        }),
    ])
    try cancel.run { delegate.mergeToHDR(urls: urls) }
    made = uiNewDocuments(since: before)
    opened += made
    try require(made.isEmpty, "\(tag) Cancel opens nothing")
    try require(AutomationAlerts.recorded.count == alerts,
                "\(tag) Cancel shows no alert: \(uiAlerts())")
    try require(!BackgroundWork.occupied, "\(tag) the worker slot is free")
    print("PASS: merge to hdr sheet — the action past its open panel shows three EV fields "
        + "(\(shown)) around the middle exposure; an empty or non-numeric field disables Merge; "
        + "with an edited EV, Align off and Remove Ghosts on, Merge opens one new 32-bit float "
        + "document titled \"\(title)\", shows "
        + (expected == nil ? "no alert" : "exactly the stack's notice")
        + " and leaves the files' bytes unchanged; Cancel on the card opens nothing")
}

/// "merge layers to hdr sheet": the layers form, and its menu rule.
func verifyMergeLayersToHDRSheet() throws {
    let tag = "[merge layers to hdr sheet]"
    let folder = try uiCaseFolder("ui-merge-layers-hdr")
    let urls = try hdrFrames(folder)
    let document = try ImageDocument.openStack(urls, name: nil).document
    uiSettle(document)
    var opened: [ImageDocument] = []
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        for made in opened { made.close() }
        document.close()
    }
    let controller = try editor(document)
    guard let base = document.doc, base.layerCount == 3, !base.isHighDepth else {
        throw ProbeFailure(description: "\(tag) an 8-bit document holding three exposures")
    }
    controller.setSelectedLayers(.single(1))
    try require(!uiValidates(controller, "mergeLayersToHDR:"),
                "\(tag) Merge Layers to HDR… does not validate with one layer selected")
    controller.setSelectedLayers(LayerSelection(primary: 2, others: [0, 1]))
    try require(uiValidates(controller, "mergeLayersToHDR:"),
                "\(tag) Merge Layers to HDR… validates with three raster layers selected")

    // The float rule, where only it can decide: two selected raster layers of
    // a float document pass Auto-Align's test, and the item is still off.
    do {
        let float = try floatFixture()
        defer { float.close() }
        let floatController = try editor(float)
        floatController.newLayer(nil)
        try require(float.doc?.layerCount == 2 && float.doc?.isFloat == true,
                    "\(tag) the float document has two layers: \(float.doc?.layerCount ?? 0)")
        floatController.setSelectedLayers(LayerSelection(primary: 1, others: [0]))
        try require(floatController.canAutoAlignLayers,
                    "\(tag) two selected raster layers of a float document pass Auto-Align's test")
        try require(!uiValidates(floatController, "mergeLayersToHDR:"),
                    "\(tag) Merge Layers to HDR… does not validate in a 32-bit float document")
    }

    let entries = document.history.entries.count
    let before = NSDocumentController.shared.documents
    let alerts = AutomationAlerts.recorded.count
    var shown: [String] = []
    let merge = ModalSteps(title: "Merge Layers to HDR", steps: [
        ("Merge", { window in
            guard let card = window.contentView else { return false }
            let fields = try hdrFields(card, tag)
            shown = fields.map(\.stringValue)
            if shown.contains("") {
                for (field, ev) in zip(fields, ["-2", "0", "2"]) { hdrType(field, ev, in: window) }
            } else {
                // Every EV estimated, Align on: the card says they are estimated again.
                let note = try? uiControl(card, id: "merge-hdr-estimate-note", as: NSTextField.self)
                try require(note.map { !$0.isHiddenOrHasHiddenAncestor } == true,
                            "\(tag) the card notes the estimate after alignment: "
                            + (note?.stringValue ?? "no merge-hdr-estimate-note"))
            }
            let button = try uiControl(card, id: "merge-hdr-merge", as: NSButton.self)
            try uiSend(button, "\(tag) Merge")
            return true
        }),
    ])
    let steps = try uiRecorded {
        try merge.run { controller.mergeLayersToHDR(nil) }
    }
    let made = uiNewDocuments(since: before)
    opened += made
    made.forEach(uiSettle)
    try require(made.count == 1 && made.first?.doc?.isFloat == true,
                "\(tag) one new 32-bit float document: \(made.count); \(uiAlerts())")
    try require(made.first?.doc?.width == hdrSize.width
                && made.first?.doc?.height == hdrSize.height,
                "\(tag) the merge has the source's canvas")
    let title = made.first?.displayName ?? ""
    let wanted = "\(ExportNaming.baseName(of: document)) HDR"
    try require(title == wanted, "\(tag) the merge is titled \"\(wanted)\": \"\(title)\"")
    try hdrRequireReport(nil, since: alerts, tag)
    try require(document.doc === base && document.history.entries.count == entries
                && document.undoManager?.canUndo != true && !document.isDocumentEdited,
                "\(tag) the source document is not edited: same handle, no step, not dirty")
    try require(steps.isEmpty, "\(tag) nothing is recorded: \(steps.map(\.tool))")
    try require(!BackgroundWork.occupied, "\(tag) the worker slot is free")
    print("PASS: merge layers to hdr sheet — Merge Layers to HDR… validates with three selected "
        + "raster layers of an 8-bit document and not with one, and not in a float document whose "
        + "two selected layers pass Auto-Align's test; its card (EVs \(shown)) and Merge open one "
        + "new 32-bit float document, \"\(title)\", with no alert, and the source keeps its handle, "
        + "has no undo step, is not dirty and records nothing")
}

/// Hand-made frames for the card alone, one per EV, every one from `source`.
private func hdrCardFrames(_ evs: [Double?], _ source: MergeHDR.EVSource) -> [MergeHDR.Frame] {
    evs.enumerated().map { index, ev in
        MergeHDR.Frame(layer: index, name: "frame \(index + 1)", path: nil, ev: ev,
                       source: source, alignment: nil)
    }
}

/// One run of the card on `frames`: `act` reads and edits it, then the card
/// ends with Merge (`merge` true) or Cancel. Answers the card's options.
private func hdrRunCard(_ frames: [MergeHDR.Frame], merge: Bool, _ tag: String,
                        _ act: @escaping (NSView, NSWindow) throws -> Void) throws
    -> MergeHDR.Options?
{
    var options: MergeHDR.Options?
    try ModalSteps(title: MergeHDR.title, steps: [
        ("the card", { window in
            guard let card = window.contentView else { return false }
            try act(card, window)
            if merge {
                let button = try uiControl(card, id: "merge-hdr-merge", as: NSButton.self)
                try uiSend(button, "\(tag) Merge")
            } else {
                guard let button = buttons(card).first(where: { $0.keyEquivalent == "\u{1b}" })
                else { return false }
                try uiSend(button, "\(tag) Cancel")
            }
            return true
        }),
    ]).run {
        options = MergeHDRSheetController.run(frames: frames, title: MergeHDR.title, notice: nil)
    }
    return options
}

/// The estimate note, and whether it shows.
private func hdrNote(_ card: NSView) -> (present: Bool, visible: Bool) {
    guard let note = try? uiControl(card, id: "merge-hdr-estimate-note", as: NSTextField.self)
    else { return (false, false) }
    return (true, !note.isHiddenOrHasHiddenAncestor)
}

/// "merge hdr card scale": the card alone on hand-made frames. Estimated EVs
/// read around the middle exposure, untouched fields return the frames' own
/// values, an edited one lands back on the frames' scale and hides the note,
/// no field reads "-0.00", and unknown frames take typed values as they are.
func verifyMergeHDRCardScale() throws {
    let tag = "[merge hdr card scale]"
    let evs = [0, 1.996, 4]

    // Untouched: the fields on the card's scale, the note up, the frames' EVs back.
    var shown: [String] = []
    var note = (present: false, visible: false)
    let untouched = try hdrRunCard(hdrCardFrames(evs, .estimated), merge: true, tag) { card, _ in
        shown = try hdrFields(card, tag).map(\.stringValue)
        note = hdrNote(card)
    }
    try require(shown == ["-2.00", "0.00", "+2.00"],
                "\(tag) EVs \(evs) read -2.00, 0.00 and +2.00: \(shown)")
    try require(note.present && note.visible,
                "\(tag) every EV estimated: the estimate note shows (present \(note.present), "
                + "visible \(note.visible))")
    try require(untouched?.evs == evs && untouched?.evsEntered == false,
                "\(tag) untouched fields return the frames' own EVs, not entered: "
                + "\(String(describing: untouched))")

    // An edited field: the note hides, and the value is put back on the frames' scale.
    var hidden = (present: false, visible: true)
    let edited = try hdrRunCard(hdrCardFrames(evs, .estimated), merge: true, tag) {
        card, window in
        let fields = try hdrFields(card, tag)
        hdrType(fields[0], "-1.00", in: window)
        hidden = hdrNote(card)
    }
    let returned = edited?.evs ?? []
    try require(hidden.present && !hidden.visible,
                "\(tag) an edited EV hides the estimate note (present \(hidden.present), "
                + "visible \(hidden.visible))")
    try require(returned.count == 3 && abs(returned[0] - 0.996) <= 1e-12
                && returned[1] == evs[1] && returned[2] == evs[2] && edited?.evsEntered == true,
                "\(tag) -1.00 in the first field returns 0.996 and the others as they were, "
                + "entered: \(String(describing: edited))")

    // A hair below the middle exposure reads 0.00, never -0.00.
    var near: [String] = []
    let cancelled = try hdrRunCard(hdrCardFrames([1.997, 2.0, 4.0], .estimated), merge: false,
                                   tag) { card, _ in
        near = try hdrFields(card, tag).map(\.stringValue)
    }
    try require(near.first == "0.00", "\(tag) EV 1.997 beside 2.0 reads 0.00: \(near)")
    try require(cancelled == nil, "\(tag) Cancel answers nothing")

    // Unknown frames: empty fields, no note, the typed values as they are.
    var empty: [String] = []
    var unknownNote = (present: true, visible: true)
    let typed = try hdrRunCard(hdrCardFrames([nil, nil, nil], .unknown), merge: true, tag) {
        card, window in
        let fields = try hdrFields(card, tag)
        empty = fields.map(\.stringValue)
        unknownNote = hdrNote(card)
        for (field, ev) in zip(fields, ["-2", "0", "2"]) { hdrType(field, ev, in: window) }
    }
    try require(empty == ["", "", ""], "\(tag) unknown EVs open empty: \(empty)")
    try require(!unknownNote.present, "\(tag) unknown EVs show no estimate note")
    try require(typed?.evs == [-2, 0, 2] && typed?.evsEntered == true,
                "\(tag) typed EVs return as typed, entered: \(String(describing: typed))")
    print("PASS: merge hdr card scale — EVs \(evs) read \(shown) with the estimate note up and "
        + "return as they were; -1.00 typed hides the note and returns \(returned[0]); 1.997 "
        + "beside 2.0 reads \(near.first ?? ""); unknown frames open empty with no note and "
        + "return the typed -2, 0, 2")
}

/// "merge layers to hdr refined": three exposures of one scene, the outer two
/// shifted, as a stack. The card's estimate, taken on the unaligned layers, is
/// off; with Align on and the fields untouched the merge estimates again on
/// the aligned frames and says so, with values two stops apart.
func verifyMergeLayersToHDRRefined() throws {
    let tag = "[merge layers to hdr refined]"
    let folder = try uiCaseFolder("ui-merge-hdr-refined")
    let shifts = [(16, -10), (0, 0), (-12, 8)]
    let urls = try zip([("refined 1", 0.25), ("refined 2", 1.0), ("refined 3", 4.0)], shifts)
        .map { frame, shift in
            try uiStackFrame(folder, frame.0, width: hdrSize.width, height: hdrSize.height,
                             dx: shift.0, dy: shift.1, gain: frame.1)
        }
    let document = try ImageDocument.openStack(urls, name: nil).document
    uiSettle(document)
    var opened: [ImageDocument] = []
    defer {
        for made in opened { made.close() }
        document.close()
    }
    let controller = try editor(document)
    controller.setSelectedLayers(LayerSelection(primary: 2, others: [0, 1]))
    let before = NSDocumentController.shared.documents
    let alerts = AutomationAlerts.recorded.count
    var shown: [String] = []
    try ModalSteps(title: "Merge Layers to HDR", steps: [
        ("the card, untouched", { window in
            guard let card = window.contentView else { return false }
            shown = try hdrFields(card, tag).map(\.stringValue)
            let align = try uiControl(card, id: "merge-hdr-align", as: NSButton.self)
            try require(align.state == .on, "\(tag) Align is on")
            guard let values = hdrValues(shown) else {
                throw ProbeFailure(description: "\(tag) the card estimated every EV: \(shown)")
            }
            // Against the middle field, so the test holds on either scale.
            let off = zip(values, hdrTruth).map { abs(($0 - values[1]) - $1) }
            try require((off.max() ?? 0) > 0.1,
                        "\(tag) the unaligned estimate is off by more than 0.1 EV somewhere "
                        + "(the fixture discriminates): \(shown)")
            let button = try uiControl(card, id: "merge-hdr-merge", as: NSButton.self)
            try uiSend(button, "\(tag) Merge")
            return true
        }),
    ]).run { controller.mergeLayersToHDR(nil) }
    let made = uiNewDocuments(since: before)
    opened += made
    made.forEach(uiSettle)
    try require(made.count == 1 && made.first?.doc?.isFloat == true,
                "\(tag) one new 32-bit float document: \(made.count); \(uiAlerts())")
    let raised = Array(AutomationAlerts.recorded.dropFirst(alerts))
    try require(raised.count == 1 && raised[0].messageText == MergeHDR.title,
                "\(tag) exactly one alert under \(MergeHDR.title): \(uiAlerts())")
    let text = raised[0].informativeText
    try require(text.contains("estimated again on the aligned frames"),
                "\(tag) the alert says the EVs were estimated again: \"\(text)\"")
    let pattern = try NSRegularExpression(pattern: "\u{201D} ([+-]?[0-9]+\\.[0-9]+)")
    let reported = pattern.matches(in: text, range: NSRange(text.startIndex..., in: text))
        .compactMap { match -> Double? in
            guard let range = Range(match.range(at: 1), in: text) else { return nil }
            return Double(text[range])
        }
    try require(reported.count == 3 && zip(reported, hdrTruth).allSatisfy { abs($0 - $1) <= 0.1 },
                "\(tag) the alert reports three EVs within 0.1 of -2, 0 and +2: \(reported)")
    try require(!BackgroundWork.occupied, "\(tag) the worker slot is free")
    print("PASS: merge layers to hdr refined — the card's unaligned estimate read \(shown); with "
        + "Align on the merge estimated again on the aligned frames and reported \(reported) in "
        + "one alert")
}
