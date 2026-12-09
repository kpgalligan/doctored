import AppKit

// `JobEscape` is the bare-Esc test, the text-view exemption over
// `DocumentJobs.escapeCancelsUserJob`, and the pre-override `cancelOperation` forward.
//
// `EditorWindow` uses the same rule as `JobEscape`.

/// Esc cancels the document's running UI job from a window that is not the
/// canvas: the editor window itself, and the document's
/// floating History, Snapshots and Layer Comps panels and the Actions window.
///
/// - A bare Esc (no ⌘⌥⌃) that reaches the window's `keyDown` asks the
///   rule; so does `cancelOperation`, which is how a key-interpreting view
///   (a table) passes Esc up the chain.
/// - The rule is `DocumentJobs.escapeCancelsUserJob`: it cancels on the
///   first press and swallows every later one while the job drains.
/// - A text view keeps its Esc. With no running UI job the key goes where it
///   went before: `super`, or, for `cancelOperation`, on up the chain.
enum JobEscape {
    static func isBareEscape(_ event: NSEvent) -> Bool {
        event.keyCode == 53 && event.modifierFlags.intersection([.command, .option, .control]).isEmpty
    }

    static func cancelsJob(in window: NSWindow, document: ImageDocument?) -> Bool {
        if window.firstResponder is NSText { return false }
        return DocumentJobs.escapeCancelsUserJob(on: document)
    }

    /// An unconsumed `cancelOperation` when the window's superclass does not
    /// implement it: what the responder chain did before the override.
    static func forwardCancel(_ sender: Any?, from window: NSWindow) {
        if let next = window.nextResponder {
            next.doCommand(by: #selector(NSResponder.cancelOperation(_:)))
        } else {
            NSSound.beep()
        }
    }
}

/// Where the app's panels first open: Window ▸ Styles, and a document's History, Snapshots
/// and Layer Comps.
enum PanelPlacement {
    /// How far a panel that would open over another one's title bar steps left and down.
    static let cascadeStep: CGFloat = 22

    /// The panel's first frame beside a document window whose content is `content`: its right
    /// edge on the content's right edge and its top on the panels column's top (the content's
    /// top less the options bar), so it opens over the panels rather than the canvas; then
    /// moved inside `visible` when given.
    static func firstFrame(size: NSSize, beside content: NSRect, visible: NSRect?) -> NSRect {
        let frame = NSRect(
            x: content.maxX - size.width, y: content.maxY - DS.optionsBarHeight - size.height,
            width: size.width, height: size.height)
        return clamped(frame, into: visible)
    }

    /// `frame` moved (never resized) inside `visible` when given.
    static func clamped(_ frame: NSRect, into visible: NSRect?) -> NSRect {
        guard let visible else { return frame }
        var frame = frame
        frame.origin.x = max(visible.minX, min(frame.minX, visible.maxX - frame.width))
        frame.origin.y = max(visible.minY, min(frame.minY, visible.maxY - frame.height))
        return frame
    }

    /// `frame` stepped clear of the title bars of `others`. The candidate collides with a frame
    /// when their top edges are closer than a step (less half a point, so frames exactly a step
    /// apart pass) and their x ranges overlap: tops, not whole frames, because panels of
    /// different heights clamped up from the screen's foot have tops a few points apart and
    /// would otherwise cover each other's title bar. While it collides it moves a step left
    /// and a step down, or a step up when down would take its bottom below `visible`, and is
    /// clamped; once a move has gone up every later one does too, so a frame held at the
    /// screen's foot climbs past the frames above it rather than stepping back down onto the
    /// one it first met. At most 8 moves, ending early when a move leaves it where it was.
    static func cascaded(_ frame: NSRect, past others: [NSRect], visible: NSRect?) -> NSRect {
        func collides(_ candidate: NSRect) -> Bool {
            others.contains {
                abs($0.maxY - candidate.maxY) < cascadeStep - 0.5
                    && $0.minX < candidate.maxX && candidate.minX < $0.maxX
            }
        }
        var frame = frame
        var moves = 0
        var climbing = false
        while moves < 8, collides(frame) {
            moves += 1
            var next = frame.offsetBy(dx: -cascadeStep, dy: -cascadeStep)
            if let visible, climbing || next.minY < visible.minY {
                climbing = true
                next = frame.offsetBy(dx: -cascadeStep, dy: cascadeStep)
            }
            next = clamped(next, into: visible)
            if next == frame { break }
            frame = next
        }
        return frame
    }
}

/// The document's History, Snapshots and Layer Comps panels. They float, so a click on the
/// document window leaves them in front of it, and hide while the app is inactive. Each first
/// opens beside its document window (`placeOnFirstShow`) and saves the frame a person leaves it
/// at for its kind. ⌘Z/⇧⌘Z there
/// are the document's main editor's Undo/Redo — a step, or "Cancel
/// <title>" over its running UI job — validated by the editor too; a field
/// editor in the panel keeps its own typing undo.
final class JobEscapePanel: NSPanel {
    var jobDocument: () -> ImageDocument? = { nil }

