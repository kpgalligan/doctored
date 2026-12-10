import AppKit

// "histogram loader releases reads": a `HistogramLoader` read's preview reservation leaves
// `SelectionWorkBudget` once the read has returned, while the loader itself lives on. Its
// executed debounce used to keep the read's closure, and with it the reservation, until the
// loader's next request or its owner's deinit, so an Info panel that outlived its case (a window
// still closing holds its editor) left its Active Layer readout's reservation registered.

/// A case's failed checks, collected so one run names every one of them.
private final class ReservationLifetimeFindings {
    private var failures: [String] = []

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "[histogram loader releases reads] "
                + failures.joined(separator: " ;; "))
        }
    }
}

/// Pumps the main run loop until `done` or `seconds` pass. The bound only ends a wait for
/// something that never happens; how long a release takes is printed, never asserted.
private func reservationLifetimePump(_ seconds: Double, until done: () -> Bool) -> Double {
    let start = Date()
    let deadline = start.addingTimeInterval(seconds)
    while !done(), Date() < deadline {
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    }
    return Date().timeIntervalSince(start)
}

/// Chooses the Info panel's source popup item `tag` the way a click does.
private func reservationLifetimeChooseSource(_ panel: InfoPanelViewController, tag: Int) throws {
    guard let popup = Mirror(reflecting: panel).children
              .first(where: { $0.label == "sourcePopup" })?.value as? NSPopUpButton,
          let action = popup.action else {
        throw ProbeFailure(description: "[histogram loader releases reads] Info panel source popup")
    }
    popup.selectItem(withTag: tag)
    NSApp.sendAction(action, to: popup.target, from: popup)
}

/// (a) A bare loader's one report request, whose closure owns a reservation: delivered, then
/// unregistered while the loader is still alive. (b) The Info panel's Active Layer cursor read
/// (the "more composite readers" reader), its window closed while the panel is held: the read's
/// reservation leaves the registry anyway.
func verifyHistogramLoaderReleasesReads() throws {
    let findings = ReservationLifetimeFindings()
    let entry = SelectionWorkBudget.scratchBytes

    let loader = HistogramLoader()
    var delivered = false
    loader.onReport = { _ in delivered = true }
    // Made in a closure, so the case keeps no reference: the loader's request is its only owner.
    let id: UUID = try {
        let reservation = try SelectionWorkBudget.reservePreview(bytes: 4097, outputBytes: 1)
        loader.requestReport { reservation.run { _ -> [String: Any]? in ["ok": true] } }
        return reservation.id
    }()
    let delivery = reservationLifetimePump(20) { delivered }
    findings.check(delivered, "(a) the loader delivered no report in \(delivery) s")
    let release = reservationLifetimePump(20) { !SelectionWorkBudget.contains(id) }
    findings.check(!SelectionWorkBudget.contains(id),
                   "(a) the loader's delivered read still holds its reservation \(release) s later")
    print("INFO: [histogram loader releases reads] (a) delivered in "
          + String(format: "%.2f", delivery) + " s, released "
          + String(format: "%.2f", release) + " s later")

    var held: InfoPanelViewController?
    do {
        let document = try fixture()
        defer { document.close() }
        let controller = try editor(document)
        guard let panel = controller.infoPanel else {
            throw ProbeFailure(description: "[histogram loader releases reads] Info panel")
        }
        _ = panel.view
        held = panel
        panel.lastPixel = (5, 5)
        let before = SelectionWorkBudget.scratchBytes
        try reservationLifetimeChooseSource(panel, tag: 1)
        findings.check(SelectionWorkBudget.scratchBytes > before,
                       "(b) the Active Layer cursor read registered no reservation")
    }
    let drain = reservationLifetimePump(20) { SelectionWorkBudget.scratchBytes <= entry }
    let left = SelectionWorkBudget.scratchBytes
    findings.check(left <= entry,
                   "(b) with the window closed and the panel held, \(left) B stay registered "
                   + "(\(entry) B at entry) \(drain) s later")
    print("INFO: [histogram loader releases reads] (b) drained in "
          + String(format: "%.2f", drain) + " s with the panel held")
    withExtendedLifetime(loader) {}
    withExtendedLifetime(held) {}
    try findings.finish()
    print("PASS: histogram loader releases reads — a loader's delivered read and the Info "
          + "panel's Active Layer readout leave the preview registry while their holders live")
}
