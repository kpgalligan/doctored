import AppKit

// The exposed image is rendered ONLY from `document.retainedPrecisionProjection`, off the main
// thread on `viewExposureRenderer`: this file never calls `currentPrecisionProjection()` or any
// other render. `refreshViewExposureImage()` is the float arm of `refreshProofImage()` and has no
// other caller; every other site calls `refreshProofImage()`. `canvas.image` is never assigned a
// view image, and `canvas.previewImage` never an exposed or candidate-mapped one, except a
// described layer's stacked render, drawn in the window's view through `floatViewPicture`
// (`CanvasDisplayView`); both of `onPreviewImageChange`'s consumers (the samplers' after column,
// the clipping overlay) stand down for that picture (`artworkPictureInView`), so they never read
// a view image. Since v1.x the same slot carries the EXTENDED-RANGE view on an EDR screen
// (`EditorViewController+HDRPreview.swift` owns the engage rule): `requestedFloatView` says which,
// the core's `dr_precision_doc_display_extended` renders it, and a refused extended render falls
// back to the SDR view. The one other image drawn at the window's view is a shown spot channel's
// overprint base (`spotOverprintBase`, `EditorViewController+SpotChannels.swift`), which the canvas
// draws instead of the slot; it is built on the main thread as every channel display is, and
// `spotViewDidChange` rebuilds it when the exposure or candidate map changes.

/// View ▸ 32-bit Exposure… / Reset 32-bit Exposure.
///
/// A tone-mapped display hides what is above white: under `clip` every value
/// past 1.0 is the same white. The view exposure is how a window looks at
/// that range without editing anything — `gain = 2^stops` on RGB before the
/// tone map, alpha untouched, −20…+20 stops.
///
/// It is pure VIEW state, per WINDOW, as view rotation is: no pixel, no undo
/// step, no dirty flag, nothing a `save_copy` carries, and never an Action
/// step. It reaches only the canvas, through the display-only
/// `canvas.proofImage` slot — a float document has no soft proof, so the slot
/// is free (`EditorViewController+SoftProof.swift`). Readouts, the Color
/// Samplers, the clipping overlay, the Navigator, thumbnails, export and save
/// never see it. The stored stops survive a depth change but act only on a
/// float document.
///
/// The Tone Map sheet's live preview is the same mechanism: a CANDIDATE map
/// held in `ViewExposureState`, drawn in the same slot under the window's
/// exposure, and cleared on Cancel or after Apply.
///
/// MCP: `get_view` / `set_view` carry `exposure` and the read-only
/// `exposure_displayed` exactly as they carry `rotation`
/// (`AgentServer+Workspace.swift`, `AgentServer+Views.swift`).
extension EditorViewController {
    // MARK: - Reading

    /// The exposure this window shows: the stored stops on a 32-bit float
    /// document, 0 at every other depth.
    var viewExposureStops: Double {
        document?.doc?.isFloat == true ? viewExposure.stops : 0
    }

    /// True when the canvas is showing the image rendered for this window's
    /// current exposure and candidate map. The render is asynchronous, so it
    /// is false between a change and its landing — and false at 0 stops with
    /// no candidate, where the slot is empty unless HDR Preview shows the
    /// extended-range view, and off a float document.
    var viewExposureDisplayed: Bool {
        guard document?.doc?.isFloat == true, let shown = viewExposure.shown else { return false }
        return shown == requestedFloatView
    }

    /// What this window asks the slot for: the exposure and candidate map,
    /// extended-range when HDR Preview engages (`hdrPreviewEngages`).
    var requestedFloatView: FloatDisplayView {
        var view = viewExposure.view
        view.extendedRange = hdrPreviewEngages
        return view
    }

    /// The exposure segment of the status bar; nil at 0 stops and off a
    /// float document.
    var viewExposureStatusText: String? {
        let stops = viewExposureStops
        return stops == 0 ? nil : "Exposure \(ViewExposure.text(stops)) EV"
    }

    // MARK: - Writing

    /// Why `stops` cannot be this window's exposure, or nil: a number outside
    /// ±20 stops, and a non-zero exposure on a document that is not 32-bit
    /// float. BY NAME, never clamped.
    func viewExposureRefusal(_ stops: Double) -> String? {
        guard stops.isFinite, ViewExposure.range.contains(stops) else {
            return "exposure must be between \(Int(ViewExposure.range.lowerBound)) and "
                + "\(Int(ViewExposure.range.upperBound)) stops; got \(stops)."
        }
        guard stops == 0 || document?.doc?.isFloat == true else {
            return "exposure applies only to a 32-bit float document. "
                + "This document's display has no range above white to look at."
        }
        return nil
    }

