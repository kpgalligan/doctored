import AppKit

// The local develop session owns its cumulative operation lease, cache and one coalescing worker;
// previews use queried native scratch, including effective feather. Apply publishes the exact
// prepared source once after original source/selection validation. Cancel/owner close clear visible
// and cached references immediately; parked tasks retain needed immutable inputs only until mailbox
// drain. While a control moves at Fit, an eligible request develops on the kept pick of the last
// exact base instead (`RawDevelopProxy.swift`); its frame is never Apply's, and every other request
// keeps the exact path's cancel and deadline, because a camera decode cannot be cancelled. An edit
// that fails, its admission refused included, is taken back and the last list that landed is
// developed again (`failed`), so no edit leaves the card stuck on an error.

struct RawLocalDevelopResult {
    let document: RasterDocument
    let settings: RawDevelopSettings
    let operations: [[String: Any]]
    let retainedPayload: PrecisionEditPayload
}

/// One immutable original and one coalescing worker. Coverage and camera edits
/// share the production pipeline; viewport changes reuse its exact candidate.
final class RawLocalDevelopSession {
    private struct Request {
        let generation: UInt64
        let revision: UInt64
        let settings: RawDevelopSettings
        let operations: [[String: Any]]
        let viewport: RawDevelopViewport
        let selected: String?
        let overlay: Bool
        let canonicalEditing: Bool
        /// The candidate at its revision is reused: only the view changes.
        let redisplay: Bool
        /// The whole proxy eligibility, decided in `request` (`RawDevelopProxy`).
        let proxy: Bool
        /// `RawDevelopProxy.baseKey` of this request, nil when it cannot be made.
        let key: String?

