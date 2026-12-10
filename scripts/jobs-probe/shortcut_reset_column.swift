import AppKit

// "shortcut reset column": Settings ▸ Shortcuts' table fits its clip view under a legacy scroller
// and an overlay one, and every Reset button it shows (the top rows, then the tool rows at the end)
// lies inside the visible rect and is at least as wide as its title. The Shortcut and Reset columns
// keep their widths under both styles while the Command column alone takes the scroller's width,
// the scroll view stays 420 × 290 and the card within 700 pt. Every figure that depends on the
// table's style or spacing is measured and printed, never assumed. The card is built as "settings
// card tabs" builds it and never run; the case reads the runner's private DR_SHORTCUTS_DIR and
// writes no set.

/// A case's failed checks, collected so one run names every one of them (`sheet_chrome.swift`'s
/// `ChromeFindings`), with the measured figures after them.
private final class SrcFindings {
    private let tag: String
    private var failures: [String] = []

    init(_ tag: String) { self.tag = tag }

    func check(_ passed: Bool, _ message: @autoclosure () -> String) {
        if !passed { failures.append(message()) }
    }

    func finish(_ figures: String) throws {
        guard failures.isEmpty else {
            throw ProbeFailure(description: "\(tag) " + failures.joined(separator: " ;; ")
                + " ;; figures: \(figures)")
        }
    }
}

/// One scroller style's measured figures.
private struct SrcFigures {
    let style: String
    let effectiveStyle: Int
    let spacing: NSSize
    let command: CGFloat
    let chord: CGFloat
    let reset: CGFloat
    let table: CGFloat
    let clip: CGFloat
    let button: CGFloat
    let buttonFitting: CGFloat

    /// The table's width beyond its three columns' widths.
    var overhead: CGFloat { table - command - chord - reset }

    var text: String {
        "\(style): effective style \(effectiveStyle), intercell spacing \(spacing.width) × "
            + "\(spacing.height), columns \(command) / \(chord) / \(reset), table \(table), "
            + "overhead \(overhead), clip \(clip), row 0 Reset \(button) (fitting \(buttonFitting))"
    }
}

/// The table's column named `id` and its index.
private func srcColumn(_ table: NSTableView, _ id: String) throws -> (column: NSTableColumn, index: Int) {
    let identifier = NSUserInterfaceItemIdentifier(id)
    let index = table.column(withIdentifier: identifier)
    guard index >= 0, let column = table.tableColumn(withIdentifier: identifier) else {
        throw ProbeFailure(description: "the table has no \"\(id)\" column")
    }
    return (column, index)
}

/// Checks every Reset button in the rows `scroll` shows; `what` names them in a failure.
private func srcCheckButtons(_ table: NSTableView, _ scroll: NSScrollView, reset: Int,
                             _ what: String, _ findings: SrcFindings) {
    let visible = scroll.documentVisibleRect
    let rows = table.rows(in: visible)
    var bad: [String] = []
    for row in rows.location..<(rows.location + rows.length) {
        guard let button = table.view(atColumn: reset, row: row, makeIfNecessary: true) as? NSButton else {
            bad.append("row \(row): no button")
            continue
        }
        let rect = button.convert(button.bounds, to: table)
        let fitting = button.fittingSize.width
        if rect.minX < visible.minX - 0.5 || rect.maxX > visible.maxX + 0.5
            || button.frame.width + 0.5 < fitting {
            bad.append("row \(row): \(rect.minX)…\(rect.maxX) in \(visible.minX)…\(visible.maxX), "
                       + "\(button.frame.width) wide, fitting \(fitting)")
        }
    }
    findings.check(rows.length > 0, "\(what): no rows are visible")
    findings.check(bad.isEmpty, "\(what): \(bad.count) of \(rows.length) Reset buttons are outside "
                   + "the clip or narrower than their title; first \(bad.first ?? "")")
}

