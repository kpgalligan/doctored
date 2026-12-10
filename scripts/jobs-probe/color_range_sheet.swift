import AppKit

// Select ▸ Color Range's layout, coverage preview and sample removal. Each case opens the sheet
// through `showColorRange` on its own fixture, reads what it checks through views found by
// identifier, title or type and through the sheet's members by reflection, and closes the sheet
// with Cancel (the preview case presses Apply on its 8-bit run) and the document before it returns.
// The dialog's stored values are reset first and put back after.

/// A member of `object`, by reflection (`field_commits.swift`'s way).
private func crMember(_ object: Any, _ label: String, _ what: String) throws -> Any {
    guard let value = Mirror(reflecting: object).children.first(where: { $0.label == label })?.value
    else { throw ProbeFailure(description: "\(what): no member \(label)") }
    return value
}

/// Opens Select ▸ Color Range and pumps until the new sheet is visible.
private func crOpen(_ controller: EditorViewController, _ what: String) throws -> ColorRangeSheetController {
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    controller.showColorRange(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? ColorRangeSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(what): no Color Range sheet") }
    sheet.view.layoutSubtreeIfNeeded()
    return sheet
}

/// Presses Cancel on a sheet still showing and waits for it to close; never throws (a `defer`).
private func crDismiss(_ sheet: NSViewController) {
    guard sheet.view.window?.isVisible == true else { return }
    if let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) {
        try? uiSend(cancel, "dismiss Cancel")
    }
    try? pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// Resets the dialog's stored values for the case and returns the ones to put back.
private func crResetOptions() -> ColorRangeDialogOptions {
    let saved = ToolOptionsStore.shared.colorRangeDialog
    ToolOptionsStore.shared.colorRangeDialog = ColorRangeDialogOptions()
    return saved
}

/// The Clear Samples button.
private func crClear(_ sheet: NSViewController, _ what: String) throws -> NSButton {
    guard let clear = buttons(sheet.view).first(where: { $0.title == "Clear Samples" }) else {
        throw ProbeFailure(description: "\(what): no Clear Samples button")
    }
    return clear
}

/// The samples readout: the first view of Clear Samples' row.
private func crReadout(_ sheet: NSViewController, _ what: String) throws -> String {
    guard let row = try crClear(sheet, what).superview as? NSStackView,
          let label = row.arrangedSubviews.first as? NSTextField else {
        throw ProbeFailure(description: "\(what): Clear Samples' row has no readout")
    }
    return label.stringValue
}

/// `view`'s frame in the sheet's coordinates.
private func crFrame(_ view: NSView, in sheet: NSViewController) -> CGRect {
    view.convert(view.bounds, to: sheet.view)
}

/// A label of the grid by its text.
private func crLabel(_ grid: NSView, _ text: String, _ what: String) throws -> NSTextField {
    guard let label = uiViews(grid, as: NSTextField.self).first(where: {
        !$0.isEditable && $0.stringValue == text
    }) else { throw ProbeFailure(description: "\(what): no label \"\(text)\"") }
    return label
}

/// The largest well, `ColorRangeSheetController.wellMaximum` (the probe's copy).
private let crWellMaximum = CGSize(width: 500, height: 376)

/// Sizes the editor window so its content layout rect is `wanted`, kept off screen
/// (`layer_style_fit.swift`'s way), and answers the window. AppKit keeps a window inside the
/// screen it lands on, so with `largerThan` a window the screen holds to less than `wanted` passes
/// when it is still larger than that size each way (a 1117 pt display gives 1920 × 1052).
@discardableResult
private func crSizeWindow(_ document: ImageDocument, _ wanted: NSSize, _ tag: String,
                          largerThan: NSSize? = nil) throws -> NSWindow {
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
    if let floor = largerThan {
        try require(layout.width > floor.width && layout.height > floor.height,
                    "\(tag) the editor window's content layout rect is \(layout), asked \(wanted), "
                    + "not larger than \(floor)")
    } else {
        try require(abs(layout.width - wanted.width) <= 0.5 && abs(layout.height - wanted.height) <= 0.5,
                    "\(tag) the editor window's content layout rect is \(layout), not \(wanted)")
    }
    return window
}

/// The two wells' size: both the same and larger than 250 × 188, in a sheet no wider than `room`.
private func crWells(_ sheet: ColorRangeSheetController, _ room: CGSize, _ tag: String) throws -> CGSize {
    let source = try uiControl(sheet.view, id: "colorRange.source", as: SelectionPreviewView.self)
    let coverage = try uiControl(sheet.view, id: "colorRange.coverage", as: SelectionPreviewView.self)
    let size = coverage.frame.size
    try require(source.frame.size == size, "\(tag) the wells differ: Captured image \(source.frame.size), "
                + "coverage \(size)")
    try require(size.width > 250 && size.height > 188, "\(tag) the wells are \(size), not larger "
                + "than 250 × 188")
    let width = sheet.view.frame.width
    try require(width <= room.width, "\(tag) the sheet is \(width) pt wide, the room \(room.width)")
    return size
}

/// "color range layout": with the editor window's content at 1280 × 720, two builds of the sheet
/// place every grid control in the same frame; no visible view of the grid has an ambiguous layout;
/// Combine, Softness, Upper L*, Range % and Clear Samples end at the coverage preview's right edge;
/// Clear Samples does not move when the readout changes, and the readout says "1 color", then
/// "2 colors"; the hint is one line; the two wells are the same size and larger than 250 × 188 in
/// a sheet no wider than the room `LiquifySheetController.sheetRoom(in:)` gives; and for each of the
/// 13 ranges exactly the rows it uses are shown, in a sheet no taller than that room. At
/// 1920 × 1200 (as near as the screen allows, larger than 1280 × 720 each way) a fresh sheet's
/// wells are larger again (or at the 500 × 376 maximum) and every range fits again.
func verifyColorRangeLayout() throws {
    let tag = "[color range layout]"
    let saved = crResetOptions()
    defer { ToolOptionsStore.shared.colorRangeDialog = saved }
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let window = try crSizeWindow(document, NSSize(width: 1280, height: 720), tag)
    let room = LiquifySheetController.sheetRoom(in: window)
    let ids = ["colorRange.range", "colorRange.mode", "colorRange.tolerance", "colorRange.softness",
               "colorRange.lower", "colorRange.upper", "colorRange.fuzziness", "colorRange.invert",
               "colorRange.localized", "colorRange.clusterRange"]
    var builds: [[String: CGRect]] = []
    var heights: [String] = []
    var wells = CGSize.zero
    for build in 0..<2 {
        let sheet = try crOpen(controller, "\(tag) build \(build + 1)")
        defer { crDismiss(sheet) }
        var frames: [String: CGRect] = [:]
        for id in ids {
            let control = try uiControl(sheet.view, id: id, as: NSView.self)
            if !control.isHiddenOrHasHiddenAncestor { frames[id] = crFrame(control, in: sheet) }
        }
        builds.append(frames)
        if build == 1 {
            wells = try crWells(sheet, room, "\(tag) 1280 × 720")
            heights = try crCheckLayout(sheet, room, tag)
        }
    }
    try require(builds[0] == builds[1], "\(tag) two builds place the grid's controls alike: "
                + "\(builds[0].filter { builds[1][$0.key] != $0.value }.keys.sorted())")

    let large = try crSizeWindow(document, NSSize(width: 1920, height: 1200), tag,
                                 largerThan: NSSize(width: 1280, height: 720))
    let content = large.contentLayoutRect.size
    let size = "\(Int(content.width)) × \(Int(content.height))"
    let wide = LiquifySheetController.sheetRoom(in: large)
    let sheet = try crOpen(controller, "\(tag) \(size)")
    defer { crDismiss(sheet) }
    let larger = try crWells(sheet, wide, "\(tag) \(size)")
    try require((larger.width > wells.width && larger.height > wells.height) || larger == crWellMaximum,
                "\(tag) at \(size) the wells are \(larger), at 1280 × 720 \(wells)")
    let largeHeights = try crCheckLayout(sheet, wide, "\(tag) \(size)")
    print("PASS: \(tag) the grid is unambiguous and the same in two builds, its right column ends at "
          + "the preview's edge, Clear Samples stays put, the readout counts in words, the hint is "
          + "one line and each range shows its own rows inside the window; wells "
          + "\(Int(wells.width)) × \(Int(wells.height)) at 1280 × 720 (heights "
          + "\(heights.joined(separator: ", "))) and \(Int(larger.width)) × \(Int(larger.height)) at "
          + "\(size) (heights \(largeHeights.joined(separator: ", ")))")
}

/// The single-build checks of "color range layout"; answers each range's sheet height.
private func crCheckLayout(_ sheet: ColorRangeSheetController, _ room: CGSize,
                           _ tag: String) throws -> [String] {
    guard let grid = uiViews(sheet.view, as: NSGridView.self).first else {
        throw ProbeFailure(description: "\(tag) no grid")
    }
    // The grid and its cells' views; a field editor's own private subviews are AppKit's.
    let ambiguous = ([grid] + grid.subviews).filter {
        !$0.isHiddenOrHasHiddenAncestor && $0.hasAmbiguousLayout
    }
    try require(ambiguous.isEmpty, "\(tag) \(ambiguous.count) visible views of the grid have an "
                + "ambiguous layout: \(ambiguous.map { "\(type(of: $0))" })")
    let coverage = try uiControl(sheet.view, id: "colorRange.coverage", as: SelectionPreviewView.self)
    let edge = crFrame(coverage, in: sheet).maxX
    let clear = try crClear(sheet, tag)
    let cleared = crFrame(clear, in: sheet)
    sheet.sample(CGPoint(x: 10, y: 10))
    sheet.view.layoutSubtreeIfNeeded()
    let one = try crReadout(sheet, tag)
    try require(one.hasPrefix("1 color; "), "\(tag) one sample reads \"\(one)\"")
    try require(crFrame(clear, in: sheet) == cleared, "\(tag) Clear Samples moved from \(cleared) to "
                + "\(crFrame(clear, in: sheet)) when the readout changed")
    sheet.sample(CGPoint(x: 40, y: 30))
    let two = try crReadout(sheet, tag)
    try require(two.hasPrefix("2 colors; "), "\(tag) two samples read \"\(two)\"")

    guard let card = sheet.view.subviews.compactMap({ $0 as? NSStackView })
            .first(where: { $0.orientation == .vertical }),
          card.arrangedSubviews.count > 2, let hint = card.arrangedSubviews[1] as? NSTextField,
          let font = hint.font else { throw ProbeFailure(description: "\(tag) no hint under the title") }
    let line = NSLayoutManager().defaultLineHeight(for: font)
    try require(hint.frame.height < line * 1.5, "\(tag) the hint is \(hint.frame.height) pt tall, "
                + "more than one \(line) pt line: \"\(hint.stringValue)\"")

    // The ranges in the popup's order and the rows each shows ("shown" = the label and its control).
    let tolerance: Set<Int> = [0], softness: Set<Int> = [0, 7, 8, 9, 12], lightness: Set<Int> = [12]
    let fuzziness: Set<Int> = [10], localized: Set<Int> = [0]
    let rows: [(labels: [String], ids: [String], shown: Set<Int>?)] = [
        (["Select:", "Combine:"], ["colorRange.range", "colorRange.mode", "colorRange.invert"], nil),
        (["Tolerance ΔE:"], ["colorRange.tolerance"], tolerance),
        (["Softness:"], ["colorRange.softness"], softness),
        (["Lower L*:", "Upper L*:"], ["colorRange.lower", "colorRange.upper"], lightness),
        (["Fuzziness:"], ["colorRange.fuzziness"], fuzziness),
        (["Range %:"], ["colorRange.localized", "colorRange.clusterRange"], localized),
    ]
    let popup = try uiControl(sheet.view, id: "colorRange.range", as: NSPopUpButton.self)
    try require(popup.numberOfItems == 13, "\(tag) the range popup has \(popup.numberOfItems) items")
    let trailing = ["colorRange.mode", "colorRange.softness", "colorRange.upper", "colorRange.clusterRange"]
    var heights: [String] = []
    for index in 0..<13 {
        popup.selectItem(at: index)
        try uiSend(popup, "\(tag) range \(index)")
        sheet.view.layoutSubtreeIfNeeded()
        let name = popup.titleOfSelectedItem ?? "\(index)"
        for row in rows {
            let expected = row.shown?.contains(index) ?? true
            for text in row.labels {
                let label = try crLabel(grid, text, tag)
                let visible = !label.isHiddenOrHasHiddenAncestor
                try require(visible == expected, "\(tag) \(name): \"\(text)\" is "
                            + "\(visible ? "shown" : "hidden"), the table says \(expected ? "shown" : "hidden")")
            }
            for id in row.ids {
                let control = try uiControl(sheet.view, id: id, as: NSView.self)
                let visible = !control.isHiddenOrHasHiddenAncestor
                try require(visible == expected, "\(tag) \(name): \(id) is "
                            + "\(visible ? "shown" : "hidden"), the table says \(expected ? "shown" : "hidden")")
            }
        }
        for id in trailing {
            let control = try uiControl(sheet.view, id: id, as: NSView.self)
            guard !control.isHiddenOrHasHiddenAncestor else { continue }
            let end = crFrame(control, in: sheet).maxX
            try require(abs(end - edge) <= 0.5, "\(tag) \(name): \(id) ends at \(end), the coverage "
                        + "preview at \(edge)")
        }
        let end = crFrame(clear, in: sheet).maxX
        try require(abs(end - edge) <= 0.5, "\(tag) \(name): Clear Samples ends at \(end), the "
                    + "coverage preview at \(edge)")
        let height = sheet.view.fittingSize.height
        try require(height <= room.height, "\(tag) \(name): the sheet is \(height) pt tall, the "
                    + "room \(room.height)")
        heights.append("\(name) \(Int(height.rounded()))")
    }
    return heights
}

/// An 8-bit document of straight RGBA8 `bytes`, opened the way `fixture` opens one.
private func crByteDocument(_ bytes: [UInt8], width: Int, height: Int) throws -> ImageDocument {
    guard let image = RasterImage.from(rgba: bytes, width: width, height: height),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "Fixture allocation")
    }
    document.undoManager?.groupsByEvent = false
    document.updateChangeCount(.changeCleared)
    NSDocumentController.shared.addDocument(document)
    document.makeWindowControllers()
    if let window = document.windowControllers.first?.window {
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.orderFront(nil)
    }
    document.undoManager?.removeAllActions()
    return document
}

