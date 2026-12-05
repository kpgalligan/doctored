import AppKit

/// When a demo run's posted mouse events are actually dispatched. A slow canvas, such as a
/// Debug build painting, takes longer than the run's 60 Hz to handle a drag, so its queue
/// backs up and the paint falls behind the times the events were posted. A pointer drawn
/// from post times then runs ahead of the brush: measured about 0.4 s in a Debug take,
/// 2026-12-05. So each event the run posts carries a timestamp of its own, and a local event
/// monitor re-times its log entry when AppKit dispatches it. The timestamp is the tag
/// because posting keeps it, while AppKit renumbers `eventNumber` (measured: the monitor
/// saw 222 posted events numbered 1…222). Posting carries it as whole nanoseconds, so the
/// low bits of the `Double` change (measured: 26 of 136 matched exactly); stamps are kept
/// a microsecond apart and matched by the microsecond.
///
/// An event a control's own tracking loop dequeues, such as a slider drag or a button's
/// release, never passes the monitor, which sees only `sendEvent` dispatch. Its entry keeps
/// its post time, which in a tracking loop is when it is read.
final class DemoDispatchClock {
    /// The log index and host time of a dispatched tagged event.
    var onDispatch: ((Int, Double) -> Void)?

    private var monitor: Any?
    private var nextSequence = 0
    private var lastStamp = 0.0
    /// A posted event's timestamp in whole microseconds → its sequence number and log index.
    private var posted: [Int64: (sequence: Int, index: Int)] = [:]
    private var lastSeenSequence = 0
    private var lastSeenAt = 0.0
    /// What the monitor saw, for the run's status: every mouse event and the run's own.
    private(set) var counts = (seen: 0, tagged: 0)

    func start() {
        monitor = NSEvent.addLocalMonitorForEvents(
            matching: [.mouseMoved, .leftMouseDown, .leftMouseUp, .leftMouseDragged]
        ) { [weak self] event in
            self?.saw(event)
            return event
        }
    }

    func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }

    /// The timestamp for the next event the run posts, whose entry is at `logIndex`: the
    /// uptime now, at least a microsecond past the last one so no two share a key.
    func stamp(logIndex index: Int) -> Double {
        nextSequence += 1
        let stamp = max(ProcessInfo.processInfo.systemUptime, lastStamp + 2e-6)
        lastStamp = stamp
        posted[Self.key(stamp)] = (nextSequence, index)
        return stamp
    }

    private static func key(_ seconds: Double) -> Int64 { Int64((seconds * 1e6).rounded()) }

    /// True while the app is behind: two or more of the run's events wait in the queue, and
    /// the dispatch path has seen one within 0.25 s. During a control's tracking loop it sees
    /// none, so nothing is held back there.
    func isBehind(now: Double) -> Bool {
        nextSequence - lastSeenSequence >= 2 && now - lastSeenAt < 0.25
    }

    private func saw(_ event: NSEvent) {
        counts.seen += 1
        guard let (sequence, index) = posted.removeValue(forKey: Self.key(event.timestamp))
        else { return }
        counts.tagged += 1
        lastSeenSequence = max(lastSeenSequence, sequence)
        lastSeenAt = DemoDriver.hostNow()
        onDispatch?(index, lastSeenAt)
    }
}
