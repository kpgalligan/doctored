import Foundation

// `execute` answers a name with no handler as `Unknown tool: <name>` before any replay, wait,
// depth or mode gate (a renamed tool's earlier name adds its current one, `LegacyNames`). Then,
// on the RAW arguments of every live call, before the path guard, the editing-state gates and
// every colour-mode table, it refuses an argument the tool's catalog `inputSchema` does not
// declare, naming the key and what the tool takes, so a misspelled or guessed key is never
// answered `ok` without it. `document_id` is always accepted. A tool that takes the layer's
// other spelling (`index` for a declared `layer`, or `layer` for a declared `index`) has it
// renamed to the declared one first, so its handler and its recorded step see one spelling.
// The player's own Action steps skip the check (`ActionPlayer.isPlaying`): a saved step holding
// a key an earlier build or a model recorded replays as it always has. A step authored now
// (`save_action`, the Actions window's Edit JSON sheet) takes the same check by step number
// (`authoredStepRefusal`), less `recordedOnlyArguments` (keys the app's own recorder writes,
// never accepted live), and a step carried unchanged from the file being replaced or repaired is
// not re-checked: `carriedSteps(fromJSON:)` reads that file's raw JSON, never `Action.decode`, so
// a file that does not decode keeps the exemption, and matches by content. `import_action` and
// Import… install a bundle as written and name each such key (`undeclaredStepNotice`).
// `apply_filter` keeps its own per-filter check (`refuseUnknownFilterArguments`), which also
// runs at replay. Keys `execute` and the handlers add later (`native_stroke`, `analysis_scope`,
// `params`, `__appearance`, the recorder's pins) are added after this check, so a caller cannot
// pass an internal one (`__appearance`, a recorded `migration`).

extension AgentServer {
    /// `Unknown tool: <name>` for a name with no handler, else nil; for a renamed tool's earlier
    /// name, `Unknown tool: <name> — <LegacyNames.renamedToolNote>`. `execute` asks it first, so a
    /// typo'd name is never answered by a gate that names a depth or a colour mode; the parity
    /// check at server start keeps `handlers` equal to the catalog.
    func unknownToolResult(_ tool: String) -> String? {
        guard Self.handlers[tool] == nil else { return nil }
        guard let note = LegacyNames.renamedToolNote(tool) else {
            return errorResult("Unknown tool: \(tool)")
        }
        return errorResult("Unknown tool: \(tool) — \(note)")
    }

    /// Each tool's declared top-level arguments, its `inputSchema.properties` keys
    /// (`AgentPathGuard.catalogFailure` parses the catalog the same way); `[:]` when the catalog
    /// does not parse, which the start-up check already refuses.
    static func declaredNames(in catalog: String) -> [String: Set<String>] {
        guard let tools = (try? JSONSerialization.jsonObject(with: Data(catalog.utf8)))
                as? [[String: Any]] else { return [:] }
        var names: [String: Set<String>] = [:]
        for tool in tools {
            guard let name = tool["name"] as? String else { continue }
            let schema = tool["inputSchema"] as? [String: Any] ?? [:]
            names[name] = Set((schema["properties"] as? [String: Any] ?? [:]).keys)
        }
        return names
    }

    /// Every tool's declared arguments, read once from the catalog; a tool missing from it is
    /// not checked.
    static let declaredArgumentNames: [String: Set<String>] =
        declaredNames(in: (try? AgentServer.shared.catalogJSON()) ?? "[]")

