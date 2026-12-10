import AppKit

// "sheet text case": the text style `makeSheetView`'s doc comment writes for every sheet and dialog
// card and for the options bar. A sheet's heading is title case, as its menu item and History step
// are; a checkbox label is sentence style, but for an acronym (a word holding two or more capital
// letters), a single letter, a menu command's name as its menu writes it and a feature's own name.
// Each row opens one sheet on its own fixture, through the editor action a person uses where it
// needs no model or switch and by direct construction where it does (Assisted Edge Annotation,
// Depth Blur, Sky Replacement, Super Zoom), reads the card's 15 pt bold heading and its
// checkboxes, then closes the sheet with its own Cancel and the document. The Layer Style rows open
// Blending Options and each effect's pane on `styleFitDocument`'s square; Auto-Align and
// Auto-Blend are read from their controllers' views, as "auto-align and auto-blend hints" builds
// them; Color Settings and Merge Panorama run under `ModalSteps`; Person Parts' boxes are
// `PersonPart.allCases`' titles; the options bar is every tool's descriptors and Puppet Warp's.
// Every failure is collected, so one run names each.

/// The words a title keeps in lower case after its first word.
private let stcSmallWords: Set<String> = [
    "a", "an", "and", "as", "at", "by", "for", "from", "in", "into", "of", "on", "or", "the", "to",
    "via", "with",
]

/// Names a checkbox label writes as their own text writes them: a menu command's title, the
/// options bar's Quick Mask (the mode's name in Select ▸ Quick Mask Mode) and the Object Finder.
private let stcNames = ["Proof Colors", "Gamut Warning", "Ask When Pasting", "Quick Export",
                        "Drop Shadow", "Content-Aware Fill", "Quick Mask", "Object Finder"]

/// Title case: every word, and both halves of a hyphenated or slashed word, starts with a capital
/// letter, but the small words after the first, which start with a lower-case one. A word that
/// starts with no letter ("—", "17") is not read.
private func stcTitleCase(_ title: String) -> Bool {
    for (index, word) in title.split(separator: " ").enumerated() {
        for half in word.split(whereSeparator: { $0 == "-" || $0 == "/" }) {
            guard let first = half.first, first.isLetter else { continue }
            let small = index > 0 && stcSmallWords.contains(half.lowercased())
            if first.isUppercase == small { return false }
        }
    }
    return true
}

/// Sentence style: the first word starts with a capital letter; a later word starts with a
/// lower-case one unless it is an acronym (two or more capital letters), a single letter or part
/// of a name in `stcNames`.
private func stcSentenceStyle(_ label: String) -> Bool {
    let words = label.split(separator: " ").map(String.init)
    var named = Set<Int>()
    for name in stcNames {
        let parts = name.split(separator: " ").map(String.init)
        guard parts.count <= words.count else { continue }
        for start in 0...(words.count - parts.count)
        where Array(words[start..<(start + parts.count)]) == parts {
            named.formUnion(start..<(start + parts.count))
        }
    }
    for (index, word) in words.enumerated() {
        guard let first = word.first, first.isLetter else { continue }
        if index == 0 {
            if !first.isUppercase { return false }
            continue
        }
        if named.contains(index) { continue }
        if word.filter(\.isUppercase).count >= 2 || word.filter(\.isLetter).count == 1 { continue }
        if first.isUppercase { return false }
    }
    return true
}

/// The card's heading: its one 15 pt bold label (`sheet_chrome.swift`'s rule).
private func stcHeading(_ root: NSView) -> String? {
    let heading = DS.sans(15, weight: .bold)
    return uiViews(root, as: NSTextField.self)
        .first { !$0.isEditable && $0.font == heading }?.stringValue
}

/// Every checkbox with a title under `root`, hidden or not. The role is the cell's: an `NSButton`
/// outside the accessibility tree answers an unknown role of its own.
private func stcBoxes(_ root: NSView) -> [NSButton] {
    buttons(root).filter { $0.cell?.accessibilityRole() == .checkBox && !$0.title.isEmpty }
}

