import AppKit

// The Text tool and the options bar: "text size range", "text caret at click", "text one
// outline", "text click and drag", "option field widths" and "options bar color picker". Each
// sub-check names itself and reports its own failure. Mouse events are synthesized and sent
// straight to the canvas (`ttbMouse`), never through the window server, and the options bar's
// swatch picker is called directly, so no case opens NSColorPanel. Every case puts the text
// tool options and the shared colours back as it found them (`ttbKeepingOptions`).

/// One synthesized mouse event at canvas point `point`, sent straight to `canvas`.
private func ttbMouse(_ canvas: ImageCanvasView, _ type: NSEvent.EventType, _ point: CGPoint,
                      clickCount: Int = 1) throws {
    guard let window = canvas.window, let event = NSEvent.mouseEvent(
        with: type, location: canvas.convert(point, to: nil), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 1, clickCount: clickCount, pressure: 1) else {
        throw ProbeFailure(description: "could not create a \(type) event at \(point)")
    }
    switch type {
    case .leftMouseDown: canvas.mouseDown(with: event)
    case .leftMouseDragged: canvas.mouseDragged(with: event)
    default: canvas.mouseUp(with: event)
    }
}

/// A press and release at `point`.
private func ttbClick(_ canvas: ImageCanvasView, _ point: CGPoint, clickCount: Int = 1) throws {
    try ttbMouse(canvas, .leftMouseDown, point, clickCount: clickCount)
    try ttbMouse(canvas, .leftMouseUp, point, clickCount: clickCount)
}

/// A press at `from`, a drag tick at the midpoint and one at `to`, and the release at `to`.
private func ttbDrag(_ canvas: ImageCanvasView, from: CGPoint, to: CGPoint) throws {
    try ttbMouse(canvas, .leftMouseDown, from)
    try ttbMouse(canvas, .leftMouseDragged, CGPoint(x: (from.x + to.x) / 2, y: (from.y + to.y) / 2))
    try ttbMouse(canvas, .leftMouseDragged, to)
    try ttbMouse(canvas, .leftMouseUp, to)
}

/// The line fragments `view` lays its text out in.
private func ttbLines(_ view: NSTextView) -> Int {
    guard let manager = view.layoutManager, let container = view.textContainer else { return 0 }
    manager.ensureLayout(for: container)
    var lines = 0
    manager.enumerateLineFragments(
        forGlyphRange: NSRange(location: 0, length: manager.numberOfGlyphs)) { _, _, _, _, _ in
        lines += 1
    }
    return lines
}

/// The text the options-bar field `id` shows at rest.
private func ttbFieldText(_ controller: EditorViewController, _ id: String) throws -> String {
    let control = try uiControl(controller.optionsBar, id: id, as: OptionFieldControl.self)
    guard let field = uiViews(control, as: NSTextField.self).first else {
        throw ProbeFailure(description: "the \(id) control has no embedded field")
    }
    return field.stringValue
}

/// The text layer whose string is `string`.
private func ttbLayer(_ document: ImageDocument, _ string: String) -> Int? {
    guard let doc = document.doc else { return nil }
    return (0..<doc.layerCount).first { doc.textPayload($0)?.string == string }
}

/// Runs `body`, then restores the text tool options and the shared colours it may change (a
/// reopened layer writes its typography and colour into both).
private func ttbKeepingOptions(_ body: () throws -> Void) rethrows {
    let text = ToolOptionsStore.shared.text
    let shared = ToolOptionsStore.shared.sharedState
    defer {
        ToolOptionsStore.shared.text = text
        ToolOptionsStore.shared.sharedState = shared
    }
    try body()
}

/// A `width` × `height` 8-bit editor on the Text tool.
private func ttbEditor(width: Int, height: Int) throws
    -> (document: ImageDocument, controller: EditorViewController, canvas: ImageCanvasView)
{
    let document = try fixture(width: width, height: height)
    let controller = try editor(document)
    controller.selectTool(.text)
    return (document, controller, controller.canvas)
}

// MARK: - "text size range"

