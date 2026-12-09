import AppKit

// "preview renderer throttle", "adjustment preview drag" and "view exposure drag": a stream of
// requests closer together than the preview debounce still renders while it lasts. A bare
// `PreviewRenderer` delivers during a stream of requests 16 ms apart; the 8-bit Hue/Saturation,
// Levels and Curves dialogs (new layer and destructive) and a New Threshold layer show reduced
// previews during a drag and the full render after it, which equals what Apply publishes (a drag
// sends values until a reduced one lands, then three more, or 400); View ▸ 32-bit Exposure lands
// earlier exposures while its stops keep changing and is displayed only once the last one's
// render lands. The verdicts are counts, order and bytes, never a duration, and none depends on
// two requests arriving within the debounce of each other. Private members are read by
// reflection, so the file names no product API made for it.

/// A case's failed checks, collected so one run names every one of them.
private final class DragFindings {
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

/// `owner`'s stored property `label`, through the superclass chain, an Optional unwrapped
/// (nil for an Optional that holds nothing).
private func dragMember(_ owner: Any, _ label: String) -> Any? {
    var mirror: Mirror? = Mirror(reflecting: owner)
    while let current = mirror {
        if let value = current.children.first(where: { $0.label == label })?.value {
            let inner = Mirror(reflecting: value)
            return inner.displayStyle == .optional ? inner.children.first?.value : value
        }
        mirror = current.superclassMirror
    }
    return nil
}

/// No render in flight, none queued and none waiting on the debounce.
private func dragIdle(_ renderer: PreviewRenderer) -> Bool {
    !renderer.isRendering && dragMember(renderer, "pending") == nil
        && dragMember(renderer, "debounce") == nil
}

/// A blank image whose width names request `index` (100 + index) and whose height says which
/// render made it: 1 for an interim, 2 for the full render.
private func dragImage(_ index: Int, interim: Bool) -> CGImage? {
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: 100 + index, height: interim ? 1 : 2,
                                  bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return nil }
    return context.makeImage()
}

/// One delivery of a stream: the request it renders, whether it is the interim, and whether it
/// arrived before the stream's last request was made.
private struct DragDelivery {
    let index: Int
    let interim: Bool
    let beforeLast: Bool
}

/// `count` requests 16 ms apart, the run loop pumped between them, each render sleeping 30 ms
/// (with an interim each when `interim` is set); answers what was delivered once the renderer
/// is idle again.
private func dragStream(_ renderer: PreviewRenderer, count: Int,
                        interim: Bool = false) throws -> [DragDelivery] {
    var deliveries: [DragDelivery] = []
    var sent = 0
    renderer.onRender = { image in
        guard let image else { return }
        deliveries.append(DragDelivery(index: image.width - 100, interim: image.height == 1,
                                       beforeLast: sent < count))
    }
    for index in 0..<count {
        let full: () -> CGImage? = {
            Thread.sleep(forTimeInterval: 0.03)
            return dragImage(index, interim: false)
        }
        if interim {
            renderer.request(full, interim: {
                Thread.sleep(forTimeInterval: 0.03)
                return dragImage(index, interim: true)
            })
        } else {
            renderer.request(full)
        }
        sent += 1
        RunLoop.main.run(until: Date().addingTimeInterval(0.016))
    }
    try pumpUntil({ dragIdle(renderer) }, seconds: 10)
    return deliveries
}

/// A request whose compute sleeps `seconds` and sets `ran`, with an interim that sets
/// `interimRan`; the full render's image names `index`.
private func dragRequest(_ renderer: PreviewRenderer, _ index: Int, seconds: Double,
                         ran: @escaping () -> Void, interimRan: @escaping () -> Void) {
    renderer.request({
        ran()
        Thread.sleep(forTimeInterval: seconds)
        return dragImage(index, interim: false)
    }, interim: {
        interimRan()
        return dragImage(index, interim: true)
    })
}