/// One scroller style's checks; answers its figures.
private func srcCheck(_ style: NSScroller.Style, _ name: String, card: NSView, table: NSTableView,
                      scroll: NSScrollView, _ findings: SrcFindings) throws -> SrcFigures {
    scroll.scrollerStyle = style
    scroll.tile()
    card.layoutSubtreeIfNeeded()
    table.scrollRowToVisible(0)
    if style == .legacy {
        let most = 420 - NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy) + 0.5
        findings.check(scroll.contentView.frame.width <= most,
                       "\(name): the clip view is \(scroll.contentView.frame.width) pt wide, over "
                       + "\(most), so the legacy scroller did not take")
    }
    let command = try srcColumn(table, "command"), chord = try srcColumn(table, "chord")
    let reset = try srcColumn(table, "reset")
    let first = table.view(atColumn: reset.index, row: 0, makeIfNecessary: true) as? NSButton
    let figures = SrcFigures(
        style: name, effectiveStyle: table.effectiveStyle.rawValue, spacing: table.intercellSpacing,
        command: command.column.width, chord: chord.column.width, reset: reset.column.width,
        table: table.frame.width, clip: scroll.documentVisibleRect.width,
        button: first?.frame.width ?? 0, buttonFitting: first?.fittingSize.width ?? 0)
    findings.check(first != nil, "\(name): row 0 has no Reset button")
    let visible = scroll.documentVisibleRect
    findings.check(table.frame.width <= visible.width + 0.5,
                   "\(name): the table is \(table.frame.width) pt wide in a \(visible.width) pt clip")
    let column = table.rect(ofColumn: reset.index)
    findings.check(column.minX >= visible.minX - 0.5 && column.maxX <= visible.maxX + 0.5,
                   "\(name): the Reset column spans \(column.minX)…\(column.maxX), the clip "
                   + "\(visible.minX)…\(visible.maxX)")
    srcCheckButtons(table, scroll, reset: reset.index, "\(name) top rows", findings)
    table.scrollRowToVisible(table.numberOfRows - 1)
    srcCheckButtons(table, scroll, reset: reset.index, "\(name) tool rows", findings)
    table.scrollRowToVisible(0)
    findings.check(abs(scroll.frame.width - 420) <= 0.5 && abs(scroll.frame.height - 290) <= 0.5,
                   "\(name): the scroll view is \(scroll.frame.size), not 420 × 290")
    let height = card.window?.frame.height ?? .infinity
    findings.check(height <= 700, "\(name): the card is \(height) pt tall, over 700")
    return figures
}

func verifyShortcutResetColumn() throws {
    let tag = "[shortcut reset column]"
    let findings = SrcFindings(tag)
    let (menu, delegate) = shortcutProbeMenu()
    try withExtendedLifetime(delegate) {
        let settings = SettingsWindowController(menu: menu)
        guard let window = settings.makeWindow().window, let card = window.contentView else {
            throw ProbeFailure(description: "\(tag) the card has no window")
        }
        settings.tabs.selectTabViewItem(withIdentifier: "Shortcuts")
        card.layoutSubtreeIfNeeded()
        let table = try uiControl(card, id: "shortcut-table", as: NSTableView.self)
        guard let scroll = table.enclosingScrollView else {
            throw ProbeFailure(description: "\(tag) the table has no scroll view")
        }
        let legacy = try srcCheck(.legacy, "legacy", card: card, table: table, scroll: scroll, findings)
        let overlay = try srcCheck(.overlay, "overlay", card: card, table: table, scroll: scroll, findings)
        let figures = "\(legacy.text); \(overlay.text)"
        findings.check(abs(legacy.chord - overlay.chord) <= 0.5,
                       "the Shortcut column is \(legacy.chord) legacy and \(overlay.chord) overlay")
        findings.check(abs(legacy.reset - overlay.reset) <= 0.5,
                       "the Reset column is \(legacy.reset) legacy and \(overlay.reset) overlay")
        let grew = overlay.command - legacy.command, room = overlay.clip - legacy.clip
        findings.check(abs(grew - room) <= 1, "the Command column grew \(grew) pt from legacy to "
                       + "overlay, the clip \(room) pt")
        findings.check(legacy.command >= 150,
                       "the Command column is \(legacy.command) pt under a legacy scroller, under 150")
        try findings.finish(figures)
        print("PASS: shortcut reset column — the table fits its clip and every Reset button shows "
              + "whole under both scrollers, Command alone taking the scroller's width; \(figures)")
    }
}
