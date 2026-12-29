import Foundation

// `ActionAssets` decides which files travel (every file argument `AgentPathGuard.toolPaths` declares
// as read) and is the ONLY route from a literal path to a travelling
// `$asset` (`package_action` -> `import_action`); packaging never modifies the library copy and
// recording never rewrites a path.

/// An action's FILE assets: which arguments name a file, how packaging turns
/// a literal path into a `{"$asset": …}` symbol beside a copy of the file,
/// and how an import puts those copies back.
///
/// **The problem.** A step that places an image carries the absolute path the
/// image had when it was recorded. Hand the action to someone else — or move
/// the logo — and the step fails, or worse, opens a different file at the same
/// path. There was no route from "a path" to "a file that travels with the
/// action", which is what made an action un-shareable.
///
/// **The route, and the only one: `package_action` → `import_action`.**
/// Packaging copies each named file into `<slug>.draction/assets/` and
/// rewrites that argument to `{"$asset": "<basename>"}` IN THE BUNDLE — the
/// library copy is never modified, so packaging an action twice produces the
/// same bundle and never mutates what the user has. Importing saves the
/// bundle's `action.json` through `ActionLibrary.save` and copies `assets/*`
/// into that action's own assets folder. Recording stays LITERAL: nothing
/// turns a path into a symbol behind a user's back.
///
/// **Collisions are resolved per SOURCE PATH, not per name.** Two different
/// folders' `logo.png` are two different pictures, so the second becomes
/// `logo-2.png` and its step alone is rewritten to that name; the SAME path
/// used by two steps is one entry both point at.
enum ActionAssets {
    /// One file a step reads: where its argument sits, and what it holds — a
    /// literal path, or a symbol standing for one.
    struct FileReference {
        /// Through dictionaries, as `AgentPathGuard.PathArgument.keyPath`.
        let keyPath: [String]
        /// The element, when the argument is a list of paths.
        let index: Int?
        let value: Any
        let builtinNames: Set<String>

        /// `path`, `params.file`, `paths[1]` — as `AgentPathGuard` names it.
        var label: String {
            keyPath.joined(separator: ".") + (index.map { "[\($0)]" } ?? "")
        }
    }

    /// The tools whose `path` is read only under `profile: "file"`; any other
    /// choice carries a profile by name. `settings.profile_path` follows the
    /// same rule in every export tool.
    private static let profileFileTools: Set<String> = [
        "convert_profile", "assign_profile", "convert_mode", "set_proof_setup", "render_proof",
    ]

    /// Every file `step` reads, in declaration order.
    ///
    /// The arguments are the READ entries of `AgentPathGuard.toolPaths`, whose
    /// completeness server start checks against the catalog, so a new file
    /// argument travels without being listed here. A WRITE entry never does:
    /// `quick_export.destination` is a per-machine output FOLDER, not an input
    /// the action depends on, and copying it into a bundle would be copying
    /// the user's Desktop.
    static func fileReferences(in step: ActionStep) -> [FileReference] {
        var found: [FileReference] = []
        for entry in AgentPathGuard.toolPaths[step.tool] ?? [] where entry.access == .read {
            guard let key = entry.keyPath.last else { continue }
            var holder: [String: Any]? = step.arguments
            for outer in entry.keyPath.dropLast() { holder = holder?[outer] as? [String: Any] }
            guard let holder, let value = holder[key] else { continue }
            if key == "profile_path" || profileFileTools.contains(step.tool) {
                guard let choice = holder["profile"] else { continue }
                if let name = choice as? String, name.lowercased() != "file" { continue }
            }
            func add(_ value: Any, index: Int?) {
                if let path = value as? String {
                    guard !path.isEmpty, !entry.builtinNames.contains(path) else { return }
                } else if !ActionSymbol.looksLikeSymbol(value) {
                    return
                }
                found.append(FileReference(keyPath: entry.keyPath, index: index, value: value,
                                           builtinNames: entry.builtinNames))
            }
            if let list = value as? [Any] {
                for (index, element) in list.enumerated() { add(element, index: index) }
            } else {
                add(value, index: nil)
            }
        }
        return found
    }

