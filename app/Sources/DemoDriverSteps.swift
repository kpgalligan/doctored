import AppKit

/// The demo driver's script vocabulary (`designs/demo-video-driver.md`): what one step of a
/// `demo_run` says, parsed from its JSON. Parsing only: `DemoDriverTargets` finds a target on
/// screen and `DemoRun` performs a step. Every step that touches the pointer glides to its
/// target first, so a script names destinations and never pointer paths.
struct DemoDriverError: Error, LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

extension DemoDriverError {
    /// A refusal of one step, named as the path guard names it: `steps[N]: message`.
    init(step index: Int, _ message: String) {
        self.init(message: "\(DemoStep.place(index)): \(message)")
    }
}

extension DemoStep {
    /// A step's place in the run's `steps`, as every refusal and failure names it:
    /// `steps[N]`, counted from 0 like the array, so no reader has to guess the base.
    static func place(_ index: Int) -> String { "steps[\(index)]" }
}

/// Where a step acts, resolved in the app's modal window, a sheet attached to the document's
/// window or the window itself, at the moment the step begins.
enum DemoTarget {
    /// A view whose accessibility identifier or `NSUserInterfaceItemIdentifier` is this.
    case identifier(String)
    /// An enabled, visible `NSButton` with this title.
    case button(String)
    /// The `NSSlider` on the same row as the label with this text, as the sheets' grids lay
    /// them out (`SliderSheetController`): its knob.
    case slider(String)
    /// The tool rail slot standing for this tool: its centre, or a point of it as fractions of
    /// the slot from its top left, so the pointer can rest by a glyph or its corner triangle.
    case tool(EditorTool, at: CGPoint?)
    /// A point on the canvas in image pixels (row 0 at the top): on an open sheet's image
    /// preview (Select and Mask's) when there is one, otherwise on the document's canvas.
    case canvas(CGPoint)
    /// A point on the visible curve editor's plot: an input → output pair (each 0…255), or
    /// where the current curve passes the input when the output is nil.
    case curve(input: Double, output: Double?)
    /// The visibility eye of the Layers panel row with this layer name.
    case eye(String)
    /// The mask thumbnail of the Layers panel row with this layer name (its layer has a mask).
    case mask(String)
    /// The tab with this title in the visible panel's tab row (`PanelTabsView`), whose tabs
    /// are drawn rather than views of their own.
    case tab(String)
    /// A point inside the view with this identifier: fractions of its bounds, x from the left
    /// and y from the top, so a step can show where a histogram starts and ends.
    case within(String, at: CGPoint)
    /// The Styles panel's swatch whose preset has this name (its accessibility label): the
    /// swatches are drawn views with no title.
    case swatch(String)
    /// One of the colour controls under the tool rail's slots: the foreground or background
    /// swatch, the swap glyph or the default-colours glyph, which the rail draws.
    case rail(ToolRailView.SwatchPart)
    /// The visible table row with this name, in any table on screen: a Layers row by its layer
    /// name (aimed at its kind line, which a click passes through to the table, so a double-
    /// click edits a shape layer), otherwise the row's first label, with History's "● " and
    /// "✎ " marks and everything from its first "·" on dropped ("Warm  ·  3220 × 2147" is
    /// Warm): History and Snapshots rows, Paths rows.
    case row(String)
    /// The visible row at this index of the first table the search reaches that has it,
    /// counted from the end when negative (-1 is the last row): History's last state after
    /// edits whose names the story cannot know (an Assistant's turn names its own steps).
    case rowAt(Int)
    /// The disclosure chevron of the Layers panel's group row with this layer name, which
    /// opens and closes the group (a drawn view with no title or id).
    case disclosure(String)
    /// A point on the Navigator's thumbnail, in image pixels (row 0 at the top): the
    /// thumbnail is aspect-fit in a view whose height follows the window, so fractions of the
    /// view would move with any layout change.
    case navigator(CGPoint)
    /// A point on the screen in global points (top-left origin, y down, as the log's), for a
    /// `move` only: the pointer rests over another app's window in the recorded region (the
    /// MCP video's terminal beside the document). The moves still go to the run's window,
    /// which has nothing there, so nothing but the drawn pointer changes.
    case screen(CGPoint)

