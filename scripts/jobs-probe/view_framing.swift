import AppKit

// The editor's framing: the zoom a window opens at, Fit beside the zoom pill, the zoom ladder,
// View ▸ Rulers keeping the canvas in place, and the ruler strips' ink. Every case starts with the
// rulers off and restores `ToolOptionsStore.shared.view` as a whole value.

/// Every failed sub-check of a case, reported together so one red does not hide the next.
private final class FramingFindings {
    private var failures: [String] = []

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else { throw ProbeFailure(description: failures.joined(separator: " ;; ")) }
    }
}

/// A flat (128, 128, 128, 255) document of this size with its editor window made but never
/// ordered front: `fixture()`'s steps without the `orderFront`.
func unshownEditor(width: Int, height: Int) throws -> (ImageDocument, EditorViewController, NSWindow) {
    var bytes = [UInt8](repeating: 128, count: width * height * 4)
    for alpha in stride(from: 3, to: bytes.count, by: 4) { bytes[alpha] = 255 }
    guard let image = RasterImage.from(rgba: bytes, width: width, height: height),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "Flat \(width) x \(height) fixture allocation")
    }
    document.undoManager?.groupsByEvent = false
    document.updateChangeCount(.changeCleared)
    NSDocumentController.shared.addDocument(document)
    document.makeWindowControllers()
    guard let window = document.windowControllers.first?.window,
          let editor = window.contentViewController as? EditorViewController else {
        document.close()
        throw ProbeFailure(description: "Flat fixture's editor window")
    }
    _ = editor.view
    document.undoManager?.removeAllActions()
    return (document, editor, window)
}

/// `unshownEditor`, ordered front off screen with its opening zoom run.
func shownEditor(width: Int, height: Int) throws -> (ImageDocument, EditorViewController, NSWindow) {
    let (document, editor, window) = try unshownEditor(width: width, height: height)
    framingShow(editor, window)
    return (document, editor, window)
}

private func framingShow(_ editor: EditorViewController, _ window: NSWindow) {
    window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
    window.orderFront(nil)
    editor.viewDidAppear()  // a no-op once AppKit has run it
    window.layoutIfNeeded()
}

/// Sizes the window so the editor's scroll view is `size`, keeping every other piece of chrome.
func setWell(_ window: NSWindow, _ editor: EditorViewController, to size: CGSize) throws {
    window.layoutIfNeeded()
    guard let content = window.contentView?.frame.size else {
        throw ProbeFailure(description: "setWell: the window has no content view")
    }
    let well = editor.scrollView.frame.size
    window.setContentSize(NSSize(width: size.width + content.width - well.width,
                                 height: size.height + content.height - well.height))
    window.layoutIfNeeded()
    let now = editor.scrollView.frame.size
    try require(abs(now.width - size.width) <= 0.5 && abs(now.height - size.height) <= 0.5,
                "setWell: the well is \(now.width) x \(now.height), not \(size.width) x \(size.height)")
}

/// The well, the canvas and the zoom pill in window coordinates (y up).
private struct Framing {
    let well: CGRect
    let canvas: CGRect
    let pill: CGRect
    let zoom: CGFloat

    init(_ editor: EditorViewController) throws {
        guard let pill = editor.view.subviews.first(where: { $0 is ZoomPillView }) else {
            throw ProbeFailure(description: "The editor has no zoom pill")
        }
        well = editor.scrollView.convert(editor.scrollView.bounds, to: nil)
        canvas = editor.canvas.convert(editor.canvas.bounds, to: nil)
        self.pill = pill.convert(pill.bounds, to: nil)
        zoom = editor.scrollView.magnification
    }

    var clearOfPill: Bool {
        canvas.minY >= pill.maxY + 7.5 || canvas.minX >= pill.maxX + 7.5
    }
}

private func framingText(_ rect: CGRect) -> String {
    String(format: "(%.1f, %.1f, %.1f x %.1f)", rect.minX, rect.minY, rect.width, rect.height)
}

