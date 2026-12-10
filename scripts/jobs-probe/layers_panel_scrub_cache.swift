import AppKit

// "layers panel opacity scrub cache": the Layers panel's 8-bit Opacity and Fill drags render
// through the document's scrub cache (`ImageDocument.liveScrub`, `RasterScrubCache`), which keeps
// the composite below the dragged entry and, for a gradient map, the map's targets, and every
// tick shows exactly what an ordinary render shows; a one-tick commit (a keyboard step or a typed
// value) opens no cache. The panel's own tick bodies (`scrubOpacity`, `scrubFill`) are driven;
// no window is shown on screen and no event is posted.

private final class ScrubFindings {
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

/// An image's straight RGBA8 bytes.
private func scrubBytes(_ image: RasterImage) -> [UInt8] {
    image.withPlateBytes { Array(UnsafeBufferPointer(start: $0, count: image.width * image.height * 4)) }
        ?? []
}

/// Whether the projection the document shows is exactly an ordinary render of its document.
private func showsTheRender(_ document: ImageDocument) -> Bool {
    guard let doc = document.doc, let shown = document.retainedByteProjection,
          let fresh = try? doc.render() else { return false }
    return scrubBytes(shown) == scrubBytes(fresh)
}

private func scrubCounts(_ document: ImageDocument) -> String {
    guard let counts = document.liveScrub?.counts else { return "no cache" }
    return "(\(counts.belowBuilds), \(counts.adjustedBuilds), \(counts.reusedRenders))"
}

private func wantedCounts(_ below: UInt64, _ adjusted: UInt64, _ reused: UInt64) -> RasterScrubCache.Counts {
    RasterScrubCache.Counts(belowBuilds: below, adjustedBuilds: adjusted, reusedRenders: reused)
}

/// "layers panel opacity scrub cache": on a 160 × 120 RGB 8 document with a gradient map above the
/// photo, an Opacity drag builds the planes once and reuses them; a one-tick commit opens no
/// cache; a Fill drag on a drop-shadowed layer above the map keeps the composite below only.
func verifyLayersPanelScrubCache() throws {
    let tag = "[layers panel opacity scrub cache]"
    let findings = ScrubFindings(tag)
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    let added = try agentOK("add_adjustment_layer", document, [
        "op": "gradient_map",
        "params": ["method": "classic", "gradient": ["stops": [
            ["position": 0, "color": "#203060"],
            ["position": 0.5, "color": "#c04020", "opacity": 0.8],
            ["position": 1, "color": "#f0d090"],
        ]]],
    ])
    guard let map = added["layer"] as? Int else {
        throw ProbeFailure(description: "\(tag) add_adjustment_layer gave no layer: \(added)")
    }
    document.setLayerSelection(.single(map))
    document.undoManager?.removeAllActions()
    guard let panel = controller.layersPanel else { throw ProbeFailure(description: "\(tag) no Layers panel") }
    _ = panel.view
    panel.reload()

    findings.row("the map's Opacity drag") {
        let opened = document.liveScrubsOpened
        let entries = document.history.cursor
        for (tick, value) in [0.8, 0.6, 0.4].enumerated() {
            panel.scrubOpacity(value, ended: false)
            findings.check(document.liveScrub != nil, "tick \(tick) renders through no scrub cache")
            findings.check(showsTheRender(document), "tick \(tick) shows another picture than the render")
        }
        findings.check(document.liveScrub?.counts == wantedCounts(1, 1, 2),
                       "three ticks counted \(scrubCounts(document)), want (1, 1, 2)")
        panel.scrubOpacity(0.3, ended: true)
        findings.check(document.liveScrub == nil && !document.isLiveEditing,
                       "the ended tick left the cache or the live edit open")
        findings.check(document.liveScrubsOpened == opened + 1,
                       "the drag opened \(document.liveScrubsOpened - opened) caches")
        findings.check(showsTheRender(document), "the ended tick shows another picture than the render")
        findings.check(document.history.cursor == entries + 1
                       && document.undoManager?.undoActionName == "Layer Opacity",
                       "the drag made \(document.history.cursor - entries) steps, the last "
                       + "\"\(document.undoManager?.undoActionName ?? "none")\"")
    }

    findings.row("a one-tick Opacity commit") {
        let opened = document.liveScrubsOpened
        let entries = document.history.cursor
        panel.scrubOpacity(0.4, ended: true)
        findings.check(document.liveScrubsOpened == opened,
                       "a one-tick commit opened \(document.liveScrubsOpened - opened) caches")
        findings.check(document.liveScrub == nil && !document.isLiveEditing,
                       "a one-tick commit left the cache or the live edit open")
        findings.check(document.history.cursor == entries + 1, "a one-tick commit made "
                       + "\(document.history.cursor - entries) steps")
        findings.check(showsTheRender(document), "a one-tick commit shows another picture than the render")
    }

    // A drop-shadowed raster above the map, the Fill row's target.
    _ = try agentOK("new_layer", document, ["name": "Top"])
    let top = document.activeLayerIndex
    _ = try agentOK("select_rect", document, ["x": 30, "y": 20, "width": 90, "height": 60])
    _ = try agentOK("fill_selection", document, ["color": "#20a040"])
    _ = try agentOK("deselect", document)
    let shadow: [String: Any] = ["effects": [[
        "type": "drop_shadow", "angle": 90, "use_global_light": false, "distance": 6, "size": 8,
    ]]]
    _ = try agentOK("set_layer_style", document, ["layer": top, "style": shadow])
    document.setLayerSelection(.single(top))
    document.undoManager?.removeAllActions()
    panel.reload()

    findings.row("a one-tick Fill commit") {
        let opened = document.liveScrubsOpened
        let entries = document.history.cursor
        panel.scrubFill(0.6, ended: true)
        findings.check(document.liveScrubsOpened == opened,
                       "a one-tick Fill commit opened \(document.liveScrubsOpened - opened) caches")
        findings.check(document.history.cursor == entries + 1
                       && document.undoManager?.undoActionName == "Layer Fill Opacity",
                       "a one-tick Fill commit made \(document.history.cursor - entries) steps")
        findings.check(showsTheRender(document), "a one-tick Fill commit shows another picture than the render")
    }

    findings.row("the Fill drag above the map") {
        for (tick, value) in [0.5, 0.4, 0.3].enumerated() {
            panel.scrubFill(value, ended: false)
            findings.check(document.liveScrub != nil, "Fill tick \(tick) renders through no scrub cache")
            findings.check(showsTheRender(document), "Fill tick \(tick) shows another picture than the render")
        }
        findings.check(document.liveScrub?.counts == wantedCounts(1, 0, 2),
                       "three Fill ticks counted \(scrubCounts(document)), want (1, 0, 2)")
        panel.scrubFill(0.2, ended: true)
        findings.check(document.liveScrub == nil && !document.isLiveEditing,
                       "the ended Fill tick left the cache or the live edit open")
        findings.check(showsTheRender(document), "the ended Fill tick shows another picture than the render")
    }

    try findings.finish()
    print("PASS: layers panel opacity scrub cache — an 8-bit Opacity drag on a gradient map renders "
          + "through one scrub cache (1, 1, 2), a Fill drag above it keeps the composite below "
          + "(1, 0, 2), every tick equals an ordinary render, and a one-tick commit opens no cache")
}
