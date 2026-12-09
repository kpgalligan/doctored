import AppKit

// MARK: - OptionControl

/// Shared surface of the options-bar controls: a fixed intrinsic size, and a
/// `refresh()` that re-reads the descriptor closures (value and enabled
/// state). A disabled control dims to 42% and ignores input; the closures
/// stay the single source of truth — no control stores a value. `focusView`
/// is the view that takes keyboard focus and carries the accessibility label:
/// the control itself, or a field's embedded text field.
protocol OptionControl: NSView {
    func refresh()
    var focusView: NSView { get }
}

// MARK: - OptionFieldControl

/// A borderless NSTextField gives no focus callback; this one reports
/// becoming first responder so its owner can swap the formatted rest
/// display ("24 px") for the bare editable number.
private final class FocusReportingTextField: NSTextField {
    var onFocus: (() -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("FocusReportingTextField does not support NSCoder")
    }

    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        if accepted { onFocus?() }
        return accepted
    }

    /// A disabled option field stays enabled as an NSControl; it says so through `isEditable`.
    override func isAccessibilityEnabled() -> Bool { isEditable }
}

/// Numeric option field: a bordered container around an embedded borderless
/// mono field. At rest it shows the formatted value plus unit; while editing
/// it shows the bare number. Enter and end-editing commit (clamped to the
/// descriptor's range), Escape reverts. A non-empty `quick` list appends a
/// chevron zone on the right that pops a menu of those preset values. The
/// declared width is a floor: the text area widens to the widest value the
/// range can format, unit included, so a three- or four-digit value never
/// clips its unit.
final class OptionFieldControl: NSView, NSTextFieldDelegate, OptionControl {
    /// The embedded field's width: the declared width less the 7 pt
    /// margins, or the widest formatted value's, whichever is wider.
    private let textWidth: CGFloat
    private let unit: String
    private let decimals: Int
    private let lower: Double
    private let upper: Double
    private let quick: [Double]
    private let read: () -> Double
    private let write: (Double) -> Void
    private let enabled: () -> Bool
    private let onEdit: () -> Void
    /// Asked before a commit or pick of the value already shown is written
    /// (see `commitCurrentText`); nil, the default, never writes it.
    private let retyped: ((Double) -> Bool)?
    private let field = FocusReportingTextField(frame: .zero)
    private var isActive = true
    /// True while an Enter/Escape hand-off is resigning first responder, so
    /// the resulting end-editing notification doesn't commit a second time.
    private var finishing = false
    /// True once the text changed in this editing session: a commit of the
    /// value already shown is then a retyping, never a mere focus.
    private var typed = false

    /// Width the quick-pick chevron zone adds beyond the text width.
    private static let quickZoneWidth: CGFloat = 15

