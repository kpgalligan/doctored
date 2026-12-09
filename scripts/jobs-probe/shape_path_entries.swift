import AppKit

// Every door back into a shape layer, the shape bar's labelled stroke pop-ups, Select ▸ Make
// Selection from Path… and View ▸ Hide Path, and Select ▸ Quick Mask Mode's Q
// (LayerSourceEditor.swift, EditorViewController+ShapeReopen.swift, LayerCellView.swift, the row
// menu in LayersPanelViewController+Rows.swift, the menu builders), run off screen. The reopen rule
// is reached only through its doors and every new selector is named by string, so the file
// compiles on the code before them with only the cell's `thumbnailWell` and `kindBadge` added:
//
// "shape reopen entries": at RGB 8, RGB 16 and Grayscale 8 (160 × 120, magnification 1), over
//   shape A, a text layer, a fill, a plain layer and shape B: (a) a clickCount-2 press on each
//   thumbnail opens the shape's session, a text session, the fill's sheet, and nothing on the plain
//   layer; the shape thumbnails badge □ and the fill ■, their tooltips naming the double-click;
//   (b) the row menu holds Edit Shape on the shape rows only, and a right-click on A while A and B
//   are selected with B primary (and while A and the plain layer are, the plain layer primary)
//   keeps the selection and opens A from its Edit Shape; (c) the Layer menu's Edit Shape validates
//   with a shape active and not with the plain layer active, and opens the shape; (e) that
//   session, widened from its R handle, commits a wider payload; (d) with Rectangle current and
//   B active, a double-click at B's box centre opens B with the layer count unchanged, one well
//   outside opens nothing, and a click-drag inside adds one layer. Then across every colour mode
//   row, Edit Shape validates exactly where `add_shape_layer` succeeds.
// "shape bar labels": the Rectangle bar labels its pop-ups CORNERS, DASH and ALIGN, the dash reads
//   Solid at the default with raw value "none" kept, and the Fill and Stroke swatches keep their
//   own "Color" tooltip.
// "path menu entries": Make Selection from Path… directly follows Make Work Path… in Select, and
//   View holds Hide Path; in every colour mode row, with the work path current both validate,
//   Hide Path leaves no current path, no Paths row selected and no Pen target, and then neither
//   validates.
// "quick mask key hint": Select ▸ Quick Mask Mode keeps its title and no key equivalent, badges Q
//   and carries the hint as its tooltip, as the selection bar's Quick Mask checkbox does; Q stays
//   a key no tool may take.

/// The hint sentence, written out rather than read from the product.
private let speQuickMaskHint = "Press Q on the canvas to turn Quick Mask Mode on or off."

private let speEditShape = NSSelectorFromString("editShape:")
private let speHidePath = NSSelectorFromString("hideCurrentPath:")
private let speMakeSelection = NSSelectorFromString("makeSelectionFromPath:")

/// A mouse event at `point` in `view`'s coordinates, `clicks` deep.
private func speEvent(_ view: NSView, _ type: NSEvent.EventType, _ point: CGPoint, clicks: Int,
                      _ flags: NSEvent.ModifierFlags = []) throws -> NSEvent {
    guard let event = NSEvent.mouseEvent(
        with: type, location: view.convert(point, to: nil), modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: view.window?.windowNumber ?? 0,
        context: nil, eventNumber: 1, clickCount: clicks, pressure: 1) else {
        throw ProbeFailure(description: "no \(type) event at \(point)")
    }
    return event
}

/// Sends `action` to the editor from `sender`, as a menu item does; false, and nothing sent,
/// when the editor has no such action (the code before this batch), where a send would raise.
@discardableResult
private func speSend(_ action: Selector, _ controller: EditorViewController, from sender: Any?) -> Bool {
    guard controller.responds(to: action) else { return false }
    return NSApp.sendAction(action, to: controller, from: sender)
}