    /// The one writer of the window's exposure; `viewExposureRefusal`'s
    /// refusals.
    func setViewExposure(_ stops: Double) throws {
        if let refusal = viewExposureRefusal(stops) { throw DoctoredCoreError(message: refusal) }
        viewExposure.stops = stops
        refreshProofImage()
        spotViewDidChange()
        updateStatus()
    }

    /// The Tone Map sheet's pending choice. A map equal to the document's own
    /// — and nil — is no candidate at all.
    func setToneMapCandidate(_ map: ToneMap?) {
        viewExposure.candidateToneMap = map == document?.doc?.toneMap ? nil : map
        refreshProofImage()
        spotViewDidChange()
    }

    /// The float arm of `refreshProofImage()`; no other caller.
    ///
    /// At the document's own map and 0 stops the slot is empty. Otherwise the
    /// exposed image is rendered from the RETAINED projection on
    /// `viewExposureRenderer`: while that projection waits on a scheduled
    /// refresh no request is made (the refresh's change notification
    /// re-enters here), and when none is retained and none is coming the slot
    /// is cleared. A held image of another size than `canvas.image` is
    /// dropped at once, before the projection is asked for, so it never
    /// outlives a pending projection refresh; a same-size one stays up while
    /// the next renders. A landing is accepted only when the document handle,
    /// the canvas size and the extended-range choice are still the ones it
    /// was requested for (`viewExposureDidRender`); an earlier view's image
    /// lands while the next renders, unless the current view's own image is
    /// already up, so a drag follows the slider; and a render that FAILED for
    /// the current view clears the slot: the image of the previous exposure is
    /// not left up under the new one's name.
    func refreshViewExposureImage() {
        guard let document, let doc = document.doc, doc.isFloat else { return }
        // A slot nothing describes holds a soft proof from before a Redo into
        // float: it is not this view's picture.
        if viewExposure.shown == nil {
            canvas.proofImage = nil
            endExtendedRange()
        }
        let view = requestedFloatView
        guard view != .document else {
            cancelViewExposureRender()
            canvas.proofImage = nil
            viewExposure.shown = nil
            endExtendedRange()
            return
        }
        let size = canvas.image.map { NSSize(width: $0.width, height: $0.height) }
        if let held = canvas.proofImage, let size,
           NSSize(width: held.width, height: held.height) != size {
            canvas.proofImage = nil
            viewExposure.shown = nil
            endExtendedRange()
        }
        guard let projection = document.retainedPrecisionProjection else {
            cancelViewExposureRender()
            if document.precisionProjectionTimer == nil {
                canvas.proofImage = nil
                viewExposure.shown = nil
                endExtendedRange()
            }
            return
        }
        // `PreviewRenderer` delivers every finished render to its CURRENT
        // `onRender`, and during a drag its maximum wait starts renders for
        // views the window has already moved past. Each compute stores what
        // it rendered, and for which request, in `viewExposureLanding`; the
        // landing reads that record, never the delivered image.
        let ticket = viewExposureLanding.issue()
        let landing = viewExposureLanding
        viewExposureRenderer.onRender = { [weak self] _ in self?.viewExposureDidRender() }
        viewExposureRenderer.request {
            let picture = Self.floatViewPicture(of: doc, projection: projection, view: view)
            landing.store(ViewExposureLanding.Landed(
                image: picture?.image, peak: picture?.peak, view: view, document: doc, size: size),
                ticket: ticket)
            return picture?.image
        }
    }

    /// `projection` of float document `doc` in `view`: the exposed SDR picture, or the
    /// extended-range one with its peak; nil when it cannot be drawn. Any thread, values only: the
    /// window's exposure render and a stacked render's float view (`CanvasDisplayView`) both run it.
    static func floatViewPicture(of doc: RasterDocument, projection: RasterPrecisionImage,
                                 view: FloatDisplayView) -> (image: CGImage, peak: Float?)? {
        let space = doc.colorSpace
        guard let context = try? PrecisionWorkContext(image: projection) else {
            return nil
        }
        // The EDR view: the core's binary16 linear buffer wrapped in the
        // document space's extended-linearized twin. A refusal (its plan
        // past the limit, a space with no linear form) falls back to the
        // SDR view of the same exposure.
        if view.extendedRange, let precision = doc.precision,
           let extended = try? precision.displayExtended(
               of: projection, exposureStops: view.exposureStops,
               workingLimit: context.limit, otherRetained: context.otherRetained),
           let image = EDRDisplay.image(halfFloat: extended.pixels, width: projection.width,
                                        height: projection.height, documentSpace: space) {
            return (image, extended.peak)
        }
        var sdr = view
        sdr.extendedRange = false
        guard let rendered = try? doc.display(of: projection, context: context, view: sdr),
              let image = rendered.makeCGImage(in: space)
        else { return nil }
        return (image, nil)
    }

