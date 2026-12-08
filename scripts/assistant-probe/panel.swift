import AppKit

// `--suite panel`: the transcript's tool-call lines, busy at Send, Stop before the turn
// starts, the message field, and the refused-key states, each against fake-agent.sh.

/// The runner's copy of fake-agent.sh, from which each case makes its own.
struct FakeAgents {
    let template: URL

    /// A case's own copy of the agent in a folder of its own, named in DR_ASSISTANT_HELPER
    /// (the panel opens its helper at the first Send), with its answers scripted by the type
    /// of the line that triggers them (`send`, `cancel`, `tool_result`, `configure`). A
    /// helper of an earlier case still reading its input can never write into this one's.
    func start(_ name: String, _ answers: [String: [String]]) -> FakeHelper {
        let fm = FileManager.default
        let folder = template.deletingLastPathComponent().appendingPathComponent(name, isDirectory: true)
        try? fm.removeItem(at: folder)
        try? fm.createDirectory(at: folder, withIntermediateDirectories: true)
        let agent = folder.appendingPathComponent("doctored-agent")
        try? fm.copyItem(at: template, to: agent)
        for (type, lines) in answers {
            let text = lines.map { $0 + "\n" }.joined()
            try? Data(text.utf8).write(to: folder.appendingPathComponent("on-\(type).jsonl"))
        }
        setenv("DR_ASSISTANT_HELPER", agent.path, 1)
        return FakeHelper(folder: folder)
    }
}

/// One case's fake-agent.sh folder: what it was sent (`received.jsonl`).
struct FakeHelper {
    let folder: URL

    /// Every line the app wrote, parsed, in order.
    var received: [[String: Any]] {
        guard let text = try? String(contentsOf: folder.appendingPathComponent("received.jsonl"), encoding: .utf8)
        else { return [] }
        return text.split(separator: "\n").compactMap {
            (try? JSONSerialization.jsonObject(with: Data($0.utf8))) as? [String: Any]
        }
    }

    var receivedTypes: [String] { received.map { $0["type"] as? String ?? "?" } }

    func count(_ type: String) -> Int { receivedTypes.filter { $0 == type }.count }
}

let rejectedEnvironmentSentence = "Anthropic rejected the API key in ANTHROPIC_API_KEY, which this launch "
    + "uses instead of the saved one. Relaunch with a valid key."
let rejectedStoredSentence = "Anthropic rejected the saved API key. Check it in Chat Settings."
let forbiddenSentence = "Anthropic refused this request for the current API key: it may not have access "
    + "to this model. Check the key in Chat Settings."

func runPanelSuite() {
    guard let path = ProcessInfo.processInfo.environment["DR_ASSISTANT_HELPER"], !path.isEmpty else {
        report(false, "panel suite", "DR_ASSISTANT_HELPER does not name fake-agent.sh")
        return
    }
    let agents = FakeAgents(template: URL(fileURLWithPath: path))
    toolCallLines(agents)
    busyFromSend(agents)
    stopBeforeTheTurnStarts(agents)
    messageField(agents)
    rejectedEnvironmentKey(agents)
    rejectedStoredKey(agents)
    forbiddenKey(agents)
}

/// Sends `text` and waits for the turn to end (the button back to Send and `until` true).
func sendAndWait(_ host: PanelHost, _ text: String, until: () -> Bool = { true }) -> Bool {
    host.setInput(text)
    host.perform("sendClicked:")
    return pump(10) { host.sendTitle == "Send" && until() }
}

