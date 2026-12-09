import AppKit

// This file holds `ProxyScale` (over 4 MP, or a costlier kernel's own `minCanvasPixels`, such as
// Depth Blur's 1 MP: `k = ceil(sqrt(W·H / 262,144))`, proxy `W/k × H/k`),
// `StagedPreview` (a proxy and an exact `PreviewRenderer` under one generation counter: the proxy
// runs first, its generation's exact is queued only once it lands, an older generation's landing
// is an interim through `onProxy` while the current request stands, its exact has not landed and
// nothing newer was shown, an exact in flight is cancelled once the requests rest on a held exact
// or a newer picture outranks it, `lateProxy` serves a source that arrived after the request),
// `AdjustmentInterim` (the reduced picture an 8-bit adjustment drag shows: the composed stack at
// `ProxyScale`'s divisor, or the same op on a reduced capture), `ProxySourceLoader` (built once per
// sheet or gesture off main, published on main through a lock-guarded slot, so a released or
// `discard()`ed loader's product is freed when the build returns), `ByteFilterPreview` (8 bits: the
// proxy on `OperationCapture.proxy`, then the exact under a fresh single-use `RasterJobControl` the
// next request cancels — `filterOp(…, control:)`, 8-bit Gaussian Blur included (`blur`);
// a filter with no cancellable kernel only skips its
// flatten through `OperationCapture.preview(control:)`; with `reserve` the exact is made on
// main through `request(proxy:makeExact:)` under a `SelectionWorkBudget` reservation whose control
// it runs on, `onRefusal` reports a refused reservation, and `drain()` — cancel, then wait for the
// in-flight stage and the proxy build — runs before Apply admits, so the reservation is never
// charged twice) and `PrecisionProxySource` (16 bits: a resized typed facade and its
// `dr_selection_resize`d coverage, planned and reserved on main, run as its own lease;
// `PrecisionAdjustmentSession.prepareProxy`). `SliderSheetController`'s `proxy:` map opts a sheet
// in (Gaussian Blur is `SliderSheetController.gaussianBlur`); radius-like values are divided by the
// factor (Box/Surface Blur `max(1, round(r/f))`), amounts and thresholds kept. A sheet opened with
// `displaySizedProxy` (Tilt-Shift, Lens Blur) sizes its proxy instead from the canvas as displayed
// when it opens (`ProxyDisplay`: one proxy pixel per backing pixel, never more than the viewport
// shows, none below √2). Every proxy stage runs under its sheet's `ProxyStageCancel`, which Apply's
// drain and Cancel cancel, so Apply never waits out a proxy. Commits never see a
// proxy. Decisions: `designs/phase-9f-selected-tone-status.md`. The 16-bit ⌘T and Crop
// straighten previews keep their own loader (`GeometryProxyPreview.swift`).

// Staged, cancellable slider-filter previews. A heavy filter sheet on a
// large canvas first shows a downscaled PROXY of its result, then the exact
// full-resolution preview; a superseded exact is cancelled (8 bits, per
// request) or lands as an interim (`StagedPreview`'s rules). Apply never sees
// a proxy or an interim: commits run the full-resolution kernel exactly as before.
// The decisions and the before/after latency are in
// designs/phase-9f-selected-tone-status.md.

/// The canvas as a sheet opening over it shows it: what `ProxyScale`'s displayed
/// initializer sizes a proxy from.
struct ProxyDisplay {
    /// Backing pixels per image pixel: `ImageCanvasView.magnification` × the
    /// window's `backingScaleFactor`.
    let backingPerPixel: Double
    /// The backing pixels of the viewport the canvas scrolls in: the enclosing
    /// scroll view's clip view in window points, w·h × s².
    let viewportPixels: Double

    init(backingPerPixel: Double, viewportPixels: Double) {
        self.backingPerPixel = backingPerPixel
        self.viewportPixels = viewportPixels
    }

