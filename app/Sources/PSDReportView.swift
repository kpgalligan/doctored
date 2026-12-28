import AppKit

/// The PSD open notice's report (`PSDCompatibilityNotice`, PSDImport.swift): the lines about this
/// file — its header, the losses and observations the importer verified, the refusals and the
/// choice's note — in a scrolling text view, and the importer's general limitations behind a
/// disclosure below it that starts closed, so a person reads what this file loses first. Opening
/// the disclosure appends the general limitations and scrolls to their heading; closing it
/// restores the per-file text. The report opens at its first line (`PSDReportTextView`).
final class PSDReportView: NSView {
    let textView: NSTextView
    let disclosure: NSButton

    /// The heading the general limitations sit under, and the disclosure's label.
    private static let generalTitle = "General importer limitations"

    /// The per-file text, shown alone while the disclosure is closed.
    private let fileText: String
    /// The same text with the general limitations appended.
    private let fullText: String

    init(report: [String: Any], refusalKeys: [String], note: String?) {
        let width: CGFloat = 540
        let rowHeight: CGFloat = 28
        let scroll = NSScrollView(frame: NSRect(x: 0, y: rowHeight, width: width, height: 276))
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder
        scroll.setAccessibilityIdentifier("psd-report")
        let text = PSDReportTextView(frame: scroll.bounds)
        text.isEditable = false
        text.isSelectable = true
        text.font = DS.sans(12)
        text.textContainerInset = NSSize(width: 8, height: 8)
        text.isHorizontallyResizable = false
        text.isVerticallyResizable = true
        text.autoresizingMask = [.width]
        text.textContainer?.widthTracksTextView = true
        textView = text
        let fileLines = PSDReportView.fileLines(report, refusalKeys: refusalKeys, note: note)
        fileText = fileLines.joined(separator: "\n")
        fullText = (fileLines + PSDReportView.generalLines(report)).joined(separator: "\n")
        disclosure = NSButton(title: "", target: nil, action: nil)
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: rowHeight + 276))

        text.string = fileText
        scroll.documentView = text
        addSubview(scroll)

        // A button's `target` is weak: the view that holds the button is its target.
        disclosure.bezelStyle = .disclosure
        disclosure.setButtonType(.pushOnPushOff)
        disclosure.state = .off
        disclosure.target = self
        disclosure.action = #selector(toggleGeneralLimits(_:))
        disclosure.setAccessibilityIdentifier("psd-general-limits")
        disclosure.setAccessibilityLabel(Self.generalTitle)
        disclosure.sizeToFit()
        disclosure.setFrameOrigin(NSPoint(x: 0, y: (rowHeight - disclosure.frame.height) / 2))
        addSubview(disclosure)

        let label = NSTextField(labelWithString: Self.generalTitle)
        label.font = DS.sans(12)
        label.textColor = DS.textStrong
        label.sizeToFit()
        label.setFrameOrigin(NSPoint(x: disclosure.frame.maxX + 4,
                                     y: (rowHeight - label.frame.height) / 2))
        addSubview(label)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("PSDReportView does not support NSCoder") }

    /// Shows or hides the general limitations below the per-file lines.
    @objc private func toggleGeneralLimits(_ sender: NSButton) {
        guard sender.state == .on else {
            textView.string = fileText
            textView.scrollRangeToVisible(NSRange(location: 0, length: 0))
            return
        }
        textView.string = fullText
        // The heading follows the per-file text and one blank line.
        let heading = NSRange(location: (fileText as NSString).length + 2,
                              length: (Self.generalTitle as NSString).length)
        textView.scrollRangeToVisible(heading)
    }

    /// The lines about this file: the header, the precision it opens at, the verified losses and
    /// the observations (or that none were found), the refusals named by `refusalKeys`, and `note`.
    static func fileLines(_ report: [String: Any], refusalKeys: [String], note: String?) -> [String] {
        var lines = ["\(report["depth"] ?? "?")-bit \(report["color_mode"] ?? "Unknown") · "
            + "\(report["width"] ?? "?") × \(report["height"] ?? "?") pixels"]
        switch report["import_precision"] as? String {
        case "rgba16":
            lines.append("This file opens as a 16-bit document, with either choice.")
        case "rgba32":
            lines.append("This file opens as a 32-bit float document, with either choice.")
        case "cmyk":
            lines.append("This file opens as a CMYK document, keeping its own ink and embedded CMYK "
                + "profile, with either choice.")
        case "gray" where report["color_mode"] as? String == "Duotone":
            // A specification the core cannot read (no `duotone` key) refuses both choices.
            if report["duotone"] != nil {
                lines.append("This file opens as a Duotone document, keeping its inks and its own "
                    + "gray values, with either choice.")
            }
        case "gray":
            lines.append("This file opens as a Grayscale document, keeping its own gray values, "
                + "with either choice.")
        case "lab":
            lines.append("This file opens as a Lab Color document, keeping its own L*a*b* values, "
                + "with either choice.")
        case "bitmap":
            lines.append("This file opens as a Bitmap document, keeping its own black and white "
                + "pixels, from its stored composite.")
        case "indexed":
            lines.append("This file opens as an Indexed Color document, keeping its palette, "
                + "transparent index and every index, from its stored composite.")
        default:
            break
        }
        for (title, key) in [("Verified losses in this file", "verified_losses"),
                              ("Observed in this file", "observations")] {
            let items = report[key] as? [String] ?? []
            lines += ["", title]
            lines += items.isEmpty ? ["None detected by the current parser."] : items.map { "• " + $0 }
        }
        for key in refusalKeys {
            if let refusal = report[key] as? String { lines += ["", refusal] }
        }
        if let note { lines += ["", note] }
        return lines
    }

    /// The general limitations as the open disclosure appends them: a blank line, the heading
    /// and one bullet per limitation.
    static func generalLines(_ report: [String: Any]) -> [String] {
        let items = report["general_limitations"] as? [String] ?? []
        return ["", generalTitle] + items.map { "• " + $0 }
    }
}

/// The report's text. An alert gives the keyboard to the first view that takes it as it comes up,
/// and macOS then scrolls that view to its middle, which hid the report's first lines (its depth
/// and size). So the text takes the keyboard only once its window is on screen: the alert opens at
/// the top, and a click or Tab can still select and copy.
private final class PSDReportTextView: NSTextView {
    override var acceptsFirstResponder: Bool {
        window?.isVisible == true && super.acceptsFirstResponder
    }
}
