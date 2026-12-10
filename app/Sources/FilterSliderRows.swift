import AppKit

/// One slider row of a SliderSheetController: label, slider-space range, an
/// optional slider→value mapping (log-feel gamma), and a value formatter.
/// A row opts into more: `step` makes its readout a typed value with arrow
/// steps (`SliderValueField`; a typed number is a slider value, so a stepped
/// row's `map` is the identity), `heading` starts a group under it, `hints`
/// names the slider's two ends, and `pinned` lets the sheet's values hold the
/// slider, disabled, at a value of their own.
struct FilterSliderDescriptor {
    let label: String
    let sliderMin: Double
    let sliderMax: Double
    let sliderInitial: Double
    let isInteger: Bool
    /// nil: a read-only readout. Otherwise the readout takes typed values, the arrow keys move
    /// the slider by `step` (ten steps with Shift), and the slider keeps multiples of it.
    let step: Double?
    /// A `DS.microLabel` group heading above this row.
    let heading: String?
    /// Muted words under the slider's low and high ends.
    let hints: (low: String, high: String)?
    /// The sheet's mapped values → the slider-space value the row is held at, disabled; nil
    /// leaves the row free.
    let pinned: (([Double]) -> Double?)?
    let map: (Double) -> Double
    let format: (Double) -> String

    init(
        label: String, min: Double, max: Double, initial: Double,
        isInteger: Bool = false,
        step: Double? = nil, heading: String? = nil, hints: (low: String, high: String)? = nil,
        pinned: (([Double]) -> Double?)? = nil,
        map: @escaping (Double) -> Double = { $0 },
        format: @escaping (Double) -> String
    ) {
        self.label = label
        self.sliderMin = min
        self.sliderMax = max
        self.sliderInitial = initial
        self.isInteger = isInteger
        self.step = step
        self.heading = heading
        self.hints = hints
        self.pinned = pinned
        self.map = map
        self.format = format
    }

    /// This row starting at `initial` (a sheet reopened at the values it was refused at).
    func with(initial: Double) -> FilterSliderDescriptor {
        FilterSliderDescriptor(label: label, min: sliderMin, max: sliderMax, initial: initial,
                               isInteger: isInteger, step: step, heading: heading, hints: hints,
                               pinned: pinned, map: map, format: format)
    }

    /// `value` as the slider keeps it: rounded on an integer row, the nearest multiple of
    /// `step` when one is set, else unchanged. A step whose inverse is whole (0.1) divides by
    /// that inverse, so 6 tenths is the double nearest 0.6, never 6 × 0.1.
    func snapped(_ value: Double) -> Double {
        if isInteger { return value.rounded() }
        guard let step, step > 0 else { return value }
        let count = (value / step).rounded(), inverse = 1 / step
        return inverse == inverse.rounded() ? count / inverse : count * step
    }
}

/// A SliderSheetController's rows, one per descriptor: its label, its slider (180 pt) and its
/// readout. With no heading or hints anywhere they are one grid in the sheet grids' geometry
/// (the 106 pt label column); otherwise each heading starts a grid of its own under the heading,
/// and a hinted row's slider sits over its two end words with the label and readout centred on
/// the slider.
final class FilterSliderRows {
    let view: NSView
    let sliders: [NSSlider]
    /// A stepped row's is its `SliderValueField`; the others are labels.
    let readouts: [NSTextField]
    private let descriptors: [FilterSliderDescriptor]

    init(_ descriptors: [FilterSliderDescriptor], target: AnyObject, action: Selector) {
        self.descriptors = descriptors
        var sliders: [NSSlider] = [], readouts: [NSTextField] = []
        var groups: [(heading: String?, rows: [[NSView]], hinted: [Int])] = []
        for descriptor in descriptors {
            let slider = NSSlider(
                value: descriptor.sliderInitial, minValue: descriptor.sliderMin,
                maxValue: descriptor.sliderMax, target: target, action: action)
            slider.isContinuous = true
            zeroCentred(slider)
            slider.widthAnchor.constraint(equalToConstant: 180).isActive = true
            let readout: NSTextField
            if descriptor.step != nil {
                readout = SliderValueField(descriptor: descriptor, slider: slider)
            } else {
                readout = NSTextField(
                    labelWithString: descriptor.format(descriptor.map(descriptor.sliderInitial)))
                readout.font = DS.mono(12)
                readout.textColor = DS.textMuted
                readout.alignment = .right
                readout.widthAnchor.constraint(equalToConstant: 52).isActive = true
            }
            sliders.append(slider)
            readouts.append(readout)
            if groups.isEmpty || descriptor.heading != nil { groups.append((descriptor.heading, [], [])) }
            let last = groups.count - 1
            if descriptor.hints != nil { groups[last].hinted.append(groups[last].rows.count) }
            groups[last].rows.append([
                fieldLabel(descriptor.label), descriptor.hints.map { Self.hinted(slider, $0) } ?? slider,
                readout,
            ])
        }
        self.sliders = sliders
        self.readouts = readouts
        guard descriptors.contains(where: { $0.heading != nil || $0.hints != nil }) else {
            view = Self.grid(groups.first?.rows ?? [])
            return
        }
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 10
        for group in groups {
            if let heading = group.heading {
                let title = NSTextField(labelWithAttributedString: DS.microLabel(heading))
                stack.addArrangedSubview(title)
                stack.setCustomSpacing(3, after: title)
            }
            let grid = Self.grid(group.rows)
            for index in group.hinted { Self.centre(grid.row(at: index)) }
            stack.addArrangedSubview(grid)
        }
        view = stack
    }

