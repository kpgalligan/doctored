import AppKit

// The numeric sheet holds original Double nodes, resets only on dimension changes, and refuses
// stale document/target/selection. Apply asks the core first (`PersistedWarpWork.check`, then
// `plan`), so a refusal shows in the open sheet with every typed value kept.

/// Layer ▸ Warp… numeric editor. The full binary64 lattice is local until Apply; the canvas draws
/// it while the sheet is up (`WarpLatticeOverlay`).
/// At 32-bit float and in a CMYK, Grayscale, Lab Color or Indexed Color document (`appliedAtOnce`)
/// a warp is applied to the pixels at once and keeps no re-editable field, so Remove and
/// Bake are disabled and each Apply warps the current pixels again.
final class PersistedWarpSheetController: NSViewController, NSTextFieldDelegate {
    private weak var editor: EditorViewController?
    private weak var document: ImageDocument?
    private let source: RasterDocument
    private let revision: UInt64
    private let state: EditingState?
    private let layer: Int
    private let layerID: UInt64
    private var target: PersistedWarpTarget
    private var field: PersistedWarpField
    private var selectedNode = 0
    /// From the sheet's appearing until it is dismissed: a field may end its editing after that.
    private var drawsLattice = false
    /// Float's, CMYK's, Grayscale's, Lab's and Indexed's rule: the warp is applied at once, with no
    /// field.
    private var appliedAtOnce: Bool {
        source.isFloat || source.isCmyk || source.isGray || source.isLab || source.isIndexed
    }

    /// What the note says until something is refused or cleared.
    private var standingNote: String {
        "Move X and Move Y shift the chosen node, in canvas pixels. " + (appliedAtOnce
            ? "Each Apply bends the current pixels again; use Edit ▸ Undo to adjust or remove it."
            : "Changing Columns or Rows clears the moved nodes.")
    }

    private let targetPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let columnsPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let rowsPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let nodePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let filterPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let dx = NSTextField(string: "0")
    private let dy = NSTextField(string: "0")
    private let note = NSTextField(labelWithString: "")

    init?(editor: EditorViewController) {
        guard let document = editor.document, let source = document.doc,
              let info = source.layerInfo(document.activeLayerIndex),
              let warp = try? source.warpInfo(document.activeLayerIndex) else { return nil }
        self.editor = editor
        self.document = document
        self.source = source
        self.revision = document.revision
        self.state = document.captureEditingState()
        self.layer = document.activeLayerIndex
        self.layerID = info.id
        if let stored = warp["field"] as? [String: Any],
           let target = (stored["target"] as? String).flatMap(PersistedWarpTarget.init(rawValue:)),
           let filter = (stored["filter"] as? String).flatMap(PersistedWarpFilter.init(rawValue:)),
           let columns = stored["columns"] as? Int,
           let rows = stored["rows"] as? Int,
           let values = stored["displacements"] as? [[NSNumber]] {
            self.target = target
            self.field = PersistedWarpField(columns: columns, rows: rows,
                displacements: values.map { $0.map { $0.doubleValue } }, filter: filter)
        } else {
            self.target = .pixels
            self.field = .identity()
        }
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("PersistedWarpSheetController does not support NSCoder")
    }

