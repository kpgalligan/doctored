import CoreGraphics
import Foundation

// A shape in flight — a new shape's drag, or a shape layer reopened for editing — previewed as the
// document its commit would publish: the shape rendered in its slot of the stack (above the active
// layer, or in place of the reopened one) with the slot's opacity, blend mode, mask and style, under
// the layers above it. The render is the commit's own: `nativeArtworkPlan` on main, its run on the
// preview worker, then `PreparedDocumentEdit`'s display — the byte render at 8 bits, the typed
// projection's display at 16 and 32 and in every colour mode that offers shapes, the ink arm in a
// CMYK document. Like every `canvas.previewImage` it is unproofed SDR.
//
// Two stages on one `PreviewRenderer`, each `PrecisionGeometryGesture`'s arrangement: the render as
// that gesture's artwork stage (a 64 KiB core reservation run as its own lease, the plan's scratch
// a `PrecisionEditPayload` lease every admission counts, the kernels capped at their sum), then the
// display preparation (its projection estimate plus the output, run as its own lease). A landing
// keeps only its key and its picture: the published document and its projections go at once, so
// nothing the session holds counts against the commit's own admission. The editor draws the
// cheap overlay until a render lands and whenever the key moves past it
// (EditorViewController+Shapes.swift).

/// The stacked render of one shape in flight over one document revision.
final class ShapeStackPreview {
    /// What a render is of: the commit's payload before it is inked, and its anchor.
    struct Key: Equatable {
        let payload: ShapeLayerPayload
        let anchor: CGPoint
    }

    /// Where the shape lands: a new layer above `above` (the commit's `.above`), or in place of
    /// the reopened layer.
    enum Slot: Equatable {
        case insert(above: Int)
        case replace(Int)
    }

    /// What the canvas shows for a key: the landed render (`stacked`), or the fallback while none
    /// has landed for it.
    struct Display {
        let stacked: Bool
        let image: CGImage?
    }

    let source: RasterDocument
    let slot: Slot
    /// The picture shown while no render has landed for the key: nil (the document's own
    /// composite) for a new shape, the composite without the layer for a re-edit.
    let fallback: CGImage?
    /// Main: a render landed; the editor asks `display` again.
    var onLanded: (() -> Void)?

    private let renderer = PreviewRenderer()
    private var generation: UInt64 = 0
    /// The key last requested; nil once released. A request that threw keeps its key, so the
    /// same key is not asked for again until another has been.
    private var requested: Key?
    /// The landed render, never its `PreparedDocumentEdit`.
    private var landed: (key: Key, image: CGImage)?
    private var reservationIDs = Set<UUID>()

    /// This preview's reservations still in `SelectionWorkBudget` (the jobs-probe's seam).
    var outstandingReservations: Int {
        reservationIDs.filter(SelectionWorkBudget.contains).count
    }

    init(source: RasterDocument, slot: Slot, fallback: CGImage?) {
        self.source = source
        self.slot = slot
        self.fallback = fallback
    }

    /// Main: the landed render when it is of `key`; otherwise the fallback, with `key` requested
    /// when it is not already (`inked` gives the payload in the document's ink, the commit's own).
    func display(_ key: Key, inked: () throws -> ShapeLayerPayload) -> Display {
        assert(Thread.isMainThread)
        if let landed, landed.key == key { return Display(stacked: true, image: landed.image) }
        if key != requested { request(key, inked: inked) }
        return Display(stacked: false, image: fallback)
    }

    /// Main: a commit's release — the render in flight cancelled and its reservations gone (up to
    /// 5 s) before the commit admits. The landed picture stays, so a refused commit keeps showing
    /// it; a key that had not landed is asked for again by the next `display`.
    func releaseForCommit() {
        assert(Thread.isMainThread)
        generation &+= 1
        renderer.cancel()
        _ = SelectionWorkBudget.awaitRelease(reservationIDs, timeout: 5)
        reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
        if requested != landed?.key { requested = nil }
    }

    /// Main: the session or drag ended — released as for a commit, and the landed picture dropped.
    func end() {
        releaseForCommit()
        landed = nil
        requested = nil
    }

