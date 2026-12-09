import AppKit

// "auto-align and auto-blend hints": Edit ▸ Auto-Align Layers… and Edit ▸ Auto-Blend Layers…
// open with one plain sentence, and every choice in them explains itself in a tooltip. Each
// controller's view is loaded on its own; no window is shown.

/// The sheet's hint: the one label that is neither its title nor a field label (ends in ":").
private func stackSheetHint(_ root: NSView, title: String, _ findings: DialogFindings) -> String {
    let labels = uiViews(root, as: NSTextField.self).filter {
        !$0.isEditable && $0.stringValue != title && !$0.stringValue.hasSuffix(":")
    }
    findings.check(labels.count == 1, "\(title): one hint label, not "
                   + "\(labels.map { "\"\($0.stringValue)\"" })")
    return labels.first?.stringValue ?? ""
}

/// One sentence: it ends in ".", holds no ". " before its end and no ";".
private func stackSheetOneSentence(_ hint: String, _ title: String, _ findings: DialogFindings) {
    findings.check(hint.hasSuffix(".") && !hint.dropLast().contains(". ") && !hint.contains(";"),
                   "\(title)'s hint is not one sentence: \"\(hint)\"")
}

/// `control`'s tooltip, noted when it has none.
private func stackSheetTip(_ control: NSView?, _ what: String, _ findings: DialogFindings)
    -> String
{
    let tip = control?.toolTip ?? ""
    findings.check(!tip.isEmpty, "\(what) has no tooltip")
    return tip
}

func verifyStackSheetHints() throws {
    let tag = "[auto-align and auto-blend hints]"
    let findings = DialogFindings(tag)
    var tips: [String] = []

    let align = AutoAlignSheetController(onApply: { _, _, _ in })
    let alignView = align.view
    let alignHint = stackSheetHint(alignView, title: AutoAlign.title, findings)
    stackSheetOneSentence(alignHint, AutoAlign.title, findings)
    findings.check(alignHint.contains("stays put") && alignHint.contains("canvas grows"),
                   "\(AutoAlign.title)'s hint does not say the bottom layer stays put and the "
                   + "canvas grows: \"\(alignHint)\"")
    for projection in AutoAlign.Registration.projections {
        let id = "auto-align-\(projection.projectionName)"
        tips.append(stackSheetTip(try? uiControl(alignView, id: id, as: NSButton.self), id,
                                  findings))
    }
    for id in ["auto-align-vignette", "auto-align-distortion"] {
        tips.append(stackSheetTip(try? uiControl(alignView, id: id, as: NSButton.self), id,
                                  findings))
    }

    let blend = AutoBlendSheetController(onApply: { _, _, _, _ in })
    let blendView = blend.view
    let blendHint = stackSheetHint(blendView, title: AutoBlend.title, findings)
    stackSheetOneSentence(blendHint, AutoBlend.title, findings)
    let popUp = try uiControl(blendView, id: "auto-blend-method", as: NSPopUpButton.self)
    for item in popUp.itemArray {
        let tip = item.toolTip ?? ""
        findings.check(!tip.isEmpty, "the Method item \"\(item.title)\" has no tooltip")
        tips.append(tip)
    }
    let chosen = stackSheetTip(popUp, "the Method pop-up", findings)
    findings.check(chosen == popUp.selectedItem?.toolTip,
                   "the Method pop-up's tooltip is not its chosen item's: \"\(chosen)\"")
    if let stack = popUp.itemArray.firstIndex(where: { $0.title == "Stack Images" }) {
        popUp.selectItem(at: stack)
        try uiSend(popUp, "\(tag) Method ▸ Stack Images")
        let now = popUp.toolTip ?? ""
        findings.check(!now.isEmpty && now == popUp.itemArray[stack].toolTip,
                       "after Stack Images the pop-up's tooltip is \"\(now)\", not its item's")
    } else {
        findings.check(false, "the Method pop-up has no Stack Images item")
    }
    for id in ["auto-blend-seamless", "auto-blend-align", "auto-blend-fill"] {
        tips.append(stackSheetTip(try? uiControl(blendView, id: id, as: NSButton.self), id,
                                  findings))
    }

    let joined = tips.joined(separator: " | ")
    for fact in ["the reference too", "onto a sphere", "ignore it", "within each layer's own frame",
                 "seam", "sharpest", "merged layer", "before they are compared",
                 "empty corners filled"] {
        findings.check(joined.contains(fact), "no tooltip says \"\(fact)\"")
    }
    print("INFO: auto-align and auto-blend hints: \"\(alignHint)\" / \"\(blendHint)\"; "
        + "\(tips.count) tooltips")
    try findings.finish()
    print("PASS: auto-align and auto-blend hints — each dialog opens with one sentence, "
        + "\(tips.count) choices carry tooltips holding every fact the old hints gave, and the "
        + "Method pop-up's tooltip follows its chosen item")
}
