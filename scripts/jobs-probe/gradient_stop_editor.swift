import AppKit

// The gradient stop editor (`GradientStopsPane`), its Preset row (`GradientPresetRow`) and the
// Gradient tool's stops sheet (`GradientStopsSheetController`), on the probe's private
// `DR_GRADIENTS_DIR`. Each case restores the Gradient tool's options and the shared colours, and
// deletes the library gradients it saves.
//
// (a) "gradient stops reset": Use Foreground → Background puts the two swatches back in the editor
//     and leaves the sheet open, storing nothing; Apply then stores nil stops (the tool follows the
//     rail), Apply after an edit stores the edited stops, Cancel stores nothing, and a sheet opened
//     on the swatches stores nil. The Foreground → Background preset does what the button does;
//     Foreground → Transparent stores its two stops.
// (b) "gradient preset name": the muted label after the Preset pull-down names the preset chosen,
//     with "(edited)" after an edit, in the tool sheet and the Gradient Fill dialog; a built-in's
//     name; a 100-character name truncates inside the ramp's width without widening the pane; and
//     Save Preset… (its name alert answered here) names the saved gradient.
// (c) "gradient built-ins": the five read-only built-ins above the library; the swatch ones read
//     the shared colours when picked; a library gradient saved under a built-in's name lists beside
//     it; list_gradients' `builtins`, the save and delete refusals, `{"name"}` resolution, the import
//     rename and the export refusal.
// (d) "gradient fill radial rule": the Gradient Fill dialog's hint and Angle tooltip, and the
//     catalog's fill-layer `angle` and `set_layer_style`, say how far a Radial reaches.

private let editorForeground = "#204060FF"
private let editorBackground = "#F0C080FF"

private func srgb(_ hex: String) throws -> NSColor {
    guard let color = TextLayer.color(fromHex: hex) else {
        throw ProbeFailure(description: "the probe's colour \(hex) does not parse")
    }
    return color
}

/// Runs `body` with the shared colours at the probe's pair; restores the Gradient tool's options
/// and the shared colours after.
private func keepingGradientOptions(_ body: () throws -> Void) throws {
    let gradient = ToolOptionsStore.shared.gradient
    let shared = ToolOptionsStore.shared.sharedState
    defer {
        ToolOptionsStore.shared.gradient = gradient
        ToolOptionsStore.shared.sharedState = shared
    }
    ToolOptionsStore.shared.sharedState.foreground = editorForeground
    ToolOptionsStore.shared.sharedState.background = editorBackground
    try body()
}

/// The one stop editor and its Preset pull-down under `root`.
private func stopEditor(_ root: NSView, _ tag: String) throws -> (GradientStopsPane, NSPopUpButton) {
    let panes = uiViews(root, as: GradientStopsPane.self)
    guard panes.count == 1, let pane = panes.first else {
        throw ProbeFailure(description: "\(tag) one stop editor: \(panes.count)")
    }
    return (pane, try uiControl(pane, id: "gradient-preset", as: NSPopUpButton.self))
}

/// Picks `item` in the Preset pull-down as a click on it does.
private func choose(_ popup: NSPopUpButton, _ item: NSMenuItem?, _ what: String) throws {
    guard let item else { throw ProbeFailure(description: "\(what): the Preset row has no such item") }
    popup.select(item)
    try uiSend(popup, what)
}

/// The Preset pull-down's first item titled `title`.
private func chooseTitled(_ popup: NSPopUpButton, _ title: String, _ tag: String) throws {
    try choose(popup, popup.itemArray.first { $0.title == title }, "\(tag) choosing \(title)")
}

/// A gradient Fill dialog over a plain two-stop gradient.
private func gradientFillSheet() -> FillLayerSheetController {
    FillLayerSheetController(
        title: "Gradient Fill",
        payload: FillLayerPayload(gradient: GradientFill(), canvas: (width: 40, height: 30)),
        reference: (x: 0, y: 0)) { _ in }
}

private let probeRamp = [
    GradientStop(position: 0, color: "#102030", opacity: 1),
    GradientStop(position: 0.4, color: "#c04080", opacity: 0.8),
    GradientStop(position: 1, color: "#f0e0a0", opacity: 1),
]

