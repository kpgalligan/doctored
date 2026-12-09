import AppKit

/// The controller half of the Paths panel (PathsPanelViewController.swift): the tab, the
/// document's current path, and the commands the panel's footer and row menu, Select ▸ Make Work
/// Path… and the menu bar send. Each command but View ▸ Hide Path (view state, `hideCurrentPath`)
/// has an MCP twin in `AgentServer+Paths.swift` and records it:
///
/// | Command | Records |
/// |---|---|
/// | rename (double-click) | `rename_path` |
/// | Duplicate Path | `duplicate_path` |
/// | Delete Path | `delete_path` |
/// | Clipping Path | `set_clipping_path` |
/// | Clipping Path Flatness… | `set_clipping_path` with `flatness` |
/// | Make Selection…, Select ▸ Make Selection from Path… | `path_to_selection` |
/// | Fill Path, Fill Path… | `fill_path` (the sheet: +PathSelect) |
/// | Stroke Path, Stroke Path… | `stroke_path` (the sheet: +PathSelect) |
/// | Make Work Path… | `selection_to_path` |
/// | Combine with Path…, Convert to Shape Layer | `combine_paths`, `add_shape_layer` (+PathCommands) |
///
/// The four list edits are `applyPathEdit` (render-neutral, one undo step each). The four that
/// run a commit of their own — a selection, a fill, a brush stroke, a trace — RUN THEIR MCP STEP
/// through `ActionPlayer.runSingle`, the way Filters ▸ Repeat Last does, so the panel and an
/// agent's call are one code path; the step is recorded afterwards, because the player suspends
/// the recorder for the length of every replay. Clipping Path Flatness… runs its step the same
/// way, so the core's range refusal is the alert's text. A menu command ASKS before it
/// rasterizes a text or shape layer, so Fill Path and Stroke Path prompt here first
/// (`confirmRasterize`); the agent's dispatch never would.
extension EditorViewController {
    // MARK: - The panel

    /// Built in `loadView` beside the other five panels.
    func makePathsPanel() -> PathsPanelViewController {
        let panel = PathsPanelViewController()
        panel.document = document
        panel.onShowLayers = { [weak self] in self?.showLayersTab() }
        panel.onShowChannels = { [weak self] in self?.showChannelsTab() }
        panel.onShowAssistant = { [weak self] in self?.showAssistant(nil) }
        panel.onShowInfo = { [weak self] in self?.showInfoTab() }
        panel.onShowNavigator = { [weak self] in self?.showNavigatorTab() }
        panel.onSelectTarget = { [weak self] in self?.pathsPanelDidSelect($0) }
        panel.onRenamePath = { [weak self] in self?.renamePath(id: $0, to: $1) }
        addChild(panel)
        panel.view.translatesAutoresizingMaskIntoConstraints = false
        panel.view.isHidden = true
        return panel
    }

    /// Puts the panel's view in `root`, over the frame the Navigator panel
    /// has (every right panel shares one). Called once from `loadView`, after
    /// the other panels are in.
    func installPathsPanel(in root: NSView) {
        guard let paths = pathsPanel?.view, let frame = navigatorPanel?.view else { return }
        root.addSubview(paths, positioned: .above, relativeTo: frame)
        NSLayoutConstraint.activate([
            paths.leadingAnchor.constraint(equalTo: frame.leadingAnchor),
            paths.trailingAnchor.constraint(equalTo: frame.trailingAnchor),
            paths.topAnchor.constraint(equalTo: frame.topAnchor),
            paths.bottomAnchor.constraint(equalTo: frame.bottomAnchor),
        ])
    }

    private func showLayersTab() {
        panelTab = EditorPanelTab.layers.rawValue
        updatePanelVisibility()
    }

    /// The six panels' Paths tab.
    func showPathsTab() {
        panelTab = EditorPanelTab.paths.rawValue
        updatePanelVisibility()
        pathsPanel?.reload()
    }

    // MARK: - The current path

    /// A row was selected in the panel, or the selection was cleared: view
    /// state, no undo step. The canvas outlines the new current path and the
    /// Pen edits it.
    private func pathsPanelDidSelect(_ target: PathTarget?) {
        document?.currentPath = target
        refreshCanvasPath()
    }