/// Checks `root`'s heading and boxes against the row's expectations and the two rules.
private func stcCheck(_ root: NSView, _ name: String, heading expected: String?, labels: [String]?,
                      _ failures: inout [String]) {
    let heading = stcHeading(root)
    if let expected, heading != expected {
        failures.append("\(name): the heading is \"\(heading ?? "none")\", not \"\(expected)\"")
    }
    if let heading, !stcTitleCase(heading) {
        failures.append("\(name): the heading \"\(heading)\" is not title case")
    }
    let boxes = stcBoxes(root)
    let titles = Set(boxes.map(\.title))
    for label in labels ?? [] {
        if !titles.contains(label) {
            failures.append("\(name): no checkbox \"\(label)\" among \(titles.sorted())")
        }
        if !stcSentenceStyle(label) { failures.append("\(name): \"\(label)\" is not sentence style") }
    }
    for box in boxes where !box.isHiddenOrHasHiddenAncestor && !stcSentenceStyle(box.title) {
        failures.append("\(name): the checkbox \"\(box.title)\" is not sentence style")
    }
}

/// Runs `open` and answers the new `T` once its window shows.
private func stcPresent<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                             _ name: String, _ open: () throws -> Void) throws -> T {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    try open()
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    do {
        try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    } catch {
        throw ProbeFailure(description: "\(name): no \(T.self) showed; alerts "
                           + "\(AutomationAlerts.recorded.suffix(2))")
    }
    guard let sheet = opened() else { throw ProbeFailure(description: "\(name): no \(T.self)") }
    return sheet
}

/// Presents a sheet built directly and answers it once its window shows.
private func stcPresentBuilt(_ controller: EditorViewController, _ sheet: NSViewController,
                             _ name: String) throws -> NSViewController {
    controller.presentAsSheet(sheet)
    do {
        try pumpUntil({ sheet.view.window?.isVisible == true }, seconds: 30)
    } catch { throw ProbeFailure(description: "\(name): the sheet did not show") }
    return sheet
}

/// Closes a sheet with its own Cancel (its Escape key, else a button titled Cancel); never throws.
private func stcDismiss(_ sheet: NSViewController, _ name: String) {
    guard sheet.view.window?.isVisible == true else { return }
    let all = buttons(sheet.view)
    if let cancel = all.first(where: { $0.keyEquivalent == "\u{1b}" })
        ?? all.first(where: { $0.title == "Cancel" }), cancel.action != nil {
        try? uiSend(cancel, "\(name) Cancel")
    } else {
        sheet.dismiss(nil)
    }
    try? pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied }, seconds: 30)
}

/// A work path of one rectangle on `document`, made the editor's current path.
private func stcWorkPath(_ document: ImageDocument, _ controller: EditorViewController) throws {
    let anchors: [[Any]] = [[20, 20], [100, 20], [100, 80], [20, 80]]
    _ = try agentOK("set_path", document, ["subpaths": [["closed": true, "anchors": anchors]]])
    guard let work = document.doc?.paths.workPath else {
        throw ProbeFailure(description: "set_path made no work path")
    }
    controller.setCurrentPath(.path(work.id))
}

/// A saved path named `name`, one rectangle.
private func stcSavedPath(_ document: ImageDocument, _ name: String, x: Int) throws -> PathEntry {
    let anchors: [[Any]] = [[x, 20], [x + 30, 20], [x + 30, 60], [x, 60]]
    _ = try agentOK("set_path", document, ["name": name, "subpaths": [["closed": true, "anchors": anchors]]])
    guard let entry = document.doc?.paths.entry(named: name) else {
        throw ProbeFailure(description: "set_path made no path \(name)")
    }
    return entry
}