    /// Holds each pinned row at its pin, its slider and readout disabled (a typed edit there is
    /// dropped, so it never overrides the pin), and enables every other row.
    func applyPins(_ values: [Double]) {
        for (index, descriptor) in descriptors.enumerated() {
            let pin = descriptor.pinned?(values)
            if let pin {
                (readouts[index] as? SliderValueField)?.abandonEditing()
                sliders[index].doubleValue = pin
            }
            sliders[index].isEnabled = pin == nil
            readouts[index].isEnabled = pin == nil
        }
    }

    /// Every readout from its slider, through the row's `map` and `format`.
    func showValues() {
        for (index, descriptor) in descriptors.enumerated() {
            let text = descriptor.format(descriptor.map(sliders[index].doubleValue))
            if let field = readouts[index] as? SliderValueField {
                field.show(text)
            } else {
                readouts[index].stringValue = text
            }
        }
    }

    /// Sheet `viewDidAppear` wiring: AppKit's key-view loop hands a sheet's first text field the
    /// keyboard focus, its text selected. If `window`'s first responder is a `SliderValueField`'s
    /// field editor, the focus is released (nothing was typed, so nothing commits); any other
    /// first responder is left alone.
    static func releaseInitialFocus(in window: NSWindow?) {
        guard let window, let editor = window.firstResponder as? NSText,
              let field = editor.delegate as? NSView, field is SliderValueField else { return }
        window.makeFirstResponder(nil)
    }

    /// The sheet grids' geometry: a 106 pt trailing label column, 10 pt rows, 12 pt columns.
    private static func grid(_ rows: [[NSView]]) -> NSGridView {
        let grid = NSGridView(views: rows)
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        if !rows.isEmpty {  // a sheet of accessories alone has no grid columns
            grid.column(at: 0).xPlacement = .trailing
            grid.column(at: 0).width = 106
        }
        return grid
    }

    /// `slider` over a line of its two end words, low at the left and high at the right.
    private static func hinted(_ slider: NSSlider, _ hints: (low: String, high: String)) -> NSView {
        let box = NSView()
        let low = hintLabel(hints.low), high = hintLabel(hints.high)
        high.alignment = .right
        for view in [slider, low, high] {
            view.translatesAutoresizingMaskIntoConstraints = false
            box.addSubview(view)
        }
        NSLayoutConstraint.activate([
            slider.topAnchor.constraint(equalTo: box.topAnchor),
            slider.leadingAnchor.constraint(equalTo: box.leadingAnchor),
            slider.trailingAnchor.constraint(equalTo: box.trailingAnchor),
            low.topAnchor.constraint(equalTo: slider.bottomAnchor),
            low.leadingAnchor.constraint(equalTo: box.leadingAnchor),
            low.bottomAnchor.constraint(equalTo: box.bottomAnchor),
            high.firstBaselineAnchor.constraint(equalTo: low.firstBaselineAnchor),
            high.trailingAnchor.constraint(equalTo: box.trailingAnchor),
            high.leadingAnchor.constraint(greaterThanOrEqualTo: low.trailingAnchor, constant: 8),
        ])
        return box
    }

    private static func hintLabel(_ text: String) -> NSTextField {
        let label = NSTextField(labelWithString: text)
        label.font = DS.sans(10)
        label.textColor = DS.textMuted
        return label
    }

