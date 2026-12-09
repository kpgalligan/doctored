import AppKit

// "modal card titles", "new document card", "settings card tabs" and "convert dialogs fit": a
// modal card with a heading shows its name once (its window keeps the title and hides the
// text), the New Document card's hint, preset items and message row, the Settings card's height
// per tab and the MCP pane's heading and helper path, Convert to Profile's labels and the
// working-profile pop-up titles, the Gray and CMYK Profile sheets of Convert to Profile included,
// all in the app's fonts (`scripts/probe-support/app_fonts.swift` registers them for the whole
// process at start). Every card a case opens closes with its own Cancel; the one preset a case
// saves is deleted on the way out.

/// A case's failed checks, collected so one run names every one of them.
private final class CardFindings {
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

/// The card's headings that read `title`: `sheet_chrome.swift`'s rule, a 15 pt bold label that
/// is not editable.
private func cardHeadings(_ root: NSView, naming title: String? = nil) -> [NSTextField] {
    let heading = DS.sans(15, weight: .bold)
    return uiViews(root, as: NSTextField.self).filter {
        !$0.isEditable && $0.font == heading && (title == nil || $0.stringValue == title)
    }
}

/// The window keeps `title` for the Window menu and the probes, hides its title text, and the
/// card shows the name once, as its heading.
private func cardTitleShownOnce(_ window: NSWindow, _ title: String, _ findings: CardFindings) {
    findings.check(window.title == title, "\(title): the window's title is \"\(window.title)\"")
    findings.check(window.titleVisibility == .hidden,
                   "\(title): the window shows its title text above the card's heading")
    let headings = window.contentView.map { cardHeadings($0, naming: title).count } ?? 0
    findings.check(headings == 1, "\(title): \(headings) headings read \"\(title)\", not 1")
}

/// The card's Cancel, by its key equivalent.
private func cardCancel(_ card: NSView, _ what: String) throws {
    guard let cancel = buttons(card).first(where: { $0.keyEquivalent == "\u{1b}" }) else {
        throw ProbeFailure(description: "\(what): the card has no Cancel")
    }
    try uiSend(cancel, what)
}

/// Opens a document-modal sheet through `open` and answers the new `T` once it shows.
private func cardOpenSheet<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                                _ what: String, _ open: () -> Void) throws -> T {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    open()
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? T }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 20)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(what): no \(T.self)") }
    return sheet
}

private func cardDismiss(_ sheet: NSViewController, _ what: String) throws {
    try cardCancel(sheet.view, what)
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 20)
}

/// "modal card titles": a modal card with a heading hides its window's title text and keeps the
/// title; one with no heading, or a card that is not a sheet card, shows it. Settings (built, not
/// run), New Document, Color Settings and 32-bit Exposure each show their name once.
func verifyModalCardTitles() throws {
    let tag = "[modal card titles]"
    let findings = CardFindings(tag)
    func row() -> NSStackView {
        makeButtonRow(cancel: NSButton(title: "Cancel", target: nil, action: nil),
                      apply: NSButton(title: "OK", target: nil, action: nil))
    }
    let headed = ModalCardWindowController(
        title: "Probe Card", card: makeSheetView(title: "Probe Card", content: NSView(), buttonRow: row()))
    // `makeSheetView` stacks its content under a title or a hint, so the heading-less card has a hint.
    let bare = ModalCardWindowController(
        title: "Probe Bare", card: makeSheetView(hint: "No heading.", content: NSView(), buttonRow: row()))
    let plain = ModalCardWindowController(
        title: "Probe Plain", card: NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 100)))
    findings.check(headed.window?.titleVisibility == .hidden && headed.window?.title == "Probe Card",
                   "a card with a heading: the title text is not hidden, or the title is lost")
    findings.check(bare.window?.titleVisibility == .visible && bare.window?.title == "Probe Bare",
                   "a card with no heading hides its window's title")
    findings.check(plain.window?.titleVisibility == .visible && plain.window?.title == "Probe Plain",
                   "a card that is not a sheet card hides its window's title")

    let settings = SettingsWindowController(menu: NSApp.mainMenu ?? NSMenu())
    if let window = settings.makeWindow().window {
        cardTitleShownOnce(window, "Settings", findings)
    } else {
        findings.check(false, "Settings: the card has no window")
    }

    let runs: [(title: String, open: () -> Void)] = [
        ("New Document", { _ = NewDocumentSheetController.run() }),
        ("Color Settings", { _ = ColorSettingsWindowController.run() }),
    ]
    for run in runs {
        do {
            try ModalSteps(title: run.title, steps: [
                ("the title once; Cancel", { window in
                    guard let card = window.contentView else { return false }
                    cardTitleShownOnce(window, run.title, findings)
                    try cardCancel(card, "\(tag) \(run.title) Cancel")
                    return true
                }),
            ]).run { run.open() }
        } catch { findings.check(false, "\(run.title): \(error)") }
    }

    let document = try floatFixture()
    defer { document.close() }
    let controller = try editor(document)
    try pumpUntil({ document.retainedPrecisionProjection != nil && controller.canvas.image != nil },
                  seconds: 20)
    do {
        try ModalSteps(title: "32-bit Exposure", steps: [
            ("the title once; Cancel", { window in
                guard let card = window.contentView else { return false }
                cardTitleShownOnce(window, "32-bit Exposure", findings)
                try cardCancel(card, "\(tag) 32-bit Exposure Cancel")
                return true
            }),
        ]).run { controller.showViewExposure(nil) }
    } catch { findings.check(false, "32-bit Exposure: \(error)") }
    try findings.finish()
    print("PASS: modal card titles — a card with a heading hides its window's title text and keeps "
        + "the title, a card without one shows it; Settings, New Document, Color Settings and 32-bit "
        + "Exposure each show their name once")
}