/// (a) An 800 px layer reopens at Size 800 and the field shows "800 px"; (b) a Tracking edit
/// commits size 800 and tracking 5; (d) a Size edit to 72 commits 72; (c) a size-2 layer keeps
/// its size through a Tracking edit, and once its meta names a family not installed here the
/// session keeps that family too (the commit is refused, as for any missing font), while picking
/// the Font menu's checked family gives the session that face and the commit lands; (e) closing
/// that layer unchanged leaves the tool typing with the bar's style; (f) Leading is px; (g) a
/// 1200 px layer shows "1000 px", focusing Size and leaving it keeps 1200, and typing 1000 commits
/// 1000 (the same for Tracking 150 and 100), while a field with no `retyped` never writes the
/// value it shows, typed or picked.
func verifyTextSizeRange() throws {
    let tag = "[text size range]"
    var failures: [String] = []
    func check(_ section: String, _ body: () throws -> Void) {
        do { try body() } catch { failures.append("(\(section)) \(error)") }
    }
    try ttbKeepingOptions {
        let (document, controller, canvas) = try ttbEditor(width: 1000, height: 1000)
        defer {
            canvas.cancelTextSession()
            document.close()
        }
        let made = try agentOK("add_text_layer", document,
                               ["text": "B", "x": 100, "y": 50, "size": 800])
        guard let big = made["layer"] as? Int else {
            throw ProbeFailure(description: "\(tag) no 800 px layer: \(made)")
        }
        check("a") {
            controller.editTextLayer(big)
            try require(canvas.hasActiveTextSession, "the 800 px layer did not reopen")
            let shown = try ttbFieldText(controller, "text.size")
            try require(controller.fontSize == 800 && shown == "800 px",
                        "the 800 px layer reopened at Size \(controller.fontSize) and the field "
                        + "shows \"\(shown)\"; want 800 and \"800 px\"")
        }
        check("b") {
            if !canvas.hasActiveTextSession { controller.editTextLayer(big) }
            ToolOptionsStore.shared.text.tracking = 5
            controller.toolOptionsEdited()
            try require(canvas.commitTextSession(), "the Tracking edit was refused: \(uiAlerts())")
            let payload = document.doc?.textPayload(big)
            try require(payload?.size == 800 && payload?.tracking == 5,
                        "a Tracking edit committed size \(String(describing: payload?.size)) and "
                        + "tracking \(String(describing: payload?.tracking)); want 800 and 5")
        }
        check("d") {
            canvas.cancelTextSession()
            controller.editTextLayer(big)
            controller.fontSize = 72
            ToolOptionsStore.shared.text.size = 72
            controller.toolOptionsEdited()
            try require(canvas.commitTextSession(), "the Size edit was refused: \(uiAlerts())")
            let size = document.doc?.textPayload(big)?.size
            try require(size == 72, "a Size edit to 72 committed \(String(describing: size))")
        }
        // (c) A size the bar cannot show (2) and a family not installed here. The renderer
        // refuses a family that is not installed (`NativeArtworkEvaluation.drawing`), so the
        // layer is added in an installed one and its meta then names the missing family.
        let family = "Doctored No Such Family"
        let tinyPayload = TextLayerPayload(
            string: "tiny", style: TextStyle(family: "Helvetica Neue", size: 2), color: .black,
            box: .point)
        document.applyEdit("Probe Tiny Text", record: .notACommand) {
            try $0.addingArtworkLayer(above: big, .text(tinyPayload),
                                      anchor: CGPoint(x: 20, y: 900), name: "tiny")
        }
        check("c size") {
            canvas.cancelTextSession()
            guard let tiny = ttbLayer(document, "tiny") else {
                throw ProbeFailure(description: "the size-2 layer was not added: \(uiAlerts())")
            }
            controller.editTextLayer(tiny)
            try require(canvas.hasActiveTextSession, "the size-2 layer did not reopen")
            ToolOptionsStore.shared.text.tracking = 7
            controller.toolOptionsEdited()
            try require(canvas.commitTextSession(), "the Tracking edit was refused: \(uiAlerts())")
            let payload = document.doc?.textPayload(tiny)
            try require(payload?.size == 2 && payload?.tracking == 7,
                        "a Tracking edit on the size-2 layer committed size "
                        + "\(String(describing: payload?.size)), tracking "
                        + "\(String(describing: payload?.tracking)); want 2 and 7")
        }
        /// The size-2 layer, its meta naming the missing family.
        func missingFamilyLayer() throws -> Int {
            canvas.cancelTextSession()
            guard let tiny = ttbLayer(document, "tiny"), let meta = document.doc?.layerMeta(tiny),
                  var lost = TextLayerPayload.decode(meta) else {
                throw ProbeFailure(description: "the size-2 layer is missing")
            }
            lost.font = family
            guard let json = lost.json() else { throw ProbeFailure(description: "no meta") }
            document.applyEdit("Probe Missing Family", record: .notACommand) {
                $0.withLayerMeta(tiny, json)
            }
            try require(document.doc?.textPayload(tiny)?.font == family,
                        "the layer does not name \(family)")
            return tiny
        }
        check("c family") {
            let tiny = try missingFamilyLayer()
            controller.editTextLayer(tiny)
            try require(canvas.hasActiveTextSession, "the missing-family layer did not reopen")
            ToolOptionsStore.shared.text.tracking = 9
            controller.toolOptionsEdited()
            let edited = canvas.textStyle
            // A family that is not installed cannot render: the commit is refused and the
            // layer keeps its description, rather than landing in the bar's family.
            let committed = canvas.commitTextSession()
            let kept = document.doc?.textPayload(tiny)
            canvas.cancelTextSession()
            try require(edited.family == family && edited.size == 2 && edited.tracking == 9
                            && !committed && kept?.font == family,
                        "a Tracking edit on the missing-family layer types with "
                        + "\(edited.family) \(edited.size) tracking \(edited.tracking) and "
                        + "\(committed ? "committed" : "was refused"), leaving "
                        + "\(String(describing: kept?.font)); want \(family) 2 tracking 9, "
                        + "refused, the family kept")
        }
        // The Font menu shows the last installed family checked; picking it is an edit, so the
        // session takes it (keeping size 2) and the commit lands in that face.
        check("c family pick") {
            let tiny = try missingFamilyLayer()
            controller.editTextLayer(tiny)
            try require(canvas.hasActiveTextSession, "the missing-family layer did not reopen")
            let shown = controller.fontFamily
            let popup = try uiControl(controller.optionsBar, id: "text.font",
                                      as: OptionPopupControl.self)
            try require(popup.choose(shown), "the Font menu does not offer \(shown)")
            let picked = canvas.textStyle
            let committed = canvas.commitTextSession()
            let landed = document.doc?.textPayload(tiny)
            canvas.cancelTextSession()
            try require(picked.family == shown && picked.size == 2 && committed
                            && landed?.font == shown && landed?.size == 2,
                        "picking the Font menu's checked \(shown) on the missing-family layer "
                        + "types with \(picked.family) \(picked.size) and "
                        + "\(committed ? "committed" : "was refused"), leaving "
                        + "\(String(describing: landed?.font)) size "
                        + "\(String(describing: landed?.size)); want \(shown) 2, committed")
        }
        check("e") {
            let tiny = try missingFamilyLayer()
            controller.editTextLayer(tiny)
            try require(canvas.hasActiveTextSession, "the size-2 layer did not reopen")
            try require(canvas.commitTextSession() && !canvas.hasActiveTextSession,
                        "the unchanged close failed: \(uiAlerts())")
            let bar = controller.currentTextStyle()
            try require(canvas.textStyle == bar,
                        "after closing the size-2 layer unchanged the tool types with "
                        + "\(canvas.textStyle.family) \(canvas.textStyle.size); the bar holds "
                        + "\(bar.family) \(bar.size)")
        }
        check("f") {
            let shown = try ttbFieldText(controller, "text.leading")
            try require(shown.hasSuffix(" px"), "the Leading field shows \"\(shown)\"; want px")
        }
        // (g) Typing the bound a field shows reaches a layer past it; a focus alone does not.
        guard let window = controller.view.window else {
            throw ProbeFailure(description: "\(tag) no window")
        }
        /// Focuses the bar's field `id`, types `typed` when given, and ends editing.
        func edit(_ id: String, typing typed: String?) throws {
            let control = try uiControl(controller.optionsBar, id: id, as: OptionFieldControl.self)
            window.makeFirstResponder(control.focusView)
            if let typed {
                guard let editor = (control.focusView as? NSTextField)?.currentEditor() as? NSTextView
                else { throw ProbeFailure(description: "\(id) is not being edited") }
                editor.selectAll(nil)
                editor.insertText(typed, replacementRange: NSRange(location: NSNotFound, length: 0))
            }
            window.makeFirstResponder(nil)
        }
        /// A new layer "name" with `style`, its index.
        func addLayer(_ name: String, _ style: TextStyle) throws -> Int {
            canvas.cancelTextSession()
            let payload = TextLayerPayload(string: name, style: style, color: .black, box: .point)
            document.applyEdit("Probe \(name)", record: .notACommand) {
                try $0.addingArtworkLayer(above: max(0, document.activeLayerIndex), .text(payload),
                                          anchor: CGPoint(x: 20, y: 600), name: name)
            }
            guard let index = ttbLayer(document, name) else {
                throw ProbeFailure(description: "the \(name) layer was not added: \(uiAlerts())")
            }
            return index
        }
        let trials: [(name: String, id: String, style: TextStyle, shown: String, typed: String,
                      read: (TextLayerPayload?) -> Double?, layer: Double, bound: Double)] = [
            ("huge", "text.size", TextStyle(family: "Helvetica Neue", size: 1200), "1000 px", "1000",
             { $0?.size }, 1200, 1000),
            ("loose", "text.tracking", TextStyle(family: "Helvetica Neue", size: 48, tracking: 150),
             "100", "100", { $0?.tracking }, 150, 100),
        ]
        for trial in trials {
            check("g \(trial.id)") {
                let index = try addLayer(trial.name, trial.style)
                controller.editTextLayer(index)
                try require(canvas.hasActiveTextSession, "the \(trial.name) layer did not reopen")
                let shown = try ttbFieldText(controller, trial.id)
                try require(shown == trial.shown, "\(trial.id) shows \"\(shown)\"; want \(trial.shown)")
                try edit(trial.id, typing: nil)
                try require(canvas.commitTextSession(), "the focus-only close was refused: \(uiAlerts())")
                let kept = trial.read(document.doc?.textPayload(index))
                try require(kept == trial.layer, "focusing \(trial.id) and leaving it committed "
                            + "\(String(describing: kept)); want \(trial.layer)")
                controller.editTextLayer(index)
                try edit(trial.id, typing: trial.typed)
                try require(canvas.commitTextSession(), "the typed commit was refused: \(uiAlerts())")
                let typed = trial.read(document.doc?.textPayload(index))
                try require(typed == trial.bound, "typing \(trial.typed) into \(trial.id) committed "
                            + "\(String(describing: typed)); want \(trial.bound)")
            }
        }
        check("g no retyped") {
            var writes = 0
            let field = OptionFieldControl(
                width: 52, unit: " px", decimals: 0, min: 1, max: 100, quick: [12, 50],
                read: { 50 }, write: { _ in writes += 1 }, enabled: { true }, onEdit: {})
            let scratch = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: 200, height: 60),
                                   styleMask: [.titled], backing: .buffered, defer: false)
            scratch.isReleasedWhenClosed = false
            defer { scratch.close() }
            field.frame = NSRect(origin: NSPoint(x: 10, y: 20), size: field.intrinsicContentSize)
            scratch.contentView?.addSubview(field)
            field.layoutSubtreeIfNeeded()
            scratch.makeFirstResponder(field.focusView)
            guard let editor = (field.focusView as? NSTextField)?.currentEditor() as? NSTextView else {
                throw ProbeFailure(description: "the standalone field is not being edited")
            }
            editor.selectAll(nil)
            editor.insertText("50", replacementRange: NSRange(location: NSNotFound, length: 0))
            scratch.makeFirstResponder(nil)
            let recorder = OptionMenuRecorder()
            defer { recorder.restore() }
            field.mouseDown(with: try optionMouse(
                field, at: NSPoint(x: field.bounds.width - 5, y: field.bounds.midY)))
            let pick = recorder.menus.last?.items.firstIndex { $0.title == "50 px" }
            if let pick { recorder.menus.last?.performActionForItem(at: pick) }
            try require(pick != nil, "the quick menu offers no 50 px")
            try require(writes == 0, "retyping and picking the shown 50 wrote \(writes) time(s)")
        }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) a layer keeps its exact size and family until Size is edited; Size and "
          + "Leading are px")
}