/// The preview fixture's colour at column `x`: one red left of 300 and right of 899, green between.
private func crRegion(_ x: Int) -> [Int] { x < 300 || x >= 900 ? [200, 30, 30] : [40, 170, 70] }

/// The gray value of `image` at the fractions (`fx`, `fy`) of its size, top-left origin.
private func crGray(_ image: CGImage, _ fx: Double, _ fy: Double) throws -> Int {
    let width = image.width, height = image.height
    guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
                                  bitmapInfo: CGImageAlphaInfo.none.rawValue) else {
        throw ProbeFailure(description: "coverage read context")
    }
    context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    guard let data = context.data else { throw ProbeFailure(description: "coverage read data") }
    let x = min(width - 1, Int(fx * Double(width))), y = min(height - 1, Int(fy * Double(height)))
    return Int(data.load(fromByteOffset: y * width + x, as: UInt8.self))
}

/// The well with no image: black inside its frame, with lighter text ink somewhere in its middle.
private func crRequireEmptyWell(_ well: SelectionPreviewView, _ what: String) throws {
    guard let rep = well.bitmapImageRepForCachingDisplay(in: well.bounds) else {
        throw ProbeFailure(description: "\(what): the well cannot be rendered")
    }
    well.cacheDisplay(in: well.bounds, to: rep)
    let scale = CGFloat(rep.pixelsWide) / well.bounds.width
    func brightness(_ x: Int, _ y: Int) -> CGFloat {
        guard let color = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { return -1 }
        return max(color.redComponent, color.greenComponent, color.blueComponent)
    }
    let inner = brightness(Int(8 * scale), Int(8 * scale))
    try require(inner >= 0 && inner <= 0.04, "\(what): the empty well is not black inside (\(inner))")
    var ink = false
    rows: for y in Int(CGFloat(rep.pixelsHigh) * 0.35)..<Int(CGFloat(rep.pixelsHigh) * 0.65) {
        for x in 0..<rep.pixelsWide where brightness(x, y) > 0.25 { ink = true; break rows }
    }
    try require(ink, "\(what): the empty well shows no text")
}

