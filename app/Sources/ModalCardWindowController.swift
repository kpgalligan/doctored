import AppKit

/// An app-modal window hosting one `makeSheetView` card — the presentation
/// for a dialog that has to run when there is no window to hang a sheet
/// from, and whose Cancel must be able to abandon the thing that was about
/// to be created.
///
/// **Why this exists at all.** Every other dialog in the app is a
/// document-modal sheet, which is the right default: it belongs to a window
/// and does not stop the world. But `ImageDocument.read(from:ofType:)` runs
/// synchronously, on the main thread, BEFORE `makeWindowControllers()` — so
/// during a RAW open there is no window, no document and no run loop to
/// return to. The RAW Develop dialog has to decide before the pixels land
/// and has to be able to open nothing at all, and only an app-modal
/// presentation can do that. It is the first `NSApp.runModal(for:)` in the
/// app, and it is a shared file rather than a private detail because Batch
/// needs the same thing.
///
/// The card is any view the `Sheets.swift` builders produce, so a modal
/// dialog looks exactly like a sheet: same 22pt insets, same title, same
/// button row — and `makeButtonRow` gives Return and Escape for free.
///
/// **One title.** A card with a heading (`SheetCardView.sheetTitle`) shows its
/// name once, as a sheet does: the window hides its title text. `window.title`
/// is still set, for the Window menu, VoiceOver, the probes' `ModalSteps` and
/// the demo driver, which find a card by it. A card with no heading keeps the
/// title text visible. A caller that swaps cards later keeps the first card's
/// rule.
///
/// **Where it opens.** A card is centred on the screen unless the caller gives
/// it a `ModalCardPlacement`: then it opens beside the window whose picture it
/// previews, or where the person last moved it.
final class ModalCardWindowController: NSWindowController {
    /// The card's place beside a window, or nil to centre it on the screen.
    let placement: ModalCardPlacement?

    init(title: String, card: NSView, placement: ModalCardPlacement? = nil) {
        self.placement = placement
        let window = NSWindow(
            contentRect: NSRect(origin: .zero, size: card.fittingSize),
            styleMask: [.titled], backing: .buffered, defer: false)
        window.title = title
        window.titleVisibility = (card as? SheetCardView)?.sheetTitle == nil ? .visible : .hidden
        window.contentView = card
        window.setContentSize(card.fittingSize)
        // A modal window that vanishes when the user clicks another app has
        // no way back: the modal session still owns the main run loop, so
        // nothing else in this app can be reached to bring it forward.
        window.hidesOnDeactivate = false
        super.init(window: window)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ModalCardWindowController does not support NSCoder")
    }

    /// Runs the modal session and returns `.OK` or `.cancel`.
    ///
    /// The three lines before `runModal` are for the case that fires FIRST
    /// in real life: double-clicking a RAW in Finder while Doctored is not
    /// running puts this inside `NSDocumentController`'s launch-time open,
    /// before the app is active. A modal window raised on an inactive app
    /// appears behind everything, reachable only through the Dock, while a
    /// modal run loop spins inside launch — so the app is activated, the
    /// window placed (beside its anchor, or centred), and it is made key and
    /// ordered front explicitly. Under `DR_BACKGROUND=1` an inactive app skips
    /// the activation and orders the card behind instead (`BackgroundLaunch`).
    /// A placed card the person moved is remembered as it closes.
    func runModal() -> NSApplication.ModalResponse {
        guard let window = window else { return .cancel }
        if !BackgroundLaunch.keepsWindowsBehind { NSApp.activate(ignoringOtherApps: true) }
        if let frame = placement?.frame(for: window) {
            window.setFrame(frame, display: false)
        } else {
            window.center()
        }
        // A feature-video take only (DR_DEMO_DRIVER=1).
        DemoDriver.placeModal(window, anchored: placement != nil)
        BackgroundLaunch.present(window)
        let shown = window.frame
        let response = NSApp.runModal(for: window)
        placement?.remember(window.frame, shown: shown)
        window.orderOut(nil)
        return response
    }

    /// Resizes the window to its card's fitting size after rows appeared or
    /// disappeared, keeping the top edge where it is — the Batch window's
    /// `resize(to:)` arithmetic.
    func refit() {
        guard let window, let card = window.contentView else { return }
        card.layoutSubtreeIfNeeded()
        let framed = window.frameRect(
            forContentRect: NSRect(origin: .zero, size: card.fittingSize))
        var frame = window.frame
        frame.origin.y += frame.height - framed.height
        frame.size = framed.size
        window.setFrame(frame, display: true)
    }

    /// Ends the session started by `runModal`, from a button action.
    func end(_ response: NSApplication.ModalResponse) {
        NSApp.stopModal(withCode: response)
    }
}

