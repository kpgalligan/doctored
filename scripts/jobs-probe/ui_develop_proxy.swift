import AppKit

// The Redevelop card's preview while a control moves (#251, `RawDevelopProxy`), through its own
// controls, on the `proxy.dng` fixture `raw_fixtures.py` writes (1536 x 2048 oriented, Fit
// divisor 2). The controller's `motionOverride` stands in for a held mouse. Steps wait on a
// shown frame, never on `previewIsReady` alone: a proxy frame is shown while the card is not
// ready. The shared helpers (`developOpen`, `developStep`, …) are `ui_develop.swift`'s.

/// The frame the last step left on screen; the next step waits for another.
private final class ProxyWatch {
    var shown: CGImage?
}

/// A step that runs once the card shows a frame other than `watch.shown` with nothing
/// developing: with `proxy`, a proxy frame (its after side at the pick's divisor); otherwise an
/// exact one (the card ready, the after side whole). The frame on screen when the action
/// returns is the one the next step waits past.
private func proxyStep(_ name: String, _ watch: ProxyWatch, proxy: Bool,
                       _ action: @escaping (RawDevelopWindowController, NSView,
                                            RawDevelopPreviewFrame) throws -> Void)
    -> ModalSteps.Step {
    (name, { window in
        guard let develop = developController(window), let card = window.contentView,
              let session = develop.localSession, !session.isUpdating,
              let frame = develop.workflowPanel?.canvas.preview,
              frame.afterDisplay !== watch.shown else { return false }
        if proxy {
            guard frame.after.proxyDivisor > 1 else { return false }
        } else {
            guard develop.previewIsReady, frame.after.proxyDivisor == 1 else { return false }
        }
        try action(develop, card, frame)
        watch.shown = develop.workflowPanel?.canvas.preview?.afterDisplay
        return true
    })
}

/// The shown card row labelled `text`. Master copy: `developLabelledRow` in
/// `ui_develop_card.swift`.
private func proxyLabelledRow(_ root: NSView, _ text: String) throws -> CardControlRow {
    let rows = uiViews(root, as: CardControlRow.self).filter {
        !$0.isHiddenOrHasHiddenAncestor
            && ($0.arrangedSubviews.first as? NSTextField)?.stringValue == text
    }
    guard rows.count == 1 else {
        throw ProbeFailure(description: "\(rows.count) card rows are labelled \"\(text)\"")
    }
    return rows[0]
}

/// Sets the slider of row `id` (or of the row labelled `label`) to `value` and sends it, with
/// the mouse held (`moving`) or at rest.
private func proxySlide(_ develop: RawDevelopWindowController, _ card: NSView, id: String? = nil,
                        label: String? = nil, _ value: Double, moving: Bool) throws {
    let row = try label.map { try proxyLabelledRow(card, $0) } ?? developRow(card, id ?? "")
    guard let slider = row.slider else {
        throw ProbeFailure(description: "\(id ?? label ?? "") has no slider")
    }
    develop.motionOverride = moving
    slider.doubleValue = value
    try uiSend(slider, id ?? label ?? "")
}

/// Chooses segment `index` of the segmented control `id` and sends its action. Master copy:
/// `viewSegment` in `ui_develop_view.swift`.
private func proxySegment(_ card: NSView, _ id: String, _ index: Int) throws {
    let control = try uiControl(card, id: id, as: NSSegmentedControl.self)
    control.selectedSegment = index
    try uiSend(control, id)
}