func toolCallLines(_ agents: FakeAgents) {
    let nested = #"{"document_id":"d1","a":[1,[2]],"b":true,"c":2.5,"d":{"x":1},"e":{},"f":"one\ntwo","g":null,"h":3}"#
    let prompt = "make the sky over the hills a deep warm orange like a late summer evening glow"
    let comma = #"{"alpha":"\#(String(repeating: "a", count: 40))","\#(String(repeating: "b", count: 35))":1}"#
    _ = agents.start("tool-calls", ["send": [
        #"{"type":"turn_started"}"#,
        #"{"type":"tool_call","name":"probe_nested","arguments":\#(nested)}"#,
        #"{"type":"tool_call","name":"probe_long","arguments":{"document_id":"d1","prompt":"\#(prompt)"}}"#,
        #"{"type":"tool_call","name":"probe_comma","arguments":\#(comma)}"#,
        #"{"type":"tool_call","name":"get_document","arguments":{"document_id":"d1"}}"#,
        #"{"type":"turn_finished"}"#,
    ]])
    let host = PanelHost()
    defer { host.close() }
    guard sendAndWait(host, "show the calls", until: { host.lines.contains("⚙ get_document") }) else {
        report(false, "tool calls: the turn ran", "transcript: \(host.lines)")
        return
    }
    let lines = host.lines
    let nestedLine = "⚙ probe_nested (a: […], b: true, c: 2.5, d: {…}, e: {}, f: one two, g: null, h: 3)"
    report(lines.contains(nestedLine), "tool call: nested values, booleans, numbers, null and a newline on one line",
           "transcript: \(lines)")
    let longLine = "⚙ probe_long (prompt: make the sky over the hills a deep warm orange like a late…)"
    report(lines.contains(longLine), "tool call: a long call is cut at a word boundary with …", "transcript: \(lines)")
    let commaLine = "⚙ probe_comma (alpha: \(String(repeating: "a", count: 40))…)"
    report(lines.contains(commaLine), "tool call: a cut after an argument drops its comma", "transcript: \(lines)")
    report(lines.contains("⚙ get_document"), "tool call: document_id alone prints no arguments", "transcript: \(lines)")

    // The full arguments, pretty-printed JSON, are the line's tooltip.
    guard let storage = host.transcript?.textStorage else {
        report(false, "tool call: the tooltip holds the pretty-printed arguments", "no transcript")
        return
    }
    let range = (storage.string as NSString).range(of: nestedLine)
    let tip = range.location == NSNotFound
        ? nil : storage.attribute(.toolTip, at: range.location + 2, effectiveRange: nil) as? String
    let expected = (try? JSONSerialization.jsonObject(with: Data(nested.utf8))) as? NSDictionary
    let parsed = tip.flatMap { (try? JSONSerialization.jsonObject(with: Data($0.utf8))) as? NSDictionary }
    let sorted = tip.map { text in
        let keys = ["\"a\"", "\"b\"", "\"c\"", "\"d\"", "\"document_id\"", "\"e\""]
        let positions = keys.compactMap { text.range(of: $0)?.lowerBound }
        return positions.count == keys.count && positions == positions.sorted()
    } ?? false
    report(parsed != nil && parsed == expected && (tip?.contains("\n") ?? false) && sorted,
           "tool call: the tooltip holds every argument as pretty, sorted JSON", "tooltip: \(tip ?? "none")")
}

