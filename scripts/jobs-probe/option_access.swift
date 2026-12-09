import AppKit

// The options bar's controls as accessibility elements and keyboard controls, their pop-up titles
// and the selection bar's commands: "options bar accessibility", "options bar keyboard", "popup
// titles fit", "selection bar commands" and "options bar at 1280". Each sub-check names itself
// and reports its own failure. Standalone controls take local closures; live bars are read or
// touch session state only, and what else a case writes (`ToolOptionsStore.shared.select`,
// `.crop`, `.text`, `.sharedState`) is put back. `PopUpMenu.show` and
// `OptionKeyboard.reachesControls` are restored in a `defer`. Nothing is posted: synthetic events
// go straight to a view's handler, and a recording `PopUpMenu.show` stands in for every menu.

/// The named sub-checks of one case: each passing one prints an INFO line, each failing one is
/// collected for the case's FAIL line.
final class OptionProbeFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ section: String, _ body: () throws -> Void) {
        do {
            try body()
            print("INFO: \(tag) (\(section)) ok")
        } catch {
            failures.append("(\(section)) \(error)")
        }
    }

    func finish() throws {
        try require(failures.isEmpty, "\(tag) " + failures.joined(separator: "; "))
    }
}

/// Stands in for `PopUpMenu.show` until `restore()`: each menu a press builds is kept, and none
/// is popped.
final class OptionMenuRecorder {
    private(set) var menus: [NSMenu] = []
    private let saved = PopUpMenu.show

    init() {
        PopUpMenu.show = { [weak self] menu, _, _ in self?.menus.append(menu) }
    }

    func restore() { PopUpMenu.show = saved }

    /// The last menu's item titles, separators left out.
    var lastTitles: [String] {
        menus.last?.items.filter { !$0.isSeparatorItem }.map(\.title) ?? []
    }
}

/// A keyDown event with `code` and `characters`.
func optionKey(_ code: UInt16, _ characters: String) throws -> NSEvent {
    guard let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: 0, context: nil,
        characters: characters, charactersIgnoringModifiers: characters, isARepeat: false,
        keyCode: code) else {
        throw ProbeFailure(description: "could not make the key event \(code)")
    }
    return event
}

/// A mouse event of `type` at `point` in `view` (its centre by default).
func optionMouse(_ view: NSView, _ type: NSEvent.EventType = .leftMouseDown, at point: NSPoint? = nil,
                 modifiers: NSEvent.ModifierFlags = []) throws -> NSEvent {
    let local = point ?? NSPoint(x: view.bounds.midX, y: view.bounds.midY)
    guard let event = NSEvent.mouseEvent(
        with: type, location: view.convert(local, to: nil), modifierFlags: modifiers,
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: view.window?.windowNumber ?? 0, context: nil, eventNumber: 1,
        clickCount: 1, pressure: 1) else {
        throw ProbeFailure(description: "could not make a \(type) event")
    }
    return event
}

/// What a click does before the view's `mouseDown`: the window makes the clicked view first
/// responder when it accepts that (`makeFirstResponder` itself asks nothing).
func optionClickFocus(_ view: NSView) {
    if view.acceptsFirstResponder { view.window?.makeFirstResponder(view) }
}

/// An off-screen window holding `views` side by side at their intrinsic sizes.
private func oaWindow(_ views: [NSView]) -> NSWindow {
    let window = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: 1000, height: 60),
                          styleMask: [.titled], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    var x: CGFloat = 10
    for view in views {
        let size = view.intrinsicContentSize
        view.frame = NSRect(x: x, y: 20, width: size.width, height: size.height)
        window.contentView?.addSubview(view)
        x += size.width + 10
    }
    return window
}

/// The view that holds the keyboard: a field editor's text field, else the first responder.
private func oaFocused(_ window: NSWindow) -> NSView? {
    if let editor = window.firstResponder as? NSTextView, editor.isFieldEditor,
       let field = editor.delegate as? NSTextField {
        return field
    }
    return window.firstResponder as? NSView
}

/// Replaces the text of the focused field `field` with `text`, as typing does.
private func oaType(_ field: NSView, _ text: String) throws {
    guard let editor = (field as? NSTextField)?.currentEditor() as? NSTextView else {
        throw ProbeFailure(description: "the field is not being edited")
    }
    editor.selectAll(nil)
    editor.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
}

/// Lays the editor out at a `width` × 800 content size.
private func oaLayout(_ controller: EditorViewController, width: CGFloat = 1280) {
    controller.view.window?.setContentSize(NSSize(width: width, height: 800))
    controller.view.layoutSubtreeIfNeeded()
    controller.optionsBar.layoutSubtreeIfNeeded()
}

/// `value` as an Int when it is an NSNumber.
private func oaInt(_ value: Any?) -> Int? { (value as? NSNumber)?.intValue }

