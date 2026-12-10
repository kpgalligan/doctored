import Foundation

extension AgentServer {
    /// This file's MCP tools; merged by AgentServer+Registry.swift.
    static let documentGeometryHandlers: [String: ToolHandler] = [
        "flip": flip,
    ]

    /// Facts for this file's tools (recording, selection, depth admission); merged in AgentServer+Registry.swift.
    static let documentGeometryToolFacts: [String: ToolFacts] = [
        // Phase 12F-1b: the EXACT canvas geometry. A zero-angle `crop` keeps
        // every raster and mask allocation; a quarter turn and a flip are a
        // Nearest PERMUTATION, so an extended-range component is only ever
        // copied. The FILTERED geometry is admitted too — a `crop`
        // with an angle (straighten), an arbitrary `rotate`, `image_size`,
        // the layer transforms and `transform_mask` — through the core's
        // premultiplied extended-range resampler, which clamps each RGB
        // component to the layer's own visible range (D3). `transform_again`
        // repeats a layer transform; with a selection it would transform the
        // selected PIXELS, which float does not admit, so
        // `DocumentPrecision.refusal` refuses that case by name.
        "flip": [.typedTool, .floatTool, .cmykTool],
    ]

    /// Publishes one checked exact canvas operation. Preparation happens once;
    /// a content-identical result returns a successful no-op before any undo
    /// group or document state is touched.
    func exactDocumentGeometry(_ document: ImageDocument, _ op: DocumentGeometry) throws -> String {
        guard let current = document.doc else { throw ToolError(message: "No image loaded") }
        let revision = document.revision
        let state = document.captureEditingState()
        // #1 Indexed phase 2c: an Indexed document's admitted plan, read before the edit
        // (`scripts/indexed-admission/measure.py`'s `rotate90-indexed`).
        let indexedPlan = IndexedDocument.geometryPlanBytes(current, op)
        let prepared: RasterDocument?
        do {
            prepared = try current.applyingDocumentGeometry(op)
        } catch {
            throw ToolError(message: error.localizedDescription)
        }
        guard document.doc === current, document.revision == revision, !document.isLiveEditing,
              document.isCurrentEditingState(state) else {
            throw ToolError(
                message: "The document or edit target changed while \(op.actionName) was running. No result was applied.")
        }
        guard let prepared else {
            return try structureNoOp(
                ["document": summary(document)],
                why: "the exact canvas operation produced identical stored document state.")
        }
        // The selection goes through the op's own map.
        try performGroupedEdit(document, op.actionName, changesCanvasGeometry: true,
                               resultingSelection: document.selectionCarried(through: op)) { _ in prepared }
        var reply: [String: Any] = ["ok": true, "document": summary(document)]
        if let indexedPlan { reply["working_memory_plan_bytes"] = indexedPlan }
        return try jsonResult(reply)
    }

    // The MCP `flip` tool mirrors Image ▸ Flip Horizontal / Flip Vertical.
    func flip(_ a: [String: Any]) throws -> String {
        let op: DocumentGeometry
        switch try requiredString(a, "axis") {
        case "horizontal": op = .flipHorizontal
        case "vertical": op = .flipVertical
        default: throw ToolError(message: "axis must be \"horizontal\" or \"vertical\"")
        }
        return try exactDocumentGeometry(try target(a), op)
    }

