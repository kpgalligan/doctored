import AppKit

// "channel options typed values": Channels ▸ Channel Options…'s Apply takes the Name and Opacity
// typed into their fields while an edit is still open. Text goes into the field's own field editor
// and Apply is pressed with `uiSend`, which leaves the first responder where it is
// (`field_commits.swift`'s rule): nothing is posted and no edit is ended by the probe.

/// Types `text` over the whole of `field`'s value in its field editor, leaving it editing.
private func coType(_ field: NSTextField, _ text: String, _ what: String) throws {
    guard let window = field.window else {
        throw ProbeFailure(description: "\(what): the field is in no window")
    }
    if field.currentEditor() == nil {
        try require(window.makeFirstResponder(field), "\(what): the field takes the keyboard")
    }
    guard let fieldEditor = field.currentEditor() as? NSTextView else {
        throw ProbeFailure(description: "\(what): the field has no field editor")
    }
    fieldEditor.selectAll(nil)
    fieldEditor.insertText(text, replacementRange: fieldEditor.selectedRange())
    try require(field.currentEditor() != nil,
                "\(what): the field is still being edited after typing \"\(text)\"")
}

/// "channel options typed values": on a 48 × 40 fixture with one added channel, opened as the
/// Channels panel opens it, (a) "Typed" typed into Name, then "30" into Opacity, left editing, and
/// Apply give one History entry, the name "Typed" and the opacity 0.30; (b) reopened, "40" typed
/// into Opacity, then "Last" into Name, left editing, and Apply give one entry, "Last" and 0.40.
/// The core stores the opacity as a 32-bit float, so it is compared within 1e-6 (the unedited
/// default is 0.5).
func verifyChannelOptionsTypedValues() throws {
    let tag = "[channel options typed values]"
    let document = try fixture(width: 48, height: 40)
    defer { document.close() }
    let controller = try editor(document)
    _ = try agentOK("add_channel", document)
    guard let count = document.doc?.channelCount, count > 0 else {
        throw ProbeFailure(description: "\(tag) add_channel added no channel")
    }
    let index = count - 1
    let name = "channel-options-name", opacity = "channel-options-opacity-field"
    let runs: [(what: String, typed: [(id: String, text: String)], name: String, opacity: Double)] = [
        ("(a) Name, then Opacity left editing", [(name, "Typed"), (opacity, "30")], "Typed", 0.30),
        ("(b) Opacity, then Name left editing", [(opacity, "40"), (name, "Last")], "Last", 0.40),
    ]
    for run in runs {
        let what = "\(tag) \(run.what)"
        guard let options = ChannelOptionsSheetController(document: document, channel: index) else {
            throw ProbeFailure(description: "\(what): no Channel Options sheet for channel \(index)")
        }
        let sheet = try dialogsPresent(controller, ChannelOptionsSheetController.self, what) {
            controller.presentAsSheet(options)
        }
        for (id, text) in run.typed {
            try coType(try uiControl(sheet.view, id: id, as: NSTextField.self), text, "\(what) \(id)")
        }
        guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
            throw ProbeFailure(description: "\(what): no Apply")
        }
        let entries = document.history.entries.count
        try uiSend(apply, "\(what) Apply")
        try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 10)
        let info = document.doc?.channelInfo(index)
        try require(document.history.entries.count == entries + 1,
                    "\(what): Apply added \(document.history.entries.count - entries) History entries")
        try require(info?.name == run.name && abs((info?.opacity ?? -1) - run.opacity) <= 1e-6,
                    "\(what): the channel is \"\(info?.name ?? "gone")\" at opacity "
                    + "\(info?.opacity ?? -1), not \"\(run.name)\" at \(run.opacity)")
    }
    print("PASS: channel options typed values — Apply takes a Name and an Opacity still being "
        + "edited, either one last, as one History entry each")
}