    /// nil when the canvas has no window or no enclosing scroll view, or a
    /// value is not positive.
    init?(canvas: ImageCanvasView) {
        guard let window = canvas.window, let clip = canvas.enclosingScrollView?.contentView else { return nil }
        let scale = Double(window.backingScaleFactor)
        let viewport = clip.convert(clip.bounds, to: nil).size
        let perPixel = Double(canvas.magnification) * scale
        let pixels = Double(viewport.width) * Double(viewport.height) * scale * scale
        guard perPixel > 0, pixels > 0, perPixel.isFinite, pixels.isFinite else { return nil }
        self.init(backingPerPixel: perPixel, viewportPixels: pixels)
    }
}

/// The proxy's reduction. A canvas at or below `minCanvasPixels` (4 MP
/// unless a costlier kernel passes its own) is previewed at full resolution
/// only; above it the factor `k = ceil(sqrt(W·H / 262,144))` makes a proxy of
/// about a quarter of a megapixel (`W/k × H/k`, integer division), so a
/// 6000 × 4000 layer previews at 600 × 400 first, with about 100× less kernel
/// work. The displayed initializer sizes the proxy from the canvas as shown
/// instead, at a factor that need not be an integer. `factor` is the exact
/// width ratio, which radius-like parameters are divided by so the proxy looks
/// like the full-size result.
struct ProxyScale {
    static let minCanvasPixels = 4_194_304
    static let targetPixels = 262_144
    /// The smallest displayed factor that makes a proxy: below √2 a proxy
    /// would keep over half the pixels and, since the disc kernels' work grows
    /// as pixels × radius (1/f³ of the exact's), cost over a third of the
    /// exact it precedes, so the exact alone is shown sooner.
    static let minDisplayedFactor = 2.0.squareRoot()
    let factor: Double
    /// `k`: `width` is the source width divided by it — exact for the
    /// quarter-megapixel scale; `⌈factor⌉` for a displayed one, which
    /// `AdjustmentInterim` never builds.
    let divisor: Int
    let width: Int
    let height: Int

    /// The proxy sized from the canvas as `display` shows it: factor
    /// `f = max(1 / backingPerPixel, √(W·H / viewportPixels))`, so one proxy
    /// pixel covers one backing pixel at the zoom, and never more pixels than
    /// the viewport shows (past fit, where the canvas overflows it); the proxy
    /// is `⌈W/f⌉ × ⌈H/f⌉`. nil at or below `minCanvasPixels`, as the
    /// quarter-megapixel scale, and when `f` is below `minDisplayedFactor`.
    init?(width: Int, height: Int, display: ProxyDisplay,
          minCanvasPixels: Int = ProxyScale.minCanvasPixels) {
        guard width > 0, height > 0, width <= Int.max / height,
              width * height > minCanvasPixels,
              display.backingPerPixel > 0, display.viewportPixels > 0 else { return nil }
        let f = max(1 / display.backingPerPixel,
                    (Double(width * height) / display.viewportPixels).squareRoot())
        guard f.isFinite, f >= Self.minDisplayedFactor else { return nil }
        let reducedWidth = Int((Double(width) / f).rounded(.up))
        let reducedHeight = Int((Double(height) / f).rounded(.up))
        guard reducedWidth > 0, reducedHeight > 0 else { return nil }
        self.width = reducedWidth
        self.height = reducedHeight
        factor = Double(width) / Double(reducedWidth)
        divisor = Int(factor.rounded(.up))
    }

    init?(width: Int, height: Int, minCanvasPixels: Int = ProxyScale.minCanvasPixels) {
        guard width > 0, height > 0, width <= Int.max / height,
              width * height > minCanvasPixels else { return nil }
        let k = Int((Double(width * height) / Double(Self.targetPixels)).squareRoot().rounded(.up))
        guard k > 1, width / k > 0, height / k > 0 else { return nil }
        divisor = k
        self.width = width / k
        self.height = height / k
        factor = Double(width) / Double(self.width)
    }
}

/// A lock-guarded generation, written by a render closure on the preview queue
/// and read on main when its result is delivered.
private final class GenerationBox {
    private let lock = NSLock()
    private var stored: UInt64 = 0
    var value: UInt64 { lock.lock(); defer { lock.unlock() }; return stored }
    func set(_ value: UInt64) { lock.lock(); stored = value; lock.unlock() }
}

