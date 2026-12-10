import AppKit
import ObjectiveC

// A Duotone PSD's open notice (PSDImport.swift, PSDReportView.swift), its report and its progress
// title name a Duotone document and never a Grayscale one, while a Grayscale PSD's keep their
// Grayscale words. Photoshop's own Tritone `duotone3-curves.psd` and Grayscale `layers8.psd` are
// opened through `ImageDocument.openPSD(at:)` with `NSAlert.runModal` intercepted to answer Cancel
// (psd_notice_disclosure.swift's template); the case reads the report text with the general
// limitations closed and then open.

/// Every view under `view`, `view` first.
private func duotoneNoticeViews(_ view: NSView) -> [NSView] {
    [view] + view.subviews.flatMap(duotoneNoticeViews)
}

/// The notice's report text for `url`, with the general limitations closed and then open.
private func duotoneNoticeTexts(_ url: URL, _ tag: String) throws -> (closed: String, open: String) {
    guard let method = class_getInstanceMethod(NSAlert.self, #selector(NSAlert.runModal)) else {
        throw ProbeFailure(description: "\(tag) alert interception unavailable")
    }
    let previous = PSDImportRequest.mode
    var accessory: NSView?
    let interceptor: @convention(block) (AnyObject) -> Int = { object in
        guard let alert = object as? NSAlert else { return NSApplication.ModalResponse.abort.rawValue }
        accessory = alert.accessoryView
        let index = alert.buttons.firstIndex { $0.title == "Cancel" } ?? alert.buttons.count - 1
        return NSApplication.ModalResponse.alertFirstButtonReturn.rawValue + index
    }
    let replacement = imp_implementationWithBlock(interceptor)
    let original = method_setImplementation(method, replacement)
    defer {
        method_setImplementation(method, original)
        imp_removeBlock(replacement)
        PSDImportRequest.mode = previous
    }
    PSDImportRequest.mode = .ask
    do {
        _ = try ImageDocument.openPSD(at: url)
        throw ProbeFailure(description: "\(tag) Cancel opened \(url.lastPathComponent)")
    } catch let error as CocoaError where error.code == .userCancelled {}
    guard let view = accessory else {
        throw ProbeFailure(description: "\(tag) no accessory view for \(url.lastPathComponent)")
    }
    let views = duotoneNoticeViews(view)
    guard let text = views.compactMap({ $0 as? NSTextView })
        .first(where: { $0.enclosingScrollView?.accessibilityIdentifier() == "psd-report" }),
        let disclosure = views.compactMap({ $0 as? NSButton })
        .first(where: { $0.accessibilityIdentifier() == "psd-general-limits" }) else {
        throw ProbeFailure(description: "\(tag) no report text or general-limits disclosure")
    }
    let closed = text.string
    disclosure.performClick(nil)
    return (closed, text.string)
}

/// "duotone psd notice" (module doc).
func verifyDuotonePSDNotice() throws {
    let tag = "[duotone psd notice]"
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let fixtures = root.appendingPathComponent("core/tests/fixtures/psd_photoshop")
    let duotone = fixtures.appendingPathComponent("duotone/duotone3-curves.psd")
    let gray = fixtures.appendingPathComponent("gray/layers8.psd")
    for url in [duotone, gray] {
        try require(FileManager.default.fileExists(atPath: url.path), "\(tag) fixture missing at \(url.path)")
    }

    let report = try RasterDocument.psdImportReport(at: duotone)
    let reportText = (["verified_losses", "observations", "general_limitations"]
        .flatMap { report[$0] as? [String] ?? [] }
        + ["stored_composite_note", "layered_refusal", "stored_composite_refusal"]
        .compactMap { report[$0] as? String }).joined(separator: "\n")
    let notice = try duotoneNoticeTexts(duotone, tag)
    for (what, text) in [("report", reportText), ("closed notice", notice.closed),
                         ("open notice", notice.open)] {
        for wrong in ["Grayscale document", "Grayscale layer"] {
            try require(!text.contains(wrong), "\(tag) the Duotone \(what) names a \(wrong): \(text)")
        }
        try require(text.contains("This file opens as a Duotone document"),
                    "\(tag) the Duotone \(what) does not say it opens as a Duotone document: \(text)")
    }
    let title = ImageDocument.psdOpeningTitle(report)
    try require(title == "Opening Duotone Photoshop Document", "\(tag) the Duotone title is \(title)")

    let grayReport = try RasterDocument.psdImportReport(at: gray)
    let grayNotice = try duotoneNoticeTexts(gray, tag)
    try require(grayNotice.closed.contains("This file opens as a Grayscale document"),
                "\(tag) the Grayscale notice lost its Grayscale line: \(grayNotice.closed)")
    let grayTitle = ImageDocument.psdOpeningTitle(grayReport)
    try require(grayTitle == "Opening Grayscale Photoshop Document",
                "\(tag) the Grayscale title is \(grayTitle)")
    print("PASS \(tag) a Duotone PSD's report, notice and title name a Duotone document; "
        + "a Grayscale PSD's keep theirs")
}