    init(
        width: CGFloat, unit: String, decimals: Int, min: Double, max: Double,
        quick: [Double] = [],
        read: @escaping () -> Double, write: @escaping (Double) -> Void,
        enabled: @escaping () -> Bool, onEdit: @escaping () -> Void,
        retyped: ((Double) -> Bool)? = nil
    ) {
        // The range's endpoints bound every value's formatted length (a
        // negative minimum included); +4 is the borderless cell's inset, the
        // allowance `ToolOptionsBar.microLabelWidth` makes for a label.
        let widest = [min, max].map { value in
            (String(format: "%.\(decimals)f", value) + unit)
                .size(withAttributes: [.font: DS.mono(11)]).width
        }.reduce(0, Swift.max)
        self.textWidth = Swift.max(width - 14, ceil(widest) + 4)
        self.unit = unit
        self.decimals = decimals
        self.lower = min
        self.upper = max
        self.quick = quick
        self.read = read
        self.write = write
        self.enabled = enabled
        self.onEdit = onEdit
        self.retyped = retyped
        super.init(frame: .zero)
        wantsLayer = true
        field.isBezeled = false
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = DS.mono(11)
        field.textColor = DS.textStrong
        field.usesSingleLineMode = true
        field.lineBreakMode = .byClipping
        field.delegate = self
        field.onFocus = { [weak self] in self?.beginBareEditing() }
        addSubview(field)
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionFieldControl does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    var focusView: NSView { field }

    private var quickZone: CGFloat {
        quick.isEmpty ? 0 : Self.quickZoneWidth
    }

    override var intrinsicContentSize: NSSize {
        NSSize(width: textWidth + 14 + quickZone, height: DS.controlHeight)
    }

    override func layout() {
        super.layout()
        let height = ceil(DS.mono(11).boundingRectForFont.height)
        field.frame = NSRect(
            x: 7, y: floor((bounds.height - height) / 2),
            width: max(0, bounds.width - 14 - quickZone), height: height)
    }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(
            roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        NSColor.controlBackgroundColor.setFill()
        path.fill()
        DS.border.setStroke()
        path.stroke()

        guard !quick.isEmpty else { return }
        if let icon = NSImage(
            systemSymbolName: "chevron.down", accessibilityDescription: "Quick values")?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 8, weight: .semibold))
        {
            let tinted = icon.tinted(with: DS.textMuted)
            let size = tinted.size
            tinted.draw(
                in: NSRect(
                    x: bounds.width - 5 - size.width, y: (bounds.height - size.height) / 2,
                    width: size.width, height: size.height))
        } else {
            let attributes: [NSAttributedString.Key: Any] = [
                .font: DS.sans(9), .foregroundColor: DS.textMuted,
            ]
            let size = "▾".size(withAttributes: attributes)
            "▾".draw(
                at: NSPoint(
                    x: bounds.width - 5 - size.width, y: (bounds.height - size.height) / 2),
                withAttributes: attributes)
        }
    }

    override func mouseDown(with event: NSEvent) {
        // The 7pt margins around the embedded field still read as the
        // control; a click anywhere on it starts editing — except the
        // quick-pick chevron zone, which pops the preset menu.
        guard isActive else { return }
        let point = convert(event.locationInWindow, from: nil)
        if !quick.isEmpty, point.x >= bounds.width - Self.quickZoneWidth {
            showQuickMenu()
            return
        }
        window?.makeFirstResponder(field)
    }

    /// The chevron's preset menu: each value formatted exactly as the field
    /// shows it at rest, checkmarked on the current value.
    private func showQuickMenu() {
        if field.currentEditor() != nil { finishEditing(commit: true) }
        let menu = NSMenu()
        let current = read()
        for (index, value) in quick.enumerated() {
            let item = NSMenuItem(
                title: String(format: "%.\(decimals)f", value) + unit,
                action: #selector(quickPicked(_:)), keyEquivalent: "")
            item.target = self
            item.tag = index
            item.state = abs(value - current) < 0.0001 ? .on : .off
            menu.addItem(item)
        }
        menu.minimumWidth = bounds.width
        PopUpMenu.show(menu, NSPoint(x: 0, y: bounds.height + 2), self)
    }

    @objc private func quickPicked(_ sender: NSMenuItem) {
        guard quick.indices.contains(sender.tag) else { return }
        let value = Swift.min(upper, Swift.max(lower, quick[sender.tag]))
        // Same unchanged-value rule as typed commits: a write runs the bar's
        // onEdit, so a pick of the value already showing is not an edit
        // unless `retyped` takes it.
        guard abs(value - read()) > 0.0001 || retyped?(value) == true else { return }
        write(value)
        onEdit()
        field.stringValue = restText()
    }

    func refresh() {
        isActive = enabled()
        alphaValue = isActive ? 1 : 0.42
        field.isEditable = isActive
        field.isSelectable = isActive
        guard field.currentEditor() == nil else { return }
        field.stringValue = restText()
    }

    // MARK: Editing

    private func restText() -> String {
        bareText() + unit
    }

    private func bareText() -> String {
        String(format: "%.\(decimals)f", read())
    }

    private func beginBareEditing() {
        typed = false
        field.stringValue = bareText()
        if let editor = field.currentEditor() as? NSTextView {
            editor.drawsBackground = false
        }
        field.currentEditor()?.selectAll(nil)
    }

    private func parsedValue(_ text: String) -> Double? {
        var trimmed = text.trimmingCharacters(in: .whitespaces)
        let bareUnit = unit.trimmingCharacters(in: .whitespaces)
        if !bareUnit.isEmpty, trimmed.hasSuffix(bareUnit) {
            trimmed = String(trimmed.dropLast(bareUnit.count))
                .trimmingCharacters(in: .whitespaces)
        }
        return Double(trimmed)
    }

    private func commitCurrentText() {
        defer { typed = false }
        guard let value = parsedValue(field.stringValue) else { return }
        let clamped = Swift.min(upper, Swift.max(lower, value))
        // A write runs the bar's onEdit, so the value already shown is not an
        // edit when the field was merely focused and left: it is written only
        // when it was typed, in range, and `retyped` takes it (a Text field
        // over a layer whose own value the field cannot show).
        if abs(clamped - read()) <= 0.0001 {
            guard typed, value == clamped, retyped?(clamped) == true else { return }
        }
        write(clamped)
        onEdit()
    }

    private func finishEditing(commit: Bool) {
        finishing = true
        if commit { commitCurrentText() }
        // The window itself: EditorWindow.keyDown hands its keys to the canvas.
        window?.makeFirstResponder(nil)
        finishing = false
        typed = false
        field.stringValue = restText()
    }

    func controlTextDidChange(_ obj: Notification) {
        typed = true
    }

    func control(
        _ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector
    ) -> Bool {
        if commandSelector == #selector(NSResponder.insertNewline(_:)) {
            finishEditing(commit: true)
            return true
        }
        if commandSelector == #selector(NSResponder.cancelOperation(_:)) {
            finishEditing(commit: false)
            return true
        }
        return false
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        // Click-away and Tab land here directly; Enter/Escape came through
        // finishEditing and already handled the commit.
        guard !finishing else { return }
        commitCurrentText()
        field.stringValue = restText()
    }
}

