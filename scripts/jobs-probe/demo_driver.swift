import AppKit

// The demo driver's timed wait, its step messages and its log of the windows in front of a run,
// and the text assistance a styled field turns off (demo_driver.swift).
// "demo timed wait": a timed `wait` posts nothing, so a background run of one ends done without
// asking for the front. "demo step messages": a refusal and a failure name their step steps[N],
// `escape` and `enter` are key names, and a refused key name lists the names. "demo front
// windows": a run logs a `kind: front` row for a window of the app's own over its window when
// it shows and when it moves, and none for a window beside it; a poll over a window with no
// window device (number 0 or less) lists nothing instead of trapping. "field text assistance":
// a field styled by `DSField.style`, and the first field of Image Size, Contact Sheet, Duotone
// and Indexed Color, have the Touch Bar's completion candidates and Writing Tools off.
// Every run here is a `DR_BACKGROUND` run over a fixture window and posts no event.

/// A window of the probe's own, ordered over (or beside) the run's window.
private final class DemoFrontProbeWindow: NSWindow {}

/// Each run case runs only in a background launch that is not active: a step that took the
/// front check would otherwise activate the probe and take the person's focus.
private func demoRequireBackground(_ name: String) throws {
    try require(BackgroundLaunch.isEnabled && !NSApp.isActive,
                "[\(name)] needs DR_BACKGROUND=1 and an inactive app (verify.py's runner)")
}

private func demoWindow(_ document: ImageDocument, _ name: String) throws -> NSWindow {
    guard let window = document.windowControllers.first?.window else {
        throw ProbeFailure(description: "[\(name)] fixture editor window")
    }
    return window
}

/// Starts a run of `steps` over `window` and pumps until it ends (at most 10 s).
private func demoRun(_ steps: [[String: Any]], over window: NSWindow) throws -> DemoRun {
    let run = try DemoRun.start(steps: try DemoStep.parse(steps), window: window, start: nil)
    try pumpUntil({ run.state != .running }, seconds: 10)
    return run
}

/// The message a throwing body refused with, nil when it did not throw.
private func demoRefusal(_ body: () throws -> Void) -> String? {
    do {
        try body()
        return nil
    } catch let error as DemoDriverError {
        return error.message
    } catch {
        return "\(error)"
    }
}

func verifyDemoTimedWait() throws {
    let name = "demo timed wait"
    try demoRequireBackground(name)
    var problems: [String] = []
    let timed = try DemoStep.parse([["action": "wait", "seconds": 1]])
    if !timed[0].postsNothing { problems.append("a timed wait's postsNothing is false") }
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let run = try demoRun([["action": "wait", "seconds": 0.2, "settle": 0]],
                          over: try demoWindow(document, name))
    if run.state != .done {
        problems.append("the run ended \(run.state.rawValue): \(run.failure ?? "no failure")")
    }
    if run.log.contains(where: { $0["kind"] as? String == "activate" }) {
        problems.append("the run logged a kind: activate row")
    }
    try require(problems.isEmpty, "[\(name)] " + problems.joined(separator: "; "))
    print("PASS: a timed wait posts nothing, and a background run of one ends done without "
        + "asking for the front")
}

func verifyDemoStepMessages() throws {
    let name = "demo step messages"
    try demoRequireBackground(name)
    var problems: [String] = []
    func expect(_ what: String, _ got: String?, _ wanted: String) {
        if got != wanted { problems.append("\(what): \(got ?? "no refusal") ≠ \(wanted)") }
    }
    expect("an unknown action", demoRefusal {
        _ = try DemoStep.parse([["action": "wait", "seconds": 0.1], ["action": "bogus"]])
    }, "steps[1]: bogus is not an action (move, click, slide, stroke, drag, choose, pick, scroll, "
        + "key, type, menu, wait, place, panel).")
    expect("a one-number canvas point", demoRefusal {
        _ = try DemoStep.parse([["action": "click", "target": ["canvas": [1]]]])
    }, "steps[0]: canvas is [x, y].")
    expect("a misspelt key name", demoRefusal { _ = try DemoKey.parse("escap", step: 0) },
           "steps[0]: escap is not a key name; the last key is one character or one of delete, "
           + "down, enter, esc, escape, left, return, right, space, tab, up.")
    do {
        let escape = try DemoKey.parse("escape", step: 0)
        if escape.code != 53 || escape.spelled != "esc" || !escape.flags.isEmpty {
            problems.append("escape parsed to code \(escape.code), \(escape.spelled)")
        }
        let enter = try DemoKey.parse("cmd+Enter", step: 0)
        if enter.code != 36 || enter.spelled != "cmd+return" || enter.flags != .maskCommand {
            problems.append("cmd+Enter parsed to code \(enter.code), \(enter.spelled), "
                + "flags \(enter.flags.rawValue)")
        }
    } catch let error as DemoDriverError {
        problems.append("escape or cmd+Enter refused: \(error.message)")
    }
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let run = try demoRun([["action": "wait", "until": ["id": "demo-probe-no-such-view"],
                            "timeout": 0.3]], over: try demoWindow(document, name))
    if run.state != .failed {
        problems.append("the missing view's run ended \(run.state.rawValue)")
    }
    expect("the runtime failure", run.failure,
           "steps[0] (wait): id demo-probe-no-such-view did not appear within 0.3 s.")
    try require(problems.isEmpty, "[\(name)] " + problems.joined(separator: "; "))
    print("PASS: refusals and failures name steps[N], escape and cmd+Enter parse as esc and "
        + "cmd+return, and a refused key name lists the names")
}

