import AppKit

/// The Export sheet's options column: a label/control grid inside a scroll view of a fixed width
/// and height. The rule it keeps is that the sheet's height never follows its rows: a row that
/// shows or hides changes only the grid inside the scroll view, so the sheet neither grows nor
/// re-centres under the control just used, and a grid taller than the column scrolls. Labels sit
/// right-aligned in the sheets' 106 pt label column and every control starts at one x.
final class ExportOptionsColumn {
    /// 680 pt sheet - 2 × `sheetInset` - the 300 pt preview - the 24 pt between them.
    static let width: CGFloat = 312
    /// The column's height whatever rows show: with the title, the hint and the button row the
    /// sheet stays inside a 720 pt window (at most 668 pt of content view).
    static let height: CGFloat = 480
    /// The sheets' label column (`fieldLabel`'s doc).
    static let labelWidth: CGFloat = 106

    let view: NSScrollView
    private let grid = NSGridView(numberOfColumns: 2, rows: 0)
    /// The views each row was given, hidden with it: a hidden row collapses, but its views would
    /// still answer `isHiddenOrHasHiddenAncestor` false. Kept here rather than read back through
    /// `cell.contentView`, since an empty cell's placeholder view is never hidden.
    private var rowViews: [NSGridRow: [NSView]] = [:]

    init() {
        view = NSScrollView()
        view.translatesAutoresizingMaskIntoConstraints = false
        view.hasVerticalScroller = true
        view.autohidesScrollers = true
        view.drawsBackground = false
        view.borderType = .noBorder
        grid.rowSpacing = 8
        grid.columnSpacing = 12
        grid.yPlacement = .center
        grid.column(at: 0).width = Self.labelWidth
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 1).xPlacement = .leading
        let document = ExportOptionsDocument()
        document.translatesAutoresizingMaskIntoConstraints = false
        grid.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(grid)
        view.documentView = document
        // A required height, not a cap: the column is as tall with three rows as with twenty.
        NSLayoutConstraint.activate([
            view.widthAnchor.constraint(equalToConstant: Self.width),
            view.heightAnchor.constraint(equalToConstant: Self.height),
            document.topAnchor.constraint(equalTo: view.contentView.topAnchor),
            document.leadingAnchor.constraint(equalTo: view.contentView.leadingAnchor),
            document.trailingAnchor.constraint(equalTo: view.contentView.trailingAnchor),
            grid.topAnchor.constraint(equalTo: document.topAnchor),
            grid.leadingAnchor.constraint(equalTo: document.leadingAnchor),
            grid.trailingAnchor.constraint(lessThanOrEqualTo: document.trailingAnchor),
            grid.bottomAnchor.constraint(equalTo: document.bottomAnchor),
        ])
    }

    /// Appends a row: `label` in the label column (none for a checkbox, which carries its own
    /// title) and `control` in the control column.
    @discardableResult
    func addRow(_ label: NSTextField?, _ control: NSView) -> NSGridRow {
        let row = grid.addRow(with: [label ?? NSGridCell.emptyContentView, control])
        rowViews[row] = [label, control].compactMap { $0 }
        return row
    }

    /// Appends a row whose one view spans both columns, from the label column's leading edge.
    @discardableResult
    func addSpanningRow(_ spanning: NSView) -> NSGridRow {
        let row = grid.addRow(with: [spanning, NSGridCell.emptyContentView])
        row.mergeCells(in: NSRange(location: 0, length: 2))
        row.cell(at: 0).xPlacement = .leading
        rowViews[row] = [spanning]
        return row
    }

    /// Shows or hides `row` and the views it was given; nil (a row this sheet did not build) is
    /// left alone.
    func setShown(_ shown: Bool, _ row: NSGridRow?) {
        guard let row else { return }
        row.isHidden = !shown
        for view in rowViews[row] ?? [] { view.isHidden = !shown }
    }
}

/// The scroll view's document: flipped, so the first row sits at the top of the column.
private final class ExportOptionsDocument: NSView {
    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ExportOptionsDocument does not support NSCoder")
    }
}