// MARK: - OptionDisplayControl

/// Read-only mono readout (the eyedropper's hex value): no chrome, just the
/// text vertically centered in the control height.
final class OptionDisplayControl: NSView, OptionControl {
    private let fixedWidth: CGFloat
    private let read: () -> String
    private let enabled: () -> Bool
    private(set) var text = ""

    init(width: CGFloat, read: @escaping () -> String, enabled: @escaping () -> Bool) {
        self.fixedWidth = width
        self.read = read
        self.enabled = enabled
        super.init(frame: .zero)
        wantsLayer = true
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionDisplayControl does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: fixedWidth, height: DS.controlHeight)
    }

    func refresh() {
        text = read()
        alphaValue = enabled() ? 1 : 0.42
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: DS.mono(11), .foregroundColor: DS.textStrong,
        ]
        let size = text.size(withAttributes: attributes)
        text.draw(
            at: NSPoint(x: 0, y: (bounds.height - size.height) / 2),
            withAttributes: attributes)
    }
}

// MARK: - OptionPopupControl

/// Field-styled popup: the current item in mono with an up/down chevron at
/// the right; clicking pops an NSMenu with a checkmark on the current item.
final class OptionPopupControl: NSView, OptionControl {
    /// An item with this title is drawn as a menu separator; its index is
    /// still counted, so the rows after it keep their indices.
    static let separatorTitle = "\u{2014}separator\u{2014}"

    private let fixedWidth: CGFloat
    private let items: [String]
    private let read: () -> Int
    private let write: (Int) -> Void
    private let enabled: () -> Bool
    private let onEdit: () -> Void
    private(set) var isActive = true
    private var hovered = false

