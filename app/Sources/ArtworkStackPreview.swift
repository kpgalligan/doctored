import AppKit

// A described layer in flight — a new shape's drag, a shape layer reopened for editing, or a text
// layer reopened for editing — previewed as the document its commit would publish: the artwork
// rendered in its slot of the stack (above the active layer, or in place of the reopened one) with
// the slot's opacity, blend mode, mask and style, under the layers above it. The render is the
// commit's own: `nativeArtworkPlan` on main (a text plan's layout and capture with it), its run on
// the preview worker, then `PreparedDocumentEdit`'s display — the byte render at 8 bits, the typed
// projection's display at 16 and 32 and in every colour mode that offers the artwork, the ink arm
// in a CMYK document. Like every `canvas.previewImage` it is unproofed SDR, so a caller stands down
// while `ImageCanvasView.stackedRenderStandsDown` holds.
//
// One artwork stage on a `DocumentPreviewChain` (DocumentPreviewChain.swift, which holds the
// stages' reservation arithmetic), then its display preparation. A landing keeps only its key and
// its picture: the published document and its projections go at once, so nothing the session
// holds counts against the commit's own admission. Until a render lands for the current key, and
// whenever the key moves past it, the caller shows `fallback` with its cheap stand-in over it: a
// shape's overlay (EditorViewController+Shapes.swift), the text editor's own glyphs
// (EditorViewController+TextStack.swift).

/// The stacked render of one described layer in flight over one document revision.
final class ArtworkStackPreview {
    /// What a render is of: the commit's description before it is inked, and its anchor.
    struct Key: Equatable {
        let description: LayerDescription
        let anchor: CGPoint
    }

    /// Where the artwork lands: a new layer above `above` (the commit's `.above`), or in place of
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
    /// composite) for a new layer; for a re-edit the composite without the layer, nil when the
    /// layer is already hidden. Prepared on main at the first read.
    private(set) lazy var fallback: CGImage? = {
        guard case let .replace(index) = slot else { return nil }
        return (try? source.withLayerVisible(index, false))
            .flatMap { PreparedDocumentEdit($0).preview }
    }()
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

    init(source: RasterDocument, slot: Slot) {
        self.source = source
        self.slot = slot
    }

    /// Main: the landed render when it is of `key`; otherwise the fallback, with `key` requested
    /// when it is not already (`inked` gives the description in the document's ink, the commit's
    /// own).
    func display(_ key: Key, inked: () throws -> LayerDescription) -> Display {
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

    private func request(_ key: Key, inked: () throws -> LayerDescription) {
        chain.cancel()
        requested = key
        let stage: DocumentPreviewStage
        do {
            let (layer, replacing, name): (Int, Bool, String)
            switch slot {
            case let .insert(above):
                (layer, replacing, name) = (above, false, Self.newLayerName(key.description))
            case let .replace(index):
                (layer, replacing, name) = (index, true, source.layerInfo(index)?.name ?? "")
            }
            stage = .artwork(try source.nativeArtworkPlan(try inked(), anchor: key.anchor,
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

    /// The name a new layer of `description` takes, the commit's.
    private static func newLayerName(_ description: LayerDescription) -> String {
        switch description {
        case let .text(payload): return TextLayer.layerName(for: payload.string)
        case let .shape(payload): return ShapeLayer.layerName(for: payload)
        case let .fill(payload): return FillLayer.layerName(for: payload)
        }
    }
}

extension ImageCanvasView {
    /// Whether a stacked render stands down: a channel in place of the composite, or a proofed,
    /// exposed or HDR picture, which an unproofed SDR render would flip against. The one test the
    /// shape drag (`shapePreviewChanged`) and the reopened text layer (`pushTextStack`) read.
    var stackedRenderStandsDown: Bool {
        channelDisplay?.replacesComposite == true || proofImage != nil
    }
}
