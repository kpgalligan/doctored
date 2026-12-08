import AppKit

// Levels/Threshold keep normalized Action values, Curves keep fractional historical 0…255
// coordinates.

/// Numeric controls store normalized doubles. Native codes are an explicit
/// presentation unit; switching units never changes a stored parameter.
///
/// The fields show rounded text: a code parameter `%.4f` normalized and `%.2f`
/// in native codes, a parameter that is not a code (Levels' gamma) `%.3f` in
/// both units. An unedited field keeps the exact stored value — `accept()`
/// takes the stored value for any field whose text is what it displayed — so
/// the rounding never reaches a stored parameter.
///
/// A refusal always shows its message (the status line is hidden only while
/// empty): Apply returns on a failed `accept()`, so a silent refusal would
/// leave the dialog stuck with no reason given. A `collapsible` block (Levels)
/// starts closed behind a disclosure; a refusal opens it, and closing it ends
/// the edit first and stays open while `accept()` refuses.
final class FineToneControls: NSStackView {
    struct Parameter {
        let key: String
        let title: String
        let range: ClosedRange<Double>
        var isCode = true
    }
    /// One grid row: the label "<title>:", then the next `count` parameters' fields.
    struct Row {
        let title: String
        let count: Int
    }
    let units = NSPopUpButton(frame: .zero, pullsDown: false)
    private let parameters: [Parameter]
    private let maximum: Double
    private let read: () -> [Double]
    private let write: ([Double]) -> Bool
    private var fields: [NSTextField] = []
    private var displayed: [String] = []
    private let status = NSTextField(labelWithString: "")
    private var grid: NSGridView?
    /// The collapsible block's disclosure (never persisted: every dialog opens it closed).
    private var disclosure: NSButton?