    /// The tools that declare `layer` and take `index` for it: their resolvers read either
    /// spelling (`structuralLayerIndex`, `structuralIndices`, the 16-bit `precisionScalarTool`
    /// route), and drives, probes and recordings use both. `execute` renames `index` to `layer`.
    static let indexSpellingTools: Set<String> = [
        "add_adjustment_layer", "add_fill_layer", "add_layer_mask", "add_shape_layer",
        "add_text", "add_text_layer", "apply_image", "arrange_layer", "art_history_brush_stroke",
        "background_eraser_stroke", "blur_stroke", "brush_stroke", "clone_stamp",
        "content_aware_fill", "content_aware_move", "copy", "cut", "distort_layer", "dodge_burn",
        "edit_adjustment_layer", "edit_fill_layer", "edit_shape_layer", "edit_text_layer",
        "equalize", "erase_selection", "eraser_stroke", "fill", "fill_path", "fill_selection",
        "frequency_separation", "get_mask_properties", "get_shape_layer", "get_vector_mask",
        "gradient", "heal_stroke", "histogram", "history_brush_stroke", "layer_via_copy",
        "layer_via_cut", "magic_eraser", "merge_group", "modify_scalar", "new_layer",
        "patch_region", "place_image", "preview_content_aware_fill", "put_pixels",
        "rasterize_artwork", "red_eye", "red_eye_auto", "remove_layer_mask", "remove_stroke",
        "remove_vector_mask", "sample_pixel", "save_style_preset", "select_magic_wand",
        "set_layer_clipped", "set_layer_label", "set_layer_lock", "set_layer_mask_enabled",
        "set_layer_style", "set_mask_properties", "set_vector_mask", "set_vector_mask_properties",
        "sharpen_stroke", "smudge_stroke", "sponge_stroke", "spot_heal_stroke",
        "stroke_selection", "transform_layer",
    ]

    /// The tools that declare `index` and take `layer` for it (`structuralLayerIndex`);
    /// `execute` renames `layer` to `index`.
    static let layerSpellingTools: Set<String> = [
        "delete_layer", "duplicate_layer", "duplicate_to_new_document", "merge_down",
        "set_layer_properties", "ungroup_layers",
    ]

    /// Tools whose handler checks its own arguments: `apply_filter`'s schema is the union of
    /// every filter's keys, and `refuseUnknownFilterArguments` refuses by the named filter's.
    static let ownArgumentCheckTools: Set<String> = ["apply_filter"]

    /// Keys the app's own recorder writes that no live call may pass: accepted in a stored step.
    /// `migrate_raw_decoder`'s `migration` is recorded by RawDecoderMigration and read by its
    /// handler only during playback.
    static let recordedOnlyArguments: [String: Set<String>] = ["migrate_raw_decoder": ["migration"]]

    /// One step (1-based, as `Action.decode` numbers them) and its keys its tool does not declare.
    struct UndeclaredStepArguments: Equatable {
        let step: Int
        let tool: String
        let keys: [String]
    }

    /// A step as a file holds it: the tool and arguments `Action.decode` would read
    /// (`LegacyNames.currentTool` / `currentArguments` applied), less `document_id`.
    struct CarriedStep {
        let tool: String
        let arguments: [String: Any]
    }

    /// `arguments` with the layer's other spelling renamed to the one `tool` declares
    /// (`indexSpellingTools`, `layerSpellingTools`); unchanged for any other tool.
    static func renamingLayerSpelling(tool: String, arguments: [String: Any]) -> [String: Any] {
        var renamed = arguments
        if indexSpellingTools.contains(tool), renamed["layer"] == nil,
           let value = renamed.removeValue(forKey: "index") {
            renamed["layer"] = value
        } else if layerSpellingTools.contains(tool), renamed["index"] == nil,
                  let value = renamed.removeValue(forKey: "layer") {
            renamed["index"] = value
        }
        return renamed
    }

    /// The sorted keys of `arguments` (already renamed) that `tool` does not declare, `document_id`
    /// aside; [] for `ownArgumentCheckTools` and for a tool the catalog lacks.
    static func undeclaredKeys(tool: String, arguments: [String: Any]) -> [String] {
        guard !ownArgumentCheckTools.contains(tool),
              let declared = declaredArgumentNames[tool] else { return [] }
        return arguments.keys.filter { $0 != "document_id" && !declared.contains($0) }.sorted()
    }

    /// The live call's arguments, with the layer's other spelling renamed to the declared one,
    /// or the refusal of every key the tool's schema does not declare (`document_id` is always
    /// accepted). The player's own step, `ownArgumentCheckTools` and a tool the catalog lacks
    /// pass unchanged.
    func declaredArguments(tool: String, arguments: [String: Any]) throws -> [String: Any] {
        guard !ActionPlayer.isPlaying, !Self.ownArgumentCheckTools.contains(tool),
              let declared = Self.declaredArgumentNames[tool] else { return arguments }
        let renamed = Self.renamingLayerSpelling(tool: tool, arguments: arguments)
        let unknown = Self.undeclaredKeys(tool: tool, arguments: renamed)
        guard !unknown.isEmpty else { return renamed }
        throw undeclaredArgumentError(
            tool: tool, unknown: unknown, takes: declared.sorted(),
            hint: undeclaredArgumentHint(tool: tool, unknown: unknown, arguments: renamed))
    }