    init(
        width: CGFloat, items: [String], read: @escaping () -> Int,
        write: @escaping (Int) -> Void, enabled: @escaping () -> Bool,
        onEdit: @escaping () -> Void
    ) {
        self.fixedWidth = width
        self.items = items
        self.read = read
        self.write = write
        self.enabled = enabled
        self.onEdit = onEdit
        super.init(frame: .zero)
        wantsLayer = true
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionPopupControl does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: fixedWidth, height: DS.controlHeight)
    }

    func refresh() {
        isActive = enabled()
        alphaValue = isActive ? 1 : 0.42
        needsDisplay = true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Owner-filtered: a blanket removal takes `NSToolTipManager`'s area
        // with it and no tooltip on this control ever appears again — the
        // pitfall is written out in `Controls.swift`'s
        // `StickerButton.updateTrackingAreas`.
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(
            NSTrackingArea(
                rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow],
                owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) {
        hovered = true
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        hovered = false
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let window = self.window
        showMenu()
        handKeyboardBackAfterPress(in: window)
    }

    /// The item the control shows: the menu's checked title.
    var shownTitle: String {
        let index = read()
        return items.indices.contains(index) ? items[index] : ""
    }

    /// What `draw` writes left of the chevron: `shownTitle` cut to the room
    /// the 7 pt margins, the chevron and a 4 pt gap leave.
    var drawnTitle: String {
        Self.fitted(shownTitle, width: bounds.width - 7 - Self.chevronWidth - 7 - 4)
    }

    /// `title` whole when its mono 11 width fits `width`, else its longest
    /// prefix plus "…" that fits.
    static func fitted(_ title: String, width: CGFloat) -> String {
        let attributes: [NSAttributedString.Key: Any] = [.font: DS.mono(11)]
        guard title.size(withAttributes: attributes).width > width else { return title }
        for count in stride(from: title.count - 1, to: 0, by: -1) {
            let candidate = String(title.prefix(count)) + "…"
            if candidate.size(withAttributes: attributes).width <= width { return candidate }
        }
        return "…"
    }

    private static let chevron = NSImage(
        systemSymbolName: "chevron.up.chevron.down", accessibilityDescription: "Choose")?
        .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 10, weight: .medium))

    private static let fallbackChevronAttributes: [NSAttributedString.Key: Any] = [
        .font: DS.sans(10), .foregroundColor: DS.textMuted,
    ]

    private static var chevronWidth: CGFloat {
        chevron?.size.width ?? "↕".size(withAttributes: fallbackChevronAttributes).width
    }

    /// Pops the menu of `items`, the current one checked; nothing while disabled.
    func showMenu() {
        guard isActive else { return }
        let menu = NSMenu()
        let current = read()
        for (index, title) in items.enumerated() {
            if title == Self.separatorTitle {
                menu.addItem(.separator())
                continue
            }
            let item = NSMenuItem(title: title, action: #selector(itemPicked(_:)), keyEquivalent: "")
            item.target = self
            item.tag = index
            item.state = index == current ? .on : .off
            menu.addItem(item)
        }
        menu.minimumWidth = bounds.width
        PopUpMenu.show(menu, NSPoint(x: 0, y: bounds.height + 2), self)
    }

    @objc private func itemPicked(_ sender: NSMenuItem) {
        write(sender.tag)
        onEdit()
    }

    /// Whether an enabled control lists an item with this title (the demo driver's `choose`).
    func offers(_ title: String) -> Bool {
        isActive && title != Self.separatorTitle && items.contains(title)
    }

    /// Picks the item with this title as choosing it from the menu does; false when the
    /// control is disabled or has no such item. The demo driver's `choose`, whose click is
    /// drawn rather than posted, so the menu's own tracking loop never opens.
    @discardableResult
    func choose(_ title: String) -> Bool {
        guard offers(title), let index = items.firstIndex(of: title) else { return false }
        write(index)
        onEdit()
        refresh()
        return true
    }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(
            roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        NSColor.controlBackgroundColor.setFill()
        path.fill()
        if hovered && isActive {
            DS.hoverFill.setFill()
            path.fill()
        }
        DS.border.setStroke()
        path.stroke()

        let text = drawnTitle
        let attributes: [NSAttributedString.Key: Any] = [
            .font: DS.mono(11), .foregroundColor: DS.textStrong,
        ]
        let textSize = text.size(withAttributes: attributes)
        text.draw(
            at: NSPoint(x: 7, y: (bounds.height - textSize.height) / 2),
            withAttributes: attributes)

        if let icon = Self.chevron {
            let tinted = icon.tinted(with: DS.textMuted)
            let size = tinted.size
            tinted.draw(
                in: NSRect(
                    x: bounds.width - 7 - size.width, y: (bounds.height - size.height) / 2,
                    width: size.width, height: size.height))
        } else {
            let size = "↕".size(withAttributes: Self.fallbackChevronAttributes)
            "↕".draw(
                at: NSPoint(
                    x: bounds.width - 7 - size.width, y: (bounds.height - size.height) / 2),
                withAttributes: Self.fallbackChevronAttributes)
        }
    }
}

// MARK: - OptionCheckboxControl

/// Custom 13×13 checkbox with its label to the right; the whole control is
/// the click target. Checked wears the selection fill, accent border, and an
/// accent checkmark.
final class OptionCheckboxControl: NSView, OptionControl {
    private let label: String
    private let read: () -> Bool
    private let write: (Bool) -> Void
    private let enabled: () -> Bool
    private let onEdit: () -> Void
    private(set) var isActive = true

    private static let boxSize: CGFloat = 13

    init(
        label: String, read: @escaping () -> Bool, write: @escaping (Bool) -> Void,
        enabled: @escaping () -> Bool, onEdit: @escaping () -> Void
    ) {
        self.label = label
        self.read = read
        self.write = write
        self.enabled = enabled
        self.onEdit = onEdit
        super.init(frame: .zero)
        wantsLayer = true
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionCheckboxControl does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        let textWidth = ceil(label.size(withAttributes: [.font: DS.sans(11)]).width)
        return NSSize(width: Self.boxSize + 6 + textWidth, height: DS.controlHeight)
    }

    func refresh() {
        isActive = enabled()
        alphaValue = isActive ? 1 : 0.42
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let window = self.window
        toggle()
        handKeyboardBackAfterPress(in: window)
    }

