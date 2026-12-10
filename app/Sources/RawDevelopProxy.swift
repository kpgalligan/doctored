import AppKit

// The Develop cards' preview while a control moves (#251). While a slider is dragged at Fit, the
// Redevelop card's `RawLocalDevelopSession` (phase 1) and the import card's
// `RawDevelopPreviewSession` (File ▸ Open of a camera file, and Place; phase 2) develop the
// request on the Fit-size pick of the last exact base development and show that proxy; the
// release develops exactly. Both read the same rules here (`admits`, `recipeRuns`, `holds`), so
// one answer changes both. Apply, `edit_raw_development`, `inspect_raw_development` and the saved
// recipe only ever read exact results, and the frame at rest is always the exact one.
//
// The pick is the core's Fit rule (`RasterPrecisionImage.developPick`, `develop_inspect.rs`'s
// `cell_span` centre of each cell), so a pointwise development of it shown at divisor 1 is the
// exact Fit frame's own sample points. Only an exact develop makes a pick, from the base it
// developed (or the saved master when that is the base), kept under its camera key; a proxy
// needs the request's key to equal it and never decodes. The import card's exact develop hands
// its base to the pick through `RetainedRawDecoder.develop`'s `onBase`, and a proxy there runs
// `developed`; that card has no locals and cancels no develop. At proxy every source-pixel length is
// divided by the divisor and every source position is mapped onto the pick (`position`); a
// local's Sharpness and Noise Reduction are left out (fixed target-pixel radii), grain runs at
// size / divisor (floor 0.5), Presence scales itself with the plane. What runs exact instead:
// 100 %, a divisor of 1, explicit geometry, a vignette reference, camera locals (Camera EV,
// white balance), a range's colour sample, a remap, a generated mask with no memo, a camera
// setting whose key has no pick yet, a Texture move and a local Sharpness move below 0.

enum RawDevelopProxy {
    /// The pick of an exact base development, at `divisor`, with the base's descriptor, kept
    /// under `key` (`baseKey`).
    struct Base {
        let key: String
        let divisor: Int
        let document: RasterDocument
        let descriptor: RawSourceDescriptor
    }
    /// One proxy development: the shown image (layer 0 of `editing` or `final`), the base it ran
    /// on and the captured masks at the proxy's size, which the session keeps for the next.
    struct Result {
        let image: RasterPrecisionImage
        let base: Base
        let masks: [RasterRawLocalMask]
    }
    /// A proxy that cannot run; never a `RawLocalGenerationRefusal`.
    struct Unavailable: LocalizedError {
        let errorDescription: String?
    }

    static let status = "Preview while the control moves · the exact development follows on release"

    /// The Fit divisor of a `width` × `height` image: `RawDevelopViewport().region(width:height:)`'s.
    static func divisor(width: Int, height: Int) -> Int {
        RawDevelopViewport().region(width: width, height: height).divisor
    }

    /// The pick's size: `ceil(width / divisor) × ceil(height / divisor)`.
    static func size(width: Int, height: Int, divisor: Int) -> (width: Int, height: Int) {
        ((width + divisor - 1) / divisor, (height + divisor - 1) / divisor)
    }

    /// A source position (pixel-centre coordinates, the coverage commands') on the pick:
    /// `(X − ⌊d/2⌋ − 0.5) / d + 0.5`, clamped to 0…`extent` (the pick's side). Proxy pixel j's
    /// centre then maps back to source pixel `d·j + ⌊d/2⌋`, the centre of its whole cell. The
    /// master rule is the core's `cell_span` (`develop_inspect.rs`): centre = begin +
    /// ⌊(end − begin) / 2⌋. A partial last cell's centre is up to half a proxy pixel off.
    static func position(_ value: Double, divisor: Int, extent: Int) -> Double {
        let mapped = (value - Double(divisor / 2) - 0.5) / Double(divisor) + 0.5
        return min(max(mapped, 0), Double(extent))
    }

