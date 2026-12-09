import AppKit

// "staged preview drag" and "precision adjustment drag": a stream of requests 16 ms apart shows
// pictures while it lasts on `StagedPreview` and on both precision adjustment sessions, and ends
// on the exact render Apply publishes. A bare `StagedPreview` (exact only, then with a proxy per
// request) shows older requests' pictures before the last request, in increasing order, and ends
// on the last request's exact; an exact in flight is cancelled once the requests rest on a newer
// one, a refused request shows nothing afterwards, and a newer proxy cancels an exact in flight
// before it is shown. A 16-bit New Hue/Saturation layer, 32-bit Levels and a 16-bit layer-mask
// Levels show a preview before a drag's last value and never a nil one, and once idle equal the
// published document's display byte for byte; the 32-bit Levels After plot follows the drag. A
// drag sends values until a preview lands (then three more) or 400 values were sent; the
// verdicts are counts, order and bytes, never a duration. Private members are read by
// reflection, so the file names no product API made for it.

/// A case's failed checks, collected so one run names every one of them.
private final class PdragFindings {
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
/// (nil for an Optional that holds nothing, and for a member the build does not have).
private func pdragMember(_ owner: Any, _ label: String) -> Any? {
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
private func pdragRendererIdle(_ renderer: PreviewRenderer) -> Bool {
    !renderer.isRendering && pdragMember(renderer, "pending") == nil
        && pdragMember(renderer, "debounce") == nil
}

/// A `StagedPreview` whose proxy and exact stages are idle with no exact held, or an idle
/// `PreviewRenderer`; false for anything else.
private func pdragIdle(_ renderer: Any?) -> Bool {
    if let plain = renderer as? PreviewRenderer { return pdragRendererIdle(plain) }
    guard let staged = renderer as? StagedPreview,
          let proxy = pdragMember(staged, "proxyRenderer") as? PreviewRenderer,
          let exact = pdragMember(staged, "exactRenderer") as? PreviewRenderer else { return false }
    return pdragRendererIdle(proxy) && pdragRendererIdle(exact)
        && pdragMember(staged, "heldMakeExact") == nil
}

/// A blank image whose width names request `index` (100 + index) and whose height its stage:
/// 1 for a proxy, 2 for an exact.
private func pdragImage(_ index: Int, exact: Bool) -> CGImage? {
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: 100 + index, height: exact ? 2 : 1,
                                  bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return nil }
    return context.makeImage()
}

/// One delivery: the request it pictures, its stage, whether it came through `onRender`, and the
/// number of requests made when it arrived.
private struct PdragDelivery {
    let index: Int
    let exact: Bool
    let viaRender: Bool
    let sentAt: Int
}

/// `<request><p|e>[R][*]`: proxy or exact, through `onRender`, after the last of `total` requests.
private func pdragDescribe(_ deliveries: [PdragDelivery], total: Int? = nil) -> String {
    deliveries.map { delivery in
        "\(delivery.index)\(delivery.exact ? "e" : "p")\(delivery.viaRender ? "R" : "")"
            + (total.map { delivery.sentAt >= $0 } == true ? "*" : "")
    }.joined(separator: " ")
}

/// `staged`'s deliveries, recorded with the request count `sent()` answers when each arrived.
private func pdragRecord(_ staged: StagedPreview, sent: @escaping () -> Int,
                         into record: @escaping (PdragDelivery) -> Void) {
    staged.onProxy = { image in
        record(PdragDelivery(index: image.width - 100, exact: image.height == 2, viaRender: false,
                             sentAt: sent()))
    }
    staged.onRender = { image in
        guard let image else { return }
        record(PdragDelivery(index: image.width - 100, exact: image.height == 2, viaRender: true,
                             sentAt: sent()))
    }
}

/// Requests 16 ms apart on a bare `StagedPreview`, each `supersede()` then
/// `request(proxy:makeExact:)` with an exact sleeping 30 ms (and a proxy sleeping 30 ms when
/// `proxied`), until a picture landed and three more were sent or 400 were sent; answers the
/// deliveries and the request count once the stages are idle.
private func pdragStream(proxied: Bool) throws -> (deliveries: [PdragDelivery], sent: Int) {
    let staged = StagedPreview()
    var deliveries: [PdragDelivery] = []
    var sent = 0
    pdragRecord(staged, sent: { sent }) { deliveries.append($0) }
    var landedAt: Int?
    while sent < 400 {
        let index = sent
        let exact: () -> CGImage? = {
            Thread.sleep(forTimeInterval: 0.03)
            return pdragImage(index, exact: true)
        }
        let proxy: (() -> CGImage?)? = proxied ? {
            Thread.sleep(forTimeInterval: 0.03)
            return pdragImage(index, exact: false)
        } : nil
        staged.supersede()
        staged.request(proxy: proxy, makeExact: { exact })
        sent += 1
        RunLoop.main.run(until: Date().addingTimeInterval(0.016))
        if landedAt == nil, !deliveries.isEmpty { landedAt = sent }
        if let landedAt, sent >= landedAt + 3 { break }
    }
    try pumpUntil({ pdragIdle(staged) }, seconds: 30)
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    return (deliveries, sent)
}

/// A stream's lines: a picture through `onProxy` before the last request, deliveries in
/// increasing request order (an exact after its own proxy), and the last one the last request's
/// exact through `onRender`.
private func pdragStreamChecks(_ findings: PdragFindings, _ label: String,
                               _ stream: (deliveries: [PdragDelivery], sent: Int)) {
    let (deliveries, total) = stream
    let text = pdragDescribe(deliveries, total: total) + " of \(total) request(s)"
    findings.check(deliveries.contains { !$0.viaRender && $0.sentAt < total },
                   "\(label): no picture through onProxy before the last request: \(text)")
    findings.check(zip(deliveries, deliveries.dropFirst()).allSatisfy {
        $0.index < $1.index || ($0.index == $1.index && !$0.exact && $1.exact)
    }, "\(label): the deliveries are not in increasing request order: \(text)")
    findings.check(deliveries.last.map { $0.index == total - 1 && $0.exact && $0.viaRender } == true,
                   "\(label): the last delivery is not the last request's exact through onRender: "
                   + text)
}

/// Pumps until a render closure has signalled `started` from its own queue: the stage's
/// `isRendering` turns true before the closure runs, and a supersede in between would let it
/// return without running.
private func pdragStarted(_ started: DispatchSemaphore, _ what: String) throws {
    do {
        try pumpUntil({ started.wait(timeout: .now()) == .success }, seconds: 10)
    } catch {
        throw ProbeFailure(description: "\(what) never started")
    }
}

/// "staged preview drag".
func verifyStagedPreviewDrag() throws {
    let findings = PdragFindings("[staged preview drag]")

    // (a) Exact only, and (b) with a proxy per request.
    let exactOnly = try pdragStream(proxied: false)
    pdragStreamChecks(findings, "(a) exact only", exactOnly)
    let proxied = try pdragStream(proxied: true)
    pdragStreamChecks(findings, "(b) proxied", proxied)

    // (c) Rest: an exact blocked until its own cancelCompute runs is in flight when one newer
    // request arrives and the requests rest; nothing newer is shown meanwhile.
    do {
        let staged = StagedPreview()
        var deliveries: [PdragDelivery] = []
        pdragRecord(staged, sent: { 0 }) { deliveries.append($0) }
        let gate = DispatchSemaphore(value: 0), started = DispatchSemaphore(value: 0)
        var cancelled = false
        staged.supersede()
        staged.request(proxy: nil, makeExact: { [weak staged] in
            staged?.cancelCompute = {
                cancelled = true
                gate.signal()
            }
            return {
                started.signal()
                return gate.wait(timeout: .now() + 10) == .success ? nil : pdragImage(0, exact: true)
            }
        })
        try pdragStarted(started, "(c) the blocked exact")
        staged.supersede()
        staged.request(proxy: nil, makeExact: {
            { Thread.sleep(forTimeInterval: 0.03); return pdragImage(1, exact: true) }
        })
        try pumpUntil({ pdragIdle(staged) && deliveries.last?.viaRender == true }, seconds: 30)
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        findings.check(cancelled, "(c) the exact in flight was not cancelled once the requests "
                       + "rested on a newer one: " + pdragDescribe(deliveries))
        findings.check(deliveries.last.map { $0.index == 1 && $0.exact && $0.viaRender } == true,
                       "(c) the last delivery is not the newer request's exact: "
                       + pdragDescribe(deliveries))
    } catch { findings.check(false, "(c): \(error)") }

    // (d) A refused request after an older exact (and a still older proxy) went in flight:
    // nothing is delivered once the refusal is known.
    do {
        let staged = StagedPreview()
        var deliveries: [PdragDelivery] = []
        pdragRecord(staged, sent: { 0 }) { deliveries.append($0) }
        let exactGate = DispatchSemaphore(value: 0), proxyGate = DispatchSemaphore(value: 0)
        let exactStarted = DispatchSemaphore(value: 0), proxyStarted = DispatchSemaphore(value: 0)
        staged.supersede()
        staged.request(proxy: nil, makeExact: {
            {
                exactStarted.signal()
                _ = exactGate.wait(timeout: .now() + 10)
                return pdragImage(1, exact: true)
            }
        })
        try pdragStarted(exactStarted, "(d) the older exact")
        guard let proxyStage = pdragMember(staged, "proxyRenderer") as? PreviewRenderer else {
            throw ProbeFailure(description: "the staged preview's proxy renderer is missing")
        }
        staged.supersede()
        staged.request(proxy: {
            proxyStarted.signal()
            _ = proxyGate.wait(timeout: .now() + 10)
            return pdragImage(2, exact: false)
        }, makeExact: { { pdragImage(2, exact: true) } })
        try pdragStarted(proxyStarted, "(d) the older proxy")
        var refusedAt: Int?
        staged.supersede()
        staged.request(proxy: nil, makeExact: {
            refusedAt = deliveries.count
            return nil
        })
        exactGate.signal()
        try pumpUntil({ refusedAt != nil }, seconds: 30)
        proxyGate.signal()
        try pumpUntil({ pdragIdle(staged) && !proxyStage.isRendering }, seconds: 30)
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        let after = deliveries.dropFirst(refusedAt ?? 0)
        findings.check(after.isEmpty, "(d) \(after.count) delivery(ies) after the refusal: "
                       + pdragDescribe(Array(after)))
    } catch { findings.check(false, "(d): \(error)") }

    // (e) Outranked: an exact blocked until its own cancelCompute runs is in flight when a newer
    // plain request's proxy lands; the cancel has run by the time that proxy is delivered.
    do {
        let staged = StagedPreview()
        var deliveries: [PdragDelivery] = []
        var cancelled = false
        var cancelledAtProxy: Bool?
        pdragRecord(staged, sent: { 0 }) { delivery in
            if delivery.index == 2, !delivery.exact, cancelledAtProxy == nil {
                cancelledAtProxy = cancelled
            }
            deliveries.append(delivery)
        }
        let gate = DispatchSemaphore(value: 0), started = DispatchSemaphore(value: 0)
        staged.supersede()
        staged.request(proxy: nil, makeExact: { [weak staged] in
            staged?.cancelCompute = {
                cancelled = true
                gate.signal()
            }
            return {
                started.signal()
                return gate.wait(timeout: .now() + 10) == .success ? nil : pdragImage(1, exact: true)
            }
        })
        try pdragStarted(started, "(e) the blocked exact")
        staged.supersede()
        staged.request(proxy: {
            Thread.sleep(forTimeInterval: 0.03)
            return pdragImage(2, exact: false)
        }, exact: {
            Thread.sleep(forTimeInterval: 0.03)
            return pdragImage(2, exact: true)
        })
        try pumpUntil({ pdragIdle(staged) && deliveries.last?.viaRender == true }, seconds: 30)
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        findings.check(cancelledAtProxy == true, "(e) the exact in flight was "
                       + (cancelledAtProxy == nil ? "never seen at a newer proxy's delivery"
                          : "not yet cancelled when a newer proxy was delivered") + ": "
                       + pdragDescribe(deliveries))
        findings.check(deliveries.last.map { $0.index == 2 && $0.exact && $0.viaRender } == true,
                       "(e) the last delivery is not the newer request's exact: "
                       + pdragDescribe(deliveries))
    } catch { findings.check(false, "(e): \(error)") }

    try findings.finish()
    let early = { (stream: (deliveries: [PdragDelivery], sent: Int)) in
        stream.deliveries.filter { !$0.viaRender && $0.sentAt < stream.sent }.count
    }
    print("PASS: staged preview drag — exact only \(early(exactOnly)) and proxied "
        + "\(early(proxied)) picture(s) through onProxy before the last of \(exactOnly.sent) and "
        + "\(proxied.sent) requests, in increasing order, ending on the last exact; an exact in "
        + "flight is cancelled at rest and when a newer proxy outranks it; nothing is shown "
        + "after a refusal")
}

/// The slider right of the label `label` on its row.
private func pdragSlider(labeled label: String, in root: NSView) -> NSSlider? {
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

private func pdragBytes(_ image: CGImage?) -> Data? { image?.dataProvider?.data as Data? }

/// The sheet's precision session's renderer (the scalar session's when `scalar`), by reflection.
private func pdragSessionRenderer(_ sheet: Any, scalar: Bool) -> Any? {
    guard let session = pdragMember(sheet, "precisionSession") else { return nil }
    guard scalar else { return pdragMember(session, "renderer") }
    return pdragMember(session, "scalar").flatMap { pdragMember($0, "renderer") }
}

/// One "precision adjustment drag" row on `document`: the sheet `open` brings up, a drag of
/// `send`'s values, then Apply. `after`, when given, reads the After plot the drag must move.
private func pdragPrecisionRow<T: NSViewController>(
    _ row: String, _ findings: PdragFindings, _ document: ImageDocument, _ type: T.Type,
    scalar: Bool = false, open: (EditorViewController) throws -> Void,
    send: (T, Int) throws -> Void, after: ((T) -> [Double]?)? = nil
) throws -> Int {
    let controller = try editor(document)
    let canvas = controller.canvas
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    try open(controller)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(row): no \(T.self)") }
    let stage = { pdragSessionRenderer(sheet, scalar: scalar) }
    try require(stage() != nil, "\(row): the session's renderer is missing")
    try pumpUntil({ canvas.previewImage != nil && pdragIdle(stage()) }, seconds: 120)

    var deliveries: [(image: CGImage?, sent: Int)] = []
    var sent = 0
    let previous = canvas.onPreviewImageChange
    canvas.onPreviewImageChange = { image in
        previous?(image)
        deliveries.append((image, sent))
    }
    defer { canvas.onPreviewImageChange = previous }
    let opening = after?(sheet)
    var moved = false
    var landedAt: Int?
    while sent < 400 {
        if let after, !moved, after(sheet) != opening { moved = true }
        try send(sheet, sent)
        sent += 1
        RunLoop.main.run(until: Date().addingTimeInterval(0.016))
        if landedAt == nil, deliveries.contains(where: { $0.image != nil }) { landedAt = sent }
        if let landedAt, sent >= landedAt + 3 { break }
    }
    let total = sent
    try pumpUntil({ pdragIdle(stage()) }, seconds: 120)
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    let early = deliveries.filter { $0.image != nil && $0.sent < total }.count
    findings.check(early > 0, "\(row): no preview landed before the last of \(total) values "
                   + "(\(deliveries.count) delivery(ies) in all)")
    findings.check(!deliveries.contains { $0.image == nil }, "\(row): a nil preview during the drag")
    if after != nil {
        findings.check(moved, "\(row): the After plot did not change before the last of "
                       + "\(total) values")
    }

    let rest = canvas.previewImage
    guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(row): no Apply button")
    }
    let base = document.doc, display = document.previewImage
    try uiSend(apply, "\(row) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 120)
    try require(document.doc !== base, "\(row): Apply published nothing")
    try pumpUntil({ document.previewImage != nil && document.previewImage !== display }, seconds: 30)
    findings.check(pdragBytes(rest) != nil && pdragBytes(rest) == pdragBytes(document.previewImage),
                   "\(row): the preview at rest differs from the published document's display")
    return early
}

/// "precision adjustment drag".
func verifyPrecisionAdjustmentDrag() throws {
    let findings = PdragFindings("[precision adjustment drag]")
    var counts: [String] = []
    let rows: [(String, () throws -> Int)] = [
        ("16-bit New Hue/Saturation layer", {
            let row = "16-bit New Hue/Saturation layer"
            let document = try precisionFixture(width: 1200, height: 1000)
            defer { document.close() }
            guard let tag = AdjustmentMenuOrder.newOps.firstIndex(of: .hueSaturation) else {
                throw ProbeFailure(description: "\(row): no Hue/Saturation tag")
            }
            let item = NSMenuItem(title: "Hue/Saturation…", action: nil, keyEquivalent: "")
            item.tag = tag
            return try pdragPrecisionRow(row, findings, document, HueSaturationSheet.self,
                                         open: { $0.newAdjustmentLayerOp(item) }) { sheet, index in
                guard let hue = pdragSlider(labeled: "Hue:", in: sheet.view) else {
                    throw ProbeFailure(description: "\(row): no Hue slider")
                }
                hue.doubleValue = -170 + 5 * Double(index % 68)
                try uiSend(hue, "\(row) Hue")
            }
        }),
        ("32-bit Levels", {
            let row = "32-bit Levels"
            let document = try floatFixture()
            defer { document.close() }
            return try pdragPrecisionRow(row, findings, document, LevelsAdjustmentEditor.self,
                                         open: { $0.showLevels(nil) }, send: { sheet, index in
                let black = try uiControl(sheet.view, id: "levels-black", as: NSSlider.self)
                black.doubleValue = 0.01 * Double(1 + index % 50)
                try uiSend(black, "\(row) Black")
            }, after: { sheet in
                (pdragMember(sheet, "feedback") as? ToneSheetFeedback)?.afterPlot.bins?.luma
            })
        }),
        ("16-bit layer-mask Levels", {
            let row = "16-bit layer-mask Levels"
            let document = try precisionFixture(width: 1200, height: 1000)
            defer { document.close() }
            let controller = try editor(document)
            _ = try agentOK("add_layer_mask", document, ["layer": 0])
            controller.setPaintTarget(.mask)
            try require(document.planeEditTarget == .mask, "\(row): the panel targets the mask")
            return try pdragPrecisionRow(row, findings, document, LevelsAdjustmentEditor.self,
                                         scalar: true, open: { $0.showLevels(nil) }) { sheet, index in
                let white = try uiControl(sheet.view, id: "levels-output-white", as: NSSlider.self)
                white.doubleValue = 1 - 0.01 * Double(1 + index % 50)
                try uiSend(white, "\(row) Output white")
            }
        }),
    ]
    for (name, row) in rows {
        do {
            let early = try row()
            counts.append("\(name) \(early)")
        } catch { findings.check(false, "\(name): \(error)") }
    }
    try findings.finish()
    print("PASS: precision adjustment drag — previews landed before a drag's last value ("
        + counts.joined(separator: ", ") + "), no nil one, the 32-bit Levels After plot moved "
        + "during the drag, and each preview at rest equals the published display byte for byte")
}