// MARK: - "text caret at click"

/// A click on the left quarter of the "n" of "Into the mist" reopens the layer with the caret
/// before it, for upright point text, point text turned 30° at 1.5×, and a 120 px box whose
/// editor the right-edge clamp shifts; the Layers panel's reopen still selects all.
func verifyTextCaretAtClick() throws {
    let tag = "[text caret at click]"
    let wire: [Double] = [1.5 * cos(Double.pi / 6), -1.5 * sin(Double.pi / 6),
                          1.5 * sin(Double.pi / 6), 1.5 * cos(Double.pi / 6)]
    let trials: [(name: String, arguments: [String: Any], shifted: Bool)] = [
        ("upright point", ["x": 40, "y": 40, "size": 32, "wrap_width": 0], false),
        ("turned point", ["x": 60, "y": 120, "size": 24, "wrap_width": 0, "transform": wire], false),
        ("clamped box", ["x": 320, "y": 40, "size": 20, "wrap_width": 120], true),
    ]
    var failures: [String] = []
    ttbKeepingOptions {
        for trial in trials {
            do {
                try ttbCaretTrial(trial.arguments, shifted: trial.shifted)
            } catch {
                failures.append("(\(trial.name)) \(error)")
            }
        }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) a click puts the caret at the clicked character, upright, turned and "
          + "clamped; the Layers panel's reopen selects all")
}

