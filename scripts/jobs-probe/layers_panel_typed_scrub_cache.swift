import AppKit

// "layers panel typed scrub cache": the Layers panel's 16-bit and 32-bit float Opacity and Fill
// drags render through the drag session's scrub cache (`PrecisionOpacityDrag`,
// `RasterPrecisionScrubCache`), which keeps the composite below the dragged record and, for a
// gradient map, the map's targets; every tick's preview is exactly an ordinary preparation of the
// document the drag builds, and a one-tick commit opens no cache. The panel's own tick bodies
// (`scrubOpacity`, `scrubFill`) are driven; no window is shown on screen and no event is posted.

private final class TypedScrubFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func row(_ what: String, _ body: () throws -> Void) {
        do { try body() } catch { failures.append("\(what): \(error)") }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

private func typedCounts(_ below: UInt64, _ adjusted: UInt64, _ reused: UInt64)
    -> RasterPrecisionScrubCache.Counts
{
    RasterPrecisionScrubCache.Counts(belowBuilds: below, adjustedBuilds: adjusted, reusedRenders: reused)
}

private func typedScrubCounts(_ controller: EditorViewController) -> String {
    guard let session = controller.precisionOpacityDrag else { return "no session" }
    guard let counts = session.scrubCounts else { return "no cache" }
    return "(\(counts.belowBuilds), \(counts.adjustedBuilds), \(counts.reusedRenders))"
}

/// A preview's bytes.
private func previewBytes(_ image: CGImage?) -> Data? {
    image?.dataProvider?.data as Data?
}

/// What an Opacity tick at `value` on record `layer` must show: the ordinary typed preparation of
/// the document the drag builds, through no cache.
private func ordinaryPreview(_ document: ImageDocument, layer: Int, value: Double) throws -> Data? {
    guard let precision = document.doc?.precision,
          let next = try precision.settingLayerOpacity(layer, opacity: Float(value)) else { return nil }
    return previewBytes(PreparedDocumentEdit(try RasterDocument(precision: next)).preview)
}

/// Drives three non-ended ticks of `tick` and waits after each for counts `(below, adjusted,
/// tick index)` and a fresh preview, which `check` then inspects. False once a tick timed out.
private func scrubTicks(
    _ findings: TypedScrubFindings, _ controller: EditorViewController, what: String,
    values: [Double], below: UInt64, adjusted: UInt64,
    tick: (Double) -> Void, check: (Int, Double, CGImage?) throws -> Void
) throws -> Bool {
    var prior: CGImage?
    for (index, value) in values.enumerated() {
        tick(value)
        let want = typedCounts(below, adjusted, UInt64(index))
        do {
            try pumpUntil({
                controller.precisionOpacityDrag?.scrubCounts == want
                    && controller.canvas.previewImage != nil
                    && controller.canvas.previewImage !== prior
            }, seconds: 30)
        } catch {
            findings.check(false, "\(what) tick \(index) never showed (\(below), \(adjusted), \(index)) "
                           + "and a fresh preview: counts \(typedScrubCounts(controller))")
            return false
        }
        prior = controller.canvas.previewImage
        try check(index, value, prior)
    }
    return true
}

/// "layers panel typed scrub cache": on the 64 × 48 RGB 16 and RGB 32 documents with a Classic
/// gradient map above the photo, an Opacity drag on the map builds the planes once and reuses them,
/// each preview equal to the ordinary preparation; the ended tick commits one step and releases
/// the session; a one-tick commit opens no cache; at 16 bits a Fill drag on a drop-shadowed layer
/// above the map keeps the composite below only.
func verifyLayersPanelTypedScrubCache() throws {
    let tag = "[layers panel typed scrub cache]"
    let findings = TypedScrubFindings(tag)
    let alerts = AutomationAlerts.recorded.count
    for row in colourModeRows() where ["RGB 16", "RGB 32"].contains(row.name) {
        findings.row(row.name) {
            let opened = try openColourModeRow(row, tag: tag)
            defer { opened.document.close() }
            let document = opened.document
            let controller = opened.controller
            let added = try agentOK("add_adjustment_layer", document, [
                "op": "gradient_map",
                "params": ["method": "classic", "gradient": ["stops": [
                    ["position": 0, "color": "#203060"],
                    ["position": 0.5, "color": "#c04020", "opacity": 0.8],
                    ["position": 1, "color": "#f0d090"],
                ]]],
            ])
            guard let map = added["layer"] as? Int else {
                throw ProbeFailure(description: "\(tag) \(row.name): add_adjustment_layer gave no layer: \(added)")
            }
            document.setLayerSelection(.single(map))
            document.undoManager?.removeAllActions()
            guard let panel = controller.layersPanel else {
                throw ProbeFailure(description: "\(tag) \(row.name): no Layers panel")
            }
            _ = panel.view
            panel.reload()

            let opened0 = PrecisionOpacityDrag.scrubCachesOpened
            let entries = document.history.cursor
            let ticked = try scrubTicks(
                findings, controller, what: "\(row.name) Opacity", values: [0.8, 0.6, 0.4],
                below: 1, adjusted: 1, tick: { panel.scrubOpacity($0, ended: false) }
            ) { index, value, shown in
                let want = try ordinaryPreview(document, layer: map, value: value)
                findings.check(want != nil && previewBytes(shown) == want,
                               "\(row.name) Opacity tick \(index) shows another picture than the "
                               + "ordinary preparation")
            }
            guard ticked else { return }
            panel.scrubOpacity(0.3, ended: true)
            findings.check(controller.precisionOpacityDrag == nil && controller.canvas.previewImage == nil,
                           "\(row.name): the ended tick left the session or its preview")
            findings.check(PrecisionOpacityDrag.scrubCachesOpened == opened0 + 1,
                           "\(row.name): the drag opened "
                           + "\(PrecisionOpacityDrag.scrubCachesOpened - opened0) caches")
            findings.check(document.history.cursor == entries + 1
                           && document.undoManager?.undoActionName == "Layer Opacity",
                           "\(row.name): the drag made \(document.history.cursor - entries) steps, the "
                           + "last \"\(document.undoManager?.undoActionName ?? "none")\"")

            let opened1 = PrecisionOpacityDrag.scrubCachesOpened
            let commitEntries = document.history.cursor
            panel.scrubOpacity(0.5, ended: true)
            findings.check(PrecisionOpacityDrag.scrubCachesOpened == opened1,
                           "\(row.name): a one-tick commit opened "
                           + "\(PrecisionOpacityDrag.scrubCachesOpened - opened1) caches")
            findings.check(document.history.cursor == commitEntries + 1,
                           "\(row.name): a one-tick commit made "
                           + "\(document.history.cursor - commitEntries) steps")

            guard row.name == "RGB 16" else { return }
            // A drop-shadowed raster above the map, the Fill row's target.
            _ = try agentOK("new_layer", document, ["name": "Top"])
            let top = document.activeLayerIndex
            _ = try agentOK("select_rect", document, ["x": 12, "y": 8, "width": 36, "height": 26])
            _ = try agentOK("fill_selection", document, ["color": "#20a040"])
            _ = try agentOK("deselect", document)
            let shadow: [String: Any] = ["effects": [[
                "type": "drop_shadow", "angle": 90, "use_global_light": false, "distance": 4, "size": 5,
            ]]]
            _ = try agentOK("set_layer_style", document, ["layer": top, "style": shadow])
            document.setLayerSelection(.single(top))
            document.undoManager?.removeAllActions()
            panel.reload()
            let fillTicked = try scrubTicks(
                findings, controller, what: "RGB 16 Fill", values: [0.5, 0.4, 0.3],
                below: 1, adjusted: 0, tick: { panel.scrubFill($0, ended: false) }
            ) { _, _, _ in }
            guard fillTicked else { return }
            findings.check(controller.precisionOpacityDrag?.scrubCounts == typedCounts(1, 0, 2),
                           "three Fill ticks counted \(typedScrubCounts(controller)), want (1, 0, 2)")
            panel.scrubFill(0.2, ended: true)
            findings.check(controller.precisionOpacityDrag == nil,
                           "the ended Fill tick left the session")
        }
    }
    findings.check(AutomationAlerts.recorded.count == alerts,
                   "the typed scrubs presented \(AutomationAlerts.recorded.suffix(3))")
    try findings.finish()
    print("PASS: layers panel typed scrub cache — on RGB 16 and RGB 32 an Opacity drag on a gradient "
          + "map renders through one scrub cache (1, 1, 0..2), every preview equals the ordinary "
          + "preparation, the ended tick is one Layer Opacity step, a one-tick commit opens no "
          + "cache, and a 16-bit Fill drag above the map keeps the composite below (1, 0, 2)")
}
