import AppKit

// The errors a Duotone document's handlers answer and present name Duotone, never "Grayscale
// document", while a Grayscale document's same calls keep naming Grayscale. Each call runs past
// the gate into its handler or the core: `convert_precision`'s mode check, `apply_image`'s plane
// argument and the core's Blend If refusal, over MCP and through Edit ▸ Paste Layer Style. Every
// expected fragment is a literal written here. No window is shown on screen and no event is
// synthesized.

/// "duotone handler wording": on Duotone 8, `convert_precision` mode rgba8, `apply_image`
/// `source_plane` red and `set_layer_style` with a Blend If range on the red channel each answer an
/// error naming Duotone and not "Grayscale document", and Paste Layer Style of that style
/// presents one; on Grayscale 8 each names "Grayscale document".
func verifyDuotoneHandlerWording() throws {
    let tag = "[duotone handler wording]"
    let style: [String: Any] = [
        "blend_if": ["channel": "red", "this_layer": [20, 40, 220, 240], "underlying": [0, 0, 255, 255]],
    ]
    let calls: [(String, [String: Any])] = [
        ("convert_precision", ["mode": "rgba8"]),
        ("apply_image", ["source_plane": "red"]),
        ("set_layer_style", ["layer": 0, "style": style]),
    ]
    let styleJSON = String(decoding: try JSONSerialization.data(withJSONObject: style), as: UTF8.self)
    guard let pasted = LayerStyle.decode(styleJSON), !pasted.isIdentity else {
        throw ProbeFailure(description: "\(tag) the red Blend If style does not decode")
    }
    let copied = EditorViewController.copiedLayerStyle
    defer { EditorViewController.copiedLayerStyle = copied }
    var failures: [String] = []
    for rowName in ["Duotone 8", "Grayscale 8"] {
        guard let row = colourModeRows().first(where: { $0.name == rowName }) else {
            throw ProbeFailure(description: "\(tag) no colour-mode row \(rowName)")
        }
        let (document, controller, _) = try openColourModeRow(row, tag: tag)
        defer { document.close() }
        let duotone = rowName.hasPrefix("Duotone")
        func check(_ text: String?, _ what: String) {
            print("\(tag) \(rowName) \(what): \(text ?? "no error")")
            guard let text else {
                failures.append("\(rowName) \(what) answered no error")
                return
            }
            if duotone, !text.contains("Duotone") || text.contains("Grayscale document") {
                failures.append("\(rowName) \(what) does not name Duotone alone: \(text)")
            }
            if !duotone, !text.contains("Grayscale document") {
                failures.append("\(rowName) \(what) does not name the Grayscale document: \(text)")
            }
        }
        for (tool, arguments) in calls {
            let reply = try agentCall(tool, document, arguments)
            check(reply.isError ? reply.text : nil, tool)
        }
        document.selectLayer(0)
        EditorViewController.copiedLayerStyle = pasted
        AutomationAlerts.reset()
        controller.pasteLayerStyle(nil)
        let presented = AutomationAlerts.recorded.last.map { "\($0.messageText) \($0.informativeText)" }
        check(presented, "Paste Layer Style")
        AutomationAlerts.reset()
    }
    if let first = failures.first {
        for line in failures { print("\(tag) FAILED: \(line)") }
        throw ProbeFailure(description: "\(tag) \(failures.count) failures, the first: \(first)")
    }
    print("PASS: duotone handler wording — on Duotone 8, convert_precision rgba8, apply_image "
        + "source_plane red, set_layer_style with a red Blend If and Paste Layer Style each name "
        + "Duotone and not the Grayscale document; on Grayscale 8 each names the Grayscale document")
}