/// The interim contract: a stream shows interims and ends on its last full render; a lone
/// request never runs its interim; `cancel()` runs nothing still waiting; `dropPending()` lets
/// only the render in flight deliver.
private func dragInterimChecks(_ findings: DragFindings, count: Int) throws -> Int {
    let stream = try dragStream(PreviewRenderer(), count: count, interim: true)
    let interims = stream.filter { $0.interim && $0.beforeLast }.count
    findings.check(interims > 0, "no interim delivered before the last of \(count) requests "
                   + "with interims: " + dragDescribe(stream))
    findings.check(zip(stream, stream.dropFirst()).allSatisfy {
        $0.index < $1.index || ($0.index == $1.index && $0.interim && !$1.interim)
    }, "the deliveries with interims are not in request order: " + dragDescribe(stream))
    findings.check(stream.last.map { $0.index == count - 1 && !$0.interim } == true,
                   "the final delivery with interims is not the last request's full render: "
                   + dragDescribe(stream))

    // A lone request: its compute runs, its interim never.
    let lone = PreviewRenderer()
    var loneDeliveries: [DragDelivery] = []
    lone.onRender = { image in
        if let image {
            loneDeliveries.append(DragDelivery(index: image.width - 100,
                                               interim: image.height == 1, beforeLast: false))
        }
    }
    var loneInterim = false
    dragRequest(lone, 7, seconds: 0.03, ran: {}, interimRan: { loneInterim = true })
    try pumpUntil({ dragIdle(lone) && !loneDeliveries.isEmpty }, seconds: 10)
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    findings.check(!loneInterim && loneDeliveries.count == 1 && loneDeliveries.first?.index == 7
                   && loneDeliveries.first?.interim == false,
                   "a lone request ran its interim or delivered other than its full render: "
                   + "interim \(loneInterim), " + dragDescribe(loneDeliveries))

    // cancel() while a render is in flight and another request waits: nothing delivers, and
    // the waiting request's compute and interim never run.
    let cancelled = PreviewRenderer()
    var cancelledDeliveries = 0
    cancelled.onRender = { _ in cancelledDeliveries += 1 }
    dragRequest(cancelled, 1, seconds: 0.3, ran: {}, interimRan: {})
    try pumpUntil({ cancelled.isRendering }, seconds: 10)
    var waitingRan = false
    dragRequest(cancelled, 2, seconds: 0.03, ran: { waitingRan = true },
                interimRan: { waitingRan = true })
    cancelled.cancel()
    RunLoop.main.run(until: Date().addingTimeInterval(0.6))
    findings.check(cancelledDeliveries == 0 && !waitingRan,
                   "after cancel(): \(cancelledDeliveries) delivery(ies), the waiting request "
                   + (waitingRan ? "ran" : "did not run"))

    // dropPending() while a render is in flight and another request waits: only the render in
    // flight delivers.
    let dropped = PreviewRenderer()
    var droppedDeliveries: [DragDelivery] = []
    dropped.onRender = { image in
        if let image {
            droppedDeliveries.append(DragDelivery(index: image.width - 100,
                                                  interim: image.height == 1, beforeLast: false))
        }
    }
    dragRequest(dropped, 3, seconds: 0.3, ran: {}, interimRan: {})
    try pumpUntil({ dropped.isRendering }, seconds: 10)
    var droppedRan = false
    dragRequest(dropped, 4, seconds: 0.03, ran: { droppedRan = true },
                interimRan: { droppedRan = true })
    dropped.dropPending()
    try pumpUntil({ dragIdle(dropped) }, seconds: 10)
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    findings.check(!droppedRan && droppedDeliveries.count == 1
                   && droppedDeliveries.first?.index == 3,
                   "after dropPending(): " + dragDescribe(droppedDeliveries)
                   + (droppedRan ? ", the dropped request ran" : ""))
    return interims
}

private func dragDescribe(_ deliveries: [DragDelivery]) -> String {
    deliveries.map { "\($0.index)\($0.interim ? "i" : "")\($0.beforeLast ? "" : "*")" }
        .joined(separator: " ")
}