    /// Flips the box; nothing while disabled.
    func toggle() {
        guard isActive else { return }
        write(!read())
        onEdit()
    }

    /// Whether the box is checked now (the demo driver's click to a state).
    var isOn: Bool { read() }

    override func draw(_ dirtyRect: NSRect) {
        let box = NSRect(
            x: 0, y: (bounds.height - Self.boxSize) / 2,
            width: Self.boxSize, height: Self.boxSize)
        let path = NSBezierPath(
            roundedRect: box.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        if read() {
            DS.selectionFill.setFill()
            path.fill()
            DS.accent.setStroke()
            path.stroke()
            drawCheckmark(in: box)
        } else {
            NSColor.controlBackgroundColor.setFill()
            path.fill()
            DS.border.setStroke()
            path.stroke()
        }

        let attributes: [NSAttributedString.Key: Any] = [
            .font: DS.sans(11), .foregroundColor: DS.textMuted,
        ]
        let size = label.size(withAttributes: attributes)
        label.draw(
            at: NSPoint(x: box.maxX + 6, y: (bounds.height - size.height) / 2),
            withAttributes: attributes)
    }

    private func drawCheckmark(in box: NSRect) {
        if let icon = NSImage(systemSymbolName: "checkmark", accessibilityDescription: "Checked")?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 9, weight: .semibold))
        {
            let tinted = icon.tinted(with: DS.accent)
            let size = tinted.size
            tinted.draw(
                in: NSRect(
                    x: box.midX - size.width / 2, y: box.midY - size.height / 2,
                    width: size.width, height: size.height))
            return
        }
        // Flipped coordinates: the check's low vertex has the larger y.
        let path = NSBezierPath()
        path.lineWidth = 1.5
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        path.move(to: NSPoint(x: box.minX + 3, y: box.minY + 6.5))
        path.line(to: NSPoint(x: box.minX + 5.5, y: box.minY + 9))
        path.line(to: NSPoint(x: box.maxX - 3, y: box.minY + 4))
        DS.accent.setStroke()
        path.stroke()
    }
}

// MARK: - OptionSegmentedControl

/// Custom segmented control of 26×22 cells sharing 1px borders inside a
/// 3pt-radius silhouette. The selected cell takes the selection fill, an
/// accent border, and an accent-tinted symbol; per-segment enablement dims
/// individual cells.
final class OptionSegmentedControl: NSView, OptionControl, NSViewToolTipOwner {
    let segments: [(symbol: String, fallback: String, tooltip: String)]
    private let read: () -> Int
    private let write: (Int) -> Void
    private let segmentEnabled: ((Int) -> Bool)?
    private let enabled: () -> Bool
    private let onEdit: () -> Void
    private(set) var isActive = true
    private var hovered: Int?
    /// The cells as accessibility radio buttons (`OptionControls+Accessibility.swift`).
    lazy var segmentElements: [OptionSegmentElement] = segments.indices.map {
        OptionSegmentElement(control: self, index: $0)
    }

    private static let cellWidth: CGFloat = 26

