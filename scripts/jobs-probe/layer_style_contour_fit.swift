import AppKit

// "layer style contour fit": Bevel & Emboss with Contour and Texture on scrolls on a 1280 x 720 pt
// parent, and its two contour rows' "Anti-aliased" checkboxes show in full whatever the scroller
// style: a legacy scroller takes its width beside the pane, not out of it. The scroller style follows
// the system setting and the pointing devices attached, so the case sets each style on the pane's
// scroll view itself. Drop Shadow, which does not scroll, shows its own in full under a legacy one.
// Every sheet is cancelled.

/// The pane's visible checkboxes, by the cell's role (`stcBoxes`' rule).
private func contourFitBoxes(_ root: NSView) -> [NSButton] {
    uiViews(root, as: NSButton.self).filter {
        $0.cell?.accessibilityRole() == .checkBox && !$0.isHiddenOrHasHiddenAncestor
    }
}

/// Checks that every visible checkbox in `scroll`'s document is at least its fitting width and
/// that every visible control ends inside the clip view.
private func contourFitWidths(_ scroll: NSScrollView, _ what: String, _ findings: DialogFindings) {
    guard let document = scroll.documentView else {
        findings.check(false, "\(what): the pane scroll view has no document")
        return
    }
    for box in contourFitBoxes(document) {
        findings.check(box.frame.width + 0.5 >= box.fittingSize.width,
                       String(format: "%@: \"%@\" is %.1f pt wide, under its fitting %.1f pt", what,
                              box.title, box.frame.width, box.fittingSize.width))
    }
    let clip = scroll.contentView
    for control in uiViews(document, as: NSControl.self) where !control.isHiddenOrHasHiddenAncestor {
        let end = control.convert(control.bounds, to: clip).maxX
        findings.check(end <= clip.bounds.maxX + 0.5,
                       String(format: "%@: a %@ ends at %.1f pt, past the clip view's %.1f pt", what,
                              String(describing: type(of: control)), end, clip.bounds.maxX))
    }
}

func verifyLayerStyleContourFit() throws {
    let tag = "[layer style contour fit]"
    let findings = DialogFindings(tag)
    let document = try styleFitDocument()
    defer { document.close() }
    let controller = try editor(document)
    let parent = try styleFitParent(document, height: 720)
    var notes: [String] = []
    for (style, name) in [(NSScroller.Style.legacy, "legacy"), (.overlay, "overlay")] {
        let what = "Bevel & Emboss, \(name) scroller"
        do {
            let sheet = try styleFitOpen(controller, .bevelEmboss, tag)
            let scroll = try uiControl(sheet.view, id: "layer-style.pane", as: NSScrollView.self)
            scroll.scrollerStyle = style
            try styleFitToggle(sheet, "Contour", on: true, tag)
            try styleFitToggle(sheet, "Texture", on: true, tag)
            let reading = styleFitRead(sheet, parent: parent)
            notes.append(String(format: "%@: scroll view %.1f, clip view %.1f, %@", what,
                                scroll.frame.width, scroll.contentView.frame.width, reading.summary))
            findings.check(reading.scrolls, "\(what): the pane does not scroll: \(reading.summary)")
            if style == .legacy {
                findings.check(scroll.contentView.frame.width < scroll.frame.width - 0.5,
                               "\(what): the scroller takes no room beside the clip view")
            }
            let antiAliased = (scroll.documentView.map(contourFitBoxes) ?? [])
                .filter { $0.title == "Anti-aliased" }
            findings.check(antiAliased.count == 2,
                           "\(what): \(antiAliased.count) visible \"Anti-aliased\" boxes, not 2")
            contourFitWidths(scroll, what, findings)
            try styleFitCancel(sheet, tag)
        } catch { findings.check(false, "\(what): \(error)") }
    }
    do {
        let what = "Drop Shadow, legacy scroller"
        let sheet = try styleFitOpen(controller, .dropShadow, tag)
        let scroll = try uiControl(sheet.view, id: "layer-style.pane", as: NSScrollView.self)
        scroll.scrollerStyle = .legacy
        let reading = styleFitRead(sheet, parent: parent)
        notes.append("\(what): \(reading.summary)")
        let antiAliased = (scroll.documentView.map(contourFitBoxes) ?? [])
            .filter { $0.title == "Anti-aliased" }
        findings.check(antiAliased.count == 1,
                       "\(what): \(antiAliased.count) visible \"Anti-aliased\" boxes, not 1")
        contourFitWidths(scroll, what, findings)
        try styleFitCancel(sheet, tag)
    } catch { findings.check(false, "Drop Shadow: \(error)") }
    print("INFO \(tag) \(notes.joined(separator: "; "))")
    try findings.finish()
    print("PASS: \(tag) Bevel & Emboss scrolls with Contour and Texture on, and under a legacy and "
          + "an overlay scroller both \"Anti-aliased\" boxes and every checkbox show in full, every "
          + "control inside the clip view; Drop Shadow's shows in full under a legacy scroller")
}