        /// This request as an exact one.
        var exact: Request {
            Request(generation: generation, revision: revision, settings: settings,
                operations: operations, viewport: viewport, selected: selected, overlay: overlay,
                canonicalEditing: canonicalEditing, redisplay: redisplay, proxy: false, key: key)
        }
    }
    /// Which local's overlay a frame carries, and whether it carries one.
    private struct OverlayKey: Equatable {
        let selected: String?
        let overlay: Bool
    }
    private struct Candidate {
        let revision: UInt64
        let document: RasterDocument
        let state: RawLocalState
        let before: RawDevelopInspectionSource
        let after: RawDevelopInspectionSource
        let editing: RawDevelopInspectionSource
        /// The base development a range's overlay reads: a handle to the one the evaluation
        /// already made (the session cache holds it too), dropped with the candidate.
        let base: RasterDocument?
    }
    private struct Rendered {
        /// The exact candidate; nil for a proxy.
        let candidate: Candidate?
        let frame: RawDevelopPreviewFrame
        let overlay: CGImage?
        /// The pick an exact job made of its base, under the request's key.
        let kept: RawDevelopProxy.Base?
        /// A proxy job's result.
        let proxy: RawDevelopProxy.Result?
    }
    let source: RasterDocument
    let layer: Int
    private(set) var state: RawLocalState
    /// The state the session opened on; the source is immutable, so every request reads it.
    private let captured: RawLocalState
    /// The Fit divisor of the source (`RawDevelopProxy.divisor`); 1 means no proxy.
    private let divisor: Int
    /// The saved master's inspection source of the last exact result, which a proxy frame's
    /// Before side shows and an exact job reuses once a proxy dropped the candidate.
    private var savedBefore: RawDevelopInspectionSource?
    /// The kept pick of the last exact base, and the captured masks at its size.
    private var proxyBase: RawDevelopProxy.Base?
    private var proxyMasks: [RasterRawLocalMask]?
    /// The last request's `RawDevelopProxy.heldValues`; nil before one, or when it threw.
    private var heldValues: [String: Double]?
    /// The active job runs as a proxy.
    private var activeProxy = false
    /// The frame on screen is a proxy's.
    private(set) var showsProxy = false
    /// Exact evaluations and proxy developments started, for the probes.
    private(set) var exactDevelops = 0
    private(set) var proxyDevelops = 0
    /// A proxy's frame; `onFrame` is the exact one's.
    var onProxyFrame: ((RawDevelopPreviewFrame) -> Void)?
    /// The newest request is a proxy.
    var requestsProxy: Bool { (pending ?? active)?.proxy == true }
    private(set) var operations: [[String: Any]] = []
    private(set) var result: RawLocalDevelopResult?
    private let id = UUID()
    private let cache = RawLocalVariantCache()
    private let payload: PrecisionEditPayload
    private var candidate: Candidate?
    private var pending: Request?
    private var active: Request?
    private var task: WorkerTask<Rendered>?
    private var control: RasterJobControl?
    private var timer: Timer?
    private var deadline = Date.distantPast
    private var generation: UInt64 = 0
    private var revision: UInt64 = 0
    private var globalReviewedRevision: UInt64?
    private var settings = RawDevelopSettings()
    private var totalDabs = 0
    /// The operations, and their dab count, of the last exact evaluation that landed; none when
    /// the session opens and after Reset. A failed edit goes back to them (`failed`).
    private var landed: (operations: [[String: Any]], dabs: Int) = ([], 0)
    /// How many leading entries of `operations` a successful evaluation has included. A
    /// generating operation (a Subject or People mask) that refuses at an index below it was
    /// already previewed, so it is kept; at or above it this is its first run and it is dropped
    /// (`RawLocalGenerated.dropping`).
    private var previewed: Int { landed.operations.count }
    /// The sentence of a dropped generation or of an edit taken back, shown ahead of each ready
    /// status until the next operation or Reset.
    private var notice: String?
    /// The key of the request whose frame `onFrame` last presented.
    private var shownOverlay: OverlayKey?
    private var closed = false
    private static var activeSessions: [UUID: RawLocalDevelopSession] = [:]
    var onFrame: ((RawDevelopPreviewFrame, CGImage?, RawLocalState) -> Void)?
    var onStatus: ((String, Bool) -> Void)?
    /// True while a newer frame is waiting or developing.
    var isUpdating: Bool { !closed && (pending != nil || task != nil) }
    /// The status line while the operations or settings develop again; a
    /// view-only change says `RawDevelopPreviewSession.redisplayStatus`.
    static let developingStatus = "Updating native RAW development…"
    /// Appended to the refusal an edit was taken back for (`failed`).
    static let takenBack = " · The last edit was taken back."
    /// True while the newest request only redraws the current candidate
    /// (Fit or 100%, a pan, Clipping, the selected local or Mask overlay).
    var isRedisplay: Bool { !closed && (pending ?? active)?.redisplay == true }
    /// True while that redraw keeps the local and Mask overlay of the frame
    /// on screen, so its overlay still describes the kept frame.
    var keepsOverlay: Bool {
        guard isRedisplay, let request = pending ?? active else { return false }
        return shownOverlay == OverlayKey(selected: request.selected, overlay: request.overlay)
    }
    var canApply: Bool {
        guard let candidate else { return false }
        let optics = candidate.state.descriptor.recipe.sourceGeometry
        return optics == nil || optics?.isNeutral == true || globalReviewedRevision == revision
    }

    init(source: RasterDocument, layer: Int) throws {
        self.source = source; self.layer = layer
        state = try RawLocalWork.state(source, layer: layer)
        captured = state
        divisor = RawDevelopProxy.divisor(width: state.width, height: state.height)
        // Dictionary/NSNumber storage and bounded JSON temporaries are covered
        // before any gesture arrays are retained. No pixel buffer is allocated.
        payload = try PrecisionEditPayload.admitted(bytes: UInt64(RawLocalWork.maximumOperationBytes) * 128 + 4 * 1024 * 1024)
    }

