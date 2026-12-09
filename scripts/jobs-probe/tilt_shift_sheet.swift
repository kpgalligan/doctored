import AppKit

// Filters ▸ Blur ▸ Tilt-Shift… and Lens Blur…: "display sized proxy" (the preview's proxy sized
// from the canvas as displayed, `ProxyDisplay`, at two zooms and both depths, other sheets on the
// quarter megapixel), "proxy stage cancel" (`ProxyStageCancel`, cancelled by the sheet's Cancel at
// 8 and 16 bits) and "tilt-shift band well" (the Blur Center well drawing the focus line, the
// Focus edges and the Transition edges where the kernel puts them, at two angles).

/// A case's failed checks, collected so one run names every one of them.
private final class TiltShiftFindings {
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

/// `sheet` presented on the editor and visible.
private func tsPresent(_ controller: EditorViewController, _ sheet: NSViewController) throws {
    controller.presentAsSheet(sheet)
    try pumpUntil({ sheet.view.window?.isVisible == true }, seconds: 30)
}

/// The sheet's Cancel through its own action, then the sheet gone.
private func tsCancel(_ sheet: NSViewController, _ what: String) throws {
    guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        throw ProbeFailure(description: "\(what): no Cancel button")
    }
    try uiSend(cancel, "\(what) Cancel")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// A mouse event of `type` at `point` (the view's coordinates), handed straight to the view
/// (`caf_sheet.swift`'s pattern; no posted event).
private func tsMouse(_ view: NSView, _ type: NSEvent.EventType, _ point: CGPoint) throws {
    guard let window = view.window,
          let event = NSEvent.mouseEvent(
            with: type, location: view.convert(point, to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 0, clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "no mouse event")
    }
    if type == .leftMouseDown {
        view.mouseDown(with: event)
    } else if type == .leftMouseDragged {
        view.mouseDragged(with: event)
    } else {
        view.mouseUp(with: event)
    }
}

/// The slider on the grid row labelled `label`.
private func tsSlider(_ root: NSView, _ label: String) throws -> NSSlider {
    for grid in uiViews(root, as: NSGridView.self) {
        for index in 0..<grid.numberOfRows {
            let row = grid.row(at: index)
            guard row.numberOfCells >= 2,
                  (row.cell(at: 0).contentView as? NSTextField)?.stringValue == label,
                  let slider = row.cell(at: 1).contentView as? NSSlider else { continue }
            return slider
        }
    }
    throw ProbeFailure(description: "no slider labelled \(label)")
}

/// The slider labelled `label` set to `value` through its own action.
private func tsSet(_ root: NSView, _ label: String, _ value: Double, _ what: String) throws {
    let slider = try tsSlider(root, label)
    slider.doubleValue = value
    try uiSend(slider, "\(what) \(label) \(value)")
}

/// The canvas at `zoom` in the editor window: its displayed size in backing pixels
/// (`canvas.bounds` in window points × the backing scale), required to fit inside the clip view's.
private func tsDisplayed(_ controller: EditorViewController, zoom: CGFloat, _ what: String) throws -> CGSize {
    let canvas = controller.canvas
    guard let window = canvas.window, let scroll = canvas.enclosingScrollView else {
        throw ProbeFailure(description: "\(what): the canvas has no window or scroll view")
    }
    scroll.magnification = zoom
    window.layoutIfNeeded()
    try require(abs(canvas.magnification - zoom) < 0.0001,
                "\(what): the canvas is at \(canvas.magnification), not \(zoom)")
    let scale = window.backingScaleFactor
    let shown = canvas.convert(canvas.bounds, to: nil).size
    let displayed = CGSize(width: shown.width * scale, height: shown.height * scale)
    let clip = scroll.contentView.convert(scroll.contentView.bounds, to: nil).size
    let viewport = CGSize(width: clip.width * scale, height: clip.height * scale)
    try require(displayed.width <= viewport.width + 0.5 && displayed.height <= viewport.height + 0.5,
                "\(what): the displayed canvas \(displayed) does not fit the clip view's \(viewport)")
    return displayed
}

/// Whether `scale` is within one pixel of `displayed` on each side.
private func tsMatches(_ scale: ProxyScale?, _ displayed: CGSize) -> Bool {
    guard let scale else { return false }
    return abs(CGFloat(scale.width) - displayed.width) <= 1 && abs(CGFloat(scale.height) - displayed.height) <= 1
}

private func tsText(_ scale: ProxyScale?) -> String {
    scale.map { "\($0.width) × \($0.height) (factor \($0.factor))" } ?? "none"
}

/// "display sized proxy": in a 1600 × 1000 pt editor window over a 4000 × 2500 layer, at zooms 0.1
/// and 0.2, Tilt-Shift's and Lens Blur's 8-bit proxy is the displayed canvas's backing size
/// within a pixel, and Gaussian Blur's stays `ProxyScale`'s quarter megapixel (571 × 357); at 16
/// bits and zoom 0.1 Tilt-Shift's is the displayed size too. The displayed rule's bounds: none
/// below √2 or at 4 MP, never more pixels than the viewport.
func verifyDisplaySizedProxy() throws {
    let tag = "[display sized proxy]"
    let findings = TiltShiftFindings(tag)

    let near = ProxyScale(width: 4000, height: 2500,
                          display: ProxyDisplay(backingPerPixel: 0.8, viewportPixels: 1e12))
    findings.check(near == nil, "a factor of 1.25 made a proxy: \(tsText(near))")
    let small = ProxyScale(width: 2000, height: 2000,
                           display: ProxyDisplay(backingPerPixel: 0.1, viewportPixels: 1e12))
    findings.check(small == nil, "a 4 MP canvas made a proxy: \(tsText(small))")
    let fitted = ProxyScale(width: 4000, height: 2500,
                            display: ProxyDisplay(backingPerPixel: 2, viewportPixels: 1_000_000))
    findings.check(fitted.map { $0.width * $0.height <= 1_000_000 + $0.width + $0.height } == true,
                   "a 1 MP viewport's proxy is \(tsText(fitted))")

    let quarter = ProxyScale(width: 4000, height: 2500)
    let document = try fixture(width: 4000, height: 2500)
    defer { document.close() }
    let controller = try editor(document)
    guard let window = controller.view.window else { throw ProbeFailure(description: "\(tag) no editor window") }
    window.setContentSize(NSSize(width: 1600, height: 1000))
    window.layoutIfNeeded()
    let sheets: [(String, (ImageDocument, ImageCanvasView) -> SliderSheetController)] = [
        ("Tilt-Shift", { SliderSheetController.tiltShift(document: $0, canvas: $1) }),
        ("Lens Blur", { SliderSheetController.lensBlur(document: $0, canvas: $1) }),
    ]
    for zoom in [0.1, 0.2] as [CGFloat] {
        let displayed = try tsDisplayed(controller, zoom: zoom, "\(tag) 8-bit at \(zoom)")
        for (name, make) in sheets {
            let sheet = make(document, controller.canvas)
            try tsPresent(controller, sheet)
            let scale = sheet.previewProxyScale
            print("INFO: display sized proxy: 8-bit \(name) at \(zoom): displayed \(displayed), "
                + "proxy \(tsText(scale))")
            findings.check(tsMatches(scale, displayed),
                           "8-bit \(name) at \(zoom): the proxy is \(tsText(scale)), displayed \(displayed)")
            try tsCancel(sheet, "\(tag) 8-bit \(name) at \(zoom)")
        }
        let gaussian = SliderSheetController.gaussianBlur(document: document, canvas: controller.canvas)
        try tsPresent(controller, gaussian)
        let scale = gaussian.previewProxyScale
        findings.check(scale?.width == quarter?.width && scale?.height == quarter?.height && scale?.width == 571
                       && scale?.height == 357,
                       "Gaussian Blur at \(zoom): the proxy is \(tsText(scale)), not 571 × 357")
        try tsCancel(gaussian, "\(tag) Gaussian Blur at \(zoom)")
    }

    let precise = try precisionFixture(width: 4000, height: 2500)
    defer { precise.close() }
    let preciseController = try editor(precise)
    guard let preciseWindow = preciseController.view.window else {
        throw ProbeFailure(description: "\(tag) no 16-bit editor window")
    }
    preciseWindow.setContentSize(NSSize(width: 1600, height: 1000))
    preciseWindow.layoutIfNeeded()
    let displayed = try tsDisplayed(preciseController, zoom: 0.1, "\(tag) 16-bit at 0.1")
    let sheet = SliderSheetController.tiltShift(document: precise, canvas: preciseController.canvas)
    try tsPresent(preciseController, sheet)
    let scale = sheet.previewProxyScale
    print("INFO: display sized proxy: 16-bit Tilt-Shift at 0.1: displayed \(displayed), proxy \(tsText(scale))")
    findings.check(tsMatches(scale, displayed),
                   "16-bit Tilt-Shift at 0.1: the proxy is \(tsText(scale)), displayed \(displayed)")
    try tsCancel(sheet, "\(tag) 16-bit Tilt-Shift")
    try findings.finish()
    print("PASS: display sized proxy — Tilt-Shift's and Lens Blur's 8-bit proxy is the displayed canvas "
        + "at zooms 0.1 and 0.2, Tilt-Shift's 16-bit one at 0.1, Gaussian Blur's stays 571 × 357; no "
        + "proxy below √2 or at 4 MP, and none larger than the viewport")
}

/// "proxy stage cancel": a stage cancelled inside a run cancels that run's control and runs no
/// later body; Tilt-Shift's sheet at 8 and 16 bits has a live stage while presented and a
/// cancelled one once its Cancel button closes it.
func verifyProxyStageCancel() throws {
    let tag = "[proxy stage cancel]"
    let findings = TiltShiftFindings(tag)
    guard let context = CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                  space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
          let image = context.makeImage() else {
        throw ProbeFailure(description: "\(tag) no 1 × 1 image")
    }
    let stage = ProxyStageCancel()
    let control = try RasterJobControl()
    let first = stage.run(control: control) {
        stage.cancel()
        return control.isCancelled ? nil : image
    }
    findings.check(first == nil, "a run cancelled inside its body returned a picture")
    findings.check(control.isCancelled, "cancelling the stage did not cancel the running control")
    findings.check(stage.isCancelled, "the stage does not read cancelled")
    var called = false
    let later = stage.run(control: nil) {
        called = true
        return image
    }
    findings.check(later == nil && !called, "a run after the cancel called its body (\(called))")

    let fixtures: [(String, () throws -> ImageDocument)] = [
        ("8-bit", { try fixture() }),
        ("16-bit", { try precisionFixture(width: 1200, height: 1000) }),
    ]
    for (name, make) in fixtures {
        let document = try make()
        defer { document.close() }
        let controller = try editor(document)
        let sheet = SliderSheetController.tiltShift(document: document, canvas: controller.canvas)
        try tsPresent(controller, sheet)
        let sheetStage = sheet.previewProxyStage
        findings.check(!sheetStage.isCancelled, "\(name): the stage is cancelled while the sheet is up")
        try tsCancel(sheet, "\(tag) \(name)")
        findings.check(sheetStage.isCancelled, "\(name): the sheet's Cancel left its proxy stage live")
    }
    try findings.finish()
    print("PASS: proxy stage cancel — a stage cancelled inside a run cancels its control and runs no "
        + "later body; Tilt-Shift's Cancel cancels its proxy stage at 8 and 16 bits")
}

/// The well drawn into an explicit sRGB rep at twice its points: which pixels are overlay (every
/// channel at least 230; the fixture stays at or below 209), and the rep's pixels per point.
private func tsOverlay(_ well: NSView, _ what: String) throws -> (mask: [Bool], width: Int, height: Int,
                                                                   scale: CGFloat) {
    well.layoutSubtreeIfNeeded()
    let bounds = well.bounds
    let pixelsWide = Int((bounds.width * 2).rounded()), pixelsHigh = Int((bounds.height * 2).rounded())
    guard pixelsWide > 0, pixelsHigh > 0,
          let base = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixelsWide, pixelsHigh: pixelsHigh,
                                      bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                      colorSpaceName: .calibratedRGB, bytesPerRow: 0, bitsPerPixel: 0),
          let rep = base.retagging(with: .sRGB) else {
        throw ProbeFailure(description: "\(what): the well cannot be rendered")
    }
    rep.size = bounds.size
    well.cacheDisplay(in: bounds, to: rep)
    var mask = [Bool](repeating: false, count: rep.pixelsWide * rep.pixelsHigh)
    var pixel = [Int](repeating: 0, count: max(4, rep.samplesPerPixel))
    for y in 0..<rep.pixelsHigh {
        for x in 0..<rep.pixelsWide {
            rep.getPixel(&pixel, atX: x, y: y)
            mask[y * rep.pixelsWide + x] = pixel[0] >= 230 && pixel[1] >= 230 && pixel[2] >= 230
        }
    }
    return (mask, rep.pixelsWide, rep.pixelsHigh, CGFloat(rep.pixelsWide) / bounds.width)
}

