import AppKit

/// The demo driver's script vocabulary (`designs/demo-video-driver.md`): what one step of a
/// `demo_run` says, parsed from its JSON. Parsing only: `DemoDriverTargets` finds a target on
/// screen and `DemoRun` performs a step. Every step that touches the pointer glides to its
/// target first, so a script names destinations and never pointer paths.
struct DemoDriverError: Error, LocalizedError {
    let message: String
    var errorDescription: String? { message }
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
    /// The tool rail slot standing for this tool.
    case tool(EditorTool)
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

    /// `{"id": …}`, `{"button": …}`, `{"slider": …}`, `{"tool": …}`, `{"canvas": [x, y]}`,
    /// `{"curve": [input, output]}` or `{"curve": [input]}`, `{"eye": …}` or `{"mask": …}`.
    static func parse(_ value: Any?, step: Int) throws -> DemoTarget {
        guard let object = value as? [String: Any], object.count == 1,
              let (key, raw) = object.first
        else {
            throw DemoDriverError(message: "Step \(step): target is one of {\"id\": …}, "
                + "{\"button\": …}, {\"slider\": …}, {\"tool\": …}, {\"canvas\": [x, y]}, "
                + "{\"curve\": [input, output]} or {\"curve\": [input]}, {\"eye\": …} or "
                + "{\"mask\": …}.")
        }
        switch key {
        case "id", "button", "slider", "tool", "eye", "mask":
            guard let text = raw as? String, !text.isEmpty else {
                throw DemoDriverError(message: "Step \(step): target \(key) is a non-empty string.")
            }
            switch key {
            case "id": return .identifier(text)
            case "button": return .button(text)
            case "slider": return .slider(text)
            case "eye": return .eye(text)
            case "mask": return .mask(text)
            default:
                guard let tool = EditorTool.named(text) else {
                    throw DemoDriverError(message: "Step \(step): no tool is named \(text).")
                }
                return .tool(tool)
            }
        case "canvas":
            return .canvas(try point(raw, step: step, name: "canvas"))
        case "curve":
            let values = (raw as? [Any])?.compactMap { ($0 as? NSNumber)?.doubleValue } ?? []
            guard let input = values.first, (1...2).contains(values.count),
                  values.count == (raw as? [Any])?.count, values.allSatisfy({ (0...255).contains($0) })
            else {
                throw DemoDriverError(message: "Step \(step): curve is [input, output] or [input], "
                    + "each 0…255.")
            }
            return .curve(input: input, output: values.count == 2 ? values[1] : nil)
        default:
            throw DemoDriverError(message: "Step \(step): \(key) is not a target kind.")
        }
    }

    /// `[x, y]` as numbers.
    static func point(_ raw: Any?, step: Int, name: String) throws -> CGPoint {
        guard let pair = raw as? [Any], pair.count == 2,
              let x = (pair[0] as? NSNumber)?.doubleValue,
              let y = (pair[1] as? NSNumber)?.doubleValue, x.isFinite, y.isFinite
        else {
            throw DemoDriverError(message: "Step \(step): \(name) is [x, y].")
        }
        return CGPoint(x: x, y: y)
    }

    var label: String {
        switch self {
        case .identifier(let id): return "id \(id)"
        case .button(let title): return "button \(title)"
        case .slider(let label): return "slider \(label)"
        case .tool(let tool): return "tool \(tool.identifier)"
        case .canvas(let point): return "canvas point (\(point.x), \(point.y))"
        case .curve(let input, let output):
            return output.map { "curve point \(input) → \($0)" } ?? "the curve at input \(input)"
        case .eye(let name): return "the eye of layer \(name)"
        case .mask(let name): return "the mask thumbnail of layer \(name)"
        }
    }
}

/// What a `wait {until}` step waits for: work the run cannot time, such as Vision finding a
/// subject or a preview rendering, so the run goes on the moment it is done.
enum DemoCondition {
    /// The document's canvas has a selection: its marching ants show.
    case selection
    /// The target is on screen, as a step would resolve it (a button target: enabled).
    case target(DemoTarget)

    /// `"selection"` or a target object.
    static func parse(_ value: Any?, step: Int) throws -> DemoCondition {
        guard let word = value as? String else {
            return .target(try DemoTarget.parse(value, step: step))
        }
        guard word == "selection" else {
            throw DemoDriverError(message: "Step \(step): until is \"selection\" or a target.")
        }
        return .selection
    }

