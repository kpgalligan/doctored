import AppKit
import CoreMedia
import UniformTypeIdentifiers

/// Scripted UI driving for feature-video takes (`designs/demo-video-driver.md`), behind
/// `DR_DEMO_DRIVER=1`, which only a video build sets. A run (`DemoRun`) walks its steps in
/// real time and posts ordinary mouse and key events to this process's own event queue
/// (`NSApp.postEvent`), so AppKit dispatches them as it dispatches hardware events: buttons
/// and sliders track them, the canvas strokes along them, menu key equivalents resolve. The
/// real pointer never moves and no Accessibility grant is involved. Each pointer position,
/// press, release, key and menu choice is logged with its host time and global point, the
/// record a video build turns into the cursor file its editor draws the pointer from.
///
/// Coordinates in the log and in `describe` are CoreGraphics global points: origin at the
/// primary display's top-left, y down, the space a Frame Job cursor file uses. Times are
/// `CMClockGetHostTimeClock` seconds, the clock that file's anchor is read on.
enum DemoDriver {
    static let isEnabled = ProcessInfo.processInfo.environment["DR_DEMO_DRIVER"] == "1"
    static let disabledMessage =
        "The demo driver is off for this launch. Launch with DR_DEMO_DRIVER=1 to enable it."

    static func hostNow() -> Double { CMClockGetTime(CMClockGetHostTimeClock()).seconds }

    /// The folder a take's save panel starts in when its caller names none
    /// (`DR_DEMO_SAVE_FOLDER`, the take's own Exports folder, `take.py`): a take's fresh
    /// preferences domain would open the panel on the person's own folders, and the export
    /// would land there. Nil unless the driver is enabled. Named `_FOLDER`, not `_DIR`: it is
    /// no private folder of the app's, so `AgentPathGuard.environmentFolders` leaves it out.
    static let saveDirectory: URL? = {
        guard isEnabled, let path = ProcessInfo.processInfo.environment["DR_DEMO_SAVE_FOLDER"],
              !path.isEmpty
        else { return nil }
        return URL(fileURLWithPath: path, isDirectory: true)
    }()

    /// The URLs a run's `panel {answer: save | choose}` answered for panels whose sheet or
    /// modal session it ended itself (`endPanel`), by panel; each is taken once by the panel's
    /// caller.
    private static var forcedAnswers: [ObjectIdentifier: URL] = [:]

    /// Ends an open or save panel's sheet or modal session as its own button would, for a
    /// panel `ok:` did not close: macOS 26 serves the panel out of process, and the first
    /// Export take's `ok:` left it up. A save answers the URL the panel's folder (the take's
    /// own, `saveDirectory`, when it reports none) and name make, with the extension its
    /// content type gives when the name has none; a choose answers `folder` (the folder the
    /// run showed), else the panel's own. The caller reads it through `takeForcedSave` or
    /// `takeForcedOpen`. Driver runs only.
    @discardableResult
    static func endPanel(_ panel: NSSavePanel, answer: DemoPanelAnswer, folder: URL?) -> URL? {
        var url: URL?
        switch answer {
        case .save:
            if let directory = panel.directoryURL ?? saveDirectory {
                var name = panel.nameFieldStringValue
                if (name as NSString).pathExtension.isEmpty,
                   let ext = panel.allowedContentTypes.first?.preferredFilenameExtension {
                    name += "." + ext
                }
                url = directory.appendingPathComponent(name)
            }
        case .choose: url = folder ?? panel.directoryURL
        // An open is answered ahead and shows no panel (`openAhead`), so none reaches here.
        case .cancel, .open: url = nil
        }
        if let url { forcedAnswers[ObjectIdentifier(panel)] = url }
        let response: NSApplication.ModalResponse = url == nil ? .cancel : .OK
        if let parent = panel.sheetParent {
            parent.endSheet(panel, returnCode: response)
        } else if NSApp.modalWindow === panel {
            // Only the panel's own session: Batch's Choose… runs inside the Batch card's, which
            // a stop after the panel had closed itself would end instead.
            NSApp.stopModal(withCode: response)
        }
        return url
    }

    /// The URL `endPanel` answered for a save panel, removed as it is read; nil for a panel a
    /// person (or its own `ok:`) answered, whose `url` holds the choice.
    static func takeForcedSave(_ panel: NSSavePanel) -> URL? {
        forcedAnswers.removeValue(forKey: ObjectIdentifier(panel))
    }

    /// The folder a run's `panel {answer: choose}` chose for an open panel run modally
    /// (Batch's Choose…), removed as it is read; nil for a panel a person answered.
    static func takeForcedOpen(_ panel: NSOpenPanel) -> URL? {
        forcedAnswers.removeValue(forKey: ObjectIdentifier(panel))
    }

    /// A choose's folder, noted as the panel's answer before its `ok:` is sent.
    static func noteChoice(_ panel: NSSavePanel, _ folder: URL) {
        forcedAnswers[ObjectIdentifier(panel)] = folder
    }

    /// The folder a run's `panel {answer: choose, ahead: true}` answered before the chooser
    /// opened; the next chooser takes it once and shows no panel.
    private static var choiceAhead: URL?

    static func chooseAhead(_ folder: URL) { choiceAhead = folder }

    /// The folder a run chose ahead for this folder chooser (Batch's Choose…, Contact Sheet's
    /// Items ▸ Files…), removed as it is read; nil outside a driver run, when the chooser runs
    /// its open panel.
    static func takeChoiceAhead() -> URL? {
        guard isEnabled else { return nil }
        defer { choiceAhead = nil }
        return choiceAhead
    }

    /// The file a run's `panel {answer: open, file, ahead: true}` noted as File ▸ Open…'s next
    /// answer; the next `menu` step on that item opens it (`openNow`) instead of running the
    /// system open panel, whose sidebar shows the person's own folders.
    private static var openAhead: URL?

    static func noteOpenAhead(_ file: URL) { openAhead = file }

