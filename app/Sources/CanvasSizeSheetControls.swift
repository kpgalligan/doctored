import AppKit

// Image ▸ Canvas Size…'s controls beyond the sheet's wiring (`CanvasSizeSheetController` in
// `CanvasSizeSheetController.swift`): the anchor cells as accessibility radio buttons named for their anchor,
// and the Width/Height entry with its Relative mode and New size line.

extension CanvasAnchor {
    /// The cell this anchor takes in the 3 × 3 grid, 0-based from the top-left: its fractions
    /// times two, so the grid keeps no table of its own.
    var cell: (col: Int, row: Int) {
        (Int(fractions.x * 2), Int(fractions.y * 2))
    }

    /// The anchor in grid cell (col, row); nil off the 3 × 3 grid.
    init?(col: Int, row: Int) {
        guard let anchor = CanvasAnchor.allCases.first(where: { $0.cell == (col, row) }) else {
            return nil
        }
        self = anchor
    }

    /// The cell's identifier: `canvas-size-anchor-` and the `canvas_size` tool's name.
    var cellIdentifier: String { "canvas-size-anchor-\(rawValue)" }

    /// What VoiceOver reads for the cell: "Anchor top left", "Anchor center".
    var cellLabel: String { "Anchor " + rawValue.replacingOccurrences(of: "-", with: " ") }
}

/// One cell of Canvas Size's anchor grid. Its title is a glyph (a dot, an arrow or nothing), so
/// accessibility reads it as a radio button labelled with its anchor, chosen or not.
final class CanvasAnchorCell: NSButton {
    let anchor: CanvasAnchor
    /// Whether this cell is the grid's anchor; `AnchorGridView.refreshCells` sets it.
    var isChosen = false

    init(col: Int, row: Int, target: AnyObject, action: Selector) {
        anchor = CanvasAnchor(col: col, row: row) ?? .center
        super.init(frame: .zero)
        title = ""
        self.target = target
        self.action = action
        translatesAutoresizingMaskIntoConstraints = false
        tag = row * 3 + col
        identifier = NSUserInterfaceItemIdentifier(anchor.cellIdentifier)
        setAccessibilityIdentifier(anchor.cellIdentifier)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("CanvasAnchorCell does not support NSCoder")
    }

    override func accessibilityRole() -> NSAccessibility.Role? { .radioButton }

    override func accessibilityLabel() -> String? { anchor.cellLabel }

    override func accessibilityValue() -> Any? { NSNumber(value: isChosen ? 1 : 0) }

    override func isAccessibilitySelected() -> Bool { isChosen }
}

/// Canvas Size's Width and Height in either mode, the Relative box and the New size line.
///
/// Absolute, the mode at open: each field is the new side. Relative: each field is added to the
/// current side, a negative value trims and 0 keeps it, so a border is typed as its width rather
/// than as a total. Switching modes converts what is typed, so the resulting size does not move.
/// Each axis is bounded by the larger of the per-axis maximum and its own current side: the core
/// caps only width × height, so a side already past 20,000 px (a document opened or sized over
/// MCP) can be kept or trimmed. The 100 MP and channel-budget refusals stay the sheet's, on the
/// resulting size.
final class CanvasSizeEntry: NSObject, NSTextFieldDelegate {
    /// The per-axis maximum: `PrintSize`'s, the one home of that number.
    static let maximumSide = PrintSize.maxPixelsPerAxis

    /// An axis's bound: the per-axis maximum, or the current side when it is already larger.
    static func axisMaximum(current: Int) -> Int {
        max(maximumSide, current)
    }

    let relativeCheckbox = NSButton(checkboxWithTitle: "Relative", target: nil, action: nil)
    let newSizeLabel = NSTextField(labelWithString: "")

    private let widthField: NSTextField
    private let heightField: NSTextField
    private let currentWidth: Int
    private let currentHeight: Int