/// A sheet presented on `controller` and still on screen, of type `T`.
private func speShownSheet<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type) -> T? {
    (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
        .last { $0.view.window?.isVisible == true }
}

/// Ends whatever a door opened: a shape or text session, and every sheet still showing.
private func speSettle(_ controller: EditorViewController) throws {
    controller.cancelShapeEditSession()
    if controller.canvas.hasActiveTextSession { controller.canvas.cancelTextSession() }
    for sheet in controller.presentedViewControllers ?? [] where sheet.view.window?.isVisible == true {
        if let cancel = buttons(sheet.view).first(where: { $0.keyEquivalent == "\u{1b}" }) {
            cancel.performClick(nil)
        } else {
            sheet.dismiss(nil)
        }
    }
    try pumpUntil({
        speShownSheet(controller, NSViewController.self) == nil && !BackgroundWork.occupied
    }, seconds: 20)
}

/// The built main menu's submenu titled `title`.
private func speMenu(_ main: NSMenu, _ title: String) throws -> NSMenu {
    guard let menu = main.items.first(where: { $0.title == title })?.submenu else {
        throw ProbeFailure(description: "no \(title) menu")
    }
    return menu
}

/// Layer `layer`'s cell, the panel reloaded first.
private func speCell(_ controller: EditorViewController, layer: Int) throws -> LayerCellView {
    let panel: LayersPanelViewController = controller.layersPanel
    panel.reload()
    guard let row = panel.row(forLayerIndex: layer),
          let cell = panel.tableView.view(atColumn: 0, row: row, makeIfNecessary: true) as? LayerCellView
    else {
        throw ProbeFailure(description: "no Layers row for layer \(layer)")
    }
    return cell
}

/// The row menu a right-click on layer `layer`'s row builds: `clickedRow` answers that row while
/// the panel fills the menu (`history-probe/recovery_window.swift`'s swap).
private func speRowMenu(_ controller: EditorViewController, layer: Int) throws -> NSMenu {
    let panel: LayersPanelViewController = controller.layersPanel
    panel.reload()
    guard let row = panel.row(forLayerIndex: layer) else {
        throw ProbeFailure(description: "no Layers row for layer \(layer)")
    }
    guard let clicked = class_getInstanceMethod(NSTableView.self, #selector(getter: NSTableView.clickedRow))
    else {
        throw ProbeFailure(description: "NSTableView.clickedRow unavailable")
    }
    let answer: @convention(block) (AnyObject) -> Int = { _ in row }
    let replacement = imp_implementationWithBlock(answer)
    let original = method_setImplementation(clicked, replacement)
    defer {
        method_setImplementation(clicked, original)
        imp_removeBlock(replacement)
    }
    let menu = NSMenu()
    panel.menuNeedsUpdate(menu)
    return menu
}

/// The document of row `name` at 160 × 120: RGB 8, RGB 16, or a colour-mode row's steps.
private func speOpen(_ name: String) throws -> (ImageDocument, EditorViewController) {
    if name == "RGB 16" {
        let document = try precisionFixture(width: 160, height: 120)
        return (document, try editor(document))
    }
    let document = try fixture(width: 160, height: 120)
    do {
        let controller = try editor(document)
        if name != "RGB 8" {
            guard let row = colourModeRows().first(where: { $0.name == name }) else {
                throw ProbeFailure(description: "no colour-mode row \(name)")
            }
            for (tool, arguments) in row.steps { _ = try agentOK(tool, document, arguments) }
            guard let doc = document.doc, row.landed(doc) else {
                throw ProbeFailure(description: "\(name): the conversion did not land")
            }
        }
        return (document, controller)
    } catch {
        document.close()
        throw error
    }
}

// MARK: - "shape reopen entries"

func verifyShapeReopenEntries() throws {
    let tag = "[shape reopen entries]"
    let store = ToolOptionsStore.shared
    let (savedShape, savedText) = (store.shape, store.text)
    defer {
        store.shape = savedShape
        store.text = savedText
    }
    let main = AppDelegate().buildMainMenu()
    let layerMenu = try speMenu(main, "Layer")
    var wrong: [String] = []
    for name in ["RGB 8", "RGB 16", "Grayscale 8"] {
        do { wrong += try speReopenRow(name, layerMenu: layerMenu) } catch {
            wrong.append("\(name): \(error)")
        }
    }
    // Edit Shape validates exactly where a shape layer can be made.
    for row in colourModeRows() {
        do {
            let (document, controller, _) = try openColourModeRow(row, tag: tag)
            defer { document.close() }
            let reply = try agentCall("add_shape_layer", document, [
                "kind": "rect", "x": 8, "y": 8, "w": 20, "h": 14, "fill": "#3366CC",
            ])
            if !reply.isError, let layer = reply.result["layer"] as? Int {
                controller.setActiveLayer(layer)
            }
            let validates = uiValidates(controller, "editShape:")
            if validates == reply.isError {
                wrong.append("\(row.name): add_shape_layer \(reply.isError ? "refused" : "succeeded") "
                             + "but Edit Shape \(validates ? "validates" : "does not validate")")
            }
        } catch {
            wrong.append("\(row.name): \(error)")
        }
    }
    try require(wrong.isEmpty, "\(tag) \(wrong.joined(separator: "; "))")
    print("PASS: \(tag) at RGB 8, RGB 16 and Grayscale 8 a shape reopens from its thumbnail, its row "
          + "menu (the clicked row under a multi-selection), the Layer menu and a Rectangle "
          + "double-click on its box, a text layer and a fill from their thumbnails, a plain layer's "
          + "from none; a click-drag still adds a shape, and a widened session commits; Edit Shape "
          + "validates exactly where add_shape_layer succeeds")
}

/// One row of "shape reopen entries"; returns what was wrong.
private func speReopenRow(_ name: String, layerMenu: NSMenu) throws -> [String] {
    var wrong: [String] = []
    let (document, controller) = try speOpen(name)
    defer {
        try? speSettle(controller)
        document.close()
    }
    let canvas: ImageCanvasView = controller.canvas
    canvas.enclosingScrollView?.magnification = 1
    try require(canvas.magnification == 1, "\(name): the canvas is at 100 %: \(canvas.magnification)")
    func added(_ tool: String, _ arguments: [String: Any]) throws -> Int {
        let reply = try agentOK(tool, document, arguments)
        guard let layer = reply["layer"] as? Int else {
            throw ProbeFailure(description: "\(name): \(tool) gave no layer: \(reply)")
        }
        return layer
    }
    let a = try added("add_shape_layer", [
        "kind": "rect", "x": 10, "y": 10, "w": 40, "h": 30, "fill": "#3366CC", "stroke": "#000000",
        "stroke_width": 2,
    ])
    let text = try added("add_text_layer", ["text": "Ab", "x": 12, "y": 60])
    let fill = try added("add_fill_layer", ["kind": "solid", "color": "#336699"])
    let plain = try added("new_layer", ["name": "Plain"])
    let b = try added("add_shape_layer", [
        "kind": "rect", "x": 90, "y": 60, "w": 50, "h": 40, "fill": "#CC6633", "stroke": "#000000",
        "stroke_width": 2,
    ])
    guard let doc = document.doc, doc.shapePayload(a) != nil, doc.textPayload(text) != nil,
          doc.fillPayload(fill) != nil, doc.shapePayload(b) != nil else {
        throw ProbeFailure(description: "\(name): the five layers did not land as made")
    }

    // (a) Each thumbnail's double-click.
    for (layer, kind) in [(a, "shape"), (text, "text"), (fill, "fill"), (plain, "plain"), (b, "shape")] {
        try speSettle(controller)
        let cell = try speCell(controller, layer: layer)
        let badge = cell.kindBadge
        let tip = cell.thumbnailWell.toolTip ?? ""
        let well = cell.thumbnailWell
        well.mouseDown(with: try speEvent(well, .leftMouseDown, CGPoint(x: 2, y: 2), clicks: 2))
        switch kind {
        case "shape":
            if badge != "□" || !tip.contains("double-click") {
                wrong.append("\(name): shape \(layer)'s thumbnail badges \(badge ?? "nothing"), tip \"\(tip)\"")
            }
            if controller.shapeEditSession?.layer != layer {
                wrong.append("\(name): shape \(layer)'s thumbnail double-click opened "
                             + "\(String(describing: controller.shapeEditSession?.layer))")
            }
        case "text":
            if !canvas.hasActiveTextSession {
                wrong.append("\(name): the text thumbnail's double-click opened no text session")
            }
        case "fill":
            if badge != "■" || !tip.contains("double-click") {
                wrong.append("\(name): the fill thumbnail badges \(badge ?? "nothing"), tip \"\(tip)\"")
            }
            let shown = try? pumpUntil({
                speShownSheet(controller, FillLayerSheetController.self) != nil
            }, seconds: 5)
            if shown == nil { wrong.append("\(name): the fill thumbnail's double-click opened no sheet") }
        default:
            if controller.shapeEditSession != nil || canvas.hasActiveTextSession
                || speShownSheet(controller, NSViewController.self) != nil {
                wrong.append("\(name): the plain thumbnail's double-click opened something")
            }
        }
    }
    try speSettle(controller)

    // (b) The row menu.
    for (layer, shape) in [(0, false), (a, true), (text, false), (fill, false), (plain, false), (b, true)] {
        let menu = try speRowMenu(controller, layer: layer)
        let has = menu.items.contains { $0.action == speEditShape }
        if has != shape {
            wrong.append("\(name): layer \(layer)'s row menu \(has ? "holds" : "lacks") Edit Shape")
        }
    }
    for (primary, label) in [(b, "B primary"), (plain, "the plain layer primary")] {
        try speSettle(controller)
        document.setLayerSelection(LayerSelection(primary: primary, others: [a, primary]))
        let menu = try speRowMenu(controller, layer: a)
        let kept = document.activeLayerIndex == primary && Set(document.selectedLayerIndices) == [a, primary]
        guard let item = menu.items.first(where: { $0.action == speEditShape }) else {
            wrong.append("\(name): with A and \(label), A's row menu has no Edit Shape")
            continue
        }
        let validates = controller.validateUserInterfaceItem(item)
        speSend(speEditShape, controller, from: item)
        if !kept || !validates || controller.shapeEditSession?.layer != a || document.activeLayerIndex != a {
            wrong.append("\(name): with A and \(label), a right-click on A kept the selection \(kept), "
                         + "Edit Shape validates \(validates) and opened "
                         + "\(String(describing: controller.shapeEditSession?.layer)) with "
                         + "\(document.activeLayerIndex) active")
        }
    }
    try speSettle(controller)

    // (c) The Layer menu's Edit Shape, and (e) its session widened and committed.
    if let item = layerMenu.items.first(where: { $0.action == speEditShape }) {
        controller.setActiveLayer(b)
        let onShape = controller.validateUserInterfaceItem(item)
        controller.setActiveLayer(plain)
        let onPlain = controller.validateUserInterfaceItem(item)
        controller.setActiveLayer(b)
        speSend(speEditShape, controller, from: item)
        if !onShape || onPlain || controller.shapeEditSession?.layer != b {
            wrong.append("\(name): Layer ▸ Edit Shape validates on a shape \(onShape), on the plain "
                         + "layer \(onPlain), and opened \(String(describing: controller.shapeEditSession?.layer))")
        } else if let overlay = canvas.shapeEditOverlay, let before = document.doc?.shapePayload(b)?.w {
            let right = ImageCanvasView.transformHandlePoints(
                overlay.chromeQuad(magnification: canvas.magnification))[5]
            controller.shapeEditMouseDown(right)
            controller.shapeEditMouseDragged(CGPoint(x: right.x + 12, y: right.y), [.control])
            controller.shapeEditSession?.drag = nil
            let committed = controller.commitShapeEditSession()
            try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil }, seconds: 30)
            let after = document.doc?.shapePayload(b)?.w ?? 0
            if !committed || after <= before {
                wrong.append("\(name): the widened session committed \(committed), width \(before) → \(after): "
                             + uiAlerts())
            }
        } else {
            wrong.append("\(name): the Layer menu's session has no overlay")
        }
    } else {
        wrong.append("\(name): the Layer menu has no Edit Shape")
    }
    try speSettle(controller)

    // (d) A Rectangle double-click on B's box, one well outside, and a click-drag inside.
    controller.setActiveLayer(b)
    controller.selectTool(.shapeRect)
    guard let anchor = document.doc?.describedAnchor(b), let payload = document.doc?.shapePayload(b) else {
        throw ProbeFailure(description: "\(name): shape B has no anchor")
    }
    let centre = CGPoint(x: anchor.x + payload.w / 2, y: anchor.y + payload.h / 2)
    func doubleClick(_ point: CGPoint) throws {
        canvas.mouseDown(with: try speEvent(canvas, .leftMouseDown, point, clicks: 1))
        canvas.mouseUp(with: try speEvent(canvas, .leftMouseUp, point, clicks: 1))
        canvas.mouseDown(with: try speEvent(canvas, .leftMouseDown, point, clicks: 2))
        canvas.mouseUp(with: try speEvent(canvas, .leftMouseUp, point, clicks: 2))
    }
    let layers = document.doc?.layerCount ?? 0
    try doubleClick(centre)
    if controller.shapeEditSession?.layer != b || document.doc?.layerCount != layers {
        wrong.append("\(name): a double-click at B's centre \(centre) opened "
                     + "\(String(describing: controller.shapeEditSession?.layer)), "
                     + "\(document.doc?.layerCount ?? 0) layers from \(layers)")
    }
    try speSettle(controller)
    try doubleClick(CGPoint(x: 20, y: 100))
    if controller.shapeEditSession != nil || document.doc?.layerCount != layers {
        wrong.append("\(name): a double-click outside B opened "
                     + "\(String(describing: controller.shapeEditSession?.layer)), "
                     + "\(document.doc?.layerCount ?? 0) layers from \(layers)")
    }
    try speSettle(controller)
    controller.setActiveLayer(b)
    canvas.mouseDown(with: try speEvent(canvas, .leftMouseDown, centre, clicks: 1))
    let end = CGPoint(x: centre.x + 30, y: centre.y + 20)
    canvas.mouseDragged(with: try speEvent(canvas, .leftMouseDragged, end, clicks: 1, [.control]))
    canvas.mouseUp(with: try speEvent(canvas, .leftMouseUp, end, clicks: 1, [.control]))
    try pumpUntil({ !BackgroundWork.occupied && document.precisionProjectionTimer == nil }, seconds: 30)
    if document.doc?.layerCount != layers + 1 || controller.shapeEditSession != nil {
        wrong.append("\(name): a click-drag inside B left \(document.doc?.layerCount ?? 0) layers from "
                     + "\(layers), session \(String(describing: controller.shapeEditSession?.layer))")
    }
    return wrong
}

