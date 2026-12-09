import AppKit

// "image size message fits": Image ▸ Image Size…'s result line under a refused size. The case
// opens the sheet through `resizeImage` on a 64 × 48 fixture, finds every control by identifier
// and types as an edit does, so it names no member made for it. Each refusal names the axis and
// its bound or the 100 MP cap, in the warning colour, with the same tooltip, Apply disabled and the
// line whole inside the card; a valid size reads "Result size: W × H px" again.

/// Types `text` into `field` as an edit does: the text, then the change notification.
private func isType(_ field: NSTextField, _ text: String) {
    field.stringValue = text
    NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: field)
}

func verifyImageSizeMessageFits() throws {
    let tag = "[image size message fits]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = try dialogsPresent(controller, ImageSizeSheetController.self, tag) {
        controller.resizeImage(nil)
    }
    defer { if sheet.view.window?.isVisible == true { try? dialogsDismiss(sheet, tag) } }
    sheet.view.layoutSubtreeIfNeeded()
    let width = try uiControl(sheet.view, id: "image-size-width", as: NSTextField.self)
    let height = try uiControl(sheet.view, id: "image-size-height", as: NSTextField.self)
    let lock = try uiControl(sheet.view, id: "image-size-lock", as: NSButton.self)
    let line = try uiControl(sheet.view, id: "image-size-result", as: NSTextField.self)
    let apply = try uiControl(sheet.view, id: "image-size-apply", as: NSButton.self)

    /// `text` in `field` is refused with `message`, whole inside the card.
    func refused(_ field: NSTextField, _ text: String, _ message: String, _ step: String) {
        isType(field, text)
        sheet.view.layoutSubtreeIfNeeded()
        findings.check(line.stringValue == message, "\(step): the line reads \"\(line.stringValue)\"")
        findings.check(line.toolTip == line.stringValue,
                       "\(step): the line's tooltip is \(String(describing: line.toolTip))")
        findings.check(line.textColor == DS.warningText,
                       "\(step): the line is \(String(describing: line.textColor)), not the warning colour")
        findings.check(!apply.isEnabled, "\(step): Apply is enabled")
        findings.check(line.intrinsicContentSize.width <= line.frame.width,
                       "\(step): the line needs \(line.intrinsicContentSize.width) pt and has "
                       + "\(line.frame.width)")
        let right = line.convert(line.bounds, to: sheet.view).maxX
        findings.check(right <= sheet.view.bounds.width - sheetInset,
                       "\(step): the line ends at \(right) pt in a \(sheet.view.bounds.width) pt card")
    }
    /// `text` in `field` is accepted, the line reading `result`.
    func accepted(_ field: NSTextField, _ text: String, _ result: String, _ step: String) {
        isType(field, text)
        sheet.view.layoutSubtreeIfNeeded()
        findings.check(line.stringValue == result, "\(step): the line reads \"\(line.stringValue)\"")
        findings.check(line.textColor == DS.textMuted, "\(step): the line is not muted")
        findings.check(apply.isEnabled, "\(step): Apply is disabled")
    }

    try require(lock.state == .on, "\(tag) the sheet opens with Lock aspect ratio on")
    refused(width, "30000", "New width must be 1 to 20,000 px", "lock on, width 30000")
    accepted(width, "64", "Result size: 64 × 48 px", "lock on, width 64")
    refused(width, "12000", "New size must be at most 100 MP", "lock on, width 12000")
    accepted(width, "64", "Result size: 64 × 48 px", "lock on, width 64 again")
    lock.state = .off
    refused(height, "25000", "New height must be 1 to 20,000 px", "lock off, height 25000")
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: image size message fits — a width past 20,000 px, a size past 100 MP and a height "
        + "past 20,000 px each say so in one short line in the warning colour, with the same "
        + "tooltip, Apply disabled and the line whole inside the card; a valid size reads "
        + "\"Result size: 64 × 48 px\" with Apply enabled")
}
