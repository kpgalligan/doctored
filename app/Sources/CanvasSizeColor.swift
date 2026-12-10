import AppKit

// Image ▸ Canvas Size…'s Extension color (`designs/neural-models.md`, "Canvas Size new-area
// colour"): the colour the new canvas area takes. Transparent, the default, pads nothing; any
// other choice pads a qualifying opaque Background with that colour (the core's
// `doc_crop_extend` Canvas Size clauses, asked through `padsBackground`) and leaves every other
// layer's new area transparent. A Bitmap document, and an Indexed one with no transparent index,
// always give the new area a colour, so Transparent is not offered there. MCP `canvas_size`'s
// `background_color` and the recorded step carry the same colour.

/// The Extension color pop-up's choices, in menu order.
enum CanvasExtensionColor: Int, CaseIterable {
    case transparent, foreground, background, white, black, other

    var title: String {
        switch self {
        case .transparent: return "Transparent"
        case .foreground: return "Foreground Color"
        case .background: return "Background Color"
        case .white: return "White"
        case .black: return "Black"
        case .other: return "Other…"
        }
    }

    /// The Fill contents whose colour this choice takes (`FillContents.color`); nil for
    /// Transparent.
    var contents: FillContents? {
        switch self {
        case .transparent: return nil
        case .foreground: return .foreground
        case .background: return .background
        case .white: return .white
        case .black: return .black
        case .other: return .color
        }
    }
}

extension RasterDocument {
    /// Whether Canvas Size's new area always takes a colour: a Bitmap document, or an Indexed
    /// one with no transparent index (read off the descriptor).
    var canvasExtensionAlwaysFills: Bool {
        if isBitmap { return true }
        guard isIndexed else { return false }
        let indexed = precisionInfo?["indexed"] as? [String: Any]
        return !(indexed?["transparent_index"] is Int)
    }

    /// Whether an Extension color reaches the new area: always on those documents, else when the
    /// core would pad entry 0 (`padsBackground`, which scans it once).
    var canvasExtensionFills: Bool { canvasExtensionAlwaysFills || padsBackground }
}

/// The Canvas Size sheet's Extension color row: the pop-up, the well Other… shows and the note
/// under them. The sheet holds it; it is the pop-up's and the well's target.
final class CanvasExtensionColorControl: NSObject {
    static let fillsNote = "Fills the Background layer only."
    static let noBackgroundNote = "Only an opaque Background can be filled."
    static let opaqueModeNote = "The new area cannot be transparent here."

    let popup = NSPopUpButton(frame: .zero, pullsDown: false)
    let well = PickerColorWell(frame: .zero)
    let note = NSTextField(labelWithString: "")
    let row: NSStackView
    /// The ink the picker returned for Other… on a CMYK document; nil after a panel change.
    private var otherInk: CmykInk?

    /// Asks `document` once, at open, whether a colour can reach the new area.
    init(document doc: RasterDocument) {
        row = NSStackView(views: [popup, well])
        super.init()
        popup.font = DS.sans(13)
        popup.autoenablesItems = false
        popup.addItems(withTitles: CanvasExtensionColor.allCases.map(\.title))
        popup.identifier = NSUserInterfaceItemIdentifier("canvas-size-color")
        popup.target = self
        popup.action = #selector(choiceChanged(_:))

        well.color = .white
        well.pickerTitle = "Color Picker (Extension Color)"
        well.identifier = NSUserInterfaceItemIdentifier("canvas-size-color-well")
        well.target = self
        well.action = #selector(wellChanged(_:))
        well.widthAnchor.constraint(equalToConstant: 54).isActive = true
        well.heightAnchor.constraint(equalToConstant: 22).isActive = true
        if doc.isCmyk, let precision = doc.precision {
            well.cmykContext = { [weak self] in
                PickerCmykContext(document: precision, isCmyk: true, ink: self?.otherInk)
            }
        }
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = 8

        note.font = DS.sans(11)
        note.textColor = DS.textMuted
        note.identifier = NSUserInterfaceItemIdentifier("canvas-size-color-note")
        if !doc.canvasExtensionFills {
            popup.selectItem(at: CanvasExtensionColor.transparent.rawValue)
            popup.isEnabled = false
            note.stringValue = Self.noBackgroundNote
        } else if doc.canvasExtensionAlwaysFills {
            popup.item(at: CanvasExtensionColor.transparent.rawValue)?.isEnabled = false
            popup.selectItem(at: CanvasExtensionColor.background.rawValue)
            note.stringValue = Self.opaqueModeNote
        } else {
            popup.selectItem(at: CanvasExtensionColor.transparent.rawValue)
            note.stringValue = Self.fillsNote
        }
        updateWell()
    }

    private var choice: CanvasExtensionColor {
        CanvasExtensionColor(rawValue: popup.indexOfSelectedItem) ?? .transparent
    }

    /// The chosen colour and the core's `background` for it on `doc`; nil for Transparent. The
    /// swatches are the rail's (`ToolOptionsStore`), Other… is the well's, and the stored CMYK and
    /// Lab inks go with them as Fill's colours do.
    func resolved(in doc: RasterDocument) throws -> (color: NSColor, background: CropBackground)? {
        let choice = self.choice
        guard let contents = choice.contents else { return nil }
        let shared = ToolOptionsStore.shared.sharedState
        guard let color = contents.color(
            foreground: TextLayer.color(fromHex: shared.foreground) ?? .black,
            background: TextLayer.color(fromHex: shared.background) ?? .white,
            custom: well.color, in: doc.nsColorSpace)
        else { return nil }
        let cmykInk: CmykInk?
        let labInk: LabInk?
        switch choice {
        case .foreground: (cmykInk, labInk) = (shared.foregroundInk, shared.foregroundLab)
        case .background: (cmykInk, labInk) = (shared.backgroundInk, shared.backgroundLab)
        case .other: (cmykInk, labInk) = (otherInk, nil)
        case .transparent, .white, .black: (cmykInk, labInk) = (nil, nil)
        }
        return (color, try CropBackground.make(color, cmykInk: cmykInk, labInk: labInk, in: doc))
    }

    @objc private func choiceChanged(_ sender: Any?) {
        updateWell()
    }

    @objc private func wellChanged(_ sender: Any?) {
        otherInk = well.pickedInk
    }

    /// The well shows only for Other…, the one choice it names.
    private func updateWell() {
        well.isHidden = choice != .other
        if well.isHidden { well.deactivate() }
    }
}
