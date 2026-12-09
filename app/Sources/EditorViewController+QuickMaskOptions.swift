import AppKit

/// Select ▸ Quick Mask Options… (`QuickMaskOptionsSheetController`): the rubylith's colour,
/// opacity and side, an app-wide VIEW PREFERENCE (`ViewToolOptions.quickMaskColor`,
/// `quickMaskOpacity`, `quickMaskMarksSelected`): no undo, no dirty flag, no Action step and no
/// MCP twin (app/CLAUDE.md's view-preference exemption). It never changes what a Quick Mask
/// stroke does. Validated in `validateViewChromeItem`, in and out of the mode.
extension EditorViewController {
    @objc func showQuickMaskOptions(_ sender: Any?) {
        guard document?.doc != nil else {
            NSSound.beep()
            return
        }
        presentAsSheet(QuickMaskOptionsSheetController(
            tint: QuickMaskTint(view: ToolOptionsStore.shared.view),
            onApply: { [weak self] in self?.applyQuickMaskOptions($0) }))
    }

    /// Writes the tint to the store, then the chrome broadcast redraws every editor's overlay.
    func applyQuickMaskOptions(_ tint: QuickMaskTint) {
        tint.write(to: &ToolOptionsStore.shared.view)
        viewChromeChanged()
    }
}
