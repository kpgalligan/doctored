import AppKit

/// The stop editor the gradient dialogs share: `GradientEditorView`'s ramp
/// and stop bar, with its midpoint diamonds, over the selected stop's
/// Position, Opacity and Colour and the selected diamond's Midpoint. The
/// Gradient tool's stops sheet (`GradientStopsSheetController`), the
/// Gradient fill-layer dialog (`FillLayerSheetController`) and the Layer
/// Style panes' gradient rows (`PaneGradientStopsRow`) each hold one, so a
/// ramp is edited the same way in all of them.
///
/// Stop colours here are AUTHORED sRGB (`GradientEditorView`'s colour rule):
/// the tool converts them into the document when it paints, and a fill layer
/// or a layer style stores them authored and the core converts them when it
/// renders. The Gradient Map dialog keeps its own controls: its stops are the
/// document's own numbers.
///
/// `compact` puts Position beside Opacity and Colour beside Midpoint, two
/// rows under the ramp instead of four, for the Layer Style sheet's narrower
/// pane; `showsMidpoints` false hides the diamonds and the Midpoint field,
/// for a gradient whose midpoints the core does not keep (a glow's).
///
/// One value in (`fill`), one closure out for the stops (`onChange`, fired for
/// an edit made here and never for an assignment from outside).
///
/// The Preset row (`GradientPresetRow`) lists the read-only built-ins, the
/// user's gradient library and Save Preset…: choosing a gradient replaces the
/// stops (`onChange`) and hands its Smoothness to the host
/// (`onPresetSmoothness`), and a built-in then fires `onBuiltInChosen`; Save
/// reads the stops here and the host's Smoothness (`currentSmoothness`). A
/// muted label after the pull-down names the last preset chosen or saved here,
/// with "(edited)" once an edit is made here; an outside `fill` whose stops
/// differ from the editor's clears it, and one that echoes the same stops (a
/// style row's `reload()`) keeps it. Information only: Save never overwrites.
final class GradientStopsPane: NSView, NSTextFieldDelegate {
    private let editor = GradientEditorView(frame: NSRect(x: 0, y: 0, width: 376, height: 72))
    private let presetPopup = NSPopUpButton(frame: .zero, pullsDown: true)
    /// The last preset chosen or saved here (`presetName`), muted, after the pull-down.
    private let presetNameLabel = NSTextField(labelWithString: "")
    /// The last preset chosen or saved here; nil until one is, and after an outside `fill`
    /// whose stops differ.
    private var presetName: String?
    /// Whether an edit was made here since `presetName` was set.
    private var presetEdited = false
    private let positionField = NSTextField(string: "")
    private let opacityField = NSTextField(string: "")
    /// The selected diamond's midpoint, 5…95 % of its segment; disabled with
    /// no diamond selected.
    private let midpointField = NSTextField(string: "")
    private let colorWell = PickerColorWell(frame: .zero)
    /// True while the controls are refilled from the model, so the writes
    /// that causes (a colour well sends its action when its colour is set)
    /// are not read back as edits.
    private var isSyncing = false

    /// Fires for a stop added, moved, removed, recoloured or faded here, or a midpoint moved.
    var onChange: ((GradientFill) -> Void)?
    /// A chosen preset's Smoothness, a fraction, for the host's own field.
    var onPresetSmoothness: ((Double) -> Void)?
    /// The host's Smoothness as a fraction, which Save Preset… stores.
    var currentSmoothness: (() -> Double)?
    /// A built-in picked in the Preset row, after its stops are applied (after `onChange`).
    var onBuiltInChosen: ((GradientBuiltIn) -> Void)?

    /// The name label's text, for a probe: empty, the preset's name, or the name and
    /// " (edited)".
    var presetLabel: String { presetNameLabel.stringValue }

    var fill: GradientFill {
        get { editor.fill }
        set {
            let shown = editor.fill.stops
            editor.fill = newValue
            if editor.fill.stops != shown {
                presetName = nil
                presetEdited = false
                showPresetName()
            }
            syncStopControls()
        }
    }