    var label: String {
        switch self {
        case .selection: return "a selection"
        case .target(let target): return target.label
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
    private static let modifiers: [String: CGEventFlags] = [
        "cmd": .maskCommand, "shift": .maskShift, "opt": .maskAlternate, "ctrl": .maskControl,
    ]

    static func parse(_ text: String, step: Int) throws -> DemoKey {
        let tokens = text.lowercased().split(separator: "+").map(String.init)
        guard let last = tokens.last, !last.isEmpty else {
            throw DemoDriverError(message: "Step \(step): keys is spelled like cmd+shift+z.")
        }
        var flags: CGEventFlags = []
        for token in tokens.dropLast() {
            guard let flag = modifiers[token] else {
                throw DemoDriverError(
                    message: "Step \(step): \(token) is not a modifier (cmd, shift, opt, ctrl).")
            }
            flags.insert(flag)
        }
        guard let code = named[last] ?? code(for: last) else {
            throw DemoDriverError(message: "Step \(step): no key on this layout types \(last).")
        }
        return DemoKey(spelled: tokens.joined(separator: "+"), code: code, flags: flags)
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
            throw DemoDriverError(message: "Step \(step): type takes printable text; no Return, "
                + "tab or control character.")
        }
        for flags in [CGEventFlags(), .maskShift] {
            for code in CGKeyCode(0)..<CGKeyCode(128) {
                guard let cg = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true)
                else { continue }
                cg.flags = flags
                if NSEvent(cgEvent: cg)?.characters == text {
                    return DemoKey(spelled: text, code: code, flags: flags)
                }
            }
        }
        throw DemoDriverError(message: "Step \(step): no key on this layout types \(text).")
    }

    /// The virtual key the CURRENT layout translates to `character` unshifted (the probes'
    /// `canvasKeysCode`): a script names the character, never a US-layout code.
    private static func code(for character: String) -> CGKeyCode? {
        guard character.count == 1, let source = CGEventSource(stateID: .privateState) else {
            return nil
        }
        for code in CGKeyCode(0)..<CGKeyCode(128) {
            guard let cg = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true),
                  let event = NSEvent(cgEvent: cg)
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
        /// The pointer glides to the target and clicks `count` times.
        case click(DemoTarget, count: Int)
        /// The pointer glides to a slider's knob and drags it to `value` over `seconds`. The
        /// target is `{"slider"}` (its row's label) or `{"id"}` (the slider's own identifier).
        case slide(DemoTarget, value: Double, seconds: Double)
        /// The pointer glides to the first canvas point and drags through the rest at an even
        /// speed over `seconds`.
        case stroke([CGPoint], seconds: Double)
        /// The pointer glides to `from`, presses, drags to `to` over `seconds` with an ease in
        /// and out, and releases: a curve point, a handle, anything a drag moves.
        case drag(DemoTarget, to: DemoTarget, seconds: Double)
        /// The pointer glides to a pop-up button and clicks it, and the item with this title
        /// is chosen, as choosing it from the pop-up's menu does. The click is drawn, not
        /// posted, so the menu's own tracking loop never opens (as a `menu` step, DV-7).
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
        /// the log carries the path for the video's caption.
        case menu([String])
        /// Nothing happens for `seconds`.
        case wait(Double)
        /// Nothing happens until the condition holds; the run fails after `timeout` seconds.
        case waitUntil(DemoCondition, timeout: Double)
    }

    let action: Action
    let glide: Double?
    let settle: Double

    /// The step waits for a condition rather than acting: it posts nothing, so it needs no
    /// key window, and a modal progress panel may be up while it waits.
    var waitsForCondition: Bool {
        if case .waitUntil = action { return true }
        return false
    }

    /// How long the step may wait for its target or condition before the run fails.
    var patience: Double {
        if case .waitUntil(_, let timeout) = action { return timeout }
        return 3
    }

