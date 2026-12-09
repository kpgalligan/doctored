import AppKit

/// The Command Palette's list: the row under a moving pointer is the
/// selected row, and a click runs the row it was pressed and released on.
///
/// Hover moves the SELECTION rather than drawing a second highlight, so the
/// row a click would run and the row Return would run are always the same
/// row, and the list never shows two marks at once. Only real pointer
/// movement moves it: a row that slides under a resting pointer (the list
/// was re-filtered by a keystroke, or the card was opened over the pointer)
/// leaves the typed selection alone, which is what `restingPointer` is for.
///
/// The query field keeps the keyboard throughout: a press never calls
/// `super`, so the table neither takes first responder nor runs its own
/// mouse-tracking loop, and the pick happens on the release.
final class CommandPaletteTableView: NSTableView {
    /// A press and release on the same row: that row.
    var onPick: ((Int) -> Void)?
    /// The pointer's last screen point the table has seen. A move event at
    /// this same point is not movement (the content moved under it), so it
    /// selects nothing. The palette sets it as it opens.
    var restingPointer: NSPoint?
    /// The row a press landed on, until its release.
    private var pressedRow: Int?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        // `.inVisibleRect` keeps the area the visible part of the table as
        // the list scrolls and resizes; `.activeInKeyWindow` because the
        // palette is key whenever it is up.
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect],
            owner: self, userInfo: nil))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("CommandPaletteTableView does not support NSCoder")
    }

    override func mouseMoved(with event: NSEvent) {
        guard let window else { return }
        let screen = window.convertPoint(toScreen: event.locationInWindow)
        guard screen != restingPointer else { return }
        restingPointer = screen
        let row = self.row(at: convert(event.locationInWindow, from: nil))
        guard row >= 0, row != selectedRow else { return }
        selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
    }

    override func mouseDown(with event: NSEvent) {
        let row = self.row(at: convert(event.locationInWindow, from: nil))
        pressedRow = row >= 0 ? row : nil
        guard row >= 0 else { return }
        selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
    }

    /// A drag selects nothing and scrolls nothing: the pick is decided by
    /// where the press and the release land.
    override func mouseDragged(with event: NSEvent) {}

    override func mouseUp(with event: NSEvent) {
        defer { pressedRow = nil }
        let row = self.row(at: convert(event.locationInWindow, from: nil))
        guard let pressed = pressedRow, row == pressed else { return }
        onPick?(row)
    }
}