private func ttbCaretTrial(_ layer: [String: Any], shifted: Bool) throws {
    let (document, controller, canvas) = try ttbEditor(width: 400, height: 300)
    defer {
        canvas.cancelTextSession()
        document.close()
    }
    var arguments = layer
    arguments["text"] = "Into the mist"
    let made = try agentOK("add_text_layer", document, arguments)
    guard let index = made["layer"] as? Int, let anchor = document.doc?.describedAnchor(index) else {
        throw ProbeFailure(description: "no text layer: \(made)")
    }
    controller.editTextLayer(index)
    guard let view = canvas.activeTextView, let origin = canvas.textSessionOrigin,
          let manager = view.layoutManager, let container = view.textContainer else {
        throw ProbeFailure(description: "the Layers panel's reopen opened no session")
    }
    let length = (view.string as NSString).length
    try require(view.selectedRange() == NSRange(location: 0, length: length),
                "the Layers panel's reopen selects \(view.selectedRange()); want all \(length)")
    if shifted {
        try require(origin.x < anchor.x - 1,
                    "the box's editor opened at \(origin), not shifted left of its anchor \(anchor)")
    }
    // The left quarter of the "n" (character 1), in the session's own layout, carried to where
    // the layer's glyphs are: the editor sits at `origin`, the layer at `anchor`.
    manager.ensureLayout(for: container)
    let glyphs = manager.glyphRange(forCharacterRange: NSRange(location: 1, length: 1),
                                    actualCharacterRange: nil)
    let rect = manager.boundingRect(forGlyphRange: glyphs, in: container)
    let inset = view.textContainerOrigin
    let local = CGPoint(x: inset.x + rect.minX + rect.width / 4, y: inset.y + rect.midY)
    let shown = canvas.convert(local, from: view)
    let target = CGPoint(x: shown.x + anchor.x - origin.x, y: shown.y + anchor.y - origin.y)
    try require(canvas.commitTextSession() && !canvas.hasActiveTextSession,
                "the unchanged close failed: \(uiAlerts())")
    try ttbClick(canvas, target)
    guard let clicked = canvas.activeTextView else {
        throw ProbeFailure(description: "the click at \(target) opened no session")
    }
    try require(clicked.selectedRange() == NSRange(location: 1, length: 0),
                "a click on the left of the \"n\" at \(target) selects "
                + "\(clicked.selectedRange()); want {1, 0}")
}