    /// The file noted ahead, removed as it is read, when `item` is File ▸ Open…
    /// (`NSDocumentController.openDocument(_:)`); nil otherwise, and the item runs as chosen.
    static func takeOpenAhead(for item: NSMenuItem) -> URL? {
        guard isEnabled, item.action == #selector(NSDocumentController.openDocument(_:)) else {
            return nil
        }
        defer { openAhead = nil }
        return openAhead
    }

    /// Opens `url` as the open panel's Open does (the document controller makes, adds and
    /// shows it), synchronously, so a read that asks (the PSD compatibility notice, the RAW
    /// card) runs its modal inside the caller's run-loop block (`DemoRun.later`, DV-18). The
    /// read's own defaults hold: an open made here asks what a person's open asks. A file
    /// already open comes to the front. A cancelled read shows nothing; another failure is
    /// presented as the open's would be. No recent-documents entry is written: it would
    /// outlive the take's copy of the app.
    static func openNow(_ url: URL) {
        let controller = NSDocumentController.shared
        if let existing = controller.document(for: url) {
            existing.showWindows()
            return
        }
        do {
            let type = try controller.typeForContents(of: url)
            let document = try controller.makeDocument(withContentsOf: url, ofType: type)
            controller.addDocument(document)
            document.makeWindowControllers()
            document.showWindows()
        } catch let error as CocoaError where error.code == .userCancelled {
            return
        } catch {
            controller.presentError(error)
        }
    }

    /// AppKit screen point (primary display's bottom-left origin, y up) → global point.
    static func globalPoint(_ point: NSPoint) -> CGPoint {
        CGPoint(x: point.x, y: primaryHeight - point.y)
    }

    static func screenPoint(_ global: CGPoint) -> NSPoint {
        NSPoint(x: global.x, y: primaryHeight - global.y)
    }

    /// `[x, y, width, height]` of an AppKit screen rect, in global points.
    static func globalRect(_ rect: NSRect) -> [Double] {
        [rect.minX, primaryHeight - rect.maxY, rect.width, rect.height].map { Double($0) }
    }

    /// `NSScreen.screens` puts the primary display, the one at the origin, first.
    private static var primaryHeight: CGFloat { NSScreen.screens.first?.frame.height ?? 0 }

    /// Sizes the window's content to `contentSize`, centres it on the first Retina screen it
    /// fits (any screen it fits otherwise), brings it to the front and activates the app: a
    /// take records an ACTIVE window, since AppKit draws an inactive one differently and a
    /// key press needs a key window. Refused in a `DR_BACKGROUND` launch, which keeps the app
    /// inactive by design. `contentOrigin` (global points, top-left origin, y down) puts the
    /// content's top-left corner there instead of centring it, for a take that records the
    /// window beside another app's (the MCP video's terminal); the whole frame must lie on one
    /// screen's visible area.
    static func prepare(_ window: NSWindow, contentSize: NSSize,
                        contentOrigin: CGPoint? = nil) throws -> [String: Any] {
        guard !BackgroundLaunch.isEnabled else {
            throw DemoDriverError(message: "demo_prepare needs a foreground launch; this one set "
                + "DR_BACKGROUND=1, which keeps the app inactive and its windows behind.")
        }
        let size = window.frameRect(forContentRect: NSRect(origin: .zero, size: contentSize)).size
        let frame: NSRect
        if let contentOrigin {
            let bottomLeft = screenPoint(CGPoint(x: contentOrigin.x,
                                                 y: contentOrigin.y + contentSize.height))
            frame = window.frameRect(forContentRect: NSRect(origin: bottomLeft, size: contentSize))
            guard NSScreen.screens.contains(where: { $0.visibleFrame.contains(frame) }) else {
                throw DemoDriverError(message: "A \(Int(size.width))×\(Int(size.height)) pt window "
                    + "with its content at \(Int(contentOrigin.x)),\(Int(contentOrigin.y)) does "
                    + "not fit on one screen's visible area.")
            }
        } else {
            let fitting = NSScreen.screens.filter {
                $0.visibleFrame.width >= size.width && $0.visibleFrame.height >= size.height
            }
            guard let screen = fitting.first(where: { $0.backingScaleFactor >= 2 }) ?? fitting.first
            else {
                throw DemoDriverError(
                    message: "No screen fits a \(Int(size.width))×\(Int(size.height)) pt window.")
            }
            let visible = screen.visibleFrame
            frame = NSRect(origin: NSPoint(x: (visible.midX - size.width / 2).rounded(),
                                           y: (visible.midY - size.height / 2).rounded()),
                           size: size)
        }
        window.setFrame(frame, display: true)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        preparedWindow = window
        return describe(window)
    }

    /// The window the last `demo_prepare` sized: the one a take records.
    private static weak var preparedWindow: NSWindow?

    /// Gives an editor window that opens while a take records (Merge to HDR's 32-bit result,
    /// Contact Sheet's Build Sheet) the recorded window's frame before it shows, in place of
    /// the canvas-sized, screen-centred frame `EditorWindowController` gives it: the take crops
    /// its recording to that window's content (DV-6), so the result would show off the crop.
    /// The editor then fits its canvas to that frame as it appears. Nothing happens unless the
    /// driver is enabled and a window was prepared.
    static func placeNewEditor(_ window: NSWindow) {
        guard isEnabled, let recorded = preparedWindow, recorded.isVisible, recorded !== window
        else { return }
        window.setFrame(recorded.frame, display: false)
    }

    /// Centres a modal card (`ModalCardWindowController`, such as Develop RAW) over the
    /// recorded window's content as it opens, in place of the screen centre `center()` gives
    /// it: the take crops its recording to that content (DV-6), and the card is a window of
    /// its own, not a sheet the document window carries. An `anchored` card (one with a
    /// `ModalCardPlacement`, such as 32-bit Exposure, which opens beside its window and so
    /// outside the crop) goes inside the content at its top-right corner instead
    /// (`ModalCardPlacement.insideOrigin`), leaving the picture's middle in view. Nothing
    /// happens unless the driver is enabled and a window was prepared, so the card opens
    /// where it always does otherwise.
    static func placeModal(_ card: NSWindow, anchored: Bool = false) {
        guard isEnabled, let recorded = preparedWindow, recorded.isVisible, recorded !== card
        else { return }
        let content = recorded.contentRect(forFrameRect: recorded.frame)
        let size = card.frame.size
        if anchored {
            let origin = ModalCardPlacement.insideOrigin(card: size, content: content)
            card.setFrameOrigin(NSPoint(x: origin.x.rounded(), y: origin.y.rounded()))
            return
        }
        card.setFrameOrigin(NSPoint(x: (content.midX - size.width / 2).rounded(),
                                    y: (content.midY - size.height / 2).rounded()))
    }

    /// The window as a take needs it: its number (the CGWindowID a recorder names), frame and
    /// content rect, its screen, and whether the app is active and the window key.
    static func describe(_ window: NSWindow) -> [String: Any] {
        var result: [String: Any] = [
            "window_number": window.windowNumber,
            "frame": globalRect(window.frame),
            "content": globalRect(window.contentRect(forFrameRect: window.frame)),
            "active": NSApp.isActive, "key": window.isKeyWindow, "host_now": hostNow(),
        ]
        if let screen = window.screen {
            let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")]
            result["screen"] = [
                "frame": globalRect(screen.frame), "scale": Double(screen.backingScaleFactor),
                "display_id": (number as? NSNumber)?.intValue ?? 0,
            ] as [String: Any]
        }
        return result
    }
}

