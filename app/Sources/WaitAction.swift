import AppKit

// `BackgroundWork.oneAction` runs a job of several waits as ONE action: its job, then its display
// preparation (`prepareDisplay`), and any measuring stage between. Every `BackgroundWork.wait` that
// starts inside it, on main and outside another wait, shares one progress panel titled for the
// action, checked out at the first wait and checked in when the action ends, and revealed only
// once `revealAfter` has passed since the ACTION began, so a later stage never restarts the delay
// or shows a second panel. Each wait keeps its own modal session, Esc monitor and Cancel action
// (`JobProgressController.adopt`), and the bar never moves back across stages. A wait made while
// an action is active but already inside another wait, or during a batch file's quiet work
// (`BatchRun.processingFile`), does not join it.
//
// The actions: Image ▸ Mode's conversions (`CmykModeConversion.compute`), 8/16/32 Bits/Channel
// (`PrecisionModeConversion.compute` and `prepare`), Color Table, Duotone, HDR Toning's OK, a
// Gray, Lab or CMYK profile or depth edit, and File ▸ Contact Sheet… (`ContactSheet.build`: its
// cells and its compose). An action body computes only: it presents no alert, and the caller
// publishes after it ends.

/// One action's shared progress panel and its reveal clock. Main thread only.
final class WaitAction {
    let title: String
    /// `systemUptime` when the action began: the reveal is measured from here.
    let started: TimeInterval
    let revealAfter: TimeInterval
    /// The panel the action's first wait checked out; nil before it.
    var panel: JobProgressController?
    /// Whether a wait has revealed the panel.
    var revealed = false

    init(title: String, revealAfter: TimeInterval) {
        self.title = title
        self.revealAfter = revealAfter
        started = ProcessInfo.processInfo.systemUptime
    }
}

extension BackgroundWork {
    /// The action the next main-thread wait joins; nil outside `oneAction`. Main thread only.
    private(set) static var action: WaitAction?

    /// Main thread: `body` as one action titled `title`, its panel revealed only once
    /// `revealAfter` has passed since now. Inside another action, inside a wait, or during a
    /// batch file's quiet work, `body` simply runs.
    static func oneAction<T>(title: String, revealAfter: TimeInterval = DocumentJobs.panelDelay,
                             _ body: () throws -> T) rethrows -> T {
        assert(Thread.isMainThread)
        guard action == nil, !isWaiting, !BatchRun.processingFile else { return try body() }
        let current = WaitAction(title: title, revealAfter: revealAfter)
        action = current
        defer {
            action = nil
            if let panel = current.panel { JobProgressController.checkin(panel) }
        }
        return try body()
    }

    /// Main thread: `document`'s display, prepared on the worker as one wait titled
    /// `displayPreparationTitle` and revealed past `DocumentJobs.panelDelay` (inside an action,
    /// the action's panel and clock). `cancellable` gives the wait a fresh control whose stage
    /// line is `JobProgressController.finishingLine`, and a Cancel then throws `JobCancelled`;
    /// otherwise the wait has no Cancel. The caller checks the result's `preview` and `error`.
    static func prepareDisplay(of document: RasterDocument, cancellable: Bool) throws -> PreparedDocumentEdit {
        let control: RasterJobControl?
        if cancellable {
            let fresh = try RasterJobControl()
            fresh.hostStage = JobProgressController.finishingLine
            control = fresh
        } else {
            control = nil
        }
        let reservation = scratch
        let prepared = try wait(title: document.displayPreparationTitle, control: control,
                                revealAfter: DocumentJobs.panelDelay) {
            try WorkerTask { PreparedDocumentEdit(document, scratch: reservation, control: control) }
        }
        if control?.isCancelled == true { throw JobCancelled() }
        return prepared
    }
}