/// Two `PreviewRenderer`s — a proxy queue and an exact queue — under one
/// generation counter. Each request bumps the generation. The proxy runs first;
/// that generation's exact is queued only once its proxy has landed, so while a
/// slider drags only proxies run. A nil proxy is not shown and its exact still
/// runs; a proxy that lands after its generation's exact is dropped. A closure
/// whose generation is already superseded when the queue reaches it returns nil
/// without running. The queues' `maxWait` deadline survives `supersede()`, so a
/// drag starts a stage while it lasts.
///
/// INTERIMS: an older generation's landed proxy, or its non-nil exact, is shown
/// through `onProxy` while the current generation's request stands (made, and
/// not superseded, cancelled or refused), its exact has not landed, and the
/// landing is newer than the last picture shown (by generation; at an equal
/// one an exact beats a proxy). A stale render never replaces a newer one, and
/// a stale landing never queues an exact. At rest the last delivery is the
/// current generation's exact.
///
/// An exact in flight is not cancelled by a request; it is cancelled (once,
/// through `cancelCompute`) when the requests rest for `debounceDelay` while a
/// held `makeExact` waits on it, so the newest exact starts, and when a newer
/// picture is about to be shown through `onProxy`, which it could never follow.
final class StagedPreview {
    private let proxyRenderer = PreviewRenderer()
    private let exactRenderer = PreviewRenderer()
    private let proxyDelivery = GenerationBox()
    private let exactDelivery = GenerationBox()
    private let latest = GenerationBox()
    private var generation: UInt64 = 0
    private var exactLanded = false
    private var heldExact: (() -> CGImage?)?
    /// The current generation's exact, not yet planned, and whether
    /// that generation's proxy is still to be delivered.
    private var heldMakeExact: (() -> (() -> CGImage?)?)?
    private var proxyPending = false
    /// The current generation's request stands: an older landing may be an interim.
    private var showsInterims = false
    /// The last picture delivered through `onProxy` or `onRender`.
    private var shown: (generation: UInt64, exact: Bool) = (0, false)
    /// The generation of the exact last queued; nil once the exact in flight
    /// was cancelled, so it is never cancelled twice. Written on main when the
    /// exact is queued (`exactDelivery` names it only once it starts).
    private var exactQueued: UInt64?
    /// The rest rule's timer, re-armed by every request.
    private var restTimer: Timer?

    /// The exact stage, as `PreviewRenderer.onRender`, current generation only.
    var onRender: ((CGImage?) -> Void)?
    /// Every picture that is not the current generation's exact: that
    /// generation's proxy, or an older generation's landed proxy or exact shown
    /// as an interim (the class doc's rule). The name predates the interims.
    var onProxy: ((CGImage) -> Void)?
    /// Forwarded as the exact `PreviewRenderer.cancelCompute`.
    var cancelCompute: (() -> Void)? {
        get { exactRenderer.cancelCompute }
        set { exactRenderer.cancelCompute = newValue }
    }

    init() {
        proxyRenderer.onRender = { [weak self] image in self?.proxyLanded(image) }
        exactRenderer.onRender = { [weak self] image in self?.exactArrived(image) }
        exactRenderer.onIdle = { [weak self] in self?.runHeldMakeExact() }
    }

    deinit {
        restTimer?.invalidate()
    }

    func request(_ exact: @escaping () -> CGImage?) {
        request(proxy: nil, exact: exact)
    }

    func request(proxy: (() -> CGImage?)?, exact: @escaping () -> CGImage?) {
        begin()
        heldMakeExact = nil
        proxyPending = false
        guard let proxy else {
            heldExact = nil
            queueExact(exact)
            return
        }
        heldExact = exact
        queueProxy(proxy)
    }

    /// Queues `proxy` now (as `request(proxy:exact:)` does). `makeExact`
    /// runs on main once this generation's proxy has been delivered (at once
    /// when proxy is nil) AND the exact renderer is idle, only if the
    /// generation is still current; its non-nil result is queued as this
    /// generation's exact, nil (a refusal) queues nothing and shows no interim
    /// afterwards. A newer request, `supersede()` or `cancel()` drops a
    /// not-yet-run makeExact, so a superseded exact has returned before the
    /// next one is planned and reserved.
    func request(proxy: (() -> CGImage?)?, makeExact: @escaping () -> (() -> CGImage?)?) {
        begin()
        heldExact = nil
        heldMakeExact = makeExact
        proxyPending = proxy != nil
        if let proxy { queueProxy(proxy) }
        runHeldMakeExact()
    }