/// A CMYK copy of an RGB fixture, in macOS's own Generic CMYK profile.
private func stcCmykFixture() throws -> ImageDocument {
    WorkingCMYK.install()
    let document = try fixture(width: 160, height: 120)
    let controller = try editor(document)
    let profile = try Data(contentsOf: URL(
        fileURLWithPath: "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc"))
    controller.commitColorMode(.cmyk, profile: profile, destination: [:],
                               options: CmykConversionOptions(), document: document)
    guard document.doc?.isCmyk == true else {
        document.close()
        throw ProbeFailure(description: "the CMYK fixture is not CMYK")
    }
    return document
}

/// One sheet: the fixture it opens on, its expected heading and checkbox labels, and its opener.
private struct STCRow {
    let name: String
    let heading: String?
    let labels: [String]?
    var make: () throws -> ImageDocument = { try fixture(width: 160, height: 120) }
    let open: (ImageDocument, EditorViewController) throws -> NSViewController
}

/// The rows: every sheet whose heading or a checkbox the style changed, and the four adjustment
/// title sites in create and edit mode.
private func stcRows() -> [STCRow] {
    let tag = "[sheet text case]"
    func adjustmentEdit<T: NSViewController>(_ op: String, _ type: T.Type, _ params: [String: Any] = [:])
        -> (ImageDocument, EditorViewController) throws -> NSViewController {
        { document, controller in
            _ = try agentOK("add_adjustment_layer", document, ["op": op, "params": params])
            return try stcPresent(controller, T.self, "\(op) edit") {
                controller.editAdjustmentLayer(document.activeLayerIndex)
            }
        }
    }
    func newLayer(_ op: AdjustmentLayerOp) -> String { "New \(op.displayName) Layer" }
    func options(_ op: AdjustmentLayerOp) -> String { "\(op.displayName) Options" }
    let preserve = ["Preserve luminosity"], targeted = ["Targeted adjustment"]
    var rows: [STCRow] = [
        STCRow(name: "Canvas Size", heading: "Canvas Size", labels: nil) { _, c in
            try stcPresent(c, CanvasSizeSheetController.self, "Canvas Size") { c.showCanvasSize(nil) }
        },
        STCRow(name: "Feather Selection", heading: "Feather Selection", labels: nil) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, FeatherSheetController.self, "Feather Selection") {
                c.featherSelection(nil)
            }
        },
        STCRow(name: "Brightness/Contrast create", heading: newLayer(.bcs), labels: ["Use legacy"]) { _, c in
            try stcPresent(c, AdjustmentSheet.self, "Brightness/Contrast create") {
                c.newAdjustmentLayerBCS(nil)
            }
        },
        STCRow(name: "Brightness/Contrast edit", heading: options(.bcs), labels: ["Use legacy"],
               open: adjustmentEdit("bcs", AdjustmentSheet.self)),
        STCRow(name: "Hue/Saturation create", heading: newLayer(.hueSaturation), labels: targeted) { _, c in
            let item = try dialogsItem(.hueSaturation, tag)
            return try stcPresent(c, HueSaturationSheet.self, "Hue/Saturation create") {
                c.newAdjustmentLayerOp(item)
            }
        },
        STCRow(name: "Color Balance create", heading: newLayer(.colorBalance), labels: preserve) { _, c in
            let item = try dialogsItem(.colorBalance, tag)
            return try stcPresent(c, AdjustmentSheet.self, "Color Balance create") {
                c.newAdjustmentLayerOp(item)
            }
        },
        STCRow(name: "Photo Filter create", heading: newLayer(.photoFilter), labels: preserve) { _, c in
            let item = try dialogsItem(.photoFilter, tag)
            return try stcPresent(c, AdjustmentSheet.self, "Photo Filter create") {
                c.newAdjustmentLayerOp(item)
            }
        },
        STCRow(name: "Posterize create", heading: newLayer(.posterize), labels: nil) { _, c in
            try stcPresent(c, AdjustmentLayerSheetController.self, "Posterize create") {
                c.newAdjustmentLayerPosterize(nil)
            }
        },
        STCRow(name: "Posterize edit", heading: options(.posterize), labels: nil,
               open: adjustmentEdit("posterize", AdjustmentLayerSheetController.self, ["levels": 4])),
        STCRow(name: "Curves create", heading: newLayer(.curves), labels: targeted) { _, c in
            try stcPresent(c, CurvesAdjustmentSheetController.self, "Curves create") {
                c.newAdjustmentLayerCurves(nil)
            }
        },
        STCRow(name: "Curves edit", heading: options(.curves), labels: targeted,
               open: adjustmentEdit("curves", CurvesAdjustmentSheetController.self)),
        STCRow(name: "Levels create", heading: newLayer(.levels), labels: nil) { _, c in
            try stcPresent(c, LevelsAdjustmentEditor.self, "Levels create") {
                c.newAdjustmentLayerLevels(nil)
            }
        },
        STCRow(name: "Levels edit", heading: options(.levels), labels: nil,
               open: adjustmentEdit("levels", LevelsAdjustmentEditor.self)),
        STCRow(name: "Apply Image", heading: "Apply Image", labels: nil) { _, c in
            try stcPresent(c, ApplyImageSheetController.self, "Apply Image") { c.applyImageSheet(nil) }
        },
        STCRow(name: "Assign Profile", heading: "Assign Profile", labels: nil) { _, c in
            try stcPresent(c, AssignProfileSheetController.self, "Assign Profile") { c.assignProfile(nil) }
        },
        STCRow(name: "Assisted Edge Annotation", heading: "Assisted Edge Annotation — Case 17",
               labels: nil) { _, c in
            // The File item and its window need the experiment's switch; the card is built directly.
            let card = AssistedTaskCardSheetController(
                taskCard: "Probe task card.", annotatorID: "probe", caseID: "17",
                onBegin: { _, _, _ in }, onCancel: {})
            return try stcPresentBuilt(c, card, "Assisted Edge Annotation")
        },
        STCRow(name: "Brush Dynamics", heading: "Brush Dynamics", labels: nil) { _, c in
            try stcPresent(c, BrushDynamicsSheetController.self, "Brush Dynamics") {
                c.showBrushDynamicsSheet(for: .brush)
            }
        },
        STCRow(name: "Content-Aware Fill", heading: "Content-Aware Fill", labels: nil) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, ContentAwareFillSheetController.self, "Content-Aware Fill") {
                c.contentAwareFill(nil)
            }
        },
        STCRow(name: "Convert to Profile", heading: "Convert to Profile", labels: nil) { _, c in
            try stcPresent(c, ConvertProfileSheetController.self, "Convert to Profile") {
                c.convertToProfile(nil)
            }
        },
        STCRow(name: "Frequency Separation", heading: "Frequency Separation", labels: nil) { _, c in
            try stcPresent(c, FrequencySeparationSheetController.self, "Frequency Separation") {
                c.showFrequencySeparation(nil)
            }
        },
        STCRow(name: "Image Size", heading: "Image Size", labels: nil) { _, c in
            try stcPresent(c, ImageSizeSheetController.self, "Image Size") { c.resizeImage(nil) }
        },
        STCRow(name: "Load Selection", heading: "Load Selection", labels: nil) { _, c in
            try stcPresent(c, LoadSelectionSheetController.self, "Load Selection") {
                c.loadSelectionSheet(nil)
            }
        },
        STCRow(name: "Save Selection", heading: "Save Selection", labels: nil) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, SaveSelectionSheetController.self, "Save Selection") {
                c.saveSelectionSheet(nil)
            }
        },
        STCRow(name: "Make Selection", heading: "Make Selection", labels: nil) { d, c in
            try stcWorkPath(d, c)
            return try stcPresent(c, PathSelectionSheetController.self, "Make Selection") {
                c.makeSelectionFromPath(nil)
            }
        },
        STCRow(name: "Make Work Path", heading: "Make Work Path", labels: nil) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, MakeWorkPathSheetController.self, "Make Work Path") {
                c.makeWorkPath(nil)
            }
        },
        STCRow(name: "Clipping Path Flatness", heading: "Clipping Path Flatness", labels: nil) { d, c in
            let entry = try stcSavedPath(d, "A", x: 20)
            _ = try agentOK("set_clipping_path", d, ["path": "A"])
            c.setCurrentPath(.path(entry.id))
            return try stcPresent(c, ClippingFlatnessSheetController.self, "Clipping Path Flatness") {
                c.editClippingPathFlatness(nil)
            }
        },
        STCRow(name: "Combine Paths", heading: "Combine Paths", labels: nil) { d, c in
            let entry = try stcSavedPath(d, "A", x: 20)
            _ = try stcSavedPath(d, "B", x: 60)
            c.setCurrentPath(.path(entry.id))
            return try stcPresent(c, PathCombineSheetController.self, "Combine Paths") {
                c.combinePaths(nil)
            }
        },
        STCRow(name: "Stroke Path", heading: "Stroke Path", labels: nil) { d, c in
            try stcWorkPath(d, c)
            return try stcPresent(c, PathStrokeSheetController.self, "Stroke Path") {
                c.strokeCurrentPathWithOptions(nil)
            }
        },
        STCRow(name: "Fill Path", heading: "Fill Path", labels: nil) { d, c in
            try stcWorkPath(d, c)
            return try stcPresent(c, FillSheetController.self, "Fill Path") {
                c.fillCurrentPathWithOptions(nil)
            }
        },
        STCRow(name: "Rotate Canvas", heading: "Rotate Canvas", labels: nil) { _, c in
            try stcPresent(c, RotateCanvasSheetController.self, "Rotate Canvas") { c.rotateArbitrary(nil) }
        },
        STCRow(name: "Gaussian Blur", heading: "Gaussian Blur", labels: nil) { _, c in
            try stcPresent(c, SliderSheetController.self, "Gaussian Blur") { c.showBlur(nil) }
        },
        STCRow(name: "Focus Area", heading: "Focus Area", labels: ["Soften edge"]) { _, c in
            try stcPresent(c, FocusAreaSheetController.self, "Focus Area") { c.showFocusArea(nil) }
        },
        STCRow(name: "Proof Setup", heading: "Proof Setup",
               labels: ["Proof Colors", "Gamut Warning", "Preserve CMYK numbers"],
               make: stcCmykFixture) { _, c in
            try stcPresent(c, ProofSetupSheetController.self, "Proof Setup") { c.showProofSetup(nil) }
        },
        STCRow(name: "Convert to Profile (CMYK)", heading: "Convert to Profile",
               labels: ["Black point compensation", "Flatten image to preserve appearance"],
               make: stcCmykFixture) { _, c in
            try stcPresent(c, CmykProfileSheetController.self, "Convert to Profile (CMYK)") {
                c.convertToProfile(nil)
            }
        },
        STCRow(name: "Convert to Profile (Gray)", heading: "Convert to Profile",
               labels: ["Black point compensation"]) { d, c in
            _ = try agentOK("convert_mode", d, ["mode": "gray"])
            return try stcPresent(c, GrayProfileSheetController.self, "Convert to Profile (Gray)") {
                c.convertToProfile(nil)
            }
        },
        STCRow(name: "Fill", heading: nil, labels: ["Preserve transparency"]) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, FillSheetController.self, "Fill") { c.fillSelection(nil) }
        },
        STCRow(name: "Stroke", heading: nil, labels: ["Preserve transparency"]) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, StrokeSheetController.self, "Stroke") { c.strokeSelection(nil) }
        },
        STCRow(name: "HDR Toning", heading: nil, labels: ["Smooth edges"],
               make: { try uniformFloat(1.5) }) { _, c in
            try stcPresent(c, HdrToningSheetController.self, "HDR Toning") { c.showHdrToning(nil) }
        },
        STCRow(name: "Indexed Color", heading: nil, labels: ["Preserve exact colors"]) { _, c in
            try stcPresent(c, IndexedModeSheetController.self, "Indexed Color") {
                c.convertToIndexedMode(nil)
            }
        },
        STCRow(name: "Lens Correction", heading: nil, labels: ["Auto scale", "Show grid"]) { _, c in
            try stcPresent(c, SliderSheetController.self, "Lens Correction") { c.showLensCorrection(nil) }
        },
        STCRow(name: "Liquify", heading: nil, labels: ["Show mesh", "Show mask"]) { _, c in
            try stcPresent(c, LiquifySheetController.self, "Liquify") { c.showLiquify(nil) }
        },
        STCRow(name: "New Style", heading: nil,
               labels: ["Include layer effects", "Include layer blending options"]) { _, c in
            try stcPresent(c, NewStyleSheetController.self, "New Style") { c.newStylePreset(nil) }
        },
        STCRow(name: "Color Range", heading: nil, labels: ["Localized color clusters"]) { _, c in
            try stcPresent(c, ColorRangeSheetController.self, "Color Range") { c.showColorRange(nil) }
        },
        STCRow(name: "Modify Native Plane", heading: "Modify Native Plane", labels: nil,
               make: { try precisionFixture(width: 64, height: 48) }) { d, c in
            _ = try agentOK("add_channel", d)
            c.setPaintTarget(.channel(0))
            return try stcPresent(c, ScalarMorphologySheetController.self, "Modify Native Plane") {
                c.modifyNativePlane(nil)
            }
        },
    ]
    // Layer Style: Blending Options and each effect's pane, hidden rows' boxes included.
    let antiAliased = "Anti-aliased", globalLight = "Use global light", link = "Link with layer"
    let styles: [(String, LayerStyleEffectKind?, [String]?)] = [
        ("Blending Options", nil, ["Blend interior effects as group"]),
        ("Drop Shadow", .dropShadow, [globalLight, antiAliased, "Layer knocks out Drop Shadow"]),
        ("Inner Shadow", .innerShadow, [globalLight, antiAliased]),
        ("Outer Glow", .outerGlow, [antiAliased]),
        ("Inner Glow", .innerGlow, [antiAliased]),
        ("Bevel & Emboss", .bevelEmboss, [globalLight, antiAliased, "Contour", "Texture", link, "Invert"]),
        ("Satin", .satin, [antiAliased, "Invert"]),
        ("Color Overlay", .colorOverlay, nil),
        ("Gradient Overlay", .gradientOverlay, ["Reverse", "Align with layer", "Dither"]),
        ("Pattern Overlay", .patternOverlay, [link]),
        ("Stroke", .stroke, ["Reverse", "Align with layer", "Dither", link]),
    ]
    for (name, kind, labels) in styles {
        rows.append(STCRow(name: "Layer Style ▸ \(name)", heading: "Layer Style", labels: labels,
                           make: styleFitDocument) { _, c in
            try styleFitOpen(c, kind, "\(tag) Layer Style ▸ \(name)")
        })
    }
    rows += [
        STCRow(name: "Gradient Fill", heading: nil, labels: ["Reverse", "Align with layer"]) { _, c in
            try stcPresent(c, FillLayerSheetController.self, "Gradient Fill") {
                c.newGradientFillLayer(nil)
            }
        },
        STCRow(name: "Select and Mask", heading: "Select and Mask",
               labels: ["Smart radius", "Decontaminate colors"]) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, RefineSelectionSheetController.self, "Select and Mask") {
                c.refineSelection(nil)
            }
        },
    ]
    // Select ▸ Modify's four sheets, on a byte selection.
    let modify: [(String, (EditorViewController) -> Void)] = [
        ("Expand Selection", { $0.growSelection(nil) }),
        ("Contract Selection", { $0.shrinkSelection(nil) }),
        ("Border Selection", { $0.borderSelection(nil) }),
        ("Smooth Selection", { $0.smoothSelection(nil) }),
    ]
    for (title, action) in modify {
        rows.append(STCRow(name: title, heading: title, labels: nil) { d, c in
            _ = try select(d, side: 40)
            return try stcPresent(c, SelectionMorphSheetController.self, title) { action(c) }
        })
    }
    // Sheets whose menu action needs a model: built directly over synthetic inputs.
    rows += [
        STCRow(name: "Depth Blur", heading: nil, labels: ["Focus subject", "Output depth map only"]) { d, c in
            let input = DepthBlurInput(
                frame: CGRect(x: 0, y: 0, width: 160, height: 120),
                depth: DepthMap(width: 4, height: 3, samples: (0..<12).map { Float($0) / 11 + 0.25 }),
                subject: [0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 0])
            let sheet = DepthBlurSheetController(document: d, canvas: c.canvas, layer: 0, input: input)
            return try stcPresentBuilt(c, sheet, "Depth Blur")
        },
        STCRow(name: "Sky Replacement", heading: nil, labels: ["Decontaminate edge"]) { d, c in
            guard let entry = ModelCatalog.entry(capability: "sky") else {
                throw ProbeFailure(description: "Sky Replacement: the catalogue has no sky model")
            }
            let coverage = (0..<(160 * 120)).map { $0 / 160 < 60 ? UInt16(65535) : UInt16(0) }
            let sheet = try SkyReplacementSheetController(document: d, canvas: c.canvas, layer: 0,
                                                          coverage: coverage, entry: entry)
            return try stcPresentBuilt(c, sheet, "Sky Replacement")
        },
        STCRow(name: "Super Zoom", heading: nil,
               labels: ["Enhance image details", "Remove JPEG artifacts"]) { d, c in
            try stcPresentBuilt(c, try SuperZoomSheetController(document: d, layer: 0), "Super Zoom")
        },
    ]
    return rows
}