    /// The kind's saved frame, written with `saveFrame(usingName:)` and read with
    /// `setFrameUsingName(_:)` (the defaults key "NSWindow Frame <frameName>"); never
    /// `setFrameAutosaveName`, which AppKit lets only one open window hold, while each
    /// document has its own panel of each kind.
    var frameName: NSWindow.FrameAutosaveName = ""
    private var hasPositioned = false

    /// The first show's frame: the kind's saved frame, kept inside a visible frame; else beside
    /// `documentWindow` (`PanelPlacement.firstFrame`); else centred. Then stepped past every
    /// other visible document panel and floating panel (Styles, the Actions window, the command
    /// palette). Only after that does a move or resize save the frame for the kind, so a panel
    /// placed and never moved saves nothing. Later shows keep wherever the panel is.
    func placeOnFirstShow(beside documentWindow: NSWindow?) {
        guard !hasPositioned else { return }
        hasPositioned = true
        layoutIfNeeded()
        var placed: NSRect
        let visible: NSRect?
        if !frameName.isEmpty, setFrameUsingName(frameName) {
            visible = (screen ?? documentWindow?.screen ?? NSScreen.main)?.visibleFrame
            placed = PanelPlacement.clamped(frame, into: visible)
        } else if let documentWindow {
            visible = (documentWindow.screen ?? NSScreen.main)?.visibleFrame
            placed = PanelPlacement.firstFrame(
                size: frame.size,
                beside: documentWindow.contentRect(forFrameRect: documentWindow.frame),
                visible: visible)
        } else {
            center()
            visible = (screen ?? NSScreen.main)?.visibleFrame
            placed = frame
        }
        let others = NSApp.windows.filter { window in
            window !== self && window.isVisible
                && (window is JobEscapePanel || (window as? NSPanel)?.isFloatingPanel == true)
        }
        placed = PanelPlacement.cascaded(placed, past: others.map(\.frame), visible: visible)
        setFrame(placed, display: false)
        NotificationCenter.default.addObserver(
            self, selector: #selector(saveKindFrame(_:)), name: NSWindow.didMoveNotification,
            object: self)
        NotificationCenter.default.addObserver(
            self, selector: #selector(saveKindFrame(_:)), name: NSWindow.didResizeNotification,
            object: self)
    }

    @objc private func saveKindFrame(_ note: Notification) {
        guard !frameName.isEmpty else { return }
        saveFrame(usingName: frameName)
    }

    /// The editor ⌘Z/⇧⌘Z forward to; nil while a field editor here has focus.
    private var undoEditor: EditorViewController? {
        firstResponder is NSText ? nil : jobDocument()?.editors.first
    }

    @objc func undo(_ sender: Any?) {
        if let editor = undoEditor { editor.undo(sender) } else { firstResponder?.undoManager?.undo() }
    }

    @objc func redo(_ sender: Any?) {
        if let editor = undoEditor { editor.redo(sender) } else { firstResponder?.undoManager?.redo() }
    }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        guard item.action == #selector(undo(_:)) || item.action == #selector(redo(_:)) else {
            return super.validateUserInterfaceItem(item)
        }
        if let editor = undoEditor { return editor.validateUserInterfaceItem(item) }
        guard let manager = firstResponder?.undoManager else { return false }
        let undo = item.action == #selector(undo(_:))
        if let menuItem = item as? NSMenuItem {
            menuItem.title = undo ? manager.undoMenuItemTitle : manager.redoMenuItemTitle
        }
        return undo ? manager.canUndo : manager.canRedo
    }

    override func keyDown(with event: NSEvent) {
        if JobEscape.isBareEscape(event), JobEscape.cancelsJob(in: self, document: jobDocument()) { return }
        super.keyDown(with: event)
    }

    override func cancelOperation(_ sender: Any?) {
        if JobEscape.cancelsJob(in: self, document: jobDocument()) { return }
        if NSPanel.instancesRespond(to: #selector(NSResponder.cancelOperation(_:))) {
            super.cancelOperation(sender)
        } else {
            JobEscape.forwardCancel(sender, from: self)
        }
    }
}

/// The Actions window: its document is Play's target. A floating utility panel
/// (`ActionsWindowController`), so it stays in sight above the document a person
/// records in, and the document stays the main window: an `NSPanel` never becomes
/// main, so the editor's menu items validate while the Actions window is key, and
/// Play's front document is the one in front.
final class JobEscapeWindow: NSPanel {
    var jobDocument: () -> ImageDocument? = { nil }

    override func keyDown(with event: NSEvent) {
        if JobEscape.isBareEscape(event), JobEscape.cancelsJob(in: self, document: jobDocument()) { return }
        super.keyDown(with: event)
    }

    override func cancelOperation(_ sender: Any?) {
        if JobEscape.cancelsJob(in: self, document: jobDocument()) { return }
        if NSPanel.instancesRespond(to: #selector(NSResponder.cancelOperation(_:))) {
            super.cancelOperation(sender)
        } else {
            JobEscape.forwardCancel(sender, from: self)
        }
    }
}
