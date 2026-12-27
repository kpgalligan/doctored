import AppKit
import Darwin

// File ▸ Automate ▸ Batch…'s setup card (`BatchWindowController`): its fit and Format column,
// its memory of the last run (`.last-batch` in the actions folder, seeded here as raw JSON
// bytes so the cases need no product API for it), and the per-file job panels a run keeps
// hidden. Each case saves its own empty action, removes `.last-batch` at its start and end, and
// removes every file it made. A held worker queue is a gated spin block capped at 10 s, and
// every gate is opened on the way out.

/// The Batch window's remembered run, in the actions folder (`DR_ACTIONS_DIR`).
private let batchMemoryFile = ActionLibrary.directory.appendingPathComponent(".last-batch")

/// Writes a remembered run: flat copy unless `preset` names one.
private func batchSeed(input: URL?, output: URL?, format: String, quality: Int = 90,
                       embed: Bool = true, strip: Bool = false, template: String = "{name}",
                       preset: String? = nil) throws {
    var object: [String: Any] = [
        "schema_version": 1, "format": format, "jpeg_quality": quality,
        "embed_profile": embed, "strip_metadata": strip, "name_template": template,
    ]
    if let input { object["input_folder"] = input.path }
    if let output { object["output_folder"] = output.path }
    if let preset { object["preset"] = preset }
    try FileManager.default.createDirectory(at: ActionLibrary.directory,
                                            withIntermediateDirectories: true)
    try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
        .write(to: batchMemoryFile)
}

private func batchForget() {
    try? FileManager.default.removeItem(at: batchMemoryFile)
}

