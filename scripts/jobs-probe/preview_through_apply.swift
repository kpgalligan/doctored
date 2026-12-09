import AppKit

// "preview kept through apply": a preview sheet's Apply keeps the canvas preview up until the
// publication replaces it, so the canvas never drops back to the unedited document while the
// edit runs, and the preview is gone afterwards. Each row opens a sheet through the editor's
// own action (or the seam the editor calls), brings a preview up through the sheet's own
// controls and presses its own Apply, with a recorder on the canvas's preview hook that still
// calls the editor's closure. Two guards: an unchanged Levels layer edit clears the preview and
// publishes nothing, and a high-depth Levels on a layer mask (the scalar preview session)
// changed once and cancelled at once delivers no preview after Cancel. "adjustment layer row at
// dismiss": a new adjustment layer publishes while its sheet is still attached, and when the
// sheet ends the Layers panel already lists the new layer as its selected row. Private controls
// are read by reflection, so the file names no product API made for it.

/// A case's failed checks, collected so one run names every one of them.
private final class KeptFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// `owner`'s stored property `label`, through the superclass chain, an Optional unwrapped.
private func keptMember(_ owner: Any, _ label: String) -> Any? {
    var mirror: Mirror? = Mirror(reflecting: owner)
    while let current = mirror {
        if let value = current.children.first(where: { $0.label == label })?.value {
            let inner = Mirror(reflecting: value)
            return inner.displayStyle == .optional ? inner.children.first?.value : value
        }
        mirror = current.superclassMirror
    }
    return nil
}

/// Presents `sheet` (or, when it is nil, the newest presented `T` that `open` brought up) and
/// answers it once its window shows.
private func keptOpen<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                           _ row: String, _ open: () -> Void) throws -> T {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open()
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(row): no \(T.self)") }
    return sheet
}

/// Sends `control`'s action after `change` sets its value.
private func keptSet<C: NSControl>(_ control: C?, _ what: String, _ change: (C) -> Void) throws {
    guard let control else { throw ProbeFailure(description: "\(what): the control is missing") }
    change(control)
    try uiSend(control, what)
}

/// The slider right of the label `label` on its row.
private func keptSlider(labeled label: String, in root: NSView) -> NSSlider? {
    let sliders = uiViews(root, as: NSSlider.self).filter { !$0.isHiddenOrHasHiddenAncestor }
        .map { ($0, $0.convert($0.bounds, to: nil)) }
    for field in uiViews(root, as: NSTextField.self) where !field.isEditable
        && field.stringValue == label && !field.isHiddenOrHasHiddenAncestor {
        let row = field.convert(field.bounds, to: nil)
        let onRow = sliders.filter {
            abs($0.1.midY - row.midY) <= max(row.height, $0.1.height) / 2
                && $0.1.minX >= row.maxX - 1
        }
        if let nearest = onRow.min(by: { $0.1.minX < $1.1.minX }) { return nearest.0 }
    }
    return nil
}

/// Waits for a preview, then presses Apply with the recorder up: no nil preview while the
/// document still holds its pre-Apply handle, a publication, and no preview afterwards.
private func keptApply(_ row: String, _ document: ImageDocument, _ controller: EditorViewController,
                       _ sheet: NSViewController, _ findings: KeptFindings) throws {
    let canvas = controller.canvas
    try pumpUntil({ canvas.previewImage != nil }, seconds: 60)
    // Let a render already queued land first, so the press meets a settled preview.
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    try require(canvas.previewImage != nil, "\(row): the preview is up before Apply")
    let before = document.doc
    var early = 0
    let previous = canvas.onPreviewImageChange
    canvas.onPreviewImageChange = { image in
        previous?(image)
        if image == nil, document.doc === before { early += 1 }
    }
    defer { canvas.onPreviewImageChange = previous }
    guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(row): no Apply button")
    }
    try uiSend(apply, "\(row) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 60)
    findings.check(early == 0, "\(row): \(early) nil preview(s) while the document still held "
                   + "its pre-Apply handle")
    findings.check(document.doc !== before, "\(row): Apply published nothing")
    findings.check(canvas.previewImage == nil, "\(row): a preview is left up after Apply")
}

/// One row: a fresh document at `depth`, the sheet `open` brings up, `adjust` on its controls,
/// then `keptApply`.
private func keptRow<T: NSViewController>(
    _ row: String, depth: Int, _ type: T.Type, _ findings: KeptFindings,
    prepare: (ImageDocument, EditorViewController) throws -> Void = { _, _ in },
    open: (ImageDocument, EditorViewController) -> Void,
    adjust: (T) throws -> Void = { _ in }
) throws {
    let document = depth == 8
        ? try fixture(width: 160, height: 120) : try precisionFixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    try prepare(document, controller)
    let sheet = try keptOpen(controller, type, row) { open(document, controller) }
    try adjust(sheet)
    try keptApply(row, document, controller, sheet, findings)
}