/// One scripted run over a document's window: its steps, the pointer's position and the log.
/// A 120 Hz timer in the common modes, so it keeps firing while a button or slider tracks
/// the mouse, posts each step's events when they fall due. A step's target is resolved only
/// when the step begins, so a sheet a menu step opened is found by the next step; a target
/// missing for 3 s fails the run.
final class DemoRun {
    enum State: String { case running, done, failed }

    private typealias Atom = (at: Double, perform: () -> Void)

    private static var nextID = 1
    private static var runs: [Int: DemoRun] = [:]

    let id: Int
    private(set) var state = State.running
    private(set) var failure: String?
    private(set) var stepIndex = 0
    private(set) var log: [[String: Any]] = []
    let startedAt: Double
    private(set) var endedAt: Double?

    private let steps: [DemoStep]
    private weak var window: NSWindow?
    private var pointer: CGPoint
    private var pending: [Atom] = []
    private var missingSince: Double?
    private var activationAsked = false
    private var timer: Timer?
    private let clock = DemoDispatchClock()
    /// Where the run's last mouse event was posted; a sample there is not posted again.
    private var lastPosted: CGPoint?
    /// The modifiers the last `flagsChanged` held down, so the release names their key.
    private var lastFlags: NSEvent.ModifierFlags = []
    /// The sheets and modal windows in front, by window number: the frame last seen, since
    /// when, and whether that frame is logged (`noteDialogs`).
    private var dialogs: [Int: (frame: NSRect, since: Double, logged: Bool)] = [:]
    /// Every window over the run's window, any app's: logged as `kind: front` rows.
    private var frontWindows = DemoFrontWindows()
    /// The modal windows `centreModal` has looked at, by window number: each is placed once.
    private var centred: Set<Int> = []

    static func run(_ id: Int) -> DemoRun? { runs[id] }

    /// Starts a run at once. `start` is the pointer's first global point (the window's centre
    /// when nil). Refused while another run is going.
    static func start(steps: [DemoStep], window: NSWindow, start: CGPoint?) throws -> DemoRun {
        if let going = runs.values.first(where: { $0.state == .running }) {
            throw DemoDriverError(message: "Run \(going.id) is still going; one run at a time.")
        }
        let center = NSPoint(x: window.frame.midX, y: window.frame.midY)
        let run = DemoRun(id: nextID, steps: steps, window: window,
                          pointer: start ?? DemoDriver.globalPoint(center))
        nextID += 1
        runs = runs.filter { $0.key > run.id - 8 }
        runs[run.id] = run
        run.begin()
        return run
    }

    private init(id: Int, steps: [DemoStep], window: NSWindow, pointer: CGPoint) {
        self.id = id
        self.steps = steps
        self.window = window
        self.pointer = pointer
        self.startedAt = DemoDriver.hostNow()
    }

    var status: [String: Any] {
        var result: [String: Any] = [
            "run": id, "state": state.rawValue, "step": stepIndex, "steps": steps.count,
            "started": startedAt, "host_now": DemoDriver.hostNow(),
            "pointer": [Double(pointer.x), Double(pointer.y)],
        ]
        let counts = clock.counts
        result["dispatch"] = ["seen": counts.seen, "tagged": counts.tagged]
        if let endedAt { result["ended"] = endedAt }
        if let failure { result["failure"] = failure }
        if state != .running { result["log"] = log }
        return result
    }