// MARK: - "text one outline"

/// A small text layer shows its bounds guide under the Text tool; a session opened on it hides
/// the guide (the session draws its own outline), and closing the session brings it back.
func verifyTextOneOutline() throws {
    let tag = "[text one outline]"
    try ttbKeepingOptions {
        let (document, controller, canvas) = try ttbEditor(width: 400, height: 300)
        defer {
            canvas.cancelTextSession()
            document.close()
        }
        let made = try agentOK("add_text_layer", document,
                               ["text": "Hi", "x": 40, "y": 40, "size": 24, "wrap_width": 0])
        guard let index = made["layer"] as? Int, let info = document.doc?.layerInfo(index) else {
            throw ProbeFailure(description: "\(tag) no text layer: \(made)")
        }
        controller.setActiveLayer(index)
        try require(canvas.activeLayerBoundsGuide != nil,
                    "\(tag) no guide on the small text layer (active \(document.activeLayerIndex), "
                    + "rect \(String(describing: canvas.activeLayerRect)))")
        let centre = CGPoint(x: CGFloat(info.offsetX) + CGFloat(info.width) / 2,
                             y: CGFloat(info.offsetY) + CGFloat(info.height) / 2)
        try ttbClick(canvas, centre)
        try require(canvas.hasActiveTextSession, "\(tag) the click at \(centre) opened no session")
        try require(canvas.activeLayerBoundsGuide == nil,
                    "\(tag) the layer's bounds guide still shows beside the session's outline")
        canvas.cancelTextSession()
        try require(canvas.activeLayerBoundsGuide != nil,
                    "\(tag) the guide did not come back once the session closed")
    }
    print("PASS: \(tag) an open session shows one outline; the layer's guide returns after it")
}

// MARK: - "text click and drag"