/// The text field beside the row label `title` (the New Document card's `row` stacks).
private func cardRowField(_ card: NSView, _ title: String) throws -> NSTextField {
    for stack in uiViews(card, as: NSStackView.self) {
        let views = stack.arrangedSubviews
        guard let label = views.first as? NSTextField, label.stringValue == title,
              let field = views.dropFirst().compactMap({ $0 as? NSTextField }).first(where: \.isEditable)
        else { continue }
        return field
    }
    throw ProbeFailure(description: "the New Document card has no \(title) field")
}

/// "new document card": the hint is one sentence and the Depth and Color Mode pop-ups carry the
/// other two as tooltips; Save Preset… and Delete Preset are the Preset pop-up's last items,
/// Delete disabled on No Preset; the message row is hidden until there is something to say, and
/// the card grows from its top edge when it shows; a seeded preset selected and deleted through
/// the pop-up's menu leaves the library, the pop-up on No Preset and Delete disabled.
func verifyNewDocumentCard() throws {
    let tag = "[new document card]"
    let findings = CardFindings(tag)
    let hint = "Pixels never change with the resolution — only the print size does."
    let depthTip = "A 32-bit float document holds linear light: its background is the colour's value "
        + "decoded through the profile's tone curve."
    let modeTip = "A CMYK document holds ink in its CMYK profile at 8 or 16 bits: white is bare paper."
    let seeded = "Probe card preset \(getpid())"
    let request = try NewDocumentRequest(width: 64, height: 48, ppi: 72, background: .white)
    _ = try NewDocumentPresetLibrary.save(NewDocumentPreset(name: seeded, request: request, unit: .px),
                                          replace: true)
    defer { try? NewDocumentPresetLibrary.delete(name: seeded) }

    try ModalSteps(title: "New Document", steps: [
        ("the hint, tooltips, preset items, message; Cancel", { window in
            guard let card = window.contentView else { return false }
            card.layoutSubtreeIfNeeded()
            let labels = uiViews(card, as: NSTextField.self).filter { !$0.isEditable }
            findings.check(labels.contains { $0.stringValue == hint },
                           "the hint is not the one sentence: "
                           + (labels.first { $0.stringValue.hasPrefix("Pixels") }?.stringValue ?? "none"))
            let depth = try uiControl(card, id: "new-document-depth", as: NSPopUpButton.self)
            findings.check(depth.toolTip == depthTip, "the Depth tooltip is \"\(depth.toolTip ?? "none")\"")
            let mode = try uiControl(card, id: "new-document-color-mode", as: NSPopUpButton.self)
            findings.check(mode.toolTip == modeTip, "the Color Mode tooltip is \"\(mode.toolTip ?? "none")\"")
            let stickers = uiViews(card, as: StickerButton.self).filter {
                $0.title == "Save Preset…" || $0.title == "Delete Preset"
            }
            findings.check(stickers.isEmpty, "\(stickers.count) preset buttons sit in the card")

            let presets = try uiControl(card, id: "new-document-preset-popup", as: NSPopUpButton.self)
            let items = presets.itemArray
            findings.check(items.count >= 4 && items[items.count - 3].isSeparatorItem
                           && items[items.count - 2].title == "Save Preset…"
                           && items[items.count - 1].title == "Delete Preset",
                           "the Preset pop-up ends \(items.suffix(3).map { $0.isSeparatorItem ? "—" : $0.title })")
            findings.check(presets.indexOfSelectedItem == 0 && items.last?.isEnabled == false,
                           "on No Preset, Delete Preset is enabled or another item is chosen: "
                           + "\(presets.titleOfSelectedItem ?? "none")")

            let message = try uiControl(card, id: "new-document-message", as: NSTextField.self)
            findings.check(message.isHidden, "the empty message row is shown: \"\(message.stringValue)\"")
            let width = try cardRowField(card, "Width")
            let kept = width.stringValue
            width.stringValue = "abc"
            let before = window.frame
            try uiSend(try uiControl(card, id: "new-document-create", as: NSButton.self), "\(tag) Create")
            let after = window.frame
            findings.check(!message.isHidden && !message.stringValue.isEmpty,
                           "a refused Create shows no message: \"\(message.stringValue)\"")
            findings.check(after.height > before.height && abs(after.maxY - before.maxY) <= 0.5,
                           "the message row did not grow the card from its top edge: \(before) → \(after)")
            width.stringValue = kept
            try uiSend(width, "\(tag) the Width field")

            let index = presets.indexOfItem(withTitle: seeded)
            try require(index > 0, "\(tag) the seeded preset is listed: \(presets.itemTitles)")
            presets.selectItem(at: index)
            try uiSend(presets, "\(tag) the seeded preset")
            findings.check(presets.itemArray.last?.isEnabled == true,
                           "Delete Preset is disabled on a listed preset")
            presets.menu?.performActionForItem(at: presets.numberOfItems - 1)
            let names = try NewDocumentPresetLibrary.entries().map(\.name)
            findings.check(!names.contains(seeded), "Delete Preset left the preset: \(names)")
            findings.check(presets.titleOfSelectedItem == "No Preset"
                           && presets.itemArray.last?.isEnabled == false,
                           "after Delete the pop-up shows \(presets.titleOfSelectedItem ?? "none") with "
                           + "Delete \(presets.itemArray.last?.isEnabled == true ? "enabled" : "disabled")")
            try cardCancel(card, "\(tag) Cancel")
            return true
        }),
    ]).run { _ = NewDocumentSheetController.run() }
    try findings.finish()
    print("PASS: new document card — one hint sentence and two tooltips; Save Preset… and Delete Preset "
        + "end the Preset pop-up; the message row shows only with a message and grows the card from "
        + "its top; Delete through the menu removes the chosen preset and returns to No Preset")
}