    /// `value` with what sits at `keyPath` (and `index`) replaced by `new`.
    private static func replacing(
        _ value: Any, at keyPath: ArraySlice<String>, index: Int?, with new: Any
    ) -> Any {
        if let key = keyPath.first, var object = value as? [String: Any] {
            object[key] = replacing(
                object[key] as Any, at: keyPath.dropFirst(), index: index, with: new)
            return object
        }
        if let index, var list = value as? [Any] {
            list[index] = new
            return list
        }
        return new
    }

    /// True for a name a `$asset` symbol may carry: ONE path component, no
    /// separator, no `..`, no leading dot. It is what keeps a bundle from
    /// naming anything outside its own assets folder — the same containment
    /// rule `doc_export::expand_name_pattern` enforces on an output pattern.
    static func isValidFileName(_ name: String) -> Bool {
        guard !name.isEmpty, !name.hasPrefix("."), name != "..",
              !name.contains("/"), !name.contains(":"),
              !name.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
        else { return false }
        return (name as NSString).lastPathComponent == name
    }

    /// The bundle folder one action packages into.
    static func bundleName(for action: Action) -> String {
        ActionLibrary.slug(for: action.name) + "." + SideFileExtension.actionBundle.current
    }

    // MARK: - Diagnosis

    /// The assets this action references that are not on disk, as the full
    /// paths a reader has to go and look at. Empty when everything resolves —
    /// including for an action that references none.
    ///
    /// `list_actions {name}` reports it, and the Actions window greys Play on
    /// it, so a broken bundle is visible BEFORE a run changes anything.
    static func missing(in action: Action) -> [String] {
        guard let folder = ActionLibrary.assetsDirectory(forActionNamed: action.name) else {
            // An action with no file in the library (an unsaved recording)
            // has no assets folder; a `$asset` in it is unresolvable and says
            // so at run time, naming the action.
            return referencedNames(in: action).map { "\(action.name)/assets/\($0)" }
        }
        var out: [String] = []
        for name in referencedNames(in: action) {
            let url = folder.appendingPathComponent(name)
            if !FileManager.default.fileExists(atPath: url.path) { out.append(url.path) }
        }
        return out
    }

    /// Every `{"$asset": …}` name this action references, de-duplicated and
    /// sorted.
    static func referencedNames(in action: Action) -> [String] {
        var names: Set<String> = []
        for step in action.steps { collect(step.arguments, into: &names) }
        return names.sorted()
    }

    private static func collect(_ value: Any, into names: inout Set<String>) {
        if ActionSymbol.looksLikeSymbol(value) {
            if case .success(.asset(let file)) = ActionSymbol.parse(value) { names.insert(file) }
            return
        }
        if let object = value as? [String: Any] {
            for element in object.values { collect(element, into: &names) }
            return
        }
        if let array = value as? [Any] {
            for element in array { collect(element, into: &names) }
        }
    }

    // MARK: - Packaging