    init(fill: GradientFill, width: CGFloat = sheetWidth - sheetInset * 2,
         compact: Bool = false, showsMidpoints: Bool = true) {
        super.init(frame: .zero)
        editor.colorSpace = .sRGB
        editor.showsMidpoints = showsMidpoints
        editor.fill = fill
        editor.selectedStop = 0
        editor.onFillChanged = { [weak self] _ in self?.editorChanged() }
        editor.onSelectionChanged = { [weak self] _ in self?.syncStopControls() }
        editor.onEditColor = { [weak self] _ in self?.colorWell.openPicker() }
        editor.onMidpointSelectionChanged = { [weak self] _ in self?.syncStopControls() }
        editor.identifier = NSUserInterfaceItemIdentifier("gradient-stops-ramp")
        editor.translatesAutoresizingMaskIntoConstraints = false
        for field in [positionField, opacityField, midpointField] { styleField(field) }
        if let formatter = midpointField.formatter as? NumberFormatter {
            formatter.minimum = 5
            formatter.maximum = 95
            formatter.maximumFractionDigits = 0
        }
        positionField.identifier = NSUserInterfaceItemIdentifier("gradient-stop-position")
        opacityField.identifier = NSUserInterfaceItemIdentifier("gradient-stop-opacity")
        midpointField.identifier = NSUserInterfaceItemIdentifier("gradient-midpoint-location")
        colorWell.target = self
        colorWell.action = #selector(colorPicked(_:))
        colorWell.pickerTitle = "Color Picker (Stop Color)"
        colorWell.identifier = NSUserInterfaceItemIdentifier("gradient-stop-color")
        colorWell.translatesAutoresizingMaskIntoConstraints = false
        GradientPresetRow.fill(presetPopup)
        presetPopup.target = self
        presetPopup.action = #selector(presetChosen(_:))
        presetPopup.font = DS.sans(12)
        presetPopup.identifier = NSUserInterfaceItemIdentifier("gradient-preset")
        presetNameLabel.font = DS.sans(12)
        presetNameLabel.textColor = DS.textMuted
        presetNameLabel.lineBreakMode = .byTruncatingTail
        presetNameLabel.maximumNumberOfLines = 1
        presetNameLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        presetNameLabel.identifier = NSUserInterfaceItemIdentifier("gradient-preset-name")
        let presetRow = NSStackView(views: [presetPopup, presetNameLabel])
        presetRow.orientation = .horizontal
        presetRow.alignment = .centerY
        presetRow.spacing = 8

        let midpoint: [NSView] = showsMidpoints
            ? [fieldLabel("Midpoint:"), percentRow(midpointField)] : []
        let rows: [[NSView]] = compact
            ? [
                [fieldLabel("Preset:"), presetRow],
                [fieldLabel("Position:"), percentRow(positionField),
                 fieldLabel("Opacity:"), percentRow(opacityField)],
                [fieldLabel("Color:"), colorWell] + midpoint,
            ]
            : [
                [fieldLabel("Preset:"), presetRow],
                [fieldLabel("Position:"), percentRow(positionField)],
                [fieldLabel("Opacity:"), percentRow(opacityField)],
                [fieldLabel("Color:"), colorWell],
            ] + (midpoint.isEmpty ? [] : [midpoint])
        let grid = NSGridView(views: rows)
        if compact, grid.numberOfColumns > 2 {
            // The Preset popup takes the whole width; the second label
            // column right-aligns like the first.
            grid.mergeCells(inHorizontalRange: NSRange(location: 1, length: grid.numberOfColumns - 1),
                            verticalRange: NSRange(location: 0, length: 1))
            grid.column(at: 2).xPlacement = .trailing
        }
        grid.rowSpacing = 8
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 106
        let stack = NSStackView(views: [editor, grid])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            editor.widthAnchor.constraint(equalToConstant: width),
            editor.heightAnchor.constraint(equalToConstant: 72),
            colorWell.widthAnchor.constraint(equalToConstant: 44),
            colorWell.heightAnchor.constraint(equalToConstant: 24),
            // A long preset name truncates instead of widening the pane.
            presetRow.trailingAnchor.constraint(lessThanOrEqualTo: editor.trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        syncStopControls()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("GradientStopsPane does not support NSCoder")
    }

    // MARK: - Editing

    private func editorChanged() {
        syncStopControls()
        editMade()
    }

    /// Every edit made here (the ramp, the colour well, Position, Opacity, Midpoint): the named
    /// preset, if any, is marked edited, then `onChange`.
    private func editMade() {
        if presetName != nil { presetEdited = true }
        showPresetName()
        onChange?(editor.fill)
    }

    /// The name label: the preset's name, with " (edited)" after an edit; empty with none.
    private func showPresetName() {
        let text = presetName.map { presetEdited ? "\($0) (edited)" : $0 } ?? ""
        presetNameLabel.stringValue = text
        presetNameLabel.toolTip = text.isEmpty ? nil : text
    }

    /// The Preset row: a built-in, a library gradient, or Save Preset….
    @objc private func presetChosen(_ sender: NSPopUpButton) {
        if sender.selectedItem?.title == GradientPresetRow.saveTitle {
            if let saved = GradientPresetRow.promptSave(
                stops: editor.fill.stops, smoothness: currentSmoothness?() ?? 1) {
                showSavedPreset(saved)
            }
            return
        }
        let builtIn = sender.selectedItem?.representedObject as? GradientBuiltIn
        guard let preset = GradientPresetRow.preset(for: sender.selectedItem) else { return }
        applyPreset(preset)
        if let builtIn { onBuiltInChosen?(builtIn) }
    }

    /// What Save Preset… does after the library write: the row lists the saved gradient and the
    /// label names it, unedited, since the stops shown are the ones saved.
    private func showSavedPreset(_ preset: GradientPreset) {
        GradientPresetRow.fill(presetPopup)
        presetName = preset.name
        presetEdited = false
        showPresetName()
    }

    /// `preset`'s stops in place of the pane's, as an edit made here (`onChange`), and its
    /// Smoothness to the host; the label then names it, unedited.
    func applyPreset(_ preset: GradientPreset) {
        var fill = editor.fill
        fill.stops = preset.stops
        editor.fill = fill
        editor.selectedStop = 0
        editorChanged()
        presetName = preset.name
        presetEdited = false
        showPresetName()
        onPresetSmoothness?(preset.smoothness)
    }

    /// The Preset row's titles, for a probe: the face, the built-ins, the library, Save Preset….
    var presetTitles: [String] { presetPopup.itemTitles }

    /// The selected stop's index, for a probe: assigning it selects that stop
    /// as a click on its marker does, firing nothing.
    var selectedStopIndex: Int {
        get { editor.selectedStop }
        set {
            editor.selectedStop = newValue
            syncStopControls()
        }
    }

    /// What the colour well's action does with `color`, for a probe: the
    /// selected stop recoloured, as an edit made here (`onChange`).
    func pick(_ color: NSColor) {
        isSyncing = true
        colorWell.color = color
        isSyncing = false
        colorPicked(colorWell)
    }

    @objc private func colorPicked(_ sender: NSColorWell) {
        guard !isSyncing, selectedStop() != nil else { return }
        editor.setColor(LayerStyleColor.hex(sender.color), forStop: editor.selectedStop)
        editMade()
    }

    /// The two fields edit live: every keystroke moves or fades the stop, and
    /// the field being typed in is never rewritten under the caret. An empty
    /// field is a keystroke on the way to a number.
    func controlTextDidChange(_ obj: Notification) {
        guard !isSyncing, let field = obj.object as? NSTextField,
              !field.stringValue.trimmingCharacters(in: .whitespaces).isEmpty
        else { return }
        // The Midpoint field edits the selected DIAMOND, never whichever
        // stop happens to be selected.
        if field === midpointField {
            guard let midpoint = editor.selectedMidpoint else { return }
            editor.setMidpoint(min(max(field.doubleValue, 5), 95) / 100, for: midpoint)
            syncStopControls(except: field)
            editMade()
            return
        }
        guard selectedStop() != nil else { return }
        let index = editor.selectedStop
        let percent = min(max(field.doubleValue, 0), 100)
        if field === positionField {
            editor.setPosition(percent / 100, forStop: index)
        } else if field === opacityField {
            editor.setOpacity(percent / 100, forStop: index)
        } else {
            return
        }
        syncStopControls(except: field)
        editMade()
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        syncStopControls()
    }

    // MARK: - Keeping the controls and the ramp in step

    private func selectedStop() -> GradientStop? {
        let stops = editor.fill.stops
        let index = editor.selectedStop
        return stops.indices.contains(index) ? stops[index] : nil
    }

    private func syncStopControls(except editing: NSTextField? = nil) {
        isSyncing = true
        defer { isSyncing = false }
        syncMidpointField(except: editing)
        guard let stop = selectedStop() else {
            for field in [positionField, opacityField] {
                field.stringValue = ""
                field.isEnabled = false
            }
            colorWell.isEnabled = false
            return
        }
        for field in [positionField, opacityField] { field.isEnabled = true }
        colorWell.isEnabled = true
        if positionField !== editing { positionField.doubleValue = stop.position * 100 }
        if opacityField !== editing { opacityField.doubleValue = stop.opacity * 100 }
        colorWell.color = LayerStyleColor.color(fromHex: stop.color) ?? .black
    }

    /// The Midpoint field follows the selected diamond: cleared and disabled
    /// without one.
    private func syncMidpointField(except editing: NSTextField?) {
        let stops = editor.fill.stops
        guard let midpoint = editor.selectedMidpoint, stops.indices.contains(midpoint.segment)
        else {
            midpointField.stringValue = ""
            midpointField.isEnabled = false
            return
        }
        midpointField.isEnabled = true
        if midpointField !== editing {
            midpointField.doubleValue = (GradientEditorView.midpointValue(
                of: stops[midpoint.segment], opacity: midpoint.opacity) * 100).rounded()
        }
    }

    // MARK: - Layout pieces

    /// A percentage field, 0…100 with one decimal — the Gradient Map
    /// dialog's.
    private func styleField(_ field: NSTextField) {
        let formatter = NumberFormatter()
        formatter.numberStyle = .decimal
        formatter.allowsFloats = true
        formatter.maximumFractionDigits = 1
        formatter.minimum = 0
        formatter.maximum = 100
        field.formatter = formatter
        field.delegate = self
        field.alignment = .right
        DSField.style(field)
        field.widthAnchor.constraint(equalToConstant: 62).isActive = true
    }

    private func percentRow(_ field: NSTextField) -> NSView {
        let suffix = NSTextField(labelWithString: "%")
        suffix.font = DS.sans(13)
        suffix.textColor = DS.textMuted
        let row = NSStackView(views: [field, suffix])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = 6
        return row
    }
}
