import AppKit

// The options-bar controls as accessibility elements and keyboard controls.
//
// Each interactive control is one element: its label is the descriptor's `overflowLabel`, which
// the bar sets on the control's `focusView` (a field's is its embedded text field, a standard
// text field already); its value is what it shows; a disabled one says so and refuses a press,
// and a press does what a click does. While enabled it takes keyboard focus, draws a focus ring
// at the field radius, presses on Space, Return or Enter, and gives the keyboard to the window on
// Esc. Tab reaches the controls that are not text fields only with Keyboard navigation on
// (`OptionKeyboard.reachesControls`), as it reaches system controls.
//
// A mouse press never leaves the keyboard on a control, or on the window when the press rebuilt
// the bar: the window makes a clicked control first responder before its `mouseDown`, and each
// `mouseDown` notes its window and ends with `handKeyboardBackAfterPress(in:)`, which gives the
// keyboard to the canvas or its open text session, so tool keys, Esc, the editor's menu commands
// and a text session's ⌘A, ⌘C and ⌘V keep working after a click.

/// The options bar's keyboard rules.
enum OptionKeyboard {
    /// Whether Tab reaches a control that is not a text field: System
    /// Settings' Keyboard navigation. Probes replace it.
    static var reachesControls: () -> Bool = { NSApp.isFullKeyboardAccessEnabled }

    /// Links `views` into one Tab ring in order; with fewer than two, the one
    /// view's `nextKeyView` is cleared.
    static func chain(_ views: [NSView]) {
        guard views.count >= 2 else {
            views.first?.nextKeyView = nil
            return
        }
        for (index, view) in views.enumerated() {
            view.nextKeyView = views[(index + 1) % views.count]
        }
    }

    /// Space, Return or Enter: the keys that press a focused control.
    static func isPressKey(_ event: NSEvent) -> Bool {
        [49, 36, 76].contains(event.keyCode)
    }

    /// An option control's `canBecomeKeyView`: it takes focus, shows, and
    /// Tab reaches controls.
    static func canBecomeKeyView(_ view: NSView) -> Bool {
        view.acceptsFirstResponder && !view.isHiddenOrHasHiddenAncestor && reachesControls()
    }

    /// The focus ring's shape: the control's bounds at `radius`.
    static func drawFocusRingMask(_ view: NSView, radius: CGFloat = DS.controlRadius) {
        NSBezierPath(roundedRect: view.bounds, xRadius: radius, yRadius: radius).fill()
    }

    /// The keys every control shares: a press key runs `press`, Esc gives
    /// the keyboard to the window. False for any other key.
    static func handle(_ event: NSEvent, in view: NSView, press: () -> Void) -> Bool {
        if isPressKey(event) {
            press()
            return true
        }
        if event.keyCode == 53 {
            view.window?.makeFirstResponder(nil)
            return true
        }
        return false
    }
}

extension OptionControl {
    var focusView: NSView { self }
}

extension NSView {
    /// Undoes the first-responder change a click made before this view's
    /// `mouseDown`, once the press has run; `window` is this view's window
    /// from before the press. In an editor window the open text session takes
    /// the keyboard back, else the canvas (the target
    /// `EditorWindow.handKeyToCanvas` picks). Either keeps the editor in the
    /// responder chain, so ⌘V reaches the session and the editor's menu
    /// commands validate and run; a chain that started at the window would
    /// skip the editor. Outside an editor (the More popover) the window takes
    /// it. It acts while this view holds the keyboard, or when the press took
    /// this view out of `window` (Expand rebuilds the bar) and AppKit gave the
    /// keyboard to the window; nothing when the press put it anywhere else.
    func handKeyboardBackAfterPress(in window: NSWindow?) {
        guard let window else { return }
        let holder = window.firstResponder
        guard holder === self || (holder === window && self.window !== window) else { return }
        if let editor = window.contentViewController as? EditorViewController {
            let target: NSView = editor.canvas.activeTextView ?? editor.canvas
            if window.makeFirstResponder(target) { return }
        }
        window.makeFirstResponder(nil)
    }
}