private func keptMenuItem(_ op: AdjustmentLayerOp) throws -> NSMenuItem {
    guard let index = AdjustmentMenuOrder.newOps.firstIndex(of: op) else {
        throw ProbeFailure(description: "no menu tag for \(op.displayName)")
    }
    let item = NSMenuItem(title: op.displayName, action: nil, keyEquivalent: "")
    item.tag = index
    return item
}

func verifyPreviewKeptThroughApply() throws {
    let tag = "[preview kept through apply]"
    let findings = KeptFindings(tag)
    let rows: [(String, () throws -> Void)] = [
        ("Levels 8-bit", {
            try keptRow("Levels 8-bit", depth: 8, LevelsAdjustmentEditor.self, findings,
                        open: { $1.showLevels(nil) }) { sheet in
                try keptSet(try uiControl(sheet.view, id: "levels-black", as: NSSlider.self),
                            "Levels black") { $0.doubleValue = 40 }
            }
        }),
        ("Curves 8-bit", {
            try keptRow("Curves 8-bit", depth: 8, CurvesAdjustmentSheetController.self, findings,
                        open: { $1.showCurves(nil) }) { sheet in
                guard let curve = uiViews(sheet.view, as: CurveEditorView.self).first else {
                    throw ProbeFailure(description: "Curves 8-bit: no curve")
                }
                let points = [CurvePoint(x: 0, y: 0), CurvePoint(x: 128, y: 180),
                              CurvePoint(x: 255, y: 255)]
                curve.points = points
                curve.onPointsChanged?(points)
            }
        }),
        ("New Posterize layer 8-bit", {
            try keptRow("New Posterize layer 8-bit", depth: 8, NSViewController.self, findings,
                        open: { document, controller in
                guard let sheet = AdjustmentLayerSheetController.make(
                    op: .posterize, document: document, canvas: controller.canvas,
                    mode: .create(selection: nil)) else { return }
                controller.presentAsSheet(sheet)
            }) { sheet in
                try require(sheet is AdjustmentLayerSheetController,
                            "New Posterize layer 8-bit: the slider sheet")
                try keptSet(uiViews(sheet.view, as: NSSlider.self).first,
                            "Posterize levels") { $0.doubleValue = 6 }
            }
        }),
        ("New Hue/Saturation layer 16-bit", {
            let item = try keptMenuItem(.hueSaturation)
            try keptRow("New Hue/Saturation layer 16-bit", depth: 16, HueSaturationSheet.self,
                        findings, open: { $1.newAdjustmentLayerOp(item) }) { sheet in
                try keptSet(keptSlider(labeled: "Hue:", in: sheet.view), "Hue") {
                    $0.doubleValue = 40
                }
            }
        }),
        ("Gaussian Blur 16-bit", {
            try keptRow("Gaussian Blur 16-bit", depth: 16, SliderSheetController.self, findings,
                        open: { $1.showBlur(nil) }) { sheet in
                try keptSet(uiViews(sheet.view, as: NSSlider.self).first, "Gaussian Blur radius") {
                    $0.doubleValue = 3
                }
            }
        }),
        ("Apply Image 8-bit", {
            try keptRow("Apply Image 8-bit", depth: 8, ApplyImageSheetController.self, findings,
                        open: { $1.applyImageSheet(nil) }) { sheet in
                try keptSet(keptMember(sheet, "invertCheckbox") as? NSButton, "Apply Image Invert") {
                    $0.state = .on
                }
            }
        }),
        ("Calculations new channel 8-bit", {
            try keptRow("Calculations new channel 8-bit", depth: 8,
                        CalculationsSheetController.self, findings,
                        open: { $1.calculationsSheet(nil) }) { sheet in
                guard let result = keptMember(sheet, "resultPopup") as? NSPopUpButton,
                      result.indexOfSelectedItem == 0 else {
                    throw ProbeFailure(description: "Calculations: the result is not New Channel")
                }
            }
        }),
        ("Convert to Profile 8-bit", {
            try keptRow("Convert to Profile 8-bit", depth: 8, ConvertProfileSheetController.self,
                        findings, open: { $1.convertToProfile(nil) }) { sheet in
                guard let p3 = WorkingSpace.allCases.firstIndex(of: .displayP3) else {
                    throw ProbeFailure(description: "Convert to Profile: no Display P3")
                }
                try keptSet(keptMember(sheet, "profilePopup") as? NSPopUpButton,
                            "Convert destination") { _ = $0.selectItem(withTag: p3) }
                try pumpUntil({ !BackgroundWork.isWaiting && !BackgroundWork.occupied },
                              seconds: 20)
            }
        }),
        ("Evaluation 8-bit", {
            try keptRow("Evaluation 8-bit", depth: 8, EvaluationSheetController.self, findings,
                        open: { $1.showEvaluation(nil) }) { sheet in
                guard let popup = keptMember(sheet, "policyPopup") as? NSPopUpButton,
                      let item = popup.itemArray.first(where: {
                          $0.representedObject as? String == EvaluationPolicy.linearLight.rawValue
                      }) else {
                    throw ProbeFailure(description: "Evaluation: no Linear Light item")
                }
                try keptSet(popup, "Evaluation policy") { $0.select(item) }
            }
        }),
        ("Layer Style 8-bit", {
            try keptRow("Layer Style 8-bit", depth: 8, LayerStyleSheetController.self, findings,
                        open: { $1.editLayerStyle(0, initial: .colorOverlay) })
        }),
    ]
    for (name, row) in rows {
        do { try row() } catch { findings.check(false, "\(name): \(error)") }
    }

    // Guard: an unchanged Levels layer edit clears the preview and publishes nothing.
    do {
        let row = "unchanged Levels layer edit"
        let document = try fixture(width: 160, height: 120)
        defer { document.close() }
        let controller = try editor(document)
        let payload = AdjustmentLayerPayload(op: .levels, params: [:])
        guard let meta = payload.json() else { throw ProbeFailure(description: "\(row): meta") }
        withUndoGroup(document.undoManager) {
            document.applyEdit("Add Levels", record: .notACommand) {
                $0.addingAdjustmentLayer(active: 0, name: "Levels", meta: meta, selection: nil)
            }
        }
        document.undoManager?.removeAllActions()
        try require(document.doc?.layerIsAdjustment(1) == true, "\(row): the Levels layer")
        let sheet = try keptOpen(controller, LevelsAdjustmentEditor.self, row) {
            controller.presentAsSheet(LevelsAdjustmentEditor(
                document: document, canvas: controller.canvas,
                mode: .edit(layer: 1, original: payload)))
        }
        let black = try uiControl(sheet.view, id: "levels-black", as: NSSlider.self)
        try keptSet(black, "\(row) black 40") { $0.doubleValue = 40 }
        try pumpUntil({ controller.canvas.previewImage != nil }, seconds: 30)
        try keptSet(black, "\(row) black 0") { $0.doubleValue = 0 }
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        try pumpUntil({ controller.canvas.previewImage != nil }, seconds: 30)
        let before = document.doc
        guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
            throw ProbeFailure(description: "\(row): no Apply button")
        }
        try uiSend(apply, "\(row) Apply")
        try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied },
                      seconds: 30)
        findings.check(document.doc === before, "\(row): Apply published a change")
        findings.check(controller.canvas.previewImage == nil, "\(row): the preview is left up")
    } catch { findings.check(false, "unchanged Levels layer edit: \(error)") }

    // Guard: the scalar session (a 16-bit layer mask target) delivers nothing after Cancel.
    do {
        let row = "16-bit mask Levels Cancel"
        let document = try precisionFixture(width: 160, height: 120)
        defer { document.close() }
        let controller = try editor(document)
        let canvas = controller.canvas
        _ = try agentOK("add_layer_mask", document, ["layer": 0])
        controller.setPaintTarget(.mask)
        try require(document.planeEditTarget == .mask, "\(row): the panel targets the mask")
        let sheet = try keptOpen(controller, LevelsAdjustmentEditor.self, row) {
            controller.showLevels(nil)
        }
        let black = try uiControl(sheet.view, id: "levels-black", as: NSSlider.self)
        try keptSet(black, "\(row) black 40") { $0.doubleValue = 40 }
        try pumpUntil({ canvas.previewImage != nil }, seconds: 30)
        var cancelled = false
        var late = 0
        let previous = canvas.onPreviewImageChange
        canvas.onPreviewImageChange = { image in
            previous?(image)
            if cancelled, image != nil { late += 1 }
        }
        defer { canvas.onPreviewImageChange = previous }
        try keptSet(black, "\(row) black 80") { $0.doubleValue = 80 }
        guard let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
            throw ProbeFailure(description: "\(row): no Cancel button")
        }
        try uiSend(cancel, "\(row) Cancel")
        cancelled = true
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        findings.check(canvas.previewImage == nil, "\(row): a preview is up after Cancel")
        findings.check(late == 0, "\(row): \(late) preview(s) delivered after Cancel")
    } catch { findings.check(false, "16-bit mask Levels Cancel: \(error)") }

    try findings.finish()
    print("PASS: preview kept through apply — Levels, Curves, a new Posterize layer, a 16-bit "
        + "new Hue/Saturation layer, 16-bit Gaussian Blur, Apply Image, Calculations, Convert "
        + "to Profile, Evaluation and Layer Style keep the preview until the publication and "
        + "leave none; an unchanged Levels edit clears it and publishes nothing; a 16-bit mask "
        + "Levels cancelled at once delivers nothing after Cancel")
}