/// On a 400 × 300 document at Size 48: (a) a click makes point text that never wraps; (b) a
/// 3-point slip and (c) a drag under one em are clicks; (d) a drag makes a box of the dragged
/// width at the press's whole-pixel placement; (e) a double-click on empty canvas keeps its
/// session, and a later click closes it; (f) reopened point text never wraps; (g) a legacy layer
/// reopens at the legacy width.
func verifyTextClickAndDrag() throws {
    let tag = "[text click and drag]"
    var failures: [String] = []
    func check(_ section: String, _ body: () throws -> Void) {
        do { try body() } catch { failures.append("(\(section)) \(error)") }
    }
    /// A fresh editor on the Text tool at Size 48.
    func open() throws -> (document: ImageDocument, controller: EditorViewController,
                           canvas: ImageCanvasView) {
        let opened = try ttbEditor(width: 400, height: 300)
        opened.controller.fontSize = 48
        ToolOptionsStore.shared.text.size = 48
        opened.controller.toolOptionsEdited()
        return opened
    }
    /// Types `text` into the open session and commits it: the new layer's box.
    func commitTyped(_ document: ImageDocument, _ canvas: ImageCanvasView,
                     _ text: String) throws -> TextBox {
        guard let view = canvas.activeTextView else {
            throw ProbeFailure(description: "no session to type into")
        }
        view.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
        try require(canvas.commitTextSession(), "the commit was refused: \(uiAlerts())")
        guard let box = document.doc?.textPayload(document.activeLayerIndex)?.box else {
            throw ProbeFailure(description: "the commit added no text layer")
        }
        return box
    }
    let press = CGPoint(x: 20.5, y: 40.5)
    ttbKeepingOptions {
        check("a") {
            let (document, _, canvas) = try open()
            defer {
                canvas.cancelTextSession()
                document.close()
            }
            try ttbClick(canvas, press)
            guard let view = canvas.activeTextView else {
                throw ProbeFailure(description: "the click opened no session")
            }
            view.insertText("Lorem ipsum dolor sit amet, consectetur.",
                            replacementRange: NSRange(location: NSNotFound, length: 0))
            let legacy = TextLayer.legacyBoxWidth(canvasWidth: 400, anchorX: press.x)
            let lines = ttbLines(view)
            let width = view.frame.width
            try require(canvas.commitTextSession(), "the commit was refused: \(uiAlerts())")
            let box = document.doc?.textPayload(document.activeLayerIndex)?.box
            try require(lines == 1 && width > legacy && box == .point,
                        "40 typed characters lay out in \(lines) line(s) \(width) px wide and "
                        + "commit \(String(describing: box)); want one line wider than \(legacy) "
                        + "and point text")
        }
        check("b") {
            let (document, _, canvas) = try open()
            defer {
                canvas.cancelTextSession()
                document.close()
            }
            let release = CGPoint(x: press.x + 3 / canvas.magnification, y: press.y)
            try ttbMouse(canvas, .leftMouseDown, press)
            try ttbMouse(canvas, .leftMouseDragged, release)
            try ttbMouse(canvas, .leftMouseUp, release)
            try require(canvas.hasActiveTextSession, "a 3-point slip opened no session")
            let box = try commitTyped(document, canvas, "Hi")
            try require(box == .point, "a click that slipped 3 screen points committed \(box); "
                        + "want point text")
        }
        check("c") {
            let (document, _, canvas) = try open()
            defer {
                canvas.cancelTextSession()
                document.close()
            }
            try require(30 * canvas.magnification >= 6,
                        "30 px is \(30 * canvas.magnification) screen points here; the case needs 6")
            try ttbDrag(canvas, from: press, to: CGPoint(x: press.x + 30, y: press.y + 20))
            try require(canvas.hasActiveTextSession, "a 30 px drag opened no session")
            let box = try commitTyped(document, canvas, "Hi")
            try require(box == .point, "a 30 px drag (under one em of Size 48) committed \(box); "
                        + "want point text")
        }
        check("d") {
            let (document, _, canvas) = try open()
            defer {
                canvas.cancelTextSession()
                document.close()
            }
            let from = CGPoint(x: 40.5, y: 40.5)
            let placed = DescribedLayer.placementAnchor(from, transform: .identity)
            try ttbDrag(canvas, from: from, to: CGPoint(x: 240.5, y: 90.5))
            guard let origin = canvas.textSessionOrigin else {
                throw ProbeFailure(description: "the drag opened no session")
            }
            let box = try commitTyped(document, canvas, "Hi")
            var width = -1.0
            if case let .width(stored) = box { width = stored }
            try require(hypot(origin.x - placed.x, origin.y - placed.y) <= 0.01
                            && abs(width - 200) <= 0.01,
                        "the drag opened at \(origin) and committed \(box); want \(placed) and a "
                        + "200 px box")
        }
        check("e") {
            let (document, _, canvas) = try open()
            defer {
                canvas.cancelTextSession()
                document.close()
            }
            try ttbClick(canvas, CGPoint(x: 100.5, y: 150.5), clickCount: 1)
            try ttbClick(canvas, CGPoint(x: 103.5, y: 150.5), clickCount: 2)
            guard let view = canvas.activeTextView else {
                throw ProbeFailure(description: "a double-click on empty canvas left no session")
            }
            let responder = canvas.window?.firstResponder
            try require(view.string.isEmpty && responder === view,
                        "after the double-click the session holds \"\(view.string)\" and the "
                        + "first responder is \(String(describing: responder))")
            try ttbClick(canvas, CGPoint(x: 300.5, y: 250.5), clickCount: 1)
            try require(!canvas.hasActiveTextSession,
                        "a later single click did not close the empty session")
        }
        check("f") {
            let (document, controller, canvas) = try open()
            defer {
                canvas.cancelTextSession()
                document.close()
            }
            let made = try agentOK("add_text_layer", document,
                                   ["text": "Hi", "x": 20, "y": 100, "size": 48, "wrap_width": 0])
            guard let index = made["layer"] as? Int else {
                throw ProbeFailure(description: "no point-text layer: \(made)")
            }
            controller.editTextLayer(index)
            guard let view = canvas.activeTextView else {
                throw ProbeFailure(description: "the point-text layer did not reopen")
            }
            view.setSelectedRange(NSRange(location: (view.string as NSString).length, length: 0))
            view.insertText(" Supercalifragilisticexpialidocious",
                            replacementRange: NSRange(location: NSNotFound, length: 0))
            let lines = ttbLines(view)
            try require(lines == 1, "reopened point text with a long word appended lays out in "
                        + "\(lines) lines; want one")
        }
        check("g") {
            let (document, controller, canvas) = try open()
            defer {
                canvas.cancelTextSession()
                document.close()
            }
            let made = try agentOK("add_text_layer", document,
                                   ["text": "Old", "x": 50, "y": 150, "size": 24, "wrap_width": 200])
            guard let index = made["layer"] as? Int, let meta = document.doc?.layerMeta(index),
                  let json = TextLayerPayload.decode(meta)?.withBox(.unspecified).json() else {
                throw ProbeFailure(description: "no layer to make legacy: \(made)")
            }
            document.applyEdit("Probe Legacy Box", record: .notACommand) {
                $0.withLayerMeta(index, json)
            }
            guard document.doc?.textPayload(index)?.box == .unspecified,
                  let anchor = document.doc?.describedAnchor(index) else {
                throw ProbeFailure(description: "the layer did not become legacy: "
                                   + (document.doc?.layerMeta(index) ?? "-"))
            }
            controller.editTextLayer(index)
            guard let view = canvas.activeTextView else {
                throw ProbeFailure(description: "the legacy layer did not reopen")
            }
            let legacy = TextLayer.legacyBoxWidth(canvasWidth: 400, anchorX: anchor.x)
            try require(abs(view.frame.width - legacy) <= 0.5,
                        "a legacy layer reopened \(view.frame.width) px wide; want \(legacy)")
        }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) a click makes point text, a drag a box of its width; slips and "
          + "double-clicks stay clicks; legacy layers reopen at the legacy width")
}

