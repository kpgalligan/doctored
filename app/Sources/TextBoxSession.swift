import AppKit

/// What a Text-tool press asks for, answered by `TextBoxSession.mouseUp`.
enum TextPress: Equatable {
    /// A click at the press point: point text there, or the text layer under it reopened.
    case click(CGPoint)
    /// A drag: new paragraph text whose box's top-left is `origin`, `width` image px wide.
    case box(origin: CGPoint, width: CGFloat)
}

/// The Text tool's press, on the RedEyeSession pattern: the canvas owns one
/// and only points it at events, and `EditorViewController+Text.textPressed`
/// decides what the answer means. A click has no width to give, so it makes
/// point text, whose box grows as it is typed; a drag draws a paragraph box
/// of the dragged width. Only the horizontal travel counts: the box's height
/// is the text's own, so the drag sets nothing but where the lines wrap.
struct TextBoxSession {
    /// Horizontal travel under this many SCREEN points is a slipped click, never a box.
    static let clickScreenPoints: CGFloat = 6

    /// Where the press started and where the pointer is now, both in canvas
    /// coordinates (the canvas clamps them). nil between presses.
    private var anchor: CGPoint?
    private var current: CGPoint?

    mutating func mouseDown(_ point: CGPoint) {
        anchor = point
        current = point
    }

    /// A no-op without a press.
    mutating func mouseDragged(_ point: CGPoint) {
        guard anchor != nil else { return }
        current = point
    }

    /// nil without a press; `.click(press point)` while the horizontal travel
    /// is under `clickScreenPoints` on screen or under `minimumWidth` (the
    /// canvas passes one em of the current Size: a box narrower than one
    /// glyph would put every letter on its own line); else the box. Clears
    /// the press.
    mutating func mouseUp(_ point: CGPoint, magnification: CGFloat, minimumWidth: CGFloat) -> TextPress? {
        guard let anchor = anchor else { return nil }
        cancel()
        guard let box = Self.box(from: anchor, to: point, magnification: magnification,
                                 minimumWidth: minimumWidth) else {
            return .click(anchor)
        }
        return .box(origin: box.origin, width: box.width)
    }

    mutating func cancel() {
        anchor = nil
        current = nil
    }

    /// The dragged rect (canvas px) while mouseUp here would answer `.box`; nil otherwise.
    func previewRect(magnification: CGFloat, minimumWidth: CGFloat) -> CGRect? {
        guard let anchor = anchor, let current = current else { return nil }
        return Self.box(from: anchor, to: current, magnification: magnification,
                        minimumWidth: minimumWidth)
    }

    /// The box a press from `a` to `b` draws, its width capped at
    /// `TextLayer.maxBoxWidth` (the editor's and the agent's one cap); nil
    /// while the press is still a click.
    private static func box(
        from a: CGPoint, to b: CGPoint, magnification: CGFloat, minimumWidth: CGFloat
    ) -> CGRect? {
        let travel = abs(b.x - a.x)
        guard travel * magnification >= clickScreenPoints, travel >= minimumWidth else { return nil }
        return CGRect(
            x: min(a.x, b.x), y: min(a.y, b.y),
            width: min(travel, CGFloat(TextLayer.maxBoxWidth)), height: abs(b.y - a.y))
    }
}
