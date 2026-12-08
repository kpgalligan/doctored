import AppKit

// "view exposure card": View ▸ 32-bit Exposure's card opens beside the window it previews,
// follows that window while the person has not moved the card, and reopens where they left it;
// its slider spans ±8 stops while the field and MCP `set_view` keep ±20. The placement memory
// lives in a private defaults suite for the case (`ModalCardPlacement.defaults`), its key removed
// before and after, and the suite handed back on the way out.

/// A case's failed checks, collected so one run names every one of them.
private final class ExposureCardFindings {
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

/// The card sits right of `anchor`, clear of it, with the two top edges level within 1 pt.
private func exposureCardBeside(_ card: NSRect, _ anchor: NSRect) -> Bool {
    card.minX >= anchor.maxX && !card.intersects(anchor) && abs(card.maxY - anchor.maxY) <= 1
}

private func exposureCardPress(_ card: NSView, id: String, _ what: String) throws {
    try uiSend(try uiControl(card, id: id, as: NSButton.self), what)
}

/// "view exposure card": `ModalCardPlacement.firstOrigin` puts a card right of its anchor, left
/// of it when the right has no room, and inside its content's top-right corner when neither
/// side has; the live card opens right of the editor window, writes no memory when closed where
/// it opened, follows the window to a new frame, and reopens where it was moved; the slider is
/// ±8 stops, a typed 12 is kept with the knob at the end, and MCP `set_view` still takes 20.
func verifyViewExposureCard() throws {
    let tag = "[view exposure card]"
    let findings = ExposureCardFindings(tag)

    let size = NSSize(width: 300, height: 200)
    let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
    func content(_ frame: NSRect) -> NSRect {
        NSRect(x: frame.minX, y: frame.minY, width: frame.width, height: frame.height - 28)
    }
    let roomRight = NSRect(x: 100, y: 200, width: 800, height: 600)
    let right = ModalCardPlacement.firstOrigin(card: size, anchor: roomRight, content: content(roomRight),
                                               visible: visible)
    findings.check(right == NSPoint(x: 908, y: 600), "with room on the right the card is at \(right)")
    let roomLeft = NSRect(x: 1000, y: 200, width: 400, height: 600)
    let left = ModalCardPlacement.firstOrigin(card: size, anchor: roomLeft, content: content(roomLeft),
                                              visible: visible)
    findings.check(left == NSPoint(x: 692, y: 600), "with room only on the left the card is at \(left)")
    let full = visible
    let inside = ModalCardPlacement.firstOrigin(card: size, anchor: full, content: content(full),
                                                visible: visible)
    findings.check(inside == NSPoint(x: 1124, y: 656), "with no room beside it the card is at \(inside)")

    let suiteName = "com.kgalligan.doctored.jobs-probe.exposure-card.\(getpid())"
    guard let suite = UserDefaults(suiteName: suiteName) else {
        throw ProbeFailure(description: "\(tag) no private defaults suite")
    }
    let key = "viewExposureCardTopLeft"
    let previous = ModalCardPlacement.defaults
    suite.removeObject(forKey: key)
    ModalCardPlacement.defaults = suite
    defer {
        suite.removeObject(forKey: key)
        suite.removePersistentDomain(forName: suiteName)
        ModalCardPlacement.defaults = previous
    }

    let document = try floatFixture()
    defer { document.close() }
    let controller = try editor(document)
    try pumpUntil({ document.retainedPrecisionProjection != nil && controller.canvas.image != nil },
                  seconds: 20)
    guard let editorWindow = controller.view.window, let screen = NSScreen.main else {
        throw ProbeFailure(description: "\(tag) no editor window or main screen")
    }
    let screenFrame = screen.visibleFrame
    try require(screenFrame.width >= 1200 && screenFrame.height >= 600,
                "\(tag) the main screen's visible frame (\(screenFrame)) leaves room beside a 520 pt window")
    func placeEditor(_ x: CGFloat) -> NSRect {
        editorWindow.setFrame(NSRect(x: screenFrame.minX + x, y: screenFrame.maxY - 40 - 420,
                                     width: 520, height: 420), display: false)
        return editorWindow.frame
    }

    // First open: beside the window; the slider, the hint and a typed 12; Done without moving it.
    let first = placeEditor(40)
    try ModalSteps(title: "32-bit Exposure", steps: [
        ("beside the window; slider, hint, a typed 12; Done", { window in
            guard let card = window.contentView else { return false }
            findings.check(exposureCardBeside(window.frame, first),
                           "the first open is at \(window.frame), not right of the window at \(first)")
            let hint = uiViews(card, as: NSTextField.self).map(\.stringValue)
                .first { $0.hasPrefix("Changes how") } ?? ""
            findings.check(hint.contains("this window") && !hint.contains("WINDOW"), "the hint: \(hint)")
            let slider = try uiControl(card, id: "view-exposure-slider", as: NSSlider.self)
            findings.check(slider.minValue == -8 && slider.maxValue == 8,
                           "the slider spans \(slider.minValue)…\(slider.maxValue) stops")
            let field = try uiControl(card, id: "view-exposure-stops", as: NSTextField.self)
            field.stringValue = "12"
            try uiSend(field, "\(tag) the stops field")
            findings.check(field.stringValue == "+12.00" && slider.doubleValue == 8
                           && controller.viewExposure.stops == 12,
                           "a typed 12 reads \(field.stringValue), the knob \(slider.doubleValue), the "
                           + "window \(controller.viewExposure.stops) stops")
            try exposureCardPress(card, id: "view-exposure-done", "\(tag) Done")
            return true
        }),
    ]).run { controller.showViewExposure(nil) }
    findings.check(controller.viewExposure.stops == 12, "Done kept \(controller.viewExposure.stops) stops")
    findings.check(suite.object(forKey: key) == nil,
                   "a card closed where it opened wrote \(String(describing: suite.object(forKey: key)))")

    // Second open, after the window moved: beside its new frame; the card is moved, then Done.
    let second = placeEditor(120)
    let moved = NSPoint(x: screenFrame.minX + 20, y: screenFrame.maxY - 60)
    try ModalSteps(title: "32-bit Exposure", steps: [
        ("beside the moved window; move the card; Done", { window in
            guard let card = window.contentView else { return false }
            findings.check(exposureCardBeside(window.frame, second),
                           "after the window moved the card is at \(window.frame), not right of \(second)")
            window.setFrameOrigin(NSPoint(x: moved.x, y: moved.y - window.frame.height))
            try exposureCardPress(card, id: "view-exposure-done", "\(tag) Done")
            return true
        }),
    ]).run { controller.showViewExposure(nil) }
    let stored = suite.array(forKey: key) as? [Double]
    findings.check(stored == [Double(moved.x), Double(moved.y)],
                   "the moved card's top-left \(moved) was stored as \(String(describing: stored))")

    // Third open: where the card was left; Cancel.
    try ModalSteps(title: "32-bit Exposure", steps: [
        ("where it was left; Cancel", { window in
            guard let card = window.contentView else { return false }
            let frame = window.frame
            findings.check(abs(frame.minX - moved.x) <= 0.5 && abs(frame.maxY - moved.y) <= 0.5,
                           "the card reopened at \(frame), not at its moved top-left \(moved)")
            guard let cancel = buttons(card).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
                throw ProbeFailure(description: "\(tag) the card has no Cancel")
            }
            try uiSend(cancel, "\(tag) Cancel")
            return true
        }),
    ]).run { controller.showViewExposure(nil) }

    let set = try agentCall("set_view", document, ["exposure": 20])
    findings.check(!set.isError && controller.viewExposure.stops == 20,
                   "MCP set_view exposure 20: \(set.text), the window at \(controller.viewExposure.stops)")
    _ = try agentCall("set_view", document, ["exposure": 0])
    try findings.finish()
    print("PASS: view exposure card — the card opens right of its window (left, or inside the corner, "
        + "without room), follows the window until it is moved and then reopens where it was left; "
        + "the slider spans ±8 stops, a typed 12 is kept with the knob at the end, and set_view takes 20")
}
