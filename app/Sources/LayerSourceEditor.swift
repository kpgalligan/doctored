import AppKit

/// What reopening a layer opens: the ONE rule behind every door back into a layer's description.
/// The Layers row's double-click and the thumbnail's (`LayersPanelViewController.editLayerSource`),
/// the thumbnail's double-click target (`LayerRowModel.reopensSource`), the Shape tools'
/// double-click and Layer ▸ Edit Shape / the row menu's Edit Shape
/// (EditorViewController+ShapeReopen.swift) all ask it, so no door swallows a double-click and
/// does nothing, and none opens what another refuses.
///
/// The kinds are mutually exclusive (one meta slot). A text or shape layer reopens wherever its
/// tool is admitted (`DocumentPrecision.allows`): the Text tool's click reopens text at every
/// depth, and a shape layer at 16 and 32 bits and in the colour modes the shape tools serve (a CMYK
/// layer on its sRGB appearance, `editShapeLayer`).
enum LayerSourceEditor: Equatable {
    /// A RAW layer's development (Layer ▸ Redevelop RAW…).
    case raw
    /// A fill layer's dialog, at every depth.
    case fill
    /// An adjustment layer's options, at every depth.
    case adjustment
    /// A text layer's on-canvas editor.
    case text
    /// A shape layer's re-edit box.
    case shape
    /// A plain raster layer's Layer Style: the row's double-click only, at 8-bit RGB.
    case layerStyle

    /// nil: nothing reopens. In order: a RAW source → `.raw`; any other retained source (one from
    /// an older file the open could not rasterize) → nil; a fill → `.fill`; an adjustment →
    /// `.adjustment`; text → `.text` where the Text tool is admitted, else nil; a shape → `.shape`
    /// where the shape tools are admitted, else nil; otherwise `.layerStyle`, and nil for a
    /// high-depth document.
    static func resolve(rawSource: Bool, retainedSource: Bool, fill: Bool, adjustment: Bool,
                        text: Bool, shape: Bool, in document: ImageDocument) -> LayerSourceEditor? {
        if rawSource { return .raw }
        if retainedSource { return nil }
        if fill { return .fill }
        if adjustment { return .adjustment }
        if text { return DocumentPrecision.allows(.text, document: document) ? .text : nil }
        if shape { return DocumentPrecision.allows(.shapeRect, document: document) ? .shape : nil }
        return document.doc?.isHighDepth == true ? nil : .layerStyle
    }

    /// The same rule for layer `idx`, each fact read from the document; nil without one.
    static func of(_ idx: Int, in document: ImageDocument) -> LayerSourceEditor? {
        guard let doc = document.doc else { return nil }
        return resolve(
            rawSource: doc.hasRetainedRawSource(idx), retainedSource: doc.hasRetainedSource(idx),
            fill: doc.fillPayload(idx) != nil, adjustment: doc.layerIsAdjustment(idx),
            text: doc.textPayload(idx) != nil, shape: doc.shapePayload(idx) != nil, in: document)
    }

    /// Whether the layer reopens its own source: every kind but Layer Style, which a plain layer
    /// opens from its row and never from its thumbnail.
    var reopensSource: Bool {
        switch self {
        case .raw, .fill, .adjustment, .text, .shape: return true
        case .layerStyle: return false
        }
    }
}
