import AppKit

// The Layers panel's count, kind filter and filter bar, through the panel's own controls:
// "layers panel count" (one unit, leaves, filtered or not, and the line naming the edited layer a
// filter hides), "layers panel fill kind" (fill layers as their own kind in the pop-up, the rows'
// meta line and `find_layers`) and "layers panel filter row" (the name field, both pop-ups and the
// footer laid out whole at two widths). The count label is private, so it is read by reflection;
// the controls are found by their accessibility identifiers.

/// The panel's count label (`layerCountLabel`), by reflection over its private slot.
private func lpfCountLabel(_ panel: LayersPanelViewController) throws -> NSTextField {
    guard let label = Mirror(reflecting: panel).children
        .first(where: { $0.label == "layerCountLabel" })?.value as? NSTextField else {
        throw ProbeFailure(description: "the panel has no layerCountLabel")
    }
    return label
}

/// Picks `title` in the kind pop-up and sends the pop-up's own action, as a pick does.
private func lpfChoose(_ popup: NSPopUpButton, _ title: String) throws {
    try require(popup.itemTitles.contains(title),
                "the kind pop-up lists no \"\(title)\": \(popup.itemTitles)")
    popup.selectItem(withTitle: title)
    try uiSend(popup, "kind \(title)")
    RunLoop.main.run(until: Date().addingTimeInterval(0.02))
}

/// The poster the count cases read: the fixture's layer, three ellipse shape layers in one group,
/// and a text layer, MATCH DAY, on top and active. Five leaves, six entries.
private func lpfPoster(_ document: ImageDocument) throws {
    var shapes: [Int] = []
    for x in [4, 30, 56] {
        let reply = try agentOK("add_shape_layer", document, [
            "kind": "ellipse", "x": x, "y": 20, "w": 20, "h": 20, "fill": "#E63946",
        ])
        guard let index = reply["layer"] as? Int else {
            throw ProbeFailure(description: "add_shape_layer gave no layer: \(reply)")
        }
        shapes.append(index)
    }
    _ = try agentOK("group_layers", document, ["layers": shapes])
    _ = try agentOK("add_text_layer", document, ["text": "MATCH DAY", "x": 4, "y": 4])
    try pumpUntil({ !BackgroundWork.occupied && DocumentJobs.active == nil }, seconds: 30)
    guard let doc = document.doc else { throw ProbeFailure(description: "the poster has no image") }
    try require(doc.layerCount == 6 && doc.layerTree.pixelLayerCount == 5,
                "the poster holds \(doc.layerCount) entries")
    try require(doc.layerInfo(document.activeLayerIndex)?.name == "MATCH DAY",
                "the active layer is \(doc.layerInfo(document.activeLayerIndex)?.name ?? "none")")
}

private final class PanelFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func expect(_ got: String?, _ want: String?, _ what: String) {
        if got != want { failures.append("\(what): \(got.map { "\"\($0)\"" } ?? "nil"), want "
            + "\(want.map { "\"\($0)\"" } ?? "nil")") }
    }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func row(_ what: String, _ body: () throws -> Void) {
        do { try body() } catch { failures.append("\(what): \(error)") }
    }

    func finish() throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; "))
        }
    }
}

/// "layers panel count": the count reads leaves in both states, a group row counted apart, and
/// names the edited layer while the filter hides it.
func verifyLayersPanelCount() throws {
    let findings = PanelFindings("[layers panel count]")
    let document = try fixture(width: 96, height: 72)
    defer { document.close() }
    let controller = try editor(document)
    try lpfPoster(document)
    guard let panel = controller.layersPanel else { throw ProbeFailure(description: "no Layers panel") }
    _ = panel.view
    panel.reload()
    let label = try lpfCountLabel(panel)
    let kind = try uiControl(panel.view, id: "layers.filter.kind", as: NSPopUpButton.self)
    findings.expect(label.stringValue, "5 layers", "unfiltered")
    findings.expect(label.toolTip, nil, "unfiltered tooltip")
    let hides = "The blend mode, Opacity and the Layer menu act on"

    findings.row("Shape") {
        try lpfChoose(kind, "Shape")
        findings.expect(label.stringValue, "Filtered 3 of 5\nediting MATCH DAY", "Shape, text active")
        findings.expect(label.toolTip, "3 of the document's 5 layers match the filter. \(hides) "
            + "“MATCH DAY”, which the filter hides.", "Shape tooltip, text active")
        try require(!panel.rows.isEmpty, "the Shape filter lists no row")
        let shape = panel.rows[0].index
        panel.tableView.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
        panel.tableViewSelectionDidChange(
            Notification(name: NSTableView.selectionDidChangeNotification, object: panel.tableView))
        RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        try require(document.activeLayerIndex == shape, "the click left \(document.activeLayerIndex) active")
        findings.expect(label.stringValue, "Filtered 3 of 5", "Shape, a shape active")
        findings.expect(label.toolTip, "3 of the document's 5 layers match the filter.",
                        "Shape tooltip, a shape active")
        let name = document.doc?.layerInfo(shape)?.name ?? "?"
        try lpfChoose(kind, "Group")
        findings.expect(label.stringValue, "Filtered 0 of 5\n1 group · editing \(name)",
                        "Group, a shape active")
        findings.expect(label.toolTip, "0 of the document's 5 layers match the filter, and 1 group. "
            + "\(hides) “\(name)”, which the filter hides.", "Group tooltip, a shape active")
        try lpfChoose(kind, "All Kinds")
        findings.expect(label.stringValue, "5 layers", "All Kinds again")
        findings.expect(label.toolTip, nil, "All Kinds tooltip")
    }
    try findings.finish()
    print("PASS: layers panel count — \"5 layers\", \"Filtered 3 of 5\" naming the hidden edited "
        + "layer on a second line and in the tooltip, nothing extra once a match is active, a group "
        + "row counted apart, and the plain count back with All Kinds")
}