// MARK: - "shape bar labels"

func verifyShapeBarLabels() throws {
    let tag = "[shape bar labels]"
    let store = ToolOptionsStore.shared
    let saved = store.shape
    defer { store.shape = saved }
    store.shape = ShapeToolOptions()
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    controller.selectTool(.shapeRect)
    controller.optionsBar.refreshValues()
    controller.view.layoutSubtreeIfNeeded()
    controller.optionsBar.layoutSubtreeIfNeeded()
    let views = controller.optionsBar.subviews
    let labels = Set(views.compactMap { ($0 as? NSTextField)?.stringValue })
    func control(_ id: String) -> NSView? { views.first { $0.identifier?.rawValue == id } }
    var wrong: [String] = []
    for label in ["CORNERS", "DASH", "ALIGN"] where !labels.contains(label) {
        wrong.append("the bar has no \(label) label (labels \(labels.sorted()))")
    }
    let dash = control("shape.dash")?.accessibilityValue() as? String
    if dash != "Solid" { wrong.append("the default dash reads \(dash ?? "nothing")") }
    if ShapeStrokeDash.none.rawValue != "none" {
        wrong.append("the solid dash's raw value is \(ShapeStrokeDash.none.rawValue)")
    }
    for id in ["shape.fill", "shape.stroke"] where control(id)?.toolTip != "Color" {
        wrong.append("\(id)'s tooltip is \(control(id)?.toolTip ?? "nothing")")
    }
    try require(wrong.isEmpty, "\(tag) \(wrong.joined(separator: "; "))")
    print("PASS: \(tag) Corners, Dash and Align label the stroke pop-ups, a solid stroke reads Solid "
          + "(raw value none), and the swatches keep their Color tooltip")
}

