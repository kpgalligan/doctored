import AppKit

/// The Layers panel's FILL row: the selection's fill opacity (`LayerFill.swift`), the pixels'
/// own opacity under the layer's effects. It acts on the WHOLE selection, as Opacity does, and
/// shows the primary's value; enabled where the Layer Style item is (`canEditLayerFill`, the
/// editor's `layerFillAvailable`) and showing "—" elsewhere. A scrub is one undo step, "Layer
/// Fill Opacity": the byte live-edit trio at 8 bits, the editor's typed session
/// (`onPrecisionFillScrub`, `PrecisionOpacityDrag`'s `.fill`) at every other depth.
extension LayersPanelViewController {
    /// The row's enablement and the primary's value. The slider is not written while a drag is
    /// in flight: it already shows the value being scrubbed.
    func updateFillRow(_ document: ImageDocument?) {
        guard let document, let doc = document.doc, canEditLayerFill?() == true else {
            fillSlider.isEnabled = false
            fillValueLabel.stringValue = "—"
            return
        }
        fillSlider.isEnabled = true
        guard !fillDragActive else { return }
        let fill = doc.layerFillOpacity(document.activeLayerIndex)
        fillSlider.doubleValue = fill
        fillValueLabel.stringValue = "\(Int((fill * 100).rounded()))%"
    }

    /// The slider's action: the tick delivered with the mouse-up ends the scrub, as
    /// `opacityChanged` reads it; a change with no drag (keyboard) commits at once.
    @objc func fillChanged(_ sender: Any?) {
        let eventType = NSApp.currentEvent?.type
        let stillDragging = eventType == .leftMouseDragged || eventType == .leftMouseDown
        scrubFill(fillSlider.doubleValue, ended: !stillDragging)
    }

    /// ONE scrub tick, by value: the body the slider's action runs and the probe drives.
    ///
    /// The TYPED branch hands the tick to the editor's session and, on every `ended` tick,
    /// clears `fillDragActive` and THEN reloads, `scrubOpacity`'s rule: `documentDidChange`
    /// reduces every notification to a header refresh while the flag is set. The BYTE branch is
    /// the live-edit trio, every selected layer chained onto one handle, so the scrub is one live
    /// edit and one undo step; a layer already at this fill answers nil and is skipped.
    func scrubFill(_ value: Double, ended: Bool) {
        guard let document, let doc = document.doc, canEditLayerFill?() == true else { return }
        fillSlider.doubleValue = value
        fillValueLabel.stringValue = "\(Int((value * 100).rounded()))%"
        if doc.isHighDepth {
            fillDragActive = true
            onPrecisionFillScrub?(value, ended)
            if ended {
                fillDragActive = false
                reload()
            }
            return
        }
        let idx = document.activeLayerIndex
        let indices = document.selectedLayerIndices
        // A no-move click reproduces the slider's value exactly: no phantom undo step.
        if !fillDragActive, ended, doc.layerFillOpacity(idx) == value { return }
        if !fillDragActive {
            // `scrubOpacity`'s rule: a drag's ticks go through a scrub cache, a one-tick commit not.
            if ended {
                document.beginLiveEdit()
            } else {
                document.beginLiveScrub(at: indices.min() ?? idx)
            }
            fillDragActive = true
        }
        var updated = document.doc
        var moved = false
        for target in indices {
            // Byte-only (the typed scrub returned above); `try?` only satisfies the facade.
            if let next = try? updated?.withLayerFillOpacity(target, value) {
                updated = next
                moved = true
            }
        }
        if moved, let updated {
            document.updateLiveEdit(updated)
        }
        if ended {
            fillDragActive = false
            document.endLiveEdit(
                "Layer Fill Opacity",
                record: .selectionLayerStyle(
                    json: document.doc?.layerStylePayload(idx)?.json(),
                    layer: document.doc?.layerRef(idx), selectionCount: indices.count,
                    note: "Layer Fill Opacity"))
        }
    }

    /// The slider's read-only value, for the probes (`opacitySliderValue`'s twin).
    var fillSliderValue: Double { fillSlider.doubleValue }
}
