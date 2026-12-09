import AppKit

// The tool rail and the status bar while a Puppet Warp or Perspective Warp session owns the canvas:
// the options bar already names the session (`presentToolOptions`), and the tool chosen before it
// takes no clicks until the session ends, so neither place shows that tool as current. The tool
// itself is kept, and is current again once the session closes.

extension EditorViewController {
    /// The status bar's tool segment while a session is open, or nil.
    var meshWarpStatusText: String? {
        let name: String
        if canvas.puppetWarpSession != nil {
            name = "Puppet Warp"
        } else if canvas.perspectiveWarpSession != nil {
            name = "Perspective Warp"
        } else {
            return nil
        }
        return "\(name) · Return commits, Esc cancels"
    }

    /// Run where either session opens or closes.
    func meshWarpChromeDidChange() {
        toolRail.isSuspended = canvas.puppetWarpSession != nil || canvas.perspectiveWarpSession != nil
        updateStatus()
    }
}
