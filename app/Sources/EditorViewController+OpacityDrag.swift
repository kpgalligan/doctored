import AppKit

// The byte opacity and fill drags hold `liveEditBase`, so
// `refuseLiveGestureMutation` refuses a foreign edit BY NAME and the revision cannot move under it.

/// The controller half of the typed Opacity and Fill drags (Phase 12E-2,
/// P7-27): it owns the session, so the whole gesture shares ONE capture, and
/// it is the only place the session is created or released.
extension EditorViewController {
    /// One tick of the Layers panel's opacity slider on a TYPED document.
    /// The first tick builds the session (and its one capture); every tick
    /// previews; `ended` commits exactly once and releases the session on
    /// EVERY exit, the throw included.
    func precisionOpacityScrub(_ value: Double, ended: Bool) throws {
        try precisionHeaderScrub(.opacity, value, ended: ended)
    }

    /// One tick of the Layers panel's Fill slider on a TYPED document, under
    /// the same rules as the opacity tick.
    func precisionFillScrub(_ value: Double, ended: Bool) throws {
        try precisionHeaderScrub(.fill, value, ended: ended)
    }

    /// The panel's closure target: the gesture is a UI action, so a refusal
    /// is shown in the document's own alert rather than swallowed.
    func precisionOpacityScrubbed(_ value: Double, ended: Bool) {
        guard let document = document else { return }
        do {
            try precisionOpacityScrub(value, ended: ended)
        } catch {
            document.presentError(error)
        }
    }

    /// The Fill row's closure target, as `precisionOpacityScrubbed`.
    func precisionFillScrubbed(_ value: Double, ended: Bool) {
        guard let document = document else { return }
        do {
            try precisionFillScrub(value, ended: ended)
        } catch {
            document.presentError(error)
        }
    }

    /// The one session body both rows share. A session for the OTHER row is
    /// a drag that ended without its `ended` tick: it is cancelled and a new
    /// one is made for this row.
    private func precisionHeaderScrub(
        _ property: PrecisionOpacityDrag.Property, _ value: Double, ended: Bool
    ) throws {
        guard let document = document else { return }
        let session: PrecisionOpacityDrag
        if let existing = precisionOpacityDrag, existing.property == property {
            session = existing
        } else {
            precisionOpacityDrag?.cancel()
            precisionOpacityDrag = nil
            // A refused capture (a live gesture, a closed owner) throws here
            // and nothing is stored, so the next tick tries again cleanly.
            session = try PrecisionOpacityDrag(document, canvas: canvas, property: property)
            precisionOpacityDrag = session
        }
        guard ended else {
            session.preview(opacity: value)
            return
        }
        defer { precisionOpacityDrag = nil }
        _ = try session.finish(opacity: value)
    }
}