/// One "adjustment layer row at dismiss" row: a fresh 160 × 120 document at `depth`, the
/// new-layer sheet `open` brings up, then `keptApply` with two recorders: at the publication's
/// non-live image notification the sheet's window must still be the editor window's attached
/// sheet, and when that sheet ends the Layers panel must list the new layer (index 1, above the
/// fixture's one layer) as its selected row.
private func keptRowAtDismiss(_ row: String, depth: Int, _ findings: KeptFindings,
                              open: (EditorViewController) -> Void) throws {
    let document = depth == 8
        ? try fixture(width: 160, height: 120) : try precisionFixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    guard let window = controller.view.window else {
        throw ProbeFailure(description: "\(row): no editor window")
    }
    let sheet = try keptOpen(controller, NSViewController.self, row) { open(controller) }
    let sheetWindow = sheet.view.window
    let before = document.doc
    var attachedAtPublication: Bool?
    var rowAtEnd: String?
    let center = NotificationCenter.default
    let published = center.addObserver(forName: .imageDocumentImageDidChange, object: document,
                                       queue: nil) { note in
        guard attachedAtPublication == nil, document.doc !== before,
              (note.userInfo?["isLive"] as? Bool) != true else { return }
        attachedAtPublication = sheetWindow != nil && window.attachedSheet === sheetWindow
    }
    let ended = center.addObserver(forName: NSWindow.didEndSheetNotification, object: window,
                                   queue: nil) { _ in
        guard rowAtEnd == nil else { return }
        let rows = controller.layersPanel?.rows ?? []
        rowAtEnd = rows.map { "\($0.index)\($0.isAdjustment ? "a" : "")\($0.isSelected ? "*" : "")" }
            .joined(separator: " ")
    }
    defer {
        center.removeObserver(published)
        center.removeObserver(ended)
    }
    try keptApply(row, document, controller, sheet, findings)
    findings.check(attachedAtPublication == true, "\(row): the sheet was "
                   + (attachedAtPublication == nil ? "never seen at a publication"
                      : "no longer attached when the publication was announced"))
    let selectedNew = rowAtEnd.map { $0.split(separator: " ").contains("1a*") } == true
    findings.check(selectedNew, "\(row): when the sheet ended the Layers panel rows were "
                   + (rowAtEnd.map { "[\($0)]" } ?? "never read") + ", not the new layer 1 selected")
}