/// The text the helper path view shows and the character index each of its laid-out lines
/// starts at: an `NSTextView` through its own layout manager; an `NSTextField` through a TextKit 1
/// stack built from its attributed string, line break mode and preferred width.
private func cardLines(_ view: NSView) -> (text: String, starts: [Int])? {
    let storage: NSTextStorage, layout: NSLayoutManager, container: NSTextContainer
    if let textView = view as? NSTextView, let manager = textView.layoutManager,
       let box = textView.textContainer, let text = textView.textStorage {
        storage = text
        layout = manager
        container = box
    } else if let field = view as? NSTextField {
        let attributed = NSMutableAttributedString(attributedString: field.attributedStringValue)
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = field.lineBreakMode
        attributed.addAttribute(.paragraphStyle, value: style,
                                range: NSRange(location: 0, length: attributed.length))
        storage = NSTextStorage(attributedString: attributed)
        layout = NSLayoutManager()
        container = NSTextContainer(size: NSSize(width: field.preferredMaxLayoutWidth,
                                                 height: .greatestFiniteMagnitude))
        layout.addTextContainer(container)
        storage.addLayoutManager(layout)
    } else {
        return nil
    }
    layout.ensureLayout(for: container)
    var starts: [Int] = []
    layout.enumerateLineFragments(forGlyphRange: layout.glyphRange(for: container)) { _, _, _, glyphs, _ in
        starts.append(layout.characterIndexForGlyph(at: glyphs.location))
    }
    return (storage.string, starts)
}