/// `<DR_JOBS_PROBE_DIR>/<name>/in` holding `images` 8 x 8 PNGs, and an empty `out` beside it.
private func batchFolders(_ name: String, images: Int) throws
    -> (root: URL, input: URL, output: URL)
{
    let root = directory.appendingPathComponent(name, isDirectory: true)
    try? FileManager.default.removeItem(at: root)
    let input = root.appendingPathComponent("in", isDirectory: true)
    let output = root.appendingPathComponent("out", isDirectory: true)
    try FileManager.default.createDirectory(at: input, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
    for index in 0..<images {
        var rgba = [UInt8](repeating: 255, count: 8 * 8 * 4)
        for pixel in 0..<64 { rgba[pixel * 4] = UInt8(40 + index * 60) }
        try uiWritePNG(rgba, width: 8, height: 8,
                       to: input.appendingPathComponent("tile\(index + 1).png"))
    }
    return (root, input, output)
}

/// The visible files in `folder`, sorted.
private func batchListing(_ folder: URL) -> [String] {
    ((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
        .filter { !$0.hasPrefix(".") }.sorted()
}

/// Holds the serial worker queue until the gate opens, or for 10 s at most.
private func batchHold() -> ProbeGate {
    let gate = ProbeGate()
    let deadline = Date().addingTimeInterval(10)
    BackgroundWork.queue.async { while !gate.isOpen && Date() < deadline { usleep(1000) } }
    return gate
}

/// The card's button whose action is `selector`.
private func batchButton(_ card: NSView, _ selector: String) -> NSButton? {
    buttons(card).first { $0.action.map(NSStringFromSelector) == selector }
}

private func batchPress(_ card: NSView, _ selector: String, _ tag: String) throws {
    guard let button = batchButton(card, selector) else {
        throw ProbeFailure(description: "\(tag) the Batch window has no \(selector) button")
    }
    try uiSend(button, "\(tag) \(selector)")
}

/// The one shown text field under `card` reading `text`.
private func batchLabel(_ card: NSView, _ text: String, _ tag: String) throws -> NSTextField {
    let found = uiViews(card, as: NSTextField.self).filter {
        $0.stringValue == text && !$0.isHiddenOrHasHiddenAncestor
    }
    guard found.count == 1 else {
        throw ProbeFailure(description: "\(tag) \(found.count) shown labels read \"\(text)\"")
    }
    return found[0]
}

/// `view`'s alignment rect (the edges layout lines up) in `card`'s coordinates.
private func batchEdges(_ view: NSView, in card: NSView) -> NSRect {
    let alignment = view.alignmentRect(forFrame: view.frame)
    return view.superview?.convert(alignment, to: card) ?? alignment
}

private func batchName(_ control: NSControl) -> String {
    let text = (control as? NSButton)?.title ?? (control as? NSTextField)?.stringValue ?? ""
    return "\(type(of: control)) \"\(text)\" \(control.accessibilityIdentifier())"
}

/// "batch card fit": the setup card with no memory and no presets.
func verifyBatchCardFit() throws {
    let tag = "[batch card fit]"
    batchForget()
    defer { batchForget() }
    let presets = (try? ExportPresetLibrary.entries()) ?? []
    try require(presets.isEmpty,
                "\(tag) the case starts with no export presets: \(presets.map(\.name))")
    let saved = try ActionLibrary.save(Action(name: "Batch card probe", steps: []))
    defer { try? FileManager.default.removeItem(at: saved) }
    var height: CGFloat = 0
    try ModalSteps(title: "Batch", steps: [
        ("the setup card; Cancel", { window in
            guard let card = window.contentView else { return false }
            card.layoutSubtreeIfNeeded()
            height = window.frame.height
            try require(height <= 720, "\(tag) the Batch window stands \(height) pt, over 720")
            let policy = try uiControl(card, id: "batch.policy", as: NSView.self)
            try require(policy.isHidden, "\(tag) the Metadata policy row shows for a flat copy")
            // Alignment rects, the edges layout places: a label's frame reaches 2 pt past
            // its text on each side.
            for control in uiViews(card, as: NSControl.self)
            where !control.isHiddenOrHasHiddenAncestor {
                let frame = batchEdges(control, in: card)
                try require(frame.minX >= 21.5 && frame.maxX <= 458.5,
                            "\(tag) \(batchName(control)) spans x \(frame.minX)–\(frame.maxX), "
                            + "outside the card's 22–458")
            }
            let action = try batchLabel(card, "Action:", tag)
            let format = try batchLabel(card, "Format:", tag)
            let actionEnd = batchEdges(action, in: card).maxX
            let formatEnd = batchEdges(format, in: card).maxX
            try require(abs(formatEnd - actionEnd) <= 0.5,
                        "\(tag) \"Format:\" ends at x \(formatEnd), \"Action:\" at \(actionEnd)")
            guard let row = action.superview,
                  let actionPopUp = uiViews(row, as: NSPopUpButton.self).first else {
                throw ProbeFailure(description: "\(tag) the Action row has no pop-up")
            }
            let column = batchEdges(actionPopUp, in: card).minX
            let formatPopUp = try uiControl(card, id: "export-options.format",
                                            as: NSPopUpButton.self)
            let quality = try uiControl(card, id: "export-options.quality", as: NSSlider.self)
            let column1: [(String, NSView)] = [("the Format pop-up", formatPopUp),
                                               ("the Quality slider", quality)]
            for (name, view) in column1 {
                let start = batchEdges(view, in: card).minX
                try require(abs(start - column) <= 0.5,
                            "\(tag) \(name) starts at x \(start), the Action pop-up at \(column)")
            }
            let deliver = try uiControl(card, id: "batch.deliverWith", as: NSPopUpButton.self)
            try require(deliver.intrinsicContentSize.width <= deliver.frame.width + 0.5,
                        "\(tag) Deliver with wants \(deliver.intrinsicContentSize.width) pt "
                        + "and has \(deliver.frame.width)")
            let nameAs = try uiControl(card, id: "batch.nameAs", as: NSTextField.self)
            let onError = try uiControl(card, id: "batch.onError", as: NSButton.self)
            let tipped: [(String, NSControl)] = [("Deliver with", deliver), ("Name as", nameAs),
                                                 ("On error", onError)]
            for (name, control) in tipped {
                try require(!(control.toolTip ?? "").isEmpty, "\(tag) \(name) carries no tooltip")
            }
            try batchPress(card, "cancelClicked:", tag)
            return true
        }),
    ]).run { BatchWindowController.present() }
    print("PASS: batch card fit — the setup card stands " + String(format: "%.0f", height)
        + " pt with RAW develop collapsed, inside 720; the policy row is hidden for a flat copy, "
        + "every control lies within x 22–458, Format and its pop-up and Quality slider sit on "
        + "the Action row's columns, Deliver with fits its pop-up, and Deliver with, Name as "
        + "and On error carry their rules as tooltips")
}

/// "batch remembers settings": the last run's folders and settings on every opening.
func verifyBatchRemembersSettings() throws {
    let tag = "[batch remembers settings]"
    batchForget()
    defer { batchForget() }
    let saved = try ActionLibrary.save(Action(name: "Batch memory probe", steps: []))
    defer { try? FileManager.default.removeItem(at: saved) }
    let folders = try batchFolders("batch-remembers", images: 1)
    defer { try? FileManager.default.removeItem(at: folders.root) }

    // (1) A seeded memory opens restored; TIFF, Run and Done record the run.
    try batchSeed(input: folders.input, output: folders.output, format: "jpg", quality: 70,
                  embed: false, strip: true, template: "{name}-copy")
    try ModalSteps(title: "Batch", steps: [
        ("the restored card; TIFF; Run", { window in
            guard let card = window.contentView else { return false }
            let input = try uiControl(card, id: "batch.inputPath", as: NSTextField.self)
            try require(input.stringValue == folders.input.path + " — 1 image",
                        "\(tag) (1) input reads \"\(input.stringValue)\"")
            let output = try uiControl(card, id: "batch.outputPath", as: NSTextField.self)
            try require(output.stringValue == folders.output.path,
                        "\(tag) (1) output reads \"\(output.stringValue)\"")
            let format = try uiControl(card, id: "export-options.format", as: NSPopUpButton.self)
            try require(format.titleOfSelectedItem == ExportFormat.jpeg.displayName,
                        "\(tag) (1) format is \(format.titleOfSelectedItem ?? "none")")
            let quality = try uiControl(card, id: "export-options.quality", as: NSSlider.self)
            try require(quality.integerValue == 70, "\(tag) (1) quality is \(quality.integerValue)")
            let embed = try uiControl(card, id: "export-options.embedProfile", as: NSButton.self)
            let strip = try uiControl(card, id: "export-options.stripMetadata", as: NSButton.self)
            try require(embed.state == .off && strip.state == .on,
                        "\(tag) (1) embed \(embed.state.rawValue), strip \(strip.state.rawValue)")
            let name = try uiControl(card, id: "batch.nameAs", as: NSTextField.self)
            try require(name.stringValue == "{name}-copy",
                        "\(tag) (1) Name as reads \"\(name.stringValue)\"")
            let deliver = try uiControl(card, id: "batch.deliverWith", as: NSPopUpButton.self)
            try require(deliver.indexOfSelectedItem == 0
                        && deliver.titleOfSelectedItem == "Flat copy",
                        "\(tag) (1) Deliver with is \(deliver.titleOfSelectedItem ?? "none")")
            guard let tiff = ExportFormat.flatSaveCases.firstIndex(of: .tiff) else {
                throw ProbeFailure(description: "\(tag) TIFF is not a flat-save format")
            }
            format.selectItem(at: tiff)
            try uiSend(format, "\(tag) (1) TIFF")
            try batchPress(card, "runClicked:", tag)
            return true
        }),
        ("Done", { window in
            guard let card = window.contentView, let done = batchButton(card, "doneClicked:"),
                  !done.isHidden else { return false }
            try uiSend(done, "\(tag) (1) Done")
            return true
        }),
    ]).run { BatchWindowController.present() }

    // (2) The run was recorded: TIFF comes back, and the copy was written.
    try ModalSteps(title: "Batch", steps: [
        ("TIFF restored; Cancel", { window in
            guard let card = window.contentView else { return false }
            let format = try uiControl(card, id: "export-options.format", as: NSPopUpButton.self)
            try require(format.titleOfSelectedItem == ExportFormat.tiff.displayName,
                        "\(tag) (2) format is \(format.titleOfSelectedItem ?? "none")")
            try require(batchListing(folders.output) == ["tile1-copy.tiff"],
                        "\(tag) (2) out/ holds \(batchListing(folders.output))")
            try batchPress(card, "cancelClicked:", tag)
            return true
        }),
    ]).run { BatchWindowController.present() }

    // (3) A remembered preset is chosen again, its policy row shown, still inside 720 pt.
    let presetName = "Batch memory probe \(UUID().uuidString.prefix(8))"
    let document = try fixture(width: 16, height: 16)
    let settings = ExportSettings.defaults(for: document)
    document.close()
    try ExportPresetLibrary.save(ExportPreset(name: presetName, settings: settings,
                                              destination: folders.output.path, pattern: "{name}"))
    defer { try? ExportPresetLibrary.delete(name: presetName) }
    try batchSeed(input: folders.input, output: folders.output, format: "tiff", preset: presetName)
    var presetHeight: CGFloat = 0
    try ModalSteps(title: "Batch", steps: [
        ("the preset restored; Cancel", { window in
            guard let card = window.contentView else { return false }
            let deliver = try uiControl(card, id: "batch.deliverWith", as: NSPopUpButton.self)
            try require(deliver.titleOfSelectedItem == presetName,
                        "\(tag) (3) Deliver with is \(deliver.titleOfSelectedItem ?? "none")")
            let policy = try uiControl(card, id: "batch.policy", as: NSView.self)
            try require(!policy.isHidden, "\(tag) (3) the Metadata policy row is hidden")
            card.layoutSubtreeIfNeeded()
            presetHeight = window.frame.height
            try require(presetHeight <= 720,
                        "\(tag) (3) the window stands \(presetHeight) pt with a preset, over 720")
            try batchPress(card, "cancelClicked:", tag)
            return true
        }),
    ]).run { BatchWindowController.present() }

    // (4) A deleted preset falls back to Flat copy, a deleted folder to "None chosen".
    try ExportPresetLibrary.delete(name: presetName)
    try FileManager.default.removeItem(at: folders.input)
    try ModalSteps(title: "Batch", steps: [
        ("the fallbacks; Cancel", { window in
            guard let card = window.contentView else { return false }
            let deliver = try uiControl(card, id: "batch.deliverWith", as: NSPopUpButton.self)
            try require(deliver.indexOfSelectedItem == 0,
                        "\(tag) (4) Deliver with is \(deliver.titleOfSelectedItem ?? "none")")
            let input = try uiControl(card, id: "batch.inputPath", as: NSTextField.self)
            try require(input.stringValue == "None chosen",
                        "\(tag) (4) input reads \"\(input.stringValue)\"")
            let output = try uiControl(card, id: "batch.outputPath", as: NSTextField.self)
            try require(output.stringValue == folders.output.path,
                        "\(tag) (4) output reads \"\(output.stringValue)\"")
            try batchPress(card, "cancelClicked:", tag)
            return true
        }),
    ]).run { BatchWindowController.present() }
    print("PASS: batch remembers settings — a remembered run reopens with its folders, JPEG at "
        + "70, embed off, strip on and \"{name}-copy\"; Run records TIFF and writes "
        + "tile1-copy.tiff; a remembered preset is chosen with its policy row shown at "
        + String(format: "%.0f", presetHeight) + " pt; a deleted preset and input folder fall "
        + "back to Flat copy and \"None chosen\"")
}

/// "batch hides job panels": a `run_batch` file's waits show no panel, the person's own
/// wait between files does, and Esc during a file's wait cancels nothing.
func verifyBatchHidesJobPanels() throws {
    let tag = "[batch hides job panels]"
    let ownTitle = "Batch probe own wait"
    batchForget()
    defer { batchForget() }
    let actionName = "Batch panels probe"
    let saved = try ActionLibrary.save(Action(name: actionName, steps: []))
    defer { try? FileManager.default.removeItem(at: saved) }
    let folders = try batchFolders("batch-panels", images: 1)
    defer { try? FileManager.default.removeItem(at: folders.root) }

    var gates = [batchHold()]
    defer { gates.forEach { $0.open() } }
    var released: Set<String> = []
    var exportCountdown = 0
    var exportingTicks = 0
    var ownShownTicks = 0
    var batchShown: [String] = []
    let sampler = Timer(timeInterval: 0.002, repeats: true) { _ in
        guard BackgroundWork.isWaiting, let window = NSApp.modalWindow,
              let current = gates.last else { return }
        let title = window.title
        if title == ownTitle {
            if window.isVisible && window.alphaValue == 1 { ownShownTicks += 1 }
        } else if window.isVisible && window.alphaValue > 0 {
            batchShown.append(title)
        }
        if title == "Exporting Copy" { exportingTicks += 1 }
        if exportCountdown > 0 {
            exportCountdown -= 1
            if exportCountdown == 0 { current.open() }
        }
        guard !released.contains(title) else { return }
        released.insert(title)
        if title == "Exporting Copy" {
            // escape.swift's case (a): Esc addressed to no window.
            if let escape = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: 0, context: nil,
                characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}", isARepeat: false,
                keyCode: 53) {
                NSApp.postEvent(escape, atStart: false)
            }
            exportCountdown = 3
        } else {
            gates.append(batchHold())
            current.open()
        }
    }
    RunLoop.main.add(sampler, forMode: .common)
    RunLoop.main.add(sampler, forMode: .modalPanel)
    defer { sampler.invalidate() }

    let started = try uiExecute("run_batch", [
        "name": actionName, "input": folders.input.path, "output": folders.output.path,
    ])
    try require(!started.isError, "\(tag) run_batch: \(started.text)")
    guard let run = BatchRun.active else {
        throw ProbeFailure(description: "\(tag) run_batch left no batch running")
    }
    var ownError: Error?
    run.onProgress = { number, _, _ in
        guard number == 1 else { return }
        do {
            let task = try WorkerTask<Int> { 1 }
            _ = try BackgroundWork.wait(task, title: ownTitle, control: nil)
        } catch {
            ownError = error
        }
    }
    var report: [String: Any] = [:]
    try pumpUntil({
        guard let status = try? uiExecute("batch_status", [:]), !status.isError,
              status.result["running"] as? Bool == false else { return false }
        report = status.result["report"] as? [String: Any] ?? [:]
        return true
    }, seconds: 60)
    if let ownError { throw ProbeFailure(description: "\(tag) the probe's own wait: \(ownError)") }
    try require(exportingTicks > 0,
                "\(tag) no tick sampled the Exporting Copy wait (waits seen: \(released.sorted()))")
    try require(batchShown.isEmpty,
                "\(tag) \(batchShown.count) ticks saw a batch file's wait panel shown: "
                + "\(Set(batchShown).sorted())")
    try require(ownShownTicks > 0, "\(tag) the probe's own wait between files showed no panel")
    try require(report["written"] as? Int == 1 && report["failed"] as? Int == 0,
                "\(tag) the report: \(report["summary"] ?? report)")
    print("PASS: batch hides job panels — \(released.count) waits held ("
        + released.sorted().joined(separator: ", ") + "); no batch file's wait showed its panel "
        + "in \(exportingTicks) Exporting Copy ticks, Esc there cancelled nothing (1 written, "
        + "0 failed), and the probe's own wait between files showed its panel for "
        + "\(ownShownTicks) ticks")
}

/// "outside call during a step": while an action played without a batch waits on the worker
/// inside its step, an outside `new_layer` is refused, `resource_usage` and `batch_status` reach
/// their handlers, and the step itself still lands.
func verifyOutsideCallDuringStep() throws {
    let tag = "[outside call during a step]"
    let played = try fixture()
    defer { played.close() }
    let other = try fixture(width: 64, height: 48)
    defer { other.close() }
    let otherID = AgentServer.shared.documentID(for: other)
    let blur = ActionStep(tool: "apply_filter", arguments: ["filter": "blur", "sigma": 12.0], note: nil)

    var refused = 0
    var problems: Set<String> = []
    var calling = false
    let caller = Timer(timeInterval: 0.002, repeats: true) { _ in
        guard !calling, ActionPlayer.isPlaying, BackgroundWork.isWaiting else { return }
        calling = true
        defer { calling = false }
        do {
            let edit = try uiExecute("new_layer", ["document_id": otherID])
            if edit.isError && edit.text.contains("An action is playing") {
                refused += 1
            } else {
                problems.insert("new_layer answered: \(edit.text.prefix(120))")
            }
            let usage = try uiExecute("resource_usage", [:])
            if usage.isError { problems.insert("resource_usage refused: \(usage.text)") }
            // No batch has to be running: its own answer, never the replay's refusal.
            let batch = try uiExecute("batch_status", [:])
            if batch.text.contains("cannot run until") {
                problems.insert("batch_status refused: \(batch.text)")
            }
        } catch { problems.insert("\(error)") }
    }
    RunLoop.main.add(caller, forMode: .common)
    RunLoop.main.add(caller, forMode: .modalPanel)
    defer { caller.invalidate() }

    let before = played.doc
    let report = ActionPlayer.run(Action(name: "Outside call probe", steps: [blur, blur]), on: played)
    try require(report.ok && report.stepsRun == 2 && played.doc !== before,
                "\(tag) both steps land: \(report.failures.map(\.reason))")
    try require(problems.isEmpty, "\(tag) \(problems.sorted().joined(separator: "; "))")
    try require(refused > 0, "\(tag) no outside call landed inside a step's wait")
    try require(other.doc?.layerCount == 1, "\(tag) the other document gained a layer")
    let after = try uiExecute("new_layer", ["document_id": otherID])
    try require(!after.isError && other.doc?.layerCount == 2,
                "\(tag) new_layer runs once the action ends: \(after.text)")
    print("PASS: outside call during a step — \(refused) new_layer calls inside a played action's "
        + "worker waits are refused while resource_usage and batch_status answer; both steps land "
        + "and the call runs afterwards")
}
