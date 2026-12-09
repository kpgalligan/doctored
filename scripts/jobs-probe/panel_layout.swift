import AppKit

// "styles panel first show", "styles panel captions", "style swatch scale" and "panel minimum
// widths": Window ▸ Styles is built wide enough for its button bar and first opens against the
// document window's right edge, at the top of its panels column, and keeps a frame it was moved
// to; each swatch carries its name, truncated, under it; a style whose effects reach far is
// drawn scaled to the swatch, as Image Size scales a layer's style; Snapshots and Layer Comps
// are built at their own minimum widths with every button whole. No window is shown over the
// desktop: each is transparent and ignores the mouse, or is never shown.

/// A case's failed checks, collected so one run names every one of them.
private final class PanelFindings {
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

/// Set once "styles panel first show" has run in this process: the panel then has a frame, so a
/// repeat (DR_JOBS_PROBE_REPEAT) checks only that the frame is kept.
private var stylesPanelShown = false

/// A layout pass: the window's layout, then a tenth of a second of the run loop.
private func panelLayoutPass(_ window: NSWindow) {
    window.layoutIfNeeded()
    RunLoop.current.run(until: Date().addingTimeInterval(0.1))
}

private func panelFramesMatch(_ a: NSRect, _ b: NSRect) -> Bool {
    abs(a.minX - b.minX) <= 0.5 && abs(a.minY - b.minY) <= 0.5
        && abs(a.width - b.width) <= 0.5 && abs(a.height - b.height) <= 0.5
}

/// `inner` lies inside `outer`, with half a point of slack.
private func panelInside(_ inner: NSRect, _ outer: NSRect) -> Bool {
    outer.insetBy(dx: -0.5, dy: -0.5).contains(inner)
}

/// "styles panel first show": with no autosaved frame, the panel's first show puts its right
/// edge on the document window's content right edge and its top on the content's top less the
/// options bar, with its button bar and both margins inside its content; a frame it is moved to
/// is kept by the next show and autosaved; `PanelPlacement.firstFrame` keeps a frame inside the
/// visible frame.
func verifyStylesPanelFirstShow() throws {
    let tag = "[styles panel first show]"
    let findings = PanelFindings(tag)
    let autosave = "NSWindow Frame RasterizeStylesPanel"
    let repeated = stylesPanelShown
    stylesPanelShown = true
    // The probe's own defaults domain: no frame saved by an earlier run.
    if !repeated { UserDefaults.standard.removeObject(forKey: autosave) }
    guard let visible = NSScreen.main?.visibleFrame else {
        throw ProbeFailure(description: "\(tag) no main screen")
    }
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    guard let host = document.windowControllers.first?.window else {
        throw ProbeFailure(description: "\(tag) no editor window")
    }
    host.alphaValue = 0
    host.ignoresMouseEvents = true
    defer {
        host.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        host.alphaValue = 1
        host.ignoresMouseEvents = false
    }
    host.setContentSize(NSSize(width: min(900, visible.width - 160),
                               height: min(600, visible.height - 160)))
    host.setFrameOrigin(NSPoint(x: visible.minX + 60, y: visible.minY + 60))
    host.orderFront(nil)

    let controller = StylesPanelController.shared
    guard let panel = controller.window, let content = panel.contentView else {
        throw ProbeFailure(description: "\(tag) no Styles panel")
    }
    let alpha = panel.alphaValue, ignores = panel.ignoresMouseEvents
    let hides = panel.hidesOnDeactivate
    panel.alphaValue = 0
    panel.ignoresMouseEvents = true
    // The probe is never active, so a panel that hides on deactivation would never be ordered
    // in as a person's show leaves it.
    panel.hidesOnDeactivate = false
    defer {
        panel.orderOut(nil)
        panel.alphaValue = alpha
        panel.ignoresMouseEvents = ignores
        panel.hidesOnDeactivate = hides
    }

    if repeated {
        let before = panel.frame
        controller.show()
        panelLayoutPass(panel)
        findings.check(panelFramesMatch(panel.frame, before),
                       "a repeat show moved the panel from \(before) to \(panel.frame)")
        try findings.finish()
        print("PASS: \(tag) a repeat show keeps the panel's frame")
        return
    }

    controller.show()
    panelLayoutPass(panel)
    let hostContent = host.contentRect(forFrameRect: host.frame)
    let width = content.bounds.width
    if let bar = uiViews(content, as: NSStackView.self)
        .first(where: { buttons($0).contains { $0.title == "Export Styles…" } }) {
        let wanted = bar.fittingSize.width + 16
        findings.check(width + 0.5 >= wanted,
                       "the content is \(width) pt wide, under the bar's \(wanted) with its margins")
        for button in buttons(bar) {
            let frame = button.convert(button.bounds, to: content)
            findings.check(panelInside(frame, content.bounds),
                           "\(button.title) at \(frame) is outside the content \(content.bounds)")
        }
    } else {
        findings.check(false, "the panel has no button bar")
    }
    findings.check(abs(panel.frame.maxX - hostContent.maxX) <= 1,
                   "the panel's right edge is \(panel.frame.maxX), the document content's "
                   + "\(hostContent.maxX)")
    let top = hostContent.maxY - DS.optionsBarHeight
    findings.check(abs(panel.frame.maxY - top) <= 1,
                   "the panel's top is \(panel.frame.maxY), not \(top) (the content's top less "
                   + "the options bar)")
    print("INFO \(tag) panel \(panel.frame), content width \(width), document content \(hostContent)")

    let moved = panel.frame.offsetBy(dx: -60, dy: -40)
    panel.setFrame(moved, display: false)
    panel.orderOut(nil)
    controller.show()
    panelLayoutPass(panel)
    findings.check(panelFramesMatch(panel.frame, moved),
                   "the next show moved the panel from \(moved) to \(panel.frame)")
    findings.check(UserDefaults.standard.object(forKey: autosave) != nil,
                   "no frame is saved under \(autosave)")

    let past = NSRect(x: visible.maxX - 100, y: visible.midY - 200, width: 800, height: 400)
    let clamped = PanelPlacement.firstFrame(size: panel.frame.size, beside: past,
                                            visible: visible)
    findings.check(panelInside(clamped, visible),
                   "PanelPlacement.firstFrame beside \(past) is \(clamped), outside the visible "
                   + "\(visible)")
    try findings.finish()
    print("PASS: \(tag) the panel holds its bar and opens against the document's right edge")
}

/// "styles panel captions": a swatch item sized to the panel's item size names its preset in
/// one truncated line under the 52 pt square, inside the item, with the full name as the
/// tooltip, for the first built-in and a 40-character name.
func verifyStylesPanelCaptions() throws {
    let tag = "[styles panel captions]"
    let findings = PanelFindings(tag)
    guard let first = StylePresetLibrary.builtins.first else {
        throw ProbeFailure(description: "\(tag) no built-in presets")
    }
    let longName = String(repeating: "Long name ", count: 4)
    try require(longName.count == 40, "\(tag) the long name is 40 characters")
    let long = StylePreset(name: longName, group: nil, style: first.style, blending: nil,
                           builtin: false)
    guard let content = StylesPanelController.shared.window?.contentView,
          let layout = uiViews(content, as: NSCollectionView.self).first?.collectionViewLayout
            as? NSCollectionViewFlowLayout else {
        throw ProbeFailure(description: "\(tag) the panel's flow layout")
    }
    let itemSize = layout.itemSize
    var tallest: CGFloat = 0
    for preset in [first, long] {
        let item = StyleSwatchItem(nibName: nil, bundle: nil)
        let view = item.view
        view.setFrameSize(itemSize)
        item.show(preset)
        view.layoutSubtreeIfNeeded()
        findings.check(view.toolTip == preset.name,
                       "\(preset.name): the tooltip is \(view.toolTip ?? "none")")
        guard let caption = uiViews(view, as: NSTextField.self).first else {
            findings.check(false, "\(preset.name): no caption under the swatch")
            continue
        }
        let frame = caption.convert(caption.bounds, to: view)
        tallest = max(tallest, frame.height)
        let line = NSLayoutManager().defaultLineHeight(for: caption.font ?? DS.sans(10))
        findings.check(caption.stringValue == preset.name,
                       "\(preset.name): the caption reads \(caption.stringValue)")
        findings.check(panelInside(frame, view.bounds),
                       "\(preset.name): the caption at \(frame) is outside the item \(view.bounds)")
        let below = view.isFlipped ? frame.minY >= 52 - 0.5 : frame.maxY <= view.bounds.height - 52 + 0.5
        findings.check(below, "\(preset.name): the caption at \(frame) overlaps the 52 pt square")
        findings.check(caption.maximumNumberOfLines == 1 && caption.lineBreakMode == .byTruncatingTail,
                       "\(preset.name): the caption is not one truncated line")
        findings.check(frame.height <= 1.5 * line,
                       "\(preset.name): the caption is \(frame.height) pt tall, one line is \(line)")
    }
    findings.check(itemSize.height + 0.5 >= 52 + tallest,
                   "the item is \(itemSize.height) pt tall, under 52 pt plus a \(tallest) pt caption")
    try findings.finish()
    print("PASS: \(tag) each swatch names its preset in one line under the square (item \(itemSize))")
}

/// A 64 x 64 RGBA8 sRGB reading of `image`.
private func swatchPixels(_ image: CGImage) -> [UInt8]? {
    let side = 64
    var pixels = [UInt8](repeating: 0, count: side * side * 4)
    let drawn: Bool = pixels.withUnsafeMutableBytes { buffer in
        guard let context = CGContext(
            data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8,
            bytesPerRow: side * 4, space: ColorProfile.sRGB,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return false }
        context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
        return true
    }
    return drawn ? pixels : nil
}

/// Mean |delta| over the RGB channels of two 64 x 64 readings.
private func swatchDifference(_ a: [UInt8], _ b: [UInt8]) -> Double {
    var total = 0
    for at in stride(from: 0, to: min(a.count, b.count), by: 4) {
        for channel in 0..<3 { total += abs(Int(a[at + channel]) - Int(b[at + channel])) }
    }
    return Double(total) / Double(64 * 64 * 3)
}

/// The oracle's own sample: a 36 px rounded square (corner 7) in sRGB 0.62/0.64/0.67, drawn by
/// Core Graphics and un-premultiplied to the straight RGBA8 the core takes.
private func swatchOracleSquare() -> RasterImage? {
    let side = 36
    var pixels = [UInt8](repeating: 0, count: side * side * 4)
    let drawn: Bool = pixels.withUnsafeMutableBytes { buffer in
        guard let context = CGContext(
            data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8,
            bytesPerRow: side * 4, space: ColorProfile.sRGB,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return false }
        context.setFillColor(CGColor(srgbRed: 0.62, green: 0.64, blue: 0.67, alpha: 1))
        context.addPath(CGPath(roundedRect: CGRect(x: 0, y: 0, width: side, height: side),
                               cornerWidth: 7, cornerHeight: 7, transform: nil))
        context.fillPath()
        return true
    }
    guard drawn else { return nil }
    for at in stride(from: 0, to: pixels.count, by: 4) {
        let alpha = Int(pixels[at + 3])
        guard alpha > 0, alpha < 255 else { continue }
        for channel in 0..<3 {
            pixels[at + channel] = UInt8(min(255, (Int(pixels[at + channel]) * 255 + alpha / 2) / alpha))
        }
    }
    return RasterImage.from(rgba: pixels, width: side, height: side)
}

/// `style` on the oracle's square at (14, 14) of a 64 px grey (236) canvas, flattened.
private func swatchOracle(_ style: String) throws -> [UInt8] {
    guard let square = swatchOracleSquare(),
          let blank = RasterDocument.blank(width: 64, height: 64, rgba: (236, 236, 236, 255)),
          let layered = blank.addingImageLayer(above: 0, square, name: "Oracle", offset: (x: 14, y: 14)),
          let styled = try layered.withLayerStyle(1, style),
          let flat = styled.flattened(), let image = flat.makeCGImage(in: ColorProfile.sRGB),
          let pixels = swatchPixels(image)
    else { throw ProbeFailure(description: "the oracle render of \(style)") }
    return pixels
}

private func swatchReading(_ style: String) throws -> [UInt8] {
    guard let image = StylePresetThumbnail.image(for: style)?
            .cgImage(forProposedRect: nil, context: nil, hints: nil),
          let pixels = swatchPixels(image)
    else { throw ProbeFailure(description: "no swatch for \(style)") }
    return pixels
}

/// `style` with every effect's size, distance and soften multiplied by `factor`.
private func swatchScaledStyle(_ style: String, _ factor: Double) throws -> String {
    guard var object = try JSONSerialization.jsonObject(with: Data(style.utf8)) as? [String: Any],
          var effects = object["effects"] as? [[String: Any]] else {
        throw ProbeFailure(description: "the style \(style) has no effects")
    }
    for index in effects.indices {
        for key in ["size", "distance", "soften"] {
            if let value = effects[index][key] as? Double { effects[index][key] = value * factor }
        }
    }
    object["effects"] = effects
    let data = try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
    return String(decoding: data, as: UTF8.self)
}

/// "style swatch scale": a style whose widest effect reaches 89 px (a 39 px drop shadow of size
/// 50 over an inner bevel of 29) is drawn at 24/89 of its sizes, within a mean 3 levels of the
/// oracle (the probe's own scaling on the probe's own sample) and plainly unlike the style at
/// its own sizes; Hairline Frame (1 px) is drawn at its own sizes.
func verifyStyleSwatchScale() throws {
    let tag = "[style swatch scale]"
    let findings = PanelFindings(tag)
    let a = try RasterStylePresets.canonical(
        #"{"effects":[{"type":"drop_shadow","angle":90,"use_global_light":false,"distance":39,"#
        + #""size":50},{"type":"bevel_emboss","style":"inner_bevel","size":29,"depth":2.52}]}"#)
    let factor = 24.0 / 89.0
    let swatch = try swatchReading(a)
    let oracle = try swatchOracle(try swatchScaledStyle(a, factor))
    let unscaled = try swatchOracle(a)
    let scaledDelta = swatchDifference(swatch, oracle)
    let unscaledDelta = swatchDifference(swatch, unscaled)
    findings.check(scaledDelta <= 3.0,
                   String(format: "the swatch is a mean %.2f from the style at 24/89 (over 3.0)",
                          scaledDelta))
    findings.check(unscaledDelta > 3.0,
                   String(format: "the swatch is a mean %.2f from the style at its own sizes "
                          + "(3.0 or under)", unscaledDelta))
    guard let hairline = StylePresetLibrary.builtins.first(where: { $0.name == "Hairline Frame" }) else {
        throw ProbeFailure(description: "\(tag) no Hairline Frame built-in")
    }
    let hairlineDelta = swatchDifference(try swatchReading(hairline.style),
                                         try swatchOracle(hairline.style))
    findings.check(hairlineDelta <= 3.0,
                   String(format: "Hairline Frame's swatch is a mean %.2f from its own-size render",
                          hairlineDelta))
    print(String(format: "INFO \(tag) mean |delta| scaled %.2f, unscaled %.2f, Hairline Frame %.2f",
                 scaledDelta, unscaledDelta, hairlineDelta))
    try findings.finish()
    print("PASS: \(tag) a wide style is drawn at 24/89, a 1 px one at its own sizes")
}

/// "panel minimum widths": Snapshots and Layer Comps, built and never shown, are at least their
/// minimum width, and after a layout pass every button is its whole fitting width and inside the
/// content.
func verifyPanelMinimumWidths() throws {
    let tag = "[panel minimum widths]"
    let findings = PanelFindings(tag)
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controllers: [(String, NSWindowController)] = [
        ("Snapshots", SnapshotsWindowController(document: document)),
        ("Layer Comps", LayerCompsWindowController(document: document)),
    ]
    var widths: [String] = []
    for (name, controller) in controllers {
        defer { controller.close() }
        guard let window = controller.window, let content = window.contentView else {
            findings.check(false, "\(name): no window")
            continue
        }
        findings.check(window.frame.width >= window.minSize.width,
                       "\(name): built \(window.frame.width) pt wide, under its minimum "
                       + "\(window.minSize.width)")
        panelLayoutPass(window)
        for button in buttons(content) where !button.isHiddenOrHasHiddenAncestor {
            let frame = button.convert(button.bounds, to: content)
            findings.check(button.frame.width + 0.5 >= button.fittingSize.width,
                           "\(name): \(button.title) is \(button.frame.width) pt, its fitting "
                           + "width \(button.fittingSize.width)")
            findings.check(panelInside(frame, content.bounds),
                           "\(name): \(button.title) at \(frame) is outside the content "
                           + "\(content.bounds)")
        }
        widths.append("\(name) \(Int(window.frame.width)) pt")
    }
    try findings.finish()
    print("PASS: \(tag) \(widths.joined(separator: ", ")), every button whole")
}