    /// Makes `target` the current path from a command (a new work path, a
    /// duplicate, a new vector mask), and brings the canvas and the panel
    /// along.
    func setCurrentPath(_ target: PathTarget?) {
        document?.currentPath = target
        refreshCanvasPath()
        pathsPanel?.activeLayerChanged()
    }

    /// The active layer changed (the Layers panel, `setActiveLayer` /
    /// `setSelectedLayers`): a current path on the old layer's vector mask or
    /// outline is dropped, and the canvas and the panel follow.
    func pathsActiveLayerDidChange() {
        refreshCanvasPath()
        pathsPanel?.activeLayerChanged()
    }

    /// The vector mask and shape outline rows the Paths panel shows are always
    /// the ACTIVE layer's, so a current path on any other layer's vector mask
    /// or outline is cleared (not retargeted), and so is an outline whose
    /// layer is no longer a path shape (painted on and rasterized), which no
    /// row shows and no press could leave. True when it was; a list path is
    /// never touched.
    @discardableResult
    func followActiveLayerPathTarget() -> Bool {
        guard let document, let target = document.currentPath else { return false }
        switch target {
        case .path:
            return false
        case .vectorMask(let layerID):
            guard layerID != activeLayerID() else { return false }
        case .shapeOutline(let layerID):
            guard layerID != activeLayerID() || document.resolvedPath(target) == nil else {
                return false
            }
        }
        document.currentPath = nil
        return true
    }

    /// The active layer's stable id, or nil when there is none.
    private func activeLayerID() -> UInt64? {
        guard let document else { return nil }
        return document.doc?.layerInfo(document.activeLayerIndex)?.id
    }

    /// The current path as a shape and as the arguments that name it for a
    /// path tool: `path` for a path of the list (the work path answers to
    /// "Work Path"), the shape itself for a layer's vector mask or a path
    /// shape's outline, which no tool can name. nil with no current path.
    ///
    /// `selectedOnly` (Fill Path, Stroke Path and Make Selection…): while
    /// Path Selection or Direct Selection holds selected subpaths of the
    /// current path, those subpaths alone under the path's fill rule, named
    /// by the explicit `subpaths` + `fill_rule` form
    /// (EditorViewController+PathSelect.swift).
    func currentPathStep(selectedOnly: Bool = false) -> (
        shape: PathShape, arguments: [String: Any]
    )? {
        if selectedOnly, let selected = selectedSubpathsOfCurrentPath() {
            // The selected subpaths alone, their windings summed: a held operation means
            // nothing without the subpaths before it.
            var shape = PathShape(fillRule: selected.shape.fillRule)
            shape.subpaths = selected.indices.map { selected.shape.subpaths[$0] }
            shape = shape.droppingOps()
            return (
                shape, ["subpaths": shape.subpathsJSON, "fill_rule": shape.fillRule.rawValue]
            )
        }
        guard let document, let doc = document.doc, let target = document.currentPath else {
            return nil
        }
        switch target {
        case .path(let id):
            guard let entry = doc.paths.entry(id: id) else { return nil }
            return (entry.shape, ["path": entry.name])
        case .vectorMask(let layerID), .shapeOutline(let layerID):
            // Another layer's vector mask or outline is stale (MCP `new_layer`
            // moves the active layer after its edit's notification). Read-only
            // here: menu validation asks this, so the clearing is left to
            // `followActiveLayerPathTarget`.
            guard layerID == activeLayerID(), let shape = document.resolvedPath(target) else {
                return nil
            }
            return (
                shape, ["subpaths": shape.subpathsJSON, "fill_rule": shape.fillRule.rawValue]
            )
        }
    }

    /// The current path when it is one of the list's, with its index there.
    func currentListPath() -> (set: PathSet, index: Int)? {
        guard let document, let doc = document.doc, case .path(let id)? = document.currentPath
        else { return nil }
        let set = doc.paths
        guard let index = set.entries.firstIndex(where: { $0.id == id }) else { return nil }
        return (set, index)
    }

