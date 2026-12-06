import Foundation

extension AgentServer {
    /// The demo driver's three tools. Behind its own non-inlining boundary like every other
    /// catalog group. Names must match the `handlers` keys exactly — the parity check at
    /// server start (Debug and Release) enforces it.
    @inline(never)
    func demoDriverCatalog() -> [[String: Any]] {
        let gate = "Video takes only: refuses unless the demo driver is enabled for this launch "
            + "(DR_DEMO_DRIVER=1). "
        let target: [String: Any] = [
            "type": "object",
            "description": "Exactly one key: id (an accessibility or interface identifier), button (an enabled button's title), slider (the label on a slider's row), tool (a tool's identifier, e.g. brush; it must be its rail slot's current member), canvas ([x, y] in image pixels, inside the visible canvas; on an open sheet's image preview, such as Select and Mask's, when there is one), curve ([input, output], each 0…255, on the visible curve editor's plot; [input] alone is where the current curve passes that input, where a click adds a point) eye (a layer's name: the visibility eye of its Layers panel row) or mask (a layer's name: the mask thumbnail of its Layers panel row, when the layer has a mask). Looked up in the app's modal window (a card such as Develop RAW), the sheets attached to the document's window and the window, in that order, when the step begins; a target not on screen within 3 s fails the run. While the driver is on, a modal card opens centred over the window prepare sized.",
        ]
        let step: [String: Any] = [
            "type": "object",
            "description": "action: move {target}, click {target, count 1…3}, slide {target: {slider: …} or the {id: …} of a slider, value, seconds}, stroke {points: [[x, y], …] canvas pixels, seconds}, drag {from, to: targets, seconds}, choose {target: {id: …} of a pop-up button or of the row holding one, item: an item's title; the click is drawn but not posted, so the menu does not open}, scroll {target: {id}, {button} or {slider}, seconds: the scroll view holding it scrolls until its top is just inside the view's top}, key {keys: e.g. b or cmd+z}, type {text: 1…200 printable characters, no Return; rate: characters a second, 1…40, 10 by default; one key press each into the focused field}, menu {path: titles, e.g. [\"Filters\", \"Blur\", \"Gaussian Blur…\"]} or wait {seconds}, or wait {until: \"selection\" (the canvas has one) or a target (on screen; a button: enabled), timeout: seconds, 20 by default, at most 300}, which goes on the moment it holds and fails the run after timeout. Optional glide (seconds of pointer travel to the target) and settle (seconds after the step, 0.3 by default).",
        ]
        return [
            tool(
                "demo_prepare",
                gate + "Sizes the document window's content to width × height points, centres it on the first Retina screen it fits, brings it to the front and activates the app. Answers the window's number (its CGWindowID), frame, content rect and screen in global points (top-left origin, y down) and whether the app is active and the window key; call again until both are true. Refused in a DR_BACKGROUND launch.",
                [
                    "document_id": ["type": "integer", "description": "Target document id."],
                    "width": ["type": "number", "description": "Content width in points (1280 by default)."],
                    "height": ["type": "number", "description": "Content height in points (720 by default)."],
                ]),
            tool(
                "demo_run",
                gate + "Starts a scripted run over the document's window and answers its id at once. Each step's events are posted to the app's own event queue in real time, so the controls, the canvas and the menus respond as they do to a person's hands; the real pointer never moves. Poll demo_status until it ends. One run at a time.",
                [
                    "document_id": ["type": "integer", "description": "Target document id."],
                    "steps": ["type": "array", "items": step, "description": "1…500 steps, run in order. A step's target: " + (target["description"] as? String ?? "")],
                    "start": ["type": "array", "items": ["type": "number"], "description": "The pointer's first position, [x, y] in global points; the window's centre by default."],
                ], required: ["steps"]),
            tool(
                "demo_status",
                gate + "A run's state (running, done or failed), its step, and the failure when it failed. Once it ends, log lists every pointer position, press, release (drawn_only when not posted), key, typed character, menu and pop-up choice with its host time t (CMClock host seconds) and global point.",
                ["run": ["type": "integer", "description": "The id demo_run answered."]],
                required: ["run"]),
        ]
    }
}