/// "settings card tabs": the Settings card is as tall as the selected tab, each at most 700 pt,
/// with its top edge kept, so MCP is shorter than Shortcuts; the MCP pane has no heading of its
/// own and keeps "doctored‑mcp" whole; a helper path of several components with spaces and
/// hyphens breaks only after a "/".
func verifySettingsCardTabs() throws {
    let tag = "[settings card tabs]"
    let findings = CardFindings(tag)
    let settings = SettingsWindowController(menu: NSApp.mainMenu ?? NSMenu())
    guard let window = settings.makeWindow().window, let card = window.contentView else {
        throw ProbeFailure(description: "\(tag) the card has no window")
    }
    let top = window.frame.maxY
    var heights: [String: CGFloat] = [:]
    for item in settings.tabs.tabViewItems {
        settings.tabs.selectTabViewItem(item)
        card.layoutSubtreeIfNeeded()
        let fitted = window.frameRect(forContentRect: NSRect(origin: .zero, size: card.fittingSize)).height
        let height = window.frame.height
        heights[item.label] = height
        findings.check(abs(height - fitted) <= 0.5,
                       "\(item.label): the card is \(height) pt, its content fits \(fitted) pt")
        findings.check(height <= 700, "\(item.label): the card is \(height) pt, over 700")
        findings.check(abs(window.frame.maxY - top) <= 0.5,
                       "\(item.label): the top edge moved from \(top) to \(window.frame.maxY)")
    }
    print("\(tag) the card's height per tab: " + settings.tabs.tabViewItems.map {
        "\($0.label) \(Int(heights[$0.label] ?? 0)) pt"
    }.joined(separator: ", "))
    findings.check((heights["MCP"] ?? 0) < (heights["Shortcuts"] ?? 0),
                   "MCP (\(heights["MCP"] ?? 0) pt) is not shorter than Shortcuts "
                   + "(\(heights["Shortcuts"] ?? 0) pt)")

    let pane = settings.mcp
    let headings = cardHeadings(pane)
    findings.check(headings.isEmpty, "the MCP pane has a heading: \(headings.map(\.stringValue))")
    let blurb = uiViews(pane, as: NSTextField.self)
        .filter { $0.accessibilityIdentifier().hasPrefix("settings.mcp.blurb") }
        .map(\.stringValue).joined(separator: " ")
    findings.check(blurb.contains("doctored\u{2011}mcp") && !blurb.contains("doctored-mcp"),
                   "the blurb spells the helper with a plain hyphen: \(blurb)")

    let path = "/" + ["Volumes", "Probe Disk-One", "client projects-2026 archive",
                      "Shared work-in-progress folder", "another long-named folder here",
                      "Doctored copy-two.app", "Contents", "Helpers", "doctored-mcp"]
        .joined(separator: "/")
    let pasteboard = NSPasteboard(name: NSPasteboard.Name("rz-card-tabs-\(getpid())"))
    defer { pasteboard.releaseGlobally() }
    let long = MCPSettingsPane(helperURL: URL(fileURLWithPath: path), pasteboard: pasteboard)
    long.layoutSubtreeIfNeeded()
    let helper = try uiControl(long, id: "settings.mcp.helper", as: NSView.self)
    if let laidOut = cardLines(helper) {
        let (text, starts) = laidOut
        let characters = Array(text.utf16)
        let ends = Array(starts.dropFirst()) + [characters.count]
        let lines = zip(starts, ends).map {
            String(decoding: characters[$0.0..<max($0.0, $0.1)], as: UTF16.self)
        }
        print("\(tag) the helper path (\(type(of: helper))) lays out as \(lines.map { "\"\($0)\"" })")
        findings.check(text == path, "the helper view shows \"\(text)\"")
        findings.check(starts.count > 2, "the long path takes \(starts.count) lines, not more than two")
        let bad = starts.dropFirst().filter { $0 == 0 || $0 > characters.count || characters[$0 - 1] != 0x2F }
        findings.check(bad.isEmpty, "\(bad.count) lines start somewhere other than after a \"/\": \(lines)")
    } else {
        findings.check(false, "the helper path is a \(type(of: helper)), not text")
    }
    try findings.finish()
    print("PASS: settings card tabs — the card follows the selected tab (MCP \(Int(heights["MCP"] ?? 0)) "
        + "pt, Shortcuts \(Int(heights["Shortcuts"] ?? 0)) pt) with its top kept; the MCP pane has no "
        + "heading, keeps doctored‑mcp whole and breaks the helper path only after a \"/\"")
}