    init(
        segments: [(symbol: String, fallback: String, tooltip: String)],
        read: @escaping () -> Int, write: @escaping (Int) -> Void,
        segmentEnabled: ((Int) -> Bool)?, enabled: @escaping () -> Bool,
        onEdit: @escaping () -> Void
    ) {
        self.segments = segments
        self.read = read
        self.write = write
        self.segmentEnabled = segmentEnabled
        self.enabled = enabled
        self.onEdit = onEdit
        super.init(frame: .zero)
        wantsLayer = true
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionSegmentedControl does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: CGFloat(segments.count) * Self.cellWidth, height: DS.controlHeight)
    }

    /// The selected cell's index; outside `segments` when none is (an off toggle reads -1).
    var selectedIndex: Int { read() }

    func cellRect(_ index: Int) -> NSRect {
        NSRect(
            x: CGFloat(index) * Self.cellWidth, y: 0,
            width: Self.cellWidth, height: bounds.height)
    }

    func cellIsEnabled(_ index: Int) -> Bool {
        segmentEnabled?(index) ?? true
    }

    /// Picks cell `index`, as a click on it does; nothing while the control
    /// or that cell is disabled.
    func select(_ index: Int) {
        guard isActive, segments.indices.contains(index), cellIsEnabled(index) else { return }
        write(index)
        onEdit()
    }

    func refresh() {
        isActive = enabled()
        alphaValue = isActive ? 1 : 0.42
        needsDisplay = true
    }

    // MARK: Mouse

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Owner-filtered, as everywhere else (the pitfall is written out in
        // `Controls.swift`'s `StickerButton.updateTrackingAreas`). The
        // per-segment tooltips below are safe either way: `addToolTip` takes an
        // `NSViewToolTipOwner` for the STRING, but the tracking area it
        // installs is owned by `NSToolTipManager` like any other tooltip
        // (measured) — so this filter never sees them, and the
        // `removeAllToolTips()` + re-add pair remains the one thing that keeps
        // the cell rects in step with a resize.
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(
            NSTrackingArea(
                rect: bounds,
                options: [.mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow],
                owner: self, userInfo: nil))
        removeAllToolTips()
        for index in segments.indices {
            addToolTip(cellRect(index), owner: self, userData: nil)
        }
    }

    func view(
        _ view: NSView, stringForToolTip tag: NSView.ToolTipTag, point: NSPoint,
        userData data: UnsafeMutableRawPointer?
    ) -> String {
        let index = Int(point.x / Self.cellWidth)
        return segments.indices.contains(index) ? segments[index].tooltip : ""
    }

    override func mouseMoved(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let index = Int(point.x / Self.cellWidth)
        let next = segments.indices.contains(index) ? index : nil
        if next != hovered {
            hovered = next
            needsDisplay = true
        }
    }

    override func mouseExited(with event: NSEvent) {
        hovered = nil
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let window = self.window
        let point = convert(event.locationInWindow, from: nil)
        select(Int(point.x / Self.cellWidth))
        handKeyboardBackAfterPress(in: window)
    }

    // MARK: Drawing

    override func draw(_ dirtyRect: NSRect) {
        let silhouette = NSBezierPath(
            roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        NSColor.controlBackgroundColor.setFill()
        silhouette.fill()

        let selected = read()
        NSGraphicsContext.current?.saveGraphicsState()
        NSBezierPath(roundedRect: bounds, xRadius: DS.controlRadius, yRadius: DS.controlRadius)
            .addClip()
        for index in segments.indices {
            let rect = cellRect(index)
            if index == selected {
                DS.selectionFill.setFill()
                rect.fill()
            } else if hovered == index && isActive && cellIsEnabled(index) {
                DS.hoverFill.setFill()
                rect.fill()
            }
        }
        for index in 1..<max(1, segments.count) {
            DS.border.setFill()
            NSRect(x: cellRect(index).minX, y: 0, width: 1, height: bounds.height).fill()
        }
        // The accent border strokes the raw cell rect; the clip squares it
        // off to the rounded silhouette on the end cells.
        if segments.indices.contains(selected) {
            DS.accent.setStroke()
            NSBezierPath(rect: cellRect(selected).insetBy(dx: 0.5, dy: 0.5)).stroke()
        }
        NSGraphicsContext.current?.restoreGraphicsState()

        DS.border.setStroke()
        silhouette.stroke()

        for index in segments.indices {
            drawSymbol(index, selected: index == selected)
        }
    }

    private func drawSymbol(_ index: Int, selected: Bool) {
        let rect = cellRect(index)
        var tint = selected ? DS.accent : DS.textMuted
        if !cellIsEnabled(index) { tint = tint.withAlphaComponent(0.42) }
        let segment = segments[index]
        if let icon = NSImage(
            systemSymbolName: segment.symbol, accessibilityDescription: segment.tooltip)?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 13, weight: .medium))
        {
            let tinted = icon.tinted(with: tint)
            let size = tinted.size
            tinted.draw(
                in: NSRect(
                    x: rect.midX - size.width / 2, y: rect.midY - size.height / 2,
                    width: size.width, height: size.height))
            return
        }
        let attributes: [NSAttributedString.Key: Any] = [
            .font: DS.sans(12, weight: .medium), .foregroundColor: tint,
        ]
        let size = segment.fallback.size(withAttributes: attributes)
        segment.fallback.draw(
            at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2),
            withAttributes: attributes)
    }
}

// MARK: - OptionSwatchControl

/// The shared color panel keeps a bare target reference, so the panel aims
/// at this stable relay and the relay holds the most recently clicked swatch
/// weakly — a rebuilt bar can never leave the panel pointing at a freed
/// control, and only one swatch is bound at a time.
private final class SwatchColorRelay: NSObject {
    static let shared = SwatchColorRelay()
    weak var swatch: OptionSwatchControl?

    @objc func colorChanged(_ sender: Any?) {
        swatch?.colorPanelDidPick(NSColorPanel.shared.color)
    }
}