    /// `{"id": …}` or `{"tool": …}` (with `"at": [x, y]` beside it for a point inside the view
    /// or slot), `{"button": …}`, `{"slider": …}`, `{"canvas": [x, y]}`,
    /// `{"curve": [input, output]}` or `{"curve": [input]}`, `{"eye": …}`, `{"mask": …}`,
    /// `{"tab": …}`, `{"swatch": …}`, `{"rail": …}`, `{"row": …}`, `{"disclosure": …}`,
    /// `{"navigator": [x, y]}` or `{"screen": [x, y]}`.
    static func parse(_ value: Any?, step: Int) throws -> DemoTarget {
        let usage = DemoDriverError(step: step, "target is one of {\"id\": …} "
            + "or {\"tool\": …} (with \"at\": [x, y] beside it for a point inside), "
            + "{\"button\": …}, {\"slider\": …}, {\"canvas\": [x, y]}, "
            + "{\"curve\": [input, output]} or {\"curve\": [input]}, {\"eye\": …}, {\"mask\": …}, "
            + "{\"tab\": …}, {\"swatch\": …}, {\"rail\": …}, {\"row\": …}, {\"disclosure\": …}, "
            + "{\"navigator\": [x, y]} or {\"screen\": [x, y]}.")
        guard var object = value as? [String: Any] else { throw usage }
        // `at` rides beside `id` or `tool` only: fractions of the view's bounds or the slot.
        var at: CGPoint?
        if object.count == 2, let raw = object.removeValue(forKey: "at") {
            let fraction = try point(raw, step: step, name: "at")
            guard object["id"] != nil || object["tool"] != nil,
                  (0...1).contains(fraction.x), (0...1).contains(fraction.y)
            else {
                throw DemoDriverError(step: step, "at is [x, y], each a fraction 0…1 "
                    + "of an {\"id\": …} target's bounds or a {\"tool\": …} target's slot, "
                    + "from its top left.")
            }
            at = fraction
        }
        guard object.count == 1, let (key, raw) = object.first else { throw usage }
        // `{"row": -1}`: a row by its index rather than its name.
        if key == "row", let number = raw as? NSNumber, !(raw is String) {
            guard let index = Int(exactly: number.doubleValue) else {
                throw DemoDriverError(step: step, "row is a name or a whole index.")
            }
            return .rowAt(index)
        }
        switch key {
        case "id", "button", "slider", "tool", "eye", "mask", "tab", "swatch", "rail", "row",
             "disclosure":
            guard let text = raw as? String, !text.isEmpty else {
                throw DemoDriverError(step: step, "target \(key) is a non-empty string.")
            }
            switch key {
            case "id":
                guard let at else { return .identifier(text) }
                return .within(text, at: at)
            case "button": return .button(text)
            case "slider": return .slider(text)
            case "eye": return .eye(text)
            case "mask": return .mask(text)
            case "tab": return .tab(text)
            case "swatch": return .swatch(text)
            case "row": return .row(text)
            case "disclosure": return .disclosure(text)
            case "rail":
                guard let part = ToolRailView.SwatchPart(rawValue: text) else {
                    throw DemoDriverError(step: step, "rail is "
                        + ToolRailView.SwatchPart.allCases.map(\.rawValue).joined(separator: ", ")
                        + ".")
                }
                return .rail(part)
            default:
                guard let tool = EditorTool.named(text) else {
                    throw DemoDriverError(step: step, "no tool is named \(text).")
                }
                return .tool(tool, at: at)
            }
        case "canvas":
            return .canvas(try point(raw, step: step, name: "canvas"))
        case "navigator":
            return .navigator(try point(raw, step: step, name: "navigator"))
        case "screen":
            return .screen(try point(raw, step: step, name: "screen"))
        case "curve":
            let values = (raw as? [Any])?.compactMap { ($0 as? NSNumber)?.doubleValue } ?? []
            guard let input = values.first, (1...2).contains(values.count),
                  values.count == (raw as? [Any])?.count, values.allSatisfy({ (0...255).contains($0) })
            else {
                throw DemoDriverError(step: step, "curve is [input, output] or [input], "
                    + "each 0…255.")
            }
            return .curve(input: input, output: values.count == 2 ? values[1] : nil)
        default:
            throw DemoDriverError(step: step, "\(key) is not a target kind.")
        }
    }