/// The values the standalone controls read and write.
private final class OAValues {
    var enabled = true
    var popupIndex = 0
    var checked = false
    var toggleOn = false
    var segment = 0
    var color = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 0.5)
    var picked = 0
    var pressed = 0
    var fieldValue = 24.0
    var morePressed = 0
}

/// The standalone controls of every kind, over one `OAValues`.
private struct OAStandalone {
    let values: OAValues
    let popup: OptionPopupControl
    let checkbox: OptionCheckboxControl
    let toggle: OptionSegmentedControl
    let segmented: OptionSegmentedControl
    let swatch: OptionSwatchControl
    let button: OptionButtonControl
    let display: OptionDisplayControl
    let strip: OptionGradientStrip
    let field: OptionFieldControl
    let more = MoreButton()

    init() {
        let values = OAValues()
        self.values = values
        let on: () -> Bool = { values.enabled }
        popup = OptionPopupControl(
            width: 120, items: ["One", "Two", "Three"], read: { values.popupIndex },
            write: { values.popupIndex = $0 }, enabled: on, onEdit: {})
        checkbox = OptionCheckboxControl(
            label: "Snap", read: { values.checked }, write: { values.checked = $0 },
            enabled: on, onEdit: {})
        toggle = OptionSegmentedControl(
            segments: [("italic", "I", "Italic")], read: { values.toggleOn ? 0 : -1 },
            write: { _ in values.toggleOn.toggle() }, segmentEnabled: nil, enabled: on, onEdit: {})
        segmented = OptionSegmentedControl(
            segments: [("rectangle", "L", "Landscape"), ("rectangle.portrait", "P", "Portrait"),
                       ("square", "S", "Square")],
            read: { values.segment }, write: { values.segment = $0 },
            segmentEnabled: { $0 != 1 }, enabled: on, onEdit: {})
        swatch = OptionSwatchControl(
            read: { values.color }, write: { values.color = $0 }, enabled: on, onEdit: {},
            picker: { _, _, _ in
                values.picked += 1
                return true
            })
        button = OptionButtonControl(
            title: "Auto", action: { values.pressed += 1 }, enabled: on, onEdit: {})
        display = OptionDisplayControl(width: 60, read: { "#00FF00" }, enabled: { true })
        strip = OptionGradientStrip(read: { [(0, .black), (1, .white)] }, enabled: { true })
        field = OptionFieldControl(
            width: 52, unit: " px", decimals: 0, min: 1, max: 100, read: { values.fieldValue },
            write: { values.fieldValue = $0 }, enabled: on, onEdit: {})
        more.onPress = { values.morePressed += 1 }
    }

    var views: [NSView] {
        [popup, checkbox, toggle, segmented, swatch, button, display, strip, field, more]
    }

    func refresh() {
        for case let control as OptionControl in views { control.refresh() }
    }
}

// MARK: - "options bar accessibility"