/// "preview renderer throttle": a stream of requests closer together than the debounce still
/// renders before it ends, in request order, and its last request is the last delivery; with
/// interims the stream shows interims and still ends on the last full render, a lone request
/// runs no interim, and `cancel()` / `dropPending()` keep their contracts.
func verifyPreviewRendererThrottle() throws {
    let findings = DragFindings("[preview renderer throttle]")
    let count = 30
    let plain = try dragStream(PreviewRenderer(), count: count)
    findings.check(plain.contains { $0.beforeLast },
                   "no delivery before the last of \(count) requests 16 ms apart: "
                   + dragDescribe(plain))
    findings.check(zip(plain, plain.dropFirst()).allSatisfy { $0.index < $1.index },
                   "the deliveries are not in increasing request order: " + dragDescribe(plain))
    findings.check(plain.last.map { $0.index == count - 1 && !$0.interim } == true,
                   "the final delivery is not the last request's: " + dragDescribe(plain))
    let interims = try dragInterimChecks(findings, count: count)
    try findings.finish()
    print("PASS: preview renderer throttle — \(count) requests 16 ms apart delivered "
        + "\(plain.filter(\.beforeLast).count) render(s) before the last one, in request order, "
        + "ending on the last request's; with interims \(interims) interim(s) before the last "
        + "and the last full render last; a lone request ran no interim; cancel() and "
        + "dropPending() ran nothing still waiting")
}

/// The slider right of the label `label` on its row.
private func dragSlider(labeled label: String, in root: NSView) -> NSSlider? {
    let sliders = uiViews(root, as: NSSlider.self).filter { !$0.isHiddenOrHasHiddenAncestor }
        .map { ($0, $0.convert($0.bounds, to: nil)) }
    for field in uiViews(root, as: NSTextField.self) where !field.isEditable
        && field.stringValue == label && !field.isHiddenOrHasHiddenAncestor {
        let row = field.convert(field.bounds, to: nil)
        let onRow = sliders.filter {
            abs($0.1.midY - row.midY) <= max(row.height, $0.1.height) / 2
                && $0.1.minX >= row.maxX - 1
        }
        if let nearest = onRow.min(by: { $0.1.minX < $1.1.minX }) { return nearest.0 }
    }
    return nil
}

private func dragBytes(_ image: CGImage?) -> Data? { image?.dataProvider?.data as Data? }

/// One "adjustment preview drag" row on a fresh 8-bit 2400 × 1800 document: the sheet `open`
/// brings up opens on one full-width preview (a destructive row first waits for its reduced
/// capture, read by reflection), shows a narrower preview before the last of `send`'s values
/// 16 ms apart (sent until one lands, then three more, or 400) and never a nil one, and once
/// idle shows a full-width preview equal to what Apply publishes. Answers the narrower count.
private func dragAdjustmentRow<T: NSViewController>(
    _ row: String, _ findings: DragFindings, _ type: T.Type, destructive: Bool,
    open: (EditorViewController) -> Void, send: (T, Int) throws -> Void
) throws -> Int {
    let document = try fixture(width: 2400, height: 1800)
    defer { document.close() }
    let controller = try editor(document)
    let canvas = controller.canvas
    guard let base = document.doc else { throw ProbeFailure(description: "\(row): no document") }
    let width = base.width

    var deliveries: [(width: Int?, sent: Int)] = []
    var sent = 0
    let previous = canvas.onPreviewImageChange
    canvas.onPreviewImageChange = { image in
        previous?(image)
        deliveries.append((image?.width, sent))
    }
    defer { canvas.onPreviewImageChange = previous }

    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open(controller)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(row): no \(T.self)") }
    guard let renderer = dragMember(sheet, "renderer") as? PreviewRenderer else {
        throw ProbeFailure(description: "\(row): the sheet's preview renderer is missing")
    }
    try pumpUntil({ canvas.previewImage != nil && dragIdle(renderer) }, seconds: 60)
    let opening = deliveries.compactMap(\.width)
    findings.check(opening == [width],
                   "\(row): the opening preview is not one full-width (\(width)) delivery: \(opening)")
    if destructive {
        if let loader = dragMember(sheet, "reducedCapture") as? ProxySourceLoader<OperationCapture> {
            try pumpUntil({ loader.source != nil }, seconds: 60)
        } else {
            findings.check(false, "\(row): the sheet has no reduced capture")
        }
    }

    deliveries = []
    var landedAt: Int?
    while sent < 400 {
        try send(sheet, sent)
        sent += 1
        RunLoop.main.run(until: Date().addingTimeInterval(0.016))
        if landedAt == nil, deliveries.contains(where: { ($0.width ?? width) < width }) {
            landedAt = sent
        }
        if let landedAt, sent >= landedAt + 3 { break }
    }
    let total = sent
    try pumpUntil({ dragIdle(renderer) }, seconds: 60)
    let drag = deliveries
    let narrower = drag.filter { $0.sent < total && ($0.width ?? width) < width }
    findings.check(!narrower.isEmpty,
                   "\(row): no narrower-than-\(width) preview before the last of \(total) values: "
                   + "\(drag.suffix(8).map { "\($0.width.map(String.init) ?? "nil")@\($0.sent)" })")
    findings.check(!drag.contains { $0.width == nil }, "\(row): a nil preview during the drag")
    let last = canvas.previewImage
    findings.check(last?.width == width && drag.last?.width == width,
                   "\(row): the preview at rest is not full width: \(last?.width ?? 0)")

    guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(row): no Apply button")
    }
    try uiSend(apply, "\(row) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 60)
    guard let published = document.doc, published !== base else {
        throw ProbeFailure(description: "\(row): Apply published nothing")
    }
    let applied = published.flattened()?.makeCGImage(in: published.colorSpace)
    findings.check(dragBytes(last) != nil && dragBytes(last) == dragBytes(applied),
                   "\(row): the preview at rest differs from the published document's flattened image")
    return narrower.count
}