    func append(_ operation: [String: Any], dabs: Int = 0) throws {
        guard !closed, totalDabs + dabs <= RawLocalWork.maximumDabs else {
            throw DoctoredCoreError(message: "This Develop session exceeds its brush-dab limit. Apply and reopen before another stroke; no partial stroke was added.")
        }
        var desired = operations
        if operation["op"] as? String == "update", desired.last?["op"] as? String == "update",
           operation["id"] as? String == desired.last?["id"] as? String {
            // UI updates contain the complete selected node's control values;
            // keeping the last slider position avoids recording drag samples.
            desired[desired.count - 1] = operation
        } else { desired.append(operation) }
        let encoded = try JSONSerialization.data(withJSONObject: desired, options: [.sortedKeys])
        guard desired.count <= RawLocalWork.maximumOperations,
              encoded.count <= RawLocalWork.maximumOperationBytes else {
            throw DoctoredCoreError(message: "This Develop session exceeds its bounded Action payload. Apply and reopen before more edits; no partial operation was added.")
        }
        if encoded == (try JSONSerialization.data(withJSONObject: operations, options: [.sortedKeys])) { return }
        // The in-place replace above only ever swaps an `update`, never a generating operation,
        // so `previewed` still counts operations an evaluation included.
        operations = desired; totalDabs += dabs
        revision &+= 1; result = nil; notice = nil
    }

    func reset() {
        operations = []; totalDabs = 0; revision &+= 1; result = nil
        landed = ([], 0); notice = nil
    }

    /// A generation that produced no mask. On its first run the operation is dropped and the
    /// request evaluated again without it. One that an evaluation already included (a global
    /// control moved to a setting whose base gives Vision nothing) keeps the whole list: the
    /// status says so, Apply stays off, and the next request evaluates the same list.
    private func refused(_ refusal: RawLocalGenerationRefusal, request failed: Request) {
        guard let kept = RawLocalGenerated.dropping(refusal, from: operations, previewed: previewed) else {
            onStatus?(refusal.message + RawLocalGenerated.keptSuffix, false)
            return
        }
        operations = kept; revision &+= 1; result = nil; notice = refusal.message
        request(settings: failed.settings, viewport: failed.viewport, selected: failed.selected,
            overlay: failed.overlay, canonicalEditing: failed.canonicalEditing)
        // After `request`, whose own progress line would otherwise replace the sentence.
        onStatus?(refusal.message, false)
    }

    /// The newest exact request failed for any other reason: its admission was refused for
    /// working memory, the core refused a mask command, a stage threw. When its operations are
    /// not the last ones that landed, they go back to those, which are developed again with the
    /// failure's sentence on the status line. Without that a refused stroke or new local would
    /// strand the card: the canvas, the list and Apply wait for a ready frame, and no later event
    /// asks again as a dragged slider does. With nothing to take back (a global setting, a view
    /// change, or those operations failing too) the error stands until a control changes.
    private func failed(_ error: Error, request failed: Request) {
        guard !(operations as NSArray).isEqual(to: landed.operations) else {
            onStatus?(error.localizedDescription, false)
            return
        }
        let sentence = error.localizedDescription + Self.takenBack
        operations = landed.operations; totalDabs = landed.dabs
        revision &+= 1; result = nil; notice = sentence
        request(settings: failed.settings, viewport: failed.viewport, selected: failed.selected,
            overlay: failed.overlay, canonicalEditing: failed.canonicalEditing)
        onStatus?(sentence, false)
    }