/// Every kind of options-bar control answers the accessibility API: its role, the label the bar
/// sets, its value, its enabled state and a press; the live Crop and Gradient bars label their
/// controls with the descriptors' overflow labels.
func verifyOptionsBarAccessibility() throws {
    let findings = OptionProbeFindings("[options bar accessibility]")
    let recorder = OptionMenuRecorder()
    defer { recorder.restore() }
    let controls = OAStandalone()
    let window = oaWindow(controls.views)
    defer { window.close() }
    let labels: [(OptionControl, String)] = [
        (controls.popup, "Ratio"), (controls.checkbox, "Snap to guides"), (controls.toggle, "Italic"),
        (controls.segmented, "Orientation"), (controls.swatch, "Color"), (controls.button, "Auto"),
        (controls.display, "Hex"), (controls.strip, "Gradient"), (controls.field, "Width"),
    ]
    for (control, label) in labels { control.focusView.setAccessibilityLabel(label) }

    /// The element's role, label and value, and that it is an enabled element.
    func element(_ view: NSView, role: NSAccessibility.Role, label: String) throws {
        try require(view.isAccessibilityElement() && view.accessibilityRole() == role
                        && view.accessibilityLabel() == label && view.isAccessibilityEnabled(),
                    "an element \(view.isAccessibilityElement()), role "
                    + "\(String(describing: view.accessibilityRole())), label "
                    + "\(String(describing: view.accessibilityLabel())), enabled "
                    + "\(view.isAccessibilityEnabled()); want an enabled \(role.rawValue) "
                    + "labelled \(label)")
    }
    findings.check("popup") {
        let popup: OptionPopupControl = controls.popup
        try element(popup, role: .popUpButton, label: "Ratio")
        try require(popup.accessibilityValue() as? String == "One",
                    "the value is \(String(describing: popup.accessibilityValue())); want One")
        let before = recorder.menus.count
        try require(popup.accessibilityPerformPress() && recorder.menus.count == before + 1
                        && recorder.lastTitles == ["One", "Two", "Three"],
                    "a press showed \(recorder.menus.count - before) menu(s) of \(recorder.lastTitles)")
        recorder.menus.last?.performActionForItem(at: 2)
        try require(controls.values.popupIndex == 2 && popup.accessibilityValue() as? String == "Three",
                    "picking Three from the menu left index \(controls.values.popupIndex), value "
                    + "\(String(describing: popup.accessibilityValue()))")
        try require(popup.accessibilityPerformShowMenu() && recorder.menus.count == before + 2,
                    "Show Menu did not show the menu")
    }
    findings.check("checkbox") {
        let box: OptionCheckboxControl = controls.checkbox
        try element(box, role: .checkBox, label: "Snap to guides")
        let off = oaInt(box.accessibilityValue())
        let pressed = box.accessibilityPerformPress()
        try require(off == 0 && pressed && controls.values.checked && oaInt(box.accessibilityValue()) == 1,
                    "the value read \(String(describing: off)), a press answered \(pressed) and "
                    + "left it \(String(describing: box.accessibilityValue()))")
    }
    findings.check("single segment") {
        let toggle: OptionSegmentedControl = controls.toggle
        try element(toggle, role: .checkBox, label: "Italic")
        let off = oaInt(toggle.accessibilityValue())
        let pressed = toggle.accessibilityPerformPress()
        try require(off == 0 && pressed && controls.values.toggleOn
                        && oaInt(toggle.accessibilityValue()) == 1,
                    "the value read \(String(describing: off)), a press answered \(pressed) and "
                    + "left it \(String(describing: toggle.accessibilityValue()))")
    }
    findings.check("segments") {
        let group: OptionSegmentedControl = controls.segmented
        try element(group, role: .radioGroup, label: "Orientation")
        let children = (group.accessibilityChildren() ?? []).compactMap { $0 as? NSAccessibilityElement }
        try require(children.count == 3, "the group has \(children.count) radio children; want 3")
        let tips = ["Landscape", "Portrait", "Square"]
        for (index, child) in children.enumerated() {
            let frame = child.accessibilityFrame()
            try require(child.accessibilityRole() == .radioButton
                            && child.accessibilityLabel() == tips[index]
                            && oaInt(child.accessibilityValue()) == (index == 0 ? 1 : 0)
                            && child.isAccessibilityEnabled() == (index != 1)
                            && abs(frame.width - group.cellRect(index).width) < 0.5,
                        "segment \(index) is \(String(describing: child.accessibilityRole())) "
                        + "\(String(describing: child.accessibilityLabel())) value "
                        + "\(String(describing: child.accessibilityValue())) enabled "
                        + "\(child.isAccessibilityEnabled()) frame \(frame)")
        }
        let pressed = children[2].accessibilityPerformPress()
        let refused = children[1].accessibilityPerformPress()
        try require(pressed && !refused && controls.values.segment == 2,
                    "pressing Square answered \(pressed), the disabled Portrait \(refused); the "
                    + "selection is \(controls.values.segment), want 2")
    }
    findings.check("swatch") {
        let swatch: OptionSwatchControl = controls.swatch
        try element(swatch, role: .colorWell, label: "Color")
        let half = swatch.accessibilityValue() as? String
        controls.values.color = NSColor(srgbRed: 0, green: 0, blue: 1, alpha: 1)
        let opaque = swatch.accessibilityValue() as? String
        let pressed = swatch.accessibilityPerformPress()
        try require(half == "#FF0000, 50% opacity" && opaque == "#0000FF" && pressed
                        && controls.values.picked == 1,
                    "the values read \(String(describing: half)) and \(String(describing: opaque)); "
                    + "a press answered \(pressed) and opened \(controls.values.picked) picker(s)")
    }
    findings.check("button") {
        let button: OptionButtonControl = controls.button
        try element(button, role: .button, label: "Auto")
        let pressed = button.accessibilityPerformPress()
        try require(pressed && controls.values.pressed == 1,
                    "a press answered \(pressed) and ran the action \(controls.values.pressed) time(s)")
    }
    findings.check("display") {
        let display: OptionDisplayControl = controls.display
        try require(display.isAccessibilityElement() && display.accessibilityRole() == .staticText
                        && display.accessibilityValue() as? String == "#00FF00"
                        && display.accessibilityLabel() == "Hex",
                    "the readout is \(String(describing: display.accessibilityRole())) "
                    + "\(String(describing: display.accessibilityValue()))")
    }
    findings.check("gradient strip") {
        let strip: OptionGradientStrip = controls.strip
        try require(strip.isAccessibilityElement() && strip.accessibilityRole() == .image
                        && strip.accessibilityLabel() == "Gradient",
                    "the strip is \(String(describing: strip.accessibilityRole()))")
    }
    findings.check("field") {
        let focus = controls.field.focusView
        try require(focus is NSTextField && focus !== controls.field
                        && focus.accessibilityLabel() == "Width" && focus.isAccessibilityEnabled(),
                    "the field's focus view is \(type(of: focus)) labelled "
                    + "\(String(describing: focus.accessibilityLabel()))")
        controls.values.enabled = false
        controls.field.refresh()
        let disabled = focus.isAccessibilityEnabled()
        controls.values.enabled = true
        controls.field.refresh()
        try require(!disabled, "a disabled field's text field reads enabled")
    }
    findings.check("more") {
        let more = controls.more
        try element(more, role: .button, label: "More options")
        let pressed = more.accessibilityPerformPress()
        try require(pressed && controls.values.morePressed == 1,
                    "a press answered \(pressed) and opened More \(controls.values.morePressed) time(s)")
    }
    findings.check("disabled") {
        controls.values.enabled = false
        controls.refresh()
        defer {
            controls.values.enabled = true
            controls.refresh()
        }
        let menus = recorder.menus.count
        let values = controls.values
        let state = (values.popupIndex, values.checked, values.toggleOn, values.segment,
                     values.picked, values.pressed)
        let interactive: [NSView] = [controls.popup, controls.checkbox, controls.toggle,
                                     controls.segmented, controls.swatch, controls.button]
        // Still an element, so VoiceOver reads it as dimmed rather than skipping it.
        for view in interactive {
            try require(view.isAccessibilityElement() && !view.isAccessibilityEnabled()
                            && !view.accessibilityPerformPress(),
                        "a disabled \(type(of: view)) is an element "
                        + "\(view.isAccessibilityElement()), reads enabled "
                        + "\(view.isAccessibilityEnabled()) or takes a press")
        }
        let after = (values.popupIndex, values.checked, values.toggleOn, values.segment,
                     values.picked, values.pressed)
        try require(after == state && recorder.menus.count == menus,
                    "a press on a disabled control changed \(state) to \(after)")
    }

    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    /// The accessibility label of the bar's control `id`.
    func label(_ id: String) throws -> String? {
        let view = try uiControl(controller.optionsBar, id: id, as: NSView.self)
        guard let control = view as? OptionControl else {
            throw ProbeFailure(description: "\(id) is not an options control")
        }
        return control.focusView.accessibilityLabel()
    }
    findings.check("crop labels") {
        controller.selectTool(.crop)
        for (id, want) in [("crop.ratio", "Ratio"), ("crop.w", "Width"),
                           ("crop.straighten.line", "Straighten by drawing a line"),
                           ("crop.straighten.auto", "Auto straighten"), ("crop.fill", "Fill")] {
            let got = try label(id)
            try require(got == want, "\(id) is labelled \(String(describing: got)); want \(want)")
        }
    }
    findings.check("gradient labels") {
        controller.selectTool(.gradient)
        for (id, want) in [("gradient.preview", "Gradient"), ("gradient.type", "Type")] {
            let got = try label(id)
            try require(got == want, "\(id) is labelled \(String(describing: got)); want \(want)")
        }
    }
    controller.selectTool(.select)
    try findings.finish()
    print("PASS: [options bar accessibility] every control kind has its role, label, value, "
          + "enabled state and press; the live bars label each control")
}

