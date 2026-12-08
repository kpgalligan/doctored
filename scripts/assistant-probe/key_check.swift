import AppKit

// `--suite key-check`: Chat Settings' Save checks a typed key through the built helper,
// which verify.py points at its loopback stub (DR_ASSISTANT_BASE_URL). The stub answers
// `GET /v1/models` by the key: accepted 200, rejected 401, forbidden 403, offline a closed
// connection. The cases run in this order, each on a fresh panel and sheet.

let rejectedRefusal = "Anthropic refused this key (API error 401: invalid x-api-key). Nothing was saved."
let forbiddenRefusal = "Anthropic refused this key (API error 403: this key may not use the Models API). "
    + "Nothing was saved."

func runKeyCheckSuite() {
    guard requireIsolatedKeyStore("key check"), let url = APIKeyStore.keyFileURL else { return }
    try? FileManager.default.removeItem(at: url)
    checkKey("sk-ant-probe-accepted", url: url, refusal: nil, line: "API key accepted and saved.")
    checkKey("sk-ant-probe-rejected", url: url, refusal: rejectedRefusal, line: nil)
    checkKey("sk-ant-probe-forbidden", url: url, refusal: forbiddenRefusal, line: nil)
    checkKey("sk-ant-probe-offline", url: url, refusal: nil, line: "API key saved. It could not be checked: API error")
    removeKey(url)
}

/// The key file's text, trimmed as the key store reads it; nil when there is none.
func storedKey(_ url: URL) -> String? {
    (try? String(contentsOf: url, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
}

/// Opens Chat Settings on a fresh panel; nil, with a FAIL line, when it does not open.
func openChatSettings(_ host: PanelHost, _ name: String) -> NSViewController? {
    host.perform("showChatSettings:")
    guard pump(5, { host.sheetOpen && host.sheet != nil }), let sheet = host.sheet else {
        report(false, "\(name): Chat Settings opens", "no sheet")
        return nil
    }
    return sheet
}

/// Types `key` and presses Save. A refused key leaves the sheet open with `refusal` and the
/// file as it was; any other outcome saves the key, closes the sheet and prints a meta line
/// starting `line`.
func checkKey(_ key: String, url: URL, refusal: String?, line: String?) {
    let name = "key check \(key)"
    let host = PanelHost()
    defer { host.close() }
    guard let sheet = openChatSettings(host, name) else { return }
    guard let field = descendant(sheet.view, "chat-settings.key") as? NSTextField else {
        report(false, "\(name): the sheet has its key field", "no chat-settings.key")
        return
    }
    let before = storedKey(url)
    field.stringValue = key
    _ = sheet.perform(NSSelectorFromString("saveClicked:"), with: nil)
    let status = { (descendant(sheet.view, "chat-settings.status") as? NSTextField)?.stringValue ?? "" }
    report(status() == "Checking…" && host.sheetOpen, "\(name): Save shows Checking…",
           "status \"\(status())\", sheet open \(host.sheetOpen)")
    pump(25) { !host.sheetOpen || (status() != "Checking…" && !status().isEmpty) }
    if let refusal {
        report(host.sheetOpen && status() == refusal && storedKey(url) == before,
               "\(name): refused, the sheet stays and nothing is saved",
               "sheet open \(host.sheetOpen), status \"\(status())\", file \(String(describing: storedKey(url)))")
        _ = sheet.perform(NSSelectorFromString("cancelClicked:"), with: nil)
    } else if let line {
        let printed = host.lines.contains { $0.hasPrefix(line) }
        report(!host.sheetOpen && storedKey(url) == key && printed, "\(name): saved, the sheet closes",
               "sheet open \(host.sheetOpen), status \"\(status())\", file \(String(describing: storedKey(url))), "
                   + "transcript \(host.lines)")
    }
}

/// Remove the stored key: no check runs, the file goes and the panel says so.
func removeKey(_ url: URL) {
    let name = "key check remove"
    let host = PanelHost()
    defer { host.close() }
    guard let sheet = openChatSettings(host, name) else { return }
    guard let remove = descendant(sheet.view, "chat-settings.remove") as? NSButton else {
        report(false, "\(name): the sheet has its remove box", "no chat-settings.remove")
        return
    }
    remove.state = .on
    _ = sheet.perform(NSSelectorFromString("saveClicked:"), with: nil)
    pump(5) { !host.sheetOpen }
    report(!host.sheetOpen && !FileManager.default.fileExists(atPath: url.path)
               && host.lines.contains("API key removed."),
           "\(name): removed without a check", "sheet open \(host.sheetOpen), transcript \(host.lines)")
}
