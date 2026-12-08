import AppKit

// "liquify display": the Liquify workspace's preview as it is laid out and as it draws. In a
// 1280 x 720 pt editor window the sheet's content stays inside the 668 pt fit target (the window's
// content less the sheet window's frame) with a preview larger than 560 x 380 pt, shows no scroller
// at Fit and both at 100 %, and a 1600 x 1000 pt window gives a larger preview; the checkerboard
// stays inside the canvas; the zoom readout is muted, rounded and follows a magnification set
// straight on the scroll view; the picture is sampled smoothly below 100 % and nearest at and
// above; and a frozen area has a light edge. The canvas is drawn through its own `draw` into the
// probe's bitmap, controls are found by identifier and the readout by reflection, so the file
// names no product API made for it. Every failed check is collected, so one run names them all.

/// A run's failed checks, collected so one run names every one of them, and the figures it
/// measured, for the PASS line.
private final class DisplayFindings {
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
private func displayMember<T>(_ object: Any, _ label: String, as type: T.Type) -> T? {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == label })?.value
    else { return nil }
    let mirror = Mirror(reflecting: value)
    if mirror.displayStyle == .optional { return mirror.children.first?.value as? T }
    return value as? T
}

private func displayControl<T: NSView>(_ sheet: LiquifySheetController,
                                       _ id: String, as type: T.Type) throws -> T {
    guard let value = allViews(sheet.view).first(where: { $0.identifier?.rawValue == "liquify.\(id)" }) as? T else {
        throw ProbeFailure(description: "Missing liquify control \(id)")
    }
    return value
}

/// An sRGB premultiplied RGBA8 bitmap, row 0 at the top.
private struct DisplayBitmap {
    let width: Int
    let height: Int
    let bytes: [UInt8]

    func pixel(_ x: Int, _ y: Int) -> ArraySlice<UInt8> {
        let offset = (y * width + x) * 4
        return bytes[offset..<offset + 4]
    }
}

/// The canvas view drawn through its own `draw` into the probe's bitmap, y down, at `scale` device
/// pixels a point, with a transparent `margin` past its right and bottom edges.
private func displayRender(_ view: LiquifyCanvasView, scale: CGFloat, margin: Int = 0) throws -> DisplayBitmap {
    let width = Int((view.bounds.width * scale).rounded()) + margin
    let height = Int((view.bounds.height * scale).rounded()) + margin
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width * 4, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        throw ProbeFailure(description: "Liquify display bitmap \(width) x \(height)")
    }
    context.clear(CGRect(x: 0, y: 0, width: width, height: height))
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: scale, y: -scale)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    view.draw(view.bounds)
    NSGraphicsContext.restoreGraphicsState()
    guard let data = context.data else { throw ProbeFailure(description: "Liquify display bitmap bytes") }
    let count = width * height * 4
    let bytes = Array(UnsafeBufferPointer(start: data.bindMemory(to: UInt8.self, capacity: count), count: count))
    return DisplayBitmap(width: width, height: height, bytes: bytes)
}

/// The workspace on `document`, with its editor window's content at `size` first (nil keeps it).
private func displaySheet(_ document: ImageDocument, content size: NSSize?) throws -> LiquifySheetController {
    let controller = try editor(document)
    if let size {
        guard let window = controller.view.window else {
            throw ProbeFailure(description: "Liquify display: the editor has no window")
        }
        window.setContentSize(size)
    }
    let sheet = try LiquifySheetController(editor: controller)
    try present(sheet, in: controller)
    sheet.view.window?.layoutIfNeeded()
    return sheet
}

private func displayScroll(_ sheet: LiquifySheetController) throws -> NSScrollView {
    guard let scroll = sheet.canvasView.enclosingScrollView else {
        throw ProbeFailure(description: "The Liquify preview is not in a scroll view")
    }
    return scroll
}

private func displayCancel(_ sheet: LiquifySheetController) throws {
    try displayControl(sheet, "cancel", as: NSButton.self).performClick(nil)
    try pumpUntil({ SelectionWorkBudget.scratchBytes == 0 }, message: "the display workspace's reservation to release")
}