    // MARK: - Running a path tool as a menu command

    /// Runs one path tool step as the command the user just gave: through
    /// the dispatch an agent's call takes, as ONE undo entry named
    /// `undoName`, then records it. A refusal is shown in the tool's own
    /// words and records nothing. True when the step ran.
    @discardableResult
    func runPathStep(
        _ tool: String, _ arguments: [String: Any], undoName: String, note: String
    ) -> Bool {
        guard let document else {
            NSSound.beep()
            return false
        }
        let step = ActionStep(tool: tool, arguments: arguments, note: note)
        let report = ActionPlayer.runSingle(step, on: document, undoName: undoName)
        guard report.ok else {
            let reason = report.failures.first?.reason ?? "the command could not run"
            let alert = NSAlert()
            alert.messageText = "\(undoName) could not run"
            alert.informativeText = reason.prefix(1).uppercased() + reason.dropFirst()
            if let window = view.window {
                alert.beginSheetModal(for: window)
            } else {
                alert.runModal()
            }
            return false
        }
        ActionRecorder.shared.record([step], on: document)
        return true
    }

    /// `color` as a paint tool's colour arguments: the authored sRGB hex, or
    /// on a wide-gamut document the document's own bytes with
    /// `color_space: "document"` (`ActionArgs.documentHex`), as a recorded
    /// brush stroke writes them.
    func colorArguments(_ color: NSColor) -> [String: Any] {
        if let space = document?.nsColorSpace, let hex = ActionArgs.documentHex(color, in: space) {
            return ["color": hex, "color_space": "document"]
        }
        return ["color": ActionArgs.hex(color)]
    }

    // MARK: - List edits

    /// A row's inline rename. Renaming the work path saves it.
    private func renamePath(id: UInt64, to name: String) {
        guard let document, let set = document.doc?.paths,
              let index = set.entries.firstIndex(where: { $0.id == id })
        else {
            NSSound.beep()
            return
        }
        let old = set.entries[index]
        var next = set
        next.entries[index].name = name
        next.entries[index].kind = .saved
        document.applyPathEdit(
            old.kind == .work ? "Save Path" : "Rename Path",
            record: .step(
                "rename_path", ["path": old.name, "name": name],
                note: "Paths panel: rename a path")
        ) { _ in next }
        // A refused name (taken, empty) leaves the row showing what was typed.
        pathsPanel?.reload()
    }

    /// Paths panel ▸ Duplicate Path: a saved copy named "<name> copy",
    /// numbered until the name is free, which becomes the current path.
    @objc func duplicateCurrentPath(_ sender: Any?) {
        guard let document, let (set, index) = currentListPath() else {
            NSSound.beep()
            return
        }
        let source = set.entries[index]
        var name = "\(source.name) copy"
        var number = 2
        while set.entry(named: name) != nil {
            name = "\(source.name) copy \(number)"
            number += 1
        }
        var next = set
        next.entries.append(PathEntry(id: 0, name: name, kind: .saved, shape: source.shape))
        document.applyPathEdit(
            "Duplicate Path",
            record: .step(
                "duplicate_path", ["path": source.name, "name": name],
                note: "Paths panel ▸ Duplicate Path")
        ) { _ in next }
        if let copy = document.doc?.paths.entry(named: name) { setCurrentPath(.path(copy.id)) }
    }

    /// Paths panel ▸ Delete: the current path leaves the list — or, when the
    /// current path is a layer's vector mask, that mask is deleted. A path
    /// shape's outline is not deleted here: without it the layer is nothing,
    /// and deleting the layer is the Layers panel's.
    @objc func deleteCurrentPath(_ sender: Any?) {
        guard let document else {
            NSSound.beep()
            return
        }
        switch document.currentPath {
        case .vectorMask?:
            deleteVectorMask(sender)
            return
        case .shapeOutline?:
            NSSound.beep()
            return
        case .path?, nil:
            break
        }
        guard let (set, index) = currentListPath() else {
            NSSound.beep()
            return
        }
        var next = set
        let removed = next.entries.remove(at: index)
        document.applyPathEdit(
            "Delete Path",
            record: .step(
                "delete_path", ["path": removed.name], note: "Paths panel ▸ Delete Path")
        ) { _ in next }
        setCurrentPath(nil)
    }