// MARK: - "options bar keyboard"

/// Tab walks the live Crop bar's enabled controls once in bar order and returns (and with
/// Keyboard navigation off, only its fields); Space, Return, the arrows and Esc press, select or
/// hand the keyboard back on each kind; a click on a control gives the keyboard back to the
/// canvas, or to an open text session.
func verifyOptionsBarKeyboard() throws {
    let findings = OptionProbeFindings("[options bar keyboard]")
    let savedReach = OptionKeyboard.reachesControls
    let savedSelect = ToolOptionsStore.shared.select
    let savedText = ToolOptionsStore.shared.text
    let savedShared = ToolOptionsStore.shared.sharedState
    let recorder = OptionMenuRecorder()
    defer {
        recorder.restore()
        OptionKeyboard.reachesControls = savedReach
        ToolOptionsStore.shared.select = savedSelect
        ToolOptionsStore.shared.text = savedText
        ToolOptionsStore.shared.sharedState = savedShared
    }
    OptionKeyboard.reachesControls = { true }

    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    guard let window = controller.view.window else { throw ProbeFailure(description: "no window") }
    let bar = controller.optionsBar

    /// The views Tab should reach on the bar, in bar order: each visible enabled control's focus
    /// view, then More; only the fields' when `fieldsOnly`.
    func reachable(fieldsOnly: Bool) -> [NSView] {
        let controls = bar.subviews.compactMap { $0 as? OptionControl }
            .filter { !$0.isHidden }.sorted { $0.frame.minX < $1.frame.minX }
        var views: [NSView] = []
        for control in controls {
            var active = false
            switch control {
            case let field as OptionFieldControl:
                if (field.focusView as? NSTextField)?.isEditable == true { views.append(field.focusView) }
                continue
            case let popup as OptionPopupControl: active = popup.isActive
            case let box as OptionCheckboxControl: active = box.isActive
            case let segments as OptionSegmentedControl: active = segments.isActive
            case let swatch as OptionSwatchControl: active = swatch.isActive
            case let button as OptionButtonControl: active = button.isActive
            default: active = false
            }
            if active && !fieldsOnly { views.append(control.focusView) }
        }
        if !fieldsOnly, let more = uiViews(bar, as: MoreButton.self).first { views.append(more) }
        return views
    }
    /// The views `selectKeyView(following:)` reaches from `start` until it comes back to it.
    func walk(from start: NSView) -> [NSView] {
        window.makeFirstResponder(start)
        var visited: [NSView] = []
        var current = start
        for _ in 0..<60 {
            window.selectKeyView(following: current)
            guard let next = oaFocused(window), next !== current else { break }
            visited.append(next)
            if next === start { break }
            current = next
        }
        window.makeFirstResponder(nil)
        return visited
    }
    /// What `walk(from:)` should visit: the reachable views after `start`, then `start`.
    func ring(_ views: [NSView], from start: NSView) -> [NSView] {
        guard let index = views.firstIndex(where: { $0 === start }) else { return [] }
        return Array(views[(index + 1)...]) + Array(views[..<index]) + [start]
    }
    func names(_ views: [NSView]) -> String {
        views.map { view in
            (view.superview as? OptionFieldControl)?.identifier?.rawValue
                ?? view.identifier?.rawValue ?? String(describing: type(of: view))
        }.joined(separator: " → ")
    }

    controller.selectTool(.crop)
    oaLayout(controller)
    let start = try uiControl(bar, id: "crop.w", as: OptionFieldControl.self).focusView
    findings.check("tab ring") {
        let want = ring(reachable(fieldsOnly: false), from: start)
        let got = walk(from: start)
        try require(want.count > 4 && got.count == want.count && zip(got, want).allSatisfy { $0.0 === $0.1 },
                    "Tab from crop.w visits \(names(got)); want \(names(want))")
    }
    findings.check("fields only without keyboard navigation") {
        OptionKeyboard.reachesControls = { false }
        defer { OptionKeyboard.reachesControls = { true } }
        let want = ring(reachable(fieldsOnly: true), from: start)
        let got = walk(from: start)
        try require(got.allSatisfy { $0 is NSTextField } && got.last === start
                        && got.count == want.count,
                    "with Keyboard navigation off, Tab from crop.w visits \(names(got)); want "
                    + "\(names(want))")
    }

    findings.check("keys") {
        let controls = OAStandalone()
        let scratch = oaWindow(controls.views)
        defer { scratch.close() }
        let space = try optionKey(49, " "), enter = try optionKey(76, "\u{3}")
        let returnKey = try optionKey(36, "\r"), down = try optionKey(125, "\u{F701}")
        let left = try optionKey(123, "\u{F702}"), right = try optionKey(124, "\u{F703}")
        let escape = try optionKey(53, "\u{1b}")
        func focus(_ view: NSView) throws {
            try require(view.acceptsFirstResponder && scratch.makeFirstResponder(view)
                            && scratch.firstResponder === view,
                        "\(type(of: view)) did not take the keyboard")
        }
        func escapes(_ view: NSView) throws {
            try focus(view)
            view.keyDown(with: escape)
            try require(scratch.firstResponder === scratch,
                        "Esc on \(type(of: view)) left \(String(describing: scratch.firstResponder))")
        }
        let menus = recorder.menus.count
        try focus(controls.popup)
        controls.popup.keyDown(with: space)
        controls.popup.keyDown(with: down)
        try require(recorder.menus.count == menus + 2,
                    "Space and Down on the pop-up showed \(recorder.menus.count - menus) menu(s)")
        try escapes(controls.popup)
        try focus(controls.checkbox)
        controls.checkbox.keyDown(with: space)
        let afterSpace = controls.values.checked
        controls.checkbox.keyDown(with: returnKey)
        try require(afterSpace && !controls.values.checked, "Space and Return did not toggle the checkbox")
        try escapes(controls.checkbox)
        try focus(controls.toggle)
        controls.toggle.keyDown(with: space)
        try require(controls.values.toggleOn, "Space did not turn the one-segment toggle on")
        try focus(controls.segmented)
        controls.segmented.keyDown(with: right)
        let skipped = controls.values.segment
        controls.segmented.keyDown(with: right)
        let atEnd = controls.values.segment
        controls.segmented.keyDown(with: left)
        try require(skipped == 2 && atEnd == 2 && controls.values.segment == 0,
                    "Right, Right, Left over a disabled middle segment selected \(skipped), "
                    + "\(atEnd), \(controls.values.segment); want 2, 2, 0")
        try escapes(controls.segmented)
        try focus(controls.swatch)
        controls.swatch.keyDown(with: returnKey)
        try require(controls.values.picked == 1, "Return on the swatch opened \(controls.values.picked) picker(s)")
        try focus(controls.button)
        controls.button.keyDown(with: space)
        controls.button.keyDown(with: enter)
        try require(controls.values.pressed == 2, "Space and Enter pressed the button \(controls.values.pressed) times")
        try escapes(controls.button)
        try focus(controls.more)
        controls.more.keyDown(with: space)
        try require(controls.values.morePressed == 1, "Space pressed More \(controls.values.morePressed) times")
        try escapes(controls.more)
    }

    findings.check("canvas keeps its keys after a click") {
        controller.selectTool(.ellipseSelect)
        oaLayout(controller)
        let box = try uiControl(bar, id: "select.antialias", as: OptionCheckboxControl.self)
        window.makeFirstResponder(controller.canvas)
        let before = box.isOn
        optionClickFocus(box)
        box.mouseDown(with: try optionMouse(box))
        let holder = window.firstResponder
        try require(box.isOn != before, "the click did not toggle Anti-alias")
        try require(holder !== box, "the click left the keyboard on the checkbox")
        // The canvas, not the window: a responder chain that starts at the window skips the
        // editor, so its menu commands (Deselect, Paste) would not validate after the click.
        try require(holder === controller.canvas,
                    "after the click the keyboard is on \(String(describing: holder)), not the canvas")
        let key = EditorTool.move.keyCharacter
        holder?.keyDown(with: try optionKey(9, key))
        try require(controller.currentTool == .move,
                    "\"\(key)\" after the click selected \(controller.currentTool), not Move")
    }

    findings.check("text session keeps the keyboard") {
        let text = try fixture(width: 1000, height: 1000)
        defer { text.close() }
        let typing = try editor(text)
        guard let textWindow = typing.view.window else {
            throw ProbeFailure(description: "no text window")
        }
        typing.selectTool(.text)
        let made = try agentOK("add_text_layer", text, ["text": "Hi", "x": 100, "y": 100, "size": 48])
        guard let layer = made["layer"] as? Int else {
            throw ProbeFailure(description: "no text layer: \(made)")
        }
        typing.editTextLayer(layer)
        defer { typing.canvas.cancelTextSession() }
        guard let session = typing.canvas.activeTextView else {
            throw ProbeFailure(description: "the text layer did not reopen")
        }
        let font = try uiControl(typing.optionsBar, id: "text.font", as: OptionPopupControl.self)
        let menus = recorder.menus.count
        optionClickFocus(font)
        font.mouseDown(with: try optionMouse(font))
        try require(recorder.menus.count == menus + 1, "the click showed no Font menu")
        try require(textWindow.firstResponder === session,
                    "after a click on Font the keyboard is on "
                    + "\(String(describing: textWindow.firstResponder)), not the text session")
    }
    controller.selectTool(.select)
    try findings.finish()
    print("PASS: [options bar keyboard] Tab rings the bar's controls, the keys press them, and a "
          + "click hands the keyboard back")
}