    /// A proxy for the CURRENT generation whose source became available after
    /// the request; its exact is already queued. No-op once that exact landed.
    func lateProxy(_ proxy: @escaping () -> CGImage?) {
        guard !exactLanded else { return }
        queueProxy(proxy)
    }

    /// Ends the current generation without starting another: anything still
    /// queued for it is dropped, its held exact never runs (releasing what it
    /// retains), and no interim is shown until the next request. A render in
    /// flight finishes and may land as that request's interim; the queues'
    /// deadline is kept. Called before a request is planned, so one refused
    /// before it reaches `request` shows nothing stale.
    func supersede() {
        generation &+= 1
        latest.set(generation)
        showsInterims = false
        heldExact = nil
        heldMakeExact = nil
        proxyRenderer.dropPending(keepingDeadline: true)
        exactRenderer.dropPending(keepingDeadline: true)
    }

    /// Also drops a held, not-yet-queued exact closure (and what it retains).
    func cancel() {
        heldExact = nil
        heldMakeExact = nil
        showsInterims = false
        exactQueued = nil
        restTimer?.invalidate()
        restTimer = nil
        proxyRenderer.cancel()
        exactRenderer.cancel()
    }

    /// Main only: returns once neither stage has a render in flight.
    func waitUntilIdle() {
        proxyRenderer.waitUntilIdle()
        exactRenderer.waitUntilIdle()
    }

    /// A new generation whose request stands, and the rest rule re-armed.
    private func begin() {
        generation &+= 1
        latest.set(generation)
        exactLanded = false
        showsInterims = true
        restTimer?.invalidate()
        let timer = Timer(timeInterval: PreviewRenderer.debounceDelay, repeats: false) { [weak self] _ in
            self?.rested()
        }
        RunLoop.main.add(timer, forMode: .common)
        restTimer = timer
    }

    /// The rest rule: the requests rested while the current generation's
    /// `makeExact` waits on an older exact in flight, so that exact is
    /// cancelled and the newest one is planned as soon as it returns.
    private func rested() {
        restTimer = nil
        guard heldMakeExact != nil, exactRenderer.isRendering else { return }
        cancelExactInFlight()
    }

    /// Cancels the exact in flight once (`exactQueued` nil means it already
    /// was). A nil `cancelCompute` (`ByteFilterPreview`, which cancels its own
    /// control per request) makes this a no-op.
    private func cancelExactInFlight() {
        guard exactQueued != nil else { return }
        exactQueued = nil
        exactRenderer.cancelCompute?()
    }

    private func runHeldMakeExact() {
        guard !proxyPending, !exactRenderer.isRendering, let make = heldMakeExact else { return }
        heldMakeExact = nil
        if let exact = make() { queueExact(exact) } else { showsInterims = false }
    }

    private func queueProxy(_ proxy: @escaping () -> CGImage?) {
        let generation = generation, delivery = proxyDelivery, latest = latest
        proxyRenderer.request {
            delivery.set(generation)
            return latest.value == generation ? proxy() : nil
        }
    }

    private func queueExact(_ exact: @escaping () -> CGImage?) {
        let generation = generation, delivery = exactDelivery, latest = latest
        exactQueued = generation
        exactRenderer.request {
            delivery.set(generation)
            return latest.value == generation ? exact() : nil
        }
    }

    /// Every `onProxy` delivery. The outranked rule first: an exact in flight
    /// older than this picture (`exactQueued` below its generation) could
    /// never be shown after it, so it is cancelled before the delivery.
    private func showProxy(_ image: CGImage, generation landed: UInt64, exact: Bool) {
        if exactRenderer.isRendering, let queued = exactQueued, queued < landed {
            cancelExactInFlight()
        }
        shown = (landed, exact)
        onProxy?(image)
    }