/// "color range preview": run on an 8-bit and a 16-bit 1200 × 900 fixture (red, green, red).
/// The editor window's content is 1280 × 720. Before a sample the coverage well is black with a
/// line of text; right after the first sample it says "Computing coverage…"; the coverage lands at
/// twice the well's size (within 2 px of twice its width, so wider than 500), covering both reds;
/// a Tolerance change keeps that image, with the spinner showing, until the new one lands, and the
/// spinner then hides; Localized color clusters at a Range of 10 % covers the left red only, at
/// the same size. On the 8-bit run Apply's selection is the full-size coverage of the same values; on
/// the 16-bit run a render that lands after a rename leaves the well empty, saying "Coverage
/// preview unavailable".
func verifyColorRangePreview() throws {
    let saved = crResetOptions()
    defer { ToolOptionsStore.shared.colorRangeDialog = saved }
    try crPreviewRun(depth: 8)
    try crPreviewRun(depth: 16)
}

private func crPreviewRun(depth: Int) throws {
    let tag = "[color range preview \(depth)-bit]"
    // Each run opens on the default values (the 8-bit run's Apply stores its own).
    ToolOptionsStore.shared.colorRangeDialog = ColorRangeDialogOptions()
    let width = 1200, height = 900
    let document: ImageDocument
    if depth == 8 {
        var bytes = [UInt8](repeating: 255, count: width * height * 4)
        for y in 0..<height { for x in 0..<width {
            let p = (y * width + x) * 4, codes = crRegion(x)
            bytes[p] = UInt8(codes[0]); bytes[p + 1] = UInt8(codes[1]); bytes[p + 2] = UInt8(codes[2])
        } }
        document = try crByteDocument(bytes, width: width, height: height)
    } else {
        document = try precisionFixture(width: width, height: height) { _ in
            var samples: [UInt16] = []
            samples.reserveCapacity(width * height * 4)
            for _ in 0..<height { for x in 0..<width {
                samples.append(contentsOf: crRegion(x).map { UInt16($0 * 257) } + [65535])
            } }
            return try RasterDocument.fromRawRGBA16(samples, width: width, height: height,
                                                    profile: RasterProfile.builtin(.sRGB))
        }
    }
    defer { document.close() }
    let controller = try editor(document)
    try crSizeWindow(document, NSSize(width: 1280, height: 720), tag)
    let sheet = try crOpen(controller, tag)
    defer { crDismiss(sheet) }
    guard let well = try crMember(sheet, "maskView", tag) as? SelectionPreviewView else {
        throw ProbeFailure(description: "\(tag) the coverage well is not a SelectionPreviewView")
    }
    try require(well.image == nil, "\(tag) the well has an image before a sample")
    try crRequireEmptyWell(well, "\(tag) before a sample")

    sheet.sample(CGPoint(x: 150, y: 450))
    let computing = try crMember(well, "emptyText", tag) as? String
    try require(computing == "Computing coverage…", "\(tag) right after the first sample the well "
                + "says \(computing.map { "\"\($0)\"" } ?? "nothing")")
    try pumpUntil({ well.image != nil }, seconds: 60)
    guard let first = well.image else { throw ProbeFailure(description: "\(tag) no coverage") }
    let twice = 2 * well.bounds.width
    try require(abs(CGFloat(first.width) - twice) <= 2 && first.width > 500, "\(tag) the coverage is "
                + "\(first.width) × \(first.height), not twice the \(well.bounds.width) pt well's width "
                + "and wider than 500")
    let left = try crGray(first, 150 / 1200, 0.5), middle = try crGray(first, 0.5, 0.5)
    let right = try crGray(first, 1050 / 1200, 0.5)
    try require(left > 200 && right > 200 && middle < 50, "\(tag) one red sample covers both reds "
                + "and not the green: left \(left), middle \(middle), right \(right)")

    let tolerance = try uiControl(sheet.view, id: "colorRange.tolerance", as: NSTextField.self)
    tolerance.stringValue = "30"
    try uiSend(tolerance, "\(tag) Tolerance 30")
    let spinner = uiViews(well, as: NSProgressIndicator.self).first
    try require(well.image === first, "\(tag) a Tolerance change blanked the coverage before the "
                + "new one landed")
    try require(spinner?.isHidden == false, "\(tag) no spinner shows while the coverage renders")
    try pumpUntil({ well.image != nil && well.image !== first }, seconds: 60)
    try require(spinner?.isHidden == true, "\(tag) the spinner still shows after the render landed")

    let localized = try uiControl(sheet.view, id: "colorRange.localized", as: NSButton.self)
    localized.state = .on
    try uiSend(localized, "\(tag) Localized color clusters")
    let range = try uiControl(sheet.view, id: "colorRange.clusterRange", as: NSTextField.self)
    range.stringValue = "10"
    try uiSend(range, "\(tag) Range 10")
    let before = well.image
    try pumpUntil({ well.image != nil && well.image !== before && spinner?.isHidden == true },
                  seconds: 60)
    guard let local = well.image else { throw ProbeFailure(description: "\(tag) no local coverage") }
    let near = try crGray(local, 150 / 1200, 0.5), far = try crGray(local, 1050 / 1200, 0.5)
    try require(local.width == first.width && near > 200 && far < 50, "\(tag) Localized at 10 % "
                + "covers the sampled red only, \(first.width) wide: \(local.width) wide, left "
                + "\(near), right \(far)")

    guard depth == 8 else {
        // A render that lands after the document changed empties the well, which says so.
        withUndoGroup(document.undoManager) {
            document.applyEdit("Rename", record: .notACommand) { try $0.withLayerName(0, "Changed") }
        }
        tolerance.stringValue = "40"
        try uiSend(tolerance, "\(tag) Tolerance 40 after a rename")
        try pumpUntil({ well.image == nil && spinner?.isHidden == true }, seconds: 60)
        let stale = try crMember(well, "emptyText", tag) as? String
        try require(stale == "Coverage preview unavailable", "\(tag) after a render over a changed "
                    + "document the well says \(stale.map { "\"\($0)\"" } ?? "nothing")")
        print("PASS: \(tag) an empty black well with a line of text, \"Computing coverage…\", "
              + "coverage at twice the well's size (\(first.width) × \(first.height)), the old "
              + "coverage and a spinner while a change renders, "
              + "Localized at 10 % covering the sampled red only, and \"Coverage preview "
              + "unavailable\" once a render lands over a changed document")
        return
    }
    let parameters = try sheet.parameters.validated()
    guard let source = sheet.capture.source else { throw ProbeFailure(description: "\(tag) no source") }
    let expected = try sheet.capture.doc.colorRange(source: source, parameters: parameters.coreParameters)
    guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(tag) no Apply")
    }
    try uiSend(apply, "\(tag) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied }, seconds: 60)
    let applied = document.canvasSelection?.maskBytes()
    try require(applied?.count == width * height && applied == expected, "\(tag) Apply's selection "
                + "is not the full-size coverage of the sheet's values")
    print("PASS: \(tag) an empty black well with a line of text, \"Computing coverage…\", coverage "
          + "at twice the well's size (\(first.width) × \(first.height)), the old coverage and a "
          + "spinner while a change renders, Localized at 10 % "
          + "covering the sampled red only, and Apply's selection the full-size coverage")
}