/// A New Adjustment Layer or Image ▸ Adjustments menu item for `op`.
private func dragMenuItem(_ op: AdjustmentLayerOp) throws -> NSMenuItem {
    guard let index = AdjustmentMenuOrder.newOps.firstIndex(of: op) else {
        throw ProbeFailure(description: "no menu tag for \(op.displayName)")
    }
    let item = NSMenuItem(title: op.displayName, action: nil, keyEquivalent: "")
    item.tag = index
    return item
}

/// Sets `slider` to `value` and sends its action.
private func dragSet(_ slider: NSSlider?, _ value: Double, _ what: String) throws {
    guard let slider else { throw ProbeFailure(description: "\(what): no slider") }
    slider.doubleValue = value
    try uiSend(slider, what)
}

/// "adjustment preview drag": on an 8-bit 2400 × 1800 document, New Adjustment Layer ▸
/// Hue/Saturation, Image ▸ Adjustments ▸ Hue/Saturation, Levels, a New Levels layer, Curves, a
/// New Curves layer and a New Threshold layer each open on one full-size preview, show narrower
/// previews while a control moves 16 ms at a time and never a nil one, and end on a full-size
/// preview equal to what Apply publishes.
func verifyAdjustmentPreviewDrag() throws {
    let findings = DragFindings("[adjustment preview drag]")
    let hueSaturation = try dragMenuItem(.hueSaturation)
    let hue: (HueSaturationSheet, Int) throws -> Void = { sheet, index in
        try dragSet(dragSlider(labeled: "Hue:", in: sheet.view),
                    -170 + 5 * Double(index % 68), "Hue")
    }
    let black: (LevelsAdjustmentEditor, Int) throws -> Void = { sheet, index in
        try dragSet(try uiControl(sheet.view, id: "levels-black", as: NSSlider.self),
                    0.01 * Double(1 + index % 50), "Levels black")
    }
    let middle: (CurvesAdjustmentSheetController, Int) throws -> Void = { sheet, index in
        guard let curve = uiViews(sheet.view, as: CurveEditorView.self).first else {
            throw ProbeFailure(description: "no curve")
        }
        let points = [CurvePoint(x: 0, y: 0), CurvePoint(x: 128, y: Double(140 + index % 100)),
                      CurvePoint(x: 255, y: 255)]
        curve.points = points
        curve.onPointsChanged?(points)
    }
    let rows: [(String, () throws -> Int)] = [
        ("New Hue/Saturation layer", {
            try dragAdjustmentRow("New Hue/Saturation layer", findings, HueSaturationSheet.self,
                                  destructive: false, open: { $0.newAdjustmentLayerOp(hueSaturation) },
                                  send: hue)
        }),
        ("Hue/Saturation", {
            try dragAdjustmentRow("Hue/Saturation", findings, HueSaturationSheet.self,
                                  destructive: true, open: { $0.showAdjustmentSheet(hueSaturation) },
                                  send: hue)
        }),
        ("Levels", {
            try dragAdjustmentRow("Levels", findings, LevelsAdjustmentEditor.self,
                                  destructive: true, open: { $0.showLevels(nil) }, send: black)
        }),
        ("New Levels layer", {
            try dragAdjustmentRow("New Levels layer", findings, LevelsAdjustmentEditor.self,
                                  destructive: false, open: { $0.newAdjustmentLayerLevels(nil) },
                                  send: black)
        }),
        ("Curves", {
            try dragAdjustmentRow("Curves", findings, CurvesAdjustmentSheetController.self,
                                  destructive: true, open: { $0.showCurves(nil) }, send: middle)
        }),
        ("New Curves layer", {
            try dragAdjustmentRow("New Curves layer", findings,
                                  CurvesAdjustmentSheetController.self, destructive: false,
                                  open: { $0.newAdjustmentLayerCurves(nil) }, send: middle)
        }),
        ("New Threshold layer", {
            try dragAdjustmentRow("New Threshold layer", findings,
                                  AdjustmentLayerSheetController.self, destructive: false,
                                  open: { controller in
                guard let document = controller.document,
                      let sheet = AdjustmentLayerSheetController.make(
                        op: .threshold, document: document, canvas: controller.canvas,
                        mode: .create(selection: nil)) else { return }
                controller.presentAsSheet(sheet)
            }) { sheet, index in
                try dragSet(uiViews(sheet.view, as: NSSlider.self).first,
                            0.2 + 0.005 * Double(index % 100), "Threshold level")
            }
        }),
    ]
    var counts: [String] = []
    for (name, row) in rows {
        do {
            let narrower = try row()
            counts.append("\(name) \(narrower)")
        } catch { findings.check(false, "\(name): \(error)") }
    }
    try findings.finish()
    print("PASS: adjustment preview drag — one full-width opening preview each; narrower "
        + "preview(s) before a drag's last value (" + counts.joined(separator: ", ") + ") and no "
        + "nil one; each full-width preview at rest equals the published document byte for byte")
}

