import AppKit

// The colour modes' MCP refusals and the Channels footer: a CMYK document answers the window tools
// its menus enable and refuses in one or two sentences, never the whole capability list; no
// refusal on a Duotone document calls it Grayscale; every conversion remedy a Bitmap document
// names leads to a mode whose gate admits the call; and the Channels panel's footer counts the
// alpha and spot channels it names. Every expected sentence or fragment is a literal written here,
// not computed from the property under test. Each refusal is the gate's own answer
// (`DocumentPrecision.refusal`); no handler runs but the rows' conversions and three read-only
// calls that show a named mode and depth admit what the remedy points at. No window is shown on
// screen and no event is synthesized.

/// The pointer a CMYK refusal past the whole-tool sentence ends in.
private let cmykPointer = "get_precision lists what a CMYK document supports."

/// Bitmap's Grayscale form, today's sentence (`verify_focus_area.py` pins it too).
private let bitmapGrayForm = "select_focus_area is unavailable in a Bitmap document: Doctored offers it on "
    + "Grayscale and colour documents only; convert to Grayscale first."

/// Every registered MCP tool, sorted.
private func everyTool() -> [String] { AgentServer.handlers.keys.sorted() }

/// The gate's answer for one call on `document`.
private func gate(_ tool: String, _ arguments: [String: Any], _ document: ImageDocument) -> String? {
    DocumentPrecision.refusal(tool: tool, arguments: arguments, document: document)
}

/// The `colourModeRows()` row named `name`.
private func modeRow(_ name: String) throws -> ColourModeRow {
    guard let row = colourModeRows().first(where: { $0.name == name }) else {
        throw ProbeFailure(description: "no colour-mode row \(name)")
    }
    return row
}

/// A call as the failure lines show it.
private func described(_ tool: String, _ arguments: [String: Any]) -> String {
    arguments.isEmpty ? tool
        : tool + " " + arguments.keys.sorted().map { "\($0) \(arguments[$0] ?? "")" }.joined(separator: ", ")
}

/// Prints the first failures and throws with the count; nothing when `failures` is empty.
private func requireNone(_ failures: [String], _ tag: String) throws {
    guard !failures.isEmpty else { return }
    for line in failures.prefix(40) { print("\(tag) FAILED: \(line)") }
    throw ProbeFailure(description: "\(tag) \(failures.count) failures, the first: \(failures[0])")
}