// MARK: - Pop-up

extension OptionPopupControl {
    override var acceptsFirstResponder: Bool { isActive }
    override var canBecomeKeyView: Bool { OptionKeyboard.canBecomeKeyView(self) }
    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { OptionKeyboard.drawFocusRingMask(self) }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 125 {
            showMenu()
            return
        }
        if !OptionKeyboard.handle(event, in: self, press: showMenu) { super.keyDown(with: event) }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func isAccessibilityEnabled() -> Bool { isActive }
    override func accessibilityRole() -> NSAccessibility.Role? { .popUpButton }
    override func accessibilityValue() -> Any? { shownTitle }
    override func accessibilityPerformPress() -> Bool { showMenuIfActive() }
    override func accessibilityPerformShowMenu() -> Bool { showMenuIfActive() }

    private func showMenuIfActive() -> Bool {
        guard isActive else { return false }
        showMenu()
        return true
    }
}

// MARK: - Checkbox

extension OptionCheckboxControl {
    override var acceptsFirstResponder: Bool { isActive }
    override var canBecomeKeyView: Bool { OptionKeyboard.canBecomeKeyView(self) }
    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { OptionKeyboard.drawFocusRingMask(self) }

    override func keyDown(with event: NSEvent) {
        if !OptionKeyboard.handle(event, in: self, press: toggle) { super.keyDown(with: event) }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func isAccessibilityEnabled() -> Bool { isActive }
    override func accessibilityRole() -> NSAccessibility.Role? { .checkBox }
    override func accessibilityValue() -> Any? { NSNumber(value: isOn ? 1 : 0) }

    override func accessibilityPerformPress() -> Bool {
        guard isActive else { return false }
        toggle()
        return true
    }
}

// MARK: - Segmented

extension OptionSegmentedControl {
    override var acceptsFirstResponder: Bool { isActive }
    override var canBecomeKeyView: Bool { OptionKeyboard.canBecomeKeyView(self) }
    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { OptionKeyboard.drawFocusRingMask(self) }

    /// A one-cell control is a toggle (the Text tool's Italic): a press key
    /// flips it. A group moves its selection with Left and Right.
    override func keyDown(with event: NSEvent) {
        if segments.count == 1 {
            if !OptionKeyboard.handle(event, in: self, press: { select(0) }) {
                super.keyDown(with: event)
            }
            return
        }
        switch event.keyCode {
        case 123: selectEnabled(from: selectedIndex, step: -1)
        case 124: selectEnabled(from: selectedIndex, step: 1)
        case 53: window?.makeFirstResponder(nil)
        default: super.keyDown(with: event)
        }
    }

    /// Selects the first enabled cell past `index` in the direction of
    /// `step`; nothing when there is none before the end.
    private func selectEnabled(from index: Int, step: Int) {
        var next = index + step
        while segments.indices.contains(next) {
            if cellIsEnabled(next) {
                select(next)
                return
            }
            next += step
        }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func isAccessibilityEnabled() -> Bool { isActive }

    override func accessibilityRole() -> NSAccessibility.Role? {
        segments.count == 1 ? .checkBox : .radioGroup
    }

    override func accessibilityValue() -> Any? {
        segments.count == 1 ? NSNumber(value: selectedIndex == 0 ? 1 : 0) : nil
    }

    override func accessibilityChildren() -> [Any]? {
        segments.count == 1 ? nil : segmentElements
    }

    override func accessibilityPerformPress() -> Bool {
        guard segments.count == 1, isActive, cellIsEnabled(0) else { return false }
        select(0)
        return true
    }
}

/// One cell of a segmented group as a radio button: its tooltip is its
/// label, and a press selects it as a click does.
final class OptionSegmentElement: NSAccessibilityElement {
    private weak var control: OptionSegmentedControl?
    private let index: Int