/// "adjustment layer row at dismiss": Apply on a new adjustment layer publishes while its sheet is
/// still attached, so the Layers panel lists the new layer, selected, when the sheet ends.
func verifyAdjustmentLayerRowAtDismiss() throws {
    let tag = "[adjustment layer row at dismiss]"
    let findings = KeptFindings(tag)
    let rows: [(String, Int, (EditorViewController) throws -> Void)] = [
        ("New Channel Mixer layer 8-bit", 8,
         { $0.newAdjustmentLayerOp(try keptMenuItem(.channelMixer)) }),
        ("New Levels layer 8-bit", 8, { $0.newAdjustmentLayerLevels(nil) }),
        ("New Curves layer 8-bit", 8, { $0.newAdjustmentLayerCurves(nil) }),
        ("New Posterize layer 8-bit", 8, { $0.newAdjustmentLayerPosterize(nil) }),
        ("New Hue/Saturation layer 16-bit", 16,
         { $0.newAdjustmentLayerOp(try keptMenuItem(.hueSaturation)) }),
    ]
    for (name, depth, open) in rows {
        do {
            var openError: Error?
            try keptRowAtDismiss(name, depth: depth, findings) { controller in
                do { try open(controller) } catch { openError = error }
            }
            if let openError { throw openError }
        } catch { findings.check(false, "\(name): \(error)") }
    }
    try findings.finish()
    print("PASS: adjustment layer row at dismiss — a new Channel Mixer, Levels, Curves and "
        + "Posterize layer at 8 bits and a new Hue/Saturation layer at 16 bits publish with the "
        + "sheet still attached, and the Layers panel lists the new layer selected when the sheet "
        + "ends; each keeps its preview through Apply and leaves none")
}