/// The pop-up shows a working profile's whole title, "<name> (working)" (or "Working CMYK (none
/// set)"), and carries it as its tooltip.
private func cardWorkingTitleFits(_ popup: NSPopUpButton, _ row: String, _ findings: CardFindings) {
    let title = popup.titleOfSelectedItem ?? ""
    findings.check(title.hasSuffix(" (working)") || title == "Working CMYK (none set)",
                   "\(row): the profile reads \"\(title)\"")
    // The cell's title rect is as wide as the title when it fits and as wide as the room when it
    // does not, so a title narrower than its rect is drawn whole.
    let font = popup.font ?? NSFont.systemFont(ofSize: NSFont.systemFontSize)
    let needed = (title as NSString).size(withAttributes: [.font: font]).width
    let drawn = (popup.cell as? NSPopUpButtonCell)?.titleRect(forBounds: popup.bounds).width ?? 0
    print("[convert dialogs fit] \(row): \"\(title)\" needs \(needed) pt; the pop-up draws \(drawn) pt")
    findings.check(needed <= drawn, "\(row): \"\(title)\" needs \(needed) pt, the pop-up draws \(drawn)")
    findings.check(popup.toolTip == title, "\(row): the tooltip is \"\(popup.toolTip ?? "none")\"")
}

/// Convert to Profile's column-0 labels each fit the column.
private func cardConvertLabelsFit(_ controller: EditorViewController, _ findings: CardFindings) throws {
    let tag = "[convert dialogs fit]"
    let convert = try cardOpenSheet(controller, ConvertProfileSheetController.self, tag) {
        controller.convertToProfile(nil)
    }
    convert.view.layoutSubtreeIfNeeded()
    for grid in uiViews(convert.view, as: NSGridView.self) {
        let column = grid.column(at: 0).width
        for row in 0..<grid.numberOfRows {
            guard let label = grid.cell(atColumnIndex: 0, rowIndex: row).contentView as? NSTextField
            else { continue }
            let width = label.intrinsicContentSize.width
            findings.check(width <= column, "Convert to Profile: \"\(label.stringValue)\" "
                           + "needs \(width) pt of the \(column) pt column")
        }
    }
    try cardDismiss(convert, "\(tag) Convert to Profile Cancel")
}

/// The CMYK fixture's profile: macOS's own.
private let cardGenericCMYK = URL(
    fileURLWithPath: "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc")

/// A Gray or CMYK Profile sheet's pop-up: the working title fits and is the tooltip, the pop-up
/// keeps the grid's second column (`sheetWidth - sheetInset * 2 - 90 - 12`), and the tooltip
/// follows a real choice: another profile first, then the longest title, so at least one step
/// moves the selection whatever profiles the machine has installed.
private func cardProfileSheetFits(_ popup: NSPopUpButton, _ row: String, _ findings: CardFindings) throws {
    cardWorkingTitleFits(popup, row, findings)
    let pinned = sheetWidth - sheetInset * 2 - 90 - 12
    findings.check(abs(popup.frame.width - pinned) <= 0.5,
                   "\(row): the pop-up is \(popup.frame.width) pt wide, not the column's \(pinned)")
    let titles = popup.itemTitles
    guard titles.count >= 2 else {
        findings.check(false, "\(row): the pop-up lists \(titles.count) profile, not two or more")
        return
    }
    let longest = titles.indices.max { titles[$0].count < titles[$1].count } ?? 0
    let other = longest != 0 ? 0 : 1
    for (index, step) in [(other, "another profile"), (longest, "the longest title")] {
        popup.selectItem(at: index)
        try uiSend(popup, "[convert dialogs fit] \(row) \(step)")
        let tip = popup.toolTip
        findings.check(tip == titles[index], "\(row): after choosing \(step), \"\(titles[index])\", "
                       + "the tooltip is \"\(tip ?? "none")\"")
    }
}

/// Opens Convert to Profile on `controller`'s Grayscale or CMYK document, checks its sheet `T`'s
/// profile pop-up `id` and closes it with Cancel.
private func cardProfileSheet<T: NSViewController>(_ controller: EditorViewController, _ type: T.Type,
                                                   id: String, _ row: String,
                                                   _ findings: CardFindings) throws {
    let tag = "[convert dialogs fit]"
    let sheet = try cardOpenSheet(controller, type, "\(tag) \(row)") { controller.convertToProfile(nil) }
    sheet.view.layoutSubtreeIfNeeded()
    try cardProfileSheetFits(try uiControl(sheet.view, id: id, as: NSPopUpButton.self), row, findings)
    try cardDismiss(sheet, "\(tag) \(row) Cancel")
}

