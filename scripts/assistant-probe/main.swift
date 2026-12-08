import AppKit

// The Assistant panel's probe, run by verify.py as `--suite panel` or `--suite key-check`.
// Each case builds a fresh AssistantPanelViewController as the content of a titled window far
// off screen, ordered front without activating the app, and drives it through its own
// actions only: views by accessibility id, `sendClicked:`, `showChatSettings:` and the
// sheet's `saveClicked:`, key events sent straight to the message field's text view. The
// panel suite's helper is fake-agent.sh, which records each line the app writes and answers
// from the case's `on-<type>.jsonl` files beside it; the key-check suite's is the built
// doctored-agent against the runner's loopback stub. One PASS or FAIL line per check; the
// exit status is non-zero on any FAIL.

var failures = 0

func report(_ ok: Bool, _ name: String, _ detail: String = "") {
    if ok {
        print("PASS \(name)")
    } else {
        failures += 1
        print("FAIL \(name)" + (detail.isEmpty ? "" : ": \(detail)"))
    }
}

/// Runs the main run loop, delivering this app's own AppKit events (a sheet's end transition
/// needs them), until `condition` holds or `seconds` pass; the condition's last value.
@discardableResult
func pump(_ seconds: TimeInterval, _ condition: () -> Bool) -> Bool {
    let deadline = Date(timeIntervalSinceNow: seconds)
    while !condition() && Date() < deadline {
        if let event = NSApp.nextEvent(
            matching: .any, until: Date(timeIntervalSinceNow: 0.01), inMode: .default, dequeue: true)
        {
            NSApp.sendEvent(event)
        }
    }
    return condition()
}

/// The path with the home folder written `~`, for a FAIL line.
func shown(_ path: String) -> String {
    let home = NSHomeDirectory()
    return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
}

/// Whether the API key file lies inside DR_ASSISTANT_DIR, computed once from the paths alone
/// (no file is read). A case that opens Chat Settings, writes or removes the key file, or
/// unsets ANTHROPIC_API_KEY runs only when it does, so a build that ignores the variable
/// never reads or writes the person's own key.
let keyFilePath = APIKeyStore.keyFileURL?.standardizedFileURL.path ?? ""
let keyStoreIsolated: Bool = {
    guard let folder = ProcessInfo.processInfo.environment["DR_ASSISTANT_DIR"], !folder.isEmpty
    else { return false }
    let root = URL(fileURLWithPath: folder, isDirectory: true).standardizedFileURL.path
    return keyFilePath.hasPrefix(root + "/")
}()

/// False, with the case's FAIL line, when the key store is not the scratch one.
func requireIsolatedKeyStore(_ name: String) -> Bool {
    if keyStoreIsolated { return true }
    report(false, name, "the API key file \(shown(keyFilePath)) is not inside DR_ASSISTANT_DIR, "
        + "so the case would touch the person's key; not run")
    return false
}

func descendant(_ root: NSView, _ id: String) -> NSView? {
    if root.accessibilityIdentifier() == id { return root }
    for child in root.subviews {
        if let found = descendant(child, id) { return found }
    }
    return nil
}

/// One panel in its own off-screen window.
final class PanelHost {
    let panel = AssistantPanelViewController()
    let window: NSWindow

    init() {
        let frame = NSRect(x: 0, y: 0, width: 304, height: 560)
        window = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.title = "Doctored Assistant Probe"
        window.isReleasedWhenClosed = false
        window.contentViewController = panel
        window.setContentSize(frame.size)
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.orderFront(nil)
        panel.view.layoutSubtreeIfNeeded()
    }

    /// Closes any sheet, then the window; the panel's deinit closes its helper.
    func close() {
        if sheetOpen, let sheet = sheet { sheet.dismiss(nil) }
        pump(2) { !sheetOpen }
        window.orderOut(nil)
        window.contentViewController = nil
    }

    func find(_ id: String) -> NSView? { descendant(panel.view, id) }

    func perform(_ selector: String) {
        _ = panel.perform(NSSelectorFromString(selector), with: nil)
    }

    /// The sheet the panel presented last. Off screen the presenter's list keeps a sheet after
    /// it closes, so whether one is open is `sheetOpen`.
    var sheet: NSViewController? { panel.presentedViewControllers?.last }

    var sheetOpen: Bool { window.attachedSheet != nil }

    var transcript: NSTextView? {
        (find("assistant.transcript") as? NSScrollView)?.documentView as? NSTextView
    }

    var lines: [String] { (transcript?.string ?? "").components(separatedBy: "\n") }

    var sendTitle: String { (find("assistant.send") as? NSButton)?.title ?? "<no send button>" }

    /// The message field's text view; nil while it is still a one-line NSTextField.
    var inputTextView: NSTextView? { find("assistant.input") as? NSTextView }

    var inputText: String {
        if let text = inputTextView { return text.string }
        return (find("assistant.input") as? NSTextField)?.stringValue ?? ""
    }

    /// Replaces the field's text as typing would (a text view's edit goes through its
    /// change notifications).
    func setInput(_ text: String) {
        if let view = inputTextView {
            view.insertText(text, replacementRange: NSRange(location: 0, length: (view.string as NSString).length))
        } else {
            (find("assistant.input") as? NSTextField)?.stringValue = text
        }
    }

    /// Whether the view with `id` is on screen in the panel (present and not hidden).
    func shows(_ id: String) -> Bool {
        guard let view = find(id) else { return false }
        return !view.isHiddenOrHasHiddenAncestor
    }

    /// The frame of the view with `id` in the panel's coordinates.
    func frame(_ id: String) -> NSRect? {
        guard let view = find(id) else { return nil }
        return view.convert(view.bounds, to: panel.view)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
AutomationAlerts.installIfEnabled()

let suite = CommandLine.arguments.firstIndex(of: "--suite").flatMap { index in
    index + 1 < CommandLine.arguments.count ? CommandLine.arguments[index + 1] : nil
}
switch suite {
case "panel": runPanelSuite()
case "key-check": runKeyCheckSuite()
default:
    report(false, "arguments", "pass --suite panel or --suite key-check")
}

// Chat Settings' Save wrote this probe's own defaults domain (its Info.plist copy's id).
if let domain = Bundle.main.bundleIdentifier, domain.hasSuffix(".assistant-probe") {
    UserDefaults.standard.removePersistentDomain(forName: domain)
}
exit(failures == 0 ? 0 : 1)