    /// `rows` nil is one row per parameter, labelled with its title; grouped
    /// rows give each field its parameter's title as a tooltip.
    init(id: String, native: Bool, parameters: [Parameter], rows: [Row]? = nil,
         collapsible: Bool = false,
         read: @escaping () -> [Double], write: @escaping ([Double]) -> Bool) {
        self.parameters = parameters; maximum = native ? 65535 : 255
        self.read = read; self.write = write
        super.init(frame: .zero)
        orientation = .vertical; alignment = .leading; spacing = 5
        units.addItems(withTitles: ["Normalized", "Native codes (\(native ? 16 : 8)-bit)"])
        units.setAccessibilityIdentifier("tone.\(id).units")
        units.target = self; units.action = #selector(unitsChanged(_:))
        var headingViews: [NSView] = [fieldLabel("Fine entry:"), units]
        if collapsible {
            let button = NSButton(title: "", target: self, action: #selector(disclosureChanged(_:)))
            button.bezelStyle = .disclosure
            button.setButtonType(.pushOnPushOff)
            button.state = .off
            button.setAccessibilityIdentifier("tone.\(id).disclosure")
            button.setAccessibilityLabel("Fine entry")
            disclosure = button
            headingViews.insert(button, at: 0)
        }
        let heading = NSStackView(views: headingViews)
        heading.spacing = 8
        addArrangedSubview(heading)
        for (index, parameter) in parameters.enumerated() {
            let field = NSTextField(string: "")
            field.font = DS.mono(12); field.alignment = .right
            field.widthAnchor.constraint(equalToConstant: 76).isActive = true
            field.setAccessibilityIdentifier("tone.\(id).\(parameter.key)")
            field.setAccessibilityLabel(parameter.title)
            if rows != nil { field.toolTip = parameter.title }
            field.tag = index; field.target = self; field.action = #selector(fieldChanged(_:))
            field.cell?.sendsActionOnEndEditing = true
            fields.append(field)
        }
        var gridRows: [[NSView]] = []
        var next = 0
        for row in rows ?? parameters.map({ Row(title: $0.title, count: 1) }) {
            let end = min(next + row.count, fields.count)
            gridRows.append([fieldLabel(row.title + ":")] + fields[next..<end].map { $0 as NSView })
            next = end
        }
        assert(next == fields.count, "FineToneControls rows must place every parameter")
        let columns = gridRows.map(\.count).max() ?? 0
        let block = AdjustmentSheet.grid(gridRows.map {
            $0 + Array(repeating: NSGridCell.emptyContentView, count: columns - $0.count)
        })
        grid = block
        addArrangedSubview(block)
        status.font = DS.sans(11); status.textColor = .systemRed
        status.setAccessibilityIdentifier("tone.\(id).error")
        addArrangedSubview(status)
        showStatus("")
        setOpen(!collapsible)
        refresh()
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("FineToneControls does not support NSCoder") }

    func refresh() {
        let values = read()
        let native = units.indexOfSelectedItem == 1
        for (index, field) in fields.enumerated() where values.indices.contains(index) {
            let code = parameters[index].isCode
            let value = values[index] * (native && code ? maximum : 1)
            field.stringValue = String(format: !code ? "%.3f" : native ? "%.2f" : "%.4f", value)
        }
        displayed = fields.map(\.stringValue)
    }

    @discardableResult func accept() -> Bool {
        if fields.map(\.stringValue) == displayed { showStatus(""); return true }
        var values: [Double] = []
        let original = read()
        for (index, field) in fields.enumerated() {
            let factor = units.indexOfSelectedItem == 1 && parameters[index].isCode ? maximum : 1
            guard let value = Double(field.stringValue), value.isFinite,
                  parameters[index].range.contains(value / factor) else {
                refuse("Enter a finite value in the displayed range.")
                return false
            }
            values.append(displayed.indices.contains(index) && field.stringValue == displayed[index] ? original[index] : value / factor)
        }
        guard write(values) else {
            refuse("Black / input points must remain below the next point.")
            return false
        }
        showStatus(""); refresh(); return true
    }

    /// Sheet `viewDidAppear` wiring: AppKit's key-view loop hands a sheet's first text field the
    /// keyboard focus, its text selected. If `window`'s first responder is the field editor of a
    /// field inside any FineToneControls, the focus is released; any other first responder is
    /// left alone.
    static func releaseInitialFocus(in window: NSWindow?) {
        guard let window, let editor = window.firstResponder as? NSText,
              let field = editor.delegate as? NSView,
              sequence(first: field, next: \.superview).contains(where: { $0 is FineToneControls })
        else { return }
        window.makeFirstResponder(nil)
    }

    /// The one status writer: hidden while empty.
    private func showStatus(_ text: String) {
        status.stringValue = text
        status.isHidden = text.isEmpty
    }

    /// A refusal's message, with a closed block opened so it can be read.
    private func refuse(_ message: String) {
        showStatus(message)
        setOpen(true)
    }

    /// Shows or hides the units, the fields and the status (the status only while it has text).
    private func setOpen(_ open: Bool) {
        disclosure?.state = open ? .on : .off
        units.isHidden = !open
        grid?.isHidden = !open
        status.isHidden = !open || status.stringValue.isEmpty
    }

    /// Closing ends a field's edit first, then stays open while `accept()` refuses.
    @objc private func disclosureChanged(_ sender: Any?) {
        guard disclosure?.state == .off else { setOpen(true); return }
        if let window, let editor = window.firstResponder as? NSText,
           let field = editor.delegate as? NSTextField, fields.contains(field) {
            window.makeFirstResponder(nil)
        }
        setOpen(!accept())
    }

    @objc private func fieldChanged(_ sender: Any?) { _ = accept() }
    @objc private func unitsChanged(_ sender: Any?) { showStatus(""); refresh() }

    static func forSliders(id: String, native: Bool, sliders: [NSSlider], changed: @escaping () -> Void) -> FineToneControls? {
        guard id == "threshold" && sliders.count == 1 else { return nil }
        return FineToneControls(id: id, native: native, parameters: [Parameter(key: "level", title: "Level", range: 0...1)],
                                read: { sliders.map(\.doubleValue) }, write: { values in
            for (index, value) in values.enumerated() { sliders[index].doubleValue = value }
            changed(); return true
        })
    }
}
