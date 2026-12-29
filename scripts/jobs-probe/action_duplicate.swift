import AppKit

// "duplicate action": the Actions window's Duplicate Action (ActionsViewController,
// ActionLibrary.duplicate). An imported action that declares a parameter and holds a `$asset` step
// is duplicated from the window; the copy's file, read back from disk as a relaunch reads it, keeps
// the declaration, the steps, the recorded canvas and the asset file, and plays. The original keeps
// its own files. A copy over a taken name replaces that action's files too; a copy over its own
// name changes nothing but the stamps.

/// The action named `name` decoded from its file, never from the library's cache.
private func diskAction(_ name: String) throws -> Action {
    guard let file = ActionLibrary.fileURL(forActionNamed: name) else {
        throw ProbeFailure(description: "no file holds “\(name)”")
    }
    switch Action.decode(try Data(contentsOf: file)) {
    case .success(let action): return action
    case .failure(let error): throw ProbeFailure(description: "“\(name)” does not decode: \(error.message)")
    }
}

/// The files in the action's assets folder, by name.
private func assetBytes(_ name: String) throws -> [String: Data] {
    guard let folder = ActionLibrary.assetsDirectory(forActionNamed: name),
          FileManager.default.fileExists(atPath: folder.path) else { return [:] }
    var out: [String: Data] = [:]
    for file in try FileManager.default.contentsOfDirectory(atPath: folder.path) {
        out[file] = try Data(contentsOf: folder.appendingPathComponent(file))
    }
    return out
}

func verifyDuplicateAction() throws {
    let tag = "[duplicate action]"
    let source = "Duplicate Probe", copyName = "Duplicate Probe copy", taken = "Duplicate Taken Probe"
    let names = [source, copyName, taken]
    names.forEach { try? ActionLibrary.delete($0) }
    defer { names.forEach { try? ActionLibrary.delete($0) } }

    // A bundle: one parameterised step and one step on a bundled LUT.
    let bundle = directory.appendingPathComponent("duplicate-probe.draction", isDirectory: true)
    let assets = bundle.appendingPathComponent("assets", isDirectory: true)
    try? FileManager.default.removeItem(at: bundle)
    try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
    var cube = "LUT_3D_SIZE 2\n"
    for b in 0...1 { for g in 0...1 { for r in 0...1 { cube += "\(b) \(g) \(r)\n" } } }
    let lut = Data(cube.utf8)
    try lut.write(to: assets.appendingPathComponent("swap.cube"))
    let object: [String: Any] = [
        Action.fileKey: 2, "name": source, "recorded_canvas": ["width": 40, "height": 30],
        "parameters": [["name": "r", "type": "number", "default": 0.5]],
        "steps": [
            ["tool": "set_layer_properties", "arguments": ["index": 0, "opacity": ["$param": "r"]]],
            ["tool": "add_adjustment_layer",
             "arguments": ["op": "color_lookup", "params": ["file": ["$asset": "swap.cube"]]]],
        ],
    ]
    try JSONSerialization.data(withJSONObject: object)
        .write(to: bundle.appendingPathComponent("action.json"))
    guard let window = ActionsWindowController.shared.contentViewController
            as? ActionsViewController else {
        throw ProbeFailure(description: "\(tag) the Actions window's controller")
    }
    _ = window.view
    window.importActionBundle(at: bundle)
    let original = try diskAction(source)

    // The window's command; the automation hook answers its name prompt with Save.
    window.duplicateSelectedAction(nil)
    try pumpUntil({ ActionLibrary.fileURL(forActionNamed: copyName) != nil }, seconds: 5)
    let copy = try diskAction(copyName)
    try require(copy.parameters.map { "\($0.jsonObject())" }
                    == original.parameters.map { "\($0.jsonObject())" } && copy.parameters.count == 1,
                "\(tag) the copy declares \(copy.parameters)")
    try require(copy.steps.count == 2
                    && copy.recordedCanvas?.width == 40 && copy.recordedCanvas?.height == 30,
                "\(tag) the copy's steps or recorded canvas differ")
    let copied = try assetBytes(copyName), kept = try assetBytes(source)
    try require(copied == ["swap.cube": lut] && kept == copied,
                "\(tag) the copy holds \(copied.keys.sorted()), the original \(kept.keys.sorted())")
    try require(ActionAssets.missing(in: copy).isEmpty, "\(tag) the copy misses files")

    // Independent of the original, and it plays.
    try ActionLibrary.delete(source)
    let document = try fixture(width: 40, height: 30)
    defer { document.close() }
    let before = document.doc.layerCount
    let report = ActionPlayer.run(copy, on: document)
    try require(report.ok && document.doc.layerCount == before + 1,
                "\(tag) the copy does not play: \(report)")
    try duplicateOverNames(tag, copyName: copyName, taken: taken, lut: lut)
    print("PASS: duplicate action — the copy keeps the parameters, the recorded canvas and the "
        + "bundled file, plays once the original is gone, and replaces a taken name's files")
}

/// A copy over another action's name, and over its own.
private func duplicateOverNames(_ tag: String, copyName: String, taken: String, lut: Data) throws {
    let step = ActionStep(tool: "new_layer", arguments: [:])
    try ActionLibrary.save(Action(name: taken, steps: [step]))
    guard let stale = ActionLibrary.assetsDirectory(forActionNamed: taken) else {
        throw ProbeFailure(description: "\(tag) no folder for “\(taken)”")
    }
    try FileManager.default.createDirectory(at: stale, withIntermediateDirectories: true)
    try Data("old".utf8).write(to: stale.appendingPathComponent("old.png"))
    let copy = try diskAction(copyName)
    try ActionLibrary.duplicate(copy, as: taken)
    var held = try assetBytes(taken)
    try require(held == ["swap.cube": lut], "\(tag) the replaced action holds \(held.keys.sorted())")
    let replaced = try diskAction(taken)
    try require(replaced.steps.count == 2, "\(tag) the taken name's steps stayed")
    // Its own name, in another case: the same file and the same folder.
    try ActionLibrary.duplicate(copy, as: copyName.uppercased())
    held = try assetBytes(copyName)
    try require(held == ["swap.cube": lut], "\(tag) a copy over itself holds \(held.keys.sorted())")
    // An action with no files, over one that has some.
    try ActionLibrary.duplicate(Action(name: "Duplicate Bare Probe", steps: [step]), as: taken)
    held = try assetBytes(taken)
    try require(held.isEmpty, "\(tag) an action with no files kept \(held.keys.sorted())")
    let left = try FileManager.default.contentsOfDirectory(atPath: ActionLibrary.directory.path)
        .filter { $0.hasPrefix(".duplicate-") }
    try require(left.isEmpty, "\(tag) staging folders left: \(left)")
}