private func framingPump(_ seconds: Double) {
    RunLoop.main.run(until: Date().addingTimeInterval(seconds))
}

/// Runs `body` with the rulers off, restoring the whole view preference afterwards.
private func withRulersOff(_ body: () throws -> Void) throws {
    let saved = ToolOptionsStore.shared.view
    defer { ToolOptionsStore.shared.view = saved }
    ToolOptionsStore.shared.view.rulers = false
    try body()
}

/// A frame set after the window controller's init (window memory, a take's placement) is the
/// one the opening zoom fits: the opening equals a later Fit at the same frame. Two orders per
/// frame: AppKit's, the window ordered in (behind, as `EditorWindowController.showWindow` orders
/// one in an inactive `DR_BACKGROUND` instance) before its `viewDidAppear`; and the opening run
/// before any layout pass at the new frame, which only a zoom that lays the window out itself
/// measures right.
func verifyOpeningFitAfterFrameChange() throws {
    let tag = "[opening fit after frame change]"
    let findings = FramingFindings()
    try withRulersOff {
        for delta in [CGSize(width: 240, height: 160), CGSize(width: -160, height: -100)] {
            for orderedFirst in [true, false] {
                let (document, editor, window) = try unshownEditor(width: 2400, height: 1600)
                defer { document.close() }
                // Inside the primary screen's visible frame, where ordering the window in leaves
                // the frame as set: AppKit moves and shrinks a frame off every screen onto one.
                guard let visible = NSScreen.screens.first?.visibleFrame else {
                    throw ProbeFailure(description: "\(tag) no screen")
                }
                let size = window.frame.size
                let frame = NSRect(x: visible.minX, y: visible.minY,
                                   width: min(size.width + delta.width, visible.width),
                                   height: min(size.height + delta.height, visible.height))
                window.setFrame(frame, display: false)
                if orderedFirst { window.orderBack(nil) }
                editor.viewDidAppear()
                let opening = editor.scrollView.magnification
                if !orderedFirst { window.orderBack(nil) }
                try require(window.frame == frame,
                            "\(tag) ordering the window in moved its frame from \(framingText(frame)) to "
                            + framingText(window.frame))
                window.layoutIfNeeded()
                framingPump(0.2)
                editor.zoomToFit()
                let fit = editor.scrollView.magnification
                let name = "delta \(delta.width) x \(delta.height), "
                    + (orderedFirst ? "ordered in first" : "opening before the layout pass")
                print("INFO \(tag) \(name): opening \(opening), fit \(fit), window \(framingText(window.frame))")
                findings.check(opening < 1, "\(tag) \(name): opening \(opening) is not under 1")
                findings.check(abs(opening - fit) <= 1e-4,
                               "\(tag) \(name): opening \(opening) is not the fit \(fit)")
            }
        }
    }
    try findings.finish()
}