    /// `operations` at the pick's `width` × `height`: a radial's centre, a linear's ends and each
    /// brush dab's centre mapped by `position`; a radial's radii and a dab's radius divided by
    /// `divisor`; everything else as it is.
    static func scaled(_ operations: [[String: Any]], divisor: Int, width: Int,
                       height: Int) -> [[String: Any]] {
        let d = Double(divisor)
        func point(_ raw: Any?) -> Any? {
            guard let xy = raw as? [Double], xy.count == 2 else { return raw }
            return [position(xy[0], divisor: divisor, extent: width),
                    position(xy[1], divisor: divisor, extent: height)]
        }
        func command(_ raw: [String: Any]) -> [String: Any] {
            var result = raw
            switch raw["op"] as? String {
            case "radial":
                result["center"] = point(raw["center"])
                if let radius = raw["radius"] as? [Double] { result["radius"] = radius.map { $0 / d } }
            case "linear":
                result["from"] = point(raw["from"])
                result["to"] = point(raw["to"])
            case "brush":
                if let dabs = raw["dabs"] as? [[String: Any]] {
                    result["dabs"] = dabs.map { dab -> [String: Any] in
                        var scaled = dab
                        scaled["center"] = point(dab["center"])
                        if let radius = dab["radius"] as? Double { scaled["radius"] = radius / d }
                        return scaled
                    }
                }
            default: break
            }
            return result
        }
        return operations.map { operation in
            var result = operation
            switch operation["op"] as? String {
            case "create":
                if let mask = operation["mask"] as? [String: Any] { result["mask"] = command(mask) }
            case "mask":
                if let raw = operation["command"] as? [String: Any] { result["command"] = command(raw) }
            default: break
            }
            return result
        }
    }

    /// `recipe` at the proxy: each local's feather divided by `divisor`, its tone's Sharpness and
    /// Noise Reduction at 0 (the tone dropped when nothing is left), grain at
    /// `max(0.5, size / divisor)`.
    static func recipe(_ recipe: RawDevelopmentRecipe, divisor: Int) -> RawDevelopmentRecipe {
        var result = recipe
        guard var enhancements = result.enhancements else { return result }
        let d = Double(divisor)
        enhancements.locals = enhancements.locals.map { node in
            var node = node
            node.feather /= d
            if var tone = node.tone {
                tone.sharpness = nil
                tone.noiseReduction = nil
                node.tone = tone.isNeutral ? nil : tone
            }
            return node
        }
        if var grain = enhancements.grain {
            grain.size = max(0.5, grain.size / d)
            enhancements.grain = grain
        }
        result.enhancements = enhancements
        return result
    }

    /// The camera key of the request `settings` makes over `captured`: `RawLocalEvaluation
    /// .baseKey` of the descriptor `RawLocalWork.request`'s `desired` recipe gives.
    static func baseKey(_ captured: RawLocalState, settings: RawDevelopSettings) throws -> String {
        var global = captured.descriptor
        global.recipe = try captured.descriptor.recipe.updating(settings)
        return try RawLocalEvaluation.baseKey(global)
    }

    /// The memo of each generated kind a create's `mask` or a `mask` op's `command` names, made
    /// from the base `key` names; a miss throws `Unavailable`.
    static func memos(_ operations: [[String: Any]], key: String,
                      cache: RawLocalVariantCache) throws -> [RawLocalGeneratedKind: RasterRawLocalMask] {
        var found: [RawLocalGeneratedKind: RasterRawLocalMask] = [:]
        for operation in operations {
            let command: [String: Any]?
            switch operation["op"] as? String {
            case "create": command = operation["mask"] as? [String: Any]
            case "mask": command = operation["command"] as? [String: Any]
            default: command = nil
            }
            guard let command, let kind = try RawLocalGenerated.kind(of: command) else { continue }
            guard let memo = cache.generated(kind, baseKey: key) else {
                throw Unavailable(errorDescription: "The \(kind.title) mask is not made for this "
                    + "development yet, so the preview waits for the exact development.")
            }
            found[kind] = memo
        }
        return found
    }

    /// The recipe half of every card's rule: no explicit geometry, no vignette reference.
    static func recipeRuns(_ recipe: RawDevelopmentRecipe) -> Bool {
        recipe.sourceGeometry == nil && recipe.vignetteReference == nil
    }

    /// The gates both cards read: moving, not a redisplay, Fit, divisor > 1, a before side known,
    /// no held move (`holds`: H1, H2), and `key != nil && key == kept` (H3: a camera setting whose
    /// key has no kept pick stays exact).
    static func admits(moving: Bool, redisplay: Bool, viewport: RawDevelopViewport, divisor: Int,
                       before: Bool, held: Bool, key: String?, kept: String?) -> Bool {
        moving && !redisplay && !viewport.nativeDetail && divisor > 1 && before && !held
            && key != nil && key == kept
    }

