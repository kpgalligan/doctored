import AppKit

/// Every window in front of a run's window, whatever app owns it, as the window server lists
/// it: the run's `kind: front` log rows (`designs/demo-video-driver.md`, DV-26). The dialog log
/// (`DemoRun.noteDialogs`) sees only the app's own sheets, modals and panels, and four takes
/// recorded an empty glass panel of about 330 × 263 pt over a sheet's first text field until
/// the first key press, its contents left out of the capture, and nothing in the log said
/// which process drew it. A row names a window's owner, process, level, alpha,
/// sharing state and frame when it first shows over the run's window and whenever it moves.
struct DemoFrontWindows {
    /// Seconds between polls: each is a round trip to the window server, and the run's timer
    /// ticks at 120 Hz.
    static let interval: Double = 0.25

    private var lastPoll: Double?
    /// The frame last logged for each window over the run's, by window number.
    private var frames: [Int: [Double]] = [:]

    /// The rows for the windows over `window` (their frames meeting its frame) that are new or
    /// have moved since the last poll; nothing until `interval` has passed since that poll (the
    /// first call polls). A window no longer listed is forgotten, so it is logged again if it
    /// comes back. A window with no window device (a step closed it) lists nothing.
    mutating func poll(over window: NSWindow, now: Double) -> [[String: Any]] {
        if let lastPoll, now - lastPoll < Self.interval { return [] }
        lastPoll = now
        // AppKit gives a window with no window device a number of 0 or less, which no
        // CGWindowID holds.
        guard let runNumber = CGWindowID(exactly: window.windowNumber), runNumber > 0 else {
            return []
        }
        let listed = CGWindowListCopyWindowInfo(
            [.optionOnScreenAboveWindow, .excludeDesktopElements], runNumber)
            as? [[String: Any]] ?? []
        let run = DemoDriver.globalRect(window.frame)
        let runRect = CGRect(x: run[0], y: run[1], width: run[2], height: run[3])
        let ownPID = Int(getpid())
        var seen: [Int: [Double]] = [:]
        var rows: [[String: Any]] = []
        for info in listed {
            guard let number = (info[kCGWindowNumber as String] as? NSNumber)?.intValue,
                  let bounds = (info[kCGWindowBounds as String] as? NSDictionary)
                      .flatMap({ CGRect(dictionaryRepresentation: $0 as CFDictionary) }),
                  bounds.intersects(runRect)
            else { continue }
            // Global points, y down, as `DemoDriver.globalRect` gives the log's other frames.
            let frame = [bounds.minX, bounds.minY, bounds.width, bounds.height].map { Double($0) }
            seen[number] = frame
            guard frames[number] != frame else { continue }
            let pid = (info[kCGWindowOwnerPID as String] as? NSNumber)?.intValue ?? 0
            var row: [String: Any] = [
                "kind": "front", "window_number": number,
                "owner": info[kCGWindowOwnerName as String] as? String ?? "",
                "pid": pid, "own": pid == ownPID,
                "layer": (info[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0,
                "alpha": (info[kCGWindowAlpha as String] as? NSNumber)?.doubleValue ?? 1,
                "sharing": (info[kCGWindowSharingState as String] as? NSNumber)?.intValue ?? 0,
                "frame": frame,
            ]
            if pid == ownPID {
                if let own = NSApp.window(withWindowNumber: number) {
                    row["class"] = "\(type(of: own))"
                    if !own.title.isEmpty { row["title"] = own.title }
                }
            } else if let name = info[kCGWindowName as String] as? String, !name.isEmpty {
                row["name"] = name
            }
            rows.append(row)
        }
        frames = seen
        return rows
    }
}
