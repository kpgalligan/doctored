import AppKit

/// The card `makeSheetView` builds (Sheets.swift), which names its sheet's
/// window after its heading.
///
/// `presentAsSheet` gives a sheet a window whose title is bound to the
/// presented controller's `title`, and the controllers built on this card
/// set none, so the window read "Untitled". When the card arrives in a window
/// whose content view controller owns it and has no title of its own, the
/// card gives that controller its heading. A window with no content view
/// controller (`ModalCardWindowController`, `BackgroundWork`'s panel) sets
/// its own title and is left alone, as is a controller that already has one.
final class SheetCardView: NSView {
    /// The heading the card shows, or nil for a card without one.
    let sheetTitle: String?
    /// The card's width constraint, set once by `makeSheetView`.
    var widthPin: NSLayoutConstraint?

    /// The card's width: setting it moves `widthPin` and the frame's width together (Color
    /// Range's wells follow the editor window).
    var cardWidth: CGFloat {
        get { widthPin?.constant ?? frame.width }
        set {
            widthPin?.constant = newValue
            setFrameSize(NSSize(width: newValue, height: frame.height))
        }
    }

    /// `makeSheetView` sizes the card to its content once its constraints are in.
    init(width: CGFloat, title: String?) {
        sheetTitle = title
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: 0))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("SheetCardView does not support NSCoder")
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard let sheetTitle, let controller = window?.contentViewController,
              controller.title?.isEmpty ?? true, controller.isViewLoaded,
              isDescendant(of: controller.view)
        else { return }
        controller.title = sheetTitle
    }
}
