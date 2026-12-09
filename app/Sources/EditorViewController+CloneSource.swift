import AppKit

/// The Clone Stamp's and the Healing Brush's missing source, in the status bar.
extension EditorViewController {
    /// What `updateStatus()` adds after the tool's name while a stroke has no source to sample (a
    /// plain press then only beeps): how to set one. "" for every other tool, once a source is
    /// set, and in Quick Mask.
    var cloneSourceStatusSuffix: String {
        guard currentTool == .clone || currentTool == .heal, canvas.cloneSource == nil,
              !canvas.quickMaskActive else { return "" }
        return " · Option-click to set the source"
    }
}
