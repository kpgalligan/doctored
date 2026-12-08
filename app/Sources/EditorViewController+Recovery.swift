import AppKit

/// The status bar's "Recovery off" segment: shown while this
/// document's latest crash-recovery attempt failed, with the reason and
/// whether an earlier recovery copy is kept as its tooltip. The words come
/// from `RecoveryCoordinator.offNotice`, which the Recover Unsaved Work panel
/// lists too. A failed checkpoint never opens that panel by itself; a click on
/// the segment opens it.
extension EditorViewController {
    var recoveryStatus: (text: String, detail: String)? {
        guard let document else { return nil }
        return RecoveryCoordinator.shared.offNotice(for: document)
    }

    /// Hidden (no text) while recovery is on or no document is open.
    func updateRecoveryStatus(_ segment: StatusSegment) {
        let notice = recoveryStatus
        segment.text = notice?.text ?? ""
        segment.toolTip = notice.map { "\($0.detail) Click to open Recover Unsaved Work." }
    }

    /// The segment's click: File ▸ Recover Unsaved Work….
    func showRecoveryFromStatusBar() {
        RecoveryCoordinator.shared.showRecoveryWindow(nil)
    }

    @objc func recoveryDidChange(_ note: Notification) {
        updateStatus()
    }
}