    /// `[x, y]` as numbers. `step` is nil for an argument outside the steps (`demo_run`'s
    /// `start`), whose refusal names only the argument.
    static func point(_ raw: Any?, step: Int?, name: String) throws -> CGPoint {
        guard let pair = raw as? [Any], pair.count == 2,
              let x = (pair[0] as? NSNumber)?.doubleValue,
              let y = (pair[1] as? NSNumber)?.doubleValue, x.isFinite, y.isFinite
        else {
            let message = "\(name) is [x, y]."
            throw step.map { DemoDriverError(step: $0, message) }
                ?? DemoDriverError(message: message)
        }
        return CGPoint(x: x, y: y)
    }

    var label: String {
        switch self {
        case .identifier(let id): return "id \(id)"
        case .button(let title): return "button \(title)"
        case .slider(let label): return "slider \(label)"
        case .tool(let tool, let at):
            return at.map { "point (\($0.x), \($0.y)) of tool \(tool.identifier)'s slot" }
                ?? "tool \(tool.identifier)"
        case .canvas(let point): return "canvas point (\(point.x), \(point.y))"
        case .curve(let input, let output):
            return output.map { "curve point \(input) → \($0)" } ?? "the curve at input \(input)"
        case .eye(let name): return "the eye of layer \(name)"
        case .mask(let name): return "the mask thumbnail of layer \(name)"
        case .tab(let title): return "the \(title) tab"
        case .within(let id, let at): return "point (\(at.x), \(at.y)) of id \(id)"
        case .swatch(let name): return "the Styles swatch \(name)"
        case .rail(let part): return "the rail's \(part.rawValue) control"
        case .row(let name): return "the table row \(name)"
        case .rowAt(let index): return "the table row at index \(index)"
        case .disclosure(let name): return "the disclosure chevron of group \(name)"
        case .navigator(let point): return "Navigator thumbnail point (\(point.x), \(point.y))"
        case .screen(let point): return "screen point (\(point.x), \(point.y))"
        }
    }
}

/// Where a `drag` ends: on a target, or this far in points from where it starts (global
/// points, y down), for a view such as Sky Replacement's preview that has no target where the
/// drag should end.
enum DemoDragEnd {
    case target(DemoTarget)
    case offset(CGVector)
}

/// How a `panel` step answers the open or save panel in front: its Save (or Open), its Cancel,
/// or, for an open panel that chooses a folder, the folder the step shows. `open` is answered
/// ahead only: File ▸ Open…'s next choice opens the step's file and shows no panel.
enum DemoPanelAnswer: String {
    case save, cancel, choose, open

    /// The key a hand would press for it, for the log and a chip.
    var keys: String { self == .cancel ? "esc" : "return" }
}

/// What a `wait {until}` step waits for: work the run cannot time, such as Vision finding a
/// subject or a preview rendering, so the run goes on the moment it is done.
enum DemoCondition {
    /// The document's canvas has a selection: its marching ants show.
    case selection
    /// The target is on screen, as a step would resolve it (a button target: enabled).
    case target(DemoTarget)
    /// No document job (`DocumentJobs.active`) or other background operation
    /// (`BackgroundWork.occupied`) runs: a Remove stroke's fill or a filter has landed. The app
    /// runs one at a time, whatever the document.
    case idle

    /// `"selection"`, `"idle"` or a target object.
    static func parse(_ value: Any?, step: Int) throws -> DemoCondition {
        guard let word = value as? String else {
            return .target(try DemoTarget.parse(value, step: step))
        }
        switch word {
        case "selection": return .selection
        case "idle": return .idle
        default:
            throw DemoDriverError(step: step, "until is \"selection\", \"idle\" or a "
                + "target.")
        }
    }

    var label: String {
        switch self {
        case .selection: return "a selection"
        case .target(let target): return target.label
        case .idle: return "the end of the running job"
        }
    }
}

/// A key press: a character or a named key, with modifiers, spelled `cmd+shift+z`.
struct DemoKey {
    let spelled: String
    let code: CGKeyCode
    let flags: CGEventFlags