/// "mode refusals cmyk": on a CMYK 8 document every tool under eight argument variants refuses
/// in under 400 characters without the whole capability list; a tool the mode does not offer
/// still says it "is unavailable in a CMYK document"; the narrowed refusals end in the pointer to
/// get_precision; the color-table and tone-map tools name Indexed Color at 8 Bits/Channel and 32
/// Bits/Channel (an Indexed and an RGB 32 document answer them); the eight window tools are
/// admitted, and Window ▸ Workspaces, New View and Match Zoom validate as on RGB; get_precision's
/// limitations keep the whole list.
func verifyCmykModeRefusals() throws {
    let tag = "[mode refusals cmyk]"
    let (document, controller, doc) = try openColourModeRow(try modeRow("CMYK 8"), tag: tag)
    defer { document.close() }
    let refusedOp = CmykAdjustFilter.adjustments.keys.sorted().first {
        !CmykDocument.allowsAdjustment($0, depth: 8, layer: true)
    }
    let refusedFilter = CmykAdjustFilter.filters.keys.sorted().first {
        !CmykAdjustFilter.allowsFilter($0, depth: 8)
    }
    let admittedFilter = CmykAdjustFilter.filters.keys.sorted().first {
        CmykAdjustFilter.allowsFilter($0, depth: 8)
    }
    guard let refusedOp, let refusedFilter, let admittedFilter else {
        throw ProbeFailure(description: "\(tag) no refused op, refused filter or admitted filter")
    }
    let variants: [[String: Any]] = [
        [:], ["target": "red"], ["target": "mask"], ["blend_mode": "Pass Through"],
        ["op": refusedOp], ["filter": refusedFilter], ["filter": admittedFilter, "target": "mask"],
        ["filter": "no_such_filter"],
    ]
    let answered = CmykDocument.tools.union(DocumentPrecision.documentFreeTools)
        .union(DocumentPrecision.everyModeTools).union(DuotoneDocument.tools)
    var failures: [String] = []
    var refusals = 0
    var longest = 0
    for tool in everyTool() {
        for arguments in variants {
            guard let refusal = gate(tool, arguments, document) else { continue }
            refusals += 1
            longest = max(longest, refusal.count)
            if refusal.count >= 400 {
                failures.append("\(described(tool, arguments)): \(refusal.count) characters")
            }
            if refusal.contains(CmykDocument.limitation) {
                failures.append("\(described(tool, arguments)) carries the whole capability list")
            }
        }
        if !answered.contains(tool) {
            let refusal = gate(tool, [:], document) ?? "admitted"
            if !refusal.contains("is unavailable in a CMYK document") {
                failures.append("\(tool) does not say it is unavailable in a CMYK document: \(refusal)")
            }
        }
    }
    let pointed: [(String, [String: Any])] = [
        ("get_evaluation", [:]), ("sponge_stroke", ["target": "mask"]),
        ("brush_stroke", ["target": "red"]), ("brush_stroke", ["blend_mode": "Pass Through"]),
        ("add_adjustment_layer", ["op": refusedOp]), ("apply_filter", ["filter": refusedFilter]),
        ("apply_filter", ["filter": admittedFilter, "target": "mask"]),
        ("apply_filter", ["filter": "no_such_filter"]),
    ]
    for (tool, arguments) in pointed {
        let refusal = gate(tool, arguments, document)
        print("\(tag) \(described(tool, arguments)): \(refusal ?? "admitted")")
        if refusal?.hasSuffix(cmykPointer) != true {
            failures.append("\(described(tool, arguments)) does not end in the get_precision pointer: "
                + (refusal.map { String($0.suffix(160)) } ?? "admitted"))
        }
    }
    for (tool, fragments) in [("get_color_table", ["Indexed Color", "8 Bits/Channel"]),
                              ("set_color_table", ["Indexed Color", "8 Bits/Channel"]),
                              ("get_tone_map", ["32 Bits/Channel"]), ("set_tone_map", ["32 Bits/Channel"])] {
        let refusal = gate(tool, [:], document) ?? "admitted"
        print("\(tag) \(tool): \(refusal)")
        if !fragments.allSatisfy({ refusal.contains($0) }) || refusal.contains("converts the document to RGB") {
            failures.append("\(tool) names neither \(fragments.joined(separator: " nor ")) as its remedy: "
                + String(refusal.prefix(200)))
        }
    }
    // The named modes answer those four: an Indexed Color document's table, a 32-bit tone map.
    let indexed = try openColourModeRow(try modeRow("Indexed"), tag: tag)
    defer { indexed.document.close() }
    let table = try agentCall("get_color_table", indexed.document, [:])
    if table.isError { failures.append("get_color_table refuses on Indexed Color: \(table.text)") }
    let float = try openColourModeRow(try modeRow("RGB 32"), tag: tag)
    defer { float.document.close() }
    let toneMap = try agentCall("get_tone_map", float.document, [:])
    if toneMap.isError { failures.append("get_tone_map refuses on RGB 32: \(toneMap.text)") }
    let windowTools = ["save_workspace", "restore_workspace", "open_second_view", "close_second_view",
                       "list_views", "match_views", "get_view", "set_view"]
    for tool in windowTools {
        if let refusal = gate(tool, [:], document) {
            failures.append("\(tool) refuses: \(String(refusal.prefix(160)))")
        }
    }
    let rgb = try openColourModeRow(try modeRow("RGB 8"), tag: tag)
    defer { rgb.document.close() }
    for selector in ["saveWorkspace:", "restoreWorkspace:", "newView:", "matchZoom:"] {
        let cmyk = uiValidates(controller, selector)
        let reference = uiValidates(rgb.controller, selector)
        print("\(tag) \(selector) validates \(cmyk) on CMYK, \(reference) on RGB")
        if cmyk != reference { failures.append("\(selector) validates \(cmyk) on CMYK, \(reference) on RGB") }
    }
    if !uiValidates(controller, "saveWorkspace:") { failures.append("Save Workspace… is disabled on CMYK") }
    if CmykDocument.support(doc)["limitations"] as? String != CmykDocument.limitation {
        failures.append("get_precision's limitations are not the whole capability list")
    }
    try requireNone(failures, tag)
    print("PASS: mode refusals cmyk — \(refusals) refusals over \(everyTool().count) tools and "
        + "\(variants.count) argument variants, the longest \(longest) characters, none carrying the "
        + "capability list; the narrowed ones point at get_precision; the color-table and tone-map "
        + "tools name Indexed Color and 32 Bits/Channel; the eight window tools are admitted and the "
        + "Workspace, New View and Match Zoom items validate as on RGB")
}

