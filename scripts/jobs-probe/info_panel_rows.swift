import AppKit

// "info pointer rows dim" and "info footnotes plain": the Info tab keeps its last pointer reading
// when the pointer leaves the image but draws the pointer rows dimmed until the next reading on
// the image, at 8 bits, at 16 bits and through the scoped (Active layer) readout; and its
// footnote, tooltips and clipping line say what they mean in the controls' own words at 8, 16
// and 32 bits, on an 8-bit Grayscale and on a Lab document, with the footnote under the readout.

private func storedValue(_ subject: Any, _ label: String) -> Any? {
    Mirror(reflecting: subject).children.first(where: { $0.label == label })?.value
}

/// A case's failed checks, collected so one run names every one of them.
private final class InfoRowFindings {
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

/// The rows that read the pixel under the pointer.
private let pointerRows: [InfoPanelViewController.Row] = [.position, .rgb, .hsb, .lab, .cmyk, .totalInk]

/// `document`'s editor with its Info tab shown and the panel's view loaded.
private func infoTab(_ document: ImageDocument) throws -> (EditorViewController, InfoPanelViewController) {
    let controller = try editor(document)
    controller.showInfo(nil)
    guard let panel = controller.infoPanel else { throw ProbeFailure(description: "Info panel") }
    _ = panel.view
    return (controller, panel)
}

private func infoFootnote(_ panel: InfoPanelViewController) throws -> NSTextField {
    guard let footnote = storedValue(panel, "footnote") as? NSTextField else {
        throw ProbeFailure(description: "Info panel footnote")
    }
    return footnote
}

private func infoSourcePopup(_ panel: InfoPanelViewController) throws -> NSPopUpButton {
    guard let popup = storedValue(panel, "sourcePopup") as? NSPopUpButton else {
        throw ProbeFailure(description: "Info panel source popup")
    }
    return popup
}

/// The pointer rows not drawn in `color`, by caption.
private func rowsNotIn(_ panel: InfoPanelViewController, _ color: NSColor) -> [String] {
    pointerRows.filter { panel.valueLabels[$0]?.textColor != color }.map(\.caption)
}

/// One pass of the dim rule over `controller`'s composite readout: on the image the rows read
/// strong, off it (nil, or a point past the right edge) they keep their values dimmed, and the
/// same pixel again restores them.
private func checkCompositeDim(_ label: String, _ controller: EditorViewController,
                               _ panel: InfoPanelViewController, _ findings: InfoRowFindings) {
    let position = { panel.valueLabels[.position]?.stringValue ?? "none" }
    controller.cursorMoved(to: CGPoint(x: 10.5, y: 10.5))
    findings.check(position() == "10, 10", "\(label): Position reads \(position()), not 10, 10")
    findings.check(rowsNotIn(panel, DS.textStrong).isEmpty,
                   "\(label): on the image \(rowsNotIn(panel, DS.textStrong)) are not strong")
    controller.cursorMoved(to: nil)
    findings.check(position() == "10, 10",
                   "\(label): after leaving, Position reads \(position()), not the kept 10, 10")
    findings.check(rowsNotIn(panel, DS.textFaint).isEmpty,
                   "\(label): after leaving, \(rowsNotIn(panel, DS.textFaint)) are not dimmed")
    findings.check(panel.valueLabels[.size]?.textColor == DS.textStrong,
                   "\(label): after leaving, the Size row is dimmed too")
    controller.cursorMoved(to: CGPoint(x: 10.5, y: 10.5))
    findings.check(rowsNotIn(panel, DS.textStrong).isEmpty,
                   "\(label): back on the same pixel, \(rowsNotIn(panel, DS.textStrong)) stay dimmed")
    controller.cursorMoved(to: CGPoint(x: 100, y: 10))
    findings.check(position() == "10, 10",
                   "\(label): past the right edge, Position reads \(position()), not the kept 10, 10")
    findings.check(rowsNotIn(panel, DS.textFaint).isEmpty,
                   "\(label): past the right edge, \(rowsNotIn(panel, DS.textFaint)) are not dimmed")
}

/// "info pointer rows dim": at 8 and 16 bits the pointer rows keep their last reading dimmed
/// once the pointer leaves the image and are restored by the next reading on it; through the
/// scoped (Active layer) readout an arriving report leaves them dimmed.
func verifyInfoPointerRowsDim() throws {
    let tag = "[info pointer rows dim]"
    let findings = InfoRowFindings(tag)
    let following = InfoPanelViewController.Row.allCases.filter(\.followsPointer)
    findings.check(following == [.position, .rgb, .hsb, .lab, .gray, .index, .cmyk, .totalInk],
                   "the rows that follow the pointer are \(following.map(\.caption))")

    let byte = try fixture(width: 64, height: 48)
    defer { byte.close() }
    let (byteEditor, bytePanel) = try infoTab(byte)
    checkCompositeDim("8-bit", byteEditor, bytePanel, findings)

    // The scoped readout: Active layer reads off the main thread.
    let popup = try infoSourcePopup(bytePanel)
    popup.selectItem(withTag: 1)
    if let action = popup.action { NSApp.sendAction(action, to: popup.target, from: popup) }
    try require(bytePanel.scopedCursorRequired, "\(tag) Active layer requires the scoped readout")
    byteEditor.cursorMoved(to: CGPoint(x: 20.5, y: 12.5))
    try pumpUntil({ bytePanel.valueLabels[.position]?.stringValue == "20, 12" }, seconds: 10)
    findings.check(rowsNotIn(bytePanel, DS.textStrong).isEmpty,
                   "8-bit scoped: on the image \(rowsNotIn(bytePanel, DS.textStrong)) are not strong")
    byteEditor.cursorMoved(to: nil)
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    findings.check(rowsNotIn(bytePanel, DS.textFaint).isEmpty,
                   "8-bit scoped: 0.3 s after leaving, \(rowsNotIn(bytePanel, DS.textFaint)) are "
                   + "not dimmed")
    byteEditor.cursorMoved(to: CGPoint(x: 20.5, y: 12.5))
    findings.check(rowsNotIn(bytePanel, DS.textStrong).isEmpty,
                   "8-bit scoped: back on the same pixel, \(rowsNotIn(bytePanel, DS.textStrong)) "
                   + "stay dimmed")

    let deep = try precisionFixture(width: 64, height: 48)
    defer { deep.close() }
    let (deepEditor, deepPanel) = try infoTab(deep)
    try pumpUntil({ deep.retainedPrecisionProjection != nil }, seconds: 10)
    checkCompositeDim("16-bit", deepEditor, deepPanel, findings)
    try findings.finish()
    print("PASS: \(tag) the pointer rows keep their reading dimmed off the image and are restored "
          + "by the next reading, at 8 and 16 bits and through the scoped readout")
}

/// The words no footnote may use.
private let footnoteJargon = [
    "chosen source", "selection coverage", "complete scope", "endpoints", "authoritative",
    "colour argument",
]

/// `panel`'s footnote after an `updateFootnote()`, with the jargon check made.
private func footnoteChecked(_ label: String, _ panel: InfoPanelViewController,
                             _ findings: InfoRowFindings) throws -> String {
    panel.updateFootnote()
    let text = try infoFootnote(panel).stringValue
    let jargon = footnoteJargon.filter { text.contains($0) }
    findings.check(jargon.isEmpty, "\(label): the footnote says \(jargon): \(text)")
    return text
}

/// "info footnotes plain": the 8-bit, 16-bit, 8-bit Grayscale, 32-bit and Lab footnotes name
/// the source pop-up, Weight by selection and the Clipped line in plain words; the selection
/// sentence shows only while Weight by selection is on; the footnote sits under the readout
/// grid; the two controls' tooltips say what they do; the clipping line's sample note is plain.
func verifyInfoFootnotesPlain() throws {
    let tag = "[info footnotes plain]"
    let findings = InfoRowFindings(tag)

    let byte = try fixture(width: 64, height: 48)
    defer { byte.close() }
    let (_, bytePanel) = try infoTab(byte)
    let byteText = try footnoteChecked("8-bit", bytePanel, findings)
    for phrase in ["source chosen above", "Weight by selection", "Clipped line counts every pixel"] {
        findings.check(byteText.contains(phrase), "8-bit: no \"\(phrase)\": \(byteText)")
    }
    let selectionSentence = "The histogram counts the selection only."
    bytePanel.setSelectionState(bounds: CGRect(x: 4, y: 4, width: 8, height: 8), area: 64)
    let weighted = try footnoteChecked("8-bit selection", bytePanel, findings)
    findings.check(weighted.contains(selectionSentence),
                   "8-bit, Weight by selection on: no selection sentence: \(weighted)")
    bytePanel.selectionWeightCheckbox.state = .off
    let unweighted = try footnoteChecked("8-bit selection off", bytePanel, findings)
    findings.check(!unweighted.contains(selectionSentence),
                   "8-bit, Weight by selection off: the selection sentence shows: \(unweighted)")
    bytePanel.selectionWeightCheckbox.state = .on
    bytePanel.setSelectionState(bounds: nil, area: nil)

    // The footnote follows the readout grid; the tooltips.
    let footnote = try infoFootnote(bytePanel)
    if let column = footnote.superview as? NSStackView,
       let grid = column.arrangedSubviews.firstIndex(where: { $0 is NSGridView }) {
        let next = column.arrangedSubviews.indices.contains(grid + 1)
            ? column.arrangedSubviews[grid + 1] : nil
        findings.check(next === footnote,
                       "the view after the readout grid is \(String(describing: next)), not the "
                       + "footnote")
    } else {
        findings.check(false, "the footnote is not in a column with the readout grid")
    }
    let checkboxTip = bytePanel.selectionWeightCheckbox.toolTip ?? ""
    findings.check(checkboxTip.contains("partly selected"),
                   "Weight by selection's tooltip: \(checkboxTip)")
    let popupTip = try infoSourcePopup(bytePanel).toolTip ?? ""
    findings.check(!popupTip.contains("gates"), "the source pop-up's tooltip: \(popupTip)")

    // The clipping line's sample note, from synthetic sampled bins, read before any scan lands.
    let values = [Double](repeating: 1, count: 1024)
    let suffixes = [(true, " · plot from 1 in 7 pixels"), (false, " · counts from 1 in 7 pixels")]
    for (complete, suffix) in suffixes {
        guard let bins = HistogramBins(values: values, total: 256, sampled: true, exactShadow: 1,
                                       exactHighlight: 1, completeEndpoints: complete) else {
            throw ProbeFailure(description: "\(tag) synthetic bins")
        }
        bytePanel.lastStride = 7
        bytePanel.binsArrived(bins)
        let line = bytePanel.clippingLabel.stringValue
        findings.check(line.hasSuffix(suffix)
                       && !line.contains("endpoints") && !line.contains("sampled"),
                       "the clipping line with complete endpoints \(complete): \(line)")
    }

    let deep = try precisionFixture(width: 64, height: 48)
    defer { deep.close() }
    let (_, deepPanel) = try infoTab(deep)
    let deepText = try footnoteChecked("16-bit", deepPanel, findings)
    findings.check(deepText.contains("number after the slash"), "16-bit: \(deepText)")

    let gray = try fixture(width: 64, height: 48)
    defer { gray.close() }
    let (_, grayPanel) = try infoTab(gray)
    _ = try agentOK("convert_mode", gray, ["mode": "gray"])
    try require(gray.doc?.isGray == true && gray.doc?.isFloat == false,
                "\(tag) the 8-bit fixture converted to Grayscale")
    let grayText = try footnoteChecked("8-bit Grayscale", grayPanel, findings)
    findings.check(grayText.contains("number after the slash") && !grayText.contains("16-bit"),
                   "8-bit Grayscale: \(grayText)")

    let float = try floatFixture()
    defer { float.close() }
    let (_, floatPanel) = try infoTab(float)
    let floatText = try footnoteChecked("32-bit", floatPanel, findings)
    for phrase in ["32-bit float", "linear values", "−12 to +6 stops"] {
        findings.check(floatText.contains(phrase), "32-bit: no \"\(phrase)\": \(floatText)")
    }

    let lab = try fixture(width: 64, height: 48)
    defer { lab.close() }
    let (_, labPanel) = try infoTab(lab)
    _ = try agentOK("convert_mode", lab, ["mode": "lab"])
    try require(lab.doc?.isLab == true, "\(tag) the 8-bit fixture converted to Lab")
    let labText = try footnoteChecked("Lab", labPanel, findings)
    findings.check(labText.contains("L* from 0 to 100"), "Lab: \(labText)")
    try findings.finish()
    print("PASS: \(tag) the footnotes, tooltips and clipping line say what they mean in plain "
          + "words at 8, 16 and 32 bits, in Grayscale and in Lab, under the readout grid")
}
