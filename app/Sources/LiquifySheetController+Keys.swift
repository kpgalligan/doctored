import AppKit

/// Liquify's keys while the preview has the keyboard (`LiquifyCanvasView.onKey`), and the View
/// menu's zoom items while the sheet is key.
extension LiquifySheetController {
    /// `]` (larger): max(size + 1, (size × 1.25).rounded()); `[`: min(size − 1, (size × 0.8).rounded()).
    /// The editor's brush-key factors (`ImageCanvasView.keyDown`), in whole pixels; `setAmount`
    /// clamps 1…5,000.
    static func steppedSize(_ size: Double, larger: Bool) -> Double {
        larger ? max(size + 1, (size * 1.25).rounded()) : min(size - 1, (size * 0.8).rounded())
    }

    /// The preview's keys, with no ⌘, ⌃ or ⌥ (`charactersIgnoringModifiers` lowercased, so Shift
    /// is ignored for the letters, while Shift-[ and Shift-] arrive as `{` and `}` and pass on):
    /// `[` / `]` step Size through `setAmount(0, …)`, and a listed tool's `keyCharacter` goes
    /// through `chooseTool`. True when used; every other key, Return and Escape among them,
    /// passes on.
    func handleKey(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.intersection([.command, .control, .option]).isEmpty,
              let characters = event.charactersIgnoringModifiers?.lowercased() else { return false }
        switch characters {
        case "[", "]":
            setAmount(0, Self.steppedSize(session.size, larger: characters == "]"))
            return true
        default:
            guard let tool = Self.tools.first(where: { $0.keyCharacter == characters }) else { return false }
            chooseTool(tool)
            return true
        }
    }

    // View ▸ Zoom In / Zoom Out / Actual Size / Zoom to Fit while the sheet is key: the sheet
    // window's responder chain never reaches the editor. Zoom In and Zoom Out step through the
    // editor's ladder by its rule (`EditorViewController.zoomLadder`, `zoomIn`, `zoomOut`); past
    // either end of the ladder nothing changes.

    @objc func zoomInAction(_ sender: Any?) {
        let current = magnification
        let ladder = EditorViewController.zoomLadder
        guard let next = ladder.first(where: { $0 > current + 0.0001 }) else { return }
        setMagnification(next)
    }

    @objc func zoomOutAction(_ sender: Any?) {
        let current = magnification
        let ladder = EditorViewController.zoomLadder
        guard let next = ladder.last(where: { $0 < current - 0.0001 }) else { return }
        setMagnification(next)
    }

    @objc func zoomActualAction(_ sender: Any?) { actualClicked(sender) }

    @objc func zoomFitAction(_ sender: Any?) { fitClicked(sender) }
}