    /// An older generation's landing: shown as an interim under the class
    /// doc's rule, or dropped.
    private func showInterim(_ image: CGImage?, generation landed: UInt64, exact: Bool) {
        guard let image, showsInterims, !exactLanded,
              landed > shown.generation || (landed == shown.generation && exact && !shown.exact)
        else { return }
        showProxy(image, generation: landed, exact: exact)
    }

    private func proxyLanded(_ image: CGImage?) {
        let landed = proxyDelivery.value
        guard landed == generation else {
            showInterim(image, generation: landed, exact: false)
            return
        }
        if let image, !exactLanded { showProxy(image, generation: landed, exact: false) }
        if let exact = heldExact {
            heldExact = nil
            queueExact(exact)
        }
        proxyPending = false
        runHeldMakeExact()
    }

    private func exactArrived(_ image: CGImage?) {
        let landed = exactDelivery.value
        guard landed == generation else {
            showInterim(image, generation: landed, exact: true)
            return
        }
        exactLanded = true
        shown = (landed, true)
        onRender?(image)
    }
}

/// The reduced picture an 8-bit adjustment drag shows before its full render
/// (`PreviewRenderer`'s interim): a new or edited adjustment layer's stack
/// through the regional compositor at `ProxyScale`'s divisor, or a destructive
/// adjustment's op on a reduced capture. Apply never sees one: the full render
/// at rest is the op Apply commits.
enum AdjustmentInterim {
    /// `ProxyScale`'s divisor for `doc`'s canvas; nil for a high-depth
    /// document or one at or below `ProxyScale.minCanvasPixels`, which
    /// previews at full size only.
    static func divisor(for doc: RasterDocument?) -> Int? {
        guard let doc, !doc.isHighDepth else { return nil }
        return ProxyScale(width: doc.width, height: doc.height)?.divisor
    }

    /// `doc`'s whole canvas through the regional compositor at `divisor` (a
    /// preview only). A stack the core does not evaluate regionally refuses by
    /// name, and then the full flattened image is answered instead, so the
    /// interim is never nil for a document the full path renders.
    static func composite(_ doc: RasterDocument?, divisor: Int, maxOutputBytes: UInt64) -> RasterImage? {
        guard let doc else { return nil }
        let region = RegionRenderRequest(x: 0, y: 0, width: doc.width, height: doc.height,
                                         previewDivisor: divisor)
        if let reduced = try? doc.renderRegion(region, maxOutputBytes: maxOutputBytes) { return reduced }
        return doc.flattened()
    }

    /// A destructive sheet's reduced capture (`OperationCapture.proxy`), built
    /// once off main; nil at or below `ProxyScale.minCanvasPixels`.
    static func reducedCapture(of capture: OperationCapture?) -> ProxySourceLoader<OperationCapture>? {
        guard let capture, !capture.doc.isHighDepth,
              let scale = ProxyScale(width: capture.doc.width, height: capture.doc.height)
        else { return nil }
        return ProxySourceLoader(build: { try capture.proxy(scale) }, onReady: {})
    }

    /// `params` on a capture `factor` times smaller: Shadows/Highlights'
    /// `radius` is divided by it, so the interim looks like the full-size
    /// result; every other value is kept.
    static func reducedParams(_ params: [String: Any], op: AdjustmentLayerOp,
                              factor: Double) -> [String: Any] {
        guard op == .shadowsHighlights, factor > 0,
              let radius = (params["radius"] as? NSNumber)?.doubleValue else { return params }
        var reduced = params
        reduced["radius"] = radius / factor
        return reduced
    }
}

/// The serial utility queue every proxy source is built on.
private let proxySourceQueue = DispatchQueue(label: "com.kgalligan.doctored.preview-proxy", qos: .utility)

/// A built proxy source on its way from the build queue to main, and whether
/// its loader was discarded. The value waits here, not in the main hop's
/// closure, so nothing but the loader keeps it alive once the build returns.
private final class ProxySourceSlot<Source> {
    private let lock = NSLock()
    private var built: Source?
    private var discarded = false

    var isDiscarded: Bool { lock.lock(); defer { lock.unlock() }; return discarded }

    /// Keeps `value` unless the loader was discarded (then it is dropped).
    func set(_ value: Source) {
        lock.lock()
        if !discarded { built = value }
        lock.unlock()
    }