    private func begin() {
        record(["kind": "move", "x": Double(pointer.x), "y": Double(pointer.y)])
        clock.onDispatch = { [weak self] index, time in self?.dispatched(index, at: time) }
        clock.start()
        let timer = Timer(timeInterval: 1.0 / 120, repeats: true) { [weak self] _ in self?.tick() }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    private func finish(_ problem: String?) {
        state = problem == nil ? .done : .failed
        failure = problem
        endedAt = DemoDriver.hostNow()
        pending = []
        timer?.invalidate()
        timer = nil
        clock.stop()
        // Dispatch re-timed entries can land after a later step's marker; the cursor file
        // needs its rows in time order.
        func time(_ entry: [String: Any]) -> Double { entry["t"] as? Double ?? 0 }
        log = log.enumerated().sorted {
            (time($0.element), $0.offset) < (time($1.element), $1.offset)
        }.map(\.element)
    }

    /// A tagged event reached `sendEvent`: its entry's time becomes the dispatch time, and the
    /// post time is kept beside it.
    private func dispatched(_ index: Int, at time: Double) {
        guard log.indices.contains(index) else { return }
        log[index]["posted"] = log[index]["t"]
        log[index]["t"] = time
    }

    private func tick() {
        guard state == .running else { return }
        let now = DemoDriver.hostNow()
        while let next = pending.first, next.at <= now {
            pending.removeFirst()
            next.perform()
        }
        if let window, state == .running {
            centreModal(over: window)
            noteDialogs(window, now: now)
            for row in frontWindows.poll(over: window, now: now) { record(row) }
        }
        guard pending.isEmpty else { return }
        guard stepIndex < steps.count else { return finish(nil) }
        guard let window else { return finish("The document's window closed.") }
        let step = steps[stepIndex]
        // A posted click on a window of an inactive app only activates it, as a first click
        // does, and a nil-targeted action finds no key window; another app may have taken
        // the front since `demo_prepare` (a recorder starting, a notification). A step that
        // posts nothing (a wait, timed or for a condition, a place, a panel's answer) skips the
        // check.
        // A `DR_BACKGROUND` launch never comes forward (BackgroundLaunch.swift), so its run
        // fails here instead of taking the person's focus, as `demo_prepare` refuses there.
        if !step.postsNothing {
            guard Self.isFrontmost(window) else {
                let background = BackgroundLaunch.isEnabled
                if !activationAsked, !background {
                    activationAsked = true
                    record(["kind": "activate", "index": stepIndex])
                    window.makeKeyAndOrderFront(nil)
                    NSApp.activate(ignoringOtherApps: true)
                }
                return wait(since: now, limit: 3, "\(DemoStep.place(stepIndex)) (\(step.name)): "
                    + "the app is not active with this window key; "
                    + (background ? "a DR_BACKGROUND launch never activates, so a step that "
                        + "posts events needs a take." : "another app has the front."))
            }
            activationAsked = false
        }
        guard let (atoms, detail) = schedule(step, in: window, at: now) else {
            return wait(since: now, limit: step.patience,
                        "\(DemoStep.place(stepIndex)) (\(step.name)): "
                            + (step.waitsForCondition
                                ? "\(Self.subject(step)) did not appear within \(step.patience) s."
                                : "\(Self.subject(step)) is not on screen."))
        }
        var entry: [String: Any] = ["kind": "step", "index": stepIndex, "action": step.name]
        if let detail { entry["hit"] = detail }
        if step.waitsForCondition { entry["waited"] = now - (missingSince ?? now) }
        record(entry)
        missingSince = nil
        stepIndex += 1
        pending = atoms
    }

    /// Fails the run once a step has waited `limit` seconds for its target, its condition or
    /// the front.
    private func wait(since now: Double, limit: Double, _ failure: String) {
        let since = missingSince ?? now
        missingSince = since
        if now - since > limit { finish(failure) }
    }

    /// The app is active and its key window is `window`, the app's modal window (a card such
    /// as Develop RAW, which a menu step of the run opened), a sheet attached to either, a
    /// floating panel (Styles), which a click on a control that wants keys can make key, or a
    /// panel of the run's document (Window ▸ History makes its panel key).
    private static func isFrontmost(_ window: NSWindow) -> Bool {
        guard NSApp.isActive else { return false }
        var key = NSApp.keyWindow
        while let candidate = key {
            if candidate === window || candidate === NSApp.modalWindow
                || DemoDriverTargets.isPanel(candidate, of: window) { return true }
            key = candidate.sheetParent
        }
        return false
    }

    private static func subject(_ step: DemoStep) -> String {
        switch step.action {
        case .click(let target, _, let state?):
            return "\(target.label), a checkbox to turn \(state ? "on" : "off"),"
        case .drag(let target, .target(let end), _):
            return "\(target.label) or \(end.label) (in one window)"
        case .move(let target), .click(let target, _, nil), .slide(let target, _, _),
             .drag(let target, .offset, _):
            return target.label
        case .scroll(let target, _): return "\(target.label) in a scroll view"
        case .choose(let target, let item): return "\(target.label) with an item \(item)"
        case .pick(let target, _, _): return "a colour well at \(target.label)"
        case .stroke: return "a stroke point on the visible canvas"
        case .menu(let path, _): return "an enabled menu item " + path.joined(separator: " > ")
        case .waitUntil(let condition, _): return condition.label
        case .place(let title, _): return "a visible window titled \(title) (not a sheet)"
        case .panel: return "an open or save panel"
        case .key, .type, .wait: return "its target"
        }
    }

    // MARK: - Planning

    /// The step's events from `start` and what its target hit, or nil while its target is
    /// not on screen.
    private func schedule(_ step: DemoStep, in window: NSWindow, at start: Double)
        -> (atoms: [Atom], detail: String?)? {
        var plan = Plan(start: start, pointer: pointer, run: self)
        plan.flags = step.modifiers
        switch step.action {
        case .move(let target):
            guard let hit = DemoDriverTargets.resolve(target, in: window) else { return nil }
            plan.glide(to: hit, seconds: step.glide)
        case .click(let target, let count, let state):
            guard let hit = DemoDriverTargets.resolve(target, in: window) else { return nil }
            // A checkbox already in the wanted state keeps it: the click is drawn, not posted,
            // so a retake in the same launch (whose tool options persist) ends where the
            // first attempt did.
            var already = false
            if let state {
                guard let isOn = DemoDriverTargets.isOn(target, in: window) else { return nil }
                already = isOn == state
            }
            plan.glide(to: hit, seconds: step.glide)
            if already {
                plan.detail = (plan.detail ?? "") + ", already \(state == true ? "on" : "off")"
                plan.drawnClick()
            } else {
                plan.hold(hit.window)
                for click in 1...count {
                    plan.mouse(.leftMouseDown, hit.window, after: 0.06, count: click)
                    plan.mouse(.leftMouseUp, hit.window, after: 0.07, count: click)
                }
                plan.release(hit.window)
            }
        case .slide(let target, let value, let seconds):
            guard let hits = DemoDriverTargets.slide(target, to: value, in: window) else { return nil }
            plan.glide(to: hits.from, seconds: step.glide)
            plan.mouse(.leftMouseDown, hits.from.window, after: 0.08, count: 1)
            plan.drag(through: Self.slidePath(hits.from.global, hits.to.global),
                      window: hits.from.window, seconds: seconds, eased: true)
            plan.mouse(.leftMouseUp, hits.from.window, after: 0.05, count: 1)
        case .stroke(let pixels, let seconds):
            let hits = pixels.compactMap { DemoDriverTargets.resolve(.canvas($0), in: window) }
            guard hits.count == pixels.count, let first = hits.first else { return nil }
            plan.glide(to: first, seconds: step.glide)
            plan.hold(first.window)
            plan.mouse(.leftMouseDown, first.window, after: 0.06, count: 1)
            plan.drag(through: hits.map(\.global), window: first.window, seconds: seconds, eased: false)
            plan.mouse(.leftMouseUp, first.window, after: 0.03, count: 1)
            plan.release(first.window)
        case .drag(let from, let to, let seconds):
            guard let start = DemoDriverTargets.resolve(from, in: window) else { return nil }
            let end: CGPoint
            switch to {
            case .target(let target):
                guard let hit = DemoDriverTargets.resolve(target, in: window),
                      hit.window === start.window
                else { return nil }
                end = hit.global
            case .offset(let by):
                end = CGPoint(x: start.global.x + by.dx, y: start.global.y + by.dy)
            }
            plan.glide(to: start, seconds: step.glide)
            plan.hold(start.window)
            plan.mouse(.leftMouseDown, start.window, after: 0.08, count: 1)
            plan.drag(through: [start.global, end], window: start.window,
                      seconds: seconds, eased: true)
            plan.mouse(.leftMouseUp, start.window, after: 0.05, count: 1)
            plan.release(start.window)
        case .choose(let target, let item):
            guard let (hit, popUp) = DemoDriverTargets.popUp(target, in: window),
                  popUp.offers(item)
            else { return nil }
            plan.glide(to: hit, seconds: step.glide)
            plan.choose(item, in: popUp)
        case .pick(let target, let color, let hex):
            guard let (hit, well) = DemoDriverTargets.colorWell(target, in: window) else {
                return nil
            }
            plan.glide(to: hit, seconds: step.glide)
            plan.pick(color, hex: hex, in: well)
        case .scroll(let target, let seconds):
            guard let scroll = DemoDriverTargets.scroll(to: target, in: window) else { return nil }
            plan.glide(to: scroll.over, seconds: step.glide)
            plan.scroll(scroll.clip, from: scroll.from, to: scroll.to, seconds: seconds)
        case .key(let key):
            plan.key(key)
        case .type(let keys, let rate):
            for key in keys {
                plan.key(key, typed: true)
                plan.time += max(1 / rate - 0.06, 0)
            }
        case .menu(let path, let state):
            guard let item = DemoDriverTargets.menuItem(path) else { return nil }
            // `menuItem` validated the item, which sets a toggle's checkmark.
            if let state, (item.menu.items[item.index].state == .on) == state {
                plan.detail = "already \(state ? "on" : "off")"
                plan.drawnMenu(path, state: state)
            } else {
                plan.menu(path, item: item)
            }
        case .wait(let seconds):
            plan.time += seconds
        case .waitUntil(let condition, _):
            guard let hit = DemoDriverTargets.holds(condition, in: window) else { return nil }
            plan.detail = hit
        case .place(let title, let at):
            guard let moved = DemoDriverTargets.placeable(title, besides: window) else { return nil }
            plan.detail = "\(type(of: moved)) \(title) at \(DemoDriver.globalRect(moved.frame).map(Int.init))"
            plan.place(moved, at: at, over: window)
        case .panel(let answer, let path, let seconds, let ahead):
            if ahead, let path, answer == .open {
                plan.detail = "File > Open… opens \(path.lastPathComponent) next"
                plan.openAhead(path, seconds: seconds)
            } else if ahead, let path {
                plan.detail = "the next folder chooser answers \(path.lastPathComponent)"
                plan.chooseAhead(path, seconds: seconds)
            } else {
                guard let panel = DemoDriverTargets.filePanel(over: window) else { return nil }
                plan.detail =
                    "\(type(of: panel)) at \(DemoDriver.globalRect(panel.frame).map(Int.init))"
                plan.answer(panel, answer, folder: path, seconds: seconds)
            }
        }
        plan.time += step.settle
        plan.atoms.append((plan.time, {}))
        return (plan.atoms, plan.detail)
    }

    /// A slide's drag from the knob to the value's place. A knob pressed and dragged less than
    /// a few points does not move: Develop RAW's Temperature (2000…50000 K on 180 pt) dragged
    /// 2.4 pt for 2672 → 3400 K stayed at 2671 K, while Exposure's 8 pt drag landed within
    /// 0.01 EV (2026-12-05). So a drag shorter than 10 pt first goes 10 pt toward the value,
    /// past it, and comes back to it, as a hand nudging a stiff knob does.
    private static func slidePath(_ from: CGPoint, _ to: CGPoint) -> [CGPoint] {
        let dx = to.x - from.x
        guard abs(dx) >= 0.5, abs(dx) < 10 else { return [from, to] }
        return [from, CGPoint(x: from.x + (dx > 0 ? 10 : -10), y: from.y), to]
    }

    /// A step's timed events, built forward from the step's start and the pointer's position.
    private struct Plan {
        var time: Double
        var pointer: CGPoint
        var atoms: [Atom] = []
        /// The first target the step glided to, for the log.
        var detail: String?
        /// The step's modifiers, carried on its presses, drags and releases (not its glide).
        var flags: NSEvent.ModifierFlags = []
        weak var run: DemoRun?

        init(start: Double, pointer: CGPoint, run: DemoRun) {
            self.time = start
            self.pointer = pointer
            self.run = run
        }

        /// The pointer travels to `hit` with an ease in and out; by default the farther, the
        /// longer, within 0.25…0.8 s.
        mutating func glide(to hit: DemoDriverTargets.Hit, seconds: Double?) {
            if detail == nil { detail = hit.detail }
            let target = hit.global
            let distance = hypot(target.x - pointer.x, target.y - pointer.y)
            guard distance >= 0.5 else { return }
            let duration = seconds ?? (0.25 + min(Double(distance) / 1800, 0.55))
            move(to: [pointer, target], window: hit.window, seconds: duration, eased: true,
                 type: .mouseMoved)
        }

        mutating func drag(through points: [CGPoint], window: NSWindow, seconds: Double,
                           eased: Bool) {
            move(to: points, window: window, seconds: seconds, eased: eased, type: .leftMouseDragged)
        }

        /// Samples the polyline at 60 Hz by arc length, so a stroke keeps an even speed.
        private mutating func move(to points: [CGPoint], window: NSWindow, seconds: Double,
                                   eased: Bool, type: NSEvent.EventType) {
            var lengths: [CGFloat] = [0]
            for (a, b) in zip(points, points.dropFirst()) {
                lengths.append((lengths.last ?? 0) + hypot(b.x - a.x, b.y - a.y))
            }
            let total = lengths.last ?? 0
            let samples = max(1, Int((seconds * 60).rounded()))
            let start = time
            let flags = type == .leftMouseDragged ? self.flags : []
            for i in 1...samples {
                let linear = Double(i) / Double(samples)
                let share = eased ? ease(linear) : linear
                let point = Self.point(at: CGFloat(share) * total, points: points, lengths: lengths)
                let at = start + seconds * linear
                let final = i == samples
                atoms.append((at, { [weak run, weak window] in
                    guard let run, let window else { return }
                    run.movePointer(to: point, window: window, type: type, flags: flags,
                                    final: final)
                }))
            }
            time = start + seconds
            pointer = points.last ?? pointer
        }

        mutating func mouse(_ type: NSEvent.EventType, _ window: NSWindow, after delay: Double,
                            count: Int) {
            time += delay
            let point = pointer, flags = self.flags
            atoms.append((time, { [weak run, weak window] in
                guard let run, let window else { return }
                run.click(type, at: point, window: window, count: count, flags: flags)
            }))
        }

        /// The step's modifier keys go down before its first press (a `flagsChanged`, as a
        /// hand pressing Option does, so a view that shows Option's cursor shows it), and
        /// `release` lifts them after its last release. Nothing without modifiers.
        mutating func hold(_ window: NSWindow) {
            let held = flags
            guard !held.isEmpty else { return }
            atoms.append((time, { [weak run, weak window] in
                guard let window else { return }
                run?.postFlags(held, window: window)
            }))
            time += 0.05
        }

        mutating func release(_ window: NSWindow) {
            guard !flags.isEmpty else { return }
            time += 0.05
            atoms.append((time, { [weak run, weak window] in
                guard let window else { return }
                run?.postFlags([], window: window)
            }))
        }

        /// A click drawn but not posted: its press and release are logged (`drawn_only`) for
        /// the cursor file, and nothing reaches the view.
        mutating func drawnClick() {
            for (kind, delay) in [("down", 0.06), ("up", 0.12)] {
                time += delay
                let point = pointer
                atoms.append((time, { [weak run] in
                    run?.record(["kind": kind, "x": Double(point.x), "y": Double(point.y),
                                 "button": 0, "count": 1, "drawn_only": true])
                }))
            }
        }

        /// A key press and its release 0.06 s later. A `typed` one carries its character as
        /// the event's text and is logged as `type`, never `key`: the cursor file leaves it out
        /// either way (it is no shortcut), and the log tells a typed letter from a tool key.
        mutating func key(_ key: DemoKey, typed: Bool = false) {
            atoms.append((time, { [weak run] in run?.press(key, down: true, typed: typed) }))
            time += 0.06
            atoms.append((time, { [weak run] in run?.press(key, down: false, typed: typed) }))
        }

        /// The item runs as a run-loop block. File ▸ Open… with a file noted ahead
        /// (`panel {answer: open, ahead}`) opens that file instead of the system open panel,
        /// and its row names it (`opened`).
        mutating func menu(_ path: [String], item: (menu: NSMenu, index: Int)) {
            atoms.append((time, { [weak run] in
                let ahead = item.menu.items.indices.contains(item.index)
                    ? DemoDriver.takeOpenAhead(for: item.menu.items[item.index]) : nil
                var entry: [String: Any] = ["kind": "menu", "path": path]
                if let ahead { entry["opened"] = ahead.lastPathComponent }
                run?.record(entry)
                DemoRun.later {
                    if let ahead {
                        DemoDriver.openNow(ahead)
                    } else {
                        item.menu.performActionForItem(at: item.index)
                    }
                    run?.placeAtOnce()
                }
            }))
        }

        /// A toggle already in the step's `state`: the choice is logged (`drawn_only`, with
        /// `already`), so its chip still goes up, and the item is not performed.
        mutating func drawnMenu(_ path: [String], state: Bool) {
            atoms.append((time, { [weak run] in
                run?.record(["kind": "menu", "path": path, "drawn_only": true, "already": state])
            }))
        }

        /// A click on a colour well drawn but not posted (a posted one would open the Color
        /// Picker, which the step does not drive), then the well takes the colour and sends its
        /// action, as the picker's OK does, outside the timer's callout.
        mutating func pick(_ color: NSColor, hex: String, in well: NSColorWell) {
            drawnClick()
            time += 0.15
            atoms.append((time, { [weak run, weak well] in
                run?.record(["kind": "pick", "color": hex])
                DemoRun.later {
                    guard let well else { return }
                    well.color = color
                    if let action = well.action {
                        NSApp.sendAction(action, to: well.target, from: well)
                    }
                }
            }))
        }

        /// A file noted as File ▸ Open…'s next answer (`panel {answer: open, ahead: true}`),
        /// held `seconds`. Logged as `kind: panel` with `ahead`, so a panel step's chip lines
        /// up with it.
        mutating func openAhead(_ file: URL, seconds: Double) {
            atoms.append((time, { [weak run] in
                DemoDriver.noteOpenAhead(file)
                run?.record(["kind": "panel", "answer": DemoPanelAnswer.open.rawValue,
                             "ahead": true, "drawn_only": true, "file": file.lastPathComponent])
            }))
            time += seconds
        }

        /// The window moves at once so its top-left corner sits at `at` (fractions of the run's
        /// window's content from its top left), and its new frame is logged (`kind: place`).
        mutating func place(_ moved: NSWindow, at: CGPoint, over window: NSWindow) {
            atoms.append((time, { [weak run, weak moved, weak window] in
                guard let run, let moved, let window else { return }
                let content = window.contentRect(forFrameRect: window.frame)
                moved.setFrameTopLeftPoint(NSPoint(
                    x: (content.minX + at.x * content.width).rounded(),
                    y: (content.maxY - at.y * content.height).rounded()))
                run.record(["kind": "place", "window": moved.title,
                            "frame": DemoDriver.globalRect(moved.frame),
                            "content": DemoDriver.globalRect(content)])
            }))
        }

        /// The panel's own Save/Open/Choose (`ok:`) or Cancel, sent outside the run's timer
        /// callout as a menu step's action is: the answer writes the file and may close a
        /// sheet. A choose first points the panel at `folder`, and the panel shows it for
        /// `seconds` (any answer waits that long). Logged as `kind: panel` with the key a hand
        /// would press (`drawn_only`: nothing is posted), so a chip can say it; the cursor file
        /// has nothing to draw.
        mutating func answer(_ panel: NSSavePanel, _ answer: DemoPanelAnswer, folder: URL?,
                             seconds: Double) {
            if let folder {
                atoms.append((time, { [weak panel] in panel?.directoryURL = folder }))
            }
            time += seconds
            atoms.append((time, { [weak run, weak panel] in
                guard let run, let panel else { return }
                run.record(["kind": "panel", "answer": answer.rawValue, "keys": answer.keys,
                            "drawn_only": true, "directory": panel.directoryURL?.path ?? "",
                            "name": panel.nameFieldStringValue,
                            "class": String(describing: type(of: panel))])
                // A choose's folder is the answer whatever the panel then selects: with nothing
                // selected, Choose answers the folder shown, and a panel that ignores `ok:` is
                // ended below with the same folder.
                if answer == .choose, let folder { DemoDriver.noteChoice(panel, folder) }
                DemoRun.later {
                    if answer == .cancel { panel.cancel(nil) } else { panel.ok(nil) }
                }
            }))
            // On macOS 26 the panel is served out of process, and the first Export take's `ok:`
            // left it on screen. A panel still up 0.7 s later has its sheet or modal session
            // ended here, with the URL its folder and name make or the folder a choose showed
            // (`DemoDriver.endPanel`).
            atoms.append((time + 0.7, { [weak run, weak panel] in
                guard let run, let panel, panel.isVisible else { return }
                let url = DemoDriver.endPanel(panel, answer: answer, folder: folder)
                run.record(["kind": "panel_forced", "answer": answer.rawValue,
                            "url": url?.path ?? "", "visible": panel.isVisible])
            }))
            time += 0.8
        }

        /// A choose answered before its panel opens (`panel {answer: choose, ahead: true}`):
        /// `folder` becomes the next folder chooser's answer (`DemoDriver.takeChoiceAhead`,
        /// Batch's Choose…, Contact Sheet's Files…), which then runs no panel. The system open panel shows the
        /// person's own sidebar (their home folder's and Mac's names, recent files), which a
        /// public video must not, and on macOS 26 a sent `ok:` brought up "The open file
        /// operation failed to connect to the open and save panel service" (the batch-actions
        /// take, 2026-12-06). Logged as `kind: panel` with `ahead`; the story's chip on the
        /// click says what was chosen.
        mutating func chooseAhead(_ folder: URL, seconds: Double) {
            atoms.append((time, { [weak run] in
                DemoDriver.chooseAhead(folder)
                run?.record(["kind": "panel", "answer": DemoPanelAnswer.choose.rawValue,
                             "ahead": true, "drawn_only": true, "directory": folder.path])
            }))
            time += seconds
        }

        /// A click on a pop-up drawn but not posted (posting it would open the menu's own
        /// tracking loop), then the item chosen as its menu chooses it.
        mutating func choose(_ item: String, in popUp: DemoDriverTargets.PopUp) {
            drawnClick()
            time += 0.15
            atoms.append((time, { [weak run] in
                run?.record(["kind": "choose", "item": item])
                // Later, as a menu step: the action may open a sheet or a modal.
                DemoRun.later { popUp.choose(item) }
            }))
        }

        /// The clip view's origin eased from `from` to `to` over `seconds` at 60 Hz, with the
        /// pointer resting over the scroll view, as a two-finger scroll moves a list under a
        /// still pointer. The scroll view is moved directly rather than by posted scroll-wheel
        /// events: AppKit offers no constructor for one, and the distance must land a row at
        /// the top whatever a wheel's acceleration would make of it.
        mutating func scroll(_ clip: NSClipView, from: NSPoint, to: NSPoint, seconds: Double) {
            guard abs(to.y - from.y) >= 0.5 || abs(to.x - from.x) >= 0.5 else { return }
            let point = pointer
            atoms.append((time, { [weak run] in
                run?.record(["kind": "scroll", "x": Double(point.x), "y": Double(point.y),
                             "dy": Double(to.y - from.y)])
            }))
            let samples = max(1, Int((seconds * 60).rounded()))
            let start = time
            for i in 1...samples {
                let share = CGFloat(ease(Double(i) / Double(samples)))
                let origin = NSPoint(x: from.x + (to.x - from.x) * share,
                                     y: from.y + (to.y - from.y) * share)
                atoms.append((start + seconds * Double(i) / Double(samples), { [weak clip] in
                    guard let clip else { return }
                    clip.scroll(to: origin)
                    clip.enclosingScrollView?.reflectScrolledClipView(clip)
                }))
            }
            time = start + seconds
        }

        private func ease(_ t: Double) -> Double {
            t < 0.5 ? 4 * t * t * t : 1 - pow(-2 * t + 2, 3) / 2
        }

        private static func point(at distance: CGFloat, points: [CGPoint], lengths: [CGFloat])
            -> CGPoint {
            guard let last = points.last else { return .zero }
            for i in 1..<max(points.count, 1) where lengths[i] >= distance {
                let span = lengths[i] - lengths[i - 1]
                let f = span > 0 ? (distance - lengths[i - 1]) / span : 1
                let a = points[i - 1], b = points[i]
                return CGPoint(x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f)
            }
            return last
        }
    }

    // MARK: - Events

    /// Runs a menu item's or a pop-up's action on the main run loop's next pass, outside this
    /// run's timer callout: a sheet's or a modal's own loop inside that callout would stop the
    /// run's clock until it returned. A run-loop block rather than `DispatchQueue.main.async`,
    /// because a modal loop run inside a main-queue block (Develop RAW's `runModal`) drains no
    /// further main-queue blocks, and every MCP call reaches main as one (`AgentServeGate.hop`):
    /// `demo_status` and the next `demo_run` went unanswered until the card closed
    /// (2026-12-05). A person's menu choice runs from event dispatch, outside both.
    static func later(_ body: @escaping () -> Void) {
        RunLoop.main.perform(inModes: [.common], block: body)
        CFRunLoopWakeUp(CFRunLoopGetMain())
    }

    /// A `place` straight after a menu step whose settle is 0 moves the window the menu's action
    /// just opened in that action's own pass, before the window server shows a frame of it where
    /// AppKit put it. Left to the next tick, Window ▸ History's panel showed for a frame at the
    /// screen's bottom left, over the recorded content (2026-12-06).
    private func placeAtOnce() {
        guard state == .running, pending.isEmpty, stepIndex < steps.count,
              case .place(_, _) = steps[stepIndex].action else { return }
        tick()  // plans the place, now that its window is on screen
        tick()  // and moves it
    }

    @discardableResult
    private func record(_ entry: [String: Any]) -> Int {
        var entry = entry
        entry["t"] = DemoDriver.hostNow()
        log.append(entry)
        return log.count - 1
    }

    /// One pointer sample. While the app is behind, a sample other than a movement's last is
    /// not posted, as AppKit coalesces a hardware drag; the next one carries the pointer on.
    /// A sample where the last posted event already was is not posted either: a resting hand
    /// sends nothing, and Liquify's Bloat then dabbed only while no drag arrived (`dwellTick`,
    /// which now dabs whenever no drag kept a point), so a stroke held in place posted 60 drags
    /// a second and dabbed once (2026-12-06).
    /// A sample whose successor is already due is stale and not posted either: inside a
    /// control's tracking loop the dispatch clock sees nothing, so a slider whose every tick
    /// took 0.47 s (the Layers panel's Opacity over a 16-megapixel Gradient Map) got all 72 of
    /// a 1.2 s slide's drags queued at once, and the window drew nothing for 34 s
    /// (Gradient Map take 1, 2026-12-06). A late tick posts only its latest sample, as the
    /// window server coalesces a hardware drag.
    private func movePointer(to point: CGPoint, window: NSWindow, type: NSEvent.EventType,
                             flags: NSEvent.ModifierFlags, final: Bool) {
        pointer = point
        let now = DemoDriver.hostNow()
        let stale = pending.first.map { $0.at <= now } ?? false
        if !final && (point == lastPosted || stale || clock.isBehind(now: now)) { return }
        let index = record(["kind": "move", "x": Double(point.x), "y": Double(point.y)])
        post(type, at: point, window: window, count: type == .mouseMoved ? 0 : 1, flags: flags,
             entry: index)
    }

    private func click(_ type: NSEvent.EventType, at point: CGPoint, window: NSWindow, count: Int,
                       flags: NSEvent.ModifierFlags) {
        var entry: [String: Any] = ["kind": type == .leftMouseDown ? "down" : "up",
                                    "x": Double(point.x), "y": Double(point.y), "button": 0,
                                    "count": count]
        if !flags.isEmpty { entry["modifiers"] = Self.names(flags) }
        post(type, at: point, window: window, count: count, flags: flags, entry: record(entry))
    }

    private func post(_ type: NSEvent.EventType, at point: CGPoint, window: NSWindow, count: Int,
                      flags: NSEvent.ModifierFlags, entry: Int) {
        lastPosted = point
        let location = window.convertPoint(fromScreen: DemoDriver.screenPoint(point))
        let pressed = type == .leftMouseDown || type == .leftMouseDragged
        guard let event = NSEvent.mouseEvent(
            with: type, location: location, modifierFlags: flags,
            timestamp: clock.stamp(logIndex: entry), windowNumber: window.windowNumber,
            context: nil, eventNumber: 0, clickCount: count,
            pressure: pressed ? 1 : 0)
        else { return }
        NSApp.postEvent(event, atStart: false)
    }

    /// The modifier keys as a hand presses them: one `flagsChanged` with these flags down
    /// (none: all up), on the key of the first one, to the window's first responder. The
    /// presses themselves carry the flags too, which is what a view reads at mouse-down.
    private func postFlags(_ flags: NSEvent.ModifierFlags, window: NSWindow) {
        let codes: [(NSEvent.ModifierFlags, CGKeyCode, CGEventFlags)] = [
            (.command, 55, .maskCommand), (.shift, 56, .maskShift),
            (.option, 58, .maskAlternate), (.control, 59, .maskControl),
        ]
        let held = (flags.isEmpty ? lastFlags : flags)
        guard let code = codes.first(where: { held.contains($0.0) })?.1,
              let source = CGEventSource(stateID: .privateState),
              let cg = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: !flags.isEmpty)
        else { return }
        cg.type = .flagsChanged
        cg.flags = CGEventFlags(codes.filter { flags.contains($0.0) }.map { $0.2 })
        lastFlags = flags
        guard let event = NSEvent(cgEvent: cg) else { return }
        NSApp.postEvent(event, atStart: false)
    }