// MARK: - (a) gradient stops reset

func verifyGradientStopsReset() throws {
    let tag = "[gradient stops reset]"
    try keepingGradientOptions {
        let foreground = try srgb(editorForeground), background = try srgb(editorBackground)
        let swatches = GradientPresetRow.swatchStops(foreground: foreground, background: background)
        // A sheet a failed step leaves open closes with the document (never a second dismiss,
        // which raises while a dismissal is still ending).
        let document = try fixture(width: 40, height: 30)
        defer { document.close() }
        let controller = try editor(document)
        let stored = { ToolOptionsStore.shared.gradient.stops }

        func isPresented(_ sheet: NSViewController) -> Bool { sheet.view.window?.isVisible == true }
        func open(_ stops: [GradientStop]?) throws -> (GradientStopsSheetController, GradientStopsPane) {
            ToolOptionsStore.shared.gradient.stops = stops
            let sheet = GradientStopsSheetController(foreground: foreground, background: background) {}
            controller.presentAsSheet(sheet)
            try pumpUntil({ isPresented(sheet) }, seconds: 10)
            return (sheet, try stopEditor(sheet.view, tag).0)
        }
        func press(_ sheet: NSViewController, _ title: String) throws {
            guard let button = buttons(sheet.view).first(where: { $0.title == title }) else {
                throw ProbeFailure(description: "\(tag) the sheet has no \(title)")
            }
            try uiSend(button, "\(tag) \(title)")
        }
        func reset(_ sheet: NSViewController) throws {
            try uiSend(try uiControl(sheet.view, id: "gradient-stops-reset", as: NSButton.self),
                       "\(tag) Use Foreground → Background")
            // Long enough for a dismissal to end, had the button dismissed.
            RunLoop.main.run(until: Date().addingTimeInterval(0.6))
            try require(isPresented(sheet), "\(tag) Use Foreground → Background leaves the sheet open")
        }
        func close(_ sheet: NSViewController, _ title: String) throws {
            try press(sheet, title)
            try pumpUntil({ !isPresented(sheet) }, seconds: 10)
        }

        // The button resets the editor in place and stores nothing; Apply then stores nil.
        var (sheet, pane) = try open(probeRamp)
        try reset(sheet)
        try require(pane.fill.stops == swatches, "\(tag) the reset shows the swatches: \(pane.fill.stops)")
        try require(stored() == probeRamp, "\(tag) the reset stores nothing: \(String(describing: stored()))")
        try close(sheet, "Apply")
        try require(stored() == nil, "\(tag) Apply after the reset stores nil: \(String(describing: stored()))")

        // An edit after the reset is stored.
        (sheet, pane) = try open(probeRamp)
        try reset(sheet)
        pane.selectedStopIndex = 1
        pane.pick(NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
        let picked = pane.fill.stops
        try require(picked.count == 2 && picked[1].color == "#ff0000",
                    "\(tag) the pick recolours the background stop: \(picked)")
        try close(sheet, "Apply")
        try require(stored() == picked, "\(tag) Apply after an edit stores it: \(String(describing: stored()))")

        // Cancel after the reset stores nothing.
        (sheet, pane) = try open(probeRamp)
        try reset(sheet)
        try close(sheet, "Cancel")
        try require(stored() == probeRamp, "\(tag) Cancel keeps the ramp: \(String(describing: stored()))")

        // A sheet opened on the swatches stores nil on Apply with no edit.
        (sheet, pane) = try open(nil)
        try require(pane.fill.stops == swatches, "\(tag) opens on the swatches: \(pane.fill.stops)")
        try close(sheet, "Apply")
        try require(stored() == nil, "\(tag) Apply with no edit keeps following the rail: "
                    + "\(String(describing: stored()))")

        // The Foreground → Background preset is the reset here; an edit after it is stored.
        (sheet, pane) = try open(probeRamp)
        try chooseTitled(try stopEditor(sheet.view, tag).1, GradientBuiltIn.foregroundToBackground.rawValue, tag)
        try require(pane.fill.stops == swatches, "\(tag) the preset shows the swatches: \(pane.fill.stops)")
        try close(sheet, "Apply")
        try require(stored() == nil, "\(tag) Apply after the Foreground → Background preset stores nil: "
                    + "\(String(describing: stored()))")
        (sheet, pane) = try open(probeRamp)
        try chooseTitled(try stopEditor(sheet.view, tag).1, GradientBuiltIn.foregroundToBackground.rawValue, tag)
        pane.selectedStopIndex = 0
        pane.pick(NSColor(srgbRed: 0, green: 0, blue: 1, alpha: 1))
        let edited = pane.fill.stops
        try close(sheet, "Apply")
        try require(stored() == edited && edited.first?.color == "#0000ff",
                    "\(tag) an edit after the preset is stored: \(String(describing: stored()))")

        // Foreground → Transparent stores its two stops.
        (sheet, pane) = try open(probeRamp)
        try chooseTitled(try stopEditor(sheet.view, tag).1, GradientBuiltIn.foregroundToTransparent.rawValue, tag)
        try close(sheet, "Apply")
        let transparent = [
            GradientStop(position: 0, color: "#204060", opacity: 1),
            GradientStop(position: 1, color: "#204060", opacity: 0),
        ]
        try require(stored() == transparent, "\(tag) Foreground → Transparent stores its stops: "
                    + "\(String(describing: stored()))")
    }
    print("PASS: Use Foreground → Background resets the stop editor in place; Apply follows the rail "
        + "until an edit, Cancel stores nothing, and the same-named preset does what the button does")
}

// MARK: - (b) gradient preset name

/// Answers each `NSAlert.runModal` while `body` runs: an alert whose accessory view is a text field
/// (Save Preset…'s name alert) gets `name` and its first button; any other alert is recorded and
/// answered `.abort`. Returns the other alerts' message texts.
private func answerSaveAlert(name: String, _ body: () throws -> Void) throws -> [String] {
    guard let method = class_getInstanceMethod(NSAlert.self, #selector(NSAlert.runModal)) else {
        throw ProbeFailure(description: "NSAlert.runModal missing")
    }
    var others: [String] = []
    let answer: @convention(block) (AnyObject) -> Int = { object in
        guard let alert = object as? NSAlert, let field = alert.accessoryView as? NSTextField else {
            others.append((object as? NSAlert)?.messageText ?? "an alert")
            return NSApplication.ModalResponse.abort.rawValue
        }
        field.stringValue = name
        return NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
    }
    let replacement = imp_implementationWithBlock(answer)
    let original = method_setImplementation(method, replacement)
    defer {
        method_setImplementation(method, original)
        imp_removeBlock(replacement)
    }
    try body()
    return others
}

func verifyGradientPresetName() throws {
    let tag = "[gradient preset name]"
    let library = "Probe Name", savedName = "Probe Saved"
    try keepingGradientOptions {
        _ = try GradientPresetLibrary.save(name: library, stops: probeRamp, smoothness: 0.5, replace: false)
        defer {
            try? GradientPresetLibrary.delete(name: library)
            try? GradientPresetLibrary.delete(name: savedName)
        }
        let red = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1)

        // The Gradient Fill dialog.
        let fill = gradientFillSheet()
        let (fillPane, fillPopup) = try stopEditor(fill.view, tag)
        try require(fillPane.presetLabel.isEmpty, "\(tag) Fill: no name before a pick: \(fillPane.presetLabel)")
        try chooseTitled(fillPopup, library, tag)
        try require(fillPane.presetLabel == library, "\(tag) Fill: the pick is named: \(fillPane.presetLabel)")
        fillPane.selectedStopIndex = 1
        fillPane.pick(red)
        try require(fillPane.presetLabel == "\(library) (edited)",
                    "\(tag) Fill: an edit marks it: \(fillPane.presetLabel)")

        // The Gradient tool's sheet.
        let sheet = GradientStopsSheetController(
            foreground: try srgb(editorForeground), background: try srgb(editorBackground)) {}
        let (pane, popup) = try stopEditor(sheet.view, tag)
        try require(pane.presetLabel.isEmpty, "\(tag) sheet: no name before a pick: \(pane.presetLabel)")
        try chooseTitled(popup, library, tag)
        try require(pane.presetLabel == library, "\(tag) sheet: the pick is named: \(pane.presetLabel)")
        pane.selectedStopIndex = 1
        pane.pick(red)
        try require(pane.presetLabel == "\(library) (edited)",
                    "\(tag) sheet: an edit marks it: \(pane.presetLabel)")
        try chooseTitled(popup, GradientBuiltIn.copper.rawValue, tag)
        try require(pane.presetLabel == GradientBuiltIn.copper.rawValue,
                    "\(tag) sheet: a built-in is named: \(pane.presetLabel)")

        // A long name truncates inside the ramp's width and does not widen the pane.
        sheet.view.layoutSubtreeIfNeeded()
        let width = pane.fittingSize.width
        let long = try GradientPreset.validated(
            name: String(repeating: "W", count: 100), stops: probeRamp, smoothness: 1)
        pane.applyPreset(long)
        sheet.view.layoutSubtreeIfNeeded()
        let label = try uiControl(pane, id: "gradient-preset-name", as: NSTextField.self)
        let ramp = try uiControl(pane, id: "gradient-stops-ramp", as: NSView.self)
        // The label's alignment rect, which layout places and its text sits inside (a label's
        // frame reaches 2 pt past it on each side).
        let labelEdge = (label.superview?.convert(label.alignmentRect(forFrame: label.frame), to: pane)
            .maxX) ?? .infinity
        let rampEdge = ramp.convert(ramp.bounds, to: pane).maxX
        try require(pane.presetLabel == long.name && labelEdge <= rampEdge + 0.5,
                    "\(tag) a long name ends inside the ramp: \(labelEdge) vs \(rampEdge)")
        try require(abs(pane.fittingSize.width - width) < 0.5,
                    "\(tag) a long name keeps the pane's width: \(pane.fittingSize.width) vs \(width)")

        // Save Preset… names the saved gradient.
        try chooseTitled(popup, library, tag)
        pane.selectedStopIndex = 1
        pane.pick(red)
        try require(pane.presetLabel == "\(library) (edited)",
                    "\(tag) sheet: edited before the save: \(pane.presetLabel)")
        let others = try answerSaveAlert(name: savedName) {
            try chooseTitled(popup, GradientPresetRow.saveTitle, tag)
        }
        try require(others.isEmpty, "\(tag) Save Preset… asked nothing else: \(others)")
        try require(pane.presetLabel == savedName, "\(tag) Save Preset… names the saved gradient: "
                    + "\(pane.presetLabel)")
        try require(pane.presetTitles.contains(savedName), "\(tag) the row lists the saved gradient: "
                    + "\(pane.presetTitles)")
    }
    print("PASS: the Preset row's label names the preset chosen or saved, marks an edit, and a long "
        + "name truncates inside the ramp")
}