/// 22×22 color swatch over a tiny checkerboard so alpha reads; clicking
/// binds the shared NSColorPanel to this swatch's descriptor closures, after
/// `picker` (the descriptor's own) has declined the click.
final class OptionSwatchControl: NSView, OptionControl {
    private let read: () -> NSColor
    private let write: (NSColor) -> Void
    private let enabled: () -> Bool
    private let onEdit: () -> Void
    private let picker: SwatchPicker?
    private(set) var isActive = true

    init(
        read: @escaping () -> NSColor, write: @escaping (NSColor) -> Void,
        enabled: @escaping () -> Bool, onEdit: @escaping () -> Void,
        picker: SwatchPicker? = nil
    ) {
        self.read = read
        self.write = write
        self.enabled = enabled
        self.onEdit = onEdit
        self.picker = picker
        super.init(frame: .zero)
        wantsLayer = true
        toolTip = "Color"
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionSwatchControl does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: DS.controlHeight, height: DS.controlHeight)
    }

    func refresh() {
        isActive = enabled()
        alphaValue = isActive ? 1 : 0.42
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let window = self.window
        openPicker()
        handKeyboardBackAfterPress(in: window)
    }

    /// The colour the swatch shows.
    var color: NSColor { read() }

    /// The descriptor's picker, else the system colour panel bound to this
    /// swatch; nothing while disabled.
    func openPicker() {
        guard isActive else { return }
        // The binding itself, not this control: a bar rebuilt while the
        // picker is open must not lose the commit. System Colors… goes
        // with the control: the panel it opens is bound to this swatch.
        let write = self.write, onEdit = self.onEdit
        let commit: (NSColor) -> Void = { color in
            write(color)
            onEdit()
        }
        let systemColors: () -> Void = { [weak self] in self?.openColorPanel() }
        if picker?(read(), commit, systemColors) == true { return }
        openColorPanel()
    }

    /// The shared system colour panel, bound to this swatch.
    private func openColorPanel() {
        let panel = NSColorPanel.shared
        panel.showsAlpha = true
        panel.isContinuous = true
        panel.color = read()
        SwatchColorRelay.shared.swatch = self
        panel.setTarget(SwatchColorRelay.shared)
        panel.setAction(#selector(SwatchColorRelay.colorChanged(_:)))
        panel.makeKeyAndOrderFront(nil)
    }

    fileprivate func colorPanelDidPick(_ color: NSColor) {
        write(color)
        onEdit()
    }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(
            roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        NSGraphicsContext.current?.saveGraphicsState()
        path.addClip()
        DS.checkerA.setFill()
        bounds.fill()
        DS.checkerB.setFill()
        let half = bounds.width / 2
        NSRect(x: half, y: 0, width: half, height: half).fill()
        NSRect(x: 0, y: half, width: half, height: half).fill()
        read().setFill()
        bounds.fill()
        NSGraphicsContext.current?.restoreGraphicsState()
        DS.borderStrong.setStroke()
        path.stroke()
    }
}

// MARK: - OptionButtonControl

/// Bordered 22pt text button ("Fit", "100%"): field-style border, hover
/// fill, and the descriptor's action on click.
final class OptionButtonControl: NSView, OptionControl {
    let title: String
    private let action: () -> Void
    private let enabled: () -> Bool
    private let onEdit: () -> Void
    private(set) var isActive = true
    private var hovered = false

    init(
        title: String, action: @escaping () -> Void,
        enabled: @escaping () -> Bool, onEdit: @escaping () -> Void
    ) {
        self.title = title
        self.action = action
        self.enabled = enabled
        self.onEdit = onEdit
        super.init(frame: .zero)
        wantsLayer = true
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionButtonControl does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        let textWidth = ceil(title.size(withAttributes: [.font: DS.sans(11)]).width)
        return NSSize(width: textWidth + 18, height: DS.controlHeight)
    }

