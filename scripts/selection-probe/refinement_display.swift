import AppKit

// "refinement display": Select and Mask's preview as it is laid out. In a 1280 x 720 pt editor
// window the sheet's content stays inside the 668 pt fit target with a preview larger than
// 560 x 380 pt, and a 1600 x 1000 pt window gives a larger preview; Fit shows no scroller and 100 %
// both; the zoom readout is the rounded percentage after Fit and after a magnification set
// straight on the scroll view, with and without a live magnify's end. The sheet is opened through
// the editor's own action, the preview found as the inspection view's scroll view and the readout
// by reflection, so the file names no product API made for it. Every failed check is collected,
// so one run names them all.

/// A run's failed checks, collected so one run names every one of them, and the figures it
/// measured, for the PASS line.
private final class RefinementDisplayFindings {
    private var failures: [String] = []
    private(set) var figures: [String] = []

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func note(_ figure: String) { figures.append(figure) }

    func finish() throws {
        guard failures.isEmpty else { throw ProbeFailure(description: failures.joined(separator: " ;; ")) }
    }
}

/// `object`'s stored property `label`, by reflection, an Optional unwrapped.
private func refinementDisplayMember<T>(_ object: Any, _ label: String, as type: T.Type) -> T? {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == label })?.value
    else { return nil }
    let mirror = Mirror(reflecting: value)
    if mirror.displayStyle == .optional { return mirror.children.first?.value as? T }
    return value as? T
}

/// Select and Mask opened by `refineSelection(_:)` with the editor window's content at `size`.
private func refinementDisplaySheet(_ controller: EditorViewController,
                                    content size: NSSize) throws -> RefineSelectionSheetController {
    guard let window = controller.view.window else {
        throw ProbeFailure(description: "Refinement display: the editor has no window")
    }
    try pumpUntil({ window.attachedSheet == nil }, message: "the previous sheet to detach")
    window.setContentSize(size)
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    controller.refineSelection(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? RefineSelectionSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window != nil }, message: "Select and Mask presentation")
    guard let sheet = opened() else { throw ProbeFailure(description: "Refinement display: no Select and Mask sheet") }
    sheet.view.window?.animationBehavior = .none
    sheet.view.window?.layoutIfNeeded()
    return sheet
}

private func refinementDisplayScroll(_ sheet: RefineSelectionSheetController) throws -> NSScrollView {
    guard let scroll = sheet.inspection.enclosingScrollView else {
        throw ProbeFailure(description: "The Select and Mask preview is not in a scroll view")
    }
    return scroll
}

private func refinementDisplayClose(_ sheet: RefineSelectionSheetController,
                                    _ controller: EditorViewController) throws {
    sheet.cancelClicked(nil)
    try pumpUntil({ SelectionWorkBudget.scratchBytes == 0 && controller.view.window?.attachedSheet == nil },
                  message: "the Select and Mask reservation to release and the sheet to detach")
}

func verifyRefinementDisplay() throws {
    let findings = RefinementDisplayFindings()
    let width = 1400, height = 990
    let document = try fixture(width: width, height: height)
    defer { document.close() }
    document.setCanvasSelection(CanvasSelection(shape: .rect(CGRect(x: 300, y: 200, width: 600, height: 500)),
                                                canvasWidth: width, canvasHeight: height))
    let controller = try editor(document)

    let sheet = try refinementDisplaySheet(controller, content: NSSize(width: 1280, height: 720))
    let scroll = try refinementDisplayScroll(sheet)
    let small = scroll.frame.size, fitting = sheet.view.fittingSize.height
    findings.note("1280 x 720 pt window: preview \(small.width) x \(small.height) pt, content \(fitting) pt tall")
    findings.check(fitting <= 668,
                   "In a 1280 x 720 pt window the sheet's content is \(fitting) pt tall, past the 668 pt fit target")
    findings.check(small.width > 560 && small.height > 380,
                   "In a 1280 x 720 pt window the preview is \(small.width) x \(small.height) pt, not larger than 560 x 380")

    scroll.scrollerStyle = .legacy
    sheet.fitClicked(nil)
    scroll.tile()
    let frame = scroll.frame.size, fit = scroll.contentSize
    findings.check(abs(fit.width - frame.width) <= 0.5 && abs(fit.height - frame.height) <= 0.5,
                   "At Fit the preview keeps a scroller: content \(fit.width) x \(fit.height) pt in a \(frame.width) x \(frame.height) pt frame")
    guard let label = refinementDisplayMember(sheet, "zoomLabel", as: NSTextField.self) else {
        throw ProbeFailure(description: "The Select and Mask zoom readout is not found")
    }
    let fitted = scroll.magnification
    findings.check(label.stringValue == "\(Int((fitted * 100).rounded()))%",
                   "At Fit (\(fitted)x) the readout says \(label.stringValue), not the rounded percentage")
    sheet.actualClicked(nil)
    scroll.tile()
    let actual = scroll.contentSize
    findings.check(actual.width < frame.width - 0.5 && actual.height < frame.height - 0.5,
                   "At 100 % the preview lacks a scroller: content \(actual.width) x \(actual.height) pt in a \(frame.width) x \(frame.height) pt frame")
    scroll.magnification = 0.369
    NotificationCenter.default.post(name: NSScrollView.didEndLiveMagnifyNotification, object: scroll)
    findings.check(label.stringValue == "37%",
                   "At 0.369x set on the scroll view with a live magnify's end the readout says \(label.stringValue), not 37%")
    scroll.magnification = 1.5
    findings.check(label.stringValue == "150%",
                   "At 1.5x set on the scroll view the readout says \(label.stringValue), not 150%")
    try refinementDisplayClose(sheet, controller)

    let large = try refinementDisplaySheet(controller, content: NSSize(width: 1600, height: 1000))
    let larger = try refinementDisplayScroll(large).frame.size
    findings.note("1600 x 1000 pt window: preview \(larger.width) x \(larger.height) pt")
    findings.check(larger.width > small.width && larger.height > small.height,
                   "In a 1600 x 1000 pt window the preview is \(larger.width) x \(larger.height) pt, not larger than the 1280 x 720 pt window's \(small.width) x \(small.height)")
    try refinementDisplayClose(large, controller)
    try findings.finish()
    print("PASS: Select and Mask display: the sheet fits a 1280 x 720 pt window with a preview sized from it and larger in a larger window, no scroller at Fit and both at 100 %, and a rounded readout that follows the magnification (\(findings.figures.joined(separator: "; ")))")
}
