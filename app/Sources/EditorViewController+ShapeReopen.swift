import AppKit

// The doors back into a shape layer besides its Layers row's double-click and its thumbnail
// (`LayersPanelViewController.editLayerSource`): a Shape tool's double-click on the active shape
// layer's box, Layer ▸ Edit Shape, and the row menu's Edit Shape. Each asks the one reopen rule
// (`LayerSourceEditor`) and opens through `editShapeLayer`. No MCP twin: reopening opens a session
// and edits nothing; the edit itself is `edit_shape_layer`'s.
extension EditorViewController {
    /// A Shape tool's double-click with no re-edit session open (`ImageCanvasView
    /// .onShapeDoubleClick`, `point` unclamped on the canvas): true when it lands on the box the
    /// active shape layer's reopen would draw — `chromeQuad`, within a handle's slop, as
    /// `shapeEditMouseDown` presses it — and the layer is reopened; the canvas then drops the
    /// anchor the first click set, so a double-click never leaves a zero-size shape. False
    /// anywhere else, and the press starts a new shape as a single click does.
    func shapeToolDoubleClicked(at point: CGPoint) -> Bool {
        guard let document, let doc = document.doc else { return false }
        let active = document.activeLayerIndex
        guard LayerSourceEditor.of(active, in: document) == .shape,
              let payload = doc.displayedShapePayload(active),
              let anchor = doc.describedAnchor(active)
        else { return false }
        // The session and style `editShapeLayer` would open with (`reopenedShapeSession`,
        // `shapeEditPreview`): the layer's own geometry and stroke, so the box tested is the box
        // the reopen draws.
        let session = Self.reopenedShapeSession(active, payload: payload, anchor: anchor)
        let style = ShapeToolStyle(
            fill: payload.fillColor, stroke: payload.strokeColor,
            strokeWidth: CGFloat(payload.strokeWidth), radius: CGFloat(payload.radius),
            join: payload.strokeJoin, dash: payload.strokeDash, align: payload.strokeAlign)
        let slop = ImageCanvasView.transformHandleSize / canvas.magnification
        let quad = shapeEditPreview(session, style: style)
            .chromeQuad(magnification: canvas.magnification)
        guard Self.quadGrabs(point, quad: quad, slop: slop) else { return false }
        editShapeLayer(active)
        return true
    }

    /// Layer ▸ Edit Shape and the Layers row menu's Edit Shape. The layer is the sender's
    /// `representedObject` (the row menu's clicked row, which under a multi-selection need not be
    /// the active layer), else the active layer (the Layer menu, the Command Palette). Beeps unless
    /// that layer reopens as a shape (`LayerSourceEditor`); `editShapeLayer` makes it active.
    @objc func editShape(_ sender: Any?) {
        guard let document else { return }
        let idx = Self.editShapeIndex(sender, in: document)
        guard LayerSourceEditor.of(idx, in: document) == .shape else {
            NSSound.beep()
            return
        }
        editShapeLayer(idx)
    }

    /// Enablement for `editShape(_:)`, on the same layer it would open; nil for any other item.
    /// Asked below the session guard in `validateUserInterfaceItem`, so it is disabled while a
    /// text, shape-edit or transform session is open.
    func validateEditShapeItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        guard item.action == #selector(editShape(_:)) else { return nil }
        guard let document else { return false }
        return LayerSourceEditor.of(Self.editShapeIndex(item, in: document), in: document) == .shape
    }

    /// The layer an Edit Shape item names: its represented layer index, else the active layer.
    private static func editShapeIndex(_ sender: Any?, in document: ImageDocument) -> Int {
        (sender as? NSMenuItem)?.representedObject as? Int ?? document.activeLayerIndex
    }
}