    override func loadView() {
        for (popup, titles, id) in [
            (targetPopup, ["Pixels", "Mask"], "warp-target"),
            (filterPopup, ["Bilinear", "Bicubic"], "warp-filter")
        ] {
            titles.forEach { popup.addItem(withTitle: $0) }
            popup.setAccessibilityIdentifier(id)
        }
        targetPopup.selectItem(at: target == .pixels ? 0 : 1)
        filterPopup.selectItem(at: field.filter == .bilinear ? 0 : 1)
        targetPopup.target = self; targetPopup.action = #selector(targetChanged(_:))
        filterPopup.target = self; filterPopup.action = #selector(filterChanged(_:))
        for n in 2...16 {
            columnsPopup.addItem(withTitle: String(n))
            rowsPopup.addItem(withTitle: String(n))
        }
        columnsPopup.setAccessibilityIdentifier("warp-columns")
        rowsPopup.setAccessibilityIdentifier("warp-rows")
        columnsPopup.selectItem(at: field.columns - 2)
        rowsPopup.selectItem(at: field.rows - 2)
        columnsPopup.target = self; columnsPopup.action = #selector(dimensionsChanged(_:))
        rowsPopup.target = self; rowsPopup.action = #selector(dimensionsChanged(_:))
        nodePopup.setAccessibilityIdentifier("warp-node")
        nodePopup.target = self; nodePopup.action = #selector(nodeChanged(_:))
        rebuildNodePopup()
        for (text, id) in [(dx, "warp-dx"), (dy, "warp-dy")] {
            text.setAccessibilityIdentifier(id)
            text.delegate = self
            text.alignment = .right
            text.translatesAutoresizingMaskIntoConstraints = false
            text.widthAnchor.constraint(equalToConstant: 96).isActive = true
        }
        showNode()
        note.font = DS.sans(11)
        note.textColor = .secondaryLabelColor
        note.lineBreakMode = .byWordWrapping
        note.maximumNumberOfLines = 3
        note.stringValue = standingNote
        let grid = NSGridView(views: [
            [fieldLabel("Target:"), targetPopup],
            [fieldLabel("Columns:"), columnsPopup],
            [fieldLabel("Rows:"), rowsPopup],
            [fieldLabel("Node:"), nodePopup],
            [fieldLabel("Move X:"), dx],
            [fieldLabel("Move Y:"), dy],
            [fieldLabel("Sampler:"), filterPopup]
        ])
        grid.rowSpacing = 8; grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        // The sheets' label column: with no field stretched across the sheet, an unset width would
        // take the slack and move the controls as the node's title changes.
        grid.column(at: 0).width = 106
        for text in [dx, dy] { grid.cell(for: text)?.xPlacement = .leading }
        let reset = NSButton(title: "Reset Nodes", target: self, action: #selector(resetClicked(_:)))
        reset.setAccessibilityIdentifier("warp-reset")
        let clear = NSButton(title: "Remove Warp", target: self, action: #selector(clearClicked(_:)))
        clear.setAccessibilityIdentifier("warp-clear")
        let bake = NSButton(title: "Bake Warp", target: self, action: #selector(bakeClicked(_:)))
        bake.setAccessibilityIdentifier("warp-bake")
        // A warp applied at once keeps no field, so there is nothing to remove or bake.
        clear.isEnabled = !appliedAtOnce
        bake.isEnabled = !appliedAtOnce
        let secondary = NSStackView(views: [reset, clear, bake])
        secondary.orientation = .horizontal; secondary.spacing = 10
        let content = NSStackView(views: [grid, secondary, note])
        content.orientation = .vertical; content.alignment = .leading; content.spacing = 12
        let cancel = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        cancel.setAccessibilityIdentifier("warp-cancel")
        let apply = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        apply.setAccessibilityIdentifier("warp-apply")
        let bend = "Bend the layer or its mask by moving the nodes of a grid. "
        let hint = source.isFloat
            ? bend + "In a 32-bit float document the bend goes into the pixels at once and cannot be reopened."
            : source.isCmyk
            ? bend + "In a CMYK document the bend goes into the ink at once and cannot be reopened."
            : source.isGray || source.isLab
            ? bend + "In a Grayscale or Lab Color document the bend goes into the pixels at once and cannot be reopened."
            : source.isIndexed
            // An Indexed Color layer holds no mask.
            ? "Bend the layer by moving the nodes of a grid. In an Indexed Color document the bend goes into the pixels at once and cannot be reopened."
            : bend + "The warp stays with the layer; reopen Layer ▸ Warp… to change or remove it."
        view = makeSheetView(title: "Warp", hint: hint,
            content: content, buttonRow: makeButtonRow(cancel: cancel, apply: apply,
                                                        leading: [sheetFootnote("one undo step")]))
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        drawsLattice = true
        refreshLattice()
    }

    override func viewWillDisappear() {
        super.viewWillDisappear()
        hideLattice()
    }

    private func hideLattice() {
        drawsLattice = false
        editor?.canvas.warpLatticeOverlay = nil
    }

    /// Dismisses the sheet with its lattice gone first: `viewWillDisappear` may come only after the
    /// work an Apply starts.
    private func close() {
        hideLattice()
        dismiss(self)
    }

    /// Lists the field's nodes and chooses the first moved one, or the first.
    private func rebuildNodePopup() {
        nodePopup.removeAllItems()
        for node in field.displacements.indices { nodePopup.addItem(withTitle: nodeTitle(node)) }
        selectedNode = field.displacements.indices.first(where: isMoved) ?? 0
        nodePopup.selectItem(at: selectedNode)
    }

    private func isMoved(_ node: Int) -> Bool { field.displacements[node].contains { $0 != 0 } }

    private func nodeTitle(_ node: Int) -> String {
        "Row \(node / field.columns + 1), Column \(node % field.columns + 1)"
            + (isMoved(node) ? " (moved)" : "")
    }

    private func retitleNodes() {
        for (node, item) in nodePopup.itemArray.enumerated() where field.displacements.indices.contains(node) {
            item.title = nodeTitle(node)
        }
        nodePopup.synchronizeTitleAndSelectedItem()
    }

    private func selectNode(_ node: Int) {
        selectedNode = node
        nodePopup.selectItem(at: node)
        showNode()
    }

    /// The edit the sheet's values ask for, with its preflight and its plan.
    private func work(_ request: PersistedWarpRequest) -> PersistedWarpWork {
        PersistedWarpWork(source: source, request: request, indexedBackground: editor?.backgroundColor)
    }

    /// Draws the field's lattice over the canvas, as the core places its nodes; nothing when the
    /// target has no plane to warp.
    private func refreshLattice() {
        guard drawsLattice else { return }
        let check = work(.set(layer: layer, target: target, field: field)).check()
        editor?.canvas.warpLatticeOverlay = check.map {
            WarpLatticeOverlay(columns: field.columns, rows: field.rows, nodes: $0.nodes,
                               moved: field.displacements.indices.map(isMoved), selected: selectedNode)
        }
    }

    private func showNode() {
        guard field.displacements.indices.contains(selectedNode) else { return }
        dx.stringValue = String(field.displacements[selectedNode][0])
        dy.stringValue = String(field.displacements[selectedNode][1])
    }

    @discardableResult
    private func saveNode() -> Bool {
        guard let x = Double(dx.stringValue), let y = Double(dy.stringValue),
              x.isFinite, y.isFinite, abs(x) <= 30_000, abs(y) <= 30_000 else {
            note.stringValue = "Move X and Move Y must each be a number from -30000 to 30000."
            NSSound.beep()
            return false
        }
        field.displacements[selectedNode] = [x, y]
        retitleNodes()
        return true
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        if saveNode() { refreshLattice() }
    }

    @objc private func nodeChanged(_ sender: Any?) {
        let chosen = nodePopup.indexOfSelectedItem
        guard saveNode() else { nodePopup.selectItem(at: selectedNode); return }
        selectNode(chosen)
        refreshLattice()
    }
    @objc private func dimensionsChanged(_ sender: Any?) {
        guard saveNode() else {
            columnsPopup.selectItem(at: field.columns - 2)
            rowsPopup.selectItem(at: field.rows - 2)
            return
        }
        field = .identity(columns: columnsPopup.indexOfSelectedItem + 2,
                          rows: rowsPopup.indexOfSelectedItem + 2, filter: field.filter)
        rebuildNodePopup(); showNode()
        note.stringValue = "Changing Columns or Rows cleared the moved nodes."
        refreshLattice()
    }
    @objc private func targetChanged(_ sender: Any?) {
        target = targetPopup.indexOfSelectedItem == 0 ? .pixels : .mask
        refreshLattice()
    }
    @objc private func filterChanged(_ sender: Any?) {
        field.filter = filterPopup.indexOfSelectedItem == 0 ? .bilinear : .bicubic
    }
    @objc private func resetClicked(_ sender: Any?) {
        field = .identity(columns: field.columns, rows: field.rows, filter: field.filter)
        retitleNodes(); showNode()
        note.stringValue = standingNote
        refreshLattice()
    }
    @objc private func applyClicked(_ sender: Any?) {
        guard saveNode() else { return }
        // Where a warp is applied at once an identity Apply has no stored
        // field to remove, so it would change nothing and close silently; say
        // so and stay open.
        if appliedAtOnce && field.isIdentity {
            refuse("This warp is already in the pixels, and moving no node changes nothing. Use Edit ▸ Undo to remove it.")
            return
        }
        let request = PersistedWarpRequest.set(layer: layer, target: target, field: field)
        // The plan refuses the same field, but names neither the node nor how far it may go.
        if let fault = work(request).check(preferredNode: selectedNode)?.fault {
            selectNode(fault.node ?? fault.cellRow * field.columns + fault.cellColumn)
            refreshLattice()
            refuse(fault.sheetMessage(columns: field.columns))
            return
        }
        commit(request)
    }

    /// Says why nothing was applied and leaves the sheet open with its values.
    private func refuse(_ reason: String) {
        note.stringValue = reason
        NSSound.beep()
    }

    @objc private func clearClicked(_ sender: Any?) { commit(.clear(layer: layer)) }
    @objc private func bakeClicked(_ sender: Any?) { commit(.bake(layer: layer)) }
    @objc private func cancelClicked(_ sender: Any?) { close() }

    private func commit(_ request: PersistedWarpRequest) {
        guard let document, document.doc === source, document.revision == revision,
              document.isCurrentEditingState(state),
              source.layerInfo(layer)?.id == layerID else {
            document?.presentError(DoctoredCoreError(message: "The warp sheet's document, target or selection changed. Reopen it."))
            return
        }
        do { _ = try work(request).plan() } catch {
            refuse(error.localizedDescription)
            return
        }
        close()
        editor?.commitPersistedWarp(request, source: source)
    }
}
