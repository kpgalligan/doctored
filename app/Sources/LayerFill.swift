import AppKit

/// The Layers panel's FILL row: a layer's fill opacity (`LayerStyle.fillOpacity`, the opacity of
/// its pixels and never of its effects), read and written through the layer's WHOLE style. A byte
/// document writes through the style facade (`withLayerStylePayload`); a typed one through the
/// core's `layer_style` bookkeeping edit (`previewingNativeLayerStyle`, scale nil), the synchronous
/// call a slider's tracking loop can make on every tick, which the drag then publishes. Mirrored
/// for the agent by `set_layer_style`'s `fill_opacity` (AgentServer+LayerStyle.swift).
extension RasterDocument {
    /// Layer `idx`'s fill opacity; 1 for an unstyled layer. The cheap badge query runs first, so
    /// an unstyled row decodes nothing.
    func layerFillOpacity(_ idx: Int) -> Double {
        guard layerHasStyle(idx) else { return 1 }
        return layerStylePayload(idx)?.fillOpacity ?? 1
    }

    /// Layer `idx`'s style with its fill set to `fill`: the layer's own style, or the identity
    /// style when it has none. nil when the result renders nothing, which the core stores as no
    /// style at all, so a fill scrubbed back to 100 % on an unstyled layer leaves it unstyled.
    func fillStyle(_ idx: Int, _ fill: Double) -> LayerStyle? {
        var style = layerStylePayload(idx) ?? LayerStyle()
        style.fillOpacity = fill
        return style.isIdentity ? nil : style
    }

    /// The document with layer `idx`'s fill set to `fill`. nil when nothing changes (the core's
    /// no-op rule); a style that cannot be written as JSON also answers nil and never clears the
    /// layer's style. Throws the core's refusal.
    func withLayerFillOpacity(_ idx: Int, _ fill: Double) throws -> RasterDocument? {
        let style = fillStyle(idx, fill)
        guard isHighDepth else { return try withLayerStylePayload(idx, style) }
        var json: String?
        if let style {
            guard let encoded = style.json() else { return nil }
            json = encoded
        }
        return try previewingNativeLayerStyle(idx, json, scale: nil)
    }
}
