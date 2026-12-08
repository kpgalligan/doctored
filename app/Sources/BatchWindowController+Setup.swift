import AppKit

/// The Batch setup pane's delivery rows and its memory of the last run (`BatchMemory`).
///
/// The rules the card used to spell out in four wrapped footnotes are the tooltips of the
/// rows they govern, so the card fits a 720 pt window with RAW develop collapsed.
extension BatchWindowController {
    /// Deliver with, Metadata policy (hidden for a flat copy), Name as with its tokens,
    /// Existing files and On error.
    func makeDeliveryRows() -> [NSView] {
        let deliverTip =
            "Flat copy: every file is written flattened, in the format above. The layered "
            + ".doctored format is not offered here: a batch produces copies, and a copy of a "
            + "document is the picture it makes.\n\nAn export preset supplies the destination "
            + "folder, the naming pattern and every delivery option, and never overwrites a "
            + "file. The format above and the name and overwrite controls below apply to a "
            + "flat copy only."
        let deliver = cardPopupRow(
            label: "Deliver with:", titles: ["Flat copy"] + presets.map(\.name),
            selected: presetIndex
        ) { [weak self] index in
            self?.deliverWithChanged(index)
        }
        deliver.toolTip = deliverTip
        deliver.popUp?.toolTip = deliverTip
        deliver.popUp?.setAccessibilityIdentifier("batch.deliverWith")
        presetRow = deliver

        let policy = cardPopupRow(
            label: "Metadata policy:", titles: ["Preset's own"] + policies.map(\.name),
            selected: policyIndex
        ) { [weak self] index in
            self?.policyIndex = index
        }
        policy.setAccessibilityIdentifier("batch.policy")
        policyRow = policy

        DSField.style(templateField)
        templateField.stringValue = template
        templateField.delegate = self
        templateField.widthAnchor.constraint(equalToConstant: 180).isActive = true
        templateField.setAccessibilityIdentifier("batch.nameAs")
        templateField.toolTip =
            "Tokens: {name} (the input file's own name) and {n} (1, 2, 3…, zero-padded). "
            + "The extension always comes from the format above."
        let tokens = NSTextField(labelWithString: "Tokens: {name} {n}")
        tokens.font = DS.sans(11)
        tokens.textColor = DS.textMuted
        let nameRow = NSStackView(views: [labelColumn("Name as:"), templateField, tokens])
        nameRow.orientation = .horizontal
        nameRow.alignment = .centerY
        nameRow.spacing = 12

        let existing = cardCheckboxRow(
            label: "Existing files:", title: "Overwrite existing files", on: overwrite
        ) { [weak self] on in
            self?.overwrite = on
        }
        existing.checkbox?.setAccessibilityIdentifier("batch.overwrite")
        overwriteRow = existing

        let errorTip =
            "On: a failed step halts the run, and the file it was working on is not written. "
            + "Off: that file is written as the action left it, and every failed step is "
            + "listed against it in the report."
        let onError = cardCheckboxRow(
            label: "On error:", title: "Stop the whole run", on: stopOnError
        ) { [weak self] on in
            self?.stopOnError = on
        }
        onError.toolTip = errorTip
        onError.checkbox?.toolTip = errorTip
        onError.checkbox?.setAccessibilityIdentifier("batch.onError")

        return [deliver, policy, nameRow, existing, onError]
    }

    /// Puts the last run's settings back before the rows are built: each folder only while it
    /// still exists ("None chosen" otherwise), the template only while it is still valid, and
    /// the preset only while one of that name is in the library (Flat copy otherwise).
    func restoreLastRun() {
        guard let memory = BatchMemory.load() else { return }
        if let input = BatchMemory.existingFolder(memory.inputFolder) {
            inputFolder = input
            showInput(input)
        }
        outputFolder = BatchMemory.existingFolder(memory.outputFolder)
        exportOptions.selectedFormat = memory.format
        exportOptions.quality = memory.jpegQuality
        exportOptions.embedProfile = memory.embedProfile
        exportOptions.stripMetadata = memory.stripMetadata
        if BatchRun.templateProblem(memory.nameTemplate) == nil {
            template = memory.nameTemplate
        }
        let preset = memory.presetName.flatMap { name in presets.firstIndex { $0.name == name } }
        presetIndex = preset.map { $0 + 1 } ?? 0
    }

    /// Records the window's state as the run starts: Flat copy as no preset, the template
    /// exactly as typed.
    func recordLastRun() {
        BatchMemory(
            inputFolder: inputFolder?.path, outputFolder: outputFolder?.path,
            format: exportOptions.selectedFormat, jpegQuality: exportOptions.quality,
            embedProfile: exportOptions.embedProfile,
            stripMetadata: exportOptions.stripMetadata, nameTemplate: template,
            presetName: presets.indices.contains(presetIndex - 1)
                ? presets[presetIndex - 1].name : nil
        ).record()
    }

    /// The input readout: "<path> — N image(s)", with the whole path as its tooltip.
    func showInput(_ url: URL) {
        let count = BatchRun.imageURLs(in: url).count
        show(url, in: inputLabel, suffix: " — \(count) image\(count == 1 ? "" : "s")")
    }

    /// Deliver with changed: the rows a preset governs, then the window's height, since the
    /// Metadata policy row shows only for a preset.
    private func deliverWithChanged(_ index: Int) {
        presetIndex = index
        updateDeliveryEnablement()
        fitToScreen()
    }
}
