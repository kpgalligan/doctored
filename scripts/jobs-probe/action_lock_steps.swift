import AppKit

// "lock steps": what Layer ▸ Lock records (EditorViewController+Locks.swift, `set_layer_lock`'s add
// and remove). Each command flips one lock on every selected layer and keeps the others, so its
// recorded step, played on layers holding ANY locks, must leave exactly what the command leaves.

private let lockCases: [(name: String, action: (EditorViewController) -> Void, flag: LockFlags)] = [
    ("Transparency", { $0.lockTransparency(nil) }, .transparency),
    ("Pixels", { $0.lockPixels(nil) }, .pixels),
    ("Position", { $0.lockPosition(nil) }, .position),
    ("Lock All", { $0.lockAll(nil) }, .all),
]

func verifyLockSteps() throws {
    var problems: [String] = []
    for kind in ["rgb8", "rgb16", "cmyk8"] {
        let document = try modeFixture(kind)
        defer { document.close() }
        let controller = try editor(document)
        _ = try agentOK("new_layer", document, ["name": "Second"])
        func set(_ locks: [LockFlags]) throws {
            for (index, flags) in locks.enumerated() {
                _ = try agentOK("set_layer_lock", document, ["layer": index, "locks": flags.names])
            }
        }
        func now() -> [LockFlags] { [0, 1].map { document.doc.lockFlags($0) } }
        // Layer 0 is active; a set also selects layer 1.
        for several in [true, false] {
            let selection = several ? LayerSelection(primary: 0, others: [1]) : .single(0)
            for (name, action, flag) in lockCases {
                for recordedOn: [LockFlags] in [[[], .position], [.all, .pixels]] {
                    let tag = "[\(kind) \(several ? "two layers" : "one layer") \(name) from "
                        + "\(recordedOn.map(\.names))]"
                    try set(recordedOn)
                    document.setLayerSelection(selection)
                    let on = !recordedOn[0].contains(flag)
                    ActionRecorder.shared.start()
                    action(controller)
                    let steps = ActionRecorder.shared.stop()
                    func want(_ start: [LockFlags]) -> [LockFlags] {
                        start.enumerated().map { index, locks in
                            guard several || index == 0 else { return locks }
                            return on ? locks.union(flag) : locks.subtracting(flag)
                        }
                    }
                    if now() != want(recordedOn) {
                        problems.append("\(tag) the command left \(now().map(\.names))")
                    }
                    // The layers it was recorded over, then two others.
                    for start: [LockFlags] in [recordedOn, [.position, [.transparency, .pixels]]] {
                        try set(start)
                        document.setLayerSelection(selection)
                        let report = ActionPlayer.run(
                            Action(name: "Lock Probe", steps: steps), on: document)
                        if !report.ok || now() != want(start) {
                            problems.append("\(tag) replayed on \(start.map(\.names)): ok \(report.ok), "
                                + "left \(now().map(\.names)), want \(want(start).map(\.names))")
                        }
                    }
                }
            }
        }
    }
    try require(problems.isEmpty, "\(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    print("PASS: lock steps — each Layer ▸ Lock command, over one layer and two, replays as one lock "
        + "added or removed whatever locks the layers hold, in RGB at 8 and 16 bits and in CMYK")
}