    private func request(_ key: Key, inked: () throws -> ShapeLayerPayload) {
        generation &+= 1
        let version = generation
        renderer.cancel()
        requested = key
        do {
            let (layer, replacing, name): (Int, Bool, String)
            switch slot {
            case let .insert(above):
                (layer, replacing, name) = (above, false, ShapeLayer.layerName(for: key.payload))
            case let .replace(index):
                (layer, replacing, name) = (index, true, source.layerInfo(index)?.name ?? "")
            }
            let plan = try source.nativeArtworkPlan(.shape(try inked()), anchor: key.anchor,
                                                    layer: layer, replacing: replacing, name: name,
                                                    position: .above)
            // The render's own core plan charges the reservation, which the worker runs as its own
            // lease; the artwork keeps earlier parts' coverage live while later parts admit, so
            // its scratch is a payload lease every admission counts.
            let stages = (core: UInt64(65_536), artwork: plan.scratchBytes)
            var artwork = stages.artwork > 0
                ? try PrecisionEditPayload.admitted(bytes: stages.artwork) : nil
            let reservation = try SelectionWorkBudget.reservePreview(bytes: stages.core, outputBytes: 0)
            track(reservation)
            // The kernels' own cap is the two stages' sum.
            if artwork != nil {
                guard reservation.control.setScratchLimit(
                    try PrecisionDocumentDescriptor.sum(stages.core, stages.artwork)) else {
                    throw DoctoredCoreError(message: "Could not bound shape preview memory.")
                }
            }
            let mailbox = TransformPreviewMailbox<RasterDocument>()
            renderer.cancelCompute = { reservation.control.cancel() }
            renderer.onRender = { [weak self] _ in
                guard let self, self.generation == version, let result = mailbox.take() else { return }
                // Releases the finished stage's closure before the display stage admits.
                self.renderer.cancel()
                if case let .success(next) = result { self.prepare(next, key: key, version: version) }
            }
            renderer.request {
                reservation.runAsOwnLease { control in
                    // Released before the reservation, so a commit draining preview reservations
                    // never finds it still counted.
                    defer { artwork = nil }
                    guard !control.isCancelled else { return nil }
                    do {
                        guard let next = try plan.run(control: control) else {
                            throw DoctoredCoreError(message: "The shape preview published nothing.")
                        }
                        guard !control.isCancelled else { return nil }
                        mailbox.put(.success(next))
                    } catch {
                        if !control.isCancelled { mailbox.put(.failure(error)) }
                    }
                    return nil
                }
            }
        } catch {
            // The key stays requested with nothing in flight: the fallback stays up.
        }
    }

    private func prepare(_ next: RasterDocument, key: Key, version: UInt64) {
        do {
            let output = UInt64(next.width) * UInt64(next.height) * 4
            let reservation = try SelectionWorkBudget.reservePreview(
                bytes: try PrecisionDocumentDescriptor.sum(next.projectionScratchEstimate(),
                                                           output + 65_536),
                outputBytes: output)
            track(reservation)
            let mailbox = TransformPreviewMailbox<CGImage>()
            renderer.cancelCompute = { reservation.control.cancel() }
            renderer.onRender = { [weak self] _ in
                guard let self, self.generation == version, let result = mailbox.take() else { return }
                self.renderer.cancel()
                // A failed display keeps nothing: the key stays requested, the fallback up.
                guard case let .success(image) = result else { return }
                self.landed = (key, image)
                self.onLanded?()
            }
            // The display preparation's own plan charges this lease. Only the picture leaves the
            // worker: the prepared edit and its projections end with this closure.
            renderer.request {
                reservation.runAsOwnLease { control in
                    guard !control.isCancelled else { return nil }
                    let prepared = PreparedDocumentEdit(next, control: control)
                    if let image = prepared.preview, !control.isCancelled {
                        mailbox.put(.success(image))
                        return image
                    }
                    if !control.isCancelled {
                        mailbox.put(.failure(DoctoredCoreError(
                            message: prepared.error ?? "Could not prepare the shape preview.")))
                    }
                    return nil
                }
            }
        } catch {
            // No display stage: nothing lands for this key.
        }
    }

    private func track(_ reservation: SelectionWorkBudget.Reservation) {
        reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
        reservationIDs.insert(reservation.id)
    }
}