    private static let named: [String: CGKeyCode] = [
        "return": 36, "tab": 48, "space": 49, "delete": 51, "esc": 53,
        "left": 123, "right": 124, "down": 125, "up": 126,
    ]
    /// Other spellings of a named key. A key is logged under the name it stands for, so the
    /// log and a video's key chips read `esc` and `return` however a story spells them.
    private static let aliases: [String: String] = ["escape": "esc", "enter": "return"]
    private static let modifiers: [String: CGEventFlags] = [
        "cmd": .maskCommand, "shift": .maskShift, "opt": .maskAlternate, "ctrl": .maskControl,
    ]

    /// Every key name a step's last key may be, sorted: the named keys and their aliases.
    static var names: [String] { (Array(named.keys) + Array(aliases.keys)).sorted() }

    static func parse(_ text: String, step: Int) throws -> DemoKey {
        let tokens = text.lowercased().split(separator: "+").map(String.init)
        guard let last = tokens.last, !last.isEmpty else {
            throw DemoDriverError(step: step, "keys is spelled like cmd+shift+z.")
        }
        var flags: CGEventFlags = []
        for token in tokens.dropLast() {
            guard let flag = modifiers[token] else {
                throw DemoDriverError(
                    step: step, "\(token) is not a modifier (cmd, shift, opt, ctrl).")
            }
            flags.insert(flag)
        }
        let key = aliases[last] ?? last
        guard let code = named[key] ?? code(for: key) else {
            // A word that names no key is a misspelt name, not a character the layout lacks.
            if last.count > 1 {
                throw DemoDriverError(step: step, "\(last) is not a key name; the last key is one "
                    + "character or one of " + names.joined(separator: ", ") + ".")
            }
            throw DemoDriverError(step: step, "no key on this layout types \(last).")
        }
        return DemoKey(spelled: (tokens.dropLast() + [key]).joined(separator: "+"), code: code,
                       flags: flags)
    }

    /// One typed character as a key press on the CURRENT layout: the key that types it
    /// unshifted, else shifted, with the character itself as the event's text, so a field
    /// receives exactly what the script spelled. Return and other control characters are
    /// refused: Return in a sheet's field presses the sheet's default button (DV-15).
    static func typing(_ character: Character, step: Int) throws -> DemoKey {
        let text = String(character)
        guard let source = CGEventSource(stateID: .privateState),
              !character.isNewline, character.unicodeScalars.allSatisfy({ $0.value >= 0x20 })
        else {
            throw DemoDriverError(step: step, "type takes printable text; no Return, "
                + "tab or control character.")
        }
        for flags in [CGEventFlags(), .maskShift] {
            for code in CGKeyCode(0)..<CGKeyCode(128) {
                guard let cg = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true)
                else { continue }
                cg.flags = flags
                // A modifier key's code (54-63) makes a flagsChanged event, whose `characters`
                // raises: "D9822B" searched past them unshifted and crashed the app (2026-12-06).
                guard let event = NSEvent(cgEvent: cg), event.type == .keyDown else { continue }
                if event.characters == text {
                    return DemoKey(spelled: text, code: code, flags: flags)
                }
            }
        }
        throw DemoDriverError(step: step, "no key on this layout types \(text).")
    }

    /// The virtual key the CURRENT layout translates to `character` unshifted (the probes'
    /// `canvasKeysCode`): a script names the character, never a US-layout code.
    private static func code(for character: String) -> CGKeyCode? {
        guard character.count == 1, let source = CGEventSource(stateID: .privateState) else {
            return nil
        }
        for code in CGKeyCode(0)..<CGKeyCode(128) {
            guard let cg = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true),
                  let event = NSEvent(cgEvent: cg), event.type == .keyDown
            else { continue }
            if event.charactersIgnoringModifiers?.lowercased() == character { return code }
        }
        return nil
    }
}

