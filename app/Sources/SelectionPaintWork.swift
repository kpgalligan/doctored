import AppKit

// Edit ▸ Fill…, Fill… with Pattern contents and Edit ▸ Stroke…'s band at 8 bits, resolved on main
// into one value the commit (`commitSelectionPaint`, EditorViewController+FillStroke.swift) and
// Fill…'s canvas preview (FillPreview.swift) both run: the preview on its worker over the captured
// revision, the commit inside its one undo step. A coverage target (a mask, a colour plane, an
// alpha channel) paints the colour's gray through the scratch plane (`PlaneAlgebra.fillColor`:
// 30/59/11 on a colour plane, Rec. 709 on a mask or alpha channel); a layer paints the colour or
// the pattern's tile through the core's selection fill, on the layer grown to the paint's reach
// first (`OperationCapture.paintDestination`).

/// One 8-bit selection paint: what it paints, where, and how, on the captured revision.
struct SelectionPaintWork {
    /// The paint: a coverage target's scratch fill of the colour's gray, a layer's colour in the
    /// document's bytes, or a pattern tile (straight RGBA8, each side 1…512).
    enum Paint {
        case gray(PlaneScratchOp)
        case color([UInt8])
        case pattern(rgba: [UInt8], width: Int, height: Int)
    }

    let capture: OperationCapture
    /// Canvas-sized coverage: the captured selection (Fill…, nil for the whole canvas) or the
    /// stroke's band.
    let mask: [UInt8]?
    let paint: Paint
    let mode: DrBlendMode
    /// 0…1, the core's unit.
    let opacity: Double
    /// Preserve Transparency as the commit takes it: off on a coverage target.
    let preserve: Bool
    /// The authored colour the recorded step carries; nil for a pattern.
    let color: NSColor?

    /// The document the paint rewrites: the capture's for a coverage target, else the layer grown
    /// to the paint's reach (never under Preserve Transparency, a transparency lock or Clear,
    /// which only takes alpha away).
    func destination() throws -> RasterDocument {
        if case .gray = paint { return capture.doc }
        return try capture.paintDestination(mask: mask, preserve: preserve || mode == DR_BLEND_CLEAR)
    }

    /// The painted document over `base` (`destination()`'s); nil when nothing changed.
    func rewrite(on base: RasterDocument) -> RasterDocument? {
        switch paint {
        case let .gray(op):
            return capture.applyingScratch(op, mask: mask)
        case let .color(rgba):
            return base.selectionFilled(
                capture.layerIndex, mask: mask, rgba: rgba, mode: mode, opacity: opacity,
                preserveTransparency: preserve)
        case let .pattern(rgba, width, height):
            return base.selectionFilledPattern(
                capture.layerIndex, mask: mask, tile: rgba, tileWidth: width, tileHeight: height,
                mode: mode, opacity: opacity, preserveTransparency: preserve)
        }
    }
}
