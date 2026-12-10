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
// One artwork stage on a `DocumentPreviewChain` (DocumentPreviewChain.swift, which holds the
// stages' reservation arithmetic), then its display preparation. A landing keeps only its key and
// its picture: the published document and its projections go at once, so nothing the session
// holds counts against the commit's own admission. The editor draws the cheap overlay until a
// render lands and whenever the key moves past it (EditorViewController+Shapes.swift).

/// The stacked render of one shape in flight over one document revision.
final class ArtworkStackPreview {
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

    private let chain = DocumentPreviewChain()
    /// The key last requested; nil once released. A request that threw keeps its key, so the
    /// same key is not asked for again until another has been.
    private var requested: Key?
    /// The landed render, never its `PreparedDocumentEdit`.
    private var landed: (key: Key, image: CGImage)?

    /// This preview's reservations still in `SelectionWorkBudget` (the jobs-probe's seam).
    var outstandingReservations: Int { chain.outstandingReservations }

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
        chain.release()
        if requested != landed?.key { requested = nil }
    }

    /// Main: the session or drag ended — released as for a commit, and the landed picture dropped.
    func end() {
        releaseForCommit()
        landed = nil
        requested = nil
    }

    private func request(_ key: Key, inked: () throws -> ShapeLayerPayload) {
        chain.cancel()
        requested = key
        let stage: DocumentPreviewStage
        do {
            let (layer, replacing, name): (Int, Bool, String)
            switch slot {
            case let .insert(above):
                (layer, replacing, name) = (above, false, ShapeLayer.layerName(for: key.payload))
            case let .replace(index):
                (layer, replacing, name) = (index, true, source.layerInfo(index)?.name ?? "")
            }
            stage = .artwork(try source.nativeArtworkPlan(.shape(try inked()), anchor: key.anchor,
                                                          layer: layer, replacing: replacing,
                                                          name: name, position: .above))
        } catch {
            // The key stays requested with nothing in flight: the fallback stays up.
            return
        }
        // A stage, plan or display that fails lands nil: the key stays requested, the fallback up.
        chain.request(from: source, through: [{ _ in stage }]) { [weak self] image in
            guard let self, let image else { return }
            self.landed = (key, image)
            self.onLanded?()
        }
    }
}
