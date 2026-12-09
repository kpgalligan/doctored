import AppKit

/// The editor's left tool rail: one 34pt icon slot per entry in the groups
/// passed at init (`EditorTool.railGroups`), stacked top to bottom, with the
/// foreground/background color swatches pinned at the bottom. The pair's two
/// empty corners hold its glyphs: swap (top-right, X) and default colours
/// (bottom-left, D).
///
/// A slot standing for more than one tool draws whichever member is current
/// plus a small solid triangle in its bottom-right corner: clicking the slot
/// picks that member, and a menu of all of them drops from a click in the
/// 13×13pt zone around the triangle, a right-click or Control-click anywhere
/// on the slot, or a press held for `holdDelay` (the press still picks the
/// member first). Each group remembers the member last selected, so it
/// returns to the tool the user actually works with — and the rail keeps its
/// height as tools are added to a group.
///
/// Both the slots and the dropdown items dispatch their tool's action up the
/// responder chain (nil target), exactly like the Tools menu, so the
/// editor's own validation enables the items and checks the active tool.
final class ToolRailView: NSView {
    /// A hit zone: which slot the pointer is over, and whether it is in
    /// that slot's triangle zone rather than on its icon.
    private struct Zone: Equatable {
        let slot: Int
        let triangle: Bool
    }

    /// Top-to-bottom slots; every EditorTool appears in exactly one.
    private let groups: [[EditorTool]]
    /// Per group, the member its slot currently stands for.
    private var currentMember: [EditorTool]
    private(set) var selectedTool: EditorTool
    /// While a modal session owns the canvas (`meshWarpChromeDidChange`) no slot is drawn as
    /// current; the selected tool is kept, and is current again after it.
    var isSuspended = false { didSet { needsDisplay = true } }
    private var hovered: Zone?
    /// How long a press on a grouped slot is held before its menu drops.
    private let holdDelay: TimeInterval = 0.4
    /// The armed hold: the slot pressed, and the timer that opens its menu.
    private var holdTimer: Timer?
    private var heldSlot: Int?

    var foregroundSwatchColor: NSColor = .black {
        didSet { needsDisplay = true }
    }
    var backgroundSwatchColor: NSColor = .white {
        didSet { needsDisplay = true }
    }
    var isToolAvailable: ((EditorTool) -> Bool)? { didSet { needsDisplay = true } }
    var onPickForeground: (() -> Void)?
    var onPickBackground: (() -> Void)?
    var onSwapColors: (() -> Void)?
    var onResetColors: (() -> Void)?

    private let slotGap: CGFloat = 3
    private let slotTopPadding: CGFloat = 8
    private let iconPointSize: CGFloat = 19
    private let triangleLeg: CGFloat = 7
    private let triangleInset: CGFloat = 1
    private let triangleZoneSize: CGFloat = 13
    private let swatchSize: CGFloat = 28
    private let swatchLeading: CGFloat = 5
    private let swatchBottomInset: CGFloat = 10
    /// The background swatch sits this far down and right of the foreground.
    private let swatchStagger = NSSize(width: 10, height: 14)

    /// Kept alive because `addToolTip` does not retain its string owners. Readable so the
    /// jobs-probe's "tool keys" case can see the text a remap left registered.
    private(set) var toolTipOwners: [NSString] = []

    init(groups: [[EditorTool]]) {
        assert(!groups.contains { $0.isEmpty }, "a rail group needs at least one tool")
        assert(
            groups.flatMap { $0 }.count == EditorTool.allCases.count
                && Set(groups.flatMap { $0 }) == Set(EditorTool.allCases),
            "the rail groups must list every EditorTool exactly once")
        self.groups = groups
        self.currentMember = groups.map { $0.first ?? .select }
        self.selectedTool = groups.first?.first ?? .select
        super.init(frame: .zero)
        wantsLayer = true
        // A remapped tool key (`ToolKeys`) rewrites the slot tooltips.
        NotificationCenter.default.addObserver(
            self, selector: #selector(shortcutLibraryDidChange(_:)),
            name: .shortcutLibraryDidChange, object: nil)
    }