    /// Paths panel ▸ Clipping Path: the current saved path becomes the document's clipping path
    /// (the one a PSD, PSB or TIFF names in resource 2999), or, when it already is, stops being
    /// it. The item is checked on the clipping path's row.
    @objc func toggleClippingPath(_ sender: Any?) {
        guard let document, let (set, index) = currentListPath(), set.entries[index].kind == .saved
        else {
            NSSound.beep()
            return
        }
        let entry = set.entries[index]
        let clears = entry.clipping != nil
        // A clear records `path: null`, the tool's explicit "no clipping path".
        let path: Any = clears ? NSNull() : entry.name
        document.applyPathEdit(
            clears ? "Clear Clipping Path" : "Set Clipping Path",
            record: .step("set_clipping_path", ["path": path], note: "Paths panel ▸ Clipping Path")
        ) { _ in set.settingClippingPath(clears ? nil : index) }
        pathsPanel?.reload()
    }

    /// Paths panel ▸ Clipping Path Flatness…: the sheet, then `set_clipping_path` with the
    /// clipping path's name and its new `flatness`. Enabled on the clipping path's row.
    @objc func editClippingPathFlatness(_ sender: Any?) {
        guard let (set, index) = currentListPath(), let mark = set.entries[index].clipping else {
            NSSound.beep()
            return
        }
        let sheet = ClippingFlatnessSheetController(flatness: mark.flatness) { [weak self] value in
            self?.commitClippingFlatness(value)
        }
        presentAsSheet(sheet)
    }

    /// The sheet's commit. The current path is read again: the sheet does not stop the run
    /// loop, and an agent may have moved or cleared the designation meanwhile.
    private func commitClippingFlatness(_ flatness: Double) {
        guard let (set, index) = currentListPath(), set.entries[index].clipping != nil else {
            NSSound.beep()
            return
        }
        runPathStep(
            "set_clipping_path",
            ["path": set.entries[index].name, "flatness": ActionArgs.number(flatness)],
            undoName: "Clipping Path Flatness", note: "Paths panel ▸ Clipping Path Flatness…")
        pathsPanel?.reload()
    }

    // MARK: - Selection

    /// Paths panel ▸ Make Selection… and Select ▸ Make Selection from Path…: the dialog, then
    /// `path_to_selection`, its note naming the door it came through.
    @objc func makeSelectionFromPath(_ sender: Any?) {
        guard let document, let current = currentPathStep(selectedOnly: true),
              !current.shape.isEmpty, !document.quickMaskActive
        else {
            NSSound.beep()
            return
        }
        let note = (sender as? NSMenuItem)?.menu?.title == "Select"
            ? "Select ▸ Make Selection from Path…" : "Paths panel ▸ Make Selection…"
        let sheet = PathSelectionSheetController(hasSelection: canvas.selection != nil) {
            [weak self] feather, antiAlias, mode in
            // The path is read again at commit: the sheet does not stop the
            // run loop, and an agent may have edited or deleted it meanwhile.
            guard let self, let current = self.currentPathStep(selectedOnly: true),
                  !current.shape.isEmpty
            else {
                NSSound.beep()
                return
            }
            var arguments = current.arguments
            arguments["mode"] = mode
            arguments["feather"] = ActionArgs.number(feather)
            arguments["anti_alias"] = antiAlias
            self.runPathStep(
                "path_to_selection", arguments, undoName: "Make Selection", note: note)
        }
        presentAsSheet(sheet)
    }

    /// View ▸ Hide Path: no current path, so the canvas drops its outline and handles and the
    /// panel deselects its row. The current path is UI state like the paint target (never
    /// persisted, never undoable), so the item has no MCP twin: the view-preference exemption
    /// (app/CLAUDE.md). Selecting a row in the Paths panel shows it again.
    @objc func hideCurrentPath(_ sender: Any?) {
        guard document?.currentPath != nil else {
            NSSound.beep()
            return
        }
        setCurrentPath(nil)
    }