    /// Main thread, cheap: whether a proxy can develop this request without the camera file.
    /// False on any throw, on a remap, on a resulting local with Camera EV, its own white balance
    /// or a colour sample, on a recipe `recipeRuns` refuses, and on a generated mask with no memo
    /// for `key`. The operations are replayed onto the captured nodes as `applying` replays them,
    /// masks aside.
    static func runs(captured: RawLocalState, settings: RawDevelopSettings,
                     operations: [[String: Any]], key: String, cache: RawLocalVariantCache) -> Bool {
        guard let recipe = try? captured.descriptor.recipe.updating(settings),
              recipeRuns(recipe) else { return false }
        var nodes = captured.nodes
        do {
            for operation in operations {
                guard let op = operation["op"] as? String, let id = operation["id"] as? String else {
                    return false
                }
                let index = nodes.firstIndex { $0.id == id }
                switch op {
                case "create":
                    guard index == nil else { return false }
                    var node = RawLocalNode(id: id, name: "Local \(nodes.count + 1)")
                    try node.update(operation)
                    nodes.append(node)
                case "update":
                    guard let index else { return false }
                    try nodes[index].update(operation)
                case "remove":
                    guard let index else { return false }
                    nodes.remove(at: index)
                case "reorder":
                    guard let index, let destination = (operation["index"] as? NSNumber)?.intValue,
                          nodes.indices.contains(destination) else { return false }
                    let node = nodes.remove(at: index)
                    nodes.insert(node, at: destination)
                case "mask":
                    guard index != nil else { return false }
                default:
                    return false
                }
            }
            guard !nodes.contains(where: {
                $0.exposureOffset != 0 || $0.whiteBalance != .inherit || $0.range?.color?.sample != nil
            }) else { return false }
            _ = try memos(operations, key: key, cache: cache)
        } catch { return false }
        return true
    }

    /// Worker thread. `base`'s pick at `divisor` under `key`: layer 0 of the base development
    /// through `developPick`, in a plain document (`RasterDocument.plainSource`).
    static func pick(_ base: (RasterDocument, RawSourceDescriptor), key: String, divisor: Int,
                     control: RasterJobControl) throws -> Base {
        guard let master = base.0.precision?.layerSource(0) else {
            throw Unavailable(errorDescription: "The base development has no native samples to preview from.")
        }
        let picked = try control.withChildOperation { try master.developPick(divisor: divisor, control: $0) }
        let document = try control.withChildOperation { try RasterDocument.plainSource(picked, control: $0) }
        return Base(key: key, divisor: divisor, document: document, descriptor: base.1)
    }

    /// Worker thread. `requested` developed on `base`'s pick, never decoding: `RawLocalEvaluation
    /// .developStages(snapshot: nil, previous: base.descriptor, previousSource: nil, layer: 0,
    /// masks: [], cache: RawLocalVariantCache(), base: (base.document, base.descriptor))` on
    /// `recipe(requested.recipe, divisor: base.divisor)`; layer 0 of `final`, else `Unavailable`.
    /// The import card's proxy (`RawDevelopPreviewSession`).
    static func developed(_ requested: RawSourceDescriptor, on base: Base, maximumScratch: UInt64,
                          control: RasterJobControl) throws -> RasterPrecisionImage {
        var request = requested
        request.recipe = recipe(requested.recipe, divisor: base.divisor)
        let developed = try RawLocalEvaluation.developStages(snapshot: nil, requested: request,
            previous: base.descriptor, previousSource: nil, layer: 0, masks: [],
            cache: RawLocalVariantCache(), maximumScratch: maximumScratch, control: control,
            base: (base.document, base.descriptor))
        guard let image = developed.final.precision?.layerSource(0) else {
            throw Unavailable(errorDescription: "The preview development has no native samples.")
        }
        return image
    }

    /// The bytes a session keeps between proxies at a `width` × `height` pick: the pick (8 B/px,
    /// 16 at float) and one u16 mask per captured local (2 B/px + 16).
    static func keptBytes(width: Int, height: Int, locals: Int, float: Bool) -> UInt64 {
        let pixels = UInt64(width) * UInt64(height)
        return pixels * (float ? 16 : 8) + UInt64(locals) * (pixels * 2 + 16)
    }

