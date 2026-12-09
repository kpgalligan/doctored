import AppKit

// MARK: - StickerButton

/// The house button: a square block at `DS.buttonRadius`, no shadow. Primary
/// style is the system accent (lifted toward white on hover) with white text
/// and no stroke; secondary is the chrome background with a 1pt strong
/// border, strong text and the faint hover fill. Press scales to 0.97 about
/// the centre; disabled dims to 42%.
final class StickerButton: NSButton {
    enum Style {
        case primary
        case secondary
    }

    private let style: Style
    private var hovered = false

    private static let bodyHeight: CGFloat = 28

    init(title: String, style: Style, target: AnyObject?, action: Selector?) {
        self.style = style
        super.init(frame: .zero)
        self.title = title
        self.target = target
        self.action = action
        isBordered = false
        wantsLayer = true
        font = DS.sans(13, weight: .semibold)
        setButtonType(.momentaryChange)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("StickerButton does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        let textWidth = title.size(withAttributes: [.font: font ?? DS.sans(13)]).width
        return NSSize(width: ceil(textWidth) + 32, height: Self.bodyHeight)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // ONLY this view's own areas — the canonical statement of the trap
        // every control in this file and in `OptionControls.swift` points at.
        // **Pitfall:** `NSView.toolTip` is implemented as a tracking area
        // owned by `NSToolTipManager`, and it sits in `trackingAreas` beside
        // ours (measured: owner `NSToolTipManager`, the view's whole bounds).
        // So the obvious `trackingAreas.forEach(removeTrackingArea)` deletes
        // the tooltip on the first layout pass and NOTHING ever puts it back.
        // Filtering by owner drops just the hover area this method
        // added last time.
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

    override func draw(_ dirtyRect: NSRect) {
        let body = bounds.insetBy(dx: 0.5, dy: 0.5)
        let alpha: CGFloat = isEnabled ? 1 : 0.42
        let hot = hovered && isEnabled
        let context = NSGraphicsContext.current?.cgContext
        let pressed = isHighlighted && isEnabled
        if pressed {
            context?.saveGState()
            context?.translateBy(x: bounds.midX, y: bounds.midY)
            context?.scaleBy(x: 0.97, y: 0.97)
            context?.translateBy(x: -bounds.midX, y: -bounds.midY)
        }
        defer {
            if pressed { context?.restoreGState() }
        }

        let path = NSBezierPath(
            roundedRect: body, xRadius: DS.buttonRadius, yRadius: DS.buttonRadius)
        switch style {
        case .primary:
            (hot ? DS.accentHover : DS.accent).withAlphaComponent(alpha).setFill()
            path.fill()
        case .secondary:
            DS.chromeBackground.withAlphaComponent(alpha).setFill()
            path.fill()
            if hot {
                DS.hoverFill.setFill()
                path.fill()
            }
            path.lineWidth = 1
            DS.borderStrong.withAlphaComponent(alpha).setStroke()
            path.stroke()
        }

        let textColor = (style == .primary ? DS.onAccent : DS.textStrong)
            .withAlphaComponent(alpha)
        let attributes: [NSAttributedString.Key: Any] = [
            .font: font ?? DS.sans(13, weight: .semibold),
            .foregroundColor: textColor,
        ]
        let size = title.size(withAttributes: attributes)
        title.draw(
            at: NSPoint(x: body.midX - size.width / 2, y: body.midY - size.height / 2),
            withAttributes: attributes)
    }
}

// MARK: - GhostButton

/// Borderless icon button used in the toolbar (icon over 10px label) and the
/// panel footer (icon only). Hover shows a faint fill; press scales
/// to 0.97; disabled dims to 42%.
final class GhostButton: NSButton {
    private let iconName: String
    private let fallbackGlyph: String
    private let caption: String?
    private var hovered = false

    init(
        symbol: String, fallback: String, caption: String?, tooltip: String,
        action: Selector?
    ) {
        self.iconName = symbol
        self.fallbackGlyph = fallback
        self.caption = caption
        super.init(frame: .zero)
        title = ""
        target = nil
        self.action = action
        isBordered = false
        wantsLayer = true
        setButtonType(.momentaryChange)
        toolTip = tooltip
        // The title is empty (the icon and caption are drawn), so VoiceOver reads the caption,
        // or the tooltip on an icon-only button (the panel footers).
        setAccessibilityLabel(caption ?? tooltip)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("GhostButton does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        caption == nil ? NSSize(width: 30, height: 26) : NSSize(width: 52, height: 46)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Owner-filtered — see the pitfall in `StickerButton` above.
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

    override func draw(_ dirtyRect: NSRect) {
        if hovered && isEnabled {
            let path = NSBezierPath(
                roundedRect: bounds, xRadius: DS.buttonRadius, yRadius: DS.buttonRadius)
            DS.hoverFill.setFill()
            path.fill()
        }

        let alpha: CGFloat = isEnabled ? 1.0 : 0.42
        let tint = DS.textStrong.withAlphaComponent(alpha)
        let context = NSGraphicsContext.current?.cgContext
        if isHighlighted && isEnabled {
            context?.saveGState()
            context?.translateBy(x: bounds.midX, y: bounds.midY)
            context?.scaleBy(x: 0.97, y: 0.97)
            context?.translateBy(x: -bounds.midX, y: -bounds.midY)
        }
        defer {
            if isHighlighted && isEnabled { context?.restoreGState() }
        }

        if let caption = caption {
            drawIcon(tint: tint, center: NSPoint(x: bounds.midX, y: 15))
            let attributes: [NSAttributedString.Key: Any] = [
                .font: DS.sans(10), .foregroundColor: tint,
            ]
            let textSize = caption.size(withAttributes: attributes)
            caption.draw(
                at: NSPoint(x: bounds.midX - textSize.width / 2, y: 28),
                withAttributes: attributes)
        } else {
            drawIcon(tint: tint, center: NSPoint(x: bounds.midX, y: bounds.midY))
        }
    }

    private func drawIcon(tint: NSColor, center: NSPoint) {
        let icon = NSImage(systemSymbolName: iconName, accessibilityDescription: toolTip)?
            .withSymbolConfiguration(
                NSImage.SymbolConfiguration(pointSize: 15, weight: .medium))
        guard let icon = icon else {
            let attributes: [NSAttributedString.Key: Any] = [
                .font: DS.sans(14), .foregroundColor: tint,
            ]
            let size = fallbackGlyph.size(withAttributes: attributes)
            fallbackGlyph.draw(
                at: NSPoint(x: center.x - size.width / 2, y: center.y - size.height / 2),
                withAttributes: attributes)
            return
        }
        let tinted = icon.tinted(with: tint)
        let size = tinted.size
        tinted.draw(
            in: NSRect(
                x: center.x - size.width / 2, y: center.y - size.height / 2,
                width: size.width, height: size.height))
    }
}

extension NSImage {
    /// Flat single-color rendering of a template/symbol image.
    func tinted(with color: NSColor) -> NSImage {
        let image = NSImage(size: size, flipped: false) { rect in
            color.set()
            rect.fill()
            self.draw(in: rect, from: .zero, operation: .destinationIn, fraction: 1)
            return true
        }
        image.isTemplate = false
        return image
    }
}

// MARK: - Styled fields

enum DSField {
    /// Styles a text field as the design's square bordered field
    /// (`DS.fieldRadius`) with mono content ("a rectangle means: type here").
    static func style(_ field: NSTextField) {
        field.isBezeled = false
        field.isBordered = false
        field.drawsBackground = true
        field.backgroundColor = .textBackgroundColor
        field.textColor = DS.textStrong
        field.font = DS.mono(13)
        field.wantsLayer = true
        field.layer?.borderWidth = 1
        field.layer?.borderColor = DS.borderStrong.cgColor
        field.layer?.cornerRadius = DS.fieldRadius
        field.heightAnchor.constraint(equalToConstant: 26).isActive = true
        disableTextAssistance(field)
    }

    /// Turns off the system's text assistance a typed value never wants: a number, a name or
    /// a key gains nothing from rewriting or completion. `allowsWritingTools` configures the
    /// field's field editor for Writing Tools. `automaticTextCompletionEnabled` is the Touch
    /// Bar's completion candidate list (the SDK declares it under `NSTextField (NSTouchBar)`),
    /// not any completion drawn on screen. On-screen inline prediction belongs to the window's
    /// shared field editor (`inlinePredictionType`) and is left unchanged, and AppKit offers no
    /// AutoFill switch (`NSTextContentType` has no "none"). Fields that are not styled here call
    /// it themselves (Duotone's and Indexed Color's).
    static func disableTextAssistance(_ field: NSTextField) {
        field.isAutomaticTextCompletionEnabled = false
        if #available(macOS 15.2, *) {
            field.allowsWritingTools = false
        }
    }
}

// MARK: - BlockSlider

/// A slider with the sharp chrome's 3pt track and 7×11pt block knob. All the
/// drawing lives in `BlockSliderCell`; the control only installs the cell.
final class BlockSlider: NSSlider {
    override class var cellClass: AnyClass? {
        get { BlockSliderCell.self }
        set {}
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("BlockSlider does not support NSCoder")
    }
}

/// Fills `slider` from 0 rather than from its minimum when its range straddles 0, so a value
/// of 0 shows no fill: `NSSlider.neutralValue` on macOS 26 (`BlockSliderCell` draws its own,
/// `accentRect`). A no-op for any other range, and on macOS 15, whose system slider draws no
/// accent fill.
func zeroCentred(_ slider: NSSlider) {
    guard slider.minValue < 0, slider.maxValue > 0 else { return }
    if #available(macOS 26, *) { slider.neutralValue = 0 }
}

/// The block slider's cell: a 3pt track (border colour, accent up to the
/// knob) and a plain rectangular knob. The knob's x comes from AppKit's own
/// `knobRect(flipped:)`, so drawing, the accent fill and pointer tracking
/// share one value mapping. A range that straddles 0 fills from 0
/// (`accentRect`).
final class BlockSliderCell: NSSliderCell {
    private static let knobSize = NSSize(width: 7, height: 11)
    private static let trackHeight: CGFloat = 3

    override init() {
        super.init()
    }

    override init(textCell string: String) {
        super.init(textCell: string)
    }

    override init(imageCell image: NSImage?) {
        super.init(imageCell: image)
    }

    @available(*, unavailable)
    required init(coder: NSCoder) {
        fatalError("BlockSliderCell does not support NSCoder")
    }

    override var knobThickness: CGFloat { Self.knobSize.width }

    override func knobRect(flipped: Bool) -> NSRect {
        let midX = super.knobRect(flipped: flipped).midX
        let midY = barRect(flipped: flipped).midY
        let size = Self.knobSize
        return NSRect(
            x: midX - size.width / 2, y: midY - size.height / 2,
            width: size.width, height: size.height)
    }

    override func drawBar(inside rect: NSRect, flipped: Bool) {
        let track = NSRect(
            x: rect.minX, y: rect.midY - Self.trackHeight / 2,
            width: rect.width, height: Self.trackHeight)
        // The disabled dim is the context's alpha, not withAlphaComponent, which
        // REPLACES a translucent dynamic colour's own alpha: the DS.border track
        // painted opaque in the knob's own ink.
        // .sourceOver, so the translucent track blends.
        let context = NSGraphicsContext.current?.cgContext
        context?.saveGState()
        context?.setAlpha(isEnabled ? 1 : 0.42)
        DS.border.setFill()
        track.fill(using: .sourceOver)
        DS.accent.setFill()
        accentRect(inTrack: track, flipped: flipped).fill(using: .sourceOver)
        context?.restoreGState()
    }

    /// The accent fill inside `track`: from the position of 0 to the knob's centre when the
    /// range straddles 0, else from the track's start, as an unsigned slider fills. Under half a
    /// point wide it is empty, so a knob at 0 shows no sliver.
    func accentRect(inTrack track: NSRect, flipped: Bool) -> NSRect {
        let knobMidX = min(knobRect(flipped: flipped).midX, track.maxX)
        var start = track.minX
        if minValue < 0, maxValue > 0 {
            start = track.minX + knobThickness / 2
                + (0 - minValue) / (maxValue - minValue) * (track.width - knobThickness)
        }
        let low = min(start, knobMidX), high = max(start, knobMidX)
        guard high - low >= 0.5 else { return .zero }
        return NSRect(x: low, y: track.minY, width: high - low, height: track.height)
    }

    override func drawKnob(_ knobRect: NSRect) {
        DS.textStrong.withAlphaComponent(isEnabled ? 1 : 0.42).setFill()
        knobRect.fill()
    }
}

// MARK: - SliderEndsView

/// A slider with a word under each end of its track: what the two ends stand for, as an
/// opposed-colour slider's two colours (Color Balance's Cyan and Red).
///
/// The view's alignment rect is the slider's (`alignmentRectInsets` leaves out the label strip
/// below it), so a grid row centres its label and readout on the track exactly as it does for a
/// bare slider, and the labels hang into the strip under it. A grid that holds one pads that row's
/// bottom by `stripHeight` (`AdjustmentSheet.grid`), so the labels clear the row below.
final class SliderEndsView: NSView {
    /// The strip under the track: a `DS.sans(10)` label's height, whole points, and 2 pt of air.
    static let stripHeight: CGFloat = {
        let probe = NSTextField(labelWithString: "Cyan")
        probe.font = DS.sans(10)
        return ceil(probe.intrinsicContentSize.height) + 2
    }()

    let slider: NSSlider
    let lowLabel: NSTextField
    let highLabel: NSTextField

    init(slider: NSSlider, low: String, high: String) {
        self.slider = slider
        lowLabel = Self.endLabel(low)
        highLabel = Self.endLabel(high)
        super.init(frame: .zero)
        for view in [slider, lowLabel, highLabel] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            slider.topAnchor.constraint(equalTo: topAnchor),
            slider.bottomAnchor.constraint(equalTo: bottomAnchor),
            slider.leadingAnchor.constraint(equalTo: leadingAnchor),
            slider.trailingAnchor.constraint(equalTo: trailingAnchor),
            lowLabel.topAnchor.constraint(equalTo: slider.bottomAnchor),
            lowLabel.leadingAnchor.constraint(equalTo: slider.leadingAnchor),
            highLabel.topAnchor.constraint(equalTo: slider.bottomAnchor),
            highLabel.trailingAnchor.constraint(equalTo: slider.trailingAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("SliderEndsView does not support NSCoder")
    }

    override var alignmentRectInsets: NSEdgeInsets {
        NSEdgeInsets(top: 0, left: 0, bottom: Self.stripHeight, right: 0)
    }

    private static func endLabel(_ text: String) -> NSTextField {
        let label = NSTextField(labelWithString: text)
        label.font = DS.sans(10)
        label.textColor = DS.textMuted
        return label
    }
}

// MARK: - PanelTabsView

/// The right panel's tab row: full-width square tabs sized by their titles,
/// a 1px divider between them and a 1px border under the whole row. The active tab
/// sits one step lighter than the chrome and wears a 2px accent rule along
/// its bottom edge; inactive tabs are flat and fill faintly on hover.
/// Selection is owned by the editor (each panel is built with its own tab
/// marked active).
final class PanelTabsView: NSView {
    private let titles: [String]
    private let activeIndex: Int
    private let onSelect: (Int) -> Void
    private var hoveredIndex: Int?

    init(titles: [String], activeIndex: Int, onSelect: @escaping (Int) -> Void) {
        self.titles = titles
        self.activeIndex = activeIndex
        self.onSelect = onSelect
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("PanelTabsView does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: DS.tabHeight)
    }

    /// The tabs' left edges and the row's right one, for the row width they
    /// were measured at.
    private var edges: (width: CGFloat, values: [CGFloat])?

    /// Widths PROPORTIONAL TO THE TEXT: each tab is its title's own width
    /// (measured in the active tab's heavier face, so selecting a tab never
    /// reflows the row) plus an equal share of what is left over. Equal
    /// widths gave "Info" the room "Navigator" needed, and six titles do not
    /// fit a 304 pt panel that way. A row too narrow for its text scales
    /// every tab down by the same factor. The boundaries are rounded and the
    /// last one is the row's edge, so N tabs always tile the row exactly.
    private func tabEdges() -> [CGFloat] {
        if let edges, edges.width == bounds.width { return edges.values }
        let font = DS.sans(12, weight: .semibold)
        let natural = titles.map { $0.size(withAttributes: [.font: font]).width }
        let total = natural.reduce(0, +)
        let spare = bounds.width - total
        let count = CGFloat(max(titles.count, 1))
        var values: [CGFloat] = [0]
        var right: CGFloat = 0
        for width in natural {
            right += spare >= 0 ? width + spare / count : width * bounds.width / max(total, 1)
            values.append(right.rounded())
        }
        values[values.count - 1] = bounds.width
        edges = (bounds.width, values)
        return values
    }

    private func tabRect(_ index: Int) -> NSRect {
        let values = tabEdges()
        guard index >= 0, index + 1 < values.count else { return .zero }
        return NSRect(
            x: values[index], y: 0, width: values[index + 1] - values[index],
            height: bounds.height)
    }

    private func tabIndex(at point: NSPoint) -> Int? {
        titles.indices.first { tabRect($0).contains(point) }
    }

    /// The centre of the tab with this title in this view's coordinates, or nil when the row
    /// has none: the demo driver's `{"tab"}` target, since the tabs are drawn, not views.
    func tabCenter(titled title: String) -> NSPoint? {
        guard let index = titles.firstIndex(of: title) else { return nil }
        let rect = tabRect(index)
        return rect.isEmpty ? nil : NSPoint(x: rect.midX, y: rect.midY)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Owner-filtered — see the pitfall in `StickerButton` above.
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(
            NSTrackingArea(
                rect: bounds,
                options: [.mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow],
                owner: self, userInfo: nil))
    }

    private func updateHover(with event: NSEvent) {
        let index = tabIndex(at: convert(event.locationInWindow, from: nil))
        let hovered = index == activeIndex ? nil : index
        if hovered != hoveredIndex {
            hoveredIndex = hovered
            needsDisplay = true
        }
    }

    override func mouseEntered(with event: NSEvent) { updateHover(with: event) }
    override func mouseMoved(with event: NSEvent) { updateHover(with: event) }

    override func mouseExited(with event: NSEvent) {
        guard hoveredIndex != nil else { return }
        hoveredIndex = nil
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard let index = tabIndex(at: point), index != activeIndex else { return }
        onSelect(index)
    }

    override func draw(_ dirtyRect: NSRect) {
        for (index, title) in titles.enumerated() {
            let rect = tabRect(index)
            if index == activeIndex || index == hoveredIndex {
                DS.hoverFill.setFill()
                rect.fill()
            }
            let attributes: [NSAttributedString.Key: Any] = [
                .font: index == activeIndex ? DS.sans(12, weight: .semibold) : DS.sans(12),
                .foregroundColor: index == activeIndex ? DS.textStrong : DS.textMuted,
            ]
            let size = title.size(withAttributes: attributes)
            title.draw(
                at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2),
                withAttributes: attributes)
        }

        DS.border.setFill()
        for index in 1..<max(titles.count, 1) {
            NSRect(x: tabRect(index).minX, y: 0, width: 1, height: bounds.height).fill()
        }
        NSRect(x: 0, y: bounds.height - 1, width: bounds.width, height: 1).fill()

        if titles.indices.contains(activeIndex) {
            let active = tabRect(activeIndex)
            DS.accent.setFill()
            NSRect(x: active.minX, y: bounds.height - 2, width: active.width, height: 2).fill()
        }
    }
}

// MARK: - Modal card control rows

/// How a card slider's knob travel maps to the value its row shows, reports and
/// takes. The `NSSlider` runs over `travel(min)…travel(max)`; everything outside
/// the row (its readout, its callback, `setValue`) sees values only.
enum SliderScale: Equatable {
    /// Travel is the value.
    case linear
    /// Travel is −10⁶ / value, so larger values still sit to the right. For
    /// kelvin that is the mired scale, where equal steps are equal shifts of
    /// colour; a linear 2000–50000 K track crowds tungsten to daylight into
    /// its first fifth (`WhiteBalanceSheet`'s axis). Positive ranges only.
    case reciprocal
    /// Travel is ln(value), so equal knob steps are equal ratios. A size or strength whose
    /// useful values sit near the bottom of a wide range needs it: Radius 1–500 px puts 16 px
    /// near the track's middle, where a linear track keeps it in the first thirtieth.
    /// Positive ranges only.
    case logarithmic

    func travel(_ value: Double) -> Double {
        switch self {
        case .linear: return value
        case .reciprocal: return -1e6 / Swift.max(value, 1e-6)
        case .logarithmic: return log(Swift.max(value, 1e-6))
        }
    }

    func value(atTravel travel: Double) -> Double {
        switch self {
        case .linear: return travel
        case .reciprocal: return -1e6 / Swift.min(travel, -1e-6)
        case .logarithmic: return exp(travel)
        }
    }
}

/// One row of a modal card's control grid: a 106pt right-aligned label, the
/// control at 180pt, and — for a slider — a 52pt right-aligned mono readout,
/// spaced 12pt. Exactly the 106/12/180/12/52 metrics the sheets in
/// `Sheets.swift` lay out with `NSGridView`, but a stack view per row,
/// because a modal card hides whole rows (a control this OS is too old for)
/// and a hidden arranged subview simply detaches from a stack.
///
/// `AdjustmentSheet.sliderRow` is the instance-method twin of the slider
/// case and is deliberately left alone: it is a method on a controller that
/// owns the action, wired to that sheet's live preview, and folding the two
/// together would drag the sheet's state into a shared control.
///
/// The row OWNS its callback. A free builder function has no `@objc` target
/// to hang a control's action on, and the view hierarchy already owns the
/// row, so the row is the target and the closure lives exactly as long as
/// the card does.
final class CardControlRow: NSStackView {
    private let label: NSTextField
    private var format: ((Double) -> String)?
    private var readout: NSTextField?
    private var onSlide: ((Double) -> Void)?
    private var onToggle: ((Bool) -> Void)?
    private var onSelect: ((Int) -> Void)?

    private(set) var slider: NSSlider?
    private(set) var checkbox: NSButton?
    private(set) var popUp: NSPopUpButton?
    /// How the slider's travel maps to the row's value.
    private(set) var sliderScale: SliderScale = .linear
    /// The slider row's value, on its own scale: as seeded or set
    /// (`setValue`), or as last dragged.
    private(set) var sliderValue: Double = 0
    /// The value range `addSlider` was given, which the track's ends report exactly. Two
    /// numbers, not a `ClosedRange`, so a caller's min above max cannot trap.
    private var sliderMinimum: Double = 0, sliderMaximum: Double = 0

    /// House metrics, in points.
    private static let labelWidth: CGFloat = 106
    private static let controlWidth: CGFloat = 180
    /// 64, not 52: "+0.00 EV" — the RAW Develop dialog's Exposure readout,
    /// and the Batch pane's — is eight glyphs of `DS.mono(12)` and clipped
    /// mid-glyph in the narrower column, because `NSTextField(labelWithString:)`
    /// breaks by CLIPPING (the same failure `sheetFootnote` carries a comment
    /// about). Both cards that use these rows are 560 pt wide with ~150 pt to
    /// spare beside the readout, and no other row's value grows.
    private static let readoutWidth: CGFloat = 64

    fileprivate init(label text: String) {
        label = fieldLabel(text)
        label.alignment = .right
        super.init(frame: .zero)
        orientation = .horizontal
        alignment = .centerY
        spacing = 12
        label.widthAnchor.constraint(equalToConstant: Self.labelWidth).isActive = true
        addArrangedSubview(label)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("CardControlRow does not support NSCoder")
    }

    /// Enables or disables the whole row, dimming the label with the control
    /// so a value the file cannot use still reads as a value, not a blank.
    var isEnabled: Bool = true {
        didSet {
            slider?.isEnabled = isEnabled
            checkbox?.isEnabled = isEnabled
            popUp?.isEnabled = isEnabled
            label.textColor = isEnabled ? DS.textStrong : DS.textFaint
            readout?.textColor = isEnabled ? DS.textMuted : DS.textFaint
        }
    }

    fileprivate func addSlider(
        min: Double, max: Double, value: Double, scale: SliderScale,
        format: @escaping (Double) -> String, onChange: @escaping (Double) -> Void
    ) {
        sliderScale = scale
        sliderValue = value
        sliderMinimum = min
        sliderMaximum = max
        let slider = NSSlider(
            value: scale.travel(value), minValue: scale.travel(min), maxValue: scale.travel(max),
            target: self, action: #selector(sliderChanged(_:)))
        slider.isContinuous = true
        // Only a linear track's travel 0 is the value 0.
        if scale == .linear { zeroCentred(slider) }
        slider.widthAnchor.constraint(equalToConstant: Self.controlWidth).isActive = true
        let readout = NSTextField(labelWithString: format(value))
        readout.font = DS.mono(12)
        readout.textColor = DS.textMuted
        readout.alignment = .right
        readout.widthAnchor.constraint(equalToConstant: Self.readoutWidth).isActive = true
        self.slider = slider
        self.readout = readout
        self.format = format
        onSlide = onChange
        addArrangedSubview(slider)
        addArrangedSubview(readout)
    }

    fileprivate func addCheckbox(
        title: String, on: Bool, onChange: @escaping (Bool) -> Void
    ) {
        let button = NSButton(
            checkboxWithTitle: title, target: self, action: #selector(checkboxChanged(_:)))
        button.state = on ? .on : .off
        button.font = DS.sans(13)
        checkbox = button
        onToggle = onChange
        addArrangedSubview(button)
    }

    fileprivate func addPopUp(
        titles: [String], selected: Int, onChange: @escaping (Int) -> Void
    ) {
        let popUp = NSPopUpButton(frame: .zero, pullsDown: false)
        popUp.addItems(withTitles: titles)
        popUp.selectItem(at: Swift.max(0, Swift.min(selected, titles.count - 1)))
        popUp.target = self
        popUp.action = #selector(popUpChanged(_:))
        popUp.widthAnchor.constraint(equalToConstant: Self.controlWidth).isActive = true
        self.popUp = popUp
        onSelect = onChange
        addArrangedSubview(popUp)
    }

    /// Moves the slider and its readout WITHOUT calling back — what a Reset
    /// button needs, so restoring twelve controls does not fire twelve
    /// changes.
    func setValue(_ value: Double) {
        sliderValue = value
        slider?.doubleValue = sliderScale.travel(value)
        if let format = format { readout?.stringValue = format(value) }
    }

    /// The silent twin of `setValue` for a checkbox row.
    func setOn(_ on: Bool) {
        checkbox?.state = on ? .on : .off
    }

    /// The silent twin of `setValue` for a pop-up row.
    func setSelected(_ index: Int) {
        popUp?.selectItem(at: index)
    }

    /// A knob still where `sliderValue` put it (a click that did not drag)
    /// reports that value exactly: mapping its travel back can land an ulp
    /// away, and a seeded value that came back different would read as an edit.
    /// A knob at either end reports that end of the range exactly, and one
    /// between reports its mapped value clamped into the range: ln and exp (or
    /// a reciprocal) can land an ulp outside the bounds, which the core refuses
    /// by name (`hdr_local_adaptation.rs` takes no radius over 500 and no
    /// strength under 0.1).
    @objc private func sliderChanged(_ sender: NSSlider) {
        let travel = sender.doubleValue
        if travel != sliderScale.travel(sliderValue) {
            if travel == sender.minValue {
                sliderValue = sliderMinimum
            } else if travel == sender.maxValue {
                sliderValue = sliderMaximum
            } else {
                let mapped = sliderScale.value(atTravel: travel)
                sliderValue = Swift.min(Swift.max(mapped, sliderMinimum), sliderMaximum)
            }
        }
        if let format = format { readout?.stringValue = format(sliderValue) }
        onSlide?(sliderValue)
    }

    @objc private func checkboxChanged(_ sender: NSButton) {
        onToggle?(sender.state == .on)
    }

    @objc private func popUpChanged(_ sender: NSPopUpButton) {
        onSelect?(sender.indexOfSelectedItem)
    }
}

/// A labelled slider row with a formatted readout (see `CardControlRow`);
/// `scale` is how the knob's travel maps to the value (`SliderScale`).
func cardSliderRow(
    label: String, min: Double, max: Double, value: Double, scale: SliderScale = .linear,
    format: @escaping (Double) -> String, onChange: @escaping (Double) -> Void
) -> CardControlRow {
    let row = CardControlRow(label: label)
    row.addSlider(
        min: min, max: max, value: value, scale: scale, format: format, onChange: onChange)
    return row
}

/// A labelled checkbox row (see `CardControlRow`).
func cardCheckboxRow(
    label: String, title: String, on: Bool, onChange: @escaping (Bool) -> Void
) -> CardControlRow {
    let row = CardControlRow(label: label)
    row.addCheckbox(title: title, on: on, onChange: onChange)
    return row
}

/// A labelled pop-up row (see `CardControlRow`).
func cardPopupRow(
    label: String, titles: [String], selected: Int, onChange: @escaping (Int) -> Void
) -> CardControlRow {
    let row = CardControlRow(label: label)
    row.addPopUp(titles: titles, selected: selected, onChange: onChange)
    return row
}

/// A labelled row around a control the caller builds, wires and owns (see `CardControlRow`):
/// the house 106 pt right-aligned label, 12 pt, then `control` at its own width, so a dialog's
/// own row (a preset pop-up, a channel pop-up) shares the label and control columns of the
/// grid rows below it. The row's `isEnabled` reaches only its label.
func cardRow(label: String, control: NSView) -> CardControlRow {
    let row = CardControlRow(label: label)
    row.addArrangedSubview(control)
    return row
}