/// The layout in two window sizes, the checkerboard at the canvas's edges and the zoom readout,
/// on a 1400 x 990 layer (its own pixels are the proxy).
private func verifyDisplayWindow(_ findings: DisplayFindings) throws {
    let width = 1400, height = 990
    let document = try fixture(width: width, height: height)
    defer { document.close() }
    let sheet = try displaySheet(document, content: NSSize(width: 1280, height: 720))
    let scroll = try displayScroll(sheet)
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
    guard let label = displayMember(sheet, "zoomLabel", as: NSTextField.self) else {
        throw ProbeFailure(description: "The Liquify zoom readout is not found")
    }
    let fitted = scroll.magnification
    findings.check(label.stringValue == "\(Int((fitted * 100).rounded()))%",
                   "At Fit (\(fitted)x) the readout says \(label.stringValue), not the rounded percentage")
    sheet.actualClicked(nil)
    scroll.tile()
    let actual = scroll.contentSize
    findings.check(actual.width < frame.width - 0.5 && actual.height < frame.height - 0.5,
                   "At 100 % the preview lacks a scroller: content \(actual.width) x \(actual.height) pt in a \(frame.width) x \(frame.height) pt frame")
    for (magnification, text) in [(CGFloat(1.5), "150%"), (CGFloat(0.369), "37%")] {
        scroll.magnification = magnification
        NotificationCenter.default.post(name: NSScrollView.didEndLiveMagnifyNotification, object: scroll)
        findings.check(label.stringValue == text,
                       "At \(magnification)x set on the scroll view the readout says \(label.stringValue), not \(text)")
    }
    findings.check(label.textColor == DS.textMuted,
                   "The readout's colour is \(String(describing: label.textColor)), not the muted text colour")

    let drawn = try displayRender(sheet.canvasView, scale: 1, margin: 12)
    var overhang = 0
    for y in 0..<drawn.height {
        for x in 0..<drawn.width where (x >= width || y >= height) && drawn.pixel(x, y).last != 0 { overhang += 1 }
    }
    findings.check(overhang == 0, "The canvas draws \(overhang) pixels past its right and bottom edges")
    try displayCancel(sheet)

    let large = try displaySheet(document, content: NSSize(width: 1600, height: 1000))
    let larger = try displayScroll(large).frame.size, tall = large.view.fittingSize.height
    findings.check(larger.width > small.width && larger.height > small.height,
                   "In a 1600 x 1000 pt window the preview is \(larger.width) x \(larger.height) pt, not larger than the 1280 x 720 pt window's \(small.width) x \(small.height)")
    findings.note("1600 x 1000 pt window: preview \(larger.width) x \(larger.height) pt, content \(tall) pt tall")
    findings.check(tall <= 948,
                   "In a 1600 x 1000 pt window the sheet's content is \(tall) pt tall, past the 948 pt fit target")
    try displayCancel(large)
}

/// Alternating one-pixel black and white columns: mid-grey when smoothed below 100 %, crisp at
/// 100 % and above.
private func verifyDisplaySampling(_ findings: DisplayFindings) throws {
    let width = 240, height = 180
    var columns = [UInt8](repeating: 255, count: width * height * 4)
    for y in 0..<height {
        for x in 0..<width where x % 2 == 0 {
            let offset = (y * width + x) * 4
            columns[offset] = 0; columns[offset + 1] = 0; columns[offset + 2] = 0
        }
    }
    let document = try fixture(width: width, height: height, rgba: columns)
    defer { document.close() }
    let sheet = try displaySheet(document, content: nil)
    let scroll = try displayScroll(sheet)
    /// The share of a render's pixels inside a one-pixel border whose red is mid-grey, at
    /// `magnification` and drawn at the same scale.
    func midShare(_ magnification: CGFloat) throws -> Double {
        scroll.magnification = magnification
        let drawn = try displayRender(sheet.canvasView, scale: magnification)
        var mid = 0, all = 0
        for y in 1..<drawn.height - 1 {
            for x in 1..<drawn.width - 1 {
                all += 1
                if (38...217).contains(drawn.pixel(x, y).first ?? 0) { mid += 1 }
            }
        }
        return Double(mid) / Double(max(all, 1))
    }
    let reduced = try midShare(0.5)
    findings.note("mid-grey share at 50 %: \(reduced)")
    findings.check(reduced >= 0.9,
                   "At 50 % \(reduced) of the one-pixel columns' pixels draw mid-grey, under 0.9: nearest sampling")
    for magnification in [CGFloat(2), CGFloat(1)] {
        let share = try midShare(magnification)
        findings.note("at \(Int(magnification * 100)) %: \(share)")
        findings.check(share <= 0.05,
                       "At \(Int(magnification * 100)) % \(share) of the one-pixel columns' pixels draw mid-grey, over 0.05: smoothed")
    }
    try displayCancel(sheet)
}