/// One step of a run. `glide` overrides the pointer's travel time to the step's target and
/// `settle` the pause after the step; both are seconds.
struct DemoStep {
    enum Action {
        /// The pointer glides to the target and stays.
        case move(DemoTarget)
        /// The pointer glides to the target and clicks `count` times. With a `state`, the
        /// target is a checkbox (an options-bar one or an `NSButton` toggle) and the click
        /// leaves it in that state: when it is already there, the click is drawn, not posted.
        case click(DemoTarget, count: Int, state: Bool?)
        /// The pointer glides to a slider's knob and drags it to `value` over `seconds`. The
        /// target is `{"slider"}` (its row's label) or `{"id"}` (the slider's own identifier).
        case slide(DemoTarget, value: Double, seconds: Double)
        /// The pointer glides to the first canvas point and drags through the rest at an even
        /// speed over `seconds`.
        case stroke([CGPoint], seconds: Double)
        /// The pointer glides to `from`, presses, drags to `to` (a target, or an offset in
        /// points) over `seconds` with an ease in and out, and releases: a curve point, a
        /// handle, a preview's picture, anything a drag moves.
        case drag(DemoTarget, to: DemoDragEnd, seconds: Double)
        /// The pointer glides to a pop-up (a pop-up button or an options-bar pop-up) and
        /// clicks it, and the item with this title is chosen, as choosing it from the pop-up's
        /// menu does. The click is drawn, not posted, so the menu's own tracking loop never
        /// opens (as a `menu` step, DV-7).
        case choose(DemoTarget, item: String)
        /// The pointer glides over the scroll view holding the target, and the view scrolls
        /// over `seconds` until the target's top sits just inside its top edge (as far as the
        /// view can scroll): the RAW Develop card's controls run longer than their column.
        case scroll(DemoTarget, seconds: Double)
        /// One key press.
        case key(DemoKey)
        /// Text typed into the focused field, one key press per character at `rate`
        /// characters a second.
        case type([DemoKey], rate: Double)
        /// The menu item at this title path runs, as choosing it does. The pointer stays put;
        /// the log carries the path for the video's caption. With a `state`, the item is a
        /// toggle (its validated checkmark) and the step leaves it so: when it already is, the
        /// choice is logged (`drawn_only`) and not performed, so a retake in the same launch,
        /// whose app-wide view preferences persist (View ▸ Show Clipping), ends as the first.
        case menu([String], state: Bool?)
        /// The pointer glides to a colour well and clicks it, and the well takes this sRGB
        /// colour as the Color Picker's OK would set it: the click is drawn, not posted, so no
        /// picker opens.
        case pick(DemoTarget, color: NSColor, hex: String)
        /// Nothing happens for `seconds`.
        case wait(Double)
        /// Nothing happens until the condition holds; the run fails after `timeout` seconds.
        case waitUntil(DemoCondition, timeout: Double)
        /// The app's visible window with this title (a panel such as Styles, never the run's
        /// window or a sheet) moves so its top-left corner sits at `at`, fractions of the run's
        /// window's content from its top left: a panel opens where the app first puts it or
        /// where it was last left, and a take needs a known place. The pointer stays put.
        case place(String, at: CGPoint)
        /// The open or save panel in front (a sheet in the run's window's chain, or the modal
        /// window) is held `seconds`, then answered with its own Save/Open/Choose or Cancel,
        /// as Return or Escape there does: the panel may be served out of process, out of
        /// reach of posted events (DV-18). A choose first shows `folder` (an absolute path)
        /// and chooses it: Batch's Choose… and Contact Sheet's Items ▸ Files… open an open
        /// panel for a folder. A choose `ahead`
        /// finds no panel: it notes `folder` as the next folder chooser's answer before the
        /// click that opens it, and that chooser shows no panel (`DemoDriver.chooseAhead`).
        /// An open (always `ahead`) notes `path`, a file, as File ▸ Open…'s next answer: the
        /// next `menu` step on that item opens it as the panel's Open would, and shows no
        /// panel (`DemoDriver.openAhead`). `path` is the folder of a choose, the file of an
        /// open.
        case panel(DemoPanelAnswer, path: URL?, seconds: Double, ahead: Bool)
    }

    let action: Action
    let glide: Double?
    let settle: Double
    /// Keys held through a click's, drag's or stroke's presses (`modifiers: ["opt"]`): the
    /// Clone Stamp's source is an Option-click, read from the posted event's own flags.
    let modifiers: NSEvent.ModifierFlags

    /// The step waits for a condition rather than acting: it posts nothing, so it needs no
    /// key window, and a modal progress panel may be up while it waits.
    var waitsForCondition: Bool {
        if case .waitUntil = action { return true }
        return false
    }