    /// The values whose move a proxy does not show (H1, H2): `"texture"`, the global Presence
    /// Texture, and per local `"<id>.texture"` and `"<id>.sharpness"`, from the last create or
    /// update naming the id with a `tone` key (absent or null reads 0), else the captured node.
    static func heldValues(recipe: RawDevelopmentRecipe, operations: [[String: Any]],
                           nodes: [RawLocalNode]) -> [String: Double] {
        var tones: [String: (texture: Double, sharpness: Double)] = [:]
        for node in nodes { tones[node.id] = (node.tone?.texture ?? 0, node.tone?.sharpness ?? 0) }
        for operation in operations {
            guard ["create", "update"].contains(operation["op"] as? String ?? ""),
                  let id = operation["id"] as? String, let raw = operation["tone"] else { continue }
            let tone = raw as? [String: Any]
            func value(_ key: String) -> Double {
                (tone?[key] as? NSNumber)?.doubleValue ?? (tone?[key] as? Double) ?? 0
            }
            tones[id] = (value("texture"), value("sharpness"))
        }
        var values = ["texture": recipe.enhancements?.presence?.texture ?? 0]
        for (id, tone) in tones {
            values[id + ".texture"] = tone.texture
            values[id + ".sharpness"] = tone.sharpness
        }
        return values
    }

    /// Whether the move from `previous` to `next` stays exact: a Texture value changed (H1), or a
    /// local's Sharpness changed with either value below 0 (H2). A missing key reads 0.
    static func holds(_ previous: [String: Double], _ next: [String: Double]) -> Bool {
        for key in Set(previous.keys).union(next.keys) {
            let old = previous[key] ?? 0, new = next[key] ?? 0
            guard old != new else { continue }
            if key == "texture" || key.hasSuffix(".texture") { return true }
            if key.hasSuffix(".sharpness"), old < 0 || new < 0 { return true }
        }
        return false
    }
}

extension RawLocalRenderRequest {
    /// Worker thread. This request developed on `base`'s pick at `divisor`, never decoding: the
    /// generated memos first (a miss throws `Unavailable` before `applying` runs), the captured
    /// masks at the pick's size (`masks`, or resized here), the operations `scaled` onto them,
    /// then `developStages` with no camera file on `RawDevelopProxy.recipe` of the descriptor
    /// `evaluatePreview` builds. The image is layer 0 of `editing` when `canonicalEditing`, else
    /// of `final`.
    func evaluateProxy(divisor: Int, base: RawDevelopProxy.Base, masks known: [RasterRawLocalMask]?,
                       canonicalEditing: Bool, control: RasterJobControl) throws -> RawDevelopProxy.Result {
        defer { withExtendedLifetime(payload) {} }
        guard !control.isCancelled else { throw JobCancelled() }
        let memos = try RawDevelopProxy.memos(operations, key: base.key, cache: cache)
        let size = RawDevelopProxy.size(width: captured.width, height: captured.height, divisor: divisor)
        let masks = try known ?? captured.masks.map { mask in
            try control.withChildOperation { try mask.resized(width: size.width, height: size.height, control: $0) }
        }
        let state = RawLocalState(descriptor: captured.descriptor, width: size.width,
            height: size.height, nodes: captured.nodes, masks: masks)
        let scaled = RawDevelopProxy.scaled(operations, divisor: divisor, width: size.width,
                                            height: size.height)
        let (nodes, applied) = try RawLocalOperations.applying(scaled, state: state, control: control,
            provided: provided) { kind in
            guard let memo = memos[kind] else {
                throw RawDevelopProxy.Unavailable(errorDescription: "A generated mask has no memo.")
            }
            return try control.withChildOperation {
                try memo.resized(width: size.width, height: size.height, control: $0)
            }
        }
        var requested = captured.descriptor
        requested.recipe = desired
        requested.recipe.enableEnhancements()
        requested.recipe.enhancements?.locals = nodes
        requested.recipe = RawDevelopProxy.recipe(requested.recipe, divisor: divisor)
        let developed = try RawLocalEvaluation.developStages(snapshot: nil, requested: requested,
            previous: captured.descriptor, previousSource: nil, layer: layer, masks: applied,
            cache: cache, maximumScratch: scratchEstimate, control: control,
            base: (base.document, base.descriptor))
        let shown = canonicalEditing ? developed.editing : developed.final
        guard let image = shown.precision?.layerSource(0) else {
            throw RawDevelopProxy.Unavailable(errorDescription: "The preview development has no native samples.")
        }
        return RawDevelopProxy.Result(image: image, base: base, masks: masks)
    }
}