    /// Select ▸ Make Work Path…, and the panel's own item: the dialog, then
    /// `selection_to_path`. The traced work path becomes the current path.
    @objc func makeWorkPath(_ sender: Any?) {
        guard let document, let doc = document.doc, canvas.selection != nil,
              !document.quickMaskActive
        else {
            NSSound.beep()
            return
        }
        let sheet = MakeWorkPathSheetController(replacesWorkPath: doc.paths.workPath != nil) {
            [weak self] tolerance in
            guard let self else { return }
            let ran = self.runPathStep(
                "selection_to_path", ["tolerance": ActionArgs.number(tolerance)],
                undoName: "Make Work Path", note: "Select ▸ Make Work Path…")
            if ran, let work = self.document?.doc?.paths.workPath {
                self.setCurrentPath(.path(work.id))
            }
        }
        presentAsSheet(sheet)
    }

    // MARK: - Fill and stroke

    /// Whether the edit target takes a fill or a stroke at all, asked the way
    /// every paint command asks, with its own alert. A LAYER target also asks
    /// before rasterizing a text or shape layer.
    func admitsPathPaint(_ document: ImageDocument) -> Bool {
        guard !refuseOperationScope(.fill) else { return false }
        if paintTarget == .layer || paintTarget.isPlane || paintTarget.isInk {
            guard !refuseAdjustmentPixelEdit(), !refuseGroupPixelEdit() else { return false }
            guard document.confirmRasterize(layer: document.activeLayerIndex) else { return false }
        }
        return true
    }

    /// Paths panel ▸ Fill Path: the current path (or the selection tools'
    /// selected subpaths) filled with the foreground colour on the edit
    /// target, inside the selection when there is one.
    @objc func fillCurrentPath(_ sender: Any?) {
        guard let document, let current = currentPathStep(selectedOnly: true),
              !current.shape.isEmpty
        else {
            NSSound.beep()
            return
        }
        guard admitsPathPaint(document) else { return }
        var arguments = current.arguments
        arguments["layer"] = ActionArgs.activeLayer
        arguments["target"] = paintTarget.agentName(in: document.doc)
        arguments.merge(colorArguments(paintColor)) { _, new in new }
        guard cmykPathInk(
            &arguments, color: paintColor,
            stored: ToolOptionsStore.shared.sharedState.foregroundInk, document: document)
        else { return }
        runPathStep("fill_path", arguments, undoName: "Fill Path", note: "Paths panel ▸ Fill Path")
    }

    /// A CMYK layer target paints `color`'s ink, the swatch's `stored` ink when the colour is a
    /// swatch's (#1), as Edit ▸ Fill… does: `ink` (C, M, Y, K percent) replaces `color`. A plate
    /// or channel target keeps `color`, whose grey it paints. False (after an alert) when the
    /// ink cannot be read.
    func cmykPathInk(
        _ arguments: inout [String: Any], color: NSColor, stored: CmykInk?,
        document: ImageDocument
    ) -> Bool {
        guard let precision = document.doc?.precision, precision.isCmyk, paintTarget == .layer else {
            return true
        }
        do {
            let ink = try CmykPaint.ink(color, stored: stored, in: precision)
            for key in ["color", "color_space"] { arguments.removeValue(forKey: key) }
            arguments["ink"] = ink.prefix(4).map { $0 * 100 }
            return true
        } catch {
            document.presentError(error)
            return false
        }
    }

    /// Paths panel ▸ Stroke Path: the Brush run along the current path (or
    /// the selection tools' selected subpaths) with the Brush tool's STORED
    /// options and the foreground colour (`strokePath(erase:note:)`).
    @objc func strokeCurrentPath(_ sender: Any?) {
        strokePath(erase: false, note: "Paths panel ▸ Stroke Path")
    }

