import Foundation

// The four library tools and `save_gradient` are `nonRecordable` — a library write is a
// preference, never a step — and `documentFree`. `gradient`'s `stops`, a gradient fill layer's
// `gradient.stops` and a gradient map's `params.gradient.stops` (add_adjustment_layer,
// edit_adjustment_layer, apply_filter; converted to the document's numbers by
// `gradientMapPresetArguments`, the Gradient Map dialog's Gradient pop-up) accept `{"name": …}`
// for a library gradient or a fixed built-in (`GradientPresetLibrary.named`: the library's
// first), resolved by the dispatcher before any handler (`gradientPresetArguments`), so a
// recorded step carries the stops and replays without the library. The two built-ins that read
// the shared colours refuse there: the colours are exempt from parity (app/CLAUDE.md), so no
// tool reads them.

/// The user's gradient library over MCP.
///
/// | Handler | UI path it mirrors |
/// |---|---|
/// | `listGradients` | the stop editor's Preset popup (`GradientStopsPane`) |
/// | `saveGradient` | the Preset popup's Save Preset… |
/// | `deleteGradient` | Edit ▸ Gradients ▸ Delete Gradient… (a row's `name`, or a broken `file`) |
/// | `importGradients` | Edit ▸ Gradients ▸ Import Gradients… |
/// | `exportGradients` | Edit ▸ Gradients ▸ Export Gradients… (every gradient; `names` picks some) |
extension AgentServer {
    /// This file's MCP tools; merged by AgentServer+Registry.swift.
    static let gradientsHandlers: [String: ToolHandler] = [
        "list_gradients": { $0.listGradients },
        "save_gradient": { $0.saveGradient },
        "delete_gradient": { $0.deleteGradient },
        "import_gradients": { $0.importGradients },
        "export_gradients": { $0.exportGradients },
    ]

    /// Facts for this file's tools; merged in AgentServer+Registry.swift.
    static let gradientsToolFacts: [String: ToolFacts] = [
        "list_gradients": [.nonRecordable, .documentFree],
        "save_gradient": [.nonRecordable, .documentFree],
        "delete_gradient": [.nonRecordable, .documentFree],
        "import_gradients": [.nonRecordable, .documentFree],
        "export_gradients": [.nonRecordable, .documentFree],
    ]

    /// Mirrors the Preset popup's rows: the library, by name, and the fixed built-ins
    /// (`builtins`; `gradients` stays the library alone).
    func listGradients(_ a: [String: Any]) throws -> String {
        try gradientLibrary {
            let listing = try GradientPresetLibrary.listing()
            let rows = listing.entries.map { entry in
                entry.item.fields.merging(["file": entry.file]) { _, new in new }
            }
            return try jsonResult([
                "gradients": rows,
                "builtins": GradientBuiltIn.fixedPresets.map(\.fields),
                "broken": listing.broken.map(\.json),
                "maximum_gradients": GradientPresetCodec.maximumEntries,
            ])
        }
    }

    /// Mirrors Save Preset…: `stops` (`gradient`'s rows) and `smoothness` under `name`.
    func saveGradient(_ a: [String: Any]) throws -> String {
        let name = try requiredString(a, "name")
        guard let rows = a["stops"] as? [[String: Any]],
              GradientPreset.stopCount.contains(rows.count) else {
            throw ToolError(message: "stops must be an array of 2 to 32 {position, color, "
                + "opacity?, midpoint?, opacity_midpoint?} objects")
        }
        let stops = try rows.enumerated().map { index, row -> GradientStop in
            try refuseNullOrBooleanNumbers(row, ["position", "opacity"], in: "stops[\(index)]")
            guard let position = doubleArg(row, "position") else {
                throw ToolError(message: "stops[\(index)].position must be 0…1")
            }
            var opacity = 1.0
            if row["opacity"] != nil {
                guard let value = doubleArg(row, "opacity") else {
                    throw ToolError(message: "stops[\(index)].opacity must be 0…1")
                }
                opacity = value
            }
            guard row["color"] is String else {
                throw ToolError(message: "stops[\(index)] requires color, a hex like #RRGGBB")
            }
            // A hex's own alpha scales the stop's opacity, as a fill layer's stops do.
            let color = try parseColor(row, "color", fallback: .black)
            let midpoint = try stopMidpoint(row, at: "stops[\(index)]")
            return GradientStop(
                position: position, color: LayerStyleColor.hex(color),
                opacity: opacity * Double(color.alphaComponent),
                midpoint: midpoint.color, opacityMidpoint: midpoint.opacity)
        }
        let smoothness = try gradientSmoothnessArgument(a)
        return try gradientLibrary {
            let saved = try GradientPresetLibrary.save(
                name: name, stops: stops, smoothness: smoothness,
                replace: boolArg(a, "replace") ?? false)
            return try jsonResult(["ok": true, "gradient": saved.fields])
        }
    }