/// A click on `view` (a Captured image well) at canvas pixel `pixel`, with `modifiers` held.
private func crClick(_ view: SelectionPreviewView, _ pixel: CGPoint, _ modifiers: NSEvent.ModifierFlags,
                     _ what: String) throws {
    guard let image = view.image, let window = view.window else {
        throw ProbeFailure(description: "\(what): the captured image is not showing")
    }
    let scale = min(view.bounds.width / CGFloat(image.width), view.bounds.height / CGFloat(image.height))
    let origin = CGPoint(x: (view.bounds.width - CGFloat(image.width) * scale) / 2,
                         y: (view.bounds.height - CGFloat(image.height) * scale) / 2)
    let local = CGPoint(x: origin.x + (pixel.x + 0.5) * scale, y: origin.y + (pixel.y + 0.5) * scale)
    guard let event = NSEvent.mouseEvent(
        with: .leftMouseDown, location: view.convert(local, to: nil), modifierFlags: modifiers,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 0, clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "\(what): no mouse event")
    }
    view.mouseDown(with: event)
}

/// One of the sheet's `[[Int]]` lists by reflection.
private func crList(_ sheet: NSViewController, _ label: String, _ what: String) throws -> [[Int]] {
    guard let list = try crMember(sheet, label, what) as? [[Int]] else {
        throw ProbeFailure(description: "\(what): \(label) is not a list")
    }
    return list
}

