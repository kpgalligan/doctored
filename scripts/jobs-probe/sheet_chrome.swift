import AppKit

// "sheet window titles" and "sheet hugs content": a sheet built on the shared card names its
// window after the card's heading, and its content view is as tall as its content (its fitting
// height), not a fixed minimum with the slack left above the buttons. Every sheet is opened
// through the editor's own action and closed with its own Cancel.

/// A case's failed checks, collected so one run names every one of them.
private final class ChromeFindings {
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

/// The card's heading: its one 15 pt bold label.
private func chromeHeading(_ root: NSView) -> String? {
    let heading = DS.sans(15, weight: .bold)
    return uiViews(root, as: NSTextField.self)
        .first { !$0.isEditable && $0.font == heading }?.stringValue
}

/// Opens a sheet through `open` and answers the new `T` once its window shows.
private func chromeOpen<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                             _ row: String, _ open: () -> Void) throws -> T {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open()
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(row): no \(T.self)") }
    return sheet
}

private func chromeDismiss(_ sheet: NSViewController, _ row: String) throws {
    if let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) {
        try uiSend(cancel, "\(row) Cancel")
    } else { sheet.dismiss(nil) }
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied },
                  seconds: 20)
}

private func chromeMenuItem(_ op: AdjustmentLayerOp) throws -> NSMenuItem {
    guard let index = AdjustmentMenuOrder.newOps.firstIndex(of: op) else {
        throw ProbeFailure(description: "no menu tag for \(op.displayName)")
    }
    let item = NSMenuItem(title: op.displayName, action: nil, keyEquivalent: "")
    item.tag = index
    return item
}

/// "sheet window titles": Levels, a new Hue/Saturation layer, Gaussian Blur, a new Solid Color
/// fill layer and Liquify each title their sheet's window with the card's heading.
func verifySheetWindowTitles() throws {
    let findings = ChromeFindings("[sheet window titles]")
    let document = try fixture(width: 320, height: 240)
    defer { document.close() }
    let controller = try editor(document)
    let hueSaturation = try chromeMenuItem(.hueSaturation)
    let rows: [(String, String?, () throws -> NSViewController)] = [
        ("Levels", nil, {
            try chromeOpen(controller, LevelsAdjustmentEditor.self, "Levels") {
                controller.showLevels(nil)
            }
        }),
        ("New Hue/Saturation Layer", "New Hue/Saturation Layer", {
            try chromeOpen(controller, HueSaturationSheet.self, "New Hue/Saturation Layer") {
                controller.newAdjustmentLayerOp(hueSaturation)
            }
        }),
        ("Gaussian Blur", nil, {
            try chromeOpen(controller, SliderSheetController.self, "Gaussian Blur") {
                controller.showBlur(nil)
            }
        }),
        ("Solid Color fill layer", nil, {
            try chromeOpen(controller, FillLayerSheetController.self, "Solid Color fill layer") {
                controller.newSolidColorFillLayer(nil)
            }
        }),
        ("Liquify", nil, {
            try chromeOpen(controller, LiquifySheetController.self, "Liquify") {
                controller.showLiquify(nil)
            }
        }),
    ]
    var titled: [String] = []
    for (row, expected, open) in rows {
        do {
            let sheet = try open()
            let heading = chromeHeading(sheet.view)
            let title = sheet.view.window?.title
            if let expected {
                findings.check(heading == expected,
                               "\(row): the heading is \"\(heading ?? "none")\", not \"\(expected)\"")
            }
            findings.check(heading != nil && title == heading,
                           "\(row): the window title \"\(title ?? "no window")\" is not the "
                           + "heading \"\(heading ?? "none")\"")
            if let title { titled.append(title) }
            try chromeDismiss(sheet, row)
        } catch { findings.check(false, "\(row): \(error)") }
    }
    try findings.finish()
    print("PASS: sheet window titles — \(titled.map { "\"\($0)\"" }.joined(separator: ", "))")
}

/// "sheet hugs content": the Solid Color fill layer sheet and Feather are as tall as their
/// content (the fill sheet well under the old 240 pt floor), and Levels' content is its fitting
/// height inside the 668 pt fit target.
func verifySheetHugsContent() throws {
    let findings = ChromeFindings("[sheet hugs content]")
    let document = try fixture(width: 320, height: 240)
    defer { document.close() }
    let controller = try editor(document)
    _ = try select(document, side: 100)
    let rows: [(String, CGFloat?, CGFloat?, () throws -> NSViewController)] = [
        ("Solid Color fill layer", 240, nil, {
            try chromeOpen(controller, FillLayerSheetController.self, "Solid Color fill layer") {
                controller.newSolidColorFillLayer(nil)
            }
        }),
        ("Feather", nil, nil, {
            try chromeOpen(controller, FeatherSheetController.self, "Feather") {
                controller.featherSelection(nil)
            }
        }),
        ("Levels", nil, 668, {
            try chromeOpen(controller, LevelsAdjustmentEditor.self, "Levels") {
                controller.showLevels(nil)
            }
        }),
    ]
    var heights: [String] = []
    for (row, below, atMost, open) in rows {
        do {
            let sheet = try open()
            sheet.view.layoutSubtreeIfNeeded()
            let frame = sheet.view.frame.height
            let fitting = sheet.view.fittingSize.height
            findings.check(abs(frame - fitting) <= 1,
                           "\(row): the content is \(frame) pt tall, its fitting height \(fitting)")
            if let below {
                findings.check(frame < below, "\(row): the content is \(frame) pt, not under \(below)")
            }
            if let atMost {
                findings.check(frame <= atMost, "\(row): the content is \(frame) pt, over \(atMost)")
            }
            heights.append("\(row) \(Int(frame.rounded())) pt")
            try chromeDismiss(sheet, row)
        } catch { findings.check(false, "\(row): \(error)") }
    }
    try findings.finish()
    print("PASS: sheet hugs content — \(heights.joined(separator: ", ")), each its fitting height")
}