    /// The step posts no event (a wait, timed or for a condition, a window placed, a panel
    /// answered by its own action), so it needs no key window in an active app.
    var postsNothing: Bool {
        switch action {
        case .wait, .waitUntil, .place, .panel: return true
        default: return false
        }
    }

    /// How long the step may wait for its target or condition before the run fails.
    var patience: Double {
        switch action {
        case .waitUntil(_, let timeout): return timeout
        // An out-of-process save panel can take a second or two to come up the first time.
        case .panel: return 10
        default: return 3
        }
    }

    var name: String {
        switch action {
        case .move: return "move"
        case .click: return "click"
        case .slide: return "slide"
        case .stroke: return "stroke"
        case .drag: return "drag"
        case .choose: return "choose"
        case .pick: return "pick"
        case .scroll: return "scroll"
        case .key: return "key"
        case .type: return "type"
        case .menu: return "menu"
        case .wait, .waitUntil: return "wait"
        case .place: return "place"
        case .panel: return "panel"
        }
    }

    static func parse(_ value: Any?) throws -> [DemoStep] {
        guard let list = value as? [Any], !list.isEmpty else {
            throw DemoDriverError(message: "steps is a non-empty array of step objects.")
        }
        guard list.count <= 500 else {
            throw DemoDriverError(message: "A run takes at most 500 steps.")
        }
        return try list.enumerated().map { try parse($0.element, step: $0.offset) }
    }

    /// The keys each action reads besides `action`, `glide` and `settle`. Any other key is
    /// refused: an unknown key used to be ignored, so a click's `modifiers` asked for before
    /// they existed landed without Option, and the Clone Stamp beeped (2026-12-06).
    private static let keys: [String: Set<String>] = [
        "move": ["target"], "click": ["target", "count", "state", "modifiers"],
        "slide": ["target", "value", "seconds"], "stroke": ["points", "seconds", "modifiers"],
        "drag": ["from", "to", "by", "seconds", "modifiers"], "choose": ["target", "item"],
        "pick": ["target", "color"],
        "scroll": ["target", "seconds"], "key": ["keys"], "type": ["text", "rate"],
        "menu": ["path", "state"], "wait": ["seconds", "until", "timeout"],
        "place": ["window", "at"], "panel": ["answer", "folder", "file", "seconds", "ahead"],
    ]

    private static let mouseModifiers: [String: NSEvent.ModifierFlags] = [
        "cmd": .command, "shift": .shift, "opt": .option, "ctrl": .control,
    ]

    /// A `{"screen"}` point is for a `move` only: a press there would be posted to the run's
    /// window outside its frame, where nothing a person sees would take it.
    private static func refuseScreen(_ target: DemoTarget, step: Int) throws {
        guard case .screen = target else { return }
        throw DemoDriverError(step: step, "a {\"screen\": [x, y]} target is for a move "
            + "only.")
    }