// MARK: - "path menu entries"

func verifyPathMenuEntries() throws {
    let tag = "[path menu entries]"
    let main = AppDelegate().buildMainMenu()
    let select = try speMenu(main, "Select")
    let view = try speMenu(main, "View")
    var wrong: [String] = []
    let workAction = #selector(EditorViewController.makeWorkPath(_:))
    if let index = select.items.firstIndex(where: { $0.action == workAction }) {
        let next = index + 1 < select.items.count ? select.items[index + 1] : nil
        if next?.action != speMakeSelection || next?.title != "Make Selection from Path…" {
            wrong.append("Make Work Path… is followed by \(next?.title ?? "nothing")")
        }
    } else {
        wrong.append("the Select menu has no Make Work Path…")
    }
    let hide = view.items.first { $0.action == speHidePath }
    if hide?.title != "Hide Path" { wrong.append("the View menu holds \(hide?.title ?? "no Hide Path")") }
    for row in colourModeRows() {
        do {
            let (document, controller, _) = try openColourModeRow(row, tag: tag)
            defer { document.close() }
            _ = try agentOK("select_rect", document, ["x": 8, "y": 8, "width": 30, "height": 20])
            _ = try agentOK("selection_to_path", document)
            guard let work = document.doc?.paths.workPath else {
                throw ProbeFailure(description: "no work path")
            }
            controller.showPathsTab()
            controller.setCurrentPath(.path(work.id))
            let before = (selection: uiValidates(controller, "makeSelectionFromPath:"),
                          hide: uiValidates(controller, "hideCurrentPath:"),
                          row: controller.pathsPanel.selectedRow != nil)
            speSend(speHidePath, controller, from: nil)
            let hidden = document.currentPath == nil && controller.pathsPanel.selectedRow == nil
                && controller.canvas.penSession.target == nil
            let after = (selection: uiValidates(controller, "makeSelectionFromPath:"),
                         hide: uiValidates(controller, "hideCurrentPath:"))
            if !before.selection || !before.hide || !before.row || !hidden || after.selection || after.hide {
                wrong.append("\(row.name): with the work path current Make Selection validates "
                             + "\(before.selection), Hide Path \(before.hide), a row selected \(before.row); "
                             + "hidden \(hidden); then Make Selection \(after.selection), Hide Path \(after.hide)")
            }
        } catch {
            wrong.append("\(row.name): \(error)")
        }
    }
    try require(wrong.isEmpty, "\(tag) \(wrong.joined(separator: "; "))")
    print("PASS: \(tag) Select ▸ Make Selection from Path… follows Make Work Path…, View ▸ Hide Path "
          + "is there, and in every colour mode both validate on the work path, Hide Path clears the "
          + "path, its row and the Pen's target, and then neither validates")
}

