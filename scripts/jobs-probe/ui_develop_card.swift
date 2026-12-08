import AppKit

// The Develop RAW card's size, Temperature track, control order, kept preview
// frame and Local Masks fixes, through its own controls, on the `develop.dng`
// fixture `raw_fixtures.py` writes. The shared helpers (`developOpen`,
// `developStep`, …) are `ui_develop.swift`'s.

/// A press, one drag event and a release on the Develop canvas's gesture view,
/// at fractions of the displayed picture. Master copy: `lensDevelopDrag` in
/// `ui_develop_lens.swift`.
private func developDrag(_ controller: RawDevelopWindowController,
                         from: CGPoint, to: CGPoint) throws {
    guard let gesture = controller.localGesture, let window = gesture.window,
          let rect = gesture.mapping()?.rect else {
        throw ProbeFailure(description: "the Develop canvas shows no picture to drag on")
    }
    try require(gesture.enabled, "the source gesture is enabled for the displayed frame")
    func event(_ type: NSEvent.EventType, _ fraction: CGPoint) throws -> NSEvent {
        let point = CGPoint(x: rect.minX + fraction.x * rect.width,
                            y: rect.minY + fraction.y * rect.height)
        guard let event = NSEvent.mouseEvent(
            with: type, location: gesture.convert(point, to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, eventNumber: 1, clickCount: 1, pressure: 1) else {
            throw ProbeFailure(description: "could not create the drag")
        }
        return event
    }
    gesture.mouseDown(with: try event(.leftMouseDown, from))
    gesture.mouseDragged(with: try event(.leftMouseDragged, to))
    gesture.mouseUp(with: try event(.leftMouseUp, to))
}

/// The card row whose label (its first arranged subview) reads `text`: the one
/// shown, or with `shown` false the one whatever its visibility.
private func developLabelledRow(_ root: NSView, _ text: String,
                                shown: Bool = true) throws -> CardControlRow {
    let rows = uiViews(root, as: CardControlRow.self).filter {
        (!shown || !$0.isHiddenOrHasHiddenAncestor)
            && ($0.arrangedSubviews.first as? NSTextField)?.stringValue == text
    }
    guard rows.count == 1 else {
        throw ProbeFailure(description: "\(rows.count) card rows are labelled \"\(text)\"")
    }
    return rows[0]
}

/// How far along its track a slider's knob sits, 0 at the left end.
private func developFraction(_ slider: NSSlider) -> Double {
    (slider.doubleValue - slider.minValue) / (slider.maxValue - slider.minValue)
}

/// Where `kelvin` sits on a 2000…50000 K track that moves in even mired
/// (10⁶ / K) steps: 500 mired at the left end, 20 at the right, 480 between.
private func developMiredFraction(_ kelvin: Double) -> Double {
    (500 - 1e6 / kelvin) / 480
}

/// The Develop card's window frame and its preview panel's frame, laid out.
private func developCardFrames(_ develop: RawDevelopWindowController,
                               _ tag: String) throws -> (window: NSRect, panel: NSRect) {
    guard let window = develop.modal?.window, let panel = develop.workflowPanel else {
        throw ProbeFailure(description: "\(tag) the card has no window or no preview panel")
    }
    window.contentView?.layoutSubtreeIfNeeded()
    return (window.frame, panel.frame)
}

/// Gives the document's editor window `size`, off screen as `developDocument` places it.
private func developEditorSize(_ document: ImageDocument, _ size: NSSize,
                               _ tag: String) throws {
    guard let window = document.windowControllers.first?.window else {
        throw ProbeFailure(description: "\(tag) the document has no editor window")
    }
    window.setFrame(NSRect(origin: NSPoint(x: -10000, y: -10000), size: size), display: false)
    try require(window.frame.size == size,
                "\(tag) the editor window takes \(size): \(window.frame.size)")
}

/// The import card's inputs for `develop.dng`, as `verifyDevelopOutputSpace` builds them.
private func developImportInputs(_ tag: String)
    throws -> (probe: RawProbe, descriptor: RawSourceDescriptor, snapshot: RawSourceSnapshot) {
    let url = try developFixture("develop.dng")
    let snapshot = try RawSourceSnapshot.capture(url, maximumBytes: 256 * 1024 * 1024)
    let descriptor = try RetainedRawDecoder.capture(
        url: snapshot.url, filename: url.lastPathComponent, sha256: snapshot.sha256)
    guard let probe = RawImage.inspect(url: snapshot.url) else {
        throw ProbeFailure(description: "\(tag) develop.dng is not a camera file the app reads")
    }
    return (probe, descriptor, snapshot)
}

/// "develop card fit": the redevelop card over a 1280 x 720 and an 800 x 600
/// editor window, and the import card with no window.
func verifyDevelopCardFit() throws {
    let tag = "[develop card fit]"
    guard let screen = NSScreen.main else {
        throw ProbeFailure(description: "\(tag) there is no main screen")
    }
    let visible = screen.visibleFrame.height
    try require(visible > 740, "\(tag) the main screen's visible height is \(visible) pt: at 740 "
        + "or less a card sized from the screen alone also fits a 720 pt window, so this case "
        + "cannot tell a pass from a fail")
    let source = try developOpen(try developFixture("develop.dng"))
    var wide = NSRect.zero
    var widePanel = NSRect.zero
    var narrow = NSRect.zero
    var narrowPanel = NSRect.zero
    var toolbarWidth: CGFloat = 0
    var imported = NSRect.zero

    do {
        let document = try developDocument(source)
        defer { document.close() }
        try developEditorSize(document, NSSize(width: 1280, height: 720), tag)
        let controller = try editor(document)
        try developRun([
            developStep("the card over a 1280 x 720 editor window") { develop, card in
                (wide, widePanel) = try developCardFrames(develop, tag)
                try require(wide.height <= 720 && wide.width <= 1280,
                            "\(tag) the card fits a 1280 x 720 editor window: \(wide.size)")
                try require(widePanel.height >= 480,
                            "\(tag) the preview keeps at least 480 pt: \(widePanel.height)")
                try developCancel(card)
            },
        ]) { controller.redevelopRaw(nil) }
    }

    do {
        let document = try developDocument(source)
        defer { document.close() }
        try developEditorSize(document, NSSize(width: 800, height: 600), tag)
        let controller = try editor(document)
        try developRun([
            developStep("the card over an 800 x 600 editor window") { develop, card in
                (narrow, narrowPanel) = try developCardFrames(develop, tag)
                try require(narrow.width == wide.width,
                            "\(tag) the editor window does not narrow the card: \(narrow.width) "
                            + "beside \(wide.width)")
                try require(narrowPanel.height >= 400,
                            "\(tag) the preview keeps its 400 pt floor: \(narrowPanel.height)")
                try developLocalTab(card)
            },
            developStep("the preview toolbar on the Local Masks tab") { develop, card in
                let zoom = try uiControl(card, id: "raw-develop-zoom", as: NSSegmentedControl.self)
                guard let toolbar = zoom.superview, let panel = develop.workflowPanel else {
                    throw ProbeFailure(description: "\(tag) the zoom control has no toolbar")
                }
                card.layoutSubtreeIfNeeded()
                toolbarWidth = toolbar.fittingSize.width
                try require(toolbarWidth <= panel.frame.width && toolbarWidth <= 520,
                            "\(tag) the toolbar (\(toolbarWidth) pt) fits the panel "
                            + "(\(panel.frame.width) pt) and the narrowest screen's 520 pt")
                try developCancel(card)
            },
        ]) { controller.redevelopRaw(nil) }
    }

    let inputs = try developImportInputs(tag)
    try developRun([
        developStep("the import card with no window") { develop, card in
            imported = try developCardFrames(develop, tag).window
            try require(imported.height <= visible,
                        "\(tag) the import card fits the screen's \(visible) pt: \(imported.size)")
            try developCancel(card)
        },
    ]) {
        _ = RawDevelopWindowController.runImport(inputs.probe, descriptor: inputs.descriptor,
                                                 snapshot: inputs.snapshot)
    }
    print("PASS: develop card fit — over a 1280 x 720 editor window the redevelop card is "
        + "\(Int(wide.width)) x \(Int(wide.height)) pt with a \(Int(widePanel.height)) pt preview; "
        + "over 800 x 600 it keeps its \(Int(narrow.width)) pt width with a "
        + "\(Int(narrowPanel.height)) pt preview and a \(Int(toolbarWidth)) pt toolbar on the "
        + "Local Masks tab; with no window the import card is \(Int(imported.height)) pt on a "
        + "\(Int(visible)) pt screen")
}

/// "develop temperature scale": the import card's Temperature row and the
/// Local Masks node's, on the mired track.
func verifyDevelopTemperatureScale() throws {
    let tag = "[develop temperature scale]"
    try require(RawDevelopRange.temperature == 2000...50000,
                "\(tag) the oracle's range is the schema's: \(RawDevelopRange.temperature)")
    let inputs = try developImportInputs(tag)
    var seeded = 0.0
    var middle = 0.0
    try developRun([
        developStep("White balance Custom") { _, card in
            try developChoose(card, "raw-develop-white-balance", 1)
        },
        developStep("the mired track; the middle; three round trips") { develop, card in
            let row = try developLabelledRow(card, "Temperature:")
            guard let slider = row.slider else {
                throw ProbeFailure(description: "\(tag) the Temperature row has no slider")
            }
            seeded = develop.values.temperature
            let fraction = developFraction(slider)
            try require(abs(fraction - developMiredFraction(seeded)) < 1e-9,
                        "\(tag) \(seeded) K sits at \(fraction) of the track, not at its mired "
                        + "\(developMiredFraction(seeded))")
            slider.doubleValue = slider.minValue + 0.5 * (slider.maxValue - slider.minValue)
            try uiSend(slider, "\(tag) Temperature at the middle")
            middle = develop.values.temperature
            try require(abs(middle - 1e6 / 260) < 1e-6,
                        "\(tag) the track's middle is 260 mired, \(1e6 / 260) K: \(middle)")
            for kelvin in [2000.0, 5000, 50000] {
                row.setValue(kelvin)
                try uiSend(slider, "\(tag) Temperature at \(kelvin) K")
                try require(develop.values.temperature == kelvin,
                            "\(tag) \(kelvin) K set and sent unmoved comes back exactly: "
                            + "\(develop.values.temperature)")
            }
            try developCancel(card)
        },
    ]) {
        _ = RawDevelopWindowController.runImport(inputs.probe, descriptor: inputs.descriptor,
                                                 snapshot: inputs.snapshot)
    }

    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    var node = 0.0
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Empty") { _, card in try developPress(card, "raw-local-new-empty") },
        developStep("Custom white balance") { develop, card in
            try require(develop.localSession?.state.nodes.count == 1,
                        "\(tag) New Empty made one local")
            try developChoose(card, "raw-local-white-balance", 2)
        },
        developStep("the node's mired track") { develop, card in
            guard let kelvin = develop.localSession?.state.nodes.first?.temperature,
                  let slider = try developRow(card, "raw-local-temperature").slider else {
                throw ProbeFailure(description: "\(tag) the local holds no custom temperature")
            }
            node = kelvin
            let fraction = developFraction(slider)
            try require(abs(fraction - developMiredFraction(kelvin)) < 1e-9,
                        "\(tag) the node's \(kelvin) K sits at \(fraction) of the track, not at "
                        + "its mired \(developMiredFraction(kelvin))")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    print("PASS: develop temperature scale — the import card's Temperature slider holds "
        + String(format: "%.1f", seeded) + " K at its mired place on the 2000-50000 K track, its "
        + "middle develops " + String(format: "%.4f", middle) + " K (260 mired), and 2000, 5000 "
        + "and 50000 K set and sent unmoved come back exactly; the Local Masks node's Temperature "
        + "holds " + String(format: "%.1f", node) + " K at its mired place too")
}

/// "batch raw temperature scale": Batch's RAW Temperature row, at its seed.
func verifyBatchRawTemperatureScale() throws {
    let tag = "[batch raw temperature scale]"
    let saved = try ActionLibrary.save(Action(name: "Develop card probe", steps: []))
    defer { try? FileManager.default.removeItem(at: saved) }
    var fraction = 0.0
    try ModalSteps(title: "Batch", steps: [
        ("the Temperature row; Cancel", { window in
            guard let card = window.contentView else { return false }
            guard let slider = try developLabelledRow(card, "Temperature:", shown: false).slider
            else { throw ProbeFailure(description: "\(tag) the Temperature row has no slider") }
            fraction = developFraction(slider)
            try require(abs(fraction - developMiredFraction(5500)) < 1e-9,
                        "\(tag) the seeded 5500 K sits at \(fraction) of the track, not at its "
                        + "mired \(developMiredFraction(5500))")
            guard let cancel = buttons(card).first(where: {
                $0.action.map(NSStringFromSelector) == "cancelClicked:"
            }) else { throw ProbeFailure(description: "\(tag) the Batch window has no Cancel") }
            try uiSend(cancel, "\(tag) Cancel")
            return true
        }),
    ]).run { BatchWindowController.present() }
    print("PASS: batch raw temperature scale — Batch's RAW Temperature row holds its seeded "
        + "5500 K at " + String(format: "%.4f", fraction) + " of the track, its mired place")
}

/// "develop control order": Exposure above the camera and lens block, in view at open.
func verifyDevelopControlOrder() throws {
    let tag = "[develop control order]"
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    var exposure = NSRect.zero
    var baseline = NSRect.zero
    try developRun([
        developStep("the controls at open") { develop, card in
            guard let controls = develop.controlsScroll?.documentView else {
                throw ProbeFailure(description: "\(tag) the card has no controls scroll")
            }
            card.layoutSubtreeIfNeeded()
            try require(controls.isFlipped, "\(tag) the controls document counts down from its top")
            let row = try developLabelledRow(card, "Exposure:")
            let calibration = try developRow(card, "raw-develop-baseline")
            exposure = row.convert(row.bounds, to: controls)
            baseline = calibration.convert(calibration.bounds, to: controls)
            try require(exposure.minY < baseline.minY,
                        "\(tag) Exposure (at \(exposure.minY)) comes before Camera EV "
                        + "(at \(baseline.minY))")
            try require(controls.visibleRect.insetBy(dx: -1, dy: -1).contains(exposure),
                        "\(tag) Exposure \(exposure) shows at open in \(controls.visibleRect)")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    print("PASS: develop control order — at open the redevelop card shows Exposure "
        + "\(Int(exposure.minY)) pt down its controls, above Camera EV at \(Int(baseline.minY)) pt")
}

/// The two steps of "develop preview keeps frame": a slide keeps the last frame
/// up, dimmed, until the next lands; a plain not-ready status clears it.
private func developKeepsFrameSteps(_ tag: String) -> [ModalSteps.Step] {
    var shown: CGImage?
    return [
        developStep("slide Exposure") { develop, card in
            guard let panel = develop.workflowPanel,
                  let slider = try developLabelledRow(card, "Exposure:").slider else {
                throw ProbeFailure(description: "\(tag) the card has no Exposure slider")
            }
            shown = panel.canvas.preview?.afterDisplay
            try require(shown != nil, "\(tag) the ready card shows a frame")
            slider.doubleValue = slider.doubleValue < 1 ? slider.doubleValue + 0.5
                : slider.doubleValue - 0.5
            try uiSend(slider, "\(tag) Exposure")
            try require(!develop.previewIsReady && develop.applyButton?.isEnabled == false,
                        "\(tag) the slide starts a development with Apply disabled")
            try require(panel.canvas.preview != nil,
                        "\(tag) the last frame stays up while the new one develops")
            try require(panel.canvas.alphaValue < 1,
                        "\(tag) the kept frame is dimmed: alpha \(panel.canvas.alphaValue)")
        },
        developStep("the new frame; a not-ready status") { develop, card in
            guard let panel = develop.workflowPanel else {
                throw ProbeFailure(description: "\(tag) the card has no preview panel")
            }
            try require(panel.canvas.alphaValue == 1,
                        "\(tag) the new frame is not dimmed: alpha \(panel.canvas.alphaValue)")
            try require(panel.canvas.preview != nil && panel.canvas.preview?.afterDisplay !== shown,
                        "\(tag) the new frame replaced the kept one")
            panel.setStatus("probe", ready: false)
            try require(panel.canvas.preview == nil && panel.canvas.alphaValue == 1,
                        "\(tag) a not-ready status with nothing developing clears the frame")
            try developCancel(card)
        },
    ]
}

/// "develop preview keeps frame": the import card, then the redevelop card.
func verifyDevelopPreviewKeepsFrame() throws {
    let tag = "[develop preview keeps frame]"
    let inputs = try developImportInputs(tag)
    try developRun(developKeepsFrameSteps(tag + " import")) {
        _ = RawDevelopWindowController.runImport(inputs.probe, descriptor: inputs.descriptor,
                                                 snapshot: inputs.snapshot)
    }
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    try developRun(developKeepsFrameSteps(tag + " redevelop")) { controller.redevelopRaw(nil) }
    print("PASS: develop preview keeps frame — on the import and the redevelop card a slide "
        + "keeps the last frame up, dimmed, with Apply disabled, until the new frame lands "
        + "undimmed; a not-ready status with nothing developing clears it")
}

/// "develop local labels": the section switch, unclipped row labels and no
/// internal terms on either tab.
func verifyDevelopLocalLabels() throws {
    let tag = "[develop local labels]"
    let internalTerms = ["canonical", "Canonical", "optically", "explicit optics",
                         "Explicit lens geometry", "Exact RGB endpoints", "native pixel",
                         "oriented source", "develop the RAW again"]
    func texts(_ card: NSView) -> [String] {
        uiViews(card, as: NSView.self).flatMap { view -> [String] in
            if let segments = view as? NSSegmentedControl {
                return (0..<segments.segmentCount).compactMap { segments.label(forSegment: $0) }
            }
            if let button = view as? NSButton { return [button.title] }
            if let field = view as? NSTextField { return [field.stringValue] }
            return []
        }
    }
    func check(_ card: NSView, _ tab: String) throws {
        card.layoutSubtreeIfNeeded()
        let clipped = uiViews(card, as: CardControlRow.self)
            .filter { !$0.isHiddenOrHasHiddenAncestor }
            .compactMap { $0.arrangedSubviews.first as? NSTextField }
            .filter { $0.intrinsicContentSize.width > $0.frame.width + 1 }
            .map { "\"\($0.stringValue)\" (\($0.intrinsicContentSize.width) pt in "
                + "\($0.frame.width))" }
        try require(clipped.isEmpty, "\(tag) \(tab): clipped labels \(clipped)")
        let found = texts(card).filter { text in internalTerms.contains { text.contains($0) } }
        try require(found.isEmpty, "\(tag) \(tab): internal terms in \(found)")
    }
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    try developRun([
        developStep("the Global tab") { _, card in
            let tabs = try uiControl(card, id: "raw-develop-section", as: NSSegmentedControl.self)
            let labels = (0..<tabs.segmentCount).compactMap { tabs.label(forSegment: $0) }
            try require(labels == ["Global", "Local Masks"], "\(tag) the section switch: \(labels)")
            try check(card, "Global")
            try developLocalTab(card)
        },
        developStep("the Local Masks tab") { _, card in
            try check(card, "Local Masks")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    print("PASS: develop local labels — the section switch reads Global | Local Masks, no shown "
        + "row label is clipped on either tab, and no text, button or segment in the card names "
        + "canonical coordinates, explicit optics, exact endpoints or native pixels")
}

/// "develop local tool after gradient": Mask tool after a radial or linear drag
/// and after New Empty, and a stray click refused without losing the frame.
func verifyDevelopLocalToolAfterGradient() throws {
    let tag = "[develop local tool after gradient]"
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    func tool(_ card: NSView) throws -> Int {
        guard let popUp = try developRow(card, "raw-local-tool").popUp else {
            throw ProbeFailure(description: "\(tag) Mask tool has no pop-up")
        }
        return popUp.indexOfSelectedItem
    }
    try developRun([
        developStep("the Local Masks tab") { _, card in try developLocalTab(card) },
        developStep("New Radial") { _, card in try developPress(card, "raw-local-new-radial") },
        developStep("the radial drag") { develop, _ in
            try developDrag(develop, from: CGPoint(x: 0.38, y: 0.38), to: CGPoint(x: 0.62, y: 0.62))
        },
        developStep("Replace Radial; a click") { develop, card in
            let index = try tool(card)
            try require(index == 3 && develop.localTool == .radial,
                        "\(tag) after a radial drag Mask tool is Replace Radial: index \(index), "
                        + "\(develop.localTool)")
            let apply = develop.applyButton?.isEnabled
            try developClick(develop)
            try require(develop.previewIsReady, "\(tag) a refused click keeps the card ready")
            try require(develop.workflowPanel?.canvas.preview != nil,
                        "\(tag) a refused click keeps the frame")
            try require(develop.localGesture?.enabled == true,
                        "\(tag) a refused click keeps the canvas drawable")
            try require(develop.applyButton?.isEnabled == apply,
                        "\(tag) a refused click leaves Apply as it was")
            let status = try developStatus(card)
            try require(status == "Drag a radial mask at least one source pixel wide and high.",
                        "\(tag) the status line names the refusal: \(status)")
        },
        developStep("a second radial drag") { develop, _ in
            try developDrag(develop, from: CGPoint(x: 0.3, y: 0.3), to: CGPoint(x: 0.7, y: 0.7))
        },
        developStep("the radial replaced; New Linear") { develop, card in
            guard let session = develop.localSession else {
                throw ProbeFailure(description: "\(tag) the card has no local session")
            }
            let last = session.operations.last
            let command = last?["command"] as? [String: Any]
            try require(session.state.nodes.count == 1 && last?["op"] as? String == "mask"
                        && command?["op"] as? String == "radial",
                        "\(tag) the second drag replaces the one local's radial: "
                        + "\(session.state.nodes.count) locals, last \(last ?? [:])")
            try developPress(card, "raw-local-new-linear")
        },
        developStep("the linear drag") { develop, _ in
            try developDrag(develop, from: CGPoint(x: 0.5, y: 0.3), to: CGPoint(x: 0.5, y: 0.7))
        },
        developStep("Replace Linear; New Empty") { develop, card in
            let index = try tool(card)
            try require(index == 4 && develop.localTool == .linear,
                        "\(tag) after a linear drag Mask tool is Replace Linear: index \(index), "
                        + "\(develop.localTool)")
            try developPress(card, "raw-local-new-empty")
        },
        developStep("Brush Add; Cancel") { develop, card in
            let index = try tool(card)
            try require(index == 1 && develop.localTool == .add,
                        "\(tag) after New Empty Mask tool is Brush Add: index \(index), "
                        + "\(develop.localTool)")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    try require(document.doc === source && !document.isDocumentEdited,
                "\(tag) Cancel publishes nothing")
    print("PASS: develop local tool after gradient — after a radial drag Mask tool is Replace "
        + "Radial, a click there is refused on the status line with the frame, Apply and the "
        + "canvas kept, and a second drag replaces the one local's radial; after a linear drag it "
        + "is Replace Linear, and after New Empty Brush Add")
}

/// "develop overlay toggle": Mask overlay in the preview toolbar, shown on the
/// Local Masks tab only, both ways.
func verifyDevelopOverlayToggle() throws {
    let tag = "[develop overlay toggle]"
    let source = try developOpen(try developFixture("develop.dng"))
    let document = try developDocument(source)
    defer { document.close() }
    let controller = try editor(document)
    try developRun([
        developStep("the toggle's place on Global") { develop, card in
            let toggle = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            guard let panel = develop.workflowPanel, let sidebar = develop.localControls?.view else {
                throw ProbeFailure(description: "\(tag) the card has no panel or local sidebar")
            }
            try require(toggle.isDescendant(of: panel) && !toggle.isDescendant(of: sidebar),
                        "\(tag) the overlay toggle is in the preview panel, not the sidebar")
            try require(toggle.isHiddenOrHasHiddenAncestor, "\(tag) it is hidden on Global")
            try developLocalTab(card)
        },
        developStep("shown on Local Masks; New Radial") { _, card in
            let toggle = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            try require(!toggle.isHiddenOrHasHiddenAncestor && toggle.state == .on,
                        "\(tag) it shows, ticked, on Local Masks")
            try developPress(card, "raw-local-new-radial")
        },
        developStep("the radial drag") { develop, _ in
            try developDrag(develop, from: CGPoint(x: 0.38, y: 0.38), to: CGPoint(x: 0.62, y: 0.62))
        },
        developStep("overlay off") { develop, card in
            try require(develop.localGesture?.overlay != nil,
                        "\(tag) the selected radial shows its overlay")
            let toggle = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            toggle.state = .off
            try uiSend(toggle, "\(tag) Mask overlay off")
        },
        developStep("no overlay; overlay on") { develop, card in
            try require(develop.localGesture?.overlay == nil, "\(tag) off draws no overlay")
            let toggle = try uiControl(card, id: "raw-local-overlay", as: NSButton.self)
            toggle.state = .on
            try uiSend(toggle, "\(tag) Mask overlay on")
        },
        developStep("the overlay again; Cancel") { develop, card in
            try require(develop.localGesture?.overlay != nil, "\(tag) on draws the overlay again")
            try developCancel(card)
        },
    ]) { controller.redevelopRaw(nil) }
    print("PASS: develop overlay toggle — Mask overlay sits in the preview toolbar, hidden on "
        + "Global and shown on Local Masks, and turning it off and on removes and restores the "
        + "selected radial's overlay")
}
