import AppKit

/// Nonmodal discovery and failure status; recovery errors must not lock the
/// photograph behind an automatic autosave alert or repeatedly interrupt edits.
/// It opens by itself only at launch (abandoned copies or a discovery error); a
/// failed checkpoint never opens it, and the editor's "Recovery off" status
/// segment opens it on a click.
final class RecoveryWindowController: NSWindowController, NSTableViewDataSource, NSTableViewDelegate {
    /// The status line's last sentence, also shown under the off-notices.
    static let historyNote =
        "Undo history is not kept, so the recovered document's History starts at the recovered state."

    /// The status line with no off-notices; `interval` is `RecoveryCoordinator.interval`.
    static func introText(interval: TimeInterval) -> String {
        let seconds = Int(interval.rounded())
        return "Recovery copies keep unsaved edits, layers and session snapshots; one is written about every "
            + "\(seconds) \(seconds == 1 ? "second" : "seconds") while a document has unsaved changes. "
            + "Recover Copy opens the chosen copy as a new, unsaved document and leaves the original file "
            + "unchanged. " + historyNote
    }

    private weak var coordinator: RecoveryCoordinator?
    private let table = NSTableView()
    private let status = NSTextField(wrappingLabelWithString: "")
    private let recoverButton = NSButton(title: "Recover Copy", target: nil, action: nil)
    private let discardButton = NSButton(title: "Discard…", target: nil, action: nil)
    private let discardAllButton = NSButton(title: "Discard All…", target: nil, action: nil)
    private var entries: [RecoveryStore.Candidate] = []

    init(coordinator: RecoveryCoordinator) {
        self.coordinator = coordinator
        let window = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 640, height: 360),
            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        super.init(window: window)
        window.title = "Recover Unsaved Work"
        window.isReleasedWhenClosed = false
        // Still a panel (the demo driver finds it as one), but it stays up like a document
        // window while the app is inactive.
        window.hidesOnDeactivate = false
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("recovery"))
        column.title = "Recovery Copies"
        column.width = 590
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = 44
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(recoverClickedRow(_:))
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.setAccessibilityIdentifier("recovery.list")
        scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 190).isActive = true
        status.font = DS.sans(12)
        status.textColor = DS.textMuted
        recoverButton.target = self; recoverButton.action = #selector(recover(_:))
        recoverButton.keyEquivalent = "\r"
        discardButton.target = self; discardButton.action = #selector(discard(_:))
        discardAllButton.target = self; discardAllButton.action = #selector(discardAll(_:))
        let checkpoint = NSButton(title: "Save Recovery Now", target: self, action: #selector(checkpoint(_:)))
        let refresh = NSButton(title: "Refresh", target: self, action: #selector(refresh(_:)))
        let row = NSStackView(views: [
            refresh, checkpoint, NSView(), discardAllButton, discardButton, recoverButton,
        ])
        row.orientation = .horizontal
        row.spacing = 8
        let stack = NSStackView(views: [status, scroll, row])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 18, left: 18, bottom: 18, right: 18)
        scroll.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -36).isActive = true
        row.widthAnchor.constraint(equalTo: scroll.widthAnchor).isActive = true
        status.widthAnchor.constraint(equalTo: scroll.widthAnchor).isActive = true
        window.contentView = stack
        window.center()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("RecoveryWindowController does not support NSCoder") }

    func reload() {
        guard let coordinator else { return }
        let selectedID = entries.indices.contains(table.selectedRow) ? entries[table.selectedRow].id : nil
        do {
            entries = try coordinator.available()
            let notices = coordinator.offNotices
            status.stringValue = notices.isEmpty
                ? Self.introText(interval: coordinator.interval)
                : "These open documents are not protected against a crash:\n" + notices.joined(separator: "\n")
                    + "\n" + Self.historyNote
        } catch { entries = []; status.stringValue = error.localizedDescription }
        table.reloadData()
        // The chosen copy stays chosen; otherwise the newest, which discovery lists first.
        let kept = selectedID.flatMap { id in entries.firstIndex(where: { $0.id == id }) }
        if let row = kept ?? (entries.isEmpty ? nil : 0) {
            table.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        }
        updateButtons()
    }

    func numberOfRows(in tableView: NSTableView) -> Int { entries.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard entries.indices.contains(row) else { return nil }
        let entry = entries[row]
        let title = entry.manifest?.title ?? "Unfinished or damaged recovery"
        let detail = entry.manifest.map { DateFormatter.localizedString(from: $0.current.captured, dateStyle: .medium, timeStyle: .short) }
            ?? entry.failure ?? "Cannot read this recovery copy."
        let label = NSTextField(wrappingLabelWithString: "\(title)\n\(detail)")
        label.font = DS.sans(12)
        return label
    }

    func tableViewSelectionDidChange(_ notification: Notification) { updateButtons() }

    private func updateButtons() {
        let valid = entries.indices.contains(table.selectedRow)
        recoverButton.isEnabled = valid && entries[table.selectedRow].manifest != nil
        discardButton.isEnabled = valid
        discardAllButton.isEnabled = !entries.isEmpty
    }

    @objc private func refresh(_ sender: Any?) { reload() }

    @objc private func checkpoint(_ sender: Any?) {
        guard let document = ActionPlayer.frontDocument() else { NSSound.beep(); return }
        do { try coordinator?.checkpoint(document, wait: true); reload() }
        catch { NSApp.presentError(error) }
    }

    @objc private func recover(_ sender: Any?) { recover(row: table.selectedRow) }

    /// The list's double-click: the copy under the pointer. The header, empty space and a
    /// damaged copy (no manifest, which Recover Copy cannot open either) do nothing.
    @objc private func recoverClickedRow(_ sender: Any?) {
        let row = table.clickedRow
        guard entries.indices.contains(row), entries[row].manifest != nil else { return }
        recover(row: row)
    }

    /// A copy that came back with a warning keeps the window up to show it; otherwise a recover
    /// that empties the list closes the window (`showRecoveryWindow` shows it again).
    private func recover(row: Int) {
        guard entries.indices.contains(row) else { return }
        do {
            let result = try coordinator?.recover(id: entries[row].id, show: true)
            reload()
            if let warning = result?.1 {
                status.stringValue = warning; window?.orderFront(nil)
            } else if entries.isEmpty {
                close()
            }
        } catch { NSApp.presentError(error) }
    }

    @objc private func discard(_ sender: Any?) {
        guard entries.indices.contains(table.selectedRow) else { return }
        let id = entries[table.selectedRow].id
        let alert = NSAlert()
        alert.messageText = "Discard this recovery copy?"
        alert.informativeText = "Its unsaved changes and recovered session snapshots will be removed. Original files are unchanged."
        alert.addButton(withTitle: "Discard Recovery")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        do { try coordinator?.discard(id: id); reload() }
        catch { NSApp.presentError(error) }
    }

    /// One confirmation for every listed copy; the coordinator removes each it may and reloads
    /// the list, and a copy it had to leave is counted here.
    @objc private func discardAll(_ sender: Any?) {
        let ids = entries.map(\.id)
        guard !ids.isEmpty else { return }
        let alert = NSAlert()
        alert.messageText = ids.count == 1
            ? "Discard 1 recovery copy?" : "Discard all \(ids.count) recovery copies?"
        alert.informativeText = (ids.count == 1 ? "Its" : "Their")
            + " unsaved changes and recovered session snapshots will be removed. Original files are unchanged."
        alert.addButton(withTitle: "Discard All")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn,
              let outcome = coordinator?.discardAll(ids: ids) else { return }
        if let summary = outcome.leftSummary { status.stringValue = summary }
    }
}