/// A Freeze Mask push on the band fixture: with Show Mask on, near-white pixels lie along the
/// frozen area's edge (coverage 128); with it off, the tint and the edge are gone.
private func verifyDisplayFrozenEdge(_ findings: DisplayFindings) throws {
    let width = 256, height = 192, opaque = 187, scale = 4
    let document = try fixture(width: width, height: height)
    defer { document.close() }
    let sheet = try displaySheet(document, content: nil)
    for (id, value) in [("size", "40"), ("pressure", "100"), ("density", "100")] {
        let field = try displayControl(sheet, id, as: NSTextField.self)
        field.stringValue = value
        _ = field.sendAction(field.action, to: field.target)
    }
    let tools = try displayControl(sheet, "tool", as: NSPopUpButton.self)
    guard let freeze = LiquifySheetController.tools.firstIndex(of: .freeze) else {
        throw ProbeFailure(description: "Liquify has no Freeze Mask tool")
    }
    tools.selectItem(at: freeze)
    _ = tools.sendAction(tools.action, to: tools.target)
    try require(sheet.strokeBegan(at: CGPoint(x: 40, y: 40), modifiers: []), "A Freeze Mask stroke begins")
    sheet.strokeMoved(to: CGPoint(x: 60, y: 40))
    sheet.strokeEnded()
    guard let mask = sheet.session.freezeMask(), mask.count == width * height else {
        throw ProbeFailure(description: "The Freeze Mask push leaves no freeze coverage")
    }
    func frozen(_ x: Int, _ y: Int) -> Bool { mask[y * width + x] >= 128 }
    // A proxy pixel on either side of a 128 crossing.
    var crossing = [Bool](repeating: false, count: width * height)
    for y in 0..<height {
        for x in 0..<width {
            let inside = frozen(x, y)
            crossing[y * width + x] = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].contains { point in
                point.0 >= 0 && point.0 < width && point.1 >= 0 && point.1 < height && frozen(point.0, point.1) != inside
            }
        }
    }
    /// The near-white pixels of a render in the opaque rows, and how many of them lie more than
    /// 3 proxy pixels from a crossing.
    func light() throws -> (count: Int, astray: Int) {
        let drawn = try displayRender(sheet.canvasView, scale: CGFloat(scale))
        var count = 0, astray = 0
        for y in 0..<opaque * scale {
            for x in 0..<width * scale where drawn.pixel(x, y).prefix(3).allSatisfy({ $0 >= 235 }) {
                count += 1
                let px = x / scale, py = y / scale
                var near = false
                for cy in max(0, py - 3)...min(height - 1, py + 3) where !near {
                    for cx in max(0, px - 3)...min(width - 1, px + 3) where crossing[cy * width + cx] {
                        near = true
                        break
                    }
                }
                if !near { astray += 1 }
            }
        }
        return (count, astray)
    }
    let shown = try light()
    findings.note("near-white edge pixels at scale 4: \(shown.count)")
    findings.check(shown.count > 0 && shown.astray == 0,
                   "With Show Mask on the frozen area draws \(shown.count) near-white edge pixels, \(shown.astray) of them more than 3 px from its edge")
    try displayControl(sheet, "mask", as: NSButton.self).performClick(nil)
    let hidden = try light()
    findings.check(sheet.canvasView.freezeImage == nil && hidden.count == 0,
                   "With Show Mask off the freeze tint is \(sheet.canvasView.freezeImage == nil ? "gone" : "kept") and \(hidden.count) near-white pixels remain")
    try displayCancel(sheet)
}

func verifyLiquifyDisplay() throws {
    let findings = DisplayFindings()
    try verifyDisplayWindow(findings)
    try verifyDisplaySampling(findings)
    try verifyDisplayFrozenEdge(findings)
    try findings.finish()
    print("PASS: Liquify display: the sheet fits a 1280 x 720 pt window with a preview sized from it, no scroller at Fit, the checkerboard inside the canvas, a muted rounded readout that follows the magnification, smooth sampling below 100 % and nearest at and above, and an edge around a frozen area (\(findings.figures.joined(separator: "; ")))")
}