/// The windows the window server lists above `window` (window numbers).
private func demoListedAbove(_ window: NSWindow) -> Set<Int> {
    let info = CGWindowListCopyWindowInfo([.optionOnScreenAboveWindow, .excludeDesktopElements],
                                          CGWindowID(window.windowNumber))
        as? [[String: Any]] ?? []
    return Set(info.compactMap { ($0[kCGWindowNumber as String] as? NSNumber)?.intValue })
}

/// The window server's own bounds of `window` (global points, y down), read apart from the
/// driver's poll.
private func demoServerFrame(_ window: NSWindow) -> [Double]? {
    let info = CGWindowListCopyWindowInfo(.optionIncludingWindow, CGWindowID(window.windowNumber))
        as? [[String: Any]] ?? []
    guard let bounds = (info.first?[kCGWindowBounds as String] as? NSDictionary)
        .flatMap({ CGRect(dictionaryRepresentation: $0 as CFDictionary) })
    else { return nil }
    return [bounds.minX, bounds.minY, bounds.width, bounds.height].map { Double($0) }
}

/// While the screen is locked the window server reports every window scaled about the
/// display's centre (0.9 on macOS 26, 2026-12-09), so its bounds differ from AppKit's frames.
private var demoScreenLocked: Bool {
    let session = CGSessionCopyCurrentDictionary() as? [String: Any]
    return (session?["CGSSessionScreenIsLocked"] as? NSNumber)?.boolValue == true
}