    /// Every step of `action` (disabled ones too) whose renamed arguments hold keys its tool
    /// does not declare, less `recordedOnlyArguments[tool]`, in step order.
    static func undeclaredStepArguments(in action: Action) -> [UndeclaredStepArguments] {
        var found: [UndeclaredStepArguments] = []
        for (index, step) in action.steps.enumerated() {
            let renamed = renamingLayerSpelling(tool: step.tool, arguments: step.arguments)
            let recorded = recordedOnlyArguments[step.tool] ?? []
            let keys = undeclaredKeys(tool: step.tool, arguments: renamed)
                .filter { !recorded.contains($0) }
            guard !keys.isEmpty else { continue }
            found.append(UndeclaredStepArguments(step: index + 1, tool: step.tool, keys: keys))
        }
        return found
    }

    /// Each entry of `data`'s top-level `steps` array that is an object with a string `tool`,
    /// read with `JSONSerialization` and NEVER through `Action.decode`, so a step left as it was
    /// in a file whose other steps do not decode still counts. It mirrors `Action`'s
    /// `stepShape`/`decodeStep` reading of a step: the tool through `LegacyNames.currentTool`,
    /// the arguments through `LegacyNames.currentArguments`. A missing or non-object `arguments`
    /// reads as [:]; any other entry is skipped; [] for nil, or for data that is not a JSON
    /// object with a `steps` array.
    static func carriedSteps(fromJSON data: Data?) -> [CarriedStep] {
        guard let data,
              let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let steps = object["steps"] as? [Any] else { return [] }
        return steps.compactMap { entry in
            guard let step = entry as? [String: Any], let named = step["tool"] as? String else {
                return nil
            }
            let tool = LegacyNames.currentTool(named)
            var arguments = (step["arguments"] as? [String: Any])
                .map { LegacyNames.currentArguments(tool: tool, $0) } ?? [:]
            arguments.removeValue(forKey: "document_id")
            return CarriedStep(tool: tool, arguments: arguments)
        }
    }

    /// The refusal of the first step of an authored `action` that holds an undeclared key and
    /// is not carried: no entry of `carried()` has its tool and `NSDictionary`-equal arguments
    /// (the step's less `document_id`). Matched by content, not position, so a deleted or
    /// reordered step changes nothing; `carried` is evaluated only when a step holds an
    /// undeclared key. "step N: " and the live call's sentence; nil when none.
    func authoredStepRefusal(
        _ action: Action, carriedFrom carried: @autoclosure () -> [CarriedStep]
    ) -> String? {
        let found = Self.undeclaredStepArguments(in: action)
        guard !found.isEmpty else { return nil }
        let carriedSteps = carried()
        for entry in found {
            let step = action.steps[entry.step - 1]
            var arguments = step.arguments
            arguments.removeValue(forKey: "document_id")
            let isCarried = carriedSteps.contains {
                $0.tool == step.tool && ($0.arguments as NSDictionary).isEqual(to: arguments)
            }
            guard !isCarried else { continue }
            let renamed = Self.renamingLayerSpelling(tool: step.tool, arguments: step.arguments)
            let declared = Self.declaredArgumentNames[step.tool] ?? []
            let error = undeclaredArgumentError(
                tool: step.tool, unknown: entry.keys, takes: declared.sorted(),
                hint: undeclaredArgumentHint(tool: step.tool, unknown: entry.keys,
                                             arguments: renamed))
            return "step \(entry.step): " + error.message
        }
        return nil
    }

    /// What an import says of the steps it installed as written: `step N: <tool> has no
    /// argument <keys>` per step, joined by "; ", then that a run ignores them; nil for [].
    func undeclaredStepNotice(_ found: [UndeclaredStepArguments]) -> String? {
        guard !found.isEmpty else { return nil }
        let clauses = found.map { "step \($0.step): \($0.tool) has no argument \(quoted($0.keys))" }
        let total = found.reduce(0) { $0 + $1.keys.count }
        return clauses.joined(separator: "; ")
            + (total == 1 ? " (kept as written; a run ignores it)"
                : " (kept as written; a run ignores them)")
    }

