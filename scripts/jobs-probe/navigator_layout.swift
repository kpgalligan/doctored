import AppKit

// "navigator aspect layout" and "navigator view box": the Navigator tab's thumbnail view takes the
// canvas's aspect with its controls right under it, capped by the panel and never growing the
// window, and its view box is a 2 pt stroke inside the box over a dark veil on the rest of the
// thumbnail. Each editor window is transparent, ignores the mouse and sits off screen; the box is
// drawn by a standalone NavigatorView with no window, so one pixel is one point.

/// A case's failed checks, collected so one run names every one of them.
private final class NavigatorLayoutFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// `rect`'s distance above `root`'s bottom edge and its top edge's distance below `root`'s top,
/// in `root`'s coordinates whichever way it is flipped.
private func navigatorLayoutEdges(_ view: NSView, in root: NSView)
    -> (bottom: CGFloat, top: CGFloat) {
    let rect = root.convert(view.bounds, from: view)
    if root.isFlipped { return (root.bounds.height - rect.maxY, rect.minY) }
    return (rect.minY, root.bounds.height - rect.maxY)
}

/// "navigator aspect layout": for 1200 × 800, 800 × 1200, 1000 × 1000 and 200 × 1600 documents in
/// a 1280 × 720 pt window, the thumbnail view is the canvas's aspect at the panel's width (the
/// tall one capped: shorter, the size label at least 11.5 pt above the panel's foot and the
/// thumbnail inside the view), the controls 10 pt under it, and the window's content still
/// 1280 × 720 after every layout; a 1000 × 1000 update squares the view and a refresh restores it.
func verifyNavigatorAspectLayout() throws {
    let tag = "[navigator aspect layout]"
    let findings = NavigatorLayoutFindings(tag)
    let content = NSSize(width: 1280, height: 720)
    var report: [String] = []
    for (width, height) in [(1200, 800), (800, 1200), (1000, 1000), (200, 1600)] {
        let name = "\(width) × \(height)"
        let document = try fixture(width: width, height: height)
        guard let window = document.windowControllers.first?.window else {
            document.close()
            throw ProbeFailure(description: "\(tag) \(name): no editor window")
        }
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        defer {
            window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
            window.alphaValue = 1
            window.ignoresMouseEvents = false
            document.close()
        }
        window.setContentSize(content)
        let controller = try editor(document)
        controller.showNavigator(nil)
        window.layoutIfNeeded()
        func windowKept(_ step: String) {
            let now = window.contentRect(forFrameRect: window.frame).size
            findings.check(abs(now.width - content.width) <= 0.5
                           && abs(now.height - content.height) <= 0.5,
                           "\(name) \(step): the window's content is \(now), not 1280 × 720")
        }
        windowKept("with the Navigator shown")
        let panel = controller.navigatorPanel
        guard let root = panel?.view, let view = panel?.navigatorView else {
            throw ProbeFailure(description: "\(tag) \(name): no Navigator panel")
        }
        let slider = try uiControl(root, id: "navigator.zoom.slider", as: NSSlider.self)
        guard let controls = slider.superview,
              let size = uiViews(root, as: NSTextField.self).first(where: {
                  $0.stringValue.hasSuffix(" px")
              }) else {
            throw ProbeFailure(description: "\(tag) \(name): no controls row or size label")
        }
        let aspect = CGFloat(height) / CGFloat(width)
        let frame = view.frame
        let wanted = frame.width * aspect
        report.append("\(name): \(frame.width) × \(frame.height) (aspect \(wanted))")
        if height <= 2 * width {
            findings.check(abs(frame.height - wanted) <= 1,
                           "\(name): the view is \(frame.width) × \(frame.height), not "
                           + "\(frame.width) × \(wanted)")
        } else {
            let label = navigatorLayoutEdges(size, in: root)
            let image = view.imageRect
            findings.check(frame.height < wanted - 1,
                           "\(name): the view is \(frame.height) tall, not capped under \(wanted)")
            findings.check(label.bottom >= 11.5,
                           "\(name): the size label is \(label.bottom) pt above the panel's foot")
            findings.check(view.bounds.insetBy(dx: -0.5, dy: -0.5).contains(image)
                           && image.width > 0,
                           "\(name): the thumbnail \(image) is not inside the view \(view.bounds)")
        }
        let gap = navigatorLayoutEdges(view, in: root).bottom
            - (root.bounds.height - navigatorLayoutEdges(controls, in: root).top)
        findings.check(abs(gap - 10) <= 0.5, "\(name): the controls are \(gap) pt under the view")
        windowKept("after the layout")

        if width == 1200 {
            panel?.update(image: nil, canvasSize: CGSize(width: 1000, height: 1000),
                          visible: CGRect(x: 0, y: 0, width: 1000, height: 1000), zoom: 1,
                          isLive: false)
            window.layoutIfNeeded()
            findings.check(abs(view.frame.height - view.frame.width) <= 1,
                           "\(name): a 1000 × 1000 update leaves the view \(view.frame.size)")
            windowKept("after a square update")
            controller.refreshNavigator()
            window.layoutIfNeeded()
            findings.check(abs(view.frame.height - view.frame.width * aspect) <= 1,
                           "\(name): a refresh leaves the view \(view.frame.size)")
            windowKept("after the refresh")
        }
    }
    print("INFO \(tag) \(report.joined(separator: "; "))")
    try findings.finish()
    print("PASS: \(tag) the view follows each canvas's aspect at the panel's width, the tall one "
          + "capped, the controls 10 pt under it, the window 1280 × 720 throughout")
}