    /// Stops the exposure render and drops what it stored: nothing requested
    /// before this call can land afterwards.
    func cancelViewExposureRender() {
        viewExposureRenderer.cancel()
        viewExposureLanding.discard()
    }

    /// The newest stored render's landing, on the main thread. It is dropped
    /// unless the document handle, the canvas size and the extended-range
    /// choice are still the ones it was rendered for. A rendered image of
    /// that size is installed even when the view has moved on since (a drag
    /// shows the exposures it passes; `viewExposureDisplayed` stays false
    /// until the current view's own render lands), unless the current view's
    /// own image is already up, and `shown` names the view it was rendered
    /// for. A failed render clears the slot and `shown`
    /// only when it was the current view's; an earlier view's failure is
    /// ignored.
    private func viewExposureDidRender() {
        guard let landed = viewExposureLanding.take(), document?.doc === landed.document,
              canvas.image.map({ NSSize(width: $0.width, height: $0.height) }) == landed.size,
              landed.view.extendedRange == requestedFloatView.extendedRange
        else { return }
        guard let image = landed.image else {
            guard landed.view == requestedFloatView else { return }
            canvas.proofImage = nil
            viewExposure.shown = nil
            endExtendedRange()
            return
        }
        guard landed.size.map({ NSSize(width: image.width, height: image.height) == $0 }) ?? true
        else { return }
        // The current view's own image is already up (a Cancel back to the
        // exposure the sheet opened on, a candidate switched A→B→A): an
        // earlier view's render must not replace it.
        if landed.view != requestedFloatView && viewExposure.shown == requestedFloatView { return }
        canvas.proofImage = image
        viewExposure.shown = landed.view
        if let peak = landed.peak { beginExtendedRange(peak: peak) } else { endExtendedRange() }
    }

    // MARK: - Menu commands

    /// View ▸ 32-bit Exposure…. The sheet previews live and Cancel puts the
    /// exposure the sheet opened on back.
    @objc func showViewExposure(_ sender: Any?) {
        guard document?.doc?.isFloat == true else { NSSound.beep(); return }
        let start = viewExposure.stops
        let committed = ViewExposureSheetController.run(
            current: start, anchor: view.window,
            onChange: { [weak self] stops in try? self?.setViewExposure(stops) })
        try? setViewExposure(committed ?? start)
    }

    /// View ▸ Reset 32-bit Exposure.
    @objc func resetViewExposure(_ sender: Any?) {
        try? setViewExposure(0)
    }

    /// The two items this file owns. nil means "not one of mine".
    func validateViewExposureItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        switch item.action {
        case #selector(showViewExposure(_:)):
            return document?.doc?.isFloat == true
        case #selector(resetViewExposure(_:)):
            return viewExposureStops != 0
        default:
            return nil
        }
    }
}

/// The newest finished exposure render, stored on the renderer's queue and
/// taken on the main thread. Each request takes a ticket on main; a render
/// whose ticket was issued before the last `discard()` never stores, so a
/// cancelled request cannot land after the cancel.
final class ViewExposureLanding {
    /// What one render made, and for which request.
    struct Landed {
        /// nil = the render failed.
        let image: CGImage?
        /// The largest RGB component of an extended-range image.
        let peak: Float?
        let view: FloatDisplayView
        let document: RasterDocument
        /// The canvas image's size when the request was made.
        let size: NSSize?
    }

    private let lock = NSLock()
    private var issued: UInt64 = 0
    /// Tickets at or below this never store.
    private var discardedThrough: UInt64 = 0
    private var stored: Landed?

    /// Main: a new request's ticket.
    func issue() -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        issued &+= 1
        return issued
    }

    /// Main: drops the stored record; no ticket issued so far stores again.
    func discard() {
        lock.lock()
        stored = nil
        discardedThrough = issued
        lock.unlock()
    }

    /// Render queue: replaces a record not yet taken. Renders run in request
    /// order, so the stored record is always the newest finished one.
    func store(_ landed: Landed, ticket: UInt64) {
        lock.lock()
        if ticket > discardedThrough { stored = landed }
        lock.unlock()
    }

    /// Main: the stored record, once.
    func take() -> Landed? {
        lock.lock()
        defer { lock.unlock() }
        let landed = stored
        stored = nil
        return landed
    }
}
