import AppKit

// Canvas Size's identifiers are two probes' contract with this file: `canvas-size-width`,
// `canvas-size-height` and `canvas-size-apply`, with the anchor cells' tags (row * 3 + col) under
// `AnchorGridView`, are the 9H probe case `canvas-size-sheet-ui`'s; the jobs-probe case "canvas
// size sheet" also reads `canvas-size-anchor-<name>`, `canvas-size-relative` and
// `canvas-size-new-size` (`CanvasSizeSheetControls.swift`), and the jobs-probe case "canvas size
// color" the Extension color row's `canvas-size-color`, `canvas-size-color-well` and
// `canvas-size-color-note` (`CanvasSizeColor.swift`).

/// The Canvas Size dialog's 3x3 anchor grid: the selected
/// cell marks where the existing content is pinned in the new canvas, and
/// neighboring cells show arrows pointing away from it.
private final class AnchorGridView: NSView {
    /// (column, row), 0-based, top-left origin. Center by default.
    private(set) var anchor = (col: 1, row: 1)

    private var buttons: [[CanvasAnchorCell]] = []

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        let grid = NSGridView()
        grid.translatesAutoresizingMaskIntoConstraints = false
        grid.rowSpacing = 2
        grid.columnSpacing = 2
        for row in 0..<3 {
            var rowButtons: [CanvasAnchorCell] = []
            for col in 0..<3 {
                let button = CanvasAnchorCell(
                    col: col, row: row, target: self, action: #selector(cellClicked(_:)))
                button.setButtonType(.momentaryPushIn)
                button.isBordered = false
                button.wantsLayer = true
                button.layer?.cornerRadius = DS.buttonRadius
                button.layer?.borderWidth = 1
                button.font = NSFont.systemFont(ofSize: 13)
                button.widthAnchor.constraint(equalToConstant: 32).isActive = true
                button.heightAnchor.constraint(equalToConstant: 28).isActive = true
                rowButtons.append(button)
            }
            buttons.append(rowButtons)
            grid.addRow(with: rowButtons)
        }
        addSubview(grid)
        NSLayoutConstraint.activate([
            grid.topAnchor.constraint(equalTo: topAnchor),
            grid.bottomAnchor.constraint(equalTo: bottomAnchor),
            grid.leadingAnchor.constraint(equalTo: leadingAnchor),
            grid.trailingAnchor.constraint(equalTo: trailingAnchor),
        ])
        refreshCells()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("AnchorGridView does not support NSCoder")
    }

    override func isAccessibilityElement() -> Bool { true }

    override func accessibilityRole() -> NSAccessibility.Role? { .radioGroup }

    override func accessibilityLabel() -> String? { "Anchor" }

    @objc private func cellClicked(_ sender: NSButton) {
        anchor = (col: sender.tag % 3, row: sender.tag / 3)
        refreshCells()
    }

    private func refreshCells() {
        // Arrows radiate outward from the anchor; distant cells stay blank.
        let arrows: [[String]] = [
            ["↖", "↑", "↗"],
            ["←", "·", "→"],
            ["↙", "↓", "↘"],
        ]
        for row in 0..<3 {
            for col in 0..<3 {
                let button = buttons[row][col]
                let isAnchor = row == anchor.row && col == anchor.col
                button.isChosen = isAnchor
                let glyph: String
                if isAnchor {
                    glyph = "●"
                } else if abs(row - anchor.row) <= 1 && abs(col - anchor.col) <= 1 {
                    glyph = arrows[row - anchor.row + 1][col - anchor.col + 1]
                } else {
                    glyph = ""
                }
                button.layer?.borderColor = DS.borderStrong.cgColor
                button.layer?.backgroundColor =
                    (isAnchor ? DS.accent : DS.chromeBackground).cgColor
                button.attributedTitle = NSAttributedString(
                    string: glyph,
                    attributes: [
                        .font: NSFont.systemFont(ofSize: isAnchor ? 10 : 13),
                        .foregroundColor: isAnchor ? DS.onAccent : DS.textMuted,
                    ])
            }
        }
    }
}

final class CanvasSizeSheetController: NSViewController {
    private let document: ImageDocument
    private let originalWidth: Int
    private let originalHeight: Int