    /// A hinted row: its label and readout centred on the slider line rather than on the cell
    /// that also holds the end words.
    private static func centre(_ row: NSGridRow) {
        guard row.numberOfCells == 3,
              let slider = row.cell(at: 1).contentView?.subviews.first as? NSSlider else { return }
        for column in [0, 2] {
            let cell = row.cell(at: column)
            guard let content = cell.contentView else { continue }
            let centred = content.centerYAnchor.constraint(equalTo: slider.centerYAnchor)
            cell.yPlacement = .none
            cell.customPlacementConstraints = [centred]
            centred.isActive = true
        }
    }
}

/// A stepped row's readout (`FilterSliderDescriptor.step`): its slider's value as text, borderless
/// in the label's look, which the user may type over or step with the arrow keys. It is its own
/// delegate. It commits only text that differs from what it last showed (`displayed`), when
/// editing ends: a field merely focused and left writes nothing, and a row typed in keeps its
/// text while another row moves. Its own slider moving always shows the slider's value.
final class SliderValueField: NSTextField, NSTextFieldDelegate {
    private let descriptor: FilterSliderDescriptor
    private let slider: NSSlider
    /// The last text `show` (or a commit) wrote.
    private var displayed = ""

    init(descriptor: FilterSliderDescriptor, slider: NSSlider) {
        self.descriptor = descriptor
        self.slider = slider
        super.init(frame: .zero)
        isBordered = false
        isBezeled = false
        drawsBackground = false
        isEditable = true
        isSelectable = true
        font = DS.mono(12)
        textColor = DS.textMuted
        alignment = .right
        usesSingleLineMode = true
        lineBreakMode = .byClipping
        cell?.isScrollable = true
        widthAnchor.constraint(equalToConstant: 58).isActive = true
        setAccessibilityIdentifier("slider-value.\(descriptor.label)")
        delegate = self
        show(descriptor.format(descriptor.map(descriptor.sliderInitial)))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("SliderValueField does not support NSCoder")
    }

    /// Shows `text` unless it is already what was shown: a row the user typed in keeps its text
    /// while another row moves. While the field is edited the text goes through the field editor
    /// (writing `stringValue` then would end the edit), all of it selected.
    func show(_ text: String) {
        guard text != displayed else { return }
        displayed = text
        write(text)
    }

    /// Ends an edit without committing it: the field editor is put back to what was shown first,
    /// and so is the cell, which kept the text it held when editing began.
    func abandonEditing() {
        guard let editor = currentEditor() else { return }
        editor.string = displayed
        abortEditing()
        stringValue = displayed
    }

    /// Commits typed text: a number (spaces, a trailing ° or %, a leading + and a − sign
    /// allowed) clamped to the slider's range and snapped, set on the slider and sent as its
    /// action; anything else beeps. Either way the field then shows the slider's value.
    func controlTextDidEndEditing(_ obj: Notification) {
        let text = stringValue
        guard text != displayed else { return }
        if let value = Self.number(text) {
            commit(value)
        } else {
            NSSound.beep()
        }
        // The edit has ended, so the cell's own value is what shows.
        displayed = descriptor.format(descriptor.map(slider.doubleValue))
        stringValue = displayed
    }

    /// The arrow keys, which the field editor receives: Up and Down move one step, with Shift
    /// ten, from the typed value when there is one, else from the slider's.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        let steps: Double
        switch commandSelector {
        case #selector(NSResponder.moveUp(_:)): steps = 1
        case #selector(NSResponder.moveDown(_:)): steps = -1
        case #selector(NSResponder.moveUpAndModifySelection(_:)): steps = 10
        case #selector(NSResponder.moveDownAndModifySelection(_:)): steps = -10
        default: return false
        }
        guard let step = descriptor.step else { return false }
        let typed = textView.string != displayed ? Self.number(textView.string) : nil
        commit((typed ?? slider.doubleValue) + steps * step)
        displayed = descriptor.format(descriptor.map(slider.doubleValue))
        textView.string = displayed
        textView.selectAll(nil)
        return true
    }

    private func commit(_ value: Double) {
        slider.doubleValue = descriptor.snapped(min(slider.maxValue, max(slider.minValue, value)))
        _ = slider.sendAction(slider.action, to: slider.target)
    }

    private func write(_ text: String) {
        if let editor = currentEditor() {
            editor.string = text
            editor.selectAll(nil)
        } else {
            stringValue = text
        }
    }

    /// `text` as a number, or nil.
    private static func number(_ text: String) -> Double? {
        var bare = text.replacingOccurrences(of: " ", with: "")
            .replacingOccurrences(of: "\u{2212}", with: "-")
        if bare.hasSuffix("°") || bare.hasSuffix("%") { bare.removeLast() }
        if bare.hasPrefix("+") { bare.removeFirst() }
        guard let value = Double(bare), value.isFinite else { return nil }
        return value
    }
}
