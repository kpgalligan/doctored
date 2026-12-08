import AppKit

/// The Batch card's export options (`BatchWindowController`, its only user): the flat copy's
/// format pop-up, a JPEG-only quality slider, and the two colour/metadata checkboxes.
///
/// It lays out on the card's grid: its label column is the card's own (`labelColumnWidth`,
/// labels trailing), so the pop-up, the slider and both checkboxes share the left edge of every
/// other control on the card, and it has no insets of its own.
///
/// Every per-format answer the checkboxes need — greyed or live, and the
/// tooltip either way — comes from `ExportCapabilities`, which asks the
/// core. This file decides layout and nothing about what a PNG can hold.
final class ExportAccessoryController: NSViewController {
    private let formatPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let qualitySlider = NSSlider(
        value: 90, minValue: 10, maxValue: 100, target: nil, action: nil)
    private let qualityLabel = fieldLabel("Quality:")
    private let qualityValueLabel = NSTextField(labelWithString: "90")
    private let profileCheckbox = NSButton(
        checkboxWithTitle: "Embed colour profile", target: nil, action: nil)
    private let metadataCheckbox = NSButton(
        checkboxWithTitle: "Strip metadata", target: nil, action: nil)
    /// The width of the card's label column, which column 0 takes.
    private let labelColumnWidth: CGFloat

    /// The pop-up's and the slider's width: the card grid's control column.
    private static let controlWidth: CGFloat = 180

    private var format: ExportFormat = .png
    private var qualityValue: Int = 90
    private var embed = true
    private var strip = false

    init(labelColumnWidth: CGFloat) {
        self.labelColumnWidth = labelColumnWidth
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ExportAccessoryController does not support NSCoder")
    }

    /// Embed the document's ICC profile in the exported file. Default on:
    /// an untagged export is the bug colour management exists to prevent.
    /// The export path honours it, and a format that cannot carry a profile
    /// ignores it — the checkbox greys out and says why.
    var embedProfile: Bool {
        get { embed }
        set {
            embed = newValue
            if isViewLoaded { syncControls() }
        }
    }

    /// Drop the document's EXIF / XMP / IPTC packets. Default off, so a
    /// photograph keeps its capture data (with the orientation reset).
    var stripMetadata: Bool {
        get { strip }
        set {
            strip = newValue
            if isViewLoaded { syncControls() }
        }
    }

    var selectedFormat: ExportFormat {
        get { format }
        set {
            format = newValue
            if isViewLoaded { syncControls() }
        }
    }

    var quality: Int {
        get { qualityValue }
        set {
            qualityValue = min(max(newValue, 10), 100)
            if isViewLoaded { syncControls() }
        }
    }

    override func loadView() {
        // A batch writes through `save_copy`, a flat save, which refuses the
        // host-encoded formats; they are reachable from the export workspace
        // only (Phase 11D).
        formatPopup.addItems(withTitles: ExportFormat.flatSaveCases.map { $0.displayName })
        formatPopup.setAccessibilityIdentifier("export-options.format")
        formatPopup.font = DS.sans(13)
        formatPopup.target = self
        formatPopup.action = #selector(formatChanged(_:))
        formatPopup.widthAnchor.constraint(equalToConstant: Self.controlWidth).isActive = true

        qualitySlider.isContinuous = true
        qualitySlider.target = self
        qualitySlider.action = #selector(qualityChanged(_:))
        qualitySlider.setAccessibilityIdentifier("export-options.quality")
        qualitySlider.widthAnchor.constraint(equalToConstant: Self.controlWidth).isActive = true

        qualityValueLabel.font = DS.mono(12)
        qualityValueLabel.alignment = .right
        qualityValueLabel.widthAnchor.constraint(equalToConstant: 32).isActive = true

        profileCheckbox.setAccessibilityIdentifier("export-options.embedProfile")
        metadataCheckbox.setAccessibilityIdentifier("export-options.stripMetadata")
        for box in [profileCheckbox, metadataCheckbox] {
            box.font = DS.sans(13)
            box.target = self
            box.action = #selector(optionChanged(_:))
        }

        // The checkboxes go in the control column, so the popup, the slider
        // and both boxes share one left edge; column 0 is the card's trailing
        // label column and a checkbox carries its own title instead.
        let grid = NSGridView(views: [
            [fieldLabel("Format:"), formatPopup, NSGridCell.emptyContentView],
            [qualityLabel, qualitySlider, qualityValueLabel],
            [NSGridCell.emptyContentView, profileCheckbox, NSGridCell.emptyContentView],
            [NSGridCell.emptyContentView, metadataCheckbox, NSGridCell.emptyContentView],
        ])
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        grid.column(at: 0).width = labelColumnWidth
        grid.column(at: 0).xPlacement = .trailing
        grid.translatesAutoresizingMaskIntoConstraints = false

        // No insets: the card's stack spaces this view like any other row, and
        // the grid's own edges set its size.
        let container = NSView()
        container.addSubview(grid)
        NSLayoutConstraint.activate([
            grid.topAnchor.constraint(equalTo: container.topAnchor),
            grid.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            grid.trailingAnchor.constraint(lessThanOrEqualTo: container.trailingAnchor),
            grid.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        view = container
        syncControls()
    }

    private func syncControls() {
        let all = ExportFormat.flatSaveCases
        if let index = all.firstIndex(of: format) {
            formatPopup.selectItem(at: index)
        }
        qualitySlider.integerValue = qualityValue
        qualityValueLabel.stringValue = "\(qualityValue)"
        let jpegSelected = format == .jpeg
        qualitySlider.isEnabled = jpegSelected
        qualityLabel.textColor = jpegSelected ? DS.textStrong : DS.textFaint
        qualityValueLabel.textColor = jpegSelected ? DS.textStrong : DS.textFaint
        syncOption(profileCheckbox, .colorProfile, on: embed)
        syncOption(metadataCheckbox, .metadata, on: strip)
    }

    /// One checkbox against the chosen format: its state, whether it has
    /// anything to decide, and the tooltip that explains either case.
    ///
    /// A disabled `NSButton` greys its own title, so unlike the quality
    /// row's plain labels there is nothing here to recolour by hand.
    ///
    /// A greyed box keeps showing the standing preference rather than
    /// flipping to the outcome the format forces: the preference has to
    /// survive a trip through BMP and back, and a checkbox that moved on
    /// its own would read as an edit the user made.
    private func syncOption(_ box: NSButton, _ option: ExportCapabilities.Option, on: Bool) {
        box.state = on ? .on : .off
        let reason = ExportCapabilities.disabledReason(format, for: option)
        box.isEnabled = reason == nil
        box.toolTip = reason ?? ExportCapabilities.carriedNote(format, for: option)
    }

    @objc private func formatChanged(_ sender: Any?) {
        let all = ExportFormat.flatSaveCases
        let index = formatPopup.indexOfSelectedItem
        guard index >= 0, index < all.count else { return }
        format = all[index]
        syncControls()
    }

    @objc private func qualityChanged(_ sender: Any?) {
        qualityValue = qualitySlider.integerValue
        qualityValueLabel.stringValue = "\(qualityValue)"
    }

    /// Both checkboxes report here: neither changes what the other or the
    /// format popup shows, so there is nothing to re-sync.
    @objc private func optionChanged(_ sender: Any?) {
        embed = profileCheckbox.state == .on
        strip = metadataCheckbox.state == .on
    }
}