/// A press, one drag event and a release on the Develop canvas's gesture view, at fractions of
/// the displayed picture. Master copy: `lensDevelopDrag` in `ui_develop_lens.swift`.
private func proxyDrag(_ controller: RawDevelopWindowController, from: CGPoint, to: CGPoint) throws {
    guard let gesture = controller.localGesture, let window = gesture.window,
          let rect = gesture.mapping()?.rect else {
        throw ProbeFailure(description: "the Develop canvas shows no picture to drag on")
    }
    try require(gesture.enabled, "the source gesture is enabled for the displayed frame")
    func event(_ type: NSEvent.EventType, _ fraction: CGPoint) throws -> NSEvent {
        let point = CGPoint(x: rect.minX + fraction.x * rect.width,
                            y: rect.minY + fraction.y * rect.height)
        guard let event = NSEvent.mouseEvent(
            with: type, location: gesture.convert(point, to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
            throw ProbeFailure(description: "could not create the drag")
        }
        return event
    }
    gesture.mouseDown(with: try event(.leftMouseDown, from))
    gesture.mouseDragged(with: try event(.leftMouseDragged, to))
    gesture.mouseUp(with: try event(.leftMouseUp, to))
}

private func proxyText(_ card: NSView, _ id: String) throws -> String {
    try uiControl(card, id: id, as: NSTextField.self).stringValue
}

private func proxyBytes(_ image: CGImage?) -> [UInt8] {
    guard let data = image?.dataProvider?.data as Data? else { return [] }
    return [UInt8](data)
}

/// The card's session, or a failure.
private func proxySession(_ develop: RawDevelopWindowController, _ tag: String) throws
    -> RawLocalDevelopSession {
    guard let session = develop.localSession else {
        throw ProbeFailure(description: "\(tag) the card has no local session")
    }
    return session
}

/// The pick's size of the fixture, after checking its Fit divisor is 2.
private func proxySize(_ source: RasterDocument, _ tag: String) throws -> (width: Int, height: Int) {
    let divisor = RawDevelopProxy.divisor(width: source.width, height: source.height)
    try require(divisor == 2, "\(tag) proxy.dng's Fit divisor is 2: \(divisor) at "
                + "\(source.width) x \(source.height)")
    return RawDevelopProxy.size(width: source.width, height: source.height, divisor: divisor)
}

/// A proxy frame as the card shows it: the pick's size at divisor 2, undimmed, Apply off, the
/// proxy's four strings, and no exact develop since `exact`.
private func proxyFrameChecks(_ develop: RawDevelopWindowController, _ card: NSView,
                              _ frame: RawDevelopPreviewFrame, size: (width: Int, height: Int),
                              exact: Int, _ tag: String) throws {
    let session = try proxySession(develop, tag)
    try require(frame.after.image.width == size.width && frame.after.image.height == size.height,
                "\(tag) the proxy frame is \(size.width) x \(size.height): "
                + "\(frame.after.image.width) x \(frame.after.image.height)")
    try require(frame.after.proxyDivisor == 2, "\(tag) proxyDivisor 2: \(frame.after.proxyDivisor)")
    try require(develop.workflowPanel?.canvas.alphaValue == 1,
                "\(tag) the proxy frame is not dimmed")
    try require(develop.applyButton?.isEnabled == false, "\(tag) Apply is off on a proxy")
    try require(session.showsProxy, "\(tag) the session shows a proxy")
    try require(session.exactDevelops == exact,
                "\(tag) no exact develop ran: \(session.exactDevelops) after \(exact)")
    let status = try developStatus(card)
    try require(status == RawDevelopProxy.status, "\(tag) the proxy status: \(status)")
    let title = try proxyText(card, "raw-develop-histogram-title")
    try require(title == "After · preview sample, 1 pixel in 4 · RGB", "\(tag) the title: \(title)")
    let location = try proxyText(card, "raw-develop-location")
    try require(location == "Fit · whole image · preview while the control moves · histogram and "
                + "Clipping read its samples", "\(tag) the location line: \(location)")
    let endpoints = try proxyText(card, "raw-develop-endpoints")
    try require(endpoints == "Exact endpoint counts follow when the control rests.",
                "\(tag) the endpoints line: \(endpoints)")
}

/// An exact frame at Fit: the whole development, the rest strings, Apply on.
private func proxyRestChecks(_ develop: RawDevelopWindowController, _ card: NSView,
                             _ frame: RawDevelopPreviewFrame, source: RasterDocument,
                             _ tag: String) throws {
    try require(frame.after.image.width == source.width && frame.after.image.height == source.height,
                "\(tag) the exact frame is the whole \(source.width) x \(source.height): "
                + "\(frame.after.image.width) x \(frame.after.image.height)")
    try require(develop.workflowPanel?.canvas.alphaValue == 1, "\(tag) the exact frame is undimmed")
    try require(develop.applyButton?.isEnabled == true, "\(tag) Apply is on at rest")
    let session = try proxySession(develop, tag)
    try require(!session.showsProxy, "\(tag) no proxy is shown")
    let status = try developStatus(card)
    try require(status == "Native development ready · Apply uses this exact result",
                "\(tag) the ready status: \(status)")
    let title = try proxyText(card, "raw-develop-histogram-title")
    try require(title == "After · entire \(source.width) × \(source.height) image · RGB",
                "\(tag) the whole-image title: \(title)")
    let location = try proxyText(card, "raw-develop-location")
    try require(location == "Fit · whole image · histogram counts every pixel",
                "\(tag) the whole-image location line: \(location)")
    let endpoints = try proxyText(card, "raw-develop-endpoints")
    try require(endpoints.hasPrefix("Clipped (R / G / B): shadows "),
                "\(tag) the exact endpoint counts: \(endpoints)")
}

/// "develop proxy presence": on the Global tab, Clarity and Grain drags develop on the pick at
/// Fit and the release develops exactly once; a Texture drag (H1), a camera setting (H3) and a
/// drag at 100 % develop exactly; Apply publishes the exact development.
func verifyDevelopProxyPresence() throws {
    let tag = "[develop proxy presence]"
    let source = try developOpen(try developFixture("proxy.dng"))
    let size = try proxySize(source, tag)
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    let watch = ProxyWatch()
    var exact = 0, proxies = 0
    var settings = RawDevelopSettings()
    var operations: [[String: Any]] = []
    try developRun([
        developStep("the first exact frame; Clarity 30 moving") { develop, card in
            let session = try proxySession(develop, tag)
            guard let frame = develop.workflowPanel?.canvas.preview else {
                throw ProbeFailure(description: "\(tag) the ready card shows no frame")
            }
            try proxyRestChecks(develop, card, frame, source: source, tag + " open")
            exact = session.exactDevelops
            proxies = session.proxyDevelops
            watch.shown = frame.afterDisplay
            try proxySlide(develop, card, id: "raw-develop-clarity", 30, moving: true)
            try require(session.requestsProxy, "\(tag) a moving Clarity requests a proxy")
        },
        proxyStep("the Clarity 30 proxy; Clarity 50 moving", watch, proxy: true) { develop, card, frame in
            try proxyFrameChecks(develop, card, frame, size: size, exact: exact, tag + " clarity 30")
            try proxySlide(develop, card, id: "raw-develop-clarity", 50, moving: true)
            let session = try proxySession(develop, tag)
            try require(session.requestsProxy, "\(tag) a second moving Clarity requests a proxy")
        },
        proxyStep("the Clarity 50 proxy; the release", watch, proxy: true) { develop, card, frame in
            try proxyFrameChecks(develop, card, frame, size: size, exact: exact, tag + " clarity 50")
            let session = try proxySession(develop, tag)
            try require(session.proxyDevelops == proxies + 2,
                        "\(tag) two proxies developed: \(session.proxyDevelops - proxies)")
            try proxySlide(develop, card, id: "raw-develop-clarity", 50, moving: false)
            try require(!session.requestsProxy, "\(tag) the release requests the exact develop")
        },
        proxyStep("the exact Clarity 50; Texture moving", watch, proxy: false) { develop, card, frame in
            try proxyRestChecks(develop, card, frame, source: source, tag + " release")
            let session = try proxySession(develop, tag)
            try require(session.exactDevelops == exact + 1,
                        "\(tag) the release develops exactly once: \(session.exactDevelops - exact)")
            exact = session.exactDevelops
            proxies = session.proxyDevelops
            try proxySlide(develop, card, id: "raw-develop-texture", 20, moving: true)
            try require(!session.requestsProxy, "\(tag) a Texture move stays exact (H1)")
        },
        proxyStep("the exact Texture; Grain Amount moving", watch, proxy: false) { develop, card, frame in
            try proxyRestChecks(develop, card, frame, source: source, tag + " texture")
            let session = try proxySession(develop, tag)
            try require(session.exactDevelops == exact + 1 && session.proxyDevelops == proxies,
                        "\(tag) Texture moving develops exactly: exact +\(session.exactDevelops - exact), "
                        + "proxy +\(session.proxyDevelops - proxies)")
            exact = session.exactDevelops
            try proxySlide(develop, card, id: "raw-develop-grain-amount", 30, moving: true)
            try require(session.requestsProxy, "\(tag) a moving Grain Amount requests a proxy")
        },
        proxyStep("the Grain proxy; the release", watch, proxy: true) { develop, card, frame in
            try proxyFrameChecks(develop, card, frame, size: size, exact: exact, tag + " grain")
            try proxySlide(develop, card, id: "raw-develop-grain-amount", 30, moving: false)
        },
        proxyStep("the exact Grain; Exposure moving", watch, proxy: false) { develop, card, frame in
            try proxyRestChecks(develop, card, frame, source: source, tag + " grain release")
            let session = try proxySession(develop, tag)
            exact = session.exactDevelops
            proxies = session.proxyDevelops
            try proxySlide(develop, card, label: "Exposure:", 0.3, moving: true)
            try require(!session.requestsProxy, "\(tag) a camera setting stays exact (H3)")
        },
        proxyStep("the exact Exposure; Clarity 40 moving", watch, proxy: false) { develop, card, frame in
            try proxyRestChecks(develop, card, frame, source: source, tag + " exposure")
            let session = try proxySession(develop, tag)
            try require(session.exactDevelops == exact + 1 && session.proxyDevelops == proxies,
                        "\(tag) Exposure moving develops exactly once: exact "
                        + "+\(session.exactDevelops - exact), proxy +\(session.proxyDevelops - proxies)")
            exact = session.exactDevelops
            try proxySlide(develop, card, id: "raw-develop-clarity", 40, moving: true)
            try require(session.requestsProxy, "\(tag) Clarity moving after Exposure requests a proxy")
        },
        proxyStep("the Clarity 40 proxy on the new pick; the release", watch, proxy: true) {
            develop, card, frame in
            try proxyFrameChecks(develop, card, frame, size: size, exact: exact, tag + " clarity 40")
            try proxySlide(develop, card, id: "raw-develop-clarity", 40, moving: false)
        },
        proxyStep("the exact Clarity 40; 100%", watch, proxy: false) { develop, card, frame in
            try proxyRestChecks(develop, card, frame, source: source, tag + " clarity 40 release")
            develop.motionOverride = false
            try proxySegment(card, "raw-develop-zoom", 1)
        },
        proxyStep("100%; Clarity 45 moving", watch, proxy: false) { develop, card, frame in
            try require(frame.viewport.nativeDetail, "\(tag) the frame is at 100%")
            let session = try proxySession(develop, tag)
            proxies = session.proxyDevelops
            try proxySlide(develop, card, id: "raw-develop-clarity", 45, moving: true)
            try require(!session.requestsProxy, "\(tag) a move at 100% stays exact")
        },
        proxyStep("the exact Clarity 45 at 100%; Fit", watch, proxy: false) { develop, card, frame in
            try require(frame.viewport.nativeDetail, "\(tag) the exact frame is at 100%")
            let session = try proxySession(develop, tag)
            try require(session.proxyDevelops == proxies,
                        "\(tag) no proxy at 100%: +\(session.proxyDevelops - proxies)")
            develop.motionOverride = false
            try proxySegment(card, "raw-develop-zoom", 0)
        },
        proxyStep("Fit at rest; Apply", watch, proxy: false) { develop, card, frame in
            try proxyRestChecks(develop, card, frame, source: source, tag + " fit")
            let session = try proxySession(develop, tag)
            settings = develop.pendingSettings()
            operations = session.operations
            try uiSend(try uiControl(card, id: "raw-develop-apply", as: NSButton.self), "\(tag) Apply")
        },
    ]) { controller.redevelopRaw(nil) }
    try pumpUntil({ !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 60)
    guard let applied = document.doc, applied !== source else {
        throw ProbeFailure(description: "\(tag) Apply published nothing: \(uiAlerts())")
    }
    guard let prepared = try RawLocalWork.prepare(source: source, layer: 0, settings: settings,
                                                  operations: operations) else {
        throw ProbeFailure(description: "\(tag) the exact preparation changed nothing")
    }
    let published = try applied.sourceMaster(0).withRGBA16 { Array($0) }
    let expected = try prepared.sourceMaster(0).withRGBA16 { Array($0) }
    try require(published == expected,
                "\(tag) the published master is the exact preparation's (\(published.count) samples)")
    print("PASS: develop proxy presence — on a \(source.width) x \(source.height) RAW at Fit "
        + "divisor 2, Clarity 30 and 50 and Grain moving each land a \(size.width) x \(size.height) "
        + "proxy frame, undimmed, Apply off, with the preview-sample title, location and endpoint "
        + "lines and no exact develop; each release develops exactly once with the whole-image "
        + "strings and Apply on; Texture moving, Exposure moving and a move at 100% develop "
        + "exactly, and Clarity after Exposure runs on that develop's pick; Apply publishes the "
        + "master RawLocalWork.prepare makes from the same settings")
}

/// "develop proxy local": on the Local Masks tab, a radial's tone and feather drags develop on
/// the pick within a code of the exact frame; Camera EV (a camera local) and a Sharpness below 0
/// (H2) stay exact; an unmemoized generated create is never a proxy.
func verifyDevelopProxyLocal() throws {
    let tag = "[develop proxy local]"
    let source = try developOpen(try developFixture("proxy.dng"))
    let size = try proxySize(source, tag)
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    let watch = ProxyWatch()
    var exact = 0, proxies = 0
    var proxied: [UInt8] = []
    var worst = 0
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Radial") { develop, card in
            develop.motionOverride = false
            watch.shown = develop.workflowPanel?.canvas.preview?.afterDisplay
            try developPress(card, "raw-local-new-radial")
        },
        developStep("the radial drag") { develop, _ in
            watch.shown = develop.workflowPanel?.canvas.preview?.afterDisplay
            try proxyDrag(develop, from: CGPoint(x: 0.35, y: 0.35), to: CGPoint(x: 0.65, y: 0.65))
        },
        proxyStep("the exact radial; tone Exposure moving", watch, proxy: false) { develop, card, frame in
            let session = try proxySession(develop, tag)
            try require(session.state.nodes.count == 1, "\(tag) the drag made one radial local")
            try require(frame.after.image.width == source.width, "\(tag) the radial develops exactly")
            exact = session.exactDevelops
            proxies = session.proxyDevelops
            try proxySlide(develop, card, id: "raw-local-tone-exposure", 0.7, moving: true)
            try require(session.requestsProxy, "\(tag) a moving tone Exposure requests a proxy")
        },
        proxyStep("the tone proxy; the release", watch, proxy: true) { develop, card, frame in
            try require(frame.after.image.width == size.width && frame.after.image.height == size.height,
                        "\(tag) the tone proxy is the pick's size")
            let session = try proxySession(develop, tag)
            try require(session.exactDevelops == exact, "\(tag) the tone proxy ran no exact develop")
            proxied = proxyBytes(frame.afterDisplay)
            try proxySlide(develop, card, id: "raw-local-tone-exposure", 0.7, moving: false)
        },
        proxyStep("the exact tone; Feather 40 moving", watch, proxy: false) { develop, card, frame in
            let exactBytes = proxyBytes(frame.afterDisplay)
            try require(!exactBytes.isEmpty && exactBytes.count == proxied.count,
                        "\(tag) the exact and proxy frames are the same size: \(exactBytes.count) "
                        + "and \(proxied.count) bytes")
            worst = zip(exactBytes, proxied).reduce(0) { max($0, abs(Int($1.0) - Int($1.1))) }
            try require(worst <= 1, "\(tag) the proxy is within 1 code of the exact frame: \(worst)")
            try proxySlide(develop, card, id: "raw-local-feather", 40, moving: true)
            let session = try proxySession(develop, tag)
            try require(session.requestsProxy, "\(tag) a moving Feather requests a proxy")
        },
        proxyStep("the Feather proxy; Camera EV moving", watch, proxy: true) { develop, card, frame in
            try require(frame.after.proxyDivisor == 2, "\(tag) the Feather proxy is at divisor 2")
            let session = try proxySession(develop, tag)
            proxies = session.proxyDevelops
            try proxySlide(develop, card, id: "raw-local-exposure", 0.5, moving: true)
            try require(!session.requestsProxy, "\(tag) a camera local stays exact")
        },
        proxyStep("the exact Camera EV; Feather 30 moving", watch, proxy: false) { develop, card, frame in
            let session = try proxySession(develop, tag)
            try require(frame.after.image.width == source.width && session.proxyDevelops == proxies,
                        "\(tag) Camera EV develops exactly: proxy +\(session.proxyDevelops - proxies)")
            try proxySlide(develop, card, id: "raw-local-feather", 30, moving: true)
            try require(!session.requestsProxy, "\(tag) Feather over a camera local stays exact")
        },
        proxyStep("the exact Feather 30; Camera EV 0 at rest", watch, proxy: false) { develop, card, _ in
            try proxySlide(develop, card, id: "raw-local-exposure", 0, moving: false)
        },
        proxyStep("Camera EV 0; Sharpness −40 moving", watch, proxy: false) { develop, card, _ in
            let session = try proxySession(develop, tag)
            proxies = session.proxyDevelops
            try proxySlide(develop, card, id: "raw-local-tone-sharpness", -40, moving: true)
            try require(!session.requestsProxy, "\(tag) a Sharpness below 0 stays exact (H2)")
        },
        proxyStep("the exact Sharpness; an unmemoized Subject", watch, proxy: false) {
            develop, _, frame in
            let session = try proxySession(develop, tag)
            try require(frame.after.image.width == source.width && session.proxyDevelops == proxies,
                        "\(tag) Sharpness −40 develops exactly: proxy +\(session.proxyDevelops - proxies)")
            let subject: [String: Any] = ["op": "create", "id": "g", "name": "Subject 2",
                                          "mask": ["op": "subject"]]
            do {
                _ = try RawDevelopProxy.memos([subject], key: "probe", cache: RawLocalVariantCache())
                throw ProbeFailure(description: "\(tag) a Subject with no memo answered memos")
            } catch is RawDevelopProxy.Unavailable {
            } catch let error as RawLocalGenerationRefusal {
                throw ProbeFailure(description: "\(tag) a missing memo is a refusal: \(error.message)")
            }
            guard let panel = develop.workflowPanel else {
                throw ProbeFailure(description: "\(tag) the card has no preview panel")
            }
            try session.append(subject)
            session.request(settings: develop.pendingSettings(), viewport: panel.currentViewport(),
                            selected: nil, overlay: false, canonicalEditing: true, moving: true)
            try require(!session.requestsProxy, "\(tag) an unmemoized Subject is never a proxy")
            // Nothing polls between the append and the reset, so Vision never runs.
            session.reset()
            develop.motionOverride = false
            session.request(settings: develop.pendingSettings(), viewport: panel.currentViewport(),
                            selected: nil, overlay: false, canonicalEditing: true)
        },
        proxyStep("the reset at rest; Cancel", watch, proxy: false) { _, card, _ in
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    try require(document.doc === source && !document.isDocumentEdited, "\(tag) Cancel publishes nothing")
    print("PASS: develop proxy local — on the Local Masks tab a radial develops exactly, a moving "
        + "tone Exposure lands a \(size.width) x \(size.height) proxy within \(worst) code of the "
        + "release's exact frame, Feather moving is a proxy; Camera EV, Feather over it and "
        + "Sharpness −40 stay exact; a Subject with no memo throws Unavailable and is never a proxy")
}