/// "view exposure drag": 40 exposures from -4 to +2 stops 16 ms apart land earlier exposures on
/// the canvas while they keep changing, in increasing order, and the window reports the
/// exposure displayed only once +2's own render is up, equal to a direct render of it. A
/// request followed at once by 0 stops leaves the slot empty, and a render still in flight when
/// the displayed exposure is asked for again does not replace its image.
func verifyViewExposureDrag() throws {
    let tag = "[view exposure drag]"
    let findings = DragFindings(tag)
    let document = try floatFixture()
    defer { document.close() }
    let controller = try editor(document)
    let canvas = controller.canvas
    try pumpUntil({ document.retainedPrecisionProjection != nil && canvas.image != nil },
                  seconds: 20)
    guard let doc = document.doc, doc.isFloat else {
        throw ProbeFailure(description: "\(tag) a float fixture")
    }

    var held = canvas.proofImage
    var landed: [Double] = []
    var landedBeforeLast = 0
    func watch(_ beforeLast: Bool) {
        guard let proof = canvas.proofImage, proof !== held else { return }
        held = proof
        landed.append(controller.viewExposure.shown?.exposureStops ?? .nan)
        if beforeLast { landedBeforeLast += 1 }
    }
    let stops = (0..<40).map { -4.0 + 6.0 * Double($0) / 39.0 }
    var displayedAfterLast = true
    for (index, value) in stops.enumerated() {
        try controller.setViewExposure(value)
        let isLast = index == stops.count - 1
        if isLast { displayedAfterLast = controller.viewExposureDisplayed }
        let end = Date().addingTimeInterval(0.016)
        repeat {
            RunLoop.main.run(until: Date().addingTimeInterval(0.002))
            watch(!isLast)
        } while Date() < end
    }
    let deadline = Date().addingTimeInterval(20)
    while !controller.viewExposureDisplayed && Date() < deadline {
        RunLoop.main.run(until: Date().addingTimeInterval(0.002))
        watch(false)
    }
    watch(false)
    findings.check(landedBeforeLast > 0,
                   "no exposure landed before the last of \(stops.count) changes 16 ms apart: "
                   + "\(landed)")
    findings.check(zip(landed, landed.dropFirst()).allSatisfy { $0 < $1 },
                   "the landed exposures do not increase: \(landed)")
    findings.check(!displayedAfterLast, "the exposure reads displayed right after the last change")
    findings.check(controller.viewExposureDisplayed, "+2 stops is never displayed")
    if controller.viewExposureDisplayed, let projection = document.retainedPrecisionProjection {
        let context = try PrecisionWorkContext(image: projection)
        let direct = try doc.display(of: projection, context: context,
                                     view: FloatDisplayView(toneMap: nil, exposureStops: 2))
            .makeCGImage(in: doc.colorSpace)
        findings.check(dragBytes(canvas.proofImage) != nil
                       && dragBytes(canvas.proofImage) == dragBytes(direct),
                       "the displayed +2 image differs from a direct SDR render of +2")
    }

    // A request then 0 stops at once: nothing lands in the emptied slot.
    try controller.setViewExposure(1)
    try controller.setViewExposure(0)
    RunLoop.main.run(until: Date().addingTimeInterval(0.5))
    findings.check(canvas.proofImage == nil && controller.viewExposure.shown == nil,
                   "a render requested before 0 stops landed in the emptied slot")

    // With +1 displayed, +1.5 starts rendering and +1 is asked for again before it lands (a
    // Cancel back to the exposure the sheet opened on): the in-flight render must not replace
    // +1's image. `isRendering` is cleared only by the delivery on main, so while it reads true
    // +1.5 has not landed; a try whose render finished before it was seen in flight is redone.
    let renderer = controller.viewExposureRenderer
    let tries = 5
    var inFlight = false
    var shownAtLandings: [Double] = []
    for _ in 0..<tries where !inFlight {
        try controller.setViewExposure(1)
        try pumpUntil({ controller.viewExposureDisplayed && dragIdle(renderer) }, seconds: 20)
        try controller.setViewExposure(1.5)
        let deadline = Date().addingTimeInterval(5)
        while !renderer.isRendering && controller.viewExposure.shown?.exposureStops == 1
            && Date() < deadline {
            _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.002))
        }
        inFlight = renderer.isRendering && controller.viewExposure.shown?.exposureStops == 1
        guard inFlight else { continue }
        try controller.setViewExposure(1)
        let landing = renderer.onRender
        renderer.onRender = { [weak controller] image in
            landing?(image)
            shownAtLandings.append(controller?.viewExposure.shown?.exposureStops ?? .nan)
        }
    }
    findings.check(inFlight, "no +1.5 render was seen in flight in \(tries) tries")
    if inFlight {
        try pumpUntil({ controller.viewExposureDisplayed && dragIdle(renderer) }, seconds: 20)
        findings.check(!shownAtLandings.isEmpty && shownAtLandings.allSatisfy { $0 == 1 },
                       "a +1.5 render in flight when +1 was asked for again replaced +1's "
                       + "displayed image: shown after each landing \(shownAtLandings)")
    }
    try findings.finish()
    print("PASS: view exposure drag — \(landedBeforeLast) earlier exposure(s) landed during "
        + "\(stops.count) changes 16 ms apart, increasing \(landed.map { String(format: "%.2f", $0) }); "
        + "+2 reads displayed only once its own render is up, equal to a direct render; a request "
        + "then 0 stops leaves the slot empty; a +1.5 render in flight when +1 is asked for again "
        + "leaves +1 shown after \(shownAtLandings.count) landing(s)")
}