// MARK: - "quick mask key hint"

func verifyQuickMaskKeyHint() throws {
    let tag = "[quick mask key hint]"
    let select = try speMenu(AppDelegate().buildMainMenu(), "Select")
    var wrong: [String] = []
    let action = #selector(EditorViewController.toggleQuickMask(_:))
    if let item = select.items.first(where: { $0.action == action }) {
        if item.title != "Quick Mask Mode" || !item.keyEquivalent.isEmpty
            || item.badge?.stringValue != "Q" || item.toolTip != speQuickMaskHint {
            wrong.append("the item reads \"\(item.title)\", key \"\(item.keyEquivalent)\", badge "
                         + "\(item.badge?.stringValue ?? "none"), tooltip \(item.toolTip ?? "none")")
        }
    } else {
        wrong.append("the Select menu has no Quick Mask Mode")
    }
    let document = try fixture(width: 160, height: 120)
    defer { document.close() }
    let controller = try editor(document)
    controller.selectTool(.select)
    let box = controller.optionsBar.subviews.first { $0.identifier?.rawValue == "select.quickmask" }
    let help = (box as? OptionControl)?.focusView.accessibilityHelp()
    if box?.toolTip != speQuickMaskHint || help != speQuickMaskHint {
        wrong.append("the Quick Mask checkbox's tooltip is \(box?.toolTip ?? "none"), help \(help ?? "none")")
    }
    if (try? ToolKeys.validated("q")) != nil { wrong.append("a tool may take Q") }
    try require(wrong.isEmpty, "\(tag) \(wrong.joined(separator: "; "))")
    print("PASS: \(tag) Select ▸ Quick Mask Mode badges Q with no key equivalent and says so, as the "
          + "selection bar's checkbox does, and no tool may take Q")
}