/// A white `width` × `height` sRGB image.
private func navigatorLayoutWhite(width: Int, height: Int) -> CGImage? {
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: 0, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        return nil
    }
    context.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    return context.makeImage()
}

/// The view drawn into a bitmap of its own (`cacheDisplay`), and a sampler of a point's sRGB
/// luminance and red less blue.
private func navigatorLayoutRender(_ view: NSView) throws
    -> (CGFloat, CGFloat) -> (luminance: CGFloat, redMinusBlue: CGFloat) {
    guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
        throw ProbeFailure(description: "no bitmap for the Navigator view")
    }
    view.cacheDisplay(in: view.bounds, to: rep)
    let scale = CGFloat(rep.pixelsWide) / view.bounds.width
    return { x, y in
        let column = Int(((x + 0.5) * scale).rounded(.down))
        let row = Int(((y + 0.5) * scale).rounded(.down))
        guard let color = rep.colorAt(x: column, y: row)?.usingColorSpace(.sRGB) else {
            return (-1, -1)
        }
        let luminance = 0.2126 * color.redComponent + 0.7152 * color.greenComponent
            + 0.0722 * color.blueComponent
        return (luminance, color.redComponent - color.blueComponent)
    }
}

/// "navigator view box": a 300 × 200 Navigator over a white 300 × 200 thumbnail with the view at
/// (100, 50, 100, 80) dims the thumbnail outside the box (just left of it too), leaves inside it
/// white and strokes 2 pt of marquee inside its edge; with the whole canvas in view nothing is
/// dimmed.
func verifyNavigatorViewBox() throws {
    let tag = "[navigator view box]"
    let findings = NavigatorLayoutFindings(tag)
    let canvas = CGSize(width: 300, height: 200)
    guard let white = navigatorLayoutWhite(width: 300, height: 200) else {
        throw ProbeFailure(description: "\(tag) no white thumbnail")
    }
    let view = NavigatorView(frame: NSRect(origin: .zero, size: canvas))
    view.update(thumbnail: white, canvasSize: canvas,
                visible: CGRect(x: 100, y: 50, width: 100, height: 80))
    let sample = try navigatorLayoutRender(view)
    for (x, y) in [(CGFloat(20), CGFloat(20)), (98, 90)] {
        let value = sample(x, y)
        findings.check(value.luminance >= 0 && value.luminance <= 0.75
                       && value.redMinusBlue < 0.15,
                       "(\(x), \(y)) outside the box reads luminance \(value.luminance), red − "
                       + "blue \(value.redMinusBlue): not veiled")
    }
    let inside = sample(150, 90)
    findings.check(inside.luminance >= 0.95,
                   "(150, 90) inside the box reads luminance \(inside.luminance)")
    let edge = sample(101, 90)
    findings.check(edge.redMinusBlue >= 0.3,
                   "(101, 90), 1 pt inside the box's edge, reads red − blue \(edge.redMinusBlue): "
                   + "not the marquee")
    view.update(thumbnail: white, canvasSize: canvas, visible: CGRect(origin: .zero, size: canvas))
    let whole = try navigatorLayoutRender(view)(20, 20)
    findings.check(whole.luminance >= 0.95,
                   "with the whole canvas in view (20, 20) reads luminance \(whole.luminance)")
    try findings.finish()
    print("PASS: \(tag) outside the box veiled (\(sample(20, 20).luminance)), inside white, the "
          + "marquee 1 pt inside its edge, no veil with the whole canvas in view")
}