    /// `moving`: a control is being dragged (`RawDevelopWindowController.controlMoving`). Such a
    /// request develops on the kept pick (a proxy) when every rule of `RawDevelopProxy` allows
    /// it, all decided here; a proxy throttles on a pending proxy's deadline and never cancels an
    /// active proxy. Every other request, moving or not, is the exact one: it cancels an active
    /// job at another revision and waits 0.12 s after the last change.
    func request(settings: RawDevelopSettings, viewport: RawDevelopViewport,
                 selected: String?, overlay: Bool, canonicalEditing: Bool = false,
                 moving: Bool = false) {
        assert(Thread.isMainThread)
        guard !closed else { return }
        if self.settings != settings { self.settings = settings; revision &+= 1 }
        let redisplay = reusable(revision: revision, overlay: overlay) != nil
        let key = try? RawDevelopProxy.baseKey(captured, settings: settings)
        let next = (try? captured.descriptor.recipe.updating(settings)).map {
            RawDevelopProxy.heldValues(recipe: $0, operations: operations, nodes: captured.nodes)
        }
        let held = next.flatMap { next in heldValues.map { RawDevelopProxy.holds($0, next) } } ?? true
        heldValues = next
        var proxy = RawDevelopProxy.admits(moving: moving, redisplay: redisplay, viewport: viewport,
            divisor: divisor, before: savedBefore != nil, held: held, key: key, kept: proxyBase?.key)
        if proxy, let key {
            proxy = RawDevelopProxy.runs(captured: captured, settings: settings,
                operations: operations, key: key, cache: cache)
        } else { proxy = false }
        generation &+= 1
        let throttled = proxy && pending?.proxy == true
        pending = Request(generation: generation, revision: revision, settings: settings,
            operations: operations, viewport: viewport, selected: selected, overlay: overlay,
            canonicalEditing: canonicalEditing, redisplay: redisplay, proxy: proxy, key: key)
        if proxy {
            if active?.revision != revision && !activeProxy { control?.cancel() }
            if !throttled { deadline = Date().addingTimeInterval(0.12) }
        } else {
            if active?.revision != revision { control?.cancel() }
            deadline = Date().addingTimeInterval(0.12)
            showsProxy = false
        }
        result = nil
        let status = redisplay ? RawDevelopPreviewSession.redisplayStatus
            : proxy && showsProxy ? RawDevelopProxy.status : Self.developingStatus
        onStatus?(status, false)
        keepPolling()
    }

    func cancel() {
        assert(Thread.isMainThread)
        closed = true; pending = nil; result = nil; candidate = nil; shownOverlay = nil
        showsProxy = false; savedBefore = nil; proxyBase = nil; proxyMasks = nil
        onFrame = nil; onProxyFrame = nil; onStatus = nil; control?.cancel(); cache.clear()
        if task == nil { stopPolling() }
    }

    private func keepPolling() {
        Self.activeSessions[id] = self
        guard timer == nil else { return }
        let timer = Timer(timeInterval: 0.02, repeats: true) { [weak self] _ in self?.poll() }
        self.timer = timer
        RunLoop.main.add(timer, forMode: .common)
        RunLoop.main.add(timer, forMode: .modalPanel)
    }
    private func stopPolling() {
        timer?.invalidate(); timer = nil
        if closed { cache.clear() }
        Self.activeSessions.removeValue(forKey: id)
    }

    /// The candidate a request at `revision` reuses instead of evaluating again,
    /// or nil; `poll`'s comment where it reads this gives the rule.
    private func reusable(revision: UInt64, overlay: Bool) -> Candidate? {
        if let candidate, candidate.revision == revision,
           !overlay || candidate.base != nil
               || !candidate.state.nodes.contains(where: { $0.range != nil }) {
            return candidate
        }
        return nil
    }

    /// An exact job's result: the candidate, and at the current generation the frame, the state
    /// and Apply's result.
    private func finished(_ value: Rendered, candidate exact: Candidate, request: Request?) {
        savedBefore = exact.before
        if request?.revision == revision {
            candidate = exact; landed = (operations, totalDabs)
        }
        guard request?.generation == generation, let request else { return }
        state = exact.state
        if !request.canonicalEditing { globalReviewedRevision = revision }
        result = RawLocalDevelopResult(document: exact.document,
            settings: request.settings, operations: request.operations, retainedPayload: payload)
        shownOverlay = OverlayKey(selected: request.selected, overlay: request.overlay)
        onFrame?(value.frame, value.overlay, state)
        let float = exact.state.descriptor.recipe.isLinearFloat
        let ready = canApply
            ? (float ? "32-bit float preview ready · Apply uses this exact result"
                : "Native development ready · Apply uses this exact result")
            : "Showing the masks before lens corrections · check the Global tab before Apply"
        onStatus?(notice.map { "\($0) · \(ready)" } ?? ready, true)
    }

    /// A proxy job's result. It is shown while it is the newest request or only another proxy
    /// waits behind it (the control is still moving); it leaves the state, the candidate, Apply's
    /// result and what was previewed alone.
    private func finished(proxy: RawDevelopProxy.Result, frame: RawDevelopPreviewFrame,
                          request: Request?) {
        proxyMasks = proxy.masks
        guard let request, request.generation == generation || pending?.proxy == true else { return }
        shownOverlay = nil; showsProxy = true
        onProxyFrame?(frame)
        onStatus?(RawDevelopProxy.status, false)
    }