/// "layers panel fill kind": fill layers are the kind Fill in `find_layers`, the pop-up and the rows'
/// meta line, at 8 and 16 bits.
func verifyLayersPanelFillKind() throws {
    let findings = PanelFindings("[layers panel fill kind]")
    let document = try fixture(width: 64, height: 48)
    defer { document.close() }
    let controller = try editor(document)
    let solid = try agentOK("add_fill_layer", document, ["kind": "solid", "color": "#336699"])
    let gradient = try agentOK("add_fill_layer", document, ["kind": "gradient", "gradient": [
        "stops": [["position": 0, "color": "#203040"], ["position": 1, "color": "#e0d0c0"]],
    ]])
    guard let solidIndex = solid["layer"] as? Int, let gradientIndex = gradient["layer"] as? Int else {
        throw ProbeFailure(description: "add_fill_layer gave no layer: \(solid) \(gradient)")
    }
    let fills = Set([solidIndex, gradientIndex])

    findings.row("find_layers") {
        let reply = try agentCall("find_layers", document, ["kind": "fill"])
        try require(!reply.isError, "find_layers kind fill refused: \(reply.text)")
        let rows = reply.result["layers"] as? [[String: Any]] ?? []
        findings.check(Set(rows.compactMap { $0["index"] as? Int }) == fills && rows.count == 2,
                       "find_layers kind fill gave \(rows), want layers \(fills.sorted())")
        findings.check(rows.allSatisfy { $0["kind"] as? String == "fill" },
                       "find_layers kind fill rows' kinds: \(rows.map { $0["kind"] ?? "nil" })")
        let raster = try agentOK("find_layers", document, ["kind": "raster"])["layers"]
            as? [[String: Any]] ?? []
        findings.check(fills.isDisjoint(with: raster.compactMap { $0["index"] as? Int }),
                       "find_layers kind raster lists a fill layer: \(raster)")
    }
    guard let panel = controller.layersPanel else { throw ProbeFailure(description: "no Layers panel") }
    _ = panel.view
    panel.reload()
    let kind = try uiControl(panel.view, id: "layers.filter.kind", as: NSPopUpButton.self)
    findings.check(kind.itemTitles == ["All Kinds", "Raster", "Adjustment", "Text", "Shape", "Fill",
                                       "Group", "Embedded"],
                   "the kind pop-up lists \(kind.itemTitles)")
    findings.row("the Fill filter") {
        try lpfChoose(kind, "Fill")
        findings.check(Set(panel.rows.map(\.index)) == fills && panel.rows.count == 2,
                       "the Fill filter lists \(panel.rows.map(\.index)), want \(fills.sorted())")
        for (row, model) in panel.rows.enumerated() {
            let cell = panel.tableView.view(atColumn: 0, row: row, makeIfNecessary: true)
                as? LayerCellView
            let want = model.index == solidIndex ? "color fill" : "gradient fill"
            findings.expect(cell?.kindLabel.stringValue, want, "layer \(model.index)'s meta line")
        }
        try lpfChoose(kind, "All Kinds")
    }

    findings.row("16-bit find_layers") {
        let deep = try precisionFixture(width: 64, height: 48)
        defer { deep.close() }
        _ = try editor(deep)
        let added = try agentOK("add_fill_layer", deep, ["kind": "solid", "color": "#336699"])
        let reply = try agentCall("find_layers", deep, ["kind": "fill"])
        try require(!reply.isError, "16-bit find_layers kind fill refused: \(reply.text)")
        let rows = reply.result["layers"] as? [[String: Any]] ?? []
        findings.check(rows.compactMap { $0["index"] as? Int } == [added["layer"] as? Int ?? -1],
                       "16-bit find_layers kind fill gave \(rows), want layer \(added["layer"] ?? "nil")")
    }
    try findings.finish()
    print("PASS: layers panel fill kind — find_layers kind fill lists exactly the fill layers at 8 "
        + "and 16 bits and raster none, the kind pop-up offers Fill, and the rows read color fill "
        + "and gradient fill")
}