    func take() -> Source? {
        lock.lock(); defer { lock.unlock() }
        let value = built
        built = nil
        return value
    }

    func discard() {
        lock.lock()
        discarded = true
        built = nil
        lock.unlock()
    }
}

/// Builds a sheet's proxy source once, off main, and publishes it on main.
/// `onReady` runs on main, on success only; a failed build leaves `source`
/// nil, and every request then runs its exact stage alone. The built value
/// crosses to main in a lock-guarded slot the loader owns, which the main hop
/// empties: a loader released or discarded while it builds frees its product
/// when the build returns.
final class ProxySourceLoader<Source> {
    /// Main only.
    private(set) var source: Source?
    private let slot = ProxySourceSlot<Source>()

    init(build: @escaping () throws -> Source, onReady: @escaping () -> Void) {
        let slot = slot
        let publish: () -> Void = { [weak self] in
            guard let self, let built = self.slot.take() else { return }
            self.source = built
            onReady()
        }
        let alive: () -> Bool = { [weak self] in self != nil }
        proxySourceQueue.async {
            guard alive(), !slot.isDiscarded, let built = try? build() else { return }
            guard alive() else { return }
            slot.set(built)
            DispatchQueue.main.async(execute: publish)
        }
    }

    /// Main only: returns once the build has returned (its publication
    /// still hops to main).
    func waitUntilBuilt() { proxySourceQueue.sync {} }

    /// Main only. Returns once the build has returned, drops what it built and
    /// `source`; `onReady` never runs afterwards.
    func discard() {
        slot.discard()
        proxySourceQueue.sync {}
        source = nil
    }
}

/// A sheet's proxy stage, cancelled when the sheet's preview ends (Apply's
/// drain, Cancel): the run in flight is cancelled through the control it
/// recorded, and every later run returns nil without running, so Apply never
/// waits out a proxy. Not cancelled per request: an older proxy in flight still
/// lands as an interim during a drag (`StagedPreview`). One slot, because a
/// stage's proxies run one at a time on its `StagedPreview` proxy queue.
final class ProxyStageCancel {
    private let lock = NSLock()
    private var cancelled = false
    private var running: RasterJobControl?

    var isCancelled: Bool { lock.lock(); defer { lock.unlock() }; return cancelled }

    /// Main. Terminal: the stage never runs again.
    func cancel() {
        lock.lock()
        cancelled = true
        let control = running
        lock.unlock()
        control?.cancel()
    }

    /// The proxy queue: `body`, with `control` recorded while it runs so
    /// `cancel()` reaches it; nil without calling `body` once cancelled.
    func run(control: RasterJobControl?, _ body: () -> CGImage?) -> CGImage? {
        lock.lock()
        guard !cancelled else { lock.unlock(); return nil }
        running = control
        lock.unlock()
        defer { lock.lock(); running = nil; lock.unlock() }
        return body()
    }
}

/// The 8-bit slider-sheet preview: a proxy (when the sheet is proxied and the
/// canvas is large enough), then the exact preview under a fresh single-use
/// `RasterJobControl`. A new request cancels the previous exact's control, so a
/// superseded `dr_image_filter_op` stops in the core and skips its flatten.
/// With `reserve` the exact is planned and reserved on main first, and a
/// refused reservation is reported through `onRefusal` instead of running.
/// A non-nil `display` sizes the proxy from the canvas as shown (`ProxyScale`'s
/// displayed initializer, whose nil means no proxy); nil keeps the quarter
/// megapixel. Each proxy runs under a fresh control in `proxyStage`, which
/// `cancel()` cancels.
final class ByteFilterPreview {
    /// Both stages deliver here.
    var onRender: ((CGImage?) -> Void)?
    /// Main: a reserved exact's refusal sentence, or nil once one is admitted.
    var onRefusal: ((String?) -> Void)?
    let proxyStage = ProxyStageCancel()
    private let capture: OperationCapture?
    private let staged = StagedPreview()
    private var scale: ProxyScale?
    private var loader: ProxySourceLoader<OperationCapture>?
    private var control: RasterJobControl?
    private var latestProxyOp: ((RasterImage, Double, RasterJobControl?) -> RasterImage?)?
    /// The current request's exact was refused; a late proxy is not shown over it.
    private var refused = false