    init(control: OptionSegmentedControl, index: Int) {
        self.control = control
        self.index = index
        super.init()
    }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .radioButton }
    override func accessibilityParent() -> Any? { control }

    override func accessibilityLabel() -> String? {
        guard let control, control.segments.indices.contains(index) else { return nil }
        return control.segments[index].tooltip
    }

    override func accessibilityValue() -> Any? {
        NSNumber(value: control?.selectedIndex == index ? 1 : 0)
    }

    override func isAccessibilityEnabled() -> Bool {
        guard let control else { return false }
        return control.isActive && control.cellIsEnabled(index)
    }

    override func accessibilityFrame() -> NSRect {
        guard let control else { return .zero }
        return NSAccessibility.screenRect(fromView: control, rect: control.cellRect(index))
    }

    override func accessibilityPerformPress() -> Bool {
        guard isAccessibilityEnabled(), let control else { return false }
        control.select(index)
        return true
    }
}

// MARK: - Swatch

extension OptionSwatchControl {
    override var acceptsFirstResponder: Bool { isActive }
    override var canBecomeKeyView: Bool { OptionKeyboard.canBecomeKeyView(self) }
    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { OptionKeyboard.drawFocusRingMask(self) }

    override func keyDown(with event: NSEvent) {
        if !OptionKeyboard.handle(event, in: self, press: openPicker) { super.keyDown(with: event) }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func isAccessibilityEnabled() -> Bool { isActive }
    override func accessibilityRole() -> NSAccessibility.Role? { .colorWell }
    override func accessibilityValue() -> Any? { Self.spokenColor(color) }

    override func accessibilityPerformPress() -> Bool {
        guard isActive else { return false }
        openPicker()
        return true
    }

    /// "#RRGGBB" in sRGB, with ", NN% opacity" when the colour is not opaque.
    static func spokenColor(_ color: NSColor) -> String {
        guard let srgb = color.usingColorSpace(.sRGB) else { return "" }
        let byte = { (value: CGFloat) in Int((min(max(value, 0), 1) * 255).rounded()) }
        let hex = String(format: "#%02X%02X%02X", byte(srgb.redComponent),
                         byte(srgb.greenComponent), byte(srgb.blueComponent))
        let alpha = min(max(srgb.alphaComponent, 0), 1)
        guard alpha < 1 else { return hex }
        return hex + ", \(Int((alpha * 100).rounded()))% opacity"
    }
}

// MARK: - Button

extension OptionButtonControl {
    override var acceptsFirstResponder: Bool { isActive }
    override var canBecomeKeyView: Bool { OptionKeyboard.canBecomeKeyView(self) }
    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { OptionKeyboard.drawFocusRingMask(self) }

    override func keyDown(with event: NSEvent) {
        if !OptionKeyboard.handle(event, in: self, press: press) { super.keyDown(with: event) }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func isAccessibilityEnabled() -> Bool { isActive }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }

    override func accessibilityPerformPress() -> Bool {
        guard isActive else { return false }
        press()
        return true
    }
}

// MARK: - Read-only controls

extension OptionDisplayControl {
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .staticText }
    override func accessibilityValue() -> Any? { text }
}

extension OptionGradientStrip {
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .image }
}

// MARK: - More

extension MoreButton {
    override var acceptsFirstResponder: Bool { true }
    override var canBecomeKeyView: Bool { OptionKeyboard.canBecomeKeyView(self) }
    override var focusRingMaskBounds: NSRect { bounds }

    override func drawFocusRingMask() {
        OptionKeyboard.drawFocusRingMask(self, radius: DS.buttonRadius)
    }

    override func keyDown(with event: NSEvent) {
        if !OptionKeyboard.handle(event, in: self, press: { onPress?() }) {
            super.keyDown(with: event)
        }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func isAccessibilityEnabled() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityLabel() -> String? { "More options" }

    override func accessibilityPerformPress() -> Bool {
        guard let onPress else { return false }
        onPress()
        return true
    }
}
