import AppKit

// "contact sheet titles": File ▸ Contact Sheet…'s document output opens under "<the
// document's base name> Contact Sheet" (a sheet of a sheet too, so it never repeats its
// source's title), and MCP `contact_sheet_from_sources` under "Contact Sheet".

func verifyContactSheetTitles() throws {
    let tag = "[contact sheet titles]"
    let document = try fixture(width: 160, height: 120)
    var opened: [ImageDocument] = []
    defer {
        for made in opened { made.close() }
        document.close()
    }
    let base = ExportNaming.baseName(of: document)
    let first = try document.contactSheet(items: .all, layout: .defaults, output: .document)
    guard let sheet = first.document else {
        throw ProbeFailure(description: "\(tag) the document output opened no document")
    }
    opened.append(sheet)
    let title = sheet.displayName ?? ""
    try require(title == "\(base) Contact Sheet",
                "\(tag) a sheet of \"\(base)\" is titled \"\(base) Contact Sheet\": \"\(title)\"")

    let second = try sheet.contactSheet(items: .all, layout: .defaults, output: .document)
    guard let again = second.document else {
        throw ProbeFailure(description: "\(tag) the sheet's own sheet opened no document")
    }
    opened.append(again)
    let sheetBase = ExportNaming.baseName(of: sheet)
    let againTitle = again.displayName ?? ""
    try require(againTitle == "\(sheetBase) Contact Sheet" && againTitle != title,
                "\(tag) a sheet of the sheet is titled \"\(sheetBase) Contact Sheet\", not its "
                + "source's title: \"\(againTitle)\"")

    let before = NSDocumentController.shared.documents
    let arguments: [String: Any] = [
        "documents": [AgentServer.shared.documentID(for: document)],
        "output": ["kind": "document"],
    ]
    let encoded = try JSONSerialization.data(withJSONObject: arguments)
    let raw = AgentServer.shared.execute(tool: "contact_sheet_from_sources",
                                         argumentsJSON: String(decoding: encoded, as: UTF8.self))
    opened += uiNewDocuments(since: before)
    guard let reply = try JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [String: Any],
          reply["isError"] as? Bool != true,
          let content = reply["content"] as? [[String: Any]],
          let text = content.first(where: { $0["type"] as? String == "text" })?["text"] as? String,
          let result = try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any]
    else {
        throw ProbeFailure(description: "\(tag) contact_sheet_from_sources failed: \(raw)")
    }
    let sources = (result["document"] as? [String: Any])?["title"] as? String ?? ""
    try require(sources == "Contact Sheet",
                "\(tag) contact_sheet_from_sources titles its sheet \"Contact Sheet\": "
                + "\"\(sources)\"")
    print("PASS: contact sheet titles — \"\(title)\", its own sheet \"\(againTitle)\", and "
        + "\"\(sources)\" from contact_sheet_from_sources")
}