    init(widthField: NSTextField, heightField: NSTextField, currentWidth: Int, currentHeight: Int) {
        self.widthField = widthField
        self.heightField = heightField
        self.currentWidth = currentWidth
        self.currentHeight = currentHeight
        super.init()
        relativeCheckbox.state = .off
        relativeCheckbox.identifier = NSUserInterfaceItemIdentifier("canvas-size-relative")
        relativeCheckbox.toolTip =
            "Width and Height are added to the current size; a negative value trims."
        relativeCheckbox.target = self
        relativeCheckbox.action = #selector(relativeChanged(_:))
        newSizeLabel.identifier = NSUserInterfaceItemIdentifier("canvas-size-new-size")
        newSizeLabel.font = DS.mono(12)
        newSizeLabel.textColor = DS.textMuted
        newSizeLabel.maximumNumberOfLines = 1
        newSizeLabel.lineBreakMode = .byTruncatingTail
        for (field, current) in axes {
            field.formatter = formatter(current: current, relative: false)
            field.integerValue = current
            field.delegate = self
        }
        refreshLine()
    }

    var isRelative: Bool { relativeCheckbox.state == .on }

    /// The size Apply makes: the typed sides (plus the current ones when Relative); nil when a
    /// field does not parse or a side falls outside 1 to its axis's bound.
    var resultingSize: (width: Int, height: Int)? {
        guard let width = resultingSide(widthField, current: currentWidth),
              let height = resultingSide(heightField, current: currentHeight) else { return nil }
        return (width, height)
    }

    /// Converts what both fields hold into the new mode, so the resulting size does not move: on,
    /// typed − current (0 for a field that does not parse); off, current + typed (the current
    /// side for one that does not parse).
    @objc func relativeChanged(_ sender: NSButton) {
        let relative = isRelative
        for (field, current) in axes {
            let typed = parsed(field)
            _ = field.abortEditing()
            field.formatter = formatter(current: current, relative: relative)
            let converted: Int
            if relative {
                converted = typed.map { $0 - current } ?? 0
            } else {
                converted = typed.map { current + $0 } ?? current
            }
            field.objectValue = NSNumber(value: converted)
        }
        refreshLine()
    }

    func controlTextDidChange(_ obj: Notification) {
        refreshLine()
    }

    private var axes: [(field: NSTextField, current: Int)] {
        [(widthField, currentWidth), (heightField, currentHeight)]
    }

    /// The field's integer formatter: the new side, 1 to the axis's bound; Relative, the change,
    /// 1 − current to bound − current, shown with its sign ("+40", "-20", "0") and read with or
    /// without the plus.
    private func formatter(current: Int, relative: Bool) -> NumberFormatter {
        let bound = Self.axisMaximum(current: current)
        let formatter = NumberFormatter()
        formatter.numberStyle = .none
        formatter.allowsFloats = false
        if relative {
            formatter.minimum = NSNumber(value: 1 - current)
            formatter.maximum = NSNumber(value: bound - current)
            formatter.positivePrefix = "+"
            formatter.zeroSymbol = "0"
            formatter.isLenient = true
        } else {
            formatter.minimum = 1
            formatter.maximum = NSNumber(value: bound)
        }
        return formatter
    }

    /// The field's text — the field editor's while it is being edited — through its own
    /// formatter; nil when it does not parse or lies outside the formatter's range.
    private func parsed(_ field: NSTextField) -> Int? {
        let text = (field.currentEditor()?.string ?? field.stringValue)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, let formatter = field.formatter as? NumberFormatter,
              let number = formatter.number(from: text) else { return nil }
        return number.intValue
    }

    private func resultingSide(_ field: NSTextField, current: Int) -> Int? {
        guard let typed = parsed(field) else { return nil }
        let side = isRelative ? current + typed : typed
        return (1...Self.axisMaximum(current: current)).contains(side) ? side : nil
    }

    /// "New size: W × H px", or which side is out of range and its bound, the width named first.
    /// The longest error, for any bound under 1,000,000, is 34 characters (about 245 pt in
    /// `DS.mono(12)`), inside the grid's 258 pt value column; the tooltip always repeats the text.
    private func refreshLine() {
        let text: String
        if let size = resultingSize {
            text = "New size: \(size.width) × \(size.height) px"
            newSizeLabel.textColor = DS.textMuted
        } else {
            let widthFails = resultingSide(widthField, current: currentWidth) == nil
            let (axis, current) = widthFails ? ("width", currentWidth) : ("height", currentHeight)
            let bound = Self.axisMaximum(current: current)
                .formatted(.number.locale(Locale(identifier: "en_US")))
            text = "New \(axis) must be 1 to \(bound) px"
            newSizeLabel.textColor = DS.warningText
        }
        newSizeLabel.stringValue = text
        newSizeLabel.toolTip = text
    }
}