    func refresh() {
        isActive = enabled()
        alphaValue = isActive ? 1 : 0.42
        needsDisplay = true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Owner-filtered — the pitfall is in `Controls.swift`'s
        // `StickerButton.updateTrackingAreas`.
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(
            NSTrackingArea(
                rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow],
                owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) {
        hovered = true
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        hovered = false
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let window = self.window
        press()
        handKeyboardBackAfterPress(in: window)
    }

    /// Runs the descriptor's action; nothing while disabled.
    func press() {
        guard isActive else { return }
        action()
        onEdit()
    }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(
            roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        NSColor.controlBackgroundColor.setFill()
        path.fill()
        if hovered && isActive {
            DS.hoverFill.setFill()
            path.fill()
        }
        DS.border.setStroke()
        path.stroke()

        let attributes: [NSAttributedString.Key: Any] = [
            .font: DS.sans(11), .foregroundColor: DS.textStrong,
        ]
        let size = title.size(withAttributes: attributes)
        title.draw(
            at: NSPoint(
                x: bounds.midX - size.width / 2, y: (bounds.height - size.height) / 2),
            withAttributes: attributes)
    }
}

// MARK: - OptionGradientStrip

/// Passive 36×12 gradient preview, vertically centered in the control
/// height: the ramp's stops left to right over the transparency ground, so a
/// stop's opacity shows.
final class OptionGradientStrip: NSView, OptionControl {
    private let read: () -> [(position: Double, color: NSColor)]
    private let enabled: () -> Bool

    init(
        read: @escaping () -> [(position: Double, color: NSColor)],
        enabled: @escaping () -> Bool
    ) {
        self.read = read
        self.enabled = enabled
        super.init(frame: .zero)
        wantsLayer = true
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("OptionGradientStrip does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: 36, height: DS.controlHeight)
    }

    func refresh() {
        alphaValue = enabled() ? 1 : 0.42
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        let strip = NSRect(x: 0, y: (bounds.height - 12) / 2, width: bounds.width, height: 12)
        let stops = read()
        DS.checkerA.setFill()
        strip.fill()
        // NSGradient wants strictly usable locations: clamped, and never
        // running backwards.
        var locations: [CGFloat] = []
        for stop in stops {
            locations.append(max(CGFloat(min(max(stop.position, 0), 1)), locations.last ?? 0))
        }
        if stops.count >= 2,
           let gradient = NSGradient(
               colors: stops.map(\.color), atLocations: locations, colorSpace: .sRGB) {
            gradient.draw(in: strip, angle: 0)
        } else {
            (stops.first?.color ?? .clear).setFill()
            strip.fill(using: .sourceOver)
        }
        DS.borderStrong.setStroke()
        NSBezierPath(rect: strip.insetBy(dx: 0.5, dy: 0.5)).stroke()
    }
}

// MARK: - MoreButton

/// The options bar's trailing "More …" button: always present, opens the
/// overflow popover (an empty-state popover when nothing overflows).
final class MoreButton: NSView {
    var onPress: (() -> Void)?
    private var hovered = false
    private let textWidth: CGFloat
    private let iconWidth: CGFloat

    private static func iconImage() -> NSImage? {
        NSImage(systemSymbolName: "ellipsis", accessibilityDescription: "More")?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 13, weight: .medium))
    }

    init() {
        textWidth = ceil("More".size(withAttributes: [.font: DS.sans(11)]).width)
        if let icon = Self.iconImage() {
            iconWidth = ceil(icon.size.width)
        } else {
            iconWidth = ceil("…".size(withAttributes: [.font: DS.sans(11)]).width)
        }
        super.init(frame: .zero)
        wantsLayer = true
        toolTip = "More options"
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MoreButton does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: 9 + textWidth + 5 + iconWidth + 9, height: 24)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Owner-filtered — the pitfall is in `Controls.swift`'s
        // `StickerButton.updateTrackingAreas`.
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(
            NSTrackingArea(
                rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow],
                owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) {
        hovered = true
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        hovered = false
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let window = self.window
        onPress?()
        handKeyboardBackAfterPress(in: window)
    }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(
            roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.buttonRadius, yRadius: DS.buttonRadius)
        if hovered {
            DS.hoverFill.setFill()
            path.fill()
        }
        DS.border.setStroke()
        path.stroke()

        let attributes: [NSAttributedString.Key: Any] = [
            .font: DS.sans(11), .foregroundColor: DS.textMuted,
        ]
        let size = "More".size(withAttributes: attributes)
        "More".draw(
            at: NSPoint(x: 9, y: (bounds.height - size.height) / 2), withAttributes: attributes)

        let iconX = 9 + textWidth + 5
        if let icon = Self.iconImage() {
            let tinted = icon.tinted(with: DS.textMuted)
            let iconSize = tinted.size
            tinted.draw(
                in: NSRect(
                    x: iconX, y: (bounds.height - iconSize.height) / 2,
                    width: iconSize.width, height: iconSize.height))
        } else {
            let fallbackSize = "…".size(withAttributes: attributes)
            "…".draw(
                at: NSPoint(x: iconX, y: (bounds.height - fallbackSize.height) / 2),
                withAttributes: attributes)
        }
    }
}
