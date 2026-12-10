import AppKit

// "liquify options layout": Liquify's options column keeps its fitting height at the top of the
// preview at an editor-window content size of 1280 × 720 and 1280 × 800. The Tool, Size, Pressure
// and Density rows sit at most two row spacings apart, the grid and the column are their fitting
// heights, nothing in the column is ambiguous, the sheet stays inside `sheetRoom(in:)`, every
// control's identifier resolves, and the preview is taller in the taller window. The sheet is
// opened through the editor's own action and closed with its own Cancel.

/// A case's failed checks, collected so one run names every one of them (`sheet_chrome.swift`'s
/// `ChromeFindings`).
private final class LoFindings {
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

/// Sizes the editor window's content layout rect to `wanted`, kept off screen. A copy of
/// `color_range_sheet.swift`'s `crSizeWindow`, the master copy, without its `largerThan` form.
private func loSizeWindow(_ document: ImageDocument, _ wanted: NSSize, _ tag: String) throws -> NSWindow {
    guard let window = document.windowControllers.first?.window else {
        throw ProbeFailure(description: "\(tag) no editor window")
    }
    for _ in 0..<2 {
        let layout = window.contentLayoutRect.size
        let content = window.contentRect(forFrameRect: window.frame).size
        window.setContentSize(NSSize(width: content.width + wanted.width - layout.width,
                                     height: content.height + wanted.height - layout.height))
    }
    window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
    let layout = window.contentLayoutRect.size
    try require(abs(layout.width - wanted.width) <= 0.5 && abs(layout.height - wanted.height) <= 0.5,
                "\(tag) the editor window's content layout rect is \(layout), not \(wanted)")
    return window
}

/// Opens Liquify through the editor's action and answers the new sheet once its window shows
/// (`sheet_chrome.swift`'s `chromeOpen`).
private func loOpen(_ controller: EditorViewController, _ tag: String) throws -> LiquifySheetController {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    controller.showLiquify(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? LiquifySheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Liquify sheet") }
    return sheet
}

/// `view`'s bounds in its window's coordinates (origin bottom-left).
private func loFrame(_ view: NSView) -> CGRect { view.convert(view.bounds, to: nil) }

/// One size's checks; answers the three gaps and the preview's height.
private func loCheck(_ sheet: LiquifySheetController, _ window: NSWindow, _ size: String,
                     _ findings: LoFindings) throws -> (gaps: [CGFloat], preview: CGFloat) {
    let root = sheet.view
    let ids = ["liquify.tool", "liquify.size", "liquify.size.slider", "liquify.pressure",
               "liquify.pressure.slider", "liquify.density", "liquify.density.slider",
               "liquify.mesh", "liquify.mask", "liquify.undo", "liquify.restore", "liquify.fit",
               "liquify.actual", "liquify.status", "liquify.apply", "liquify.cancel"]
    for id in ids {
        do { _ = try uiControl(root, id: id, as: NSView.self) } catch {
            findings.check(false, "\(size): \(error)")
        }
    }
    let tool = loFrame(try uiControl(root, id: "liquify.tool", as: NSPopUpButton.self))
    var rows = [tool]
    for id in ["size", "pressure", "density"] {
        let slider = try uiControl(root, id: "liquify.\(id).slider", as: NSSlider.self)
        let field = try uiControl(root, id: "liquify.\(id)", as: NSTextField.self)
        rows.append(loFrame(slider).union(loFrame(field)))
    }
    guard let grid = uiViews(root, as: NSGridView.self).first else {
        throw ProbeFailure(description: "\(size): no grid")
    }
    guard let options = grid.superview as? NSStackView else {
        throw ProbeFailure(description: "\(size): the grid is not in a stack view")
    }
    guard let preview = sheet.canvasView.enclosingScrollView else {
        throw ProbeFailure(description: "\(size): the canvas has no scroll view")
    }
    let names = ["Tool", "Size", "Pressure", "Density"]
    var gaps: [CGFloat] = []
    for index in 1..<rows.count {
        let gap = rows[index - 1].minY - rows[index].maxY
        gaps.append(gap)
        findings.check(gap >= 0 && gap <= 2 * grid.rowSpacing,
                       "\(size): \(names[index - 1])→\(names[index]) gap is \(gap) pt (the "
                       + "\(names[index - 1]) row \(rows[index - 1]), the \(names[index]) row "
                       + "\(rows[index])), not 0…\(2 * grid.rowSpacing)")
    }
    findings.check(abs(grid.frame.height - grid.fittingSize.height) <= 1,
                   "\(size): the grid is \(grid.frame.height) pt tall, its fitting height "
                   + "\(grid.fittingSize.height)")
    findings.check(abs(options.frame.height - options.fittingSize.height) <= 1,
                   "\(size): the options column is \(options.frame.height) pt tall, its fitting "
                   + "height \(options.fittingSize.height)")
    let column = loFrame(options), scroll = loFrame(preview)
    findings.check(abs(column.maxY - scroll.maxY) <= 1,
                   "\(size): the options column's top is \(column.maxY), the preview's \(scroll.maxY)")
    let ambiguous = ([options, grid] + grid.subviews).filter {
        !$0.isHiddenOrHasHiddenAncestor && $0.hasAmbiguousLayout
    }
    findings.check(ambiguous.isEmpty, "\(size): \(ambiguous.count) views of the options column have "
                   + "an ambiguous layout: \(ambiguous.map { "\(type(of: $0))" })")
    let room = LiquifySheetController.sheetRoom(in: window)
    findings.check(root.frame.width <= room.width + 0.5 && root.frame.height <= room.height + 0.5,
                   "\(size): the sheet is \(root.frame.size), the room \(room)")
    findings.check(preview.frame.height >= LiquifySheetController.previewMinimum.height,
                   "\(size): the preview is \(preview.frame.height) pt tall, under "
                   + "\(LiquifySheetController.previewMinimum.height)")
    return (gaps, preview.frame.height)
}

func verifyLiquifyOptionsLayout() throws {
    let tag = "[liquify options layout]"
    let findings = LoFindings(tag)
    let document = try fixture()
    defer { document.close() }
    let controller = try editor(document)
    var previews: [CGFloat] = []
    var lines: [String] = []
    for wanted in [NSSize(width: 1280, height: 720), NSSize(width: 1280, height: 800)] {
        let size = "\(Int(wanted.width)) × \(Int(wanted.height))"
        let window = try loSizeWindow(document, wanted, tag)
        let sheet = try loOpen(controller, "\(tag) \(size)")
        sheet.view.layoutSubtreeIfNeeded()
        do {
            let (gaps, preview) = try loCheck(sheet, window, size, findings)
            previews.append(preview)
            lines.append("\(size): gaps \(gaps.map { "\($0)" }.joined(separator: ", ")) pt, "
                         + "preview \(preview) pt tall")
        } catch { findings.check(false, "\(size): \(error)") }
        let cancel = try uiControl(sheet.view, id: "liquify.cancel", as: NSButton.self)
        try uiSend(cancel, "\(tag) \(size) Cancel")
        try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied },
                      seconds: 20)
    }
    if previews.count == 2 {
        findings.check(previews[1] > previews[0], "the preview is \(previews[1]) pt tall at 1280 × 800, "
                       + "not taller than \(previews[0]) at 1280 × 720")
    }
    try findings.finish()
    print("PASS: liquify options layout — Tool, Size, Pressure and Density packed at the top of the "
          + "options column at its fitting height; \(lines.joined(separator: "; "))")
}
