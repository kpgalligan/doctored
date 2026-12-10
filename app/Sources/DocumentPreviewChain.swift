import CoreGraphics
import Foundation

// A preview of the document a commit would publish, run as that commit's own work off the main
// thread: one or more stages, each planned on main from the document the stage before it made (the
// first from the source), then the display preparation of the last one. A shape in flight and a
// reopened text layer (ArtworkStackPreview.swift) run one artwork stage; a new fill layer runs its
// artwork, its mask and an aligned re-render (FillLayerPreview.swift); a typed Edit ▸ Fill… runs
// its paint (FillPreview.swift).
//
// The stages share one `PreviewRenderer`, each `PrecisionGeometryGesture`'s arrangement: a stage's
// core work is a reservation run as its own lease, and the Swift-held bytes it keeps live across
// its parts (an artwork's earlier parts' coverage while later parts admit) a `PrecisionEditPayload`
// lease every admission counts, the kernels capped at their sum; then the display preparation (its
// projection estimate plus the output and the bytes its view draws with, run as its own lease),
// drawn in the request's `CanvasDisplayView`: `.plain` for the sheets' previews, the canvas's own
// view for a described layer's stacked render. Only the picture leaves the worker: each stage's
// document and the prepared edit's projections end with its closure, so nothing the chain holds
// counts against the commit's own admission once it is released.

/// One planned stage of a `DocumentPreviewChain`: the document its run makes from its input.
struct DocumentPreviewStage {
    /// The run's core scratch: the reservation, which the worker runs as its own lease.
    let coreBytes: UInt64
    /// Bytes Swift holds across the run's parts: a `PrecisionEditPayload` lease; 0 for none.
    let heldBytes: UInt64
    /// The stage's work on the preview worker; nil or a throw lands nil.
    let run: (RasterJobControl) throws -> RasterDocument?

    /// A described layer's render (`NativeArtworkPlan`, the commit's own): the render's own core
    /// plan charges a 64 KiB reservation, which the worker runs as its own lease; the artwork keeps
    /// earlier parts' coverage live while later parts admit, so its scratch is a payload lease
    /// every admission counts.
    static func artwork(_ plan: NativeArtworkPlan) -> DocumentPreviewStage {
        DocumentPreviewStage(coreBytes: 65_536, heldBytes: plan.scratchBytes) { control in
            try plan.run(control: control)
        }
    }
}

/// The staged preview of one would-be document, superseded by each new request.
final class DocumentPreviewChain {
    /// Plans one stage on main from its input: the source, or the stage before it's result.
    typealias Planner = (RasterDocument) throws -> DocumentPreviewStage

    private let renderer = PreviewRenderer()
    private var generation: UInt64 = 0
    private var reservationIDs = Set<UUID>()

    /// This chain's reservations still in `SelectionWorkBudget` (the jobs-probe's seam).
    var outstandingReservations: Int {
        reservationIDs.filter(SelectionWorkBudget.contains).count
    }

    /// Main: renders `source` through `planners`' stages, then its display in `view`, and hands
    /// the picture to `landed` on main; nil when a stage plans, runs or displays nothing. A newer
    /// request, or `cancel`, drops this one's delivery without a word.
    func request(from source: RasterDocument, through planners: [Planner],
                 view: CanvasDisplayView = .plain, landed: @escaping (CGImage?) -> Void) {
        assert(Thread.isMainThread)
        generation &+= 1
        renderer.cancel()
        advance(source, planners: planners, view: view, version: generation, landed: landed)
    }

    /// Main: the render in flight cancelled and its delivery dropped; returns at once.
    func cancel() {
        assert(Thread.isMainThread)
        generation &+= 1
        renderer.cancel()
    }

    /// Main: a commit's release — the render in flight cancelled and its reservations gone (up to
    /// 5 s) before the commit admits.
    func release() {
        cancel()
        _ = SelectionWorkBudget.awaitRelease(reservationIDs, timeout: 5)
        reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
    }