// MARK: - "popup titles fit"

/// A pop-up's title never runs under its chevron: a long one is cut with "…" inside its room,
/// Crop's Fill shows "Background (Default)" whole, and every visible pop-up on every tool's bar
/// at 1280 pt fits.
func verifyPopupTitlesFit() throws {
    let findings = OptionProbeFindings("[popup titles fit]")
    let chevron = NSImage(systemSymbolName: "chevron.up.chevron.down", accessibilityDescription: nil)?
        .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 10, weight: .medium))?
        .size.width ?? "↕".size(withAttributes: [.font: DS.sans(10)]).width
    /// The width left of the chevron with the 7 pt margins and a 4 pt gap.
    func room(_ popup: OptionPopupControl) -> CGFloat { popup.bounds.width - 7 - chevron - 7 - 4 }
    func inked(_ text: String) -> CGFloat { text.size(withAttributes: [.font: DS.mono(11)]).width }

    findings.check("long title") {
        let long = "A title far too long for this pop-up"
        let popup = OptionPopupControl(width: 92, items: [long], read: { 0 }, write: { _ in },
                                       enabled: { true }, onEdit: {})
        popup.frame = NSRect(x: 0, y: 0, width: 92, height: DS.controlHeight)
        let drawn = popup.drawnTitle
        try require(drawn.hasSuffix("…") && long.hasPrefix(String(drawn.dropLast()))
                        && inked(drawn) <= room(popup) + 0.01,
                    "a 92 pt pop-up draws \"\(drawn)\" (\(inked(drawn)) pt) in "
                    + "\(room(popup)) pt")
    }

    let savedCrop = ToolOptionsStore.shared.crop
    defer { ToolOptionsStore.shared.crop = savedCrop }
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    findings.check("crop fill") {
        ToolOptionsStore.shared.crop.fillIndex = 0
        controller.selectTool(.crop)
        oaLayout(controller)
        let fill = try uiControl(controller.optionsBar, id: "crop.fill", as: OptionPopupControl.self)
        fill.refresh()
        let drawn = fill.drawnTitle
        try require(drawn == "Background (Default)" && inked(drawn) <= room(fill) + 0.01,
                    "Fill draws \"\(drawn)\" (\(inked(drawn)) pt) in \(room(fill)) pt of a "
                    + "\(fill.bounds.width) pt pop-up")
    }
    findings.check("every bar at 1280") {
        var overruns: [String] = []
        oaLayout(controller)
        for tool in EditorTool.allCases
        where !tool.planned && DocumentPrecision.allows(tool, document: document) {
            controller.selectTool(tool)
            guard controller.currentTool == tool else { continue }
            oaLayout(controller)
            for popup in controller.optionsBar.subviews.compactMap({ $0 as? OptionPopupControl })
            where !popup.isHidden {
                let drawn = popup.drawnTitle
                if inked(drawn) > room(popup) + 0.01 {
                    overruns.append("\(tool) \(popup.identifier?.rawValue ?? "?") \"\(drawn)\" "
                                    + "\(inked(drawn)) pt in \(room(popup))")
                }
            }
        }
        try require(overruns.isEmpty, overruns.joined(separator: ", "))
    }
    controller.selectTool(.select)
    try findings.finish()
    print("PASS: [popup titles fit] pop-up titles stop before the chevron; Fill shows its default whole")
}