/// The options bar: every checkbox descriptor of every tool's clusters and of Puppet Warp's has a
/// sentence-style label and More label; the labels this style changed read as the table writes
/// them, and the Save Selection button's More label is its command's title. An id not found fails.
private func stcOptionsBar(_ controller: EditorViewController, _ failures: inout [String]) {
    var descriptors: [String: OptionDescriptor] = [:]
    let clusters = EditorTool.allCases.flatMap { controller.optionClusters(for: $0) }
        + controller.puppetWarpClusters()
    for descriptor in clusters.flatMap(\.descriptors) where descriptors[descriptor.id] == nil {
        descriptors[descriptor.id] = descriptor
        guard case .checkbox(let label, _, _) = descriptor.kind else { continue }
        for text in [label, descriptor.overflowLabel] where !stcSentenceStyle(text) {
            failures.append("options bar \(descriptor.id): \"\(text)\" is not sentence style")
        }
    }
    let expected = [
        ("backgroundEraser.protect", "Protect foreground"), ("pen.rubberBand", "Rubber band"),
        ("magnetic.penPressure", "Pen pressure"), ("quick.enhance", "Enhance edge"),
        ("puppet.mesh", "Show mesh"), ("paint.sampleAllLayers", "Sample all layers"),
        ("paint.protectTones", "Protect tones"), ("object.finder", "Object Finder"),
        ("select.quickmask", "Quick Mask"),
    ]
    for (id, want) in expected {
        guard let descriptor = descriptors[id] else {
            failures.append("options bar: no descriptor \(id)")
            continue
        }
        guard case .checkbox(let label, _, _) = descriptor.kind else {
            failures.append("options bar \(id): not a checkbox")
            continue
        }
        if label != want || descriptor.overflowLabel != want {
            failures.append("options bar \(id): the label \"\(label)\" and More label "
                            + "\"\(descriptor.overflowLabel)\", not \"\(want)\"")
        }
    }
    if let save = descriptors["select.save"] {
        if save.overflowLabel != "Save Selection" {
            failures.append("options bar select.save: the More label \"\(save.overflowLabel)\", "
                            + "not \"Save Selection\"")
        }
    } else {
        failures.append("options bar: no descriptor select.save")
    }
}