/// Fit leaves the zoom pill clear: below it when the canvas is height-limited (a), the plain
/// 16 pt fit when the pill is already clear beside it (b), and a small document opens at 100 %
/// clear of it (c).
func verifyFitClearsZoomPill() throws {
    let tag = "[fit clears zoom pill]"
    let findings = FramingFindings()
    try withRulersOff {
        do {
            let (document, editor, window) = try shownEditor(width: 1600, height: 1000)
            defer { document.close() }
            try setWell(window, editor, to: CGSize(width: 800, height: 500))
            editor.zoomToFit()
            let framing = try Framing(editor)
            let offsetMaxY = framing.pill.maxY - framing.well.minY
            let expected = (framing.well.height - 2 * (offsetMaxY + 8)) / 1000
            let gap = framing.canvas.minY - framing.pill.maxY
            print("INFO \(tag) (a) pill \(framingText(framing.pill)) in well \(framingText(framing.well)); "
                  + "canvas \(framingText(framing.canvas)) at \(framing.zoom)")
            findings.check(abs(gap - 8) <= 0.5, "\(tag) (a) the canvas is \(gap) pt above the pill, not 8")
            findings.check(abs(framing.zoom - expected) <= 1e-4,
                           "\(tag) (a) zoom \(framing.zoom), not the below-pill fit \(expected)")
        }
        do {
            let (document, editor, window) = try shownEditor(width: 1000, height: 1600)
            defer { document.close() }
            try setWell(window, editor, to: CGSize(width: 800, height: 500))
            editor.zoomToFit()
            let framing = try Framing(editor)
            let expected = min((framing.well.width - 32) / 1000, (framing.well.height - 32) / 1600)
            findings.check(abs(framing.zoom - expected) <= 1e-4,
                           "\(tag) (b) zoom \(framing.zoom), not the 16 pt fit \(expected)")
        }
        do {
            let (document, editor, _) = try shownEditor(width: 600, height: 360)
            defer { document.close() }
            let framing = try Framing(editor)
            print("INFO \(tag) (c) well \(framingText(framing.well)), canvas \(framingText(framing.canvas)), "
                  + "pill \(framingText(framing.pill))")
            findings.check(abs(framing.zoom - 1) <= 1e-4, "\(tag) (c) opens at \(framing.zoom), not 1")
            findings.check(framing.clearOfPill,
                           "\(tag) (c) canvas \(framingText(framing.canvas)) is not clear of the pill "
                           + framingText(framing.pill))
        }
    }
    try findings.finish()
}

/// The ladder spans the zoom range with neighbours at most about 1.5× apart, and Zoom Out, Zoom
/// In and the Zoom tool's ⌥-click step through the new stops.
func verifyZoomLadderSteps() throws {
    let tag = "[zoom ladder steps]"
    let findings = FramingFindings()
    let ladder = EditorViewController.zoomLadder
    findings.check(Double(ladder.first ?? 0) == EditorViewController.viewZoomRange.lowerBound,
                   "\(tag) the ladder starts at \(ladder.first ?? 0), not the range's floor")
    findings.check(Double(ladder.last ?? 0) == EditorViewController.viewZoomRange.upperBound,
                   "\(tag) the ladder ends at \(ladder.last ?? 0), not the range's ceiling")
    for (low, high) in zip(ladder, ladder.dropFirst()) {
        findings.check(high > low, "\(tag) \(high) follows \(low)")
        findings.check(high / low <= 1.52, "\(tag) \(low) to \(high) is a \(high / low)x step")
    }
    try withRulersOff {
        let (document, editor, _) = try shownEditor(width: 2400, height: 1600)
        defer { document.close() }
        editor.zoomPercent = 18
        editor.zoomOut()
        let out = editor.scrollView.magnification
        editor.zoomIn()
        let back = editor.scrollView.magnification
        editor.zoomStep(at: CGPoint(x: 1200, y: 800), out: true)
        let clicked = editor.scrollView.magnification
        findings.check(abs(out - 0.1667) <= 1e-4, "\(tag) Zoom Out from 18 % leaves \(out)")
        findings.check(abs(back - 0.2) <= 1e-4, "\(tag) Zoom In from there leaves \(back)")
        findings.check(abs(clicked - 0.1667) <= 1e-4, "\(tag) the Zoom tool's ⌥-click leaves \(clicked)")
    }
    try findings.finish()
}

/// The canvas point under a fixed window point (unchanged by the strips, which move only the
/// well's top and leading edges).
private func canvasPoint(_ editor: EditorViewController, at point: CGPoint) -> CGPoint {
    editor.canvas.convert(point, from: nil)
}

