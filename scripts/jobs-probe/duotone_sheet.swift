import AppKit

// "duotone ink columns": Image ▸ Mode ▸ Duotone…'s column headings. The sheet is presented on a
// fixture's editor with the Monotone default and no preview; its controls are found by
// identifier, so the case names no member made for it. The headings Name, L*, a* and b* stand over
// ink 1's fields at their x and width, in a row below Type and above the inks, and the ink rows
// still hide by Type's count while the heading row stays.

/// Each heading's identifier and the ink 1 field it stands over.
private let dtColumns = [("duotone-header-name", "duotone-ink1-name"),
                         ("duotone-header-l", "duotone-ink1-l"),
                         ("duotone-header-a", "duotone-ink1-a"),
                         ("duotone-header-b", "duotone-ink1-b")]

/// `view`'s alignment rect (what Auto Layout sizes and places) in window coordinates: a label's
/// frame reaches 2 pt past it on each side, a bezelled field's does not.
private func dtWindowRect(_ view: NSView) -> NSRect {
    let alignment = view.alignmentRect(forFrame: view.frame)
    return view.superview?.convert(alignment, to: nil) ?? alignment
}

/// The grid that holds `view`, walking up its superviews.
private func dtGrid(_ view: NSView) -> NSGridView? {
    var next = view.superview
    while let current = next {
        if let grid = current as? NSGridView { return grid }
        next = current.superview
    }
    return nil
}

/// Whether the grid row that holds `view`'s stack is hidden; nil when it is in no grid row.
private func dtRowHidden(_ view: NSView) -> Bool? {
    guard let stack = view.superview, let grid = dtGrid(view) else { return nil }
    return grid.cell(for: stack)?.row?.isHidden
}

func verifyDuotoneInkColumns() throws {
    let tag = "[duotone ink columns]"
    let findings = DialogFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let created = DuotoneSheetController(options: .monotoneBlack, refusal: { _ in nil },
                                         commit: { _ in }, preview: nil)
    let sheet = try dialogsPresent(controller, DuotoneSheetController.self, tag) {
        controller.presentAsSheet(created)
    }
    defer { if sheet.view.window?.isVisible == true { try? dialogsDismiss(sheet, tag) } }
    sheet.view.layoutSubtreeIfNeeded()
    let type = try uiControl(sheet.view, id: "duotone-type", as: NSPopUpButton.self)
    let typeRect = dtWindowRect(type)
    var headerStack: NSView?
    for (headerID, fieldID) in dtColumns {
        let field = try uiControl(sheet.view, id: fieldID, as: NSTextField.self)
        guard let header = try? uiControl(sheet.view, id: headerID, as: NSTextField.self) else {
            findings.check(false, "no heading \(headerID)")
            continue
        }
        headerStack = header.superview
        let got = dtWindowRect(header), want = dtWindowRect(field)
        findings.check(abs(got.minX - want.minX) <= 0.5 && abs(got.width - want.width) <= 0.5,
                       "\(headerID) spans \(got.minX)…\(got.maxX), \(fieldID) "
                       + "\(want.minX)…\(want.maxX)")
        findings.check(got.maxY <= typeRect.minY + 0.5,
                       "\(headerID) (top \(got.maxY)) is not below Type (bottom \(typeRect.minY))")
        findings.check(got.minY >= want.maxY - 0.5,
                       "\(headerID) (bottom \(got.minY)) is not above \(fieldID) (top \(want.maxY))")
    }

    // Type's count hides the ink rows past it; the heading row is never hidden.
    for (index, title) in [(0, "Monotone"), (1, "Duotone"), (3, "Quadtone")] {
        type.selectItem(at: index)
        try uiSend(type, "\(tag) Type \(title)")
        sheet.view.layoutSubtreeIfNeeded()
        for ink in 0..<4 {
            let name = try uiControl(sheet.view, id: "duotone-ink\(ink + 1)-name",
                                     as: NSTextField.self)
            let hidden = dtRowHidden(name)
            findings.check(hidden == (ink > index), "at \(title) ink \(ink + 1)'s row is "
                           + (hidden.map { $0 ? "hidden" : "shown" } ?? "in no grid row"))
        }
        if let headerStack, let grid = dtGrid(headerStack) {
            findings.check(grid.cell(for: headerStack)?.row?.isHidden == false,
                           "at \(title) the heading row is hidden")
        }
    }
    try dialogsDismiss(sheet, tag)
    try findings.finish()
    print("PASS: duotone ink columns — Name, L*, a* and b* head ink 1's fields at their x and "
        + "width, in a row below Type and above the inks; at Monotone, Duotone and Quadtone the ink "
        + "rows past the count hide and the heading row stays")
}