/// "color range remove sample": at 8 and 16 bits, three clicks on the Captured image sample three
/// pixels; an Option-click on the second removes that sample and its point, and the readout says
/// "2 colors"; a plain click after it still adds one.
func verifyColorRangeRemoveSample() throws {
    let saved = crResetOptions()
    defer { ToolOptionsStore.shared.colorRangeDialog = saved }
    for depth in [8, 16] {
        let tag = "[color range remove sample \(depth)-bit]"
        let document = try depth == 8 ? fixture(width: 64, height: 48)
            : precisionFixture(width: 64, height: 48)
        defer { document.close() }
        let controller = try editor(document)
        let sheet = try crOpen(controller, tag)
        defer { crDismiss(sheet) }
        let source = try uiControl(sheet.view, id: "colorRange.source", as: SelectionPreviewView.self)
        let list = depth == 8 ? "samples" : "samples16"
        let pixels = [CGPoint(x: 5, y: 5), CGPoint(x: 30, y: 20), CGPoint(x: 55, y: 40)]
        for pixel in pixels { try crClick(source, pixel, [], tag) }
        let three = try crList(sheet, list, tag), threePoints = try crList(sheet, "points", tag)
        try require(three.count == 3 && threePoints == pixels.map { [Int($0.x), Int($0.y)] },
                    "\(tag) three clicks sampled \(three.count) colors at \(threePoints)")
        try crClick(source, pixels[1], .option, tag)
        let two = try crList(sheet, list, tag), twoPoints = try crList(sheet, "points", tag)
        try require(two == [three[0], three[2]] && twoPoints == [threePoints[0], threePoints[2]],
                    "\(tag) an Option-click on the second pixel left \(two) at \(twoPoints)")
        let readout = try crReadout(sheet, tag)
        try require(readout.hasPrefix("2 colors"), "\(tag) after the removal the readout says \"\(readout)\"")
        try crClick(source, CGPoint(x: 12, y: 40), [], tag)
        let after = try crList(sheet, list, tag)
        try require(after.count == 3, "\(tag) a plain click after the removal left \(after.count) samples")
        print("PASS: \(tag) an Option-click removes the sample nearest the clicked pixel with its "
              + "point, the readout says \"\(readout)\" and a plain click still adds")
    }
}
