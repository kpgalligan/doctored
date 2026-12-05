import AppKit
import CoreMedia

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
    /// inactive by design.
    static func prepare(_ window: NSWindow, contentSize: NSSize) throws -> [String: Any] {
        guard !BackgroundLaunch.isEnabled else {
            throw DemoDriverError(message: "demo_prepare needs a foreground launch; this one set "
                + "DR_BACKGROUND=1, which keeps the app inactive and its windows behind.")
        }
        let size = window.frameRect(forContentRect: NSRect(origin: .zero, size: contentSize)).size
        let fitting = NSScreen.screens.filter {
            $0.visibleFrame.width >= size.width && $0.visibleFrame.height >= size.height
        }
        guard let screen = fitting.first(where: { $0.backingScaleFactor >= 2 }) ?? fitting.first
        else {
            throw DemoDriverError(
                message: "No screen fits a \(Int(size.width))×\(Int(size.height)) pt window.")
        }
        let visible = screen.visibleFrame
        let origin = NSPoint(x: (visible.midX - size.width / 2).rounded(),
                             y: (visible.midY - size.height / 2).rounded())
        window.setFrame(NSRect(origin: origin, size: size), display: true)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        return describe(window)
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
        guard pending.isEmpty else { return }
        guard stepIndex < steps.count else { return finish(nil) }
        guard let window else { return finish("The document's window closed.") }
        let step = steps[stepIndex]
        // A posted click on a window of an inactive app only activates it, as a first click
        // does, and a nil-targeted action finds no key window; another app may have taken
        // the front since `demo_prepare` (a recorder starting, a notification).
        guard Self.isFrontmost(window) else {
            if !activationAsked {
                activationAsked = true
                record(["kind": "activate", "index": stepIndex])
                window.makeKeyAndOrderFront(nil)
                NSApp.activate(ignoringOtherApps: true)
            }
            return wait(since: now, "Step \(stepIndex) (\(step.name)): the app is not active "
                + "with this window key; another app has the front.")
        }
        activationAsked = false
        guard let (atoms, detail) = schedule(step, in: window, at: now) else {
            return wait(since: now, "Step \(stepIndex) (\(step.name)): "
                + "\(Self.subject(step)) is not on screen.")
        }
        var entry: [String: Any] = ["kind": "step", "index": stepIndex, "action": step.name]
        if let detail { entry["hit"] = detail }
        record(entry)
        missingSince = nil
        stepIndex += 1
        pending = atoms
    }

    /// Fails the run once a step has waited 3 s for its target or for the front.
    private func wait(since now: Double, _ failure: String) {
        let since = missingSince ?? now
        missingSince = since
        if now - since > 3 { finish(failure) }
    }

    /// The app is active and its key window is `window` or a sheet attached to it.
    private static func isFrontmost(_ window: NSWindow) -> Bool {
        guard NSApp.isActive else { return false }
        var key = NSApp.keyWindow
        while let candidate = key {
            if candidate === window { return true }
            key = candidate.sheetParent
        }
        return false
    }

    private static func subject(_ step: DemoStep) -> String {
        switch step.action {
        case .move(let target), .click(let target, _), .slide(let target, _, _),
             .drag(let target, _, _):
            return target.label
        case .choose(let target, let item): return "\(target.label) with an item \(item)"
        case .stroke: return "a stroke point on the visible canvas"
        case .menu(let path): return "an enabled menu item " + path.joined(separator: " > ")
        case .key, .wait: return "its target"
        }
    }

    // MARK: - Planning

    /// The step's events from `start` and what its target hit, or nil while its target is
    /// not on screen.
    private func schedule(_ step: DemoStep, in window: NSWindow, at start: Double)
        -> (atoms: [Atom], detail: String?)? {
        var plan = Plan(start: start, pointer: pointer, run: self)
        switch step.action {
        case .move(let target):
            guard let hit = DemoDriverTargets.resolve(target, in: window) else { return nil }
            plan.glide(to: hit, seconds: step.glide)
        case .click(let target, let count):
            guard let hit = DemoDriverTargets.resolve(target, in: window) else { return nil }
            plan.glide(to: hit, seconds: step.glide)
            for click in 1...count {
                plan.mouse(.leftMouseDown, hit.window, after: 0.06, count: click)
                plan.mouse(.leftMouseUp, hit.window, after: 0.07, count: click)
            }
        case .slide(let target, let value, let seconds):
            guard case .slider(let label) = target,
                  let hits = DemoDriverTargets.slide(label, to: value, in: window)
            else { return nil }
            plan.glide(to: hits.from, seconds: step.glide)
            plan.mouse(.leftMouseDown, hits.from.window, after: 0.08, count: 1)
            plan.drag(through: [hits.from.global, hits.to.global], window: hits.from.window,
                      seconds: seconds, eased: true)
            plan.mouse(.leftMouseUp, hits.from.window, after: 0.05, count: 1)
        case .stroke(let pixels, let seconds):
            let hits = pixels.compactMap { DemoDriverTargets.resolve(.canvas($0), in: window) }
            guard hits.count == pixels.count, let first = hits.first else { return nil }
            plan.glide(to: first, seconds: step.glide)
            plan.mouse(.leftMouseDown, first.window, after: 0.06, count: 1)
            plan.drag(through: hits.map(\.global), window: first.window, seconds: seconds, eased: false)
            plan.mouse(.leftMouseUp, first.window, after: 0.03, count: 1)
        case .drag(let from, let to, let seconds):
            guard let start = DemoDriverTargets.resolve(from, in: window),
                  let end = DemoDriverTargets.resolve(to, in: window), end.window === start.window
            else { return nil }
            plan.glide(to: start, seconds: step.glide)
            plan.mouse(.leftMouseDown, start.window, after: 0.08, count: 1)
            plan.drag(through: [start.global, end.global], window: start.window,
                      seconds: seconds, eased: true)
            plan.mouse(.leftMouseUp, start.window, after: 0.05, count: 1)
        case .choose(let target, let item):
            guard let (hit, button) = DemoDriverTargets.popUp(target, in: window),
                  button.indexOfItem(withTitle: item) >= 0
            else { return nil }
            plan.glide(to: hit, seconds: step.glide)
            plan.choose(item, in: button)
        case .key(let key):
            plan.key(key)
        case .menu(let path):
            guard let item = DemoDriverTargets.menuItem(path) else { return nil }
            plan.menu(path, item: item)
        case .wait(let seconds):
            plan.time += seconds
        }
        plan.time += step.settle
        plan.atoms.append((plan.time, {}))
        return (plan.atoms, plan.detail)
    }

    /// A step's timed events, built forward from the step's start and the pointer's position.
    private struct Plan {
        var time: Double
        var pointer: CGPoint
        var atoms: [Atom] = []
        /// The first target the step glided to, for the log.
        var detail: String?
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
            for i in 1...samples {
                let linear = Double(i) / Double(samples)
                let share = eased ? ease(linear) : linear
                let point = Self.point(at: CGFloat(share) * total, points: points, lengths: lengths)
                let at = start + seconds * linear
                let final = i == samples
                atoms.append((at, { [weak run, weak window] in
                    guard let run, let window else { return }
                    run.movePointer(to: point, window: window, type: type, final: final)
                }))
            }
            time = start + seconds
            pointer = points.last ?? pointer
        }

        mutating func mouse(_ type: NSEvent.EventType, _ window: NSWindow, after delay: Double,
                            count: Int) {
            time += delay
            let point = pointer
            atoms.append((time, { [weak run, weak window] in
                guard let run, let window else { return }
                run.click(type, at: point, window: window, count: count)
            }))
        }

        mutating func key(_ key: DemoKey) {
            atoms.append((time, { [weak run] in run?.press(key, down: true) }))
            time += 0.06
            atoms.append((time, { [weak run] in run?.press(key, down: false) }))
        }

        mutating func menu(_ path: [String], item: (menu: NSMenu, index: Int)) {
            atoms.append((time, { [weak run] in
                run?.record(["kind": "menu", "path": path])
                // Asynchronously, so a sheet's or a modal's own loop never runs inside this
                // timer's callout, which would stop the run's clock until it returned.
                DispatchQueue.main.async { item.menu.performActionForItem(at: item.index) }
            }))
        }

        /// A click on a pop-up button drawn but not posted (posting it would open the menu's
        /// own tracking loop), then the item chosen as its menu chooses it.
        mutating func choose(_ item: String, in button: NSPopUpButton) {
            for (kind, delay) in [("down", 0.06), ("up", 0.12)] {
                time += delay
                let point = pointer
                atoms.append((time, { [weak run] in
                    run?.record(["kind": kind, "x": Double(point.x), "y": Double(point.y),
                                 "button": 0, "count": 1, "drawn_only": true])
                }))
            }
            time += 0.15
            atoms.append((time, { [weak run, weak button] in
                run?.record(["kind": "choose", "item": item])
                // Asynchronously, as a menu step: the action may open a sheet or a modal.
                DispatchQueue.main.async {
                    guard let button else { return }
                    button.selectItem(withTitle: item)
                    if let action = button.action {
                        NSApp.sendAction(action, to: button.target, from: button)
                    }
                }
            }))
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

    @discardableResult
    private func record(_ entry: [String: Any]) -> Int {
        var entry = entry
        entry["t"] = DemoDriver.hostNow()
        log.append(entry)
        return log.count - 1
    }

    /// One pointer sample. While the app is behind, a sample other than a movement's last is
    /// not posted, as AppKit coalesces a hardware drag; the next one carries the pointer on.
    private func movePointer(to point: CGPoint, window: NSWindow, type: NSEvent.EventType,
                             final: Bool) {
        pointer = point
        if !final && clock.isBehind(now: DemoDriver.hostNow()) { return }
        let index = record(["kind": "move", "x": Double(point.x), "y": Double(point.y)])
        post(type, at: point, window: window, count: type == .mouseMoved ? 0 : 1, entry: index)
    }

    private func click(_ type: NSEvent.EventType, at point: CGPoint, window: NSWindow, count: Int) {
        let index = record(["kind": type == .leftMouseDown ? "down" : "up", "x": Double(point.x),
                            "y": Double(point.y), "button": 0, "count": count])
        post(type, at: point, window: window, count: count, entry: index)
    }

    private func post(_ type: NSEvent.EventType, at point: CGPoint, window: NSWindow, count: Int,
                      entry: Int) {
        let location = window.convertPoint(fromScreen: DemoDriver.screenPoint(point))
        let pressed = type == .leftMouseDown || type == .leftMouseDragged
        guard let event = NSEvent.mouseEvent(
            with: type, location: location, modifierFlags: [],
            timestamp: clock.stamp(logIndex: entry), windowNumber: window.windowNumber,
            context: nil, eventNumber: 0, clickCount: count,
            pressure: pressed ? 1 : 0)
        else { return }
        NSApp.postEvent(event, atStart: false)
    }

    private func press(_ key: DemoKey, down: Bool) {
        guard let source = CGEventSource(stateID: .privateState),
              let cg = CGEvent(keyboardEventSource: source, virtualKey: key.code, keyDown: down)
        else { return }
        cg.flags = key.flags
        guard let event = NSEvent(cgEvent: cg) else { return }
        if down {
            record(["kind": "key", "keys": key.spelled, "code": Int(key.code)])
        }
        NSApp.postEvent(event, atStart: false)
    }
}