// MARK: - "selection bar commands"

/// The selection bar's Modify cluster: amounts that store, and Expand, Border and Smooth buttons
/// that apply them only with a selection; Save Selection… reads as a selection command.
func verifySelectionBarCommands() throws {
    let findings = OptionProbeFindings("[selection bar commands]")
    let saved = ToolOptionsStore.shared.select
    defer { ToolOptionsStore.shared.select = saved }
    // The amounts typed below (5, then 6) both differ from the one stored, so each is an edit.
    ToolOptionsStore.shared.select.growAmount = 8
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    guard let window = controller.view.window else { throw ProbeFailure(description: "no window") }
    controller.selectTool(.select)
    oaLayout(controller)
    let applies = [("select.grow.apply", "Expand"), ("select.border.apply", "Border"),
                   ("select.smooth.apply", "Smooth")]
    func button(_ id: String) throws -> OptionButtonControl {
        try uiControl(controller.optionsBar, id: id, as: OptionButtonControl.self)
    }
    /// The selection's coverage box (bytes ≥ 128) as (minX, minY, maxX, maxY).
    func box() -> [Int]? {
        guard let selection = document.canvasSelection else { return nil }
        let mask = selection.maskBytes()
        let width = selection.canvasWidth
        var bounds = [Int.max, Int.max, Int.min, Int.min]
        for (index, value) in mask.enumerated() where value >= 128 {
            let x = index % width, y = index / width
            bounds = [min(bounds[0], x), min(bounds[1], y), max(bounds[2], x), max(bounds[3], y)]
        }
        return bounds[0] == Int.max ? nil : bounds
    }

    findings.check("save title") {
        let title = try button("select.save").title
        try require(title == "Save Selection…", "select.save reads \"\(title)\"")
    }
    findings.check("button titles") {
        for (id, want) in applies {
            let title = try button(id).title
            try require(title == want, "\(id) reads \"\(title)\"; want \(want)")
        }
    }
    findings.check("micro labels") {
        let labels = controller.optionsBar.subviews.compactMap { $0 as? NSTextField }
            .filter { !$0.isHidden && !($0.superview is OptionFieldControl) }
        let texts = labels.map(\.stringValue)
        for stale in ["EXPAND", "BORDER", "SMOOTH"] {
            try require(!texts.contains(stale), "a micro label still reads \(stale): \(texts)")
        }
        let grow = try uiControl(controller.optionsBar, id: "select.grow", as: OptionFieldControl.self)
        let before = labels.filter { $0.frame.maxX <= grow.frame.minX + 0.5 }
            .max { $0.frame.maxX < $1.frame.maxX }
        try require(before?.stringValue == "MODIFY",
                    "select.grow's label reads \(String(describing: before?.stringValue))")
    }
    findings.check("disabled without a selection") {
        try require(document.canvasSelection == nil, "the fixture has a selection")
        for (id, _) in applies {
            let active = try button(id).isActive
            try require(!active, "\(id) is enabled with no selection")
        }
    }
    _ = try select(document, side: 100)
    oaLayout(controller)
    findings.check("enabled with a selection") {
        for (id, _) in applies {
            let active = try button(id).isActive
            try require(active, "\(id) is disabled with a selection")
        }
    }
    findings.check("a typed amount stores") {
        let before = box()
        let field = try uiControl(controller.optionsBar, id: "select.grow", as: OptionFieldControl.self)
        window.makeFirstResponder(field.focusView)
        try oaType(field.focusView, "5")
        window.makeFirstResponder(nil)
        try require(ToolOptionsStore.shared.select.growAmount == 5,
                    "the field stored \(ToolOptionsStore.shared.select.growAmount)")
        try require(box() == before && document.undoManager?.canUndo != true,
                    "committing 5 changed the selection \(String(describing: before)) to "
                    + "\(String(describing: box())) or left an undo step")
    }
    findings.check("expand applies the typed amount once") {
        document.undoManager?.removeAllActions()
        guard let before = box() else { throw ProbeFailure(description: "no selection") }
        let field = try uiControl(controller.optionsBar, id: "select.grow", as: OptionFieldControl.self)
        window.makeFirstResponder(field.focusView)
        try oaType(field.focusView, "6")
        let expand = try button("select.grow.apply")
        optionClickFocus(expand)
        try require(window.firstResponder === expand, "the click did not focus Expand")
        expand.mouseDown(with: try optionMouse(expand))
        // The press rebuilds the bar, which takes Expand out of the window; the keyboard still
        // goes back to the canvas, not to the window, whose chain skips the editor's commands.
        let holder = window.firstResponder, rebuilt = expand.window == nil
        let grown = box()
        let want = [before[0] - 6, before[1] - 6, before[2] + 6, before[3] + 6]
        let close = grown.map { zip($0, want).allSatisfy { abs($0.0 - $0.1) <= 1 } } ?? false
        try require(close, "Expand after typing 6 made \(String(describing: grown)) from \(before); "
                    + "want about \(want)")
        try require(document.undoManager?.canUndo == true, "Expand left no undo step")
        document.undoManager?.undo()
        try require(box() == before && document.undoManager?.canUndo != true,
                    "one undo left \(String(describing: box())) and canUndo "
                    + "\(document.undoManager?.canUndo == true); want \(before) and none")
        try require(rebuilt, "the press did not rebuild the bar")
        try require(holder === controller.canvas,
                    "after the Expand click the keyboard is on \(String(describing: holder)), "
                    + "not the canvas")
    }
    try findings.finish()
    print("PASS: [selection bar commands] the Modify amounts store and Expand, Border and Smooth "
          + "apply them once with a selection; Save Selection… names its object")
}

