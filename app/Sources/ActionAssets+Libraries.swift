import Foundation

/// What an action takes from this Mac's own libraries, for packaging.
///
/// A recorded step holds a library pattern, gradient or export preset as its content, but a sky or
/// a style preset by NAME, and a step written by hand may name any of them. On another Mac that
/// name is missing, or is something else. So a bundle's copy of the action carries what can be
/// carried: a sky's image travels as a file sky does, and a pattern, a gradient and an HDR Toning
/// preset are written into the step. What a step still names is reported, never left out in
/// silence.
extension ActionAssets {
    /// `action` as a bundle holds it, before its files are collected, and one phrase for each
    /// library entry it still names ("step 2: the style preset “Glow”").
    static func carryingLibraries(
        _ action: Action
    ) throws -> (action: Action, notPackaged: [String]) {
        var carried = action
        var left: [String] = []
        for index in carried.steps.indices {
            let label = "step \(index + 1)"
            let tool = carried.steps[index].tool
            var arguments = carried.steps[index].arguments
            if tool == "sky_replacement" {
                if let name = try carrySky(&arguments, of: action, label: label) {
                    left.append("\(label): the sky “\(name)”")
                }
            } else {
                arguments = embedding(tool, arguments)
                left += names(in: tool, arguments).map { "\(label): \($0)" }
            }
            carried.steps[index].arguments = arguments
        }
        return (carried, left)
    }

    /// Turns a sky of the user's own into the path of its image, which then travels like any file.
    /// A sky of the downloadable library keeps its id. Answers a name that cannot be told apart
    /// from one of those, because that library is not on this Mac.
    private static func carrySky(
        _ arguments: inout [String: Any], of action: Action, label: String
    ) throws -> String? {
        guard let value = arguments["sky"] else { return nil }
        guard let name = value as? String else {
            guard case .success(.parameter(let parameter)) = ActionSymbol.parse(value),
                  let preset = action.parameters.first(where: { $0.name == parameter })?.default
                    as? String,
                  case .user? = try? SkyLibrary.resolve(preset)
            else { return nil }
            throw Failure(
                "\(label): its sky comes from the parameter \"\(parameter)\", whose default "
                    + "“\(preset)” is one of your own skies and would not travel — remove the "
                    + "default, or name the sky in the step")
        }
        do {
            guard case .user(let sky) = try SkyLibrary.resolve(name) else { return nil }
            arguments.removeValue(forKey: "sky")
            arguments["sky_path"] = SkyLibrary.imagesDirectory
                .appendingPathComponent(sky.image).path
            return nil
        } catch {
            guard SkyLibrary.readyDirectory == nil else {
                throw Failure("\(label): \(error.localizedDescription)")
            }
            return name
        }
    }

    /// `arguments` with a library pattern, gradient or HDR Toning preset written out, as the
    /// recorder writes them.
    private static func embedding(_ tool: String, _ arguments: [String: Any]) -> [String: Any] {
        let written = tool == "hdr_toning"
            ? HdrToningPreset.recordedArguments(arguments)
            : PatternLibrary.recordedArguments(tool, arguments)
        return (try? GradientPresetLibrary.resolvedArguments(tool: tool, arguments: written))
            ?? written
    }

    /// The library entries `arguments` still name.
    private static func names(in tool: String, _ arguments: [String: Any]) -> [String] {
        var found: [String] = []
        if tool == "apply_style_preset", let name = arguments["name"] as? String {
            let group = arguments["group"] as? String
            if (try? StylePresetLibrary.preset(name: name, group: group))?.builtin != true {
                found.append("the style preset “\(name)”")
            }
        }
        // An export step holds its preset's settings beside the name; one with the name alone
        // reads the library when it runs.
        for holder in [arguments, arguments["output"] as? [String: Any] ?? [:]] {
            if let name = holder["preset"] as? String, holder["settings"] == nil {
                found.append("the preset “\(name)”")
            }
            if let name = holder["metadata_policy"] as? String {
                found.append("the metadata policy “\(name)”")
            }
        }
        collectNames(arguments, into: &found)
        return found
    }

    /// The patterns and gradients named as `{"name": …}` alone, at any depth.
    private static func collectNames(_ value: Any, into found: inout [String]) {
        if let object = value as? [String: Any] {
            for key in object.keys.sorted() {
                guard let child = object[key] else { continue }
                if key == "pattern" || key == "stops",
                   let name = GradientPresetLibrary.referencedName(child) {
                    found.append("the \(key == "stops" ? "gradient" : "pattern") “\(name)”")
                } else {
                    collectNames(child, into: &found)
                }
            }
        } else if let list = value as? [Any], list.first is [String: Any] {
            for child in list { collectNames(child, into: &found) }
        }
    }
}