// MARK: - "option field widths"

/// A numeric options field shows its widest value with its unit whole: a 52 pt " pt" 6…500
/// field at 6, 130 and 500, a 46 pt unitless −100…100 field at −100, 0 and 100, and the live
/// Text Size field at 1000. INFO: each tool's hidden option ids at a 1280 pt window.
func verifyOptionFieldWidths() throws {
    let tag = "[option field widths]"
    var failures: [String] = []
    /// Lays `control` out at its intrinsic size; a failure when its field cannot show its text.
    func fits(_ control: OptionFieldControl, _ label: String) {
        control.refresh()
        control.setFrameSize(control.intrinsicContentSize)
        control.layout()
        guard let field = uiViews(control, as: NSTextField.self).first else {
            failures.append("\(label): no embedded field")
            return
        }
        // The cell's own size: an EDITABLE field's intrinsic width is `noIntrinsicMetric`.
        let need = field.cell?.cellSize.width ?? .infinity
        if need > field.frame.width + 0.5 {
            failures.append("\(label): \"\(field.stringValue)\" needs \(need) pt in a "
                            + "\(field.frame.width) pt field")
        }
    }
    var value = 0.0
    let sizeField = OptionFieldControl(
        width: 52, unit: " pt", decimals: 0, min: 6, max: 500, quick: [9],
        read: { value }, write: { value = $0 }, enabled: { true }, onEdit: {})
    for shown in [6.0, 130, 500] {
        value = shown
        fits(sizeField, "52 pt \" pt\" 6…500 at \(Int(shown))")
    }
    let signedField = OptionFieldControl(
        width: 46, unit: "", decimals: 0, min: -100, max: 100, quick: [0],
        read: { value }, write: { value = $0 }, enabled: { true }, onEdit: {})
    for shown in [-100.0, 0, 100] {
        value = shown
        fits(signedField, "46 pt −100…100 at \(Int(shown))")
    }
    try ttbKeepingOptions {
        let (document, controller, canvas) = try ttbEditor(width: 400, height: 300)
        defer {
            canvas.cancelTextSession()
            document.close()
        }
        controller.fontSize = 1000
        controller.optionsBar.refreshValues()
        fits(try uiControl(controller.optionsBar, id: "text.size", as: OptionFieldControl.self),
             "the live text.size at 1000")
        controller.view.window?.setContentSize(NSSize(width: 1280, height: 800))
        controller.view.layoutSubtreeIfNeeded()
        for tool in EditorTool.allCases
        where !tool.planned && DocumentPrecision.allows(tool, document: document) {
            controller.selectTool(tool)
            guard controller.currentTool == tool else { continue }
            controller.view.layoutSubtreeIfNeeded()
            controller.optionsBar.layoutSubtreeIfNeeded()
            let hidden = controller.optionsBar.subviews
                .filter { $0.isHidden && $0.identifier != nil }
                .compactMap { $0.identifier?.rawValue }
            if !hidden.isEmpty {
                print("INFO: \(tag) \(tool) at a \(controller.optionsBar.frame.width) pt bar hides "
                      + hidden.joined(separator: ", "))
            }
        }
        controller.selectTool(.select)
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) every field shows its widest value with its unit whole")
}

