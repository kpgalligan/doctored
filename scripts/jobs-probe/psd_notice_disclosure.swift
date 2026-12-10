import AppKit
import ObjectiveC

// The PSD open notice's report (PSDImport.swift): the per-file lines in plain words first, and
// the general importer limitations behind a disclosure that starts closed. Photoshop's own 16-bit
// fixture is opened through `ImageDocument.openPSD(at:)` with `NSAlert.runModal` intercepted
// (the template is ui_cmyk_files.swift's); the case answers Cancel and reads the captured
// accessory view by searching its subviews, so it names no view class.

/// Every view under `view`, `view` first.
private func noticeSubviews(_ view: NSView) -> [NSView] {
    [view] + view.subviews.flatMap(noticeSubviews)
}

/// "psd notice disclosure" (module doc).
func verifyPSDNoticeDisclosure() throws {
    let tag = "[psd notice disclosure]"
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let url = root.appendingPathComponent("core/tests/fixtures/psd_photoshop/depth16/source16.psd")
    try require(FileManager.default.fileExists(atPath: url.path), "\(tag) fixture missing at \(url.path)")
    let report = try RasterDocument.psdImportReport(at: url)
    let general = report["general_limitations"] as? [String] ?? []
    try require(!general.isEmpty, "\(tag) the report lists general limitations")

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
        throw ProbeFailure(description: "\(tag) Cancel opened the file")
    } catch let error as CocoaError where error.code == .userCancelled {}

    guard let view = accessory else { throw ProbeFailure(description: "\(tag) no accessory view") }
    let views = noticeSubviews(view)
    guard let text = views.compactMap({ $0 as? NSTextView })
        .first(where: { $0.enclosingScrollView?.accessibilityIdentifier() == "psd-report" }) else {
        throw ProbeFailure(description: "\(tag) no report text in a \"psd-report\" scroll view")
    }
    let collapsed = text.string
    for wanted in ["Verified losses in this file", "Observed in this file",
                   "is a Photoshop Curves adjustment layer; layered import carries it"] {
        try require(collapsed.contains(wanted), "\(tag) the closed report lacks \(wanted): \(collapsed)")
    }
    for unwanted in ["(curv)", "General importer limitations"] {
        try require(!collapsed.contains(unwanted), "\(tag) the closed report holds \(unwanted): \(collapsed)")
    }
    guard let disclosure = views.compactMap({ $0 as? NSButton })
        .first(where: { $0.accessibilityIdentifier() == "psd-general-limits" }) else {
        throw ProbeFailure(description: "\(tag) no \"psd-general-limits\" disclosure")
    }
    try require(disclosure.state == .off, "\(tag) the disclosure starts open")

    disclosure.performClick(nil)
    let expanded = text.string
    try require(disclosure.state == .on, "\(tag) a click leaves the disclosure closed")
    try require(expanded.hasPrefix(collapsed), "\(tag) opening rewrote the per-file lines: \(expanded)")
    try require(expanded.contains("General importer limitations") && expanded.contains(general[0]),
                "\(tag) the open report lacks the general limitations: \(expanded)")

    disclosure.performClick(nil)
    try require(disclosure.state == .off, "\(tag) a second click leaves the disclosure open")
    try require(text.string == collapsed, "\(tag) closing did not restore the per-file lines: \(text.string)")
    print("PASS \(tag) per-file lines first, no record code, general limits behind a closed disclosure")
}
