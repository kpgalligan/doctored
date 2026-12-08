import AppKit

/// The Assistant panel's message field: a bordered, plain-text text view that wraps and grows
/// with its text up to `maxLines` lines, then scrolls. Return (or Enter) submits; Shift- or
/// Option-Return inserts a line; while an input method holds marked text, Return goes to it.
final class AssistantInputField: NSView {
    static let maxLines = 5
    /// The height of one line: the bordered field the panel always had.
    private static let minHeight: CGFloat = 26
    private static let border: CGFloat = 1

    let textView: AssistantInputTextView
    private let scrollView = NSScrollView()
    private var heightConstraint: NSLayoutConstraint?
    private var fittedWidth: CGFloat = -1
    /// The field's own typing undo (`undoManager(for:)`). In a document window the window's
    /// undo manager is the document's, whose Undo must reach the last image edit and whose
    /// steps are history transitions, never this field's typing.
    private let typingUndo = UndoManager()

    /// Setting the text replaces it outright, so the typing steps before it, whose ranges
    /// name the old text, are dropped.
    var string: String {
        get { textView.string }
        set {
            typingUndo.removeAllActions()
            textView.string = newValue
            textView.needsDisplay = true
            refit()
        }
    }

    var onSubmit: (() -> Void)? {
        get { textView.onSubmit }
        set { textView.onSubmit = newValue }
    }

    init(placeholder: String) {
        // TextKit 1, so the layout manager measures the text for `refit`.
        let storage = NSTextStorage()
        let layout = NSLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(
            size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.addTextContainer(container)
        textView = AssistantInputTextView(frame: .zero, textContainer: container)
        super.init(frame: NSRect(x: 0, y: 0, width: 200, height: Self.minHeight))

        wantsLayer = true
        layer?.backgroundColor = NSColor.textBackgroundColor.cgColor
        layer?.borderWidth = Self.border
        layer?.borderColor = DS.borderStrong.cgColor
        layer?.cornerRadius = DS.fieldRadius

        textView.placeholder = placeholder
        textView.isRichText = false
        textView.importsGraphics = false
        textView.allowsUndo = true
        textView.drawsBackground = false
        textView.font = DS.sans(13)
        textView.textColor = DS.textStrong
        textView.typingAttributes = [.font: DS.sans(13), .foregroundColor: DS.textStrong]
        textView.textContainerInset = NSSize(width: 2, height: 4)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.minSize = .zero
        textView.maxSize = NSSize(
            width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.delegate = self

        scrollView.frame = bounds.insetBy(dx: Self.border, dy: Self.border)
        scrollView.autoresizingMask = [.width, .height]
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        textView.frame = NSRect(origin: .zero, size: scrollView.contentSize)
        scrollView.documentView = textView
        addSubview(scrollView)

        let height = heightAnchor.constraint(equalToConstant: Self.minHeight)
        height.isActive = true
        heightConstraint = height
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("AssistantInputField does not support NSCoder")
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer?.backgroundColor = NSColor.textBackgroundColor.cgColor
            layer?.borderColor = DS.borderStrong.cgColor
        }
    }

    /// The text wraps to the new width, so its height follows.
    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        if abs(newSize.width - fittedWidth) > 0.5 {
            fittedWidth = newSize.width
            refit()
        }
    }

    /// The laid-out text's height plus the insets and border: at least one line
    /// (`minHeight`), at most `maxLines`, past which the scroller shows.
    private func refit() {
        guard let heightConstraint, let layout = textView.layoutManager,
            let container = textView.textContainer, let font = textView.font
        else { return }
        layout.ensureLayout(for: container)
        let line = layout.defaultLineHeight(for: font)
        let used = max(layout.usedRect(for: container).height, line)
        let chrome = textView.textContainerInset.height * 2 + Self.border * 2
        let height = max(Self.minHeight, min(used, line * CGFloat(Self.maxLines)) + chrome)
        if heightConstraint.constant != height { heightConstraint.constant = height }
    }
}

extension AssistantInputField: NSTextViewDelegate {
    func textDidChange(_ notification: Notification) {
        refit()
    }

    func undoManager(for view: NSTextView) -> UndoManager? {
        typingUndo
    }
}

/// The field's text view: Return submits, and it draws the placeholder while empty.
final class AssistantInputTextView: NSTextView {
    var onSubmit: (() -> Void)?
    var placeholder = "" {
        didSet { needsDisplay = true }
    }

    override init(frame frameRect: NSRect, textContainer container: NSTextContainer?) {
        super.init(frame: frameRect, textContainer: container)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("AssistantInputTextView does not support NSCoder")
    }

    override func keyDown(with event: NSEvent) {
        // 36 is Return, 76 the keypad's Enter.
        guard event.keyCode == 36 || event.keyCode == 76, !hasMarkedText() else {
            super.keyDown(with: event)
            return
        }
        let modifiers = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if !modifiers.intersection([.shift, .option]).isEmpty {
            insertNewlineIgnoringFieldEditor(nil)
        } else {
            onSubmit?()
        }
    }

    override func didChangeText() {
        super.didChangeText()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty, !placeholder.isEmpty else { return }
        let padding = textContainer?.lineFragmentPadding ?? 0
        let origin = textContainerOrigin
        NSAttributedString(
            string: placeholder,
            attributes: [.font: font ?? DS.sans(13), .foregroundColor: DS.textFaint]
        ).draw(at: NSPoint(x: origin.x + padding, y: origin.y))
    }
}