func busyFromSend(_ agents: FakeAgents) {
    // The helper's refusal that starts no turn: an error, with no turn_started or turn_finished.
    _ = agents.start("busy", ["send": [#"{"type":"error","message":"The assistant helper was not configured."}"#]])
    let host = PanelHost()
    defer { host.close() }
    host.setInput("hello")
    host.perform("sendClicked:")
    report(host.sendTitle == "Stop" && host.inputText.isEmpty, "busy: Stop shows the moment Send is accepted",
           "button \(host.sendTitle), field \"\(host.inputText)\"")
    let released = pump(10) { host.sendTitle == "Send" }
    report(released && host.lines.contains("The assistant helper was not configured."),
           "busy: an error before any turn_started releases the panel", "button \(host.sendTitle), transcript \(host.lines)")
}

func stopBeforeTheTurnStarts(_ agents: FakeAgents) {
    // The send gets no answer; the turn starts only once the cancel is read, and asks for a tool.
    let fake = agents.start("stop", [
        "cancel": [#"{"type":"turn_started"}"#,
                   #"{"type":"tool_request","call_id":"1","name":"render","arguments_json":"{}"}"#],
        "tool_result": [#"{"type":"turn_finished"}"#],
    ])
    let host = PanelHost()
    defer { host.close() }
    host.setInput("stop me")
    host.perform("sendClicked:")
    host.perform("sendClicked:")
    let answered = pump(10) { fake.count("tool_result") == 1 && host.sendTitle == "Send" }
    let received = fake.received
    let types = received.map { $0["type"] as? String ?? "?" }
    let answer = received.last { $0["type"] as? String == "tool_result" }
    let content = ((answer?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first
    report(answered && types == ["configure", "send", "cancel", "tool_result"]
               && answer?["call_id"] as? String == "1"
               && content?["text"] as? String == "Cancelled by the user.",
           "stop: Stop before turn_started cancels that turn and its tool call is answered unrun",
           "received \(types), answer \(String(describing: answer)), button \(host.sendTitle)")
}

func messageField(_ agents: FakeAgents) {
    let fake = agents.start("field", ["send": [#"{"type":"turn_started"}"#]])
    let host = PanelHost()
    defer { host.close() }
    guard let text = host.inputTextView, let scroll = text.enclosingScrollView, let field = scroll.superview else {
        report(false, "field: the message field is a multi-line text view",
               "assistant.input is \(host.find("assistant.input").map { String(describing: type(of: $0)) } ?? "absent")")
        return
    }
    func height(_ content: String) -> CGFloat {
        host.setInput(content)
        host.panel.view.layoutSubtreeIfNeeded()
        return field.frame.height
    }
    let one = height("one line")
    let three = height("a\nb\nc")
    let five = height((1...5).map(String.init).joined(separator: "\n"))
    let twelve = height((1...12).map(String.init).joined(separator: "\n"))
    report(one == 26, "field: 26 pt at one line", "\(one)")
    report(three > one && five > three, "field: grows with its lines", "one \(one), three \(three), five \(five)")
    report(twelve == five && text.frame.height > scroll.contentView.bounds.height,
           "field: stops at five lines and scrolls past them",
           "five \(five), twelve \(twelve), text \(text.frame.height), visible \(scroll.contentView.bounds.height)")

    func press(_ flags: NSEvent.ModifierFlags) {
        guard let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: host.window.windowNumber, context: nil, characters: "\r", charactersIgnoringModifiers: "\r",
            isARepeat: false, keyCode: 36)
        else { return }
        text.keyDown(with: event)
    }
    host.setInput("  one")
    press(.shift)
    text.insertText("two  ", replacementRange: NSRange(location: (text.string as NSString).length, length: 0))
    press(.option)
    report(text.string == "  one\ntwo  \n" && fake.count("send") == 0,
           "field: Shift-Return and Option-Return insert a line and send nothing", "\"\(text.string)\"")
    // Typing undo stays in the field: in a document window the window's undo manager is the
    // document's, whose Undo must reach the last image edit, never this field's typing.
    pump(0.2) { false }
    let windowUndo = host.window.undoManager
    report(text.undoManager?.canUndo == true && text.undoManager !== windowUndo && windowUndo?.canUndo != true,
           "field: typing undo goes to the field's own undo manager, not the window's",
           "field can undo \(String(describing: text.undoManager?.canUndo)), shared \(text.undoManager === windowUndo), "
               + "window can undo \(String(describing: windowUndo?.canUndo))")
    press([])
    let sent = pump(5) { fake.count("send") == 1 }
    let sentText = fake.received.first { $0["type"] as? String == "send" }?["text"] as? String
    report(sent && sentText == "one\ntwo" && text.string.isEmpty, "field: Return sends the trimmed text and clears",
           "sent \(String(describing: sentText)), field \"\(text.string)\"")
    report(text.undoManager?.canUndo == false && windowUndo?.canUndo != true,
           "field: a sent message leaves no typing to undo",
           "field can undo \(String(describing: text.undoManager?.canUndo)), "
               + "window can undo \(String(describing: windowUndo?.canUndo))")
    host.setInput("more")
    press([])
    pump(0.5) { false }
    report(text.string == "more" && fake.count("send") == 1 && fake.count("cancel") == 0,
           "field: Return while busy keeps the text and sends nothing", "field \"\(text.string)\", received \(fake.receivedTypes)")
}

/// The scripted turn that ends in a refused key.
func scriptRefusal(_ agents: FakeAgents, _ name: String, status: Int, message: String) -> FakeHelper {
    agents.start(name, ["send": [
        #"{"type":"turn_started"}"#,
        #"{"type":"error","message":"\#(message)","status":\#(status)}"#,
        #"{"type":"turn_finished"}"#,
    ]])
}

/// The key box replaces the input row, and the transcript stops above it.
func checkHeld(_ host: PanelHost, _ name: String, sentence: String, button: Bool) {
    host.panel.view.layoutSubtreeIfNeeded()
    let message = (host.find("assistant.key-message") as? NSTextField)?.stringValue
    report(host.shows("assistant.key") && message == sentence && host.shows("assistant.key-settings") == button
               && !host.shows("assistant.input"),
           "\(name): the key box replaces the input", "message \(String(describing: message)), "
               + "settings button shown \(host.shows("assistant.key-settings")), input shown \(host.shows("assistant.input"))")
    if let transcript = host.frame("assistant.transcript"), let box = host.frame("assistant.key") {
        report(!transcript.intersects(box), "\(name): the transcript ends above the key box", "\(transcript) \(box)")
    } else {
        report(false, "\(name): the transcript ends above the key box", "no transcript or key box")
    }
}

func rejectedEnvironmentKey(_ agents: FakeAgents) {
    let name = "401 with ANTHROPIC_API_KEY"
    guard requireIsolatedKeyStore(name) else { return }
    let fake = scriptRefusal(agents, "rejected-environment", status: 401, message: "API error 401: invalid x-api-key")
    let host = PanelHost()
    defer { host.close() }
    guard sendAndWait(host, "hi", until: { host.lines.contains("API error 401: invalid x-api-key") }) else {
        report(false, "\(name): the turn ran", "transcript \(host.lines)")
        return
    }
    checkHeld(host, name, sentence: rejectedEnvironmentSentence, button: false)
    host.setInput("again")
    host.perform("sendClicked:")
    pump(0.5) { false }
    report(fake.count("send") == 1, "\(name): Send is held", "received \(fake.receivedTypes)")
    host.perform("showChatSettings:")
    guard pump(5, { host.sheetOpen && host.sheet != nil }), let sheet = host.sheet else {
        report(false, "\(name): Chat Settings opens", "no sheet")
        return
    }
    _ = sheet.perform(NSSelectorFromString("saveClicked:"), with: nil)
    pump(5) { !host.sheetOpen }
    host.panel.view.layoutSubtreeIfNeeded()
    report(!host.sheetOpen && host.shows("assistant.input") && !host.shows("assistant.key"),
           "\(name): a Chat Settings Save releases the hold",
           "sheet open \(host.sheetOpen), input shown \(host.shows("assistant.input"))")
}

func rejectedStoredKey(_ agents: FakeAgents) {
    let name = "401 with a stored key"
    guard requireIsolatedKeyStore(name), let url = APIKeyStore.keyFileURL else { return }
    try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    guard (try? Data("sk-ant-probe-stored\n".utf8).write(to: url)) != nil else {
        report(false, name, "cannot write the scratch key file")
        return
    }
    unsetenv("ANTHROPIC_API_KEY")
    defer {
        setenv("ANTHROPIC_API_KEY", "dummy", 1)
        try? FileManager.default.removeItem(at: url)
    }
    let fake = scriptRefusal(agents, "rejected-stored", status: 401, message: "API error 401: invalid x-api-key")
    let host = PanelHost()
    defer { host.close() }
    guard sendAndWait(host, "hi", until: { host.lines.contains("API error 401: invalid x-api-key") }) else {
        report(false, "\(name): the turn ran", "transcript \(host.lines)")
        return
    }
    let configure = fake.received.first { $0["type"] as? String == "configure" }
    report(configure?["api_key"] as? String == "sk-ant-probe-stored", "\(name): the session used the stored key")
    checkHeld(host, name, sentence: rejectedStoredSentence, button: true)
}

func forbiddenKey(_ agents: FakeAgents) {
    let name = "403"
    let error = "API error 403: this key may not use this model"
    let fake = scriptRefusal(agents, "forbidden", status: 403, message: error)
    let host = PanelHost()
    defer { host.close() }
    guard sendAndWait(host, "hi", until: { host.lines.contains(error) }) else {
        report(false, "\(name): the turn ran", "transcript \(host.lines)")
        return
    }
    let lines = host.lines
    let index = lines.firstIndex(of: error)
    report(index.map { $0 + 1 < lines.count && lines[$0 + 1] == forbiddenSentence } ?? false,
           "\(name): the guidance follows the red line", "transcript \(lines)")
    host.panel.view.layoutSubtreeIfNeeded()
    report(host.shows("assistant.input") && !host.shows("assistant.key"), "\(name): the input stays")
    let again = sendAndWait(host, "again") && fake.count("send") == 2
    report(again, "\(name): the next Send goes out", "received \(fake.receivedTypes)")
}