// MARK: - "options bar at 1280"

/// At a 1280 pt window each tool keeps visible what it showed before the Modify buttons came
/// (the pins are "option field widths"' INFO lines from the batch's base), and each `.apply`
/// button folds into More exactly with its field.
func verifyOptionsBarAt1280() throws {
    let findings = OptionProbeFindings("[options bar at 1280]")
    let paint = ["paint.spacing", "paint.angle", "paint.roundness", "paint.smoothing",
                 "paint.pressure", "paint.airbrush", "paint.pressureOpacity"]
    let pins: [(EditorTool, [String])] = [
        (.select, []), (.ellipseSelect, []), (.lasso, []), (.freehandLasso, []), (.subject, []),
        (.wand, ["select.grow", "select.border", "select.smooth", "select.quickmask", "select.save"]),
        (.quickSelect, []), (.crop, ["crop.grid", "crop.snap"]), (.gradient, []),
        (.shapeRect, []), (.shapeEllipse, []), (.shapeLine, []), (.blurBrush, paint),
        (.backgroundEraser, ["backgroundEraser.sampling", "backgroundEraser.limits",
                             "backgroundEraser.tolerance", "backgroundEraser.protect"]),
    ]
    let document = try fixture(width: 400, height: 300)
    defer { document.close() }
    let controller = try editor(document)
    for (tool, pinned) in pins {
        findings.check("\(tool)") {
            controller.selectTool(tool)
            try require(controller.currentTool == tool, "\(tool) could not be selected")
            oaLayout(controller)
            let views = controller.optionsBar.subviews
            let hidden = Set(views.filter(\.isHidden).compactMap { $0.identifier?.rawValue })
            let extra = hidden.filter { !$0.hasSuffix(".apply") && !pinned.contains($0) }
            try require(extra.isEmpty, "\(tool) now hides \(extra.sorted())")
            for id in views.compactMap({ $0.identifier?.rawValue }) where id.hasSuffix(".apply") {
                let field = String(id.dropLast(".apply".count))
                try require(hidden.contains(id) == hidden.contains(field),
                            "\(tool): \(id) hidden \(hidden.contains(id)), \(field) "
                            + "\(hidden.contains(field))")
            }
        }
    }
    controller.selectTool(.select)
    try findings.finish()
    print("PASS: [options bar at 1280] every tool shows what it showed before the Modify buttons")
}
