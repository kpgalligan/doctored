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
            "description": "Exactly one key: id (an accessibility or interface identifier; with at: [x, y] beside it, fractions 0…1 of that view's bounds from its top left, a point inside it), button (an enabled button's title), slider (the label on a slider's row), tool (a tool's identifier, e.g. brush; it must be its rail slot's current member; with at: [x, y] beside it, fractions 0…1 of the slot from its top left), canvas ([x, y] in image pixels, inside the visible canvas; on an open sheet's image preview, such as Select and Mask's or Liquify's, when there is one, and on the Develop RAW card's Local Masks preview in oriented source pixels; never on the document's canvas under a modal card),curve ([input, output], each 0…255, on the visible curve editor's plot; [input] alone is where the current curve passes that input, where a click adds a point), eye (a layer's name: the visibility eye of its Layers panel row), mask (a layer's name: the mask thumbnail of its Layers panel row, when the layer has a mask), tab (a tab's title in the visible panel's tab row, e.g. Info), swatch (a preset's name: its swatch in the Styles panel), rail (foreground, background, swap or default: the colour controls under the tool rail's slots) or row (a visible table row's name: a Layers row by its layer name, aimed at its kind line so a double-click reaches the table; any other row by its first label, less History's ● and ✎ marks and everything from its first · on, e.g. a History state, a snapshot or a path; or a whole index, negative from the end, -1 the last row of the first table on screen, panels before the window) or disclosure (a group layer's name: the chevron of its Layers panel row, which opens and closes the group) or navigator ([x, y] in image pixels, on the visible Navigator's thumbnail). Looked up in the app's modal window (a card such as Develop RAW, or an alert), the sheets attached to the document's window, the app's visible floating panels (Styles, Actions) and the document's own panels (History, Snapshots, Layer Comps), each after its own sheets, and the window, in that order, when the step begins;a target not on screen within 3 s fails the run. While the driver is on, a modal card opens centred over the window prepare sized, a modal window reaching past that window's content (an alert) is centred over it, and a new editor window (a merge's result, a contact sheet) opens on that window's frame.",
        ]
        let step: [String: Any] = [
            "type": "object",
            "description": "action: move {target}, click {target, count 1…3; state: true or false makes a checkbox end so, drawing the click without posting it when it already is}, slide {target: {slider: …} or the {id: …} of a slider, value, seconds}, stroke {points: [[x, y], …] canvas pixels, seconds; a pointer at rest posts nothing}, drag {from: a target, to: a target or by: [dx, dy] points from it, seconds}, choose {target: {id: …} of a pop-up button, an options-bar pop-up or the row holding one, item: an item's title; the click is drawn but not posted, so the menu does not open}, pick {target: {id: …} of a colour well or a view holding one, color: six hex digits of an sRGB colour; the click is drawn but not posted, so the Colors panel does not open, and the well takes the colour and sends its action}, scroll {target: {id}, {button} or {slider}, seconds: the scroll view holding it scrolls until its top is just inside the view's top}, key {keys: e.g. b or cmd+z}, type {text: 1…200 printable characters, no Return; rate: characters a second, 1…40, 10 by default; one key press each into the focused field}, menu {path: titles, e.g. [\"Filters\", \"Blur\", \"Gaussian Blur…\"]; state: true or false makes a toggle's checkmark end so, logging the choice without performing it when it already is} or wait {seconds}, or wait {until: \"selection\" (the canvas has one), \"idle\" (no document job or background operation runs) or a target (on screen; a button: enabled), timeout: seconds, 20 by default, at most 300}, which goes on the moment it holds and fails the run after timeout, place {window: a visible window's title such as Styles (not the document's window or a sheet), at: [x, y], fractions 0…1 of the document window's content from its top left, where the window's top-left corner goes}, or panel {answer: save, cancel, choose or open: the open or save panel in front gets its own Save or Cancel, as Return or Escape there does, or, for choose, shows folder (an absolute path, which the agent path guard checks) and chooses it; seconds: how long it is held first, 0…10, 0 by default; it is looked for 10 s; a choose with ahead: true looks for no panel and makes folder the answer of the next folder chooser, before the click that opens it, which then shows no panel; open takes file (an absolute path, which the agent path guard checks) and ahead: true, and the next menu step on File > Open… opens that file, asking what a person's open asks, and shows no panel}. Place, panel and wait {until} post no event, so they need no key window. Optional glide (seconds of pointer travel to the target) and settle (seconds after the step, 0.3 by default); click, drag and stroke also take modifiers, e.g. [\"opt\"] (cmd, shift, opt, ctrl), held through their presses. A key an action does not read is refused.",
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
                gate + "A run's state (running, done or failed), its step, and the failure when it failed. Once it ends, log lists every pointer position, press, release (drawn_only when not posted), key, typed character, menu, pop-up and colour choice, placed window (kind place: its new frame; modal: true for a modal window the run centred, with from: its frame before) and panel answer (kind panel: answer, the key a hand would press, the panel's folder and name) with its host time t (CMClock host seconds) and global point, and each sheet, modal window or panel in front once its frame holds still (kind dialog: title, controller, modal, panel, frame, the window's content rect, and past: how far it reaches past each content edge).",
                ["run": ["type": "integer", "description": "The id demo_run answered."]],
                required: ["run"]),
        ]
    }
}