    /// The Brush — or with `erase` the Eraser — run along the current path
    /// with that tool's STORED options, recorded as `stroke_path` with
    /// `note`. The Brush paints the foreground colour; on a 32-bit float
    /// layer a foreground above white is its linear ink (`rgba32`), as the
    /// Brush tool itself paints it. The Eraser takes no colour or blend mode.
    func strokePath(erase: Bool, note: String) {
        guard let document, let doc = document.doc,
              let current = currentPathStep(selectedOnly: true), !current.shape.isEmpty
        else {
            NSSound.beep()
            return
        }
        guard admitsPathPaint(document) else { return }
        let store = ToolOptionsStore.shared
        let brush = erase ? store.eraser : store.brush
        var arguments = current.arguments
        arguments["tool"] = erase ? "eraser" : "brush"
        arguments["layer"] = ActionArgs.activeLayer
        arguments["target"] = paintTarget.agentName(in: doc)
        arguments["size"] = ActionArgs.number(brush.size)
        arguments["hardness"] = ActionArgs.number(brush.hardness)
        arguments["flow"] = ActionArgs.number(max(brush.flow, 1))
        arguments["spacing"] = ActionArgs.number(brush.spacing)
        arguments["angle"] = ActionArgs.number(brush.angle)
        arguments["roundness"] = ActionArgs.number(max(brush.roundness, 1))
        arguments["opacity"] = ActionArgs.number(min(max(brush.opacity, 0), 100) / 100)
        if erase {
            runPathStep("stroke_path", arguments, undoName: "Stroke Path", note: note)
            return
        }
        if doc.isFloat, paintTarget == .layer,
           let linear = ExtendedRangeColor.aboveWhite(paintColor, in: doc) {
            // `rgba32` replaces `color` and takes no `color_space`.
            arguments["rgba32"] = linear
        } else {
            arguments.merge(colorArguments(paintColor)) { _, new in new }
        }
        guard cmykPathInk(
            &arguments, color: paintColor, stored: store.sharedState.foregroundInk,
            document: document)
        else { return }
        // A mask, a colour plane and a channel are coverage: `brush_stroke`
        // refuses a blend mode there, as a recorded stroke omits it.
        // A Brush set to Behind or Clear strokes a path as Normal: Stroke Path
        // keeps the layer modes (`PaintOnlyBlend`).
        if !paintTarget.isCoverage {
            let mode = Self.blendMode(fromStored: brush.blendIndex)
            arguments["blend_mode"] = DrBlendMode.displayName(
                for: DrBlendMode.isPaintOnly(mode) ? DR_BLEND_NORMAL : mode)
        }
        runPathStep("stroke_path", arguments, undoName: "Stroke Path", note: note)
    }

    // MARK: - Validation

    /// Enablement for this file's items and `+VectorMasks.swift`'s; nil for
    /// anybody else's. One early-out in `validateUserInterfaceItem`.
    func validatePathsItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        guard let document, document.doc != nil else { return nil }
        let drawn = { [weak self] in self?.currentPathStep().map { !$0.shape.isEmpty } ?? false }
        switch item.action {
        case #selector(makeSelectionFromPath(_:)):
            return !document.quickMaskActive && drawn()
        case #selector(fillCurrentPath(_:)):
            return !document.quickMaskActive && drawn()
        case #selector(strokeCurrentPath(_:)):
            return !document.quickMaskActive && drawn()
        case #selector(makeWorkPath(_:)):
            return !document.quickMaskActive && canvas.selection != nil
        case #selector(hideCurrentPath(_:)):
            return document.currentPath != nil
        case #selector(duplicateCurrentPath(_:)):
            return currentListPath() != nil
        case #selector(toggleClippingPath(_:)):
            let entry = currentListPath().map { $0.set.entries[$0.index] }
            (item as? NSMenuItem)?.state = entry?.clipping != nil ? .on : .off
            return entry?.kind == .saved
        case #selector(editClippingPathFlatness(_:)):
            return currentListPath().map { $0.set.entries[$0.index].clipping != nil } ?? false
        case #selector(deleteCurrentPath(_:)):
            if case .shapeOutline? = document.currentPath { return false }
            return currentPathStep() != nil
        default:
            return validatePathCommandItem(item) ?? validateVectorMaskItem(item)
                ?? validatePathSelectItem(item)
        }
    }
}