/// "mode refusals duotone": on a Duotone 8 document no refusal of any tool under eight argument
/// variants says "Grayscale document" or "Grayscale layer"; eight of them name Duotone, and so
/// does the blend-mode limitation; a Grayscale document's evaluation refusal still names
/// Grayscale.
func verifyDuotoneModeRefusals() throws {
    let tag = "[mode refusals duotone]"
    let (document, _, doc) = try openColourModeRow(try modeRow("Duotone 8"), tag: tag)
    defer { document.close() }
    let ink: [Int] = [0, 0, 0, 100]
    let variants: [[String: Any]] = [
        [:], ["target": "red"], ["blend_mode": "Hue"], ["channel": "red"],
        ["source": "scalar", "target": "gray"], ["ink": ink], ["filter": "vibrance"], ["op": "vibrance"],
    ]
    var failures: [String] = []
    var refusals = 0
    for tool in everyTool() {
        for arguments in variants {
            guard let refusal = gate(tool, arguments, document) else { continue }
            refusals += 1
            if refusal.contains("Grayscale document") || refusal.contains("Grayscale layer") {
                failures.append("\(described(tool, arguments)): \(String(refusal.prefix(200)))")
            }
        }
    }
    let named: [(String, [String: Any])] = [
        ("get_evaluation", [:]), ("red_eye", [:]), ("add_text", [:]), ("brush_stroke", ["target": "red"]),
        ("set_layer_properties", ["blend_mode": "Hue"]), ("fill", ["ink": ink]),
        ("render", ["channel": "red"]), ("histogram", ["source": "scalar", "target": "gray"]),
    ]
    for (tool, arguments) in named {
        let refusal = gate(tool, arguments, document)
        print("\(tag) \(described(tool, arguments)): \(refusal.map { String($0.prefix(160)) } ?? "admitted")")
        if refusal?.contains("Duotone") != true {
            failures.append("\(described(tool, arguments)) does not name Duotone: \(refusal ?? "admitted")")
        }
    }
    let blending = NativeLayerBlending.limitation(for: doc)
    if !blending.contains("Duotone") { failures.append("the blend-mode limitation reads \(blending)") }
    let gray = try openColourModeRow(try modeRow("Grayscale 8"), tag: tag)
    defer { gray.document.close() }
    let control = gate("get_evaluation", [:], gray.document) ?? "admitted"
    if !control.contains("Grayscale document") {
        failures.append("the Grayscale control no longer names Grayscale: \(control)")
    }
    try requireNone(failures, tag)
    print("PASS: mode refusals duotone — \(refusals) refusals over \(everyTool().count) tools and "
        + "\(variants.count) argument variants, none calling the document Grayscale; eight name "
        + "Duotone, as does the blend-mode limitation; a Grayscale document's still names Grayscale")
}

/// "mode refusals bitmap": every remedy a Bitmap document's refusal names, under three argument
/// variants, leads to a document whose gate admits the same call: "convert to Grayscale first" a
/// Grayscale 8 one, "then to RGB Color" RGB 8, "then to Duotone" Duotone 8, "then to Indexed
/// Color" Indexed, "then to 32 Bits/Channel" Grayscale 32; red_eye, add_text and a WebP save name
/// RGB Color, get_duotone Duotone, get_color_table Indexed Color, the tone-map tools 32
/// Bits/Channel (a Grayscale 32 document answers get_tone_map), and select_focus_area keeps the
/// Grayscale form.
func verifyBitmapModeRefusals() throws {
    let tag = "[mode refusals bitmap]"
    let bitmap = try openColourModeRow(try modeRow("Bitmap"), tag: tag)
    defer { bitmap.document.close() }
    var oracles: [(fragment: String, row: String, document: ImageDocument)] = []
    defer { for oracle in oracles { oracle.document.close() } }
    for (fragment, row) in [("convert to Grayscale first", "Grayscale 8"), ("then to RGB Color", "RGB 8"),
                            ("then to Duotone", "Duotone 8"), ("then to Indexed Color", "Indexed"),
                            ("then to 32 Bits/Channel", "Grayscale 32")] {
        oracles.append((fragment, row, try openColourModeRow(try modeRow(row), tag: tag).document))
    }
    let variants: [[String: Any]] = [[:], ["filter": "lens_blur"], ["format": "webp"]]
    var failures: [String] = []
    var remedies = 0
    for tool in everyTool() {
        for arguments in variants {
            guard let refusal = gate(tool, arguments, bitmap.document) else { continue }
            for oracle in oracles where refusal.contains(oracle.fragment) {
                remedies += 1
                if let again = gate(tool, arguments, oracle.document) {
                    failures.append("\(described(tool, arguments)) says \"\(oracle.fragment)\", but "
                        + "\(oracle.row) refuses it too: \(String(again.prefix(160)))")
                }
            }
        }
    }
    let pinned: [(String, [String: Any], String)] = [
        ("red_eye", [:], "then to RGB Color"), ("add_text", [:], "then to RGB Color"),
        ("save_copy", ["format": "webp"], "then to RGB Color"), ("get_duotone", [:], "then to Duotone"),
        ("get_color_table", [:], "then to Indexed Color"), ("get_tone_map", [:], "then to 32 Bits/Channel"),
        ("set_tone_map", [:], "then to 32 Bits/Channel"),
    ]
    for (tool, arguments, fragment) in pinned {
        let refusal = gate(tool, arguments, bitmap.document) ?? "admitted"
        print("\(tag) \(described(tool, arguments)): \(refusal)")
        if !refusal.contains(fragment) {
            failures.append("\(described(tool, arguments)) does not say \"\(fragment)\": \(refusal)")
        }
        if tool.hasSuffix("tone_map"), refusal.contains("convert to Grayscale first") {
            failures.append("\(tool) still says \"convert to Grayscale first\"")
        }
    }
    let focus = gate("select_focus_area", [:], bitmap.document) ?? "admitted"
    if focus != bitmapGrayForm { failures.append("select_focus_area reads \(focus)") }
    if let gray32 = oracles.first(where: { $0.row == "Grayscale 32" }) {
        let toneMap = try agentCall("get_tone_map", gray32.document, [:])
        if toneMap.isError { failures.append("get_tone_map refuses on Grayscale 32: \(toneMap.text)") }
    }
    try requireNone(failures, tag)
    print("PASS: mode refusals bitmap — \(remedies) remedies over \(everyTool().count) tools and "
        + "\(variants.count) argument variants each name a mode whose gate admits the call; red_eye, "
        + "add_text and a WebP save name RGB Color, get_duotone Duotone, get_color_table Indexed Color, "
        + "the tone-map tools 32 Bits/Channel, and select_focus_area keeps the Grayscale form")
}