    /// The sentence that says where an undeclared key belongs: the adjustment-layer tools'
    /// `params`, else the first unknown key's — another tool's dynamics, Pencil tip or linear
    /// ink, the Sponge's vibrance or the other retouch brushes' sample_all_layers, and the
    /// `color_space` gate. nil when none applies.
    func undeclaredArgumentHint(tool: String, unknown: [String], arguments: [String: Any])
        -> String? {
        if let hint = adjustmentLayerParamsHint(arguments, tool: tool, stray: unknown) {
            return hint
        }
        for key in unknown.sorted() {
            guard let hint = Self.keyHint(key, tool: tool, arguments: arguments) else { continue }
            let last = hint.last
            return last == "." || last == "?" || last == "!" ? hint : hint + "."
        }
        return nil
    }

    /// `undeclaredArgumentHint`'s per-key sentence, from each sentence's own builder.
    private static func keyHint(_ key: String, tool: String, arguments: [String: Any]) -> String? {
        if ["dynamics", "tilts", "rotations"].contains(key), !dynamicsStrokeTools.contains(tool) {
            return foreignDynamicsRefusal(key: key, tool: tool)
        }
        if key == "aliased", !aliasedStrokeTools.contains(tool) {
            return aliasedToolRefusal(tool)
        }
        if FloatPaint.linearInkKeys.contains(key), FloatPaint.tools.contains(tool) {
            return FloatPaint.foreignInkRefusal(key: key, tool: tool)
        }
        if key == "vibrance", ["blur_stroke", "sharpen_stroke", "smudge_stroke"].contains(tool) {
            return vibranceRefusal
        }
        if key == "sample_all_layers", tool == "sponge_stroke" {
            return sampleAllLayersRefusal
        }
        if key == "color_space" {
            return DocumentPrecision.colorSpaceGate(tool: tool, arguments: arguments)
        }
        return nil
    }

    /// The start-up check's clause for the sets above (`enforceCatalogParity`): a named tool the
    /// catalog lacks, an `indexSpellingTools` tool that does not declare `layer` or declares
    /// `index`, a `layerSpellingTools` tool the reverse; nil when there is none.
    static func argumentCheckFailure(_ catalog: String) -> String? {
        let names = declaredNames(in: catalog)
        var clauses: [String] = []
        for tool in indexSpellingTools.union(layerSpellingTools).union(ownArgumentCheckTools)
            .union(recordedOnlyArguments.keys).sorted() where names[tool] == nil {
            clauses.append("\(tool) is named by the argument check and missing from the catalog")
        }
        for tool in indexSpellingTools.sorted() {
            guard let declared = names[tool],
                  !declared.contains("layer") || declared.contains("index") else { continue }
            clauses.append("\(tool) takes index for layer, so it must declare layer and not index")
        }
        for tool in layerSpellingTools.sorted() {
            guard let declared = names[tool],
                  !declared.contains("index") || declared.contains("layer") else { continue }
            clauses.append("\(tool) takes layer for index, so it must declare index and not layer")
        }
        return clauses.isEmpty ? nil : "argument check: " + clauses.joined(separator: ", ")
    }

    /// `<tool> has no argument "<k>" — it takes <the declared keys>.`, then `hint` when given:
    /// the one sentence every strict refusal uses.
    func undeclaredArgumentError(
        tool: String, unknown: [String], takes: [String], hint: String? = nil
    ) -> ToolError {
        let takesText = takes.isEmpty
            ? "it takes no arguments" : "it takes " + Self.joinedWithAnd(takes.sorted())
        var message = "\(tool) has no argument \(quoted(unknown)) — \(takesText)."
        if let hint { message += " " + hint }
        return ToolError(message: message)
    }

    /// `a`, `a and b`, `a, b and c`.
    static func joinedWithAnd(_ items: [String]) -> String {
        guard let last = items.last, items.count > 1 else { return items.first ?? "" }
        return items.dropLast().joined(separator: ", ") + " and " + last
    }
}