/// "convert dialogs fit", in the app's fonts (registered for the whole process at start):
/// Convert to Profile's labels fit their column; the CMYK Mode sheet, the New Document card in
/// CMYK and Convert to Profile's Gray and CMYK Profile sheets show the working profile's whole
/// title, with the title as the tooltip; the two Profile sheets' pop-ups keep their column's width
/// and the tooltip follows the chosen profile.
func verifyConvertDialogsFit() throws {
    let tag = "[convert dialogs fit]"
    let findings = CardFindings(tag)
    // The app's fonts, registered for the whole process at start (`registerProbeAppFonts`). A
    // registered variable face reports a name such as SourceSans3-Roman_Regular, so the family
    // prefix is what is checked.
    let faces: [(what: String, font: NSFont, family: String)] = [
        ("DS.sans(13)", DS.sans(13), "SourceSans3"),
        ("DS.sans(13, semibold)", DS.sans(13, weight: .semibold), "SourceSans3"),
        ("DS.sans(13, bold)", DS.sans(13, weight: .bold), "SourceSans3"),
        ("DS.mono(13)", DS.mono(13), "IBMPlexMono"),
        ("DS.mono(13, medium)", DS.mono(13, weight: .medium), "IBMPlexMono"),
        ("DS.display(28)", DS.display(28), "DarkerGrotesque"),
    ]
    for face in faces {
        findings.check(face.font.fontName.hasPrefix(face.family),
                       "\(face.what) is \(face.font.fontName), not \(face.family)")
    }
    let folder = probeAppFontsDirectory.path
    let sans = probeAppFontsDirectory.appendingPathComponent("SourceSans3.ttf").path
    findings.check(folder.hasPrefix("/") && FileManager.default.fileExists(atPath: sans),
                   "the fonts folder \(folder) is not absolute or holds no SourceSans3.ttf")
    WorkingCMYK.install()
    do {
        let document = try fixture(width: 160, height: 120)
        defer { document.close() }
        let controller = try editor(document)
        try cardConvertLabelsFit(controller, findings)
        let mode = try cardOpenSheet(controller, CmykModeSheetController.self, tag) {
            controller.convertToCMYKMode(nil)
        }
        mode.view.layoutSubtreeIfNeeded()
        cardWorkingTitleFits(try uiControl(mode.view, id: "cmyk-mode-profile", as: NSPopUpButton.self),
                             "Convert to CMYK Color", findings)
        try cardDismiss(mode, "\(tag) Convert to CMYK Color Cancel")
    }

    try ModalSteps(title: "New Document", steps: [
        ("CMYK Color; the profile; Cancel", { window in
            guard let card = window.contentView else { return false }
            let colorMode = try uiControl(card, id: "new-document-color-mode", as: NSPopUpButton.self)
            colorMode.selectItem(at: NewDocumentColorMode.allCases.firstIndex(of: .cmyk) ?? 1)
            try uiSend(colorMode, "\(tag) CMYK Color")
            card.layoutSubtreeIfNeeded()
            cardWorkingTitleFits(try uiControl(card, id: "new-document-profile", as: NSPopUpButton.self),
                                 "New Document", findings)
            try cardCancel(card, "\(tag) New Document Cancel")
            return true
        }),
    ]).run { _ = NewDocumentSheetController.run() }

    do {
        let gray = try fixture(width: 160, height: 120)
        defer { gray.close() }
        let controller = try editor(gray)
        _ = try agentOK("convert_mode", gray, ["mode": "gray"])
        try require(gray.doc?.isGray == true, "\(tag) the Gray fixture is Grayscale")
        try cardProfileSheet(controller, GrayProfileSheetController.self, id: "gray-profile-popup",
                             "Convert to Profile (Gray)", findings)
    }

    do {
        let cmyk = try fixture(width: 160, height: 120)
        defer { cmyk.close() }
        let controller = try editor(cmyk)
        controller.commitColorMode(.cmyk, profile: try Data(contentsOf: cardGenericCMYK), destination: [:],
                                   options: CmykConversionOptions(), document: cmyk)
        try require(cmyk.doc?.isCmyk == true, "\(tag) the CMYK fixture is CMYK")
        try cardProfileSheet(controller, CmykProfileSheetController.self, id: "cmyk-profile-popup",
                             "Convert to Profile (CMYK)", findings)
    }
    try findings.finish()
    print("PASS: convert dialogs fit — in the app's fonts, Convert to Profile's labels fit their column; "
        + "the CMYK Mode sheet, New Document in CMYK and Convert to Profile's Gray and CMYK Profile sheets "
        + "show the working profile's whole title with it as the tooltip; the two Profile sheets' pop-ups "
        + "keep their column's width and the tooltip follows the chosen profile")
}