    private static func names(_ flags: NSEvent.ModifierFlags) -> [String] {
        [(NSEvent.ModifierFlags.command, "cmd"), (.shift, "shift"), (.option, "opt"),
         (.control, "ctrl")].filter { flags.contains($0.0) }.map { $0.1 }
    }

    // MARK: - Dialogs

    /// An app-modal window the run meets that reaches past the recorded content is centred
    /// over it once (`DemoDriver.placeModal`, which does nothing before `demo_prepare`): AppKit
    /// puts an app-modal `NSAlert` on the screen, not over the window,
    /// and a take records only the window's content (DV-6). A card that placed itself is
    /// inside already and is left alone; an anchored card (`ModalCardPlacement`) that is not
    /// goes to the content's top-right corner rather than its centre. The move is logged as
    /// `kind: place`.
    private func centreModal(over window: NSWindow) {
        guard let modal = NSApp.modalWindow, modal !== window, modal.sheetParent == nil,
              modal.isVisible, !centred.contains(modal.windowNumber)
        else { return }
        centred.insert(modal.windowNumber)
        let content = window.contentRect(forFrameRect: window.frame)
        let before = modal.frame
        guard !content.contains(before) else { return }
        DemoDriver.placeModal(
            modal, anchored: (modal.windowController as? ModalCardWindowController)?.placement != nil)
        guard modal.frame != before else { return }
        record(["kind": "place", "window": modal.title, "modal": true,
                "from": DemoDriver.globalRect(before), "frame": DemoDriver.globalRect(modal.frame),
                "content": DemoDriver.globalRect(content)])
    }