    // **12F-1b** made a `canvas_size` that would change NOTHING the house no-op at every depth:
    // `AgentServer.canvasSize` returns `structureNoOp` after the arguments are parsed and
    // validated and BEFORE `requireChannelBudget`/`performGroupedEdit` (six lines), mirroring the
    // sheet's own early return in `CanvasSizeSheetController.swift` — which needed no change — so
    // there is no history step and no dirtying at 8, 16 or float, and a recorded step or a
    // default-policy batch no longer halts on a document that is already the target size.
    // Registered in `AgentServer.coreHandlers` (AgentServer.swift).
    func canvasSize(_ a: [String: Any]) throws -> String {
        let document = try target(a)
        guard let doc = document.doc else { throw ToolError(message: "Document has no image") }
        guard let w = intArg(a, "width"), let h = intArg(a, "height") else {
            throw ToolError(message: "canvas_size requires width and height")
        }
        let anchors: [String: (col: Int, row: Int)] = [
            "top-left": (0, 0), "top": (1, 0), "top-right": (2, 0),
            "left": (0, 1), "center": (1, 1), "right": (2, 1),
            "bottom-left": (0, 2), "bottom": (1, 2), "bottom-right": (2, 2),
        ]
        let anchorName = stringArg(a, "anchor") ?? "center"
        guard let anchor = anchors[anchorName] else {
            throw ToolError(message: "anchor must be one of \(anchors.keys.sorted())")
        }
        // Mirrors the sheet's Extension color: `background_color` is parsed as `crop`'s is
        // (`commitCrop`; a Lab document takes the authored sRGB colour unquantized), before any
        // edit. Absent, the new area stays transparent (an Indexed or Bitmap one white, as before).
        let background: CropBackground?
        if a["background_color"] != nil {
            let color = doc.isLab
                ? try parseColor(a, "background_color", fallback: .white)
                : try qualifiedColor(a, "background_color", in: document, fallback: .white)
            background = try CropBackground.make(color, cmykInk: nil, in: doc)
        } else {
            background = nil
        }
        // A call that would change NOTHING is the house no-op, never an error
        // (12F-1b). It mirrors the Canvas Size sheet's own early return
        // (`CanvasSizeSheetController.swift`: dismiss, then `guard w !=
        // originalWidth || h != originalHeight`), which already makes no step and shows no alert at
        // every depth, and follows the precedents `move_layers` (dx = dy = 0),
        // `set_layer_properties`, the guide, channel, group and label tools
        // set. The anchor cannot matter: the origin is necessarily (0, 0).
        if w == doc.width && h == doc.height {
            return try structureNoOp(["document": summary(document)],
                why: "the canvas is already \(w) × \(h), so the anchor moves nothing.")
        }
        // The same channel-budget question the Canvas Size sheet asks first.
        try requireChannelBudget(document, width: w, height: h)
        // Matches the Canvas Size sheet: the anchor's column/row chooses how
        // much of the size delta lands left/above the old canvas origin.
        let (originX, originY) = RasterDocument.canvasSizeOrigin(oldWidth: doc.width,
            oldHeight: doc.height, newWidth: w, newHeight: h, anchor: anchor)
        // Read before the edit, only for a colour: whether it reaches any new area.
        let filled = background != nil && (w > doc.width || h > doc.height)
            && doc.canvasExtensionFills
        try performGroupedEdit(document, "Canvas Size", resultingSelection: document.selectionCarried(
            canvasWidth: w, height: h, originX: originX, originY: originY)) {
            try $0.canvasResized(w: w, h: h, originX: originX, originY: originY,
                                 background: background)
        }
        var reply: [String: Any] = ["ok": true, "document": summary(document)]
        if background != nil { reply["background_filled"] = filled }
        return try jsonResult(reply)
    }

    /// True only for the successful changed:false result shape of the
    /// canvas geometry tools (`rotate`, `flip`, `crop`, `canvas_size`): a
    /// no-op records no step. It is intentionally stateless so suppression
    /// cannot leak to a later call.
    static func isUnchangedCanvasGeometryResult(tool: String, result: String) -> Bool {
        guard ["rotate", "flip", "crop", "canvas_size"].contains(tool),
              let data = result.data(using: .utf8),
              let call = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              call["isError"] as? Bool == false,
              let content = call["content"] as? [[String: Any]] else { return false }
        for item in content where item["type"] as? String == "text" {
            guard let text = item["text"] as? String,
                  let payloadData = text.data(using: .utf8),
                  let payload = try? JSONSerialization.jsonObject(with: payloadData)
                    as? [String: Any] else { continue }
            if payload["ok"] as? Bool == true, payload["changed"] as? Bool == false {
                return true
            }
        }
        return false
    }
}