    /// A proxy job's failure, handled before and never by the exact path's refusal branch, so a
    /// generated local is never dropped for it. A cancel does nothing; anything else drops the
    /// pick, so later moving requests take the exact path until an exact develop keeps one, and
    /// the newest request develops again exactly.
    private func proxyFailed(_ error: Error, request: Request?) {
        guard !(error is JobCancelled) else { return }
        proxyBase = nil; proxyMasks = nil; showsProxy = false
        guard let request, request.generation == generation else { return }
        pending = request.exact
        deadline = Date().addingTimeInterval(0.12)
        onStatus?(Self.developingStatus, false)
    }

    private func poll() {
        if let task, let completed = task.take() {
            self.task = nil; control = nil
            let request = active; active = nil
            let ranProxy = activeProxy; activeProxy = false
            if !closed {
                switch completed {
                case .success(let value):
                    if let kept = value.kept { proxyBase = kept }
                    if let proxy = value.proxy {
                        finished(proxy: proxy, frame: value.frame, request: request)
                    } else if let exact = value.candidate {
                        finished(value, candidate: exact, request: request)
                    }
                case .failure(let error) where ranProxy:
                    proxyFailed(error, request: request)
                case .failure(let error):
                    if request?.generation == generation, let request {
                        showsProxy = false
                        if let refusal = error as? RawLocalGenerationRefusal {
                            refused(refusal, request: request)
                        } else { failed(error, request: request) }
                    }
                }
            }
        }
        if closed { if task == nil { stopPolling() }; return }
        guard task == nil, let request = pending, Date() >= deadline else {
            if task == nil && pending == nil { stopPolling() }
            return
        }
        guard !BackgroundWork.occupied else { return }
        pending = nil
        do {
            // A range's overlay reads the base development. The evaluation is told the overlay is
            // on (`needsBase`) and narrows that by the nodes it applies, never by the last
            // displayed state: after Reset those nodes are the saved ones, which may hold a range
            // the displayed state no longer does. A candidate at this revision already holds
            // those nodes, so it is evaluated again only when they hold a range and it was made
            // without a base (nothing had changed while the overlay was off).
            let known = reusable(revision: request.revision, overlay: request.overlay)
            // A proxy request runs as an exact one when a candidate already answers it or the
            // kept pick is not of its camera key (`RawDevelopProxy`).
            let proxyBase = request.proxy && known == nil && self.proxyBase?.key == request.key
                ? self.proxyBase : nil
            let previousBefore = candidate?.before ?? savedBefore
            // A superseded candidate is not held beside the new evaluation, nor beside a proxy.
            if known == nil { candidate = nil }
            let plan = known == nil ? try RawLocalWork.request(source: source, layer: layer,
                settings: request.settings, operations: request.operations, cache: cache,
                captured: captured) : nil
            var displayScratch: UInt64 = 64 * 1024 * 1024
            if let known, request.overlay, let selected = request.selected,
               let index = known.state.nodes.firstIndex(where: { $0.id == selected }) {
                let region = request.viewport.region(known.editing.image)
                let node = known.state.nodes[index]
                displayScratch = try PrecisionDocumentDescriptor.sum(displayScratch,
                    known.state.masks[index].previewScratch(x: region.x, y: region.y,
                        width: region.width, height: region.height, divisor: region.divisor,
                        density: node.density, feather: node.feather, effective: true))
            }
            // A 32-bit float development is inspected through its SDR-clipped
            // u16 view (`developInspection`): three copies (before, after,
            // editing) at 8 B/px, held with the candidate.
            if let plan, plan.desired.isLinearFloat || state.descriptor.recipe.isLinearFloat {
                displayScratch = try PrecisionDocumentDescriptor.sum(displayScratch,
                    UInt64(state.width) * UInt64(state.height) * 24)
            }
            // An f32 side drawn from its extended image (a screen with
            // headroom, or Visualize HDR) is charged the viewport-only frame's
            // measured term per output pixel (`RawDevelopPreviewSession
            // .extendedFramePerPixel`), as that session charges it. Without it
            // a reused candidate's 64 MiB refused a Fit extended image past
            // 1.4 MP of output, and the side fell back to its SDR view. The
            // before side is the saved master, the after side the candidate's
            // or, before one exists, the request's encoding.
            let viewport = request.viewport
            if viewport.drawsExtended {
                let savedMaster: RasterPrecisionImage?
                if let shown = known?.before ?? previousBefore { savedMaster = shown.extendedMaster }
                else { savedMaster = try self.source.sourceMaster(self.layer) }
                let beforePixels = RawDevelopPreviewFrame.extendedOutputPixels(savedMaster, viewport: viewport)
                let afterPixels: UInt64
                if let known {
                    let shown = request.canonicalEditing ? known.editing : known.after
                    afterPixels = RawDevelopPreviewFrame.extendedOutputPixels(shown.extendedMaster,
                                                                              viewport: viewport)
                } else if plan?.desired.isLinearFloat == true {
                    afterPixels = RawDevelopPreviewFrame.extendedOutputPixels(width: state.width,
                        height: state.height, viewport: viewport)
                } else { afterPixels = 0 }
                displayScratch = try PrecisionDocumentDescriptor.sum(displayScratch,
                    RawDevelopPreviewSession.extendedFramePerPixel * (beforePixels + afterPixels))
            }
            var scratch = try PrecisionDocumentDescriptor.sum(plan?.scratchEstimate ?? 0, displayScratch)
            // An exact job keeps a pick of its base and a proxy the captured masks at the pick's
            // size: accounted owners beside the job (`RawDevelopProxy.keptBytes`).
            if let plan, divisor > 1 {
                let size = RawDevelopProxy.size(width: captured.width, height: captured.height,
                                                divisor: divisor)
                scratch = try PrecisionDocumentDescriptor.sum(scratch, RawDevelopProxy.keptBytes(
                    width: size.width, height: size.height, locals: captured.nodes.count,
                    float: plan.desired.isLinearFloat || captured.descriptor.recipe.isLinearFloat))
            }
            // As `RawLocalWork.request` does: the session's development cache is the one thing
            // here a refusal can free.
            do { _ = try RasterResources.shared.admit(scratch: scratch) }
            catch { cache.clear(); _ = try RasterResources.shared.admit(scratch: scratch) }
            let control = try RasterJobControl()
            guard control.setScratchLimit(scratch) else { throw DoctoredCoreError(message: "Could not admit local RAW preview stages.") }
            let source = self.source, layer = self.layer, payload = self.payload
            let captured = self.captured, divisor = self.divisor
            let proxyMasks = self.proxyMasks, savedBefore = self.savedBefore
            active = request; activeProxy = proxyBase != nil; self.control = control
            if proxyBase != nil { proxyDevelops += 1 } else if known == nil { exactDevelops += 1 }
            task = try WorkerTask(scratchEstimate: scratch) {
                try withExtendedLifetime(payload) {
                    if let proxyBase, let plan {
                        return try Self.proxyFrame(plan: plan, base: proxyBase, masks: proxyMasks,
                            before: savedBefore, divisor: divisor, request: request, control: control)
                    }
                    let current: Candidate
                    var kept: RawDevelopProxy.Base?
                    if let known { current = known }
                    else {
                        let evaluated = try control.withChildOperation(from: 0, to: 0.75) {
                            try plan?.evaluatePreview(control: $0, needsBase: request.overlay)
                                ?? (document: source, editingSource: source, base: nil)
                        }
                        // The one place a pick is made: of this exact job's base, under its key.
                        // A pick that fails leaves no proxy, never a failed exact frame.
                        if divisor > 1, let key = request.key {
                            var global = captured.descriptor
                            if let plan { global.recipe = plan.desired }
                            kept = try? control.withChildOperation(from: 0.75, to: 0.75) {
                                child -> RawDevelopProxy.Base? in
                                let base = try evaluated.base
                                    ?? (RawLocalEvaluation.savedMasterIsBase(captured.descriptor)
                                        ? (source.rawLocalBaseSource(layer: layer),
                                           RawLocalEvaluation.cameraDescriptor(global)) : nil)
                                return try base.map {
                                    try RawDevelopProxy.pick($0, key: key, divisor: divisor, control: child)
                                }
                            }
                        }
                        let document = evaluated.document
                        let state = try RawLocalWork.state(document, layer: layer)
                        let before = try control.withChildOperation(from: 0.75, to: 0.8) {
                            if let previousBefore { return previousBefore }
                            return try RawDevelopInspectionSource(source.sourceMaster(layer), control: $0)
                        }
                        let after = try control.withChildOperation(from: 0.8, to: 0.85) {
                            if document === source { return before }
                            return try RawDevelopInspectionSource(document.sourceMaster(layer), control: $0)
                        }
                        let editing = try RawDevelopInspectionSource(
                            evaluated.editingSource.precision?.layerSource(0)
                                ?? source.sourceMaster(layer))
                        current = Candidate(revision: request.revision, document: document,
                            state: state, before: before, after: after, editing: editing,
                            base: evaluated.base?.0)
                    }
                    let displayAfter = request.canonicalEditing ? current.editing : current.after
                    let frame = try control.withChildOperation(from: 0.85, to: 0.95) {
                        try RawDevelopPreviewFrame(before: current.before, after: displayAfter,
                            viewport: request.viewport, control: $0)
                    }
                    let overlay: CGImage?
                    if request.overlay, let selected = request.selected,
                       let index = current.state.nodes.firstIndex(where: { $0.id == selected }) {
                        let region = request.viewport.region(current.editing.image)
                        let node = current.state.nodes[index]
                        // Shape times range, as the development blends; the shape alone when
                        // this candidate has no base to read.
                        let range: String? = try current.base == nil ? nil
                            : node.range.map { try RawLocalJSON.string($0.coreJSON()) }
                        overlay = try control.withChildOperation(from: 0.95, to: 1) {
                            let raster = try current.state.masks[index].preview(x: region.x, y: region.y,
                                width: region.width, height: region.height, divisor: region.divisor,
                                density: node.density, feather: node.feather, effective: true,
                                base: range == nil ? nil : current.base, range: range, control: $0)
                            guard let image = raster.makeCGImage(in: WorkingSpace.sRGB.cgSpace) else {
                                throw DoctoredCoreError(message: "The native local-mask overlay could not be displayed.")
                            }
                            return image
                        }
                    } else { overlay = nil }
                    guard !control.isCancelled else { throw JobCancelled() }
                    return Rendered(candidate: current, frame: frame, overlay: overlay, kept: kept,
                                    proxy: nil)
                }
            }
        } catch {
            active = nil; activeProxy = false; control = nil; showsProxy = false
            failed(error, request: request)
        }
    }

