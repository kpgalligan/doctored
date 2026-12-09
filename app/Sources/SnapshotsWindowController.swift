import AppKit
import UniformTypeIdentifiers

/// Window > Snapshots. Session captures are deliberately distinct from their
/// portable Save/Load files, with the persistence policy visible beside them.
final class SnapshotsWindowController: NSWindowController, NSTableViewDataSource, NSTableViewDelegate {
    private weak var imageDocument: ImageDocument?
    private let table = NSTableView()
    private let status = NSTextField(wrappingLabelWithString: "")
    /// Restore, Rename…, Remove and Save…: enabled only while a row is selected.
    private var selectionButtons: [NSButton] = []
    /// The snapshot New… or Load… just made, selected by the next `reload()` — Layer Comps'
    /// `pendingSelection` pattern.
    private var pendingSelectionID: String?

    init(document: ImageDocument) {
        imageDocument = document
        let panel = JobEscapePanel(contentRect: NSRect(x: 0, y: 0, width: 500, height: 420),
                            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        super.init(window: panel)
        panel.title = "Snapshots — \(document.displayName ?? "Image")"
        panel.isReleasedWhenClosed = false
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = true
        panel.frameName = "DoctoredSnapshotsPanel"
        panel.jobDocument = { [weak document] in document }
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("name"))
        column.title = "Session Snapshots"
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = 28
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(restore(_:))
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.translatesAutoresizingMaskIntoConstraints = false
        status.font = DS.mono(11)
        status.textColor = DS.textMuted
        let hint = NSTextField(wrappingLabelWithString:
            "Snapshots hold the full image, selection and edit target. Save a .drsnapshot file to keep one after closing. Ordinary .doctored saves do not embed this list.")
        hint.font = DS.sans(12)
        hint.textColor = DS.textMuted
        let restoreButton = button("Restore", #selector(restore(_:)))
        let renameButton = button("Rename…", #selector(rename(_:)))
        let removeButton = button("Remove", #selector(remove(_:)))
        let saveButton = button("Save…", #selector(save(_:)))
        selectionButtons = [restoreButton, renameButton, removeButton, saveButton]
        let buttons = NSStackView(views: [
            button("New…", #selector(create(_:))), restoreButton, renameButton, removeButton,
            saveButton, button("Load…", #selector(loadSnapshot(_:))),
        ])
        buttons.spacing = 6
        let stack = NSStackView(views: [hint, scroll, status, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        let content = NSView()
        content.addSubview(stack)
        panel.contentView = content
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -16),
            stack.topAnchor.constraint(equalTo: content.topAnchor, constant: 16),
            stack.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -16),
            scroll.widthAnchor.constraint(equalTo: stack.widthAnchor),
            scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 160),
            hint.widthAnchor.constraint(equalTo: stack.widthAnchor),
            status.widthAnchor.constraint(equalTo: stack.widthAnchor),
        ])
        panel.minSize = NSSize(width: 500, height: 340)
        NotificationCenter.default.addObserver(self, selector: #selector(reload),
                                               name: .imageDocumentSnapshotsDidChange, object: document)
        NotificationCenter.default.addObserver(self, selector: #selector(documentChanged(_:)),
                                               name: .imageDocumentImageDidChange, object: document)
        reload()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("SnapshotsWindowController does not support NSCoder") }
    deinit { NotificationCenter.default.removeObserver(self) }

    func numberOfRows(in tableView: NSTableView) -> Int { imageDocument?.namedSnapshots.entries.count ?? 0 }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard let entries = imageDocument?.namedSnapshots.entries, entries.indices.contains(row) else { return nil }
        let entry = entries[row]
        let label = NSTextField(labelWithString: "\(entry.name)  ·  \(entry.state.document.width) × \(entry.state.document.height)")
        label.font = DS.sans(12)
        return label
    }

    private var selectedID: String? {
        guard let entries = imageDocument?.namedSnapshots.entries, entries.indices.contains(table.selectedRow) else { return nil }
        return entries[table.selectedRow].id
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        updateSelectionButtons()
    }

    private func updateSelectionButtons() {
        let selected = selectedID != nil
        for button in selectionButtons { button.isEnabled = selected }
    }

    @objc private func reload() {
        let id = pendingSelectionID ?? selectedID
        pendingSelectionID = nil
        table.reloadData()
        if let id, let index = imageDocument?.namedSnapshots.entries.firstIndex(where: { $0.id == id }) {
            table.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false)
        }
        updateSelectionButtons()
        guard let report = try? imageDocument?.namedSnapshots.report(),
              let used = report["incremental_bytes"] as? UInt64,
              let budget = report["budget_bytes"] as? UInt64 else { return }
        status.stringValue = "\(MemoryText.binary(used)) additional / \(MemoryText.binary(budget)) budget"
    }

    @objc private func documentChanged(_ note: Notification) {
        guard note.userInfo?["isLive"] as? Bool != true else { return }
        reload()
    }

    private func button(_ title: String, _ action: Selector) -> NSButton {
        let button = NSButton(title: title, target: self, action: action)
        button.bezelStyle = .rounded
        return button
    }

    /// Asks for a name in an alert sheet on the panel (`ActionsViewController.promptForName`'s
    /// shape), the field first, and hands OK's text to `then`. Under automation the sheet is
    /// answered on a later run-loop turn, outside any AppKit event, which is safe only because
    /// creating and renaming a snapshot register no undo (`NamedSnapshots`).
    private func name(_ title: String, current: String = "Snapshot",
                      then: @escaping (String) -> Void) {
        let alert = NSAlert()
        alert.messageText = title
        let field = NSTextField(string: current)
        field.frame = NSRect(x: 0, y: 0, width: 300, height: 24)
        alert.accessoryView = field
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        let finish: (NSApplication.ModalResponse) -> Void = { response in
            guard response == .alertFirstButtonReturn else { return }
            then(field.stringValue)
        }
        if let window {
            alert.beginSheetModal(for: window, completionHandler: finish)
        } else {
            finish(alert.runModal())
        }
    }

    @objc private func create(_ sender: Any?) {
        name("New Snapshot") { [weak self] name in
            guard let self else { return }
            self.run {
                self.pendingSelectionID = try self.imageDocument?.namedSnapshots.create(name: name).id
            }
        }
    }

    @objc private func restore(_ sender: Any?) {
        guard let id = selectedID else { NSSound.beep(); return }
        run { try self.imageDocument?.namedSnapshots.restore(id: id) }
    }

    @objc private func rename(_ sender: Any?) {
        guard let id = selectedID,
              let entry = imageDocument?.namedSnapshots.entries.first(where: { $0.id == id })
        else { return }
        name("Rename Snapshot", current: entry.name) { [weak self] name in
            guard let self else { return }
            self.run { try self.imageDocument?.namedSnapshots.rename(id: id, name: name) }
        }
    }

    @objc private func remove(_ sender: Any?) {
        guard let id = selectedID else { NSSound.beep(); return }
        run { try self.imageDocument?.namedSnapshots.delete(id: id) }
    }

    @objc private func save(_ sender: Any?) {
        guard let id = selectedID else { NSSound.beep(); return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [UTType(exportedAs: "com.kgalligan.doctored-snapshot")]
        panel.nameFieldStringValue = "Snapshot." + SideFileExtension.snapshot.current
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { try self.imageDocument?.namedSnapshots.save(id: id, to: url) }
    }

    @objc private func loadSnapshot(_ sender: Any?) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(exportedAs: "com.kgalligan.doctored-snapshot")]
        panel.canChooseDirectories = false
        panel.treatsFilePackagesAsDirectories = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { self.pendingSelectionID = try self.imageDocument?.namedSnapshots.load(from: url).id }
    }

    private func run(_ body: () throws -> Void) {
        do { try body(); reload() } catch { NSSound.beep(); NSApp.presentError(error) }
    }
}

extension EditorViewController {
    @objc func showSnapshots(_ sender: Any?) {
        guard let document else { NSSound.beep(); return }
        if document.snapshotsWindowController == nil {
            document.snapshotsWindowController = SnapshotsWindowController(document: document)
        }
        (document.snapshotsWindowController?.window as? JobEscapePanel)?
            .placeOnFirstShow(beside: view.window)
        document.snapshotsWindowController?.showWindow(sender)
    }
}