func verifyDemoFrontWindows() throws {
    let name = "demo front windows"
    try demoRequireBackground(name)
    // A deferred window never ordered in has no window device, so its number is 0 or less, as
    // a run's window can be after a step closes it: the poll lists nothing for it.
    let unshown = DemoFrontProbeWindow(contentRect: NSRect(x: 0, y: 0, width: 80, height: 60),
                                       styleMask: [.borderless], backing: .buffered, defer: true)
    unshown.isReleasedWhenClosed = false
    try require(unshown.windowNumber <= 0,
                "[\(name)] a deferred window never shown has number \(unshown.windowNumber)")
    var unshownPoll = DemoFrontWindows()
    let unshownRows = unshownPoll.poll(over: unshown, now: 0)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let window = try demoWindow(document, name)
    func make(_ frame: NSRect) -> DemoFrontProbeWindow {
        let made = DemoFrontProbeWindow(contentRect: frame, styleMask: [.borderless],
                                        backing: .buffered, defer: false)
        made.isReleasedWhenClosed = false
        return made
    }
    let over = make(window.frame.insetBy(dx: 20, dy: 20))
    let beside = make(NSRect(x: window.frame.maxX + 40, y: window.frame.minY,
                             width: 120, height: 90))
    defer {
        over.orderOut(nil)
        beside.orderOut(nil)
    }
    func orderAbove() {
        over.order(.above, relativeTo: window.windowNumber)
        beside.order(.above, relativeTo: window.windowNumber)
        // AppKit hands the window server its ordering and frames as the run loop turns.
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    }
    orderAbove()
    // The fixture's window sits off screen; if the window server lists nothing there, both go
    // on screen, invisible and passing clicks through (DocumentPanelHost's pattern).
    var placement = "off screen"
    if !demoListedAbove(window).contains(over.windowNumber),
       let visible = NSScreen.screens.first?.visibleFrame {
        placement = "on screen at alpha 0"
        for shown in [window, over, beside] as [NSWindow] {
            shown.alphaValue = 0
            shown.ignoresMouseEvents = true
        }
        window.setFrameOrigin(NSPoint(x: visible.minX + 40, y: visible.minY + 40))
        over.setFrame(window.frame.insetBy(dx: 20, dy: 20), display: false)
        beside.setFrameOrigin(NSPoint(x: window.frame.maxX + 40, y: window.frame.minY))
        orderAbove()
    }
    defer {
        window.alphaValue = 1
        window.ignoresMouseEvents = false
    }
    let before = DemoDriver.globalRect(over.frame)
    let serverBefore = demoServerFrame(over)
    let move = Timer(timeInterval: 0.4, repeats: false) { _ in
        over.setFrameOrigin(NSPoint(x: over.frame.minX + 10, y: over.frame.minY))
    }
    RunLoop.main.add(move, forMode: .common)
    defer { move.invalidate() }
    let run = try demoRun([["action": "wait", "until": "idle", "settle": 1.0]], over: window)
    let after = DemoDriver.globalRect(over.frame)
    let serverAfter = demoServerFrame(over)
    let rows = run.log.filter { $0["kind"] as? String == "front" }
    func number(_ row: [String: Any]) -> Int? { (row["window_number"] as? NSNumber)?.intValue }
    func near(_ got: [Double]?, _ frame: [Double]?) -> Bool {
        guard let got, let frame, got.count == 4, frame.count == 4 else { return false }
        return zip(got, frame).allSatisfy { abs($0 - $1) <= 1 }
    }
    let mine = rows.filter { number($0) == over.windowNumber }
    var problems: [String] = []
    if !unshownRows.isEmpty {
        problems.append("a poll over a window with no window device gave \(unshownRows.count) rows")
    }
    // A row's frame is the window server's; on an unlocked screen that is AppKit's frame too.
    let locked = demoScreenLocked
    if !locked && !(near(serverBefore, before) && near(serverAfter, after)) {
        problems.append("the window server puts the window at \(serverBefore ?? []) then "
            + "\(serverAfter ?? []), not \(before) then \(after), on an unlocked screen")
    }
    if run.state != .done {
        problems.append("the run ended \(run.state.rawValue): \(run.failure ?? "")")
    }
    if mine.count != 2 {
        problems.append("\(mine.count) front rows for the window over the run's, not 2")
    }
    for row in mine {
        if row["own"] as? Bool != true || row["class"] as? String != "DemoFrontProbeWindow"
            || (row["pid"] as? NSNumber)?.int32Value != getpid() {
            problems.append("a row names it wrongly: \(row)")
        }
    }
    if mine.count == 2 && !(near(mine[0]["frame"] as? [Double], serverBefore)
                             && near(mine[1]["frame"] as? [Double], serverAfter)) {
        problems.append("its rows' frames are \(mine.map { $0["frame"] ?? "none" }), not the "
            + "window server's \(serverBefore ?? []) then \(serverAfter ?? [])")
    }
    if locked { placement += "; screen locked, so frames are the window server's scaled ones" }
    if rows.contains(where: { number($0) == beside.windowNumber }) {
        problems.append("the window beside the run's has a front row")
    }
    if rows.contains(where: { number($0) == window.windowNumber }) {
        problems.append("the run's own window has a front row")
    }
    try require(problems.isEmpty, "[\(name)] (\(placement)) " + problems.joined(separator: "; "))
    print("PASS: a run logs a front row for a window over its own when it shows and when it "
        + "moves, and none for a window beside it, and a poll over a window with no window "
        + "device lists nothing (\(placement))")
}

func verifyFieldTextAssistance() throws {
    let name = "field text assistance"
    var problems: [String] = []
    func check(_ field: NSTextField, _ what: String) {
        // The Touch Bar's completion candidate list: off only when the field went through
        // `DSField.disableTextAssistance`.
        if field.isAutomaticTextCompletionEnabled {
            problems.append("\(what): automatic text completion is on")
        }
        if #available(macOS 15.2, *), field.allowsWritingTools {
            problems.append("\(what): Writing Tools are allowed")
        }
    }
    let plain = NSTextField(string: "")
    DSField.style(plain)
    check(plain, "a DSField.style field")
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let imageSize = ImageSizeSheetController(document: document)
    check(try uiControl(imageSize.view, id: "image-size-width", as: NSTextField.self),
          "Image Size's Width")
    let contactSheet = try ContactSheetSheetController(document: document)
    check(try uiControl(contactSheet.view, id: "contact-sheet.columns", as: NSTextField.self),
          "Contact Sheet's Columns")
    let duotone = DuotoneSheetController(options: .monotoneBlack, refusal: { _ in nil },
                                         commit: { _ in }, preview: nil)
    check(try uiControl(duotone.view, id: "duotone-ink1-name", as: NSTextField.self),
          "Duotone's ink 1 name")
    let indexed = IndexedModeSheetController(editor: try editor(document), document: document,
                                             preview: nil)
    check(try uiControl(indexed.view, id: "indexed-mode-colors", as: NSTextField.self),
          "Indexed Color's Colors")
    try require(problems.isEmpty, "[\(name)] " + problems.joined(separator: "; "))
    print("PASS: a styled field and the first field of Image Size, Contact Sheet, Duotone and "
        + "Indexed Color have the Touch Bar's completion candidates and Writing Tools off")
}
