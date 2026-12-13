import AppKit

/// Finds a demo step's target on screen: the window it is in and its point in that window's
/// base coordinates. The app's modal window (a card such as Develop RAW, run with `runModal`
/// rather than attached as a sheet) is searched first, then the sheets attached to the
/// document's window, deepest first, then the app's floating panels (Styles) and the
/// document's own panels (History, Snapshots), then the window, so a control in the window in
/// front wins over a same-titled one behind it. A miss is nil, never an error: the run retries
/// while a sheet or card is still opening.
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
        // A screen point belongs to no view: it is given to the run's window as it stands.
        if case .screen(let global) = target {
            let point = window.convertPoint(fromScreen: DemoDriver.screenPoint(global))
            return Hit(window: window, point: point,
                       detail: "screen point, global \(Int(global.x)),\(Int(global.y))")
        }
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate) else { continue }
            if var hit = resolve(target, views: views, window: candidate) {
                let global = hit.global
                hit.detail += (candidate === window ? " in the window"
                    : candidate === NSApp.modalWindow ? " in the modal window"
                    : candidate.sheetParent == nil ? " in the panel \(candidate.title)" : " in a sheet")
                    + " at window \(Int(hit.point.x)),\(Int(hit.point.y))"
                    + ", global \(Int(global.x)),\(Int(global.y))"
                    + ", window frame \(DemoDriver.globalRect(candidate.frame).map(Int.init))"
                return hit
            }
        }
        return nil
    }

    /// What a `wait {until}` step's condition hit, or nil while it does not hold. A selection
    /// is the document canvas's own, in the window behind any sheet.
    static func holds(_ condition: DemoCondition, in window: NSWindow) -> String? {
        switch condition {
        case .selection:
            guard let views = visibleViews(window),
                  let canvas = views.lazy.compactMap({ $0 as? ImageCanvasView }).first,
                  let bounds = canvas.selectionRect
            else { return nil }
            return "a selection, bounds \([bounds.minX, bounds.minY, bounds.width, bounds.height].map(Int.init))"
        case .target(let target):
            return resolve(target, in: window)?.detail
        case .idle:
            // `slotRequested`: a commit waiting for an anonymous occupant (recovery autosave)
            // is about to start its own job the moment the slot frees.
            guard DocumentJobs.active == nil, !BackgroundWork.occupied,
                  !BackgroundWork.slotRequested else { return nil }
            return "no job running"
        }
    }

    /// A slider's knob now and where its centre sits at `value`. The path is linear in the
    /// slider's own value along the bar (a card row's slider travels on its row's
    /// `SliderScale`, so `value` is mapped through it first) and measured from the knob's
    /// current centre, so the press lands on the knob and the drag moves it by the value's
    /// share of the knob's travel. `target` is `{"slider"}` (its row's label) or `{"id"}`
    /// (the slider's identifier).
    static func slide(_ target: DemoTarget, to value: Double, in window: NSWindow)
        -> (from: Hit, to: Hit)? {
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate),
                  let slider = slider(target, among: views),
                  let cell = slider.cell as? NSSliderCell
            else { continue }
            let knob = cell.knobRect(flipped: slider.isFlipped)
            let bar = cell.barRect(flipped: slider.isFlipped)
            let travel = max(bar.width - knob.width, 1)
            let span = slider.maxValue - slider.minValue
            func fraction(_ v: Double) -> CGFloat {
                span > 0 ? CGFloat(min(max((v - slider.minValue) / span, 0), 1)) : 0
            }
            let aim = (slider.superview as? CardControlRow)?.sliderScale.travel(value) ?? value
            let x = knob.midX + (fraction(aim) - fraction(slider.doubleValue)) * travel
            let from = slider.convert(NSPoint(x: knob.midX, y: knob.midY), to: nil)
            return (Hit(window: candidate, point: from,
                        detail: "NSSlider knob at \(slider.doubleValue)"),
                    Hit(window: candidate, point: slider.convert(NSPoint(x: x, y: knob.midY), to: nil)))
        }
        return nil
    }

    /// What a `choose` step picks from: a pop-up button, or an options-bar pop-up
    /// (`OptionPopupControl`, a custom view that pops its own menu on a press).
    enum PopUp {
        case button(NSPopUpButton)
        case option(OptionPopupControl)

        func offers(_ item: String) -> Bool {
            switch self {
            case .button(let button): return button.indexOfItem(withTitle: item) >= 0
            case .option(let control): return control.offers(item)
            }
        }

        /// Picks the item as its menu does: the button's selection and action, or the
        /// control's own write and edit.
        func choose(_ item: String) {
            switch self {
            case .button(let button):
                button.selectItem(withTitle: item)
                if let action = button.action {
                    NSApp.sendAction(action, to: button.target, from: button)
                }
            case .option(let control):
                control.choose(item)
            }
        }
    }

    /// The enabled pop-up a `{"id"}` target names and the point a click on it aims at. The id
    /// is the pop-up's own or a row's that holds it: the card rows (`cardPopupRow`, the RAW
    /// Develop card's) carry their identifier on the row, and the options bar names each of
    /// its controls by its descriptor's id (`ToolOptionsBar`).
    static func popUp(_ target: DemoTarget, in window: NSWindow) -> (hit: Hit, popUp: PopUp)? {
        guard case .identifier(let id) = target else { return nil }
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate),
                  let named = views.first(where: { matches($0, id) })
            else { continue }
            for view in [named] + descendants(named) {
                let found: (NSView, PopUp)?
                if let button = view as? NSPopUpButton, button.isEnabled {
                    found = (button, .button(button))
                } else if let control = view as? OptionPopupControl {
                    found = (control, .option(control))
                } else {
                    found = nil
                }
                if let (control, popUp) = found, let hit = center(control, candidate) {
                    return (hit, popUp)
                }
            }
        }
        return nil
    }

    /// The enabled colour well a `pick` step's `{"id"}` names (the well's own id or a view
    /// holding it) and the point a click on it aims at.
    static func colorWell(_ target: DemoTarget, in window: NSWindow) -> (hit: Hit, well: NSColorWell)? {
        guard case .identifier(let id) = target else { return nil }
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate),
                  let named = views.first(where: { matches($0, id) })
            else { continue }
            for view in [named] + descendants(named) {
                if let well = view as? NSColorWell, well.isEnabled, let hit = center(well, candidate) {
                    return (hit, well)
                }
            }
        }
        return nil
    }

    /// What a `scroll` step moves: the clip view of the scroll view holding the target, its
    /// origin now and the origin that brings the target's top 8 pt inside the visible top
    /// (clamped to how far the view scrolls), and the point over the scroll view the pointer
    /// rests on while it scrolls: the middle of its visible width, a third of the way down.
    static func scroll(to target: DemoTarget, in window: NSWindow)
        -> (clip: NSClipView, from: NSPoint, to: NSPoint, over: Hit)? {
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate),
                  let view = scrollable(target, among: views),
                  let scroll = view.enclosingScrollView, let document = scroll.documentView
            else { continue }
            let clip = scroll.contentView
            let rect = document.convert(view.bounds, from: view)
            let visible = clip.bounds
            let margin: CGFloat = 8
            let wanted = document.isFlipped ? rect.minY - margin
                : rect.maxY + margin - visible.height
            let most = max(0, document.frame.height - visible.height)
            let to = NSPoint(x: visible.minX, y: min(max(wanted, 0), most))
            let frame = scroll.convert(scroll.bounds, to: nil)
            let over = Hit(window: candidate, point: NSPoint(x: frame.midX, y: frame.maxY - frame.height / 3),
                           detail: "NSScrollView at \(Int(frame.minX)),\(Int(frame.minY)) "
                               + "\(Int(frame.width))x\(Int(frame.height)), scrolling by "
                               + "\(Int(to.y - visible.minY))")
            return (clip, visible.origin, to, over)
        }
        return nil
    }

    /// The view a `scroll` step brings into view: an identified view, an enabled button by
    /// title, or the slider on a label's row.
    private static func scrollable(_ target: DemoTarget, among views: [NSView]) -> NSView? {
        switch target {
        case .identifier(let id): return views.first { matches($0, id) }
        case .button(let title):
            return views.compactMap { $0 as? NSButton }.first { $0.title == title && $0.isEnabled }
        case .slider(let label): return slider(labeled: label, among: views)
        default: return nil
        }
    }

    private static func matches(_ view: NSView, _ id: String) -> Bool {
        view.accessibilityIdentifier() == id || view.identifier?.rawValue == id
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

    /// The modal window's sheet chain, then the window's sheets (deepest first), then the
    /// app's visible panels (Window ▸ Styles, File ▸ Automate's Actions window, and the
    /// document's History, Snapshots and Layer Comps), each after its own sheets (Save
    /// Recording's name question is an alert sheet on the Actions window, Snapshots' New… and
    /// Rename… questions are alert sheets on the Snapshots panel), then the window.
    private static func searchOrder(_ window: NSWindow) -> [NSWindow] {
        func chain(_ root: NSWindow) -> [NSWindow] {
            var windows = [root]
            while let sheet = windows.last?.attachedSheet { windows.append(sheet) }
            return windows.reversed()
        }
        var order: [NSWindow] = []
        if let modal = NSApp.modalWindow, modal !== window, modal.sheetParent == nil {
            order = chain(modal)
        }
        return order + chain(window).dropLast()
            + NSApp.windows.filter { isPanel($0, of: window) }.flatMap(chain) + [window]
    }

    /// Whether `candidate` is a panel a run searches and accepts as key: a visible panel of the
    /// run's own document (History, Snapshots and Layer Comps are `JobEscapePanel`s, and Window
    /// ▸ History makes its panel key, so a run that refused it re-keyed the document window),
    /// tested first because those panels float too and another document's must never be
    /// searched; otherwise a visible floating panel (the Styles panel, whose clicks leave the
    /// document window key, or File ▸ Automate's Actions window, neither a sheet nor modal).
    /// File ▸ Recover Unsaved Work… is an app-wide panel, neither floating nor a document's, and
    /// the menu makes it key, so it is accepted by its controller.
    static func isPanel(_ candidate: NSWindow, of window: NSWindow) -> Bool {
        guard let panel = candidate as? NSPanel, panel.isVisible, panel !== window,
              panel.sheetParent == nil, panel !== NSApp.modalWindow
        else { return false }
        if let documentPanel = panel as? JobEscapePanel {
            guard let document = documentPanel.jobDocument() else { return false }
            return document.windowControllers.contains { $0.window === window }
        }
        return panel.isFloatingPanel || panel.windowController is RecoveryWindowController
    }

    /// The window a `place` step moves: the app's visible window with this title that is
    /// neither the run's window nor a sheet.
    static func placeable(_ title: String, besides window: NSWindow) -> NSWindow? {
        NSApp.windows.first {
            $0.isVisible && $0.title == title && $0 !== window && $0.sheetParent == nil
        }
    }

    /// The open or save panel a `panel` step answers: the deepest one in the modal window's
    /// or the run's window's sheet chain (Export's save panel is a sheet on its sheet).
    static func filePanel(over window: NSWindow) -> NSSavePanel? {
        searchOrder(window).lazy.compactMap { $0 as? NSSavePanel }.first { $0.isVisible }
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
        case .tool(let tool, let at):
            guard let rail = views.lazy.compactMap({ $0 as? ToolRailView }).first,
                  let point = rail.slotPoint(for: tool, at: at ?? CGPoint(x: 0.5, y: 0.5))
            else { return nil }
            return Hit(window: window, point: rail.convert(point, to: nil), detail: "ToolRailView slot")
        case .canvas(let pixel):
            // The canvas's bounds are the image's pixels, row 0 at the top (it is flipped), so
            // a pixel is a canvas point; `convert` carries the zoom, scroll and view rotation.
            // Select and Mask's preview is laid out the same way inside its scroll view, and
            // the sheet is searched first, so the image in front is the one hit. Liquify's
            // preview is the layer's proxy, so a canvas pixel goes through the layer's frame.
            // The Develop RAW card's Local Masks preview takes oriented source pixels through
            // its gesture view's mapping (Fit or 100%), nil while the preview is blank.
            guard let canvas = views.first(where: {
                $0 is ImageCanvasView || $0 is RefinementCanvasView || $0 is LiquifyCanvasView
                    || $0 is RawLocalGestureView
            }) else { return nil }
            var mapped: CGPoint? = pixel
            if let liquify = canvas as? LiquifyCanvasView { mapped = liquify.point(canvasPixel: pixel) }
            if let local = canvas as? RawLocalGestureView { mapped = local.mapping()?.displayPoint(pixel) }
            guard let point = mapped, canvas.visibleRect.contains(point) else { return nil }
            let hit = canvas.convert(point, to: nil)
            // A modal card (`ModalCardWindowController`: Develop RAW, Batch) holds every event,
            // so a point of the document's canvas under it is not there to press: a stroke
            // aimed at the card's preview would otherwise land on the canvas behind it.
            if let card = NSApp.modalWindow, card !== window, card.isVisible,
               card.windowController is ModalCardWindowController,
               card.frame.contains(window.convertPoint(toScreen: hit)) {
                return nil
            }
            return Hit(window: window, point: hit, detail: "\(type(of: canvas))")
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
        case .mask(let name):
            return views.lazy.compactMap { $0 as? LayerCellView }
                .first { $0.layerName == name }
                .flatMap { $0.maskThumbnail }
                .flatMap { center($0, window) }
        case .disclosure(let name):
            return views.lazy.compactMap { $0 as? LayerCellView }
                .first { $0.layerName == name }
                .flatMap { $0.disclosureControl }
                .flatMap { center($0, window) }
        case .tab(let title):
            // Each panel has its own tab row; the hidden panels' rows are filtered out above.
            for row in views.compactMap({ $0 as? PanelTabsView }) where !row.visibleRect.isEmpty {
                guard let point = row.tabCenter(titled: title) else { continue }
                return Hit(window: window, point: row.convert(point, to: nil),
                           detail: "PanelTabsView tab \(title)")
            }
            // A system tab view (Settings' Shortcuts, Models, MCP, Cloud) draws its tabs too.
            for tabs in views.compactMap({ $0 as? NSTabView }) where !tabs.visibleRect.isEmpty {
                guard let point = tabCenter(tabs, titled: title) else { continue }
                return Hit(window: window, point: tabs.convert(point, to: nil),
                           detail: "NSTabView tab \(title)")
            }
            return nil
        case .within(let id, let at):
            guard let view = views.first(where: { matches($0, id) }), !view.visibleRect.isEmpty
            else { return nil }
            let bounds = view.bounds
            let y = view.isFlipped ? bounds.minY + at.y * bounds.height
                : bounds.maxY - at.y * bounds.height
            let point = view.convert(NSPoint(x: bounds.minX + at.x * bounds.width, y: y), to: nil)
            return Hit(window: window, point: point, detail: "\(type(of: view)) at (\(at.x), \(at.y))")
        case .swatch(let name):
            return views.lazy.compactMap { $0 as? StyleSwatchView }
                .first { $0.accessibilityLabel() == name }
                .flatMap { center($0, window) }
        case .rail(let part):
            guard let rail = views.lazy.compactMap({ $0 as? ToolRailView }).first,
                  let point = rail.swatchPoint(part)
            else { return nil }
            return Hit(window: window, point: rail.convert(point, to: nil),
                       detail: "ToolRailView \(part.rawValue)")
        case .navigator(let pixel):
            // The visible Navigator's thumbnail (hidden tabs are filtered out above); nil while
            // it shows no thumbnail.
            for navigator in views.compactMap({ $0 as? NavigatorView })
                where !navigator.visibleRect.isEmpty {
                guard let point = navigator.viewPoint(canvasPixel: pixel),
                      navigator.visibleRect.contains(point)
                else { continue }
                return Hit(window: window, point: navigator.convert(point, to: nil),
                           detail: "NavigatorView thumbnail")
            }
            return nil
        case .row(let name):
            // Only the rows on screen: a row scrolled out of its table is not there to click.
            let tables = views.compactMap { $0 as? NSTableView }
            for table in tables where !table.visibleRect.isEmpty {
                let shown = table.rows(in: table.visibleRect)
                for row in shown.lowerBound..<shown.upperBound {
                    for column in 0..<table.numberOfColumns {
                        guard let cell = table.view(atColumn: column, row: row,
                                                    makeIfNecessary: false),
                              let (text, label) = rowLabel(cell), text == name
                        else { continue }
                        return Hit(window: window, point: textPoint(label, in: table),
                                   detail: "\(type(of: table)) row \(row) (\(type(of: cell)))")
                    }
                }
            }
            return nil
        case .rowAt(let index):
            // The first table on screen with that row (panels are searched before the
            // document window, so History's list comes before the Layers panel's), aimed as a
            // named row is, at its label's text.
            for table in views.compactMap({ $0 as? NSTableView }) where !table.visibleRect.isEmpty {
                let row = index < 0 ? table.numberOfRows + index : index
                let shown = table.rows(in: table.visibleRect)
                guard row >= 0, row < table.numberOfRows,
                      (shown.lowerBound..<shown.upperBound).contains(row)
                else { continue }
                let label = (0..<table.numberOfColumns).lazy
                    .compactMap { table.view(atColumn: $0, row: row, makeIfNecessary: false) }
                    .compactMap { rowLabel($0) }.first?.label
                let rect = table.rect(ofRow: row)
                let point = label.map { textPoint($0, in: table) }
                    ?? table.convert(NSPoint(x: rect.midX, y: rect.midY), to: nil)
                return Hit(window: window, point: point,
                           detail: "\(type(of: table)) row \(row) of \(table.numberOfRows)")
            }
            return nil
        case .screen:
            return nil  // resolved before any window is searched
        }
    }

    /// The centre of the tab titled `title` in a system tab view, in its own coordinates. AppKit
    /// gives no tab's rect, but `tabViewItem(at:)` names the item under a point (nil off the
    /// tabs), so the view's bounds are sampled every 3 pt and the item's hits are averaged.
    /// Nil when no item has that label or none of its tab is hit.
    private static func tabCenter(_ tabs: NSTabView, titled title: String) -> NSPoint? {
        guard let item = tabs.tabViewItems.first(where: { $0.label == title }) else { return nil }
        let bounds = tabs.bounds
        var sumX: CGFloat = 0, sumY: CGFloat = 0, count: CGFloat = 0
        for y in stride(from: bounds.minY, through: bounds.maxY, by: 3) {
            for x in stride(from: bounds.minX, through: bounds.maxX, by: 3) {
                let point = NSPoint(x: x, y: y)
                guard tabs.tabViewItem(at: point) === item else { continue }
                sumX += x
                sumY += y
                count += 1
            }
        }
        return count > 0 ? NSPoint(x: sumX / count, y: sumY / count) : nil
    }

    /// A table row's name and the label a `{"row"}` click aims at. A Layers row is its layer's
    /// name, aimed at its kind line: the name field takes a click on the selected row as a
    /// rename. Any other row is its first label with text (History's and Snapshots' cells are
    /// one label, a Paths row's name comes before its meta line), less History's marks ("● "
    /// the current state, "✎ " the History Brush's source) and everything from its first "·"
    /// on (" · Saved", Snapshots' "  ·  3220 × 2147").
    private static func rowLabel(_ cell: NSView) -> (name: String, label: NSTextField)? {
        if let layer = cell as? LayerCellView { return (layer.layerName, layer.kindLabel) }
        guard let field = descendants(cell).lazy.compactMap({ $0 as? NSTextField })
            .first(where: { !$0.isHiddenOrHasHiddenAncestor && !$0.stringValue.isEmpty })
        else { return nil }
        var rest = Substring(field.stringValue)
        while let first = rest.first, first == "●" || first == "✎" {
            rest = rest.dropFirst().drop(while: \.isWhitespace)
        }
        // A wrapping label's first line: a recovery row is "orange-chair.jpg\n<its date>".
        if let line = rest.firstIndex(where: \.isNewline) { rest = rest[..<line] }
        if let dot = rest.firstIndex(of: "·") { rest = rest[..<dot] }
        return (rest.trimmingCharacters(in: .whitespaces), field)
    }

    /// The middle of a label's text, not of its frame: a table stretches a one-label cell to
    /// the column's width and the row's height, and its text sits at the left and top. Kept
    /// inside the table's visible rect.
    private static func textPoint(_ label: NSTextField, in table: NSTableView) -> NSPoint {
        let frame = label.convert(label.bounds, to: nil)
        let text = label.intrinsicContentSize
        let width = text.width > 0 ? min(text.width, frame.width) : frame.width
        let height = text.height > 0 ? min(text.height, frame.height) : frame.height
        let visible = table.convert(table.visibleRect, to: nil).insetBy(dx: 2, dy: 2)
        return NSPoint(x: min(max(frame.minX + width / 2, visible.minX), visible.maxX),
                       y: min(max(frame.maxY - height / 2, visible.minY), visible.maxY))
    }

    /// Whether the checkbox a click's target names is checked now, or nil when the target is
    /// no checkbox on screen: an options-bar `OptionCheckboxControl`, or an `NSButton` whose
    /// cell shows its state (a checkbox, radio or toggle; a push button shows none).
    static func isOn(_ target: DemoTarget, in window: NSWindow) -> Bool? {
        for candidate in searchOrder(window) {
            guard let views = visibleViews(candidate) else { continue }
            let found: NSView?
            switch target {
            case .identifier(let id): found = views.first { matches($0, id) }
            case .button(let title):
                found = views.compactMap { $0 as? NSButton }.first { $0.title == title && $0.isEnabled }
            default: return nil
            }
            guard let named = found else { continue }
            for view in [named] + descendants(named) {
                if let box = view as? OptionCheckboxControl { return box.isOn }
                if let button = view as? NSButton,
                   let cell = button.cell as? NSButtonCell, !cell.showsStateBy.isEmpty {
                    return button.state == .on
                }
            }
            return nil
        }
        return nil
    }

    /// The sheets, modal windows and floating panels in front of the document's window: the
    /// dialogs a take checks against the recorded content (`DemoRun.noteDialogs`).
    static func dialogs(over window: NSWindow) -> [NSWindow] {
        searchOrder(window).filter { $0 !== window && $0.isVisible }
    }

    /// The enabled slider a `{"slider"}` or `{"id"}` target names.
    private static func slider(_ target: DemoTarget, among views: [NSView]) -> NSSlider? {
        switch target {
        case .slider(let label):
            return slider(labeled: label, among: views)
        case .identifier(let id):
            return views.lazy.compactMap { $0 as? NSSlider }.first {
                $0.isEnabled && ($0.accessibilityIdentifier() == id || $0.identifier?.rawValue == id)
            }
        default:
            return nil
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
