import AppKit

/// Settings ▸ MCP (ported from Frame Job's pane): the third tab of
/// `SettingsWindowController`. It says how an MCP client reaches Doctored —
/// through the bundled `doctored-mcp`, which opens Doctored in the background
/// on the first tool call — shows that helper's path as selectable monospace
/// text, and holds Copy MCP Command, which puts the `claude mcp add` line on the
/// pasteboard.
///
/// **One spelling of the path and the line.** The helper's URL arrives from
/// `AgentServer.mcpHelperURL` through `SettingsWindowController`'s defaulted
/// parameter, and the line is `AgentServer.mcpCommand(helperPath:)`; the pane
/// builds neither itself. The pasteboard is a parameter too, so a probe hands it
/// a private one and never writes the general pasteboard.
///
/// **The button is enabled exactly while the helper is executable.** A copy of
/// Doctored without it says so in the status line. The press is not an edit, so
/// it has no MCP mirror.
///
/// **Where lines break.** The tab names the pane, so it has no heading of its
/// own. The helper's name is written with a non-breaking hyphen (U+2011, which
/// Source Sans 3 carries) so a sentence never splits it. The path is selectable
/// and copied as it stands, so nothing is inserted into it: its text view breaks
/// a line only after a "/" (`layoutManager(_:shouldBreakLineByWordBeforeCharacterAt:)`).
final class MCPSettingsPane: NSStackView, NSLayoutManagerDelegate {
    static let paneTitle = "MCP"
    static let blurb = [
        "An MCP client such as Claude Code uses Doctored's tools through doctored\u{2011}mcp, a "
            + "helper inside this app. It reaches Doctored over a local socket that only "
            + "programs you run can open.",
        "If Doctored isn't running, the first tool call opens it in the background. To add "
            + "Doctored to Claude Code, copy the command and run it in Terminal.",
    ]
    static let copyTitle = "Copy MCP Command"
    static let copiedStatus = "Copied. Paste it into Terminal and press Return."
    static let missingStatus = "doctored\u{2011}mcp is missing from this copy of Doctored."
    /// The Settings card's text width (the Models pane's).
    private static let textWidth: CGFloat = 420

    let helperURL: URL
    let pasteboard: NSPasteboard

    let blurbLabels: [NSTextField] = MCPSettingsPane.blurb.map {
        NSTextField(wrappingLabelWithString: $0)
    }
    /// The helper's path: TextKit 1, so the layout manager's delegate decides the breaks.
    let helperLabel = NSTextView(usingTextLayoutManager: false)
    let statusLabel = NSTextField(wrappingLabelWithString: "")
    let copyButton: NSButton = StickerButton(
        title: MCPSettingsPane.copyTitle, style: .secondary, target: nil,
        action: #selector(MCPSettingsPane.copyClicked(_:)))

    /// The `claude mcp add` line for this pane's helper.
    var command: String { AgentServer.mcpCommand(helperPath: helperURL.path) }

    init(helperURL: URL, pasteboard: NSPasteboard) {
        self.helperURL = helperURL
        self.pasteboard = pasteboard
        super.init(frame: .zero)
        build()
        sync()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MCPSettingsPane does not support NSCoder")
    }

    private func build() {
        for (index, label) in blurbLabels.enumerated() {
            label.font = DS.sans(13)
            label.textColor = DS.textStrong
            label.preferredMaxLayoutWidth = Self.textWidth
            label.setAccessibilityIdentifier("settings.mcp.blurb.\(index + 1)")
        }

        buildHelperLabel()

        statusLabel.font = DS.sans(12)
        statusLabel.textColor = DS.textMuted
        statusLabel.preferredMaxLayoutWidth = Self.textWidth
        statusLabel.setAccessibilityIdentifier("settings.mcp.status")

        copyButton.target = self
        copyButton.setAccessibilityIdentifier("settings.mcp.copy")

        orientation = .vertical
        alignment = .leading
        spacing = 12
        setAccessibilityIdentifier("mcp-pane")
        let views: [NSView] = blurbLabels + [helperLabel, copyButton, statusLabel]
        for view in views { addArrangedSubview(view) }
        for label in blurbLabels.dropLast() { setCustomSpacing(8, after: label) }
    }

    /// The path as selectable monospace text, `textWidth` wide and as tall as its lines.
    private func buildHelperLabel() {
        helperLabel.string = helperURL.path
        helperLabel.font = DS.mono(12)
        helperLabel.textColor = DS.textStrong
        helperLabel.isEditable = false
        helperLabel.isSelectable = true
        helperLabel.drawsBackground = false
        helperLabel.textContainerInset = .zero
        helperLabel.isHorizontallyResizable = false
        helperLabel.isVerticallyResizable = false
        helperLabel.setAccessibilityIdentifier("settings.mcp.helper")
        guard let container = helperLabel.textContainer, let layout = helperLabel.layoutManager else {
            return
        }
        container.lineFragmentPadding = 0
        container.widthTracksTextView = false
        container.containerSize = NSSize(width: Self.textWidth, height: .greatestFiniteMagnitude)
        layout.delegate = self
        layout.ensureLayout(for: container)
        let height = layout.usedRect(for: container).height.rounded(.up)
        helperLabel.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            helperLabel.widthAnchor.constraint(equalToConstant: Self.textWidth),
            helperLabel.heightAnchor.constraint(equalToConstant: height),
        ])
    }

    /// The path breaks a line only after a "/": a component's spaces and hyphens hold.
    func layoutManager(_ layoutManager: NSLayoutManager,
                       shouldBreakLineByWordBeforeCharacterAt charIndex: Int) -> Bool {
        guard let text = layoutManager.textStorage.map({ $0.string as NSString }),
              charIndex <= text.length
        else { return true }
        return charIndex > 0 && text.character(at: charIndex - 1) == 0x2F
    }

    /// Whether the button can do anything, and the status that goes with it:
    /// empty while the helper is executable, `missingStatus` while it is not.
    func sync() {
        let present = FileManager.default.isExecutableFile(atPath: helperURL.path)
        copyButton.isEnabled = present
        statusLabel.stringValue = present ? "" : Self.missingStatus
    }

    /// Puts the `claude mcp add` line on the pane's pasteboard. A helper that
    /// went missing since the last sync writes nothing and shows why.
    @objc func copyClicked(_ sender: Any?) {
        guard FileManager.default.isExecutableFile(atPath: helperURL.path) else {
            sync()
            return
        }
        pasteboard.clearContents()
        pasteboard.setString(command, forType: .string)
        statusLabel.stringValue = Self.copiedStatus
    }
}