    private static func parse(_ value: Any, step: Int) throws -> DemoStep {
        guard let object = value as? [String: Any], let kind = object["action"] as? String else {
            throw DemoDriverError(step: step, "each step has an action.")
        }
        if let allowed = keys[kind],
           let extra = object.keys.sorted().first(where: {
               !allowed.contains($0) && !["action", "glide", "settle"].contains($0)
           }) {
            throw DemoDriverError(step: step, "\(kind) takes no \(extra) (it reads "
                + (allowed.sorted() + ["glide", "settle"]).joined(separator: ", ") + ").")
        }
        var modifiers: NSEvent.ModifierFlags = []
        if let raw = object["modifiers"] {
            guard let names = raw as? [String], !names.isEmpty else {
                throw DemoDriverError(step: step, "modifiers is a list such as [\"opt\"].")
            }
            for name in names {
                guard let flag = mouseModifiers[name.lowercased()] else {
                    throw DemoDriverError(
                        step: step, "\(name) is not a modifier (cmd, shift, opt, ctrl).")
                }
                modifiers.insert(flag)
            }
        }
        func number(_ key: String) -> Double? {
            (object[key] as? NSNumber)?.doubleValue ?? (object[key] as? String).flatMap(Double.init)
        }
        func seconds(_ key: String, _ fallback: Double, most: Double = 60) throws -> Double {
            let value = number(key) ?? fallback
            guard value.isFinite, value >= 0, value <= most else {
                throw DemoDriverError(step: step, "\(key) is 0…\(Int(most)) seconds.")
            }
            return value
        }
        let action: Action
        switch kind {
        case "move":
            action = .move(try DemoTarget.parse(object["target"], step: step))
        case "click":
            let count = Int(number("count") ?? 1)
            guard (1...3).contains(count) else {
                throw DemoDriverError(step: step, "count is 1, 2 or 3.")
            }
            var state: Bool?
            if let raw = object["state"] {
                guard let wanted = raw as? Bool, count == 1 else {
                    throw DemoDriverError(step: step, "state is true or false, on a "
                        + "single click.")
                }
                state = wanted
            }
            let target = try DemoTarget.parse(object["target"], step: step)
            try refuseScreen(target, step: step)
            action = .click(target, count: count, state: state)
        case "slide":
            guard let value = number("value"), value.isFinite else {
                throw DemoDriverError(step: step, "slide needs a numeric value.")
            }
            let target = try DemoTarget.parse(object["target"], step: step)
            switch target {
            case .slider, .identifier: break
            default:
                throw DemoDriverError(step: step, "slide's target is {\"slider\": …} "
                    + "or the {\"id\": …} of a slider.")
            }
            action = .slide(target, value: value, seconds: try seconds("seconds", 0.8))
        case "stroke":
            guard let raw = object["points"] as? [Any], raw.count >= 2, raw.count <= 4096 else {
                throw DemoDriverError(step: step, "points is 2…4096 [x, y] pairs.")
            }
            let points = try raw.map { try DemoTarget.point($0, step: step, name: "a point") }
            action = .stroke(points, seconds: try seconds("seconds", 1.2))
        case "drag":
            let end: DemoDragEnd
            switch (object["to"], object["by"]) {
            case (let to?, nil):
                let target = try DemoTarget.parse(to, step: step)
                try refuseScreen(target, step: step)
                end = .target(target)
            case (nil, let by?):
                let offset = try DemoTarget.point(by, step: step, name: "by")
                end = .offset(CGVector(dx: offset.x, dy: offset.y))
            default:
                throw DemoDriverError(step: step, "drag takes to (a target) or by "
                    + "([dx, dy] in points, y down), one of them.")
            }
            let from = try DemoTarget.parse(object["from"], step: step)
            try refuseScreen(from, step: step)
            action = .drag(from, to: end, seconds: try seconds("seconds", 0.8))
        case "choose":
            guard let item = object["item"] as? String, !item.isEmpty else {
                throw DemoDriverError(step: step, "choose needs item, a menu item's title.")
            }
            let target = try DemoTarget.parse(object["target"], step: step)
            guard case .identifier = target else {
                throw DemoDriverError(step: step, "choose's target is {\"id\": …}.")
            }
            action = .choose(target, item: item)
        case "pick":
            let hex = (object["color"] as? String ?? "").trimmingCharacters(in: CharacterSet(charactersIn: "#"))
            guard hex.count == 6, hex.allSatisfy(\.isHexDigit), let value = UInt32(hex, radix: 16)
            else {
                throw DemoDriverError(step: step, "pick needs color, six hex digits "
                    + "of an sRGB colour such as FA8C32.")
            }
            let target = try DemoTarget.parse(object["target"], step: step)
            guard case .identifier = target else {
                throw DemoDriverError(step: step, "pick's target is the {\"id\": …} "
                    + "of a colour well or a view holding one.")
            }
            let color = NSColor(srgbRed: CGFloat((value >> 16) & 0xFF) / 255,
                                green: CGFloat((value >> 8) & 0xFF) / 255,
                                blue: CGFloat(value & 0xFF) / 255, alpha: 1)
            action = .pick(target, color: color, hex: hex.uppercased())
        case "scroll":
            let target = try DemoTarget.parse(object["target"], step: step)
            switch target {
            case .identifier, .button, .slider: break
            default:
                throw DemoDriverError(step: step, "scroll's target is {\"id\": …}, "
                    + "{\"button\": …} or {\"slider\": …}.")
            }
            action = .scroll(target, seconds: try seconds("seconds", 0.8))
        case "key":
            guard let keys = object["keys"] as? String else {
                throw DemoDriverError(step: step, "key needs keys, like cmd+z.")
            }
            action = .key(try DemoKey.parse(keys, step: step))
        case "type":
            guard let text = object["text"] as? String, (1...200).contains(text.count) else {
                throw DemoDriverError(step: step, "type needs text, 1…200 characters.")
            }
            let rate = number("rate") ?? 10
            guard rate.isFinite, (1...40).contains(rate) else {
                throw DemoDriverError(step: step, "rate is 1…40 characters a second.")
            }
            action = .type(try text.map { try DemoKey.typing($0, step: step) }, rate: rate)
        case "menu":
            guard let path = object["path"] as? [String], path.count >= 2 else {
                throw DemoDriverError(
                    step: step, "path is the menu's titles, like [\"Edit\", \"Undo\"].")
            }
            var state: Bool?
            if let raw = object["state"] {
                guard let wanted = raw as? Bool else {
                    throw DemoDriverError(step: step, "state is true or false: the "
                        + "toggle's checkmark the step leaves.")
                }
                state = wanted
            }
            action = .menu(path, state: state)
        case "wait":
            if let until = object["until"] {
                // Up to 300 s: a cloud provider's three pictures can take a minute or more.
                action = .waitUntil(try DemoCondition.parse(until, step: step),
                                    timeout: try seconds("timeout", 20, most: 300))
            } else {
                action = .wait(try seconds("seconds", 1))
            }
        case "place":
            guard let title = object["window"] as? String, !title.isEmpty else {
                throw DemoDriverError(step: step, "place needs window, a window's "
                    + "title such as Styles.")
            }
            let at = try DemoTarget.point(object["at"], step: step, name: "at")
            guard (0...1).contains(at.x), (0...1).contains(at.y) else {
                throw DemoDriverError(step: step, "at is [x, y], each a fraction 0…1 "
                    + "of the run's window's content from its top left.")
            }
            action = .place(title, at: at)
        case "panel":
            guard let raw = object["answer"] as? String, let answer = DemoPanelAnswer(rawValue: raw)
            else {
                throw DemoDriverError(step: step, "panel's answer is save, cancel, "
                    + "choose or open.")
            }
            var path: URL?
            if let raw = object["folder"] {
                guard answer == .choose, let text = raw as? String, text.hasPrefix("/") else {
                    throw DemoDriverError(step: step, "folder is an absolute path, on "
                        + "a choose answer.")
                }
                path = URL(fileURLWithPath: text, isDirectory: true)
            } else if answer == .choose {
                throw DemoDriverError(step: step, "choose needs folder, the absolute "
                    + "path the open panel shows and chooses.")
            }
            if let raw = object["file"] {
                guard answer == .open, let text = raw as? String, text.hasPrefix("/") else {
                    throw DemoDriverError(step: step, "file is an absolute path, on "
                        + "an open answer.")
                }
                path = URL(fileURLWithPath: text, isDirectory: false)
            } else if answer == .open {
                throw DemoDriverError(step: step, "open needs file, the absolute path "
                    + "File ▸ Open… opens next.")
            }
            var ahead = false
            if let raw = object["ahead"] {
                guard let flag = raw as? Bool, !flag || answer == .choose || answer == .open
                else {
                    throw DemoDriverError(step: step, "ahead is true or false, and "
                        + "true only on a choose or open answer.")
                }
                ahead = flag
            }
            guard answer != .open || ahead else {
                throw DemoDriverError(step: step, "an open answer is given ahead "
                    + "(ahead: true), before the File ▸ Open… menu step; the system open panel "
                    + "is never shown.")
            }
            action = .panel(answer, path: path, seconds: try seconds("seconds", 0, most: 10),
                            ahead: ahead)
        default:
            throw DemoDriverError(step: step, "\(kind) is not an action (move, click, "
                + "slide, stroke, drag, choose, pick, scroll, key, type, menu, wait, place, "
                + "panel).")
        }
        let glide = try number("glide").map { _ in try seconds("glide", 0) }
        return DemoStep(action: action, glide: glide, settle: try seconds("settle", 0.3),
                        modifiers: modifiers)
    }
}