/// How far the canvas moved right and down between two framings, against what keeping it in
/// place inside a well that lost (or regained) a strip on its top and leading edges allows:
/// max(0, thickness − margin) on each axis, the margin read before the change.
private func checkCentredMove(_ findings: FramingFindings, _ label: String, from old: Framing,
                              to now: Framing, thickness: CGFloat) {
    let marginLeading = old.canvas.minX - old.well.minX
    let marginTop = old.well.maxY - old.canvas.maxY
    let right = now.canvas.minX - old.canvas.minX
    let down = old.canvas.maxY - now.canvas.maxY
    let wantRight = max(0, thickness - marginLeading)
    let wantDown = max(0, thickness - marginTop)
    print("INFO \(label): margins \(marginLeading), \(marginTop); moved right \(right), down \(down)")
    findings.check(abs(right - wantRight) <= 1 && abs(down - wantDown) <= 1,
                   "\(label) moved the canvas right \(right) and down \(down), not \(wantRight) and \(wantDown)")
}

/// View ▸ Rulers keeps the picture where it is: on an overflowing axis the canvas point under a
/// fixed spot stays (a); on a centred axis the canvas moves only as far as staying inside the
/// well needs (b), until the next zoom (c); with Sync Pan & Zoom on each view anchors itself (d).
func verifyRulersToggleKeepsCanvas() throws {
    let tag = "[rulers toggle keeps canvas]"
    let findings = FramingFindings()
    let thickness = DS.rulerThickness
    try withRulersOff {
        // (a) Two windows, each well 800 x 500 at 50 %: the canvas overflows both axes.
        do {
            let (documentA, a, windowA) = try shownEditor(width: 2400, height: 1600)
            defer { documentA.close() }
            let (documentB, b, windowB) = try shownEditor(width: 2400, height: 1600)
            defer { documentB.close() }
            var spots: [(EditorViewController, CGPoint)] = []
            for (name, editor, window) in [("A", a, windowA), ("B", b, windowB)] {
                try setWell(window, editor, to: CGSize(width: 800, height: 500))
                editor.zoomPercent = 50
                editor.scrollCanvasCenter(to: CGPoint(x: 1200, y: 800))
                editor.view.layoutSubtreeIfNeeded()
                let framing = try Framing(editor)
                try require(framing.canvas.width > framing.well.width && framing.canvas.height > framing.well.height,
                            "\(tag) (a) \(name): canvas \(framingText(framing.canvas)) does not overflow "
                            + framingText(framing.well))
                let clip = editor.scrollView.contentView
                let document = editor.canvasHost.frame
                let origin = clip.bounds.origin
                let zoom = framing.zoom
                let ends = [(origin.x - document.minX) * zoom,
                            (document.maxX - clip.bounds.width - origin.x) * zoom,
                            (origin.y - document.minY) * zoom,
                            (document.maxY - clip.bounds.height - origin.y) * zoom]
                try require(ends.allSatisfy { $0 >= thickness },
                            "\(tag) (a) \(name): the clip origin is too near its scroll range's end: \(ends)")
                spots.append((editor, CGPoint(x: framing.well.maxX - 60, y: framing.well.minY + 60)))
            }
            for step in ["on", "off"] {
                let before = spots.map { canvasPoint($0.0, at: $0.1) }
                a.toggleRulers(nil)
                a.view.layoutSubtreeIfNeeded()
                b.view.layoutSubtreeIfNeeded()
                for (index, ((editor, spot), old)) in zip(spots, before).enumerated() {
                    let now = canvasPoint(editor, at: spot)
                    let moved = hypot(now.x - old.x, now.y - old.y)
                    let bound = 1 / editor.scrollView.magnification
                    let name = index == 0 ? "A" : "B"
                    print("INFO \(tag) (a) rulers \(step), \(name): the canvas point under the spot moved \(moved) px")
                    findings.check(moved <= bound + 1e-6,
                                   "\(tag) (a) rulers \(step), \(name): the canvas point under the spot moved "
                                   + "\(moved) px (bound \(bound)), from \(old) to \(now)")
                }
            }
        }
        // (b) and (c): the default window at Fit, a centred canvas.
        do {
            let (document, editor, _) = try shownEditor(width: 2400, height: 1600)
            defer { document.close() }
            editor.zoomToFit()
            editor.view.layoutSubtreeIfNeeded()
            let fitted = try Framing(editor)
            editor.toggleRulers(nil)
            editor.view.layoutSubtreeIfNeeded()
            let shown = try Framing(editor)
            checkCentredMove(findings, "\(tag) (b) rulers on", from: fitted, to: shown, thickness: thickness)
            editor.toggleRulers(nil)
            editor.view.layoutSubtreeIfNeeded()
            let hidden = try Framing(editor)
            let backX = hidden.canvas.minX - shown.canvas.minX
            let backY = hidden.canvas.maxY - shown.canvas.maxY
            print("INFO \(tag) (b) rulers off moves the canvas \(backX), \(backY)")
            findings.check(abs(backX) <= 1 && abs(backY) <= 1,
                           "\(tag) (b) rulers off moved the canvas \(backX), \(backY)")
            // (c) A zoom releases the hold: Fit with the rulers on centres the canvas again.
            editor.toggleRulers(nil)
            editor.view.layoutSubtreeIfNeeded()
            editor.zoomToFit()
            editor.view.layoutSubtreeIfNeeded()
            let refit = try Framing(editor)
            let left = refit.canvas.minX - refit.well.minX
            let right = refit.well.maxX - refit.canvas.maxX
            let top = refit.well.maxY - refit.canvas.maxY
            let bottom = refit.canvas.minY - refit.well.minY
            findings.check(abs(left - right) <= 1 && abs(top - bottom) <= 1,
                           "\(tag) (c) Fit with the rulers on leaves margins \(left)/\(right) and \(top)/\(bottom)")
            editor.toggleRulers(nil)
        }
        // (b2) A centred canvas whose top margin is under a strip's thickness: 720 x 480 pt in an
        // 800 x 500 well, so the strip pushes it down only as far as staying inside needs.
        do {
            let (document, editor, window) = try shownEditor(width: 2400, height: 1600)
            defer { document.close() }
            try setWell(window, editor, to: CGSize(width: 800, height: 500))
            editor.zoomPercent = 30
            editor.view.layoutSubtreeIfNeeded()
            let centred = try Framing(editor)
            editor.toggleRulers(nil)
            editor.view.layoutSubtreeIfNeeded()
            let shown = try Framing(editor)
            print("INFO \(tag) (b2) clip bounds \(framingText(editor.scrollView.contentView.bounds)), host "
                  + "\(framingText(editor.canvasHost.frame)), well \(framingText(shown.well))")
            checkCentredMove(findings, "\(tag) (b2) rulers on", from: centred, to: shown, thickness: thickness)
            editor.toggleRulers(nil)
            editor.view.layoutSubtreeIfNeeded()
            let hidden = try Framing(editor)
            let backX = hidden.canvas.minX - shown.canvas.minX
            let backY = hidden.canvas.maxY - shown.canvas.maxY
            print("INFO \(tag) (b2) rulers off moves the canvas \(backX), \(backY)")
            findings.check(abs(backX) <= 1 && abs(backY) <= 1,
                           "\(tag) (b2) rulers off moved the canvas \(backX), \(backY)")
        }
        // (d) Two synced views of one document, each at Fit; the second is never shown through
        // `openSecondView()`, whose `showWindows()` orders it on screen.
        do {
            let (document, view1, _) = try shownEditor(width: 2400, height: 1600)
            defer { document.close() }
            let controller = document.makeViewWindowController()
            document.addWindowController(controller)
            guard let window2 = controller.window,
                  let view2 = controller.contentViewController as? EditorViewController else {
                throw ProbeFailure(description: "\(tag) (d) the second view")
            }
            _ = view2.view
            framingShow(view2, window2)
            document.syncPanZoom = true
            view1.zoomToFit()
            view2.zoomToFit()
            view1.view.layoutSubtreeIfNeeded()
            view2.view.layoutSubtreeIfNeeded()
            let before = try [view1, view2].map { try Framing($0) }
            view1.toggleRulers(nil)
            view1.view.layoutSubtreeIfNeeded()
            view2.view.layoutSubtreeIfNeeded()
            for (index, (editor, old)) in zip([view1, view2], before).enumerated() {
                checkCentredMove(findings, "\(tag) (d) view \(index + 1)", from: old, to: try Framing(editor),
                                 thickness: thickness)
            }
        }
    }
    try findings.finish()
}