/// The oracle, from the kernel's distance `|(x − cx)·sin θ + (y − cy)·cos θ| − focus·H`
/// (`tilt_shift_radius`): in the well's points (H its height) the band's lines are
/// `(x − cx)·sin θ + (y − cy)·cos θ = k·H` for k = 0, ±focus, ±(focus + transition). Outside a
/// 2 pt margin and a 10 pt disc around the cross, each line with at least 10 pt in the well has
/// overlay pixels within 1.5 pt along at least a third of it (sampled every 0.5 pt), and no overlay
/// pixel lies over 2 pt from all five.
private func tsCheckBand(_ well: NSView, _ band: TiltShiftBand?, center: CGPoint, _ what: String,
                         _ findings: TiltShiftFindings) throws {
    let overlay = try tsOverlay(well, what)
    let width = Double(well.bounds.width), height = Double(well.bounds.height)
    let scale = Double(overlay.scale)
    let cx = Double(center.x) * width, cy = Double(center.y) * height
    let theta = (band?.angle ?? 0) * .pi / 180
    let sine = sin(theta), cosine = cos(theta)
    let ks = band.map { band in
        [0, band.focus, -band.focus, band.focus + band.transition, -(band.focus + band.transition)]
            .map { $0 * height }
    } ?? []
    func ignored(_ x: Double, _ y: Double) -> Bool {
        x < 2 || y < 2 || x > width - 2 || y > height - 2 || hypot(x - cx, y - cy) < 10
    }
    func isOverlay(_ px: Int, _ py: Int) -> Bool {
        px >= 0 && py >= 0 && px < overlay.width && py < overlay.height && overlay.mask[py * overlay.width + px]
    }
    /// An overlay pixel whose centre lies within 1.5 pt of (x, y).
    func near(_ x: Double, _ y: Double) -> Bool {
        let reach = Int((1.5 * scale).rounded(.up)) + 1
        let px = Int(x * scale), py = Int(y * scale)
        for dy in -reach...reach {
            for dx in -reach...reach where isOverlay(px + dx, py + dy) {
                let ox = (Double(px + dx) + 0.5) / scale, oy = (Double(py + dy) + 0.5) / scale
                if hypot(ox - x, oy - y) <= 1.5 { return true }
            }
        }
        return false
    }
    for (index, k) in ks.enumerated() {
        let footX = cx + k * sine, footY = cy + k * cosine
        var inWell = 0, covered = 0
        var t = -(width + height)
        while t <= width + height {
            let x = footX + t * cosine, y = footY - t * sine
            if !ignored(x, y) {
                inWell += 1
                if near(x, y) { covered += 1 }
            }
            t += 0.5
        }
        guard Double(inWell) * 0.5 >= 10 else { continue }
        findings.check(covered * 3 >= inWell,
                       "\(what): line \(index) (k \(String(format: "%.1f", k)) pt) has overlay along "
                       + "\(covered) of its \(inWell) samples")
    }
    var strays = 0
    var firstStray: CGPoint?
    for py in 0..<overlay.height {
        for px in 0..<overlay.width where overlay.mask[py * overlay.width + px] {
            let x = (Double(px) + 0.5) / scale, y = (Double(py) + 0.5) / scale
            guard !ignored(x, y) else { continue }
            if ks.allSatisfy({ abs((x - cx) * sine + (y - cy) * cosine - $0) > 2 }) {
                strays += 1
                if firstStray == nil { firstStray = CGPoint(x: x, y: y) }
            }
        }
    }
    findings.check(strays == 0, "\(what): \(strays) overlay pixels lie off the band's lines, the first at "
                   + "\(firstStray.map { "(\($0.x), \($0.y))" } ?? "-") pt")
}