    /// Whether a proxy stage runs: the sheet is proxied and the canvas is above
    /// `minCanvasPixels`.
    var isProxied: Bool { scale != nil }

    /// The proxy's size and factor; nil when no proxy stage runs.
    var proxyScale: ProxyScale? { scale }

    init(capture: OperationCapture?, proxied: Bool, minCanvasPixels: Int = ProxyScale.minCanvasPixels,
         display: ProxyDisplay? = nil) {
        self.capture = capture
        staged.onRender = { [weak self] image in self?.onRender?(image) }
        staged.onProxy = { [weak self] image in self?.onRender?(image) }
        guard proxied, let capture else { return }
        let width = capture.doc.width, height = capture.doc.height
        let sized: ProxyScale?
        if let display {
            sized = ProxyScale(width: width, height: height, display: display, minCanvasPixels: minCanvasPixels)
        } else {
            sized = ProxyScale(width: width, height: height, minCanvasPixels: minCanvasPixels)
        }
        guard let scale = sized else { return }
        self.scale = scale
        loader = ProxySourceLoader(build: { try capture.proxy(scale) },
                                   onReady: { [weak self] in self?.proxyReady() })
    }

    /// `op` is the exact filter, handed the request's control (nil when one
    /// could not be made); `proxyOp` the same filter on the proxy, handed the
    /// scale factor and the proxy run's own control (`proxyStage`), which also
    /// lifts the uncontrolled `filter_op`'s work ceiling. A filter whose kernel
    /// cannot be cancelled ignores the control and still skips the flatten once
    /// cancelled.
    ///
    /// `reserve` nil is the unreserved request. Otherwise the exact is
    /// made on main through `staged.request(proxy:makeExact:)`, after a
    /// superseded exact has returned: `reserve(capture)` succeeding makes the
    /// reservation's control the exact's (the next request cancels it), runs
    /// the exact inside `reservation.run` and reports `onRefusal?(nil)`; a
    /// throw clears the preview (`onRender?(nil)`), reports the sentence and
    /// runs no exact.
    func request(op: @escaping (RasterImage, RasterJobControl?) -> RasterImage?,
                 proxyOp: ((RasterImage, Double, RasterJobControl?) -> RasterImage?)?,
                 reserve: ((OperationCapture) throws -> SelectionWorkBudget.Reservation)? = nil) {
        guard let capture else { return }
        control?.cancel()
        latestProxyOp = proxyOp
        refused = false
        guard let reserve else {
            let control = try? RasterJobControl()
            self.control = control
            staged.request(proxy: proxyWork(proxyOp),
                           exact: { capture.preview(control: control) { op($0, control) } })
            return
        }
        control = nil
        staged.request(proxy: proxyWork(proxyOp)) { [weak self] in
            self?.reservedExact(op, capture: capture, reserve: reserve)
        }
    }

    func cancel() {
        proxyStage.cancel()
        control?.cancel()
        control = nil
        latestProxyOp = nil
        onRender = nil
        onRefusal = nil
        staged.cancel()
    }

    /// Main thread: `cancel()`, then returns once no stage is in flight
    /// and the proxy source build has returned, so the preview's reservation
    /// is released before Apply admits its own plan.
    func drain() {
        cancel()
        staged.waitUntilIdle()
        loader?.waitUntilBuilt()
    }

    private func reservedExact(
        _ op: @escaping (RasterImage, RasterJobControl?) -> RasterImage?, capture: OperationCapture,
        reserve: (OperationCapture) throws -> SelectionWorkBudget.Reservation
    ) -> (() -> CGImage?)? {
        do {
            let reservation = try reserve(capture)
            control = reservation.control
            onRefusal?(nil)
            return { reservation.run { control in capture.preview(control: control) { op($0, control) } } }
        } catch {
            refused = true
            onRender?(nil)
            onRefusal?(error.localizedDescription)
            return nil
        }
    }

