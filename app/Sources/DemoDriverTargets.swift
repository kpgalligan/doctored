import AppKit

/// Finds a demo step's target on screen: the window it is in and its point in that window's
/// base coordinates. The sheets attached to the document's window are searched before the
/// window, deepest first, so a control in an open sheet wins over a same-titled one behind it.
/// A miss is nil, never an error: the run retries while a sheet is still opening.
enum DemoDriverTargets {
    struct Hit {
        let window: NSWindow
        /// In `window`'s base coordinates.
        let point: NSPoint
        /// What was hit, for the run's log: the view's class and frame, and its window.
        var detail = ""
        var global: CGPoint { DemoDriver.globalPoint(window.convertPoint(toScreen: point)) }
    }

    static func resolve(_ target: DemoTarget, in window: NSWindow) -> Hit? {
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate) else { continue }
            if var hit = resolve(target, views: views, window: candidate) {
                let global = hit.global
                hit.detail += (candidate === window ? " in the window" : " in a sheet")
                    + " at window \(Int(hit.point.x)),\(Int(hit.point.y))"
                    + ", global \(Int(global.x)),\(Int(global.y))"
                    + ", window frame \(DemoDriver.globalRect(candidate.frame).map(Int.init))"
                return hit
            }
        }
        return nil
    }

    /// A slider's knob now and where its centre sits at `value`. The path is linear in the
    /// value along the bar and measured from the knob's current centre, so the press lands on
    /// the knob and the drag moves it by the value's share of the knob's travel.
    static func slide(_ label: String, to value: Double, in window: NSWindow)
        -> (from: Hit, to: Hit)? {
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate),
                  let slider = slider(labeled: label, among: views),
                  let cell = slider.cell as? NSSliderCell
            else { continue }
            let knob = cell.knobRect(flipped: slider.isFlipped)
            let bar = cell.barRect(flipped: slider.isFlipped)
            let travel = max(bar.width - knob.width, 1)
            let span = slider.maxValue - slider.minValue
            func fraction(_ v: Double) -> CGFloat {
                span > 0 ? CGFloat(min(max((v - slider.minValue) / span, 0), 1)) : 0
            }
            let x = knob.midX + (fraction(value) - fraction(slider.doubleValue)) * travel
            let from = slider.convert(NSPoint(x: knob.midX, y: knob.midY), to: nil)
            return (Hit(window: candidate, point: from,
                        detail: "NSSlider knob at \(slider.doubleValue)"),
                    Hit(window: candidate, point: slider.convert(NSPoint(x: x, y: knob.midY), to: nil)))
        }
        return nil
    }

    /// The enabled pop-up button a `{"id"}` target names and the point a click on it aims at.
    static func popUp(_ target: DemoTarget, in window: NSWindow)
        -> (hit: Hit, button: NSPopUpButton)? {
        guard case .identifier(let id) = target else { return nil }
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate),
                  let button = views.lazy.compactMap({ $0 as? NSPopUpButton }).first(where: {
                      $0.isEnabled
                          && ($0.accessibilityIdentifier() == id || $0.identifier?.rawValue == id)
                  }),
                  let hit = center(button, candidate)
            else { continue }
            return (hit, button)
        }
        return nil
    }

    /// The enabled item at a title path in the main menu (the first title names a top-level
    /// menu), validated as opening the menu would; nil when absent or disabled.
    static func menuItem(_ path: [String]) -> (menu: NSMenu, index: Int)? {
        guard var menu = NSApp.mainMenu else { return nil }
        for (depth, title) in path.enumerated() {
            menu.update()
            guard let index = menu.items.firstIndex(where: {
                $0.title == title || (depth == 0 && $0.submenu?.title == title)
            }) else { return nil }
            let item = menu.items[index]
            if depth == path.count - 1 { return item.isEnabled ? (menu, index) : nil }
            guard let submenu = item.submenu else { return nil }
            menu = submenu
        }
        return nil
    }

    private static func searchOrder(_ window: NSWindow) -> [NSWindow] {
        var chain = [window]
        while let sheet = chain.last?.attachedSheet { chain.append(sheet) }
        return chain.reversed()
    }

    private static func visibleViews(_ window: NSWindow) -> [NSView]? {
        guard window.isVisible, let content = window.contentView else { return nil }
        content.layoutSubtreeIfNeeded()
        return descendants(content).filter { !$0.isHiddenOrHasHiddenAncestor }
    }

    private static func resolve(_ target: DemoTarget, views: [NSView], window: NSWindow) -> Hit? {
        switch target {
        case .identifier(let id):
            return views.first { $0.accessibilityIdentifier() == id || $0.identifier?.rawValue == id }
                .flatMap { center($0, window) }
        case .button(let title):
            return views.compactMap { $0 as? NSButton }
                .first { $0.title == title && $0.isEnabled }
                .flatMap { center($0, window) }
        case .slider(let label):
            return slider(labeled: label, among: views).flatMap { slider in
                guard let cell = slider.cell as? NSSliderCell else { return center(slider, window) }
                let knob = cell.knobRect(flipped: slider.isFlipped)
                let point = slider.convert(NSPoint(x: knob.midX, y: knob.midY), to: nil)
                return Hit(window: window, point: point, detail: "NSSlider knob")
            }
        case .tool(let tool):
            guard let rail = views.lazy.compactMap({ $0 as? ToolRailView }).first,
                  let point = rail.slotCenter(for: tool)
            else { return nil }
            return Hit(window: window, point: rail.convert(point, to: nil), detail: "ToolRailView slot")
        case .canvas(let pixel):
            // The canvas's bounds are the image's pixels, row 0 at the top (it is flipped), so
            // a pixel is a canvas point; `convert` carries the zoom, scroll and view rotation.
            guard let canvas = views.lazy.compactMap({ $0 as? ImageCanvasView }).first,
                  canvas.visibleRect.contains(pixel)
            else { return nil }
            return Hit(window: window, point: canvas.convert(pixel, to: nil), detail: "ImageCanvasView")
        case .curve(let input, let output):
            guard let editor = views.lazy.compactMap({ $0 as? CurveEditorView }).first else {
                return nil
            }
            let point = output.map { editor.location(input: input, output: $0) }
                ?? editor.location(onCurveAt: input)
            return Hit(window: window, point: editor.convert(point, to: nil),
                       detail: "CurveEditorView")
        case .eye(let name):
            return views.lazy.compactMap { $0 as? LayerCellView }
                .first { $0.layerName == name }
                .flatMap { center($0.visibilityButton, window) }
        }
    }

    /// The enabled slider to the right of the label with this text, on the label's row.
    private static func slider(labeled label: String, among views: [NSView]) -> NSSlider? {
        let sliders = views.compactMap { $0 as? NSSlider }.filter(\.isEnabled)
            .map { ($0, $0.convert($0.bounds, to: nil)) }
        for field in views.compactMap({ $0 as? NSTextField })
            where !field.isEditable && field.stringValue == label {
            let row = field.convert(field.bounds, to: nil)
            let onRow = sliders.filter {
                abs($0.1.midY - row.midY) <= max(row.height, $0.1.height) / 2
                    && $0.1.minX >= row.maxX - 1
            }
            if let nearest = onRow.min(by: { $0.1.minX < $1.1.minX }) { return nearest.0 }
        }
        return nil
    }

    /// The centre of the view's bounds. `visibleRect` only says whether any of it shows: a
    /// sheet's button answered its whole sheet as its visible rect (measured 2026-12-05).
    private static func center(_ view: NSView, _ window: NSWindow) -> Hit? {
        guard !view.visibleRect.isEmpty else { return nil }
        let frame = view.convert(view.bounds, to: nil)
        return Hit(window: window, point: NSPoint(x: frame.midX, y: frame.midY),
                   detail: "\(type(of: view)) at \(Int(frame.minX)),\(Int(frame.minY)) "
                       + "\(Int(frame.width))x\(Int(frame.height))")
    }

    private static func descendants(_ view: NSView) -> [NSView] {
        [view] + view.subviews.flatMap(descendants)
    }
}