/// "layers panel filter row": a standalone panel at content widths 304 and 240, a kind filter on.
func verifyLayersPanelFilterRow() throws {
    let findings = PanelFindings("[layers panel filter row]")
    let document = try fixture(width: 96, height: 72)
    defer { document.close() }
    _ = try editor(document)
    try lpfPoster(document)
    for width in [304.0, 240.0] {
        findings.row("\(Int(width)) pt") {
            try lpfFilterRow(document, width: width, findings)
        }
    }
    try findings.finish()
    print("PASS: layers panel filter row — at 304 and 240 pt the name field shows Filter by name "
        + "whole, both pop-ups have their fitting width, nothing overlaps or leaves the panel, every "
        + "footer button keeps its width, and the count's first line fits")
}

/// One width: the panel as a never-shown borderless window's content, laid out once.
private func lpfFilterRow(_ document: ImageDocument, width: Double,
                          _ findings: PanelFindings) throws {
    let at = "\(Int(width)) pt"
    let panel = LayersPanelViewController()
    panel.document = document
    let window = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: width, height: 600),
                          styleMask: [.borderless], backing: .buffered, defer: true)
    window.isReleasedWhenClosed = false
    window.contentViewController = panel
    window.setContentSize(NSSize(width: width, height: 600))
    defer {
        window.contentViewController = nil
        panel.releaseForWindowClose()
    }
    let root = panel.view
    let search = try uiControl(root, id: "layers.filter.name", as: NSSearchField.self)
    let kind = try uiControl(root, id: "layers.filter.kind", as: NSPopUpButton.self)
    let labels = try uiControl(root, id: "layers.filter.label", as: NSPopUpButton.self)
    try lpfChoose(kind, "Shape")
    root.layoutSubtreeIfNeeded()
    findings.check(abs(root.bounds.width - width) < 0.5, "\(at): the panel is \(root.bounds.width) wide")

    let font = search.font ?? NSFont.systemFont(ofSize: 11)
    let placeholder = (search.placeholderString ?? "") as NSString
    let needed = placeholder.size(withAttributes: [.font: font]).width
    let shown = (search.cell as? NSSearchFieldCell)?.searchTextRect(forBounds: search.bounds).width ?? 0
    findings.check(placeholder == "Filter by name", "\(at): the placeholder is \(placeholder)")
    findings.check(shown >= needed, "\(at): the field's text rect is \(shown) pt for a \(needed) pt "
                   + "placeholder")
    for (name, popup) in [("kind", kind), ("label", labels)] {
        findings.check(popup.frame.width + 0.5 >= popup.fittingSize.width,
                       "\(at): the \(name) pop-up is \(popup.frame.width) pt of its "
                       + "\(popup.fittingSize.width) pt")
    }
    // Alignment rects, the extent the layout places and the control draws.
    let controls: [(String, NSView)] = [("field", search), ("kind", kind), ("label", labels)]
    let inRoot = controls.map { name, view in
        (name, root.convert(view.alignmentRect(forFrame: view.frame), from: view.superview))
    }
    let bounds = root.bounds.insetBy(dx: -0.5, dy: -0.5)
    for (name, rect) in inRoot {
        findings.check(bounds.contains(rect), "\(at): the \(name) control \(rect) leaves the panel")
    }
    for i in inRoot.indices {
        for j in inRoot.indices where j > i {
            let a = inRoot[i].1.insetBy(dx: 0.5, dy: 0.5), b = inRoot[j].1.insetBy(dx: 0.5, dy: 0.5)
            findings.check(!a.intersects(b), "\(at): the \(inRoot[i].0) and \(inRoot[j].0) "
                           + "controls overlap: \(inRoot[i].1) \(inRoot[j].1)")
        }
    }
    for id in ["new", "group", "adjustment", "duplicate", "delete"] {
        let button = try uiControl(root, id: "layers.\(id)", as: NSButton.self)
        findings.check(button.frame.width >= 29.5,
                       "\(at): the footer's \(id) button is \(button.frame.width) pt wide")
    }
    guard width == 304 else { return }
    let count = try lpfCountLabel(panel)
    let first = count.stringValue.components(separatedBy: "\n").first ?? ""
    let countFont = count.font ?? NSFont.systemFont(ofSize: 10)
    let lineWidth = (first as NSString).size(withAttributes: [.font: countFont]).width
    findings.check(first.hasPrefix("Filtered"), "\(at): the count reads \"\(count.stringValue)\"")
    findings.check(lineWidth <= count.frame.width,
                   "\(at): the count's first line \"\(first)\" is \(lineWidth) pt in a "
                   + "\(count.frame.width) pt label")
    findings.check(count.intrinsicContentSize.height <= 36,
                   "\(at): the count is \(count.intrinsicContentSize.height) pt tall")
}