    /// Each run makes a fresh single-use control, as the unreserved exact's.
    private func proxyWork(
        _ proxyOp: ((RasterImage, Double, RasterJobControl?) -> RasterImage?)?
    ) -> (() -> CGImage?)? {
        guard let proxyOp, let source = loader?.source, let factor = scale?.factor else { return nil }
        let stage = proxyStage
        return {
            let control = try? RasterJobControl()
            return stage.run(control: control) {
                source.preview(control: control) { proxyOp($0, factor, control) }
            }
        }
    }

    /// The opening request (and any made while the source was building) gets
    /// its proxy now, on the proxy queue; its queued exact is left alone.
    private func proxyReady() {
        guard !refused else { return }
        if let work = proxyWork(latestProxyOp) { staged.lateProxy(work) }
    }
}

extension OperationCapture {
    /// The same capture on a `scale`-reduced copy of the document: the layer,
    /// target and preview base are kept, the document is reduced with the
    /// document resize (bilinear) and the selection coverage with the same
    /// kernel (`dr_selection_resize`), so it still fits the proxy canvas.
    func proxy(_ scale: ProxyScale) throws -> OperationCapture {
        guard let reduced = try doc.resized(w: scale.width, h: scale.height, filter: DR_FILTER_BILINEAR)
        else { throw DoctoredCoreError(message: "Could not reduce the document for a preview proxy.") }
        let coverage = try selection.map {
            try RasterImage.resizingSelection($0, width: doc.width, height: doc.height,
                                              toWidth: scale.width, toHeight: scale.height)
        }
        guard let proxy = OperationCapture(doc: reduced, layerIndex: layerIndex, target: target,
                                           selection: coverage, previewBase: previewBase)
        else { throw DoctoredCoreError(message: "The preview proxy could not capture its target.") }
        return proxy
    }
}

/// The 16-bit proxy source: a typed `scale`-reduced facade, the captured layer
/// and the selection's coverage reduced through `dr_selection_resize` and
/// promoted ×257, so a proxy edit is the same selected-filter request the
/// exact preview runs, on a smaller document.
struct PrecisionProxySource {
    let facade: RasterDocument
    let layer: Int
    let coverage: PrecisionScalarBuffer?
    let scale: ProxyScale

    /// Off main: the typed resize plans and reserves its own work.
    init(_ capture: PrecisionEditorCapture, scale: ProxyScale) throws {
        guard let reduced = try capture.facade.resized(w: scale.width, h: scale.height,
                                                       filter: DR_FILTER_BILINEAR)
        else { throw DoctoredCoreError(message: "Could not reduce the document for a preview proxy.") }
        facade = reduced
        layer = capture.layer
        let width = capture.facade.width, height = capture.facade.height
        coverage = try capture.selection.map { selection in
            let bytes = try RasterImage.resizingSelection(selection.maskBytes(), width: width, height: height,
                                                          toWidth: scale.width, toHeight: scale.height)
            return try PrecisionScalarBuffer(samples: bytes.map { UInt16($0) * 257 },
                                             width: scale.width, height: scale.height)
        }
        self.scale = scale
    }

    /// Main: plans the edit and reserves its preview scratch (both main-only);
    /// the returned work runs on the proxy queue as its reservation's own lease,
    /// under `stage` with the reservation's control.
    func previewWork(filter: String, params: [String: Any],
                     stage: ProxyStageCancel) throws -> () -> CGImage? {
        guard let source = facade.precision else {
            throw DoctoredCoreError(message: "The preview proxy is not a high-depth document.")
        }
        // A proxy is only built for a layer target (`prepareProxy`).
        let params = try FilterFrame.kernelParameters(filter, params, target: .layer)
        let request = try SelectedAdjustment.request(layer: layer, filter: filter, params: params)
        let edit = try PrecisionCapturedEdit(source, operation: .selected(request: request, coverage: coverage))
        let display = try facade.projectionScratchEstimate()
        let reservation = try SelectionWorkBudget.reservePreview(
            bytes: edit.previewReservationBytes(display: display), outputBytes: 0)
        return {
            reservation.runAsOwnLease { token in
                stage.run(control: token) {
                    do {
                        let result = try edit.compute(control: token) ?? edit.source
                        guard !token.isCancelled else { return nil }
                        return PreparedDocumentEdit(try RasterDocument(precision: result)).preview
                    } catch { return nil }
                }
            }
        }
    }
}