// MARK: - (c) gradient built-ins

private let spectrumOracle = [
    (0.0, "#ff0000"), (0.17, "#ffff00"), (0.33, "#00ff00"), (0.5, "#00ffff"), (0.67, "#0000ff"),
    (0.83, "#ff00ff"), (1.0, "#ff0000"),
].map { GradientStop(position: $0.0, color: $0.1, opacity: 1) }

private let copperOracle = [(0.0, "#3d1c0a"), (0.5, "#b87333"), (1.0, "#f6d3b3")]
    .map { GradientStop(position: $0.0, color: $0.1, opacity: 1) }

func verifyGradientBuiltIns() throws {
    let tag = "[gradient built-ins]"
    let names = ["Foreground → Background", "Foreground → Transparent", "Black → White", "Spectrum",
                 "Copper"]
    try keepingGradientOptions {
        // The row, in the Fill dialog, where a pick stays explicit stops.
        let fill = gradientFillSheet()
        let (pane, popup) = try stopEditor(fill.view, tag)
        let titles = pane.presetTitles
        try require(titles.first == GradientPresetRow.title && Array(titles.dropFirst().prefix(5)) == names
                    && titles.last == GradientPresetRow.saveTitle,
                    "\(tag) the built-ins follow the face: \(titles)")
        try chooseTitled(popup, names[0], tag)
        try require(pane.fill.stops == [GradientStop(position: 0, color: "#204060", opacity: 1),
                                        GradientStop(position: 1, color: "#f0c080", opacity: 1)],
                    "\(tag) Foreground → Background reads the swatches: \(pane.fill.stops)")
        ToolOptionsStore.shared.sharedState.foreground = "#00FF0080"
        try chooseTitled(popup, names[1], tag)
        let faded = pane.fill.stops
        try require(faded.count == 2 && faded.allSatisfy({ $0.color == "#00ff00" })
                    && abs(faded[0].opacity - 128.0 / 255) < 1e-3 && faded[1].opacity == 0,
                    "\(tag) Foreground → Transparent reads the foreground: \(faded)")
        try chooseTitled(popup, names[3], tag)
        try require(pane.fill.stops == spectrumOracle, "\(tag) Spectrum's stops: \(pane.fill.stops)")

        // A library gradient saved under a built-in's name before the built-ins existed.
        let legacy = [GradientStop(position: 0, color: "#123456", opacity: 1),
                      GradientStop(position: 1, color: "#654321", opacity: 0.5)]
        try GradientPresetLibrary.Library.save(
            GradientPreset.validated(name: "Spectrum", stops: legacy, smoothness: 1))
        defer { try? GradientPresetLibrary.delete(name: "Spectrum") }
        let again = gradientFillSheet()
        let (legacyPane, legacyPopup) = try stopEditor(again.view, tag)
        let spectra = legacyPopup.itemArray.filter { $0.title == "Spectrum" }
        try require(spectra.count == 2, "\(tag) both Spectrums list: \(legacyPane.presetTitles)")
        try choose(legacyPopup, spectra.first, "\(tag) the built-in Spectrum")
        try require(legacyPane.fill.stops == spectrumOracle,
                    "\(tag) the built-in Spectrum picks its stops: \(legacyPane.fill.stops)")
        try choose(legacyPopup, spectra.last, "\(tag) the library Spectrum")
        try require(legacyPane.fill.stops == legacy,
                    "\(tag) the library Spectrum picks its stops: \(legacyPane.fill.stops)")
        let named = try GradientPresetLibrary.named("Spectrum")
        try require(named.stops == legacy, "\(tag) {\"name\": \"Spectrum\"} takes the library's first")

        // MCP.
        let listed = try uiExecute("list_gradients", [:])
        let builtins = (listed.result["builtins"] as? [[String: Any]] ?? []).compactMap { $0["name"] as? String }
        try require(!listed.isError && builtins == ["Black → White", "Spectrum", "Copper"],
                    "\(tag) list_gradients' builtins: \(listed.text)")
        let twoStops: [[String: Any]] = [["position": 0, "color": "#000000"],
                                          ["position": 1, "color": "#ffffff"]]
        let save = try uiExecute("save_gradient", ["name": "Copper", "stops": twoStops])
        try require(save.isError && save.text.contains("“Copper” is a built-in gradient; choose another name."),
                    "\(tag) save_gradient Copper refuses: \(save.text)")
        let delete = try uiExecute("delete_gradient", ["name": "Copper"])
        try require(delete.isError
                    && delete.text.contains("“Copper” is a built-in gradient and cannot be deleted."),
                    "\(tag) delete_gradient Copper refuses: \(delete.text)")
        let document = try fixture(width: 40, height: 30)
        defer { document.close() }
        _ = try agentOK("add_fill_layer", document, ["kind": "gradient",
                                                     "gradient": ["stops": ["name": "Copper"]]])
        let layers = try agentOK("get_document", document)["layers"] as? [[String: Any]] ?? []
        let filled = layers.compactMap { (($0["fill"] as? [String: Any])?["gradient"] as? [String: Any])?["stops"] }
            .first as? [[String: Any]] ?? []
        let copper = filled.map { ($0["position"] as? Double ?? -1, ($0["color"] as? String ?? "").lowercased()) }
        try require(copper.count == 3 && zip(copper, copperOracle).allSatisfy { pair in
            abs(pair.0.0 - pair.1.position) < 1e-9 && pair.0.1 == pair.1.color
        }, "\(tag) {\"name\": \"Copper\"} stores Copper's stops: \(filled)")
        let swatch = try agentCall("add_fill_layer", document, [
            "kind": "gradient", "gradient": ["stops": ["name": "Foreground → Background"]]])
        try require(swatch.isError && swatch.text.contains(
            "“Foreground → Background” reads the app's foreground and background colours, which no "
                + "tool reads; pass its stops."),
                    "\(tag) {\"name\": \"Foreground → Background\"} refuses: \(swatch.text)")

        // Import and export.
        let file = directory.appendingPathComponent("builtin-names.\(GradientPresetLibrary.fileExtension)")
        let entry: [String: Any] = ["schema_version": 1, "name": "Copper", "smoothness": 1,
                                    "stops": [["position": 0, "color": "#000000", "opacity": 1],
                                              ["position": 1, "color": "#ffffff", "opacity": 1]]]
        try JSONSerialization.data(withJSONObject: [GradientPresetLibrary.fileFormatKey: 1,
                                                    "gradients": [entry]])
            .write(to: file)
        let imported = try GradientPresetLibrary.importFile(file)
        defer {
            try? GradientPresetLibrary.delete(name: "Copper 2")
            // Only a build that lets the import keep the name leaves this one.
            try? GradientPresetLibrary.delete(name: "Copper")
        }
        try require(imported.imported == ["Copper 2"] && imported.skipped.isEmpty,
                    "\(tag) an imported Copper becomes Copper 2: \(imported.imported) \(imported.skipped)")
        do {
            _ = try GradientPresetLibrary.exportFile(
                to: directory.appendingPathComponent("copper.\(GradientPresetLibrary.fileExtension)"),
                names: ["Copper"])
            throw ProbeFailure(description: "\(tag) exporting Copper wrote a file")
        } catch let error as DoctoredCoreError {
            try require(error.message == "“Copper” is a built-in gradient: every copy of Doctored has it, "
                        + "so it is not exported.", "\(tag) exporting Copper refuses: \(error.message)")
        }
    }
    print("PASS: the five built-ins list above the library, the swatch ones read the shared colours, "
        + "and MCP lists, resolves and reserves the fixed ones")
}