    /// Worker thread. A proxy job: the request developed on the kept pick
    /// (`RawLocalRenderRequest.evaluateProxy`), its after side read at the pick's divisor, beside
    /// the saved master's before side.
    private static func proxyFrame(plan: RawLocalRenderRequest, base: RawDevelopProxy.Base,
                                   masks: [RasterRawLocalMask]?, before: RawDevelopInspectionSource?,
                                   divisor: Int, request: Request,
                                   control: RasterJobControl) throws -> Rendered {
        guard let before else {
            throw RawDevelopProxy.Unavailable(errorDescription: "The saved development is not inspected yet.")
        }
        let proxy = try control.withChildOperation(from: 0, to: 0.8) {
            try plan.evaluateProxy(divisor: divisor, base: base, masks: masks,
                canonicalEditing: request.canonicalEditing, control: $0)
        }
        let after = try control.withChildOperation(from: 0.8, to: 0.85) {
            try RawDevelopInspectionSource(proxy.image, control: $0, proxyDivisor: divisor)
        }
        let frame = try control.withChildOperation(from: 0.85, to: 1) {
            try RawDevelopPreviewFrame(before: before, after: after, viewport: request.viewport,
                                       control: $0)
        }
        guard !control.isCancelled else { throw JobCancelled() }
        return Rendered(candidate: nil, frame: frame, overlay: nil, kept: nil, proxy: proxy)
    }
}