/// "sheet text case": each row's sheet shows its expected heading and holds its expected
/// checkbox labels (hidden ones included); the heading is title case; every expected label and
/// every visible checkbox is sentence style. Color Settings (under `ModalSteps`) holds "Black point
/// compensation" and "Ask When Pasting", and Merge Panorama its four boxes; Auto-Align's and
/// Auto-Blend's views hold theirs; Person Parts' boxes include "Facial skin" and "Body skin"; the
/// options bar's checkboxes pass `stcOptionsBar`.
func verifySheetTextCase() throws {
    let tag = "[sheet text case]"
    var failures: [String] = []
    let rows = stcRows()
    for row in rows {
        do {
            let document = try row.make()
            defer { document.close() }
            let controller = try editor(document)
            let sheet = try row.open(document, controller)
            defer { stcDismiss(sheet, row.name) }
            sheet.view.layoutSubtreeIfNeeded()
            stcCheck(sheet.view, row.name, heading: row.heading, labels: row.labels, &failures)
        } catch {
            failures.append("\(row.name): \(error)")
        }
        try? pumpUntil({ !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 10)
    }
    do {
        try ModalSteps(title: "Color Settings", timeout: 20, steps: [
            ("the heading and boxes; Cancel", { window in
                guard let card = window.contentView else { return false }
                stcCheck(card, "Color Settings", heading: "Color Settings",
                         labels: ["Black point compensation", "Ask When Pasting"], &failures)
                guard let cancel = buttons(card).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
                    throw ProbeFailure(description: "Color Settings: no Cancel")
                }
                try uiSend(cancel, "\(tag) Color Settings Cancel")
                return true
            }),
        ]).run { _ = ColorSettingsWindowController.run() }
    } catch { failures.append("Color Settings: \(error)") }
    do {
        try ModalSteps(title: MergePanorama.title, timeout: 20, steps: [
            ("the heading and boxes; Cancel", { window in
                guard let card = window.contentView else { return false }
                stcCheck(card, "Merge Panorama", heading: "Merge Panorama",
                         labels: ["Blend images together", "Vignette removal",
                                  "Geometric distortion correction",
                                  "Content-Aware Fill transparent areas"], &failures)
                guard let cancel = buttons(card).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
                    throw ProbeFailure(description: "Merge Panorama: no Cancel")
                }
                try uiSend(cancel, "\(tag) Merge Panorama Cancel")
                return true
            }),
        ]).run { _ = MergePanoramaSheetController.run() }
    } catch { failures.append("Merge Panorama: \(error)") }
    // Auto-Align and Auto-Blend: each controller's view loaded on its own, no window shown.
    let align = AutoAlignSheetController(onApply: { _, _, _ in })
    stcCheck(align.view, "Auto-Align Layers", heading: "Auto-Align Layers",
             labels: ["Vignette removal", "Geometric distortion"], &failures)
    let blend = AutoBlendSheetController(onApply: { _, _, _, _ in })
    stcCheck(blend.view, "Auto-Blend Layers", heading: "Auto-Blend Layers",
             labels: ["Seamless tones and colours", "Align first", "Content-Aware Fill transparent areas"],
             &failures)
    do {
        let document = try fixture(width: 160, height: 120)
        defer { document.close() }
        stcOptionsBar(try editor(document), &failures)
    } catch { failures.append("options bar: \(error)") }
    let parts = PersonPart.allCases.map(\.title)
    for label in ["Facial skin", "Body skin"] where !parts.contains(label) {
        failures.append("Person Parts: no part titled \"\(label)\" among \(parts)")
    }
    for part in parts where !stcSentenceStyle(part) {
        failures.append("Person Parts: \"\(part)\" is not sentence style")
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: " ;; "))
    print("PASS: sheet text case — \(rows.count) sheets, Color Settings, Merge Panorama, Auto-Align, "
        + "Auto-Blend and Person Parts: each heading is title case and the expected one, and each "
        + "expected and visible checkbox label is sentence style; every options-bar checkbox's label "
        + "and More label is sentence style, and Save Selection's More label is its command's title")
}