// MARK: - "options bar color picker"

/// The Color Picker sheet the options bar's swatch opens: one sheet for `color`, or a failure
/// naming what `presentSwatchPicker` answered.
private func ttbSwatchSheet(_ controller: EditorViewController, color: NSColor,
                            commit: @escaping (NSColor) -> Void,
                            systemColors: @escaping () -> Void) throws -> ColorPickerSheetController {
    let known = Set((controller.presentedViewControllers ?? []).map(ObjectIdentifier.init))
    let presented = controller.presentSwatchPicker(
        title: "Color Picker (Text Color)", color: color, commit: commit, systemColors: systemColors)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? ColorPickerSheetController }
            .filter { !known.contains(ObjectIdentifier($0)) }
    }
    if presented { try pumpUntil({ !opened().isEmpty }, seconds: 30) }
    try require(presented && opened().count == 1,
                "presentSwatchPicker answered \(presented) and presented \(opened().count) Color "
                + "Picker sheet(s); want true and one")
    let sheet = opened()[0]
    try pumpUntil({ sheet.view.window?.isVisible == true }, seconds: 30)
    return sheet
}

/// Waits for `sheet`, which dismissed itself, to leave the screen. An off-screen window's
/// controller can keep listing it, so `ttbDismissPickers` dismisses only a sheet still showing.
private func ttbClosed(_ sheet: NSViewController) throws {
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 30)
}

/// Dismisses every Color Picker sheet still showing on `controller`. Run from a `defer`.
private func ttbDismissPickers(_ controller: EditorViewController) {
    for sheet in (controller.presentedViewControllers ?? [])
    where sheet is ColorPickerSheetController && sheet.view.window?.isVisible == true {
        controller.dismiss(sheet)
    }
    try? pumpUntil({
        !(controller.presentedViewControllers ?? []).contains {
            $0 is ColorPickerSheetController && $0.view.window?.isVisible == true
        }
    }, seconds: 30)
}

/// At 8 and 16 bits the options bar's swatch opens the Color Picker sheet: OK on hex 0000FF
/// commits blue keeping a 50 % swatch's alpha and an empty swatch's as 1, and System Colors…
/// hands the swatch to its own panel and closes the sheet.
func verifyOptionsBarColorPicker() throws {
    let tag = "[options bar color picker]"
    var failures: [String] = []
    for sixteen in [false, true] {
        let depth = sixteen ? "16-bit" : "8-bit"
        do {
            let document = try sixteen ? precisionFixture(width: 64, height: 48)
                : fixture(width: 64, height: 48)
            defer { document.close() }
            let controller = try editor(document)
            defer { ttbDismissPickers(controller) }
            for (name, alpha, want) in [("50 %", 0.5, 0.5), ("empty", 0.0, 1.0)]
                as [(String, CGFloat, CGFloat)] {
                var committed: NSColor?
                let sheet = try ttbSwatchSheet(
                    controller, color: NSColor(srgbRed: 1, green: 0, blue: 0, alpha: alpha),
                    commit: { committed = $0 }, systemColors: {})
                let hex = try uiControl(sheet.view, id: "picker-hex", as: NSTextField.self)
                hex.stringValue = "0000FF"
                sheet.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification,
                                                        object: hex))
                _ = sheet.perform(NSSelectorFromString("okClicked:"), with: nil)
                try ttbClosed(sheet)
                guard let picked = committed?.usingColorSpace(.extendedSRGB) else {
                    throw ProbeFailure(description: "OK on the \(name) swatch committed nothing")
                }
                try require(abs(picked.redComponent) < 0.01 && abs(picked.greenComponent) < 0.01
                                && abs(picked.blueComponent - 1) < 0.01
                                && abs(picked.alphaComponent - want) < 0.01,
                            "OK on the \(name) swatch committed \(picked); want blue at alpha \(want)")
            }
            var asked = false
            let sheet = try ttbSwatchSheet(
                controller, color: NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 0.5),
                commit: { _ in }, systemColors: { asked = true })
            _ = sheet.perform(NSSelectorFromString("systemColorsClicked:"), with: nil)
            try ttbClosed(sheet)
            try require(asked, "System Colors… did not hand the swatch to its own panel")
        } catch {
            failures.append("(\(depth)) \(error)")
        }
    }
    try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    print("PASS: \(tag) the swatch opens the Color Picker at 8 and 16 bits with alpha kept")
}
