import AppKit

/// A colour well whose click opens the app's Color Picker (`ColorPickerSheetController`) as a
/// sheet over the view controller that holds it, rather than the shared macOS Colors panel. The
/// picker's System Colors… activates the well itself, so the panel then drives it live exactly as
/// a plain well's click does. Every dialog well uses one (Fill, Stroke, the fill layers, the
/// shared stop editor, Channel Options, Proof Setup, the adjustment sheets' colour rows, the
/// Color Table); `presentPicker(over:…)` opens the same picker for a swatch that is not a well
/// (the Layer Style panes' colour rows).
///
/// The well stays an `NSColorWell` with its own target and action: OK sets `color` to the
/// picker's AUTHORED sRGB colour, with the well's own alpha kept, and sends the action from the
/// well, so whoever is bound to it reads the colour as it reads any other change (a panel drag,
/// or a caller that sets `color` and sends the action itself, as the demo driver's `pick` does)
/// and converts it once into its own numbers. On a CMYK document `pickedInk` holds the exact ink
/// the picker returned while that action runs.
///
/// No document edit happens here: the well's binding makes it, so the binding's own undo and
/// agent rules apply.
final class PickerColorWell: NSColorWell {
    /// The picker sheet's title, naming the swatch it edits.
    var pickerTitle = "Color Picker"
    /// Asked at each opening; nil, or a nil answer, hides the C/M/Y/K fields.
    var cmykContext: (() -> PickerCmykContext?)?
    /// Set only while a pick's action runs: the exact ink the picker returned on a CMYK document.
    private(set) var pickedInk: CmykInk?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("PickerColorWell does not support NSCoder")
    }

    /// A click opens the picker; `super` is never called, so the shared panel stays where it is.
    override func mouseDown(with event: NSEvent) {
        openPicker()
    }

    override func performClick(_ sender: Any?) {
        openPicker()
    }

    /// Leaving its window (the sheet closing) lets the shared panel go, should System Colors…
    /// have bound it to this well.
    override func viewWillMove(toWindow newWindow: NSWindow?) {
        if newWindow == nil { deactivate() }
        super.viewWillMove(toWindow: newWindow)
    }

    /// Presents the picker over the nearest view controller up the responder chain; beeps when
    /// the well is disabled or none holds it.
    func openPicker() {
        guard isEnabled, let host = Self.host(of: self) else {
            NSSound.beep()
            return
        }
        host.presentAsSheet(ColorPickerSheetController(
            title: pickerTitle, color: color, intensity: nil, cmyk: cmykContext?(),
            onCommit: { [weak self] picked, ink in self?.picked(picked, ink: ink) },
            onSystemColors: { [weak self] in self?.activate(true) }))
    }

    /// OK: the colour (at the well's alpha) and the ink go to the well's own action, as a panel
    /// change does.
    private func picked(_ picked: NSColor, ink: CmykInk?) {
        pickedInk = ink
        defer { pickedInk = nil }
        color = Self.keepingAlpha(of: color, picked)
        sendAction(action, to: target)
    }

    /// The nearest view controller up `view`'s responder chain: the sheet or dialog holding it.
    static func host(of view: NSView) -> NSViewController? {
        var responder: NSResponder? = view.nextResponder
        while let current = responder {
            if let controller = current as? NSViewController { return controller }
            responder = current.nextResponder
        }
        return nil
    }

    /// The picker for a swatch that is not a well (a Layer Style pane's colour row), over the view
    /// controller holding `view`: SDR, no C/M/Y/K fields. `onCommit` gets the pick with `color`'s
    /// alpha. False when no view controller holds `view`.
    static func presentPicker(over view: NSView, title: String, color: NSColor,
                              onCommit: @escaping (NSColor) -> Void,
                              onSystemColors: @escaping () -> Void) -> Bool {
        guard let host = host(of: view) else { return false }
        host.presentAsSheet(ColorPickerSheetController(
            title: title, color: color, intensity: nil, cmyk: nil,
            onCommit: { picked, _ in onCommit(keepingAlpha(of: color, picked)) },
            onSystemColors: onSystemColors))
        return true
    }

    /// `picked` at `source`'s alpha; an alpha of 0 reads as opaque, so a pick is never invisible.
    private static func keepingAlpha(of source: NSColor, _ picked: NSColor) -> NSColor {
        let alpha = source.alphaComponent
        return picked.withAlphaComponent(alpha > 0 ? alpha : 1)
    }
}
