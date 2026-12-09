import AppKit

/// The demo driver's tools (`designs/demo-video-driver.md`), behind `DR_DEMO_DRIVER=1`:
///
/// | Handler | UI path it mirrors |
/// |---|---|
/// | `demoPrepare` | none: sizes, centres and fronts the document's window for a take |
/// | `demoRun` | none: drives the UI itself, posting the events a person's hands would |
/// | `demoStatus` | none: the run's progress and, once it ends, its pointer and key log |
///
/// They mirror no UI path because they ARE the UI's input: a run's edits happen through
/// the controls it clicks, so their undo steps, dirty count and recorded Action steps are
/// the UI's own. Every handler refuses with `DemoDriver.disabledMessage` when the flag is
/// off, so an ordinary build exposes the tools but can do nothing.
extension AgentServer {
    /// This file's MCP tools; merged by AgentServer+Registry.swift.
    static let demoDriverHandlers: [String: ToolHandler] = [
        // The demo driver (AgentServer+DemoDriver.swift): no UI path, it drives the UI.
        "demo_prepare": { $0.demoPrepare },
        "demo_run": { $0.demoRun },
        "demo_status": { $0.demoStatus },
    ]

    /// Facts for this file's tools (recording, selection, depth admission); merged in AgentServer+Registry.swift.
    static let demoDriverToolFacts: [String: ToolFacts] = [
        // Never recorded: a run's own clicks are what an Action records, if one is recording.
        // Answered in every colour mode (`.everyMode`): a run reaches the editor only through
        // its window, and every edit it makes goes through the UI's own menus and validation,
        // which apply the mode's rules, so a colour-mode video (Grayscale, Duotone, Bitmap,
        // Indexed, Lab, CMYK) runs past its conversion.
        "demo_prepare": [.nonRecordable, .commonTool, .floatTool, .everyMode],
        "demo_run": [.nonRecordable, .commonTool, .floatTool, .everyMode],
        "demo_status": [.nonRecordable, .documentFree],
    ]

    private func demoWindow(_ a: [String: Any]) throws -> NSWindow {
        guard DemoDriver.isEnabled else { throw ToolError(message: DemoDriver.disabledMessage) }
        guard let window = editor(try target(a))?.view.window else {
            throw ToolError(message: "That document has no editor window.")
        }
        return window
    }

    func demoPrepare(_ a: [String: Any]) throws -> String {
        let window = try demoWindow(a)
        let width = doubleArg(a, "width") ?? 1280, height = doubleArg(a, "height") ?? 720
        guard (320...4096).contains(width), (240...4096).contains(height) else {
            throw ToolError(message: "width is 320…4096 and height 240…4096 points.")
        }
        // x and y, both or neither: the content's top-left corner in global points.
        let x = doubleArg(a, "x"), y = doubleArg(a, "y")
        guard (x == nil) == (y == nil) else {
            throw ToolError(message: "x and y go together: the content's top-left corner.")
        }
        let origin = x.flatMap { x in y.map { CGPoint(x: x, y: $0) } }
        do {
            let size = NSSize(width: width, height: height)
            var result = try DemoDriver.prepare(window, contentSize: size, contentOrigin: origin)
            result["ok"] = true
            return try jsonResult(result)
        } catch let error as DemoDriverError {
            throw ToolError(message: error.message)
        }
    }

    func demoRun(_ a: [String: Any]) throws -> String {
        let window = try demoWindow(a)
        do {
            let steps = try DemoStep.parse(a["steps"])
            // A choose's folder becomes what Batch reads or writes, and an open's file what
            // File ▸ Open… reads, so each passes the same guard as a tool's path argument (it
            // sits inside a step, where the catalog's declaration check does not look).
            for (index, step) in steps.enumerated() {
                if case .panel(let answer, let path?, _, _) = step.action {
                    let opens = answer == .open
                    try AgentPathGuard.shared.check(path.path, access: opens ? .read : .write,
                                                    argument: DemoStep.place(index) + "."
                                                        + (opens ? "file" : "folder"))
                }
            }
            let start = try a["start"].map { try DemoTarget.point($0, step: nil, name: "start") }
            let run = try DemoRun.start(steps: steps, window: window, start: start)
            return try jsonResult(["ok": true, "run": run.id, "steps": steps.count,
                                   "started": run.startedAt])
        } catch let error as DemoDriverError {
            throw ToolError(message: error.message)
        }
    }

    func demoStatus(_ a: [String: Any]) throws -> String {
        guard DemoDriver.isEnabled else { throw ToolError(message: DemoDriver.disabledMessage) }
        guard let id = intArg(a, "run"), let run = DemoRun.run(id) else {
            throw ToolError(message: "No run has that id. demo_run answers one.")
        }
        var result = run.status
        result["ok"] = true
        return try jsonResult(result)
    }
}