    @objc private func shortcutLibraryDidChange(_ note: Notification) {
        rebuildToolTips()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ToolRailView does not support NSCoder")
    }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: DS.railWidth, height: NSView.noIntrinsicMetric)
    }

    /// Mirrors the editor's tool into the rail: the tool's slot becomes the
    /// selected one and starts standing for that tool. Display only —
    /// nothing here re-dispatches an action.
    func setSelectedTool(_ tool: EditorTool) {
        guard tool != selectedTool else { return }
        selectedTool = tool
        if let group = groups.firstIndex(where: { $0.contains(tool) }) {
            currentMember[group] = tool
        }
        rebuildToolTips()
        needsDisplay = true
    }

    // MARK: - Geometry

    /// A point of the slot a click on would select `tool`, as fractions of the slot from its top
    /// left (its centre by default): its group's slot while `tool` is that group's current
    /// member, else nil (another member stands there, and a click would select it). The demo
    /// driver aims its clicks here (`DemoDriverTargets`), and rests off centre so the pointer
    /// leaves a slot's glyph or corner triangle in sight.
    func slotPoint(for tool: EditorTool, at fraction: CGPoint = CGPoint(x: 0.5, y: 0.5)) -> NSPoint? {
        guard let index = groups.firstIndex(where: { $0.contains(tool) }),
              currentMember[index] == tool
        else { return nil }
        let slot = slotRect(index)
        return NSPoint(
            x: slot.minX + fraction.x * slot.width, y: slot.minY + fraction.y * slot.height)
    }

    /// The colour controls drawn under the slots: the two swatches and the two glyphs.
    enum SwatchPart: String, CaseIterable {
        case foreground, background, swap
        case defaultColors = "default"
    }

    /// Where a click on `part` lands (the demo driver's `{"rail": …}` target), or nil while
    /// the swatches do not fit and take no clicks. The background swatch's point is in the
    /// strip the foreground swatch leaves uncovered, since `mouseDown` gives the overlap to the
    /// foreground.
    func swatchPoint(_ part: SwatchPart) -> NSPoint? {
        guard swatchesFit else { return nil }
        switch part {
        case .foreground: return NSPoint(x: foregroundSwatchRect.midX, y: foregroundSwatchRect.midY)
        case .background:
            let rect = backgroundSwatchRect
            return NSPoint(x: rect.maxX - swatchStagger.width / 2,
                           y: rect.maxY - swatchStagger.height / 2)
        case .swap: return NSPoint(x: swapGlyphRect.midX, y: swapGlyphRect.midY)
        case .defaultColors:
            return NSPoint(x: defaultColorsGlyphRect.midX, y: defaultColorsGlyphRect.midY)
        }
    }

    private func slotRect(_ index: Int) -> NSRect {
        NSRect(
            x: (DS.railWidth - DS.railSlot) / 2,
            y: slotTopPadding + CGFloat(index) * (DS.railSlot + slotGap),
            width: DS.railSlot, height: DS.railSlot)
    }

    /// The triangle's click zone — the bottom-right corner of a grouped
    /// slot, empty for a slot standing for a single tool.
    private func triangleZoneRect(_ index: Int) -> NSRect {
        guard groups[index].count > 1 else { return .zero }
        let slot = slotRect(index)
        return NSRect(
            x: slot.maxX - triangleZoneSize, y: slot.maxY - triangleZoneSize,
            width: triangleZoneSize, height: triangleZoneSize)
    }

    private var backgroundSwatchRect: NSRect {
        NSRect(
            x: swatchLeading + swatchStagger.width,
            y: bounds.height - swatchBottomInset - swatchSize,
            width: swatchSize, height: swatchSize)
    }

    private var foregroundSwatchRect: NSRect {
        backgroundSwatchRect.offsetBy(dx: -swatchStagger.width, dy: -swatchStagger.height)
    }

    /// The swap glyph: the pair's empty top-right corner.
    private var swapGlyphRect: NSRect {
        let fg = foregroundSwatchRect
        return NSRect(
            x: fg.maxX, y: fg.minY, width: swatchStagger.width, height: swatchStagger.height)
    }

    /// The default-colours glyph: the pair's empty bottom-left corner.
    private var defaultColorsGlyphRect: NSRect {
        let fg = foregroundSwatchRect
        return NSRect(
            x: fg.minX, y: fg.maxY, width: swatchStagger.width, height: swatchStagger.height)
    }

    /// False when the rail is too short for the swatches to sit clear of
    /// the slots (a small window): they then neither draw nor take clicks,
    /// rather than painting over — and stealing clicks from — the bottom
    /// slots. The color panel stays reachable through the options bar's
    /// swatches.
    private var swatchesFit: Bool {
        let lastSlotMaxY = slotTopPadding
            + CGFloat(groups.count) * (DS.railSlot + slotGap) - slotGap
        return foregroundSwatchRect.minY >= lastSlotMaxY + 8
    }

    private func zone(at point: NSPoint) -> Zone? {
        for index in groups.indices where slotRect(index).contains(point) {
            return Zone(slot: index, triangle: triangleZoneRect(index).contains(point))
        }
        return nil
    }

    // MARK: - Tooltips

    /// Slot tooltips name each slot's CURRENT member, so they are rebuilt on
    /// geometry changes and whenever selection rewrites a group's memory.
    private func rebuildToolTips() {
        removeAllToolTips()
        toolTipOwners.removeAll()
        for index in groups.indices {
            let tool = currentMember[index]
            addToolTip(tool.displayNameWithKey, in: slotRect(index))
        }
        guard swatchesFit else { return }
        // Background first: the foreground swatch overlaps it on top, so it
        // should win the overlap for clicks and tips alike.
        addToolTip("Background Color", in: backgroundSwatchRect)
        addToolTip("Foreground Color", in: foregroundSwatchRect)
        addToolTip("Switch Foreground and Background Colors (X)", in: swapGlyphRect)
        addToolTip("Default Foreground and Background Colors (D)", in: defaultColorsGlyphRect)
    }

    private func addToolTip(_ text: String, in rect: NSRect) {
        let owner = text as NSString
        toolTipOwners.append(owner)
        addToolTip(rect, owner: owner, userData: nil)
    }

    // MARK: - Mouse

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Owner-filtered — see the pitfall in `StickerButton.updateTrackingAreas` (Controls.swift).
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(
            NSTrackingArea(
                rect: bounds,
                options: [.mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow],
                owner: self, userInfo: nil))
        rebuildToolTips()
    }

    override func mouseMoved(with event: NSEvent) {
        setHovered(zone(at: convert(event.locationInWindow, from: nil)))
    }

    override func mouseExited(with event: NSEvent) {
        setHovered(nil)
    }

    private func setHovered(_ zone: Zone?) {
        guard zone != hovered else { return }
        hovered = zone
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        cancelHold()
        let point = convert(event.locationInWindow, from: nil)
        if swatchesFit {
            if swapGlyphRect.contains(point) {
                onSwapColors?()
                return
            }
            if defaultColorsGlyphRect.contains(point) {
                onResetColors?()
                return
            }
            if foregroundSwatchRect.contains(point) {
                onPickForeground?()
                return
            }
            if backgroundSwatchRect.contains(point) {
                onPickBackground?()
                return
            }
        }
        guard let zone = zone(at: point) else { return }
        let grouped = groups[zone.slot].count > 1
        if zone.triangle || (grouped && event.modifierFlags.contains(.control)) {
            showGroupMenu(zone.slot)
            return
        }
        let member = currentMember[zone.slot]
        if !member.planned, isToolAvailable?(member) != false {
            NSApp.sendAction(member.action, to: nil, from: self)
        } else {
            NSSound.beep()
        }
        if grouped { armHold(zone.slot) }
    }

    override func rightMouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard let zone = zone(at: point), groups[zone.slot].count > 1 else {
            super.rightMouseDown(with: event)
            return
        }
        cancelHold()
        showGroupMenu(zone.slot)
    }

    override func mouseUp(with event: NSEvent) {
        cancelHold()
    }

    override func mouseDragged(with event: NSEvent) {
        guard let slot = heldSlot else { return }
        if !slotRect(slot).contains(convert(event.locationInWindow, from: nil)) { cancelHold() }
    }

    override func viewWillMove(toWindow newWindow: NSWindow?) {
        cancelHold()
        super.viewWillMove(toWindow: newWindow)
    }

    /// Opens `slot`'s menu once the press that picked its member has been held
    /// for `holdDelay`; a release, a drag off the slot or leaving the window
    /// cancels it. `.common` mode, so the timer fires however the run loop runs.
    private func armHold(_ slot: Int) {
        cancelHold()
        heldSlot = slot
        let timer = Timer(timeInterval: holdDelay, repeats: false) { [weak self] _ in
            guard let self, let slot = self.heldSlot else { return }
            self.holdTimer = nil
            self.heldSlot = nil
            self.showGroupMenu(slot)
        }
        RunLoop.main.add(timer, forMode: .common)
        holdTimer = timer
    }

    private func cancelHold() {
        holdTimer?.invalidate()
        holdTimer = nil
        heldSlot = nil
    }

    /// A grouped slot's dropdown. The bare tool keys ride along as key
    /// equivalents with an EMPTY modifier mask (the default would draw — and
    /// match — ⌘M); a popped-up menu is transient, so unlike a main-menu
    /// equivalent this can never steal a keystroke from text editing.
    private func showGroupMenu(_ index: Int) {
        // The pointer is about to leave for the menu, so drop the hover
        // rather than leaving the slot lit behind it.
        setHovered(nil)
        let menu = NSMenu()
        menu.minimumWidth = DS.menuMinWidth
        for tool in groups[index] {
            let item = NSMenuItem(
                title: tool.displayName, action: tool.action, keyEquivalent: tool.keyCharacter)
            item.keyEquivalentModifierMask = []
            item.image = NSImage(
                systemSymbolName: tool.symbol, accessibilityDescription: tool.displayName)
            if tool.planned || isToolAvailable?(tool) == false {
                item.attributedTitle = Self.plannedTitle(tool.displayName)
            }
            menu.addItem(item)
        }
        let slot = slotRect(index)
        PopUpMenu.show(menu, NSPoint(x: bounds.maxX + 4, y: slot.minY), self)
    }

    /// "Name   SOON" for a tool that hasn't landed. The item stays enabled
    /// here; the editor's validation disables it through the responder chain
    /// like every other tool item.
    private static func plannedTitle(_ name: String) -> NSAttributedString {
        let title = NSMutableAttributedString(
            string: name, attributes: [.font: NSFont.menuFont(ofSize: 0)])
        title.append(
            NSAttributedString(
                string: "   SOON",
                attributes: [.font: DS.mono(9), .foregroundColor: DS.textFaint]))
        return title
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        DS.chromeBackground.setFill()
        bounds.fill()
        DS.border.setFill()
        NSRect(x: bounds.maxX - 1, y: 0, width: 1, height: bounds.height).fill()
        for index in groups.indices {
            drawSlot(index)
        }
        // Background first so the foreground swatch overlaps it on top.
        if swatchesFit {
            drawSwatch(backgroundSwatchColor, in: backgroundSwatchRect)
            drawSwatch(foregroundSwatchColor, in: foregroundSwatchRect)
            drawSwapGlyph(in: swapGlyphRect)
            drawDefaultColorsGlyph(in: defaultColorsGlyphRect)
        }
    }

    /// Two opposed arrows, centred in the pair's top-right corner.
    private func drawSwapGlyph(in rect: NSRect) {
        if let icon = NSImage(
            systemSymbolName: "arrow.left.arrow.right",
            accessibilityDescription: "Switch Foreground and Background Colors")?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 8, weight: .regular))
        {
            let tinted = icon.tinted(with: DS.textMuted)
            let size = tinted.size
            tinted.draw(
                in: NSRect(
                    x: rect.midX - size.width / 2, y: rect.midY - size.height / 2,
                    width: size.width, height: size.height))
        } else {
            let attributes: [NSAttributedString.Key: Any] = [
                .font: DS.sans(9), .foregroundColor: DS.textMuted,
            ]
            let glyph = "⇄"
            let size = glyph.size(withAttributes: attributes)
            glyph.draw(
                at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2),
                withAttributes: attributes)
        }
    }

    /// The reset colours themselves, in miniature: a black square over a
    /// white one, centred in the pair's bottom-left corner. Literal black and
    /// white are data here, as the swatch colours are.
    private func drawDefaultColorsGlyph(in rect: NSRect) {
        let side: CGFloat = 6
        let offset: CGFloat = 3
        let origin = NSPoint(
            x: rect.midX - (side + offset) / 2, y: rect.midY - (side + offset) / 2)
        drawSwatch(
            .white,
            in: NSRect(x: origin.x + offset, y: origin.y + offset, width: side, height: side))
        drawSwatch(.black, in: NSRect(x: origin.x, y: origin.y, width: side, height: side))
    }

    private func drawSlot(_ index: Int) {
        let rect = slotRect(index)
        let tool = currentMember[index]
        let selected = !isSuspended && groups[index].contains(selectedTool)
        var tint = DS.textMuted
        if selected {
            let path = NSBezierPath(
                roundedRect: rect, xRadius: DS.railSlotRadius, yRadius: DS.railSlotRadius)
            DS.selectionFill.setFill()
            path.fill()
            let border = NSBezierPath(
                roundedRect: rect.insetBy(dx: 0.5, dy: 0.5),
                xRadius: DS.railSlotRadius, yRadius: DS.railSlotRadius)
            border.lineWidth = 1
            DS.accent.withAlphaComponent(0.6).setStroke()
            border.stroke()
            tint = DS.accent
        } else if hovered?.slot == index {
            // The triangle zone shares the slot's hover fill — the whole
            // slot lights as one; the zone only decides what a click does.
            let path = NSBezierPath(
                roundedRect: rect, xRadius: DS.railSlotRadius, yRadius: DS.railSlotRadius)
            DS.hoverFill.setFill()
            path.fill()
            tint = DS.textStrong
        }
        if tool.planned {
            tint = tint.withAlphaComponent(0.42)
        }

        if let icon = NSImage(
            systemSymbolName: tool.symbol, accessibilityDescription: tool.displayName)?
            .withSymbolConfiguration(
                NSImage.SymbolConfiguration(pointSize: iconPointSize, weight: .regular))
        {
            let tinted = icon.tinted(with: tint)
            let size = tinted.size
            tinted.draw(
                in: NSRect(
                    x: rect.midX - size.width / 2, y: rect.midY - size.height / 2,
                    width: size.width, height: size.height))
        } else {
            let attributes: [NSAttributedString.Key: Any] = [
                .font: DS.sans(15, weight: .medium), .foregroundColor: tint,
            ]
            let size = tool.fallbackGlyph.size(withAttributes: attributes)
            tool.fallbackGlyph.draw(
                at: NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2),
                withAttributes: attributes)
        }

        guard groups[index].count > 1 else { return }
        drawTriangle(in: rect)
    }

    /// The dropdown affordance: a solid right triangle tucked into the
    /// slot's bottom-right corner, hypotenuse from top-right to bottom-left.
    private func drawTriangle(in slot: NSRect) {
        let corner = NSPoint(x: slot.maxX - triangleInset, y: slot.maxY - triangleInset)
        let path = NSBezierPath()
        path.move(to: corner)
        path.line(to: NSPoint(x: corner.x, y: corner.y - triangleLeg))
        path.line(to: NSPoint(x: corner.x - triangleLeg, y: corner.y))
        path.close()
        DS.textMuted.setFill()
        path.fill()
    }

    private func drawSwatch(_ color: NSColor, in rect: NSRect) {
        let path = NSBezierPath(
            roundedRect: rect, xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        color.setFill()
        path.fill()
        let border = NSBezierPath(
            roundedRect: rect.insetBy(dx: 0.5, dy: 0.5),
            xRadius: DS.controlRadius, yRadius: DS.controlRadius)
        border.lineWidth = 1
        DS.borderStrong.setStroke()
        border.stroke()
    }
}
