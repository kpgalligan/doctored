import CoreGraphics
import Foundation

// The view a canvas draws its document in, as a value a worker can carry: the plain display, the
// soft proof under Proof Colors, or a float window's exposure, candidate map or extended range. A
// described layer's stacked render (ArtworkStackPreview.swift) is drawn in it, so a shape's drag
// or a reopened shape or text layer stands in its slot of the stack in the picture the canvas is
// showing. There is no second proof or exposure here: `picture` runs the canvas's own
// `ProofRenderer.render` and `EditorViewController.floatViewPicture` on the prepared edit's
// projections. Every other preview stays `.plain` (a sheet's preview is unproofed).

/// The view a canvas draws its document in.
enum CanvasDisplayView: Equatable {
    /// The document's own display: `PreparedDocumentEdit.preview`.
    case plain
    /// Proof Colors: the proof profile and the setup's text (`ProofSetup.profile`,
    /// `.jsonText(gamutWarning:)`).
    case proof(profile: Data, setupJSON: String)
    /// A float window's view (never `.document`, which is `.plain`).
    case float(FloatDisplayView)

    /// `prepared` drawn in this view. Any thread; `control` is the prepared edit's own, already a
    /// compound operation. plain: its preview; proof: `ProofRenderer.render` of its document and
    /// projections; float: `floatViewPicture` of its precision projection. Throws the
    /// preparation's error, or the view's refusal.
    func picture(of prepared: PreparedDocumentEdit, control: RasterJobControl) throws -> CGImage {
        let unprepared = DoctoredCoreError(message: prepared.error ?? "Could not prepare the preview.")
        switch self {
        case .plain:
            guard let image = prepared.preview else { throw unprepared }
            return image
        case let .proof(profile, setupJSON):
            guard prepared.error == nil, let source = ProofSource(
                prepared.document, byteProjection: prepared.projection,
                precisionProjection: prepared.precisionProjection)
            else { throw unprepared }
            return try ProofRenderer.render(
                source: source, proof: profile, setupJSON: setupJSON, control: control).image
        case let .float(view):
            guard prepared.error == nil, let projection = prepared.precisionProjection else {
                throw unprepared
            }
            guard let picture = EditorViewController.floatViewPicture(
                of: prepared.document, projection: projection, view: view)
            else { throw DoctoredCoreError(message: "The window's view could not be drawn.") }
            return picture.image
        }
    }

    /// The bytes drawing `document`'s prepared edit in this view takes beyond the plain preview:
    /// none for plain. A proof's core calls reserve on children of the display stage's control,
    /// so its figure holds the proof's own scratch, the core's answer (a CMYK document's proof
    /// plan; otherwise the byte proof's, `byte_proof_scratch_pixels`, plus a plane, which
    /// `RasterImage.outOfGamutScratch` answers), and the display codes, the proof and its image
    /// (12 per pixel). A float view's SDR display and its image take 12 per pixel, an
    /// extended-range view's binary16 buffer and its image 24.
    func extraBytes(of document: RasterDocument) throws -> UInt64 {
        let pixels = UInt64(document.width) * UInt64(document.height)
        switch self {
        case .plain:
            return 0
        case let .proof(profile, setupJSON):
            let proofScratch: UInt64
            if document.isCmyk {
                guard let typed = document.precision else {
                    throw DoctoredCoreError(message: "The CMYK proof needs a CMYK document.")
                }
                proofScratch = try PrecisionDocumentDescriptor.integer(
                    typed.cmykProofPlan(profile: profile, setupJSON: setupJSON),
                    "working_memory_plan_bytes")
            } else {
                proofScratch = RasterImage.outOfGamutScratch(
                    width: document.width, height: document.height,
                    documentProfileBytes: document.proofSourceProfile.count, proof: profile)
                guard proofScratch > 0 else {
                    throw DoctoredCoreError(message: "The proof profile cannot be read.")
                }
            }
            return try PrecisionDocumentDescriptor.sum(proofScratch, pixels * 12)
        case let .float(view):
            return pixels * (view.extendedRange ? 24 : 12)
        }
    }
}

extension EditorViewController {
    /// The view this canvas draws its document in: plain while a channel replaces the composite;
    /// a 32-bit float document's requested view (`requestedFloatView`), plain at `.document` and
    /// never a proof, since a float document has no soft proof (`refreshProofImage`'s float arm);
    /// any other document's proof, through the setup made valid for it, while Proof Colors shows;
    /// otherwise plain.
    var canvasDisplayView: CanvasDisplayView {
        if canvas.channelDisplay?.replacesComposite == true { return .plain }
        guard let doc = document?.doc else { return .plain }
        if doc.isFloat {
            let view = requestedFloatView
            return view == .document ? .plain : .float(view)
        }
        guard proofDisplay.isActive, let setup = proofDisplay.setup else { return .plain }
        let reconciled = setup.reconciled(isCmykDocument: doc.isCmyk)
        return .proof(profile: reconciled.profile,
                      setupJSON: reconciled.jsonText(gamutWarning: proofDisplay.gamutWarning))
    }
}