    private let widthField = NSTextField(string: "")
    private let heightField = NSTextField(string: "")
    private let anchorGrid = AnchorGridView(frame: .zero)
    private lazy var entry = CanvasSizeEntry(
        widthField: widthField, heightField: heightField,
        currentWidth: originalWidth, currentHeight: originalHeight)
    /// The Extension color row, asked of the document once at open.
    private lazy var extensionColor = document.doc.map { CanvasExtensionColorControl(document: $0) }

    init(document: ImageDocument) {
        self.document = document
        self.originalWidth = document.doc?.width ?? 1
        self.originalHeight = document.doc?.height ?? 1
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("CanvasSizeSheetController does not support NSCoder")
    }

    override func loadView() {
        for field in [widthField, heightField] {
            field.widthAnchor.constraint(equalToConstant: 90).isActive = true
            DSField.style(field)
        }
        widthField.identifier = NSUserInterfaceItemIdentifier("canvas-size-width")
        heightField.identifier = NSUserInterfaceItemIdentifier("canvas-size-height")

        let currentLabel = fieldLabel("\(originalWidth) × \(originalHeight) px")
        currentLabel.font = DS.mono(13)
        currentLabel.textColor = DS.textMuted

        var rows: [[NSView]] = [
            [fieldLabel("Current size:"), currentLabel],
            [fieldLabel("Width:"), widthField],
            [fieldLabel("Height:"), heightField],
            [NSGridCell.emptyContentView, entry.newSizeLabel],
            [NSGridCell.emptyContentView, entry.relativeCheckbox],
            [fieldLabel("Anchor:"), anchorGrid],
        ]
        if let extensionColor {
            rows.append([fieldLabel("Extension color:"), extensionColor.row])
            rows.append([NSGridCell.emptyContentView, extensionColor.note])
        }
        let grid = NSGridView(views: rows)
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 106
        grid.cell(for: anchorGrid)?.yPlacement = .top

        let cancelButton = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        let applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        applyButton.identifier = NSUserInterfaceItemIdentifier("canvas-size-apply")
        view = makeSheetView(
            title: "Canvas Size",
            hint: "Grows or trims the canvas without scaling. Layers keep "
                + "their pixels and can be revealed again later.",
            content: grid,
            buttonRow: makeButtonRow(
                cancel: cancelButton, apply: applyButton,
                leading: [sheetFootnote("max 100 MP")]))
    }

    @objc private func applyClicked(_ sender: Any?) {
        guard let size = entry.resultingSize else {
            NSSound.beep()
            return
        }
        let (w, h) = (size.width, size.height)
        guard w * h <= RasterImage.maxResizePixels else {
            let alert = NSAlert()
            alert.messageText = "Size Too Large"
            alert.informativeText = RasterDocument.canvasTooLargeRefusal
            if let window = view.window {
                alert.beginSheetModal(for: window)
            } else {
                alert.runModal()
            }
            return
        }
        // Same refusal, same reason (ChannelBudget): growing the canvas grows
        // every channel with it.
        if let reason = document.doc?.channelBudgetRefusal(width: w, height: h) {
            presentChannelBudgetAlert(reason)
            return
        }
        // The anchor pins the existing content: its column/row chooses how
        // much of the size delta lands left/above the old canvas origin.
        let (originX, originY) = RasterDocument.canvasSizeOrigin(oldWidth: originalWidth,
            oldHeight: originalHeight, newWidth: w, newHeight: h, anchor: anchorGrid.anchor)
        // The Extension color, resolved before the sheet closes: a colour the document cannot
        // take is reported and the sheet stays.
        let resolved: (color: NSColor, background: CropBackground)?
        do {
            resolved = try document.doc.flatMap { try extensionColor?.resolved(in: $0) }
        } catch {
            document.presentError(error)
            return
        }
        dismiss(self)
        guard w != originalWidth || h != originalHeight else { return }
        document.applyEdit(
            "Canvas Size",
            record: .canvasSize(width: w, height: h, anchor: anchorGrid.anchor,
                                backgroundColor: resolved?.color),
            resultingSelection: document.selectionCarried(
                canvasWidth: w, height: h, originX: originX, originY: originY)
        ) {
            try $0.canvasResized(w: w, h: h, originX: originX, originY: originY,
                                 indexedBackground: IndexedDocument.swatch,
                                 background: resolved?.background)
        }
    }

    @objc private func cancelClicked(_ sender: Any?) {
        dismiss(self)
    }
}