    /// One failure type for both directions, so the two tools and the two
    /// window buttons report the same sentence.
    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }

        init(_ message: String) {
            self.message = message
        }
    }

    /// A bundle's two forms: the `<slug>.draction` folder, or that folder as
    /// one `<slug>.draction.zip` file (`ZipArchive`), whose entries are
    /// `<slug>.draction/action.json` and `<slug>.draction/assets/<file>` — the
    /// layout Finder's Compress gives the folder, so either one opens the other's.
    enum BundleFormat: String {
        case folder
        case zip
    }

    /// The single-file bundle one action packages into.
    static func zippedBundleName(for action: Action) -> String {
        bundleName(for: action) + ".zip"
    }

    /// What packaging wrote: the bundle, its asset file names in the order they were added, and
    /// the library entries its steps still name (`carryingLibraries`).
    struct Packaged {
        let url: URL
        let assets: [String]
        let notPackaged: [String]
    }

    /// `package(_:to:overwrite:)` in either form. The zipped form packages the
    /// folder into a scratch directory first and zips it into place, so it
    /// shares every refusal and the asset table with the folder; the scratch
    /// is removed whatever happens, and an existing archive is replaced only by
    /// a complete one.
    static func package(
        _ action: Action, to destination: URL, overwrite: Bool, format: BundleFormat
    ) throws -> Packaged {
        guard format == .zip else { return try package(action, to: destination, overwrite: overwrite) }
        let archive = destination.appendingPathComponent(zippedBundleName(for: action))
        if FileManager.default.fileExists(atPath: archive.path), !overwrite {
            throw Failure(
                "\(archive.path) already exists — pass overwrite: true to replace it, or "
                    + "choose another folder.")
        }
        let scratch = try scratchDirectory()
        defer { try? FileManager.default.removeItem(at: scratch) }
        let folder = try package(action, to: scratch, overwrite: false)
        do {
            try ZipArchive.pack(folder: folder.url, into: archive)
        } catch {
            throw Failure(error.localizedDescription)
        }
        DurableFile.persistDirectory(destination)
        return Packaged(url: archive, assets: folder.assets, notPackaged: folder.notPackaged)
    }

    /// A fresh, private folder for a zip's packing or unpacking.
    private static func scratchDirectory() throws -> URL {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("doctored-bundle-\(UUID().uuidString)", isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        } catch {
            throw Failure("could not make a scratch folder: \(error.localizedDescription)")
        }
        return url
    }

    /// Writes `<destination>/<slug>.draction/` holding `action.json` and an
    /// `assets/` folder. What the steps take from this Mac's libraries is
    /// written into the bundle's copy first (`carryingLibraries`).
    ///
    /// Nothing partial is left behind: every source file is resolved and
    /// checked BEFORE a directory is created, so a missing path refuses with
    /// that path in the message and no bundle appears.
    static func package(
        _ action: Action, to destination: URL, overwrite: Bool
    ) throws -> Packaged {
        // 1. Resolve every referenced file, refusing before anything is
        //    created. `sources` is keyed by the RESOLVED source path, which
        //    is what makes "the same file twice is one entry" true.
        var order: [String] = []
        var byPath: [String: String] = [:]
        var used: Set<String> = []
        var (rewritten, notPackaged) = try carryingLibraries(action)
        let library = ActionLibrary.assetsDirectory(forActionNamed: action.name)
        for index in rewritten.steps.indices {
            let step = rewritten.steps[index]
            for reference in fileReferences(in: step) {
                let source: URL
                if let literal = reference.value as? String {
                    source = URL(fileURLWithPath: (literal as NSString).expandingTildeInPath)
                } else if case .success(.asset(let file)) = ActionSymbol.parse(reference.value),
                          let library {
                    source = library.appendingPathComponent(file)
                } else if case .success(.parameter(let name)) = ActionSymbol.parse(reference.value) {
                    // Whoever runs the action supplies this file, so the symbol
                    // stays — unless its default is a file of this Mac.
                    let preset = action.parameters.first { $0.name == name }?.default as? String
                    guard let preset, !preset.isEmpty,
                          !reference.builtinNames.contains(preset) else { continue }
                    throw Failure(
                        "step \(index + 1): its \(reference.label) comes from the parameter "
                            + "\"\(name)\", whose default \(preset) would not travel — remove "
                            + "the default, or write the path into the step")
                } else {
                    throw Failure(
                        "step \(index + 1): its \(reference.label) is neither a path nor an asset "
                            + "this action's library folder holds")
                }
                guard FileManager.default.fileExists(atPath: source.path) else {
                    throw Failure(
                        "step \(index + 1) needs \(source.path), which is not there — package "
                            + "the action once every file it uses exists")
                }
                let name: String
                if let existing = byPath[source.path] {
                    name = existing
                } else {
                    name = freeName(for: source.lastPathComponent, used: used)
                    used.insert(name.lowercased())
                    byPath[source.path] = name
                    order.append(name)
                }
                let arguments = replacing(
                    rewritten.steps[index].arguments, at: reference.keyPath[...],
                    index: reference.index, with: ["$asset": name])
                if let arguments = arguments as? [String: Any] {
                    rewritten.steps[index].arguments = arguments
                }
            }
        }

        // 2. Create, refusing an occupied name unless told otherwise.
        let bundle = destination.appendingPathComponent(bundleName(for: action), isDirectory: true)
        let manager = FileManager.default
        if manager.fileExists(atPath: bundle.path) {
            guard overwrite else {
                throw Failure(
                    "\(bundle.path) already exists — pass overwrite: true to replace it, or "
                        + "choose another folder.")
            }
            try remove(bundle)
        }
        let assets = bundle.appendingPathComponent("assets", isDirectory: true)
        do {
            try manager.createDirectory(at: assets, withIntermediateDirectories: true)
            for (path, name) in byPath {
                // The file itself: `copyItem` would copy a symbolic link as a link,
                // which names nothing on another Mac.
                try manager.copyItem(
                    at: URL(fileURLWithPath: path).resolvingSymlinksInPath(),
                    to: assets.appendingPathComponent(name))
            }
            try rewritten.encoded().write(
                to: bundle.appendingPathComponent("action.json"), options: [.atomic])
            try DurableFile.syncTree(bundle)
        } catch {
            // A half-written bundle is worse than none: it looks importable.
            try? manager.removeItem(at: bundle)
            throw Failure("could not write \(bundle.lastPathComponent): \(error.localizedDescription)")
        }
        DurableFile.persistDirectory(destination)
        return Packaged(url: bundle, assets: order, notPackaged: notPackaged)
    }

    /// `<stem>-<n>.<ext>` at the first free n ≥ 2, when two DIFFERENT sources
    /// share a basename. Compared case-insensitively for the reason
    /// `BatchRun.claimed` is: the common macOS volume is.
    private static func freeName(for basename: String, used: Set<String>) -> String {
        guard used.contains(basename.lowercased()) else { return basename }
        let stem = (basename as NSString).deletingPathExtension
        let ext = (basename as NSString).pathExtension
        var suffix = 2
        while true {
            let candidate = ext.isEmpty ? "\(stem)-\(suffix)" : "\(stem)-\(suffix).\(ext)"
            if !used.contains(candidate.lowercased()) { return candidate }
            suffix += 1
        }
    }

    // MARK: - Importing

    /// Reads `<path>` — a `.draction` folder, or a ZIP of one — saves its
    /// action into the library and copies its assets beside it. Answers the
    /// name it landed under and the asset files it installed.
    ///
    /// A ZIP is unpacked into a scratch folder (`ZipArchive`, which refuses
    /// any entry that could land outside it and skips Finder's `__MACOSX/` and
    /// dot-files); the bundle is the archive's root when `action.json` sits
    /// there, otherwise its one top-level folder. The scratch is removed
    /// whatever happens.
    ///
    /// `name` renames on the way in; `overwrite` replaces both the JSON and
    /// the assets folder of a same-named action. Without it a name that is
    /// taken refuses — the same rule `save_action` follows, and for the same
    /// reason: an import must not quietly destroy an action someone built.
    static func importBundle(
        at path: URL, name override: String?, overwrite: Bool
    ) throws -> (name: String, assets: [String]) {
        let manager = FileManager.default
        var isDirectory: ObjCBool = false
        guard manager.fileExists(atPath: path.path, isDirectory: &isDirectory) else {
            throw Failure("\(path.path) does not exist")
        }
        if isDirectory.boolValue {
            return try importFolder(at: path, name: override, overwrite: overwrite)
        }
        let scratch = try scratchDirectory()
        defer { try? manager.removeItem(at: scratch) }
        do {
            try ZipArchive.unpack(path, into: scratch)
        } catch {
            let bundle = SideFileExtension.actionBundle
            throw Failure("\(path.path) is not a readable .\(bundle.current).zip bundle: "
                + error.localizedDescription)
        }
        return try importFolder(at: try bundleRoot(in: scratch, archive: path),
                                name: override, overwrite: overwrite)
    }

    /// The unpacked bundle: `folder` itself when `action.json` is at its root,
    /// else its one top-level folder (dot-folders aside) that holds one.
    private static func bundleRoot(in folder: URL, archive: URL) throws -> URL {
        let manager = FileManager.default
        if manager.fileExists(atPath: folder.appendingPathComponent("action.json").path) {
            return folder
        }
        let entries = (try? manager.contentsOfDirectory(
            at: folder, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles])) ?? []
        guard entries.count == 1, let only = entries.first,
              manager.fileExists(atPath: only.appendingPathComponent("action.json").path)
        else {
            throw Failure("\(archive.path) holds no action bundle — an action.json at its root "
                + "or inside its one top-level folder")
        }
        return only
    }

    /// `importBundle`'s folder path.
    private static func importFolder(
        at path: URL, name override: String?, overwrite: Bool
    ) throws -> (name: String, assets: [String]) {
        let manager = FileManager.default
        let json = path.appendingPathComponent("action.json")
        guard let data = try? Data(contentsOf: json) else {
            throw Failure("\(json.path) could not be read")
        }
        var action: Action
        switch Action.decode(data) {
        // The decode refusals surface VERBATIM: a bundle whose action names
        // an unknown tool has to say so by step number, exactly as the same
        // file would in the library.
        case .success(let decoded): action = decoded
        case .failure(let error): throw Failure("\(json.lastPathComponent): \(error.message)")
        }
        if let override = override {
            let trimmed = override.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { throw Failure("an action needs a name") }
            action.name = trimmed
        }
        if !overwrite, ActionLibrary.summary(named: action.name) != nil {
            throw Failure(
                "An action named \"\(action.name)\" already exists — pass overwrite: true to "
                    + "replace it, or import it under another name.")
        }
        do {
            try ActionLibrary.save(action)
        } catch let error as ActionLibrary.Failure {
            throw Failure(error.message)
        }
        guard let folder = ActionLibrary.assetsDirectory(forActionNamed: action.name) else {
            throw Failure("the imported action could not be found in the library")
        }
        // The assets folder is REPLACED, never merged: a stale file from a
        // previous import of a different bundle would be an asset the action
        // no longer references and nothing would ever remove it.
        try remove(folder)
        var installed: [String] = []
        let source = path.appendingPathComponent("assets", isDirectory: true)
        let entries =
            (try? manager.contentsOfDirectory(at: source, includingPropertiesForKeys: nil))
            ?? []
        if !entries.isEmpty {
            do {
                try manager.createDirectory(at: folder, withIntermediateDirectories: true)
                for entry in entries {
                    let file = entry.lastPathComponent
                    guard isValidFileName(file) else { continue }
                    try manager.copyItem(at: entry, to: folder.appendingPathComponent(file))
                    installed.append(file)
                }
            } catch {
                throw Failure("could not install the bundle's assets: \(error.localizedDescription)")
            }
        }
        return (name: action.name, assets: installed.sorted())
    }

    /// Removes a path that may not be there, turning only a REAL failure into
    /// one. `removeItem` throws for "no such file", which is the normal case
    /// at both call sites.
    private static func remove(_ url: URL) throws {
        guard FileManager.default.fileExists(atPath: url.path) else { return }
        do {
            try FileManager.default.removeItem(at: url)
        } catch {
            throw Failure("could not replace \(url.lastPathComponent): \(error.localizedDescription)")
        }
    }
}