/// "channels footer": the Channels panel's footer (`channelCountLabel`, read by `Mirror`) is
/// hidden with no extra channel, reads "1 alpha channel" and "2 alpha channels" as alpha channels
/// are added, "3 extra channels" once a spot channel joins them, "1 extra channel" on a document
/// holding one spot channel alone, and is hidden on a CMYK document's ink rows.
func verifyChannelsFooter() throws {
    let tag = "[channels footer]"
    var failures: [String] = []
    func check(_ controller: EditorViewController, _ text: String, hidden: Bool, _ step: String) throws {
        guard let panel = controller.channelsPanel else {
            throw ProbeFailure(description: "\(tag) \(step): no Channels panel")
        }
        _ = panel.view
        panel.reload()
        guard let label = Mirror(reflecting: panel).children
            .first(where: { $0.label == "channelCountLabel" })?.value as? NSTextField else {
            throw ProbeFailure(description: "\(tag) \(step): no channelCountLabel")
        }
        print("\(tag) \(step): \"\(label.stringValue)\"\(label.isHidden ? ", hidden" : "")")
        if label.stringValue != text || label.isHidden != hidden {
            failures.append("\(step) reads \"\(label.stringValue)\"\(label.isHidden ? ", hidden" : ""), "
                + "not \"\(text)\"\(hidden ? ", hidden" : "")")
        }
    }
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    try check(controller, "", hidden: true, "no extra channel")
    _ = try agentOK("add_channel", document, [:])
    try check(controller, "1 alpha channel", hidden: false, "one alpha channel")
    _ = try agentOK("add_channel", document, [:])
    try check(controller, "2 alpha channels", hidden: false, "two alpha channels")
    _ = try agentOK("add_spot_channel", document, [:])
    try check(controller, "3 extra channels", hidden: false, "two alpha channels and a spot channel")
    let spotOnly = try fixture(width: 64, height: 48)
    defer { spotOnly.close() }
    let spotController = try editor(spotOnly)
    _ = try agentOK("add_spot_channel", spotOnly, [:])
    try check(spotController, "1 extra channel", hidden: false, "one spot channel")
    let cmyk = try openColourModeRow(try modeRow("CMYK 8"), tag: tag)
    defer { cmyk.document.close() }
    try check(cmyk.controller, "", hidden: true, "CMYK with no extra channel")
    try requireNone(failures, tag)
    print("PASS: channels footer — hidden with no extra channel, \"1 alpha channel\", \"2 alpha "
        + "channels\", \"3 extra channels\" with a spot channel among them, \"1 extra channel\" for a "
        + "spot channel alone, hidden on CMYK's ink rows")
}
