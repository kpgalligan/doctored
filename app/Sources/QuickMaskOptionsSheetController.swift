import AppKit

/// Select ▸ Quick Mask Options…: the rubylith's side (Color Indicates), colour and opacity.
/// Display only — Brush still adds to the selection and Eraser removes from it — and app-wide, so
/// Apply hands the tint to `onApply`, which writes the view preference every window draws; no undo
/// step and no live preview.
final class QuickMaskOptionsSheetController: NSViewController {
    private let tint: QuickMaskTint
    private let onApply: (QuickMaskTint) -> Void

    private let maskedRadio = NSButton(
        radioButtonWithTitle: "Masked Areas", target: nil, action: nil)
    private let selectedRadio = NSButton(
        radioButtonWithTitle: "Selected Areas", target: nil, action: nil)
    private let colorWell = PickerColorWell(frame: .zero)
    private let opacitySlider = NSSlider(value: 50, minValue: 0, maxValue: 100, target: nil, action: nil)
    private let opacityField = NSTextField(string: "50")

    init(tint: QuickMaskTint, onApply: @escaping (QuickMaskTint) -> Void) {
        self.tint = tint
        self.onApply = onApply
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("QuickMaskOptionsSheetController does not support NSCoder")
    }

    override func loadView() {
        for radio in [maskedRadio, selectedRadio] {
            radio.target = self
            radio.action = #selector(sideChanged(_:))
            radio.font = DS.sans(13)
        }
        maskedRadio.setAccessibilityIdentifier("quick-mask-options-masked")
        selectedRadio.setAccessibilityIdentifier("quick-mask-options-selected")
        maskedRadio.state = tint.marksSelected ? .off : .on
        selectedRadio.state = tint.marksSelected ? .on : .off
        let side = NSStackView(views: [maskedRadio, selectedRadio])
        side.orientation = .horizontal
        side.spacing = 14

        colorWell.color = tint.color
        colorWell.pickerTitle = "Color Picker (Quick Mask Color)"
        colorWell.setAccessibilityIdentifier("quick-mask-options-color")
        colorWell.widthAnchor.constraint(equalToConstant: 54).isActive = true
        colorWell.heightAnchor.constraint(equalToConstant: 22).isActive = true

        opacitySlider.doubleValue = tint.opacity * 100
        opacitySlider.isContinuous = true
        opacitySlider.target = self
        opacitySlider.action = #selector(sliderChanged(_:))
        opacitySlider.setAccessibilityIdentifier("quick-mask-options-opacity")
        opacitySlider.widthAnchor.constraint(equalToConstant: 170).isActive = true

        let formatter = NumberFormatter()
        formatter.numberStyle = .none
        formatter.allowsFloats = true
        formatter.maximumFractionDigits = 12
        formatter.minimum = 0
        formatter.maximum = 100
        opacityField.formatter = formatter
        opacityField.stringValue = Self.opacityText(opacitySlider.doubleValue)
        opacityField.target = self
        opacityField.action = #selector(fieldChanged(_:))
        opacityField.setAccessibilityIdentifier("quick-mask-options-opacity-field")
        opacityField.widthAnchor.constraint(equalToConstant: 56).isActive = true
        DSField.style(opacityField)

        let opacityRow = NSStackView(views: [opacitySlider, opacityField])
        opacityRow.orientation = .horizontal
        opacityRow.spacing = 10

        let grid = NSGridView(views: [
            [fieldLabel("Color Indicates:"), side],
            [fieldLabel("Color:"), colorWell],
            [fieldLabel("Opacity:"), opacityRow],
        ])
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 106

        let cancelButton = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        let applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        view = makeSheetView(
            title: "Quick Mask Options",
            hint: "The tint Quick Mask draws over the image. Display only: Brush adds to the "
                + "selection and Eraser removes from it whichever area the colour marks.",
            content: grid,
            buttonRow: makeButtonRow(
                cancel: cancelButton, apply: applyButton,
                leading: [sheetFootnote("every window, no undo step")]))
    }

    @objc private func sideChanged(_ sender: Any?) {
        guard let sender = sender as? NSButton else { return }
        maskedRadio.state = sender === maskedRadio ? .on : .off
        selectedRadio.state = sender === selectedRadio ? .on : .off
    }

    private static func opacityText(_ percent: Double) -> String { String(format: "%.8g", percent) }

    @objc private func sliderChanged(_ sender: Any?) {
        opacityField.stringValue = Self.opacityText(opacitySlider.doubleValue)
    }

    @objc private func fieldChanged(_ sender: Any?) {
        opacitySlider.doubleValue = min(max(opacityField.doubleValue, 0), 100)
        opacityField.stringValue = Self.opacityText(opacitySlider.doubleValue)
    }

    @objc private func applyClicked(_ sender: Any?) {
        // A value typed into the Opacity field without Return reaches the slider
        // (`fieldChanged`) before Apply reads it: a button press leaves the first
        // responder where it is (FadeSheetController's rule).
        view.window?.makeFirstResponder(nil)
        let (red, green, blue) = QuickMaskTint.bytes(colorWell.color)
        let tint = QuickMaskTint(
            red: red, green: green, blue: blue, opacity: opacitySlider.doubleValue / 100,
            marksSelected: selectedRadio.state == .on)
        dismiss(self)
        onApply(tint)
    }

    @objc private func cancelClicked(_ sender: Any?) {
        dismiss(self)
    }
}