    /// Removes ONE library file: `name` (a library gradient) or `file` (any file, a broken one
    /// included).
    func deleteGradient(_ a: [String: Any]) throws -> String {
        let name = stringArg(a, "name"), file = stringArg(a, "file")
        guard (name == nil) != (file == nil) else {
            throw ToolError(message: "delete_gradient takes exactly one of name or file — "
                + "a broken entry has no name.")
        }
        return try gradientLibrary {
            if let file {
                try GradientPresetLibrary.delete(file: file)
                return try jsonResult(["ok": true, "file": file])
            }
            try GradientPresetLibrary.delete(name: name ?? "")
            return try jsonResult(["ok": true, "name": name ?? ""])
        }
    }

    /// Reads one Doctored gradient file into the library.
    func importGradients(_ a: [String: Any]) throws -> String {
        let path = try requiredString(a, "path")
        let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory),
              !isDirectory.boolValue else {
            throw ToolError(message: "No file at \(url.path)")
        }
        return try gradientLibrary {
            let result = try GradientPresetLibrary.importFile(url)
            return try jsonResult(["ok": true, "imported": result.imported,
                                   "skipped": result.skipped, "file": url.path])
        }
    }

    /// Writes every library gradient, or `names`'s alone, as one Doctored gradient file.
    func exportGradients(_ a: [String: Any]) throws -> String {
        let path = try requiredString(a, "path")
        let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
        var names: [String]?
        if let raw = a["names"] {
            guard let list = raw as? [Any], !list.isEmpty, list.allSatisfy({ $0 is String }) else {
                throw ToolError(message: "names must be a non-empty array of gradient names.")
            }
            names = list.compactMap { $0 as? String }
        }
        return try gradientLibrary {
            let written = try GradientPresetLibrary.exportFile(to: url, names: names)
            return try jsonResult(["ok": true, "exported": written, "file": url.path])
        }
    }

    /// The dispatcher's one argument pass for library gradients
    /// (`GradientPresetLibrary.resolvedArguments`, then a gradient map's); refusals in-band.
    func gradientPresetArguments(tool: String, arguments: [String: Any]) throws -> [String: Any] {
        try gradientLibrary {
            let resolved = try GradientPresetLibrary.resolvedArguments(
                tool: tool, arguments: arguments)
            return try gradientMapPresetArguments(tool: tool, arguments: resolved)
        }
    }

    /// Mirrors the Gradient Map dialog's Gradient pop-up choosing a library gradient: a
    /// `gradient_map`'s `params.gradient.stops` given as `{"name": …}` becomes the gradient's
    /// stops in the target document's numbers (`GradientPreset.mapStops`; a CMYK document's as
    /// ink, `GradientFill.mapInkStops`), its smoothness where the call gives none, and method
    /// classic where the call names none. No document: the arguments unchanged, for the handler
    /// to refuse. A fixed built-in's name resolves too (`GradientPresetLibrary.named`), though the
    /// pop-up lists the library alone: its own fixed ramps stand where the built-ins would.
    private func gradientMapPresetArguments(tool: String, arguments: [String: Any]) throws
        -> [String: Any] {
        guard ["add_adjustment_layer", "edit_adjustment_layer", "apply_filter"].contains(tool),
              var params = arguments["params"] as? [String: Any],
              var gradient = params["gradient"] as? [String: Any],
              let name = GradientPresetLibrary.referencedName(gradient["stops"]),
              let document = try? target(arguments), let doc = document.doc
        else { return arguments }
        let op: String?
        switch tool {
        case "apply_filter":
            op = stringArg(arguments, "filter")
        case "edit_adjustment_layer":
            op = stringArg(arguments, "op")
                ?? (try? paintLayerIndex(arguments, document)).flatMap { doc.adjustmentPayload($0)?.op }
        default:
            op = stringArg(arguments, "op")
        }
        guard op == "gradient_map" else { return arguments }
        let preset = try GradientPresetLibrary.named(name)
        let space = AdjustmentColor.documentSpace(of: document)
        var fill = GradientFill()
        fill.stops = preset.mapStops(in: space)
        if doc.isCmyk, let typed = doc.precision {
            gradient["stops"] = fill.mapInkStops(CmykShownInks(document: typed, space: space))
        } else {
            gradient["stops"] = fill.mapParams["stops"]
        }
        if gradient["smoothness"] == nil || gradient["smoothness"] is NSNull {
            gradient["smoothness"] = preset.smoothness
        }
        params["gradient"] = gradient
        if params["method"] == nil { params["method"] = "classic" }
        var out = arguments
        out["params"] = params
        return out
    }

    /// A library refusal becomes an in-band `ToolError` with its own sentence.
    private func gradientLibrary<T>(_ body: () throws -> T) throws -> T {
        do {
            return try body()
        } catch let error as ToolError {
            throw error
        } catch {
            throw ToolError(message: error.localizedDescription)
        }
    }
}