/// "tilt-shift band well": on a 480 × 320 layer (a 180 × 120 pt well), Tilt-Shift's well draws the
/// band's five lines where the kernel puts them at the defaults (0°, 15 %, 25 %), at Angle 30
/// through its slider, and at Focus 10 and Transition 20 with the centre clicked to (0.5, 0.35);
/// the sheet's note says the percentages are of the layer's height; Radial Blur's well draws no
/// band.
func verifyTiltShiftBandWell() throws {
    let tag = "[tilt-shift band well]"
    let findings = TiltShiftFindings(tag)
    let document = try fixture(width: 480, height: 320)
    defer { document.close() }
    let controller = try editor(document)
    let sheet = SliderSheetController.tiltShift(document: document, canvas: controller.canvas)
    try tsPresent(controller, sheet)
    sheet.view.layoutSubtreeIfNeeded()
    let fitting = sheet.view.fittingSize
    print("INFO: tilt-shift sheet \(Int(fitting.width.rounded())) × \(Int(fitting.height.rounded())) pt")
    let well = try uiControl(sheet.view, id: "blur-center", as: NSView.self)
    findings.check(abs(well.bounds.width - 180) < 0.5 && abs(well.bounds.height - 120) < 0.5,
                   "the well is \(well.bounds.size), not 180 × 120 pt")
    let note = TiltShiftBand.heightNote(for: .layer)
    findings.check(uiViews(sheet.view, as: NSTextField.self).contains { $0.stringValue == note },
                   "no note reading \"\(note)\"")

    try tsCheckBand(well, TiltShiftBand(angle: 0, focus: 0.15, transition: 0.25),
                    center: CGPoint(x: 0.5, y: 0.5), "the defaults", findings)
    try tsSet(sheet.view, "Angle:", 30, tag)
    try tsCheckBand(well, TiltShiftBand(angle: 30, focus: 0.15, transition: 0.25),
                    center: CGPoint(x: 0.5, y: 0.5), "Angle 30", findings)
    try tsSet(sheet.view, "Focus:", 10, tag)
    try tsSet(sheet.view, "Transition:", 20, tag)
    try tsMouse(well, .leftMouseDown, CGPoint(x: well.bounds.minX + 0.5 * well.bounds.width,
                                              y: well.bounds.minY + 0.35 * well.bounds.height))
    try tsCheckBand(well, TiltShiftBand(angle: 30, focus: 0.10, transition: 0.20),
                    center: CGPoint(x: 0.5, y: 0.35), "Angle 30, Focus 10, Transition 20 at (0.5, 0.35)",
                    findings)
    try tsCancel(sheet, "\(tag) Tilt-Shift")

    let radial = SliderSheetController.radialBlur(document: document, canvas: controller.canvas)
    try tsPresent(controller, radial)
    radial.view.layoutSubtreeIfNeeded()
    let radialWell = try uiControl(radial.view, id: "blur-center", as: NSView.self)
    try tsCheckBand(radialWell, nil, center: CGPoint(x: 0.5, y: 0.5), "Radial Blur's well", findings)
    try tsCancel(radial, "\(tag) Radial Blur")
    try findings.finish()
    print("PASS: tilt-shift band well — the well draws the focus line, the Focus edges and the "
        + "Transition edges where the kernel puts them at 0° and 30° and after a centre click, the note "
        + "names the layer's height, and Radial Blur's well draws no band")
}