// MARK: - (d) gradient fill radial rule

func verifyGradientFillRadialRule() throws {
    let tag = "[gradient fill radial rule]"
    let sheet = gradientFillSheet()
    let texts = uiViews(sheet.view, as: NSTextField.self).map(\.stringValue)
    try require(texts.contains { $0.contains("a Radial reaches the edge along Angle") },
                "\(tag) the hint states the Radial rule")
    let angle = try uiControl(sheet.view, id: "fill-layer-angle", as: NSTextField.self)
    try require(angle.toolTip?.contains("along this angle") == true,
                "\(tag) Angle's tooltip states it: \(angle.toolTip ?? "none")")
    let catalog = try JSONSerialization.jsonObject(
        with: Data(try AgentServer.shared.catalogJSON().utf8)) as? [[String: Any]] ?? []
    func entry(_ name: String) -> [String: Any]? { catalog.first { $0["name"] as? String == name } }
    let clause = AgentServer.radialReachClause
    for tool in ["add_fill_layer", "edit_fill_layer"] {
        let properties = (entry(tool)?["inputSchema"] as? [String: Any])?["properties"] as? [String: Any]
        let gradient = (properties?["gradient"] as? [String: Any])?["properties"] as? [String: Any]
        let description = (gradient?["angle"] as? [String: Any])?["description"] as? String ?? ""
        try require(description.contains(clause), "\(tag) \(tool)'s gradient.angle: \(description)")
    }
    let style = entry("set_layer_style")?["description"] as? String ?? ""
    try require(style.contains(clause), "\(tag) set_layer_style states the rule")
    print("PASS: the Gradient Fill dialog's hint and Angle tooltip and the catalog state how far a "
        + "Radial reaches")
}