/// A modal card's view controller: the card is its view, so a sheet (the Color Picker) can be
/// presented on the card's window (`presentAsSheet`) and closed with `dismiss`.
final class ModalCardHost: NSViewController {
    private let card: NSView

    init(card: NSView) {
        self.card = card
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ModalCardHost does not support NSCoder")
    }

    override func loadView() {
        view = card
    }
}

/// Where a modal card that previews a window's picture opens: beside that
/// window (its `anchor`), so the picture stays in view, and after the person
/// has moved the card, where they left it.
///
/// The first open puts the card's top level with the anchor's top, `gap` to
/// its right when the card fits wholly on the anchor's screen there, else `gap`
/// to its left, else inside the anchor's content at its top-right corner,
/// `inset` from both edges. The result is fitted onto the displays
/// (`WindowFrameFit`).
///
/// The memory is the card's top-left corner, written only when the card
/// closes somewhere other than where it was shown: a card closed where it
/// opened keeps following its anchor, so moving the document window never
/// leaves the card over the picture. It is an app-wide VIEW PREFERENCE with no
/// MCP twin (app/CLAUDE.md's exemption), and, as `EditorWindowMemory`, it is
/// neither read nor written under automation: `defaults` is nil there, unless
/// a probe hands it a private suite.
struct ModalCardPlacement {
    /// The window whose picture the card leaves visible.
    weak var anchor: NSWindow?
    /// The defaults key; the value is `[x, top]` as `[Double]`.
    let memoryKey: String

    /// Where the memory lives; nil under automation (`AutomationAlerts.isEnabled`).
    static var defaults: UserDefaults? = AutomationAlerts.isEnabled ? nil : .standard
    /// Card to anchor, beside it.
    static let gap: CGFloat = 8
    /// Card to the content's edges, inside it.
    static let inset: CGFloat = 16

    /// The first-open origin for a `card`-sized window beside `anchor` (its
    /// frame), within `visible`, or inside `content` (the anchor's content
    /// rect) when neither side has room.
    static func firstOrigin(card: NSSize, anchor: NSRect, content: NSRect,
                            visible: NSRect) -> NSPoint {
        let bottom = anchor.maxY - card.height
        let right = NSRect(x: anchor.maxX + gap, y: bottom, width: card.width, height: card.height)
        if visible.contains(right) { return right.origin }
        let left = NSRect(x: anchor.minX - gap - card.width, y: bottom,
                          width: card.width, height: card.height)
        if visible.contains(left) { return left.origin }
        return insideOrigin(card: card, content: content)
    }

    /// The origin that puts a `card`-sized window at `content`'s top-right
    /// corner, `inset` from both edges.
    static func insideOrigin(card: NSSize, content: NSRect) -> NSPoint {
        NSPoint(x: content.maxX - inset - card.width, y: content.maxY - inset - card.height)
    }

    /// The remembered top-left corner, when there is one and it is finite.
    private var rememberedTopLeft: NSPoint? {
        guard let values = Self.defaults?.array(forKey: memoryKey) as? [Double],
              values.count == 2, values.allSatisfy(\.isFinite)
        else { return nil }
        return NSPoint(x: values[0], y: values[1])
    }

    /// The card's frame: at the remembered top-left, else beside the anchor;
    /// nil when there is neither, and the caller centres the card.
    func frame(for card: NSWindow) -> NSRect? {
        let size = card.frame.size
        let screen = anchor?.screen ?? NSScreen.main
        let visibleFrames = NSScreen.screens.map(\.visibleFrame)
        let placed: NSRect
        if let topLeft = rememberedTopLeft {
            placed = NSRect(x: topLeft.x, y: topLeft.y - size.height,
                            width: size.width, height: size.height)
        } else if let anchor {
            let visible = screen?.visibleFrame ?? anchor.frame
            let origin = Self.firstOrigin(
                card: size, anchor: anchor.frame,
                content: anchor.contentRect(forFrameRect: anchor.frame), visible: visible)
            placed = NSRect(origin: origin, size: size)
        } else {
            return nil
        }
        return WindowFrameFit.fitted(placed, visibleFrames: visibleFrames,
                                     fallback: screen?.visibleFrame ?? placed)
    }

    /// Remembers `closed`'s top-left when it moved more than half a point
    /// from `shown`, the frame `runModal` showed; a refit keeps the top edge,
    /// so it is no move. Nothing is written while `defaults` is nil.
    func remember(_ closed: NSRect, shown: NSRect) {
        guard let defaults = Self.defaults,
              abs(closed.minX - shown.minX) > 0.5 || abs(closed.maxY - shown.maxY) > 0.5
        else { return }
        defaults.set([Double(closed.minX), Double(closed.maxY)], forKey: memoryKey)
    }
}