    var name: String {
        switch action {
        case .move: return "move"
        case .click: return "click"
        case .slide: return "slide"
        case .stroke: return "stroke"
        case .drag: return "drag"
        case .choose: return "choose"
        case .scroll: return "scroll"
        case .key: return "key"
        case .type: return "type"
        case .menu: return "menu"
        case .wait, .waitUntil: return "wait"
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

    private static func parse(_ value: Any, step: Int) throws -> DemoStep {
        guard let object = value as? [String: Any], let kind = object["action"] as? String else {
            throw DemoDriverError(message: "Step \(step): each step has an action.")
        }
        func number(_ key: String) -> Double? {
            (object[key] as? NSNumber)?.doubleValue ?? (object[key] as? String).flatMap(Double.init)
        }
        func seconds(_ key: String, _ fallback: Double, most: Double = 60) throws -> Double {
            let value = number(key) ?? fallback
            guard value.isFinite, value >= 0, value <= most else {
                throw DemoDriverError(message: "Step \(step): \(key) is 0…\(Int(most)) seconds.")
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
                throw DemoDriverError(message: "Step \(step): count is 1, 2 or 3.")
            }
            action = .click(try DemoTarget.parse(object["target"], step: step), count: count)
        case "slide":
            guard let value = number("value"), value.isFinite else {
                throw DemoDriverError(message: "Step \(step): slide needs a numeric value.")
            }
            let target = try DemoTarget.parse(object["target"], step: step)
            switch target {
            case .slider, .identifier: break
            default:
                throw DemoDriverError(message: "Step \(step): slide's target is {\"slider\": …} "
                    + "or the {\"id\": …} of a slider.")
            }
            action = .slide(target, value: value, seconds: try seconds("seconds", 0.8))
        case "stroke":
            guard let raw = object["points"] as? [Any], raw.count >= 2, raw.count <= 4096 else {
                throw DemoDriverError(message: "Step \(step): points is 2…4096 [x, y] pairs.")
            }
            let points = try raw.map { try DemoTarget.point($0, step: step, name: "a point") }
            action = .stroke(points, seconds: try seconds("seconds", 1.2))
        case "drag":
            action = .drag(try DemoTarget.parse(object["from"], step: step),
                           to: try DemoTarget.parse(object["to"], step: step),
                           seconds: try seconds("seconds", 0.8))
        case "choose":
            guard let item = object["item"] as? String, !item.isEmpty else {
                throw DemoDriverError(message: "Step \(step): choose needs item, a menu item's title.")
            }
            let target = try DemoTarget.parse(object["target"], step: step)
            guard case .identifier = target else {
                throw DemoDriverError(message: "Step \(step): choose's target is {\"id\": …}.")
            }
            action = .choose(target, item: item)
        case "scroll":
            let target = try DemoTarget.parse(object["target"], step: step)
            switch target {
            case .identifier, .button, .slider: break
            default:
                throw DemoDriverError(message: "Step \(step): scroll's target is {\"id\": …}, "
                    + "{\"button\": …} or {\"slider\": …}.")
            }
            action = .scroll(target, seconds: try seconds("seconds", 0.8))
        case "key":
            guard let keys = object["keys"] as? String else {
                throw DemoDriverError(message: "Step \(step): key needs keys, like cmd+z.")
            }
            action = .key(try DemoKey.parse(keys, step: step))
        case "type":
            guard let text = object["text"] as? String, (1...200).contains(text.count) else {
                throw DemoDriverError(message: "Step \(step): type needs text, 1…200 characters.")
            }
            let rate = number("rate") ?? 10
            guard rate.isFinite, (1...40).contains(rate) else {
                throw DemoDriverError(message: "Step \(step): rate is 1…40 characters a second.")
            }
            action = .type(try text.map { try DemoKey.typing($0, step: step) }, rate: rate)
        case "menu":
            guard let path = object["path"] as? [String], path.count >= 2 else {
                throw DemoDriverError(
                    message: "Step \(step): path is the menu's titles, like [\"Edit\", \"Undo\"].")
            }
            action = .menu(path)
        case "wait":
            if let until = object["until"] {
                // Up to 300 s: a cloud provider's three pictures can take a minute or more.
                action = .waitUntil(try DemoCondition.parse(until, step: step),
                                    timeout: try seconds("timeout", 20, most: 300))
            } else {
                action = .wait(try seconds("seconds", 1))
            }
        default:
            throw DemoDriverError(message: "Step \(step): \(kind) is not an action (move, click, "
                + "slide, stroke, drag, choose, scroll, key, type, menu, wait).")
        }
        let glide = try number("glide").map { _ in try seconds("glide", 0) }
        return DemoStep(action: action, glide: glide, settle: try seconds("settle", 0.3))
    }
}