    /// Plans the next stage from `input` and runs it, or, with none left, its display.
    private func advance(_ input: RasterDocument, planners: [Planner], view: CanvasDisplayView,
                         version: UInt64, landed: @escaping (CGImage?) -> Void) {
        guard let planner = planners.first else {
            display(input, view: view, version: version, landed: landed)
            return
        }
        // The rest as a new array, so a finished stage's planner (and what it captured) is not
        // kept alive by the stages after it.
        let rest = Array(planners.dropFirst())
        do {
            try run(try planner(input), version: version, landed: landed) { [weak self] next in
                self?.advance(next, planners: rest, view: view, version: version, landed: landed)
            }
        } catch {
            landed(nil)
        }
    }

    private func run(_ stage: DocumentPreviewStage, version: UInt64,
                     landed: @escaping (CGImage?) -> Void,
                     then: @escaping (RasterDocument) -> Void) throws {
        var held = stage.heldBytes > 0
            ? try PrecisionEditPayload.admitted(bytes: stage.heldBytes) : nil
        let reservation = try SelectionWorkBudget.reservePreview(bytes: stage.coreBytes, outputBytes: 0)
        track(reservation)
        // The kernels' own cap is the two stages' sum.
        if held != nil {
            guard reservation.control.setScratchLimit(
                try PrecisionDocumentDescriptor.sum(stage.coreBytes, stage.heldBytes)) else {
                throw DoctoredCoreError(message: "Could not bound the preview's memory.")
            }
        }
        let work = stage.run
        let mailbox = TransformPreviewMailbox<RasterDocument>()
        renderer.cancelCompute = { reservation.control.cancel() }
        renderer.onRender = { [weak self] _ in
            guard let self, self.generation == version, let result = mailbox.take() else { return }
            // Releases the finished stage's closure before the next stage admits.
            self.renderer.cancel()
            switch result {
            case let .success(next): then(next)
            case .failure: landed(nil)
            }
        }
        renderer.request {
            reservation.runAsOwnLease { control in
                // Released before the reservation, so a commit draining preview reservations
                // never finds it still counted.
                defer { held = nil }
                guard !control.isCancelled else { return nil }
                do {
                    guard let next = try work(control) else {
                        throw DoctoredCoreError(message: "The preview published nothing.")
                    }
                    guard !control.isCancelled else { return nil }
                    mailbox.put(.success(next))
                } catch {
                    if !control.isCancelled { mailbox.put(.failure(error)) }
                }
                return nil
            }
        }
    }

    /// The display preparation of the chain's last document, drawn in `view`: its projection
    /// estimate plus the output and the view's own bytes, the plan's own lease.
    private func display(_ next: RasterDocument, view: CanvasDisplayView, version: UInt64,
                         landed: @escaping (CGImage?) -> Void) {
        do {
            let pixels = UInt64(next.width) * UInt64(next.height)
            let output = pixels * 4
            let reservation = try SelectionWorkBudget.reservePreview(
                bytes: try PrecisionDocumentDescriptor.sum(
                    next.projectionScratchEstimate(),
                    try PrecisionDocumentDescriptor.sum(output + 65_536,
                                                        try view.extraBytes(of: next))),
                outputBytes: output)
            track(reservation)
            let mailbox = TransformPreviewMailbox<CGImage>()
            renderer.cancelCompute = { reservation.control.cancel() }
            renderer.onRender = { [weak self] _ in
                guard let self, self.generation == version, let result = mailbox.take() else { return }
                self.renderer.cancel()
                guard case let .success(image) = result else {
                    landed(nil)
                    return
                }
                landed(image)
            }
            // The display preparation's own plan charges this lease, and the view is drawn under
            // the same control. Only the picture leaves the worker: the prepared edit and its
            // projections end with this closure.
            renderer.request {
                reservation.runAsOwnLease { control in
                    guard !control.isCancelled else { return nil }
                    let prepared = PreparedDocumentEdit(next, control: control)
                    do {
                        let image = try view.picture(of: prepared, control: control)
                        guard !control.isCancelled else { return nil }
                        mailbox.put(.success(image))
                        return image
                    } catch {
                        if !control.isCancelled { mailbox.put(.failure(error)) }
                        return nil
                    }
                }
            }
        } catch {
            landed(nil)
        }
    }

    private func track(_ reservation: SelectionWorkBudget.Reservation) {
        reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
        reservationIDs.insert(reservation.id)
    }
}