    /// Every sheet, modal window or floating panel (`panel` true: Styles, which may sit
    /// outside the recorded content) in front of the run's window, once its frame has held still
    /// for 0.2 s (a sheet slides in): its title, controller, frame and the window's content
    /// rect, and how far it reaches past each content edge (positive: past it). A take crops
    /// its recording to that content (DV-6), so a dialog past the bottom loses its buttons on
    /// camera; the builder lists these rows in report.json (`dialog_overflows`). A frame that
    /// settles somewhere new (Hue/Saturation grows when a band is picked) is logged again.
    private func noteDialogs(_ window: NSWindow, now: Double) {
        let content = window.contentRect(forFrameRect: window.frame)
        var seen: Set<Int> = []
        for dialog in DemoDriverTargets.dialogs(over: window) {
            let number = dialog.windowNumber
            seen.insert(number)
            let frame = dialog.frame
            guard let known = dialogs[number], known.frame == frame else {
                dialogs[number] = (frame, now, false)
                continue
            }
            guard !known.logged, now - known.since >= 0.2 else { continue }
            dialogs[number]?.logged = true
            let controller = dialog.windowController.map { "\(type(of: $0))" }
                ?? dialog.contentViewController.map { "\(type(of: $0))" } ?? "\(type(of: dialog))"
            let past: [String: Double] = [
                "bottom": Double(content.minY - frame.minY), "top": Double(frame.maxY - content.maxY),
                "left": Double(content.minX - frame.minX), "right": Double(frame.maxX - content.maxX),
            ]
            record(["kind": "dialog", "title": dialog.title, "controller": controller,
                    "modal": dialog === NSApp.modalWindow,
                    "panel": dialog.sheetParent == nil && dialog !== NSApp.modalWindow,
                    "frame": DemoDriver.globalRect(frame),
                    "content": DemoDriver.globalRect(content), "past": past])
        }
        dialogs = dialogs.filter { seen.contains($0.key) }
    }

    private func press(_ key: DemoKey, down: Bool, typed: Bool) {
        guard let source = CGEventSource(stateID: .privateState),
              let cg = CGEvent(keyboardEventSource: source, virtualKey: key.code, keyDown: down)
        else { return }
        cg.flags = key.flags
        if typed {
            let text = Array(key.spelled.utf16)
            cg.keyboardSetUnicodeString(stringLength: text.count, unicodeString: text)
        }
        guard let event = NSEvent(cgEvent: cg) else { return }
        if down {
            record(typed ? ["kind": "type", "text": key.spelled]
                : ["kind": "key", "keys": key.spelled, "code": Int(key.code)])
        }
        NSApp.postEvent(event, atStart: false)
    }
}