/// Renders `strip` into its own bitmap reaching 40 pt before its start and 80 pt past its end
/// along its axis, and counts the pixels outside the strip with any ink.
private func inkOutside(_ strip: NSView, horizontal: Bool) throws -> Int {
    let bounds = strip.bounds
    let extent = Int(horizontal ? bounds.width : bounds.height)
    let thickness = Int(horizontal ? bounds.height : bounds.width)
    let width = horizontal ? extent + 120 : thickness
    let height = horizontal ? thickness : extent + 120
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        throw ProbeFailure(description: "No ruler render context")
    }
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: 1, y: -1)
    context.translateBy(x: horizontal ? 40 : 0, y: horizontal ? 0 : 40)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    strip.draw(bounds)
    NSGraphicsContext.restoreGraphicsState()
    guard let data = context.data else { throw ProbeFailure(description: "No ruler render bytes") }
    let bytes = data.assumingMemoryBound(to: UInt8.self)
    var count = 0
    for y in 0..<height {
        for x in 0..<width {
            let along = (horizontal ? Double(x) : Double(y)) - 40 + 0.5
            guard along < 0 || along > Double(extent) else { continue }
            if bytes[(y * width + x) * 4 + 3] > 0 { count += 1 }
        }
    }
    return count
}

/// The strips and the corner box clip to their bounds, and no tick or label draws past either
/// strip's end at any scroll offset.
func verifyRulerLabelInk() throws {
    let tag = "[ruler label ink]"
    let findings = FramingFindings()
    try withRulersOff {
        ToolOptionsStore.shared.view.rulers = true
        let (document, editor, window) = try shownEditor(width: 2400, height: 1600)
        defer { document.close() }
        editor.applyViewChrome()
        try setWell(window, editor, to: CGSize(width: 800, height: 500))
        editor.zoomPercent = 100
        editor.view.layoutSubtreeIfNeeded()
        findings.check(editor.hRuler.clipsToBounds && editor.vRuler.clipsToBounds
                       && editor.rulerCorner.clipsToBounds,
                       "\(tag) clipsToBounds: horizontal \(editor.hRuler.clipsToBounds), vertical "
                       + "\(editor.vRuler.clipsToBounds), corner \(editor.rulerCorner.clipsToBounds)")
        let clip = editor.scrollView.contentView
        let host = editor.canvasHost.frame
        let start = NSPoint(x: host.minX, y: host.minY)
        let room = min(host.maxX - clip.bounds.width - start.x, host.maxY - clip.bounds.height - start.y)
        try require(room >= 150, "\(tag) the scroll range has \(room) px, not 150")
        var first: (step: Int, horizontal: Int, vertical: Int)?
        var steps = 0
        for step in 0..<150 {
            clip.scroll(to: NSPoint(x: start.x + CGFloat(step), y: start.y + CGFloat(step)))
            editor.scrollView.reflectScrolledClipView(clip)
            let horizontal = try inkOutside(editor.hRuler, horizontal: true)
            let vertical = try inkOutside(editor.vRuler, horizontal: false)
            if horizontal + vertical > 0 {
                steps += 1
                if first == nil { first = (step, horizontal, vertical) }
            }
        }
        print("INFO \(tag) strips \(framingText(editor.hRuler.frame)) and \(framingText(editor.vRuler.frame)); "
              + "\(steps) of 150 offsets inked past an end")
        if let first {
            findings.check(false, "\(tag) \(steps) of 150 offsets inked past a strip's end; first at step "
                           + "\(first.step): \(first.horizontal) horizontal and \(first.vertical) vertical pixels")
        }
    }
    try findings.finish()
}
