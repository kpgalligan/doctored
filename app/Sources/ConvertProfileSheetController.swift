import AppKit

/// Image > Mode > Convert to Profile…: transform every layer's pixels into
/// another space so the picture looks the same.
///
/// The counterpart of Assign, and the reverse trade: Convert changes the
/// pixel NUMBERS so that what the eye sees does not change. Only the layers
/// are converted — masks, alpha channels and layer descriptions are
/// coverage, not colour — and a conversion into a smaller gamut clips, which
/// is the one thing worth previewing here and why this sheet has a live
/// preview at all.
///
/// "What the eye sees does not change" is true of each LAYER and not of
/// every composite, and the note says which this document is: blend math, an
/// adjustment layer's parameters and a Blend If threshold are all evaluated
/// on the numbers being changed, so such a stack visibly moves — correctly,
/// but not silently. `ColorProfileControls.appearanceDependsOnNumbers` is
/// the question.
///
/// Three refusals live in the copy rather than in a disabled menu item,
/// because a beep cannot tell them apart: a document whose own profile has
/// no table this build can convert FROM, a loaded profile it cannot convert
/// INTO (at 32 bits any profile with no matrix/TRC model), and a destination
/// that describes the space the document is already in has nothing to
/// convert. The first two are real ICC profiles Doctored will happily
/// display, embed and assign — it is only the transform that cannot run —
/// so the sheet names the reason and points at Assign.
///
/// The third is the one that has to be asked of the CORE. "Is this the space
/// we are in?" is not "are these the same bytes": the "sRGB IEC61966-2.1"
/// blob most cameras and Photoshop embed is 3144 bytes against the built-in
/// sRGB's 2568 and describes exactly the same space, so a byte comparison
/// lights Apply up for a conversion the core then refuses — a dismissed
/// sheet and an unexplained beep. `RasterProfile.describesSameSpace` asks the
/// question the core answers, and `changesNothing` holds what each depth does
/// with the answer.
///
/// The sheet opens on Color Settings' intent and compensation
/// (`openingOptions(for:)`), and reserves room for its longest note, so Apply
/// never moves under the pointer.
final class ConvertProfileSheetController: NSViewController {
    private weak var editor: EditorViewController?
    private weak var canvas: ImageCanvasView?
    /// The handle the preview runs on, captured when the sheet opened: the
    /// PreviewRenderer closure runs on a background queue and must never
    /// reach into live document state (`AdjustmentSheet`'s `baseDoc`
    /// rule). Apply re-runs the conversion on the document's CURRENT handle.
    private let baseDoc: RasterDocument
    private let precisionCapture: PrecisionEditorCapture?
    private let retainedState: EditingState?
    private let capturedRevision: UInt64?
    private let currentProfile: Data
    private let currentName: String
    /// Whether the core can DECODE this document's profile for a conversion:
    /// at 8 and 16 bits a matrix/TRC model, or (Phase 11C) a LUT profile with
    /// a readable A2B table; at 32 bits a matrix/TRC model only. This is
    /// `profileCanDecode`, which asks the typed document at depth.
    private let sourceIsConvertible: Bool

    private let profilePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let intentPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let bpcBox = NSButton(checkboxWithTitle: "Black point compensation",
                                  target: nil, action: nil)
    private let adjustmentsPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    /// "Rasterize N RAW layers, then convert" — the disclosed way past
    /// the settings a RAW layer's source cannot follow, shown only while the
    /// preflight refuses for that reason (`sourceRefusal`).
    private let rasterizeBox = NSButton(checkboxWithTitle: "", target: nil, action: nil)
    private let note = ColorProfileControls.noteLabel()
    private let policyNote = ColorProfileControls.noteLabel()
    private var applyButton: NSButton!
    private let renderer = PreviewRenderer()

    /// What the sheet opened on.
    private let openingOptions: ConversionOptions
    /// The intent, BPC and adjustment policy the popups name.
    private var options: ConversionOptions
    /// The core's preflight refusal for the current selection, or nil.
    private var preflightRefusal: String?
    /// The core's sentence when these settings refuse ONLY because they
    /// cannot keep the document's RAW layers bound: the same request with
    /// `rasterizeSources` passes the preflight. nil otherwise.
    private var sourceRefusal: String?
    /// The note when the user cancels a baking preflight's wait: Apply
    /// stays disabled until a setting changes and the check runs again.
    static let preflightCancelled =
        "The conversion check was cancelled. Change a setting to check again."

    /// The core's adjustment report for the current selection.
    private var report = ConversionReport()

    /// The profile the popup names, and what the core makes of it. The kind
    /// and the same-space answer are stored rather than recomputed: each
    /// costs a parse of the blob, and they only ever change when the
    /// selection does.
    private var choice: ProfileChoice
    private var choiceKind: RasterProfileKind
    /// Whether `choice` describes the document's own space, in its own bytes
    /// or others — the core's question, asked through
    /// `ColorProfileControls.describesCurrentSpace`.
    private var choiceIsCurrentSpace: Bool
    /// What this stack keeps and what it does not, read once: it walks every
    /// layer, and the note's measured height asks for it per profile.
    private lazy var appearanceSentence = ColorProfileControls.convertAppearanceSentence(baseDoc)
    /// The adjustment layers' names, bottom first.
    private let adjustmentNames: [String]
    /// The names of the calibrated (`document_v2`) Exposure and White Balance
    /// layers, bottom first: the core's `appearance_invariant` rule, read from
    /// `params.evaluation` as its `adjustment_op` reads it. A destination with
    /// no matrix/TRC model refuses each by name (`calibratedNote`).
    private let calibratedNames: [String]
    /// The most lines the adjustment report takes; the tooltip has it whole.
    private static let policyNoteLines = 5

    /// nil when there is no document, or when its profile cannot be read —
    /// a document always has one, so that means the read failed and the
    /// sheet has nothing truthful to convert from. The caller beeps.
    init?(editor: EditorViewController) {
        guard let doc = editor.document?.doc, let profile = doc.iccProfile, !profile.isEmpty
        else { return nil }
        self.editor = editor
        self.canvas = editor.canvas
        self.baseDoc = doc
        retainedState = doc.retainedSourceIndices.isEmpty ? nil : editor.document?.captureEditingState()
        capturedRevision = editor.document?.revision
        precisionCapture = doc.isHighDepth ? editor.document.flatMap { try? PrecisionEditorCapture($0) } : nil
        self.currentProfile = profile
        self.currentName = doc.profileName
        self.sourceIsConvertible = doc.profileCanDecode
        openingOptions = Self.openingOptions(for: doc)
        options = openingOptions
        adjustmentNames = (0..<doc.layerCount).filter { doc.layerIsAdjustment($0) }
            .map { doc.layerInfo($0)?.name ?? "" }
        calibratedNames = (0..<doc.layerCount).filter { index in
            guard doc.layerIsAdjustment(index), let payload = doc.adjustmentPayload(index) else {
                return false
            }
            return CalibratedAdjustment.supports(payload.op)
                && payload.string("evaluation", default: CalibratedAdjustment.legacy)
                    == CalibratedAdjustment.document
        }.map { doc.layerInfo($0)?.name ?? "" }
        // Opens on the document's own profile, so the sheet starts on the
        // identity: Apply is disabled until a different space is picked, and
        // the canvas needs no first preview because it is already showing
        // exactly what that selection would produce.
        let initial =
            WorkingSpace.allCases.first { $0.profileData == profile }
            .map { ProfileChoice.builtin($0) } ?? ProfileChoice.file(profile, doc.profileName, nil)
        self.choice = initial
        // The opening selection IS the document's profile, and the same-space
        // question's answer for a profile against itself is yes, so Apply
        // starts disabled whatever its kind; the kind is the core's own
        // classification of the blob.
        self.choiceKind = RasterProfile.inspect(profile).kind
        self.choiceIsCurrentSpace = true
        super.init(nibName: nil, bundle: nil)
        renderer.onRender = { [weak self] cgImage in
            if let self, let capture = self.precisionCapture, let document = self.editor?.document,
               (try? capture.requireCurrent(document)) == nil { self.canvas?.previewImage = nil; return }
            self?.canvas?.previewImage = cgImage
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ConvertProfileSheetController does not support NSCoder")
    }

    /// Color Settings' intent and compensation, with the adjustments kept. A
    /// 32-bit document converts without compensation, and a RAW layer keeps its
    /// camera original only at Relative Colorimetric without it, so either one
    /// opens on the core's defaults: Color Settings' would refuse every
    /// destination, or ask to rasterize the RAW layers.
    static func openingOptions(for document: RasterDocument) -> ConversionOptions {
        guard openingRefusal(document) == nil else { return .default }
        return colorSettingsOptions
    }

    private static var colorSettingsOptions: ConversionOptions {
        ConversionOptions(intent: ColorSettings.intent,
                          blackPointCompensation: ColorSettings.blackPointCompensation)
    }

    /// Why a document like this one does not open on Color Settings' values,
    /// or nil when it does.
    private static func openingRefusal(_ document: RasterDocument) -> String? {
        if document.isFloat {
            return "A 32-bit document converts in linear light without compensation, so this "
                + "sheet does not open on Color Settings' values."
        }
        guard document.retainedSourceIndices.isEmpty else {
            return "A RAW layer keeps its camera original only at Relative Colorimetric without "
                + "compensation, so this sheet does not open on Color Settings' values."
        }
        return nil
    }

    override func loadView() {
        let installed = baseDoc.isFloat
            ? InstalledProfiles.highDepthDestinations : InstalledProfiles.exportDestinations
        ColorProfileControls.fillProfiles(
            profilePopup, current: currentProfile, currentName: currentName, installed: installed)
        profilePopup.target = self
        profilePopup.action = #selector(profileChanged(_:))
        profilePopup.setAccessibilityIdentifier("convert-profile-destination")
        intentPopup.setAccessibilityIdentifier("convert-profile-intent")

        for intent in RenderingIntent.allCases {
            intentPopup.addItem(withTitle: intent.displayName)
            intentPopup.lastItem?.tag = Int(intent.code)
        }
        intentPopup.selectItem(withTag: Int(options.intent.code))
        intentPopup.font = DS.sans(13)
        intentPopup.target = self
        intentPopup.action = #selector(optionsChanged(_:))

        bpcBox.font = DS.sans(13)
        bpcBox.state = options.blackPointCompensation ? .on : .off
        if openingOptions != Self.colorSettingsOptions {
            bpcBox.toolTip = Self.openingRefusal(baseDoc)
        }
        bpcBox.target = self
        bpcBox.action = #selector(optionsChanged(_:))

        for (index, policy) in AdjustmentPolicy.allCases.enumerated() {
            adjustmentsPopup.addItem(withTitle: policy.displayName)
            adjustmentsPopup.lastItem?.tag = index
        }
        adjustmentsPopup.selectItem(withTag: 0)
        adjustmentsPopup.font = DS.sans(13)
        adjustmentsPopup.target = self
        adjustmentsPopup.action = #selector(optionsChanged(_:))

        rasterizeBox.font = DS.sans(13)
        rasterizeBox.title = AssignProfileSheetController.rasterizeTitle(
            baseDoc.retainedSourceIndices.count, then: "convert")
        rasterizeBox.target = self
        rasterizeBox.action = #selector(optionsChanged(_:))

        let grid = NSGridView(views: [
            [fieldLabel("Destination:"), profilePopup],
            [fieldLabel("Intent:"), intentPopup],
            [NSGridCell.emptyContentView, bpcBox],
            [fieldLabel("Adjustments:"), adjustmentsPopup],
            [NSGridCell.emptyContentView, rasterizeBox],
        ])
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 106
        // Without RAW layers the row is never needed. With them it stays and
        // only the box hides, so a refusal that offers it moves nothing.
        grid.cell(for: rasterizeBox)?.row?.isHidden = baseDoc.retainedSourceIndices.isEmpty

        let names = WorkingSpace.allCases.map(\.displayName) + [currentName] + installed.map(\.name)
        // The destinations with no matrix/TRC model: exactly where the core's
        // `evaluates_in` refuses a calibrated layer.
        let lutNames = installed.filter { $0.description.model != "matrix" }.map(\.name)
        policyNote.isHidden = adjustmentNames.isEmpty
        policyNote.maximumNumberOfLines = Self.policyNoteLines
        policyNote.cell?.truncatesLastVisibleLine = true
        NSLayoutConstraint.activate([
            note.heightAnchor.constraint(greaterThanOrEqualToConstant:
                ColorProfileControls.noteHeight(possibleNotes(names, lutNames: lutNames))),
            policyNote.heightAnchor.constraint(
                greaterThanOrEqualToConstant: longestPolicyNoteHeight),
        ])

        let content = NSStackView(views: [grid, note, policyNote])
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 12

        let cancelButton = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        refreshPreflight()
        syncControls()
        view = makeSheetView(
            title: "Convert to profile",
            hint: "Convert transforms every layer's pixels into another space, so each layer "
                + "keeps its appearance while its numbers change. Layer masks, alpha channels "
                + "and layer descriptions are coverage, not colour, and are left exactly as "
                + "they are.",
            content: content,
            buttonRow: makeButtonRow(
                cancel: cancelButton, apply: applyButton,
                leading: [sheetFootnote("one undo step")]))
    }

    // MARK: - State

    /// False when the document's profile cannot be converted from, when the
    /// selected profile cannot be converted into, when the core refuses the
    /// settings, and when the conversion would change nothing — cases the note
    /// tells apart.
    private var canApply: Bool {
        sourceIsConvertible && choiceIsDestination && preflightRefusal == nil && !changesNothing
    }

    /// Whether this request leaves the document as it is, which is the core's
    /// answer at every depth. The document's own profile bytes are no change at
    /// any options. Other bytes for the same space:
    /// - 8 bits: nothing, except that absolute intent or compensation answers a
    ///   retagged copy. One the user did not ask for (the options the sheet
    ///   opened on) is not worth an undo step.
    /// - 16 bits and Indexed: the same retagged copy, and one at exactly the
    ///   core's defaults, which retag there; any other options change nothing.
    /// - 32 bits: a conversion, and the preflight refuses the rest.
    private var changesNothing: Bool {
        guard choiceIsCurrentSpace else { return false }
        if choice.data == currentProfile { return true }
        let retags = options.intent == .absolute || options.blackPointCompensation
        if baseDoc.isFloat { return false }
        if baseDoc.isHighDepth { return !retags && !options.isDefault }
        return !retags || options == openingOptions
    }

    /// Whether the selection can be converted INTO (`canConvert(into:)`): at
    /// 32 bits a matrix/TRC model, so a LUT picked through "Load from file…"
    /// refuses here rather than in the core.
    private var choiceIsDestination: Bool { baseDoc.canConvert(into: choiceKind) }

    /// The line under the popup. It carries the refusals in full, because it
    /// is the one label in the card that grows to fit a sentence and the one
    /// place a user can find out why Apply is grey.
    private var noteText: String {
        guard sourceIsConvertible else { return sourceNote }
        guard choiceIsDestination else { return destinationNote(choice.name) }
        if let preflightRefusal {
            return sourceRefusal == nil ? preflightRefusal : rasterizeNote(preflightRefusal)
        }
        if changesNothing {
            return unchangedNote(choice.name, own: choice.data == currentProfile)
        }
        return conversionNote(choice.name)
    }

    /// Every note this document's sheet can show for the profiles `names`
    /// lists: what its height is reserved for. `lutNames`, the listed
    /// profiles with no matrix/TRC model, add the core's refusal of each
    /// calibrated layer, with and without the bake it offers, which the core
    /// finds only by rendering, so it is written here rather than asked for.
    private func possibleNotes(_ names: [String], lutNames: [String]) -> [String] {
        guard sourceIsConvertible else { return [sourceNote] }
        let calibrated = calibratedNames.flatMap { layer in
            lutNames.flatMap { profile in
                [true, false].map {
                    Self.calibratedNote(layer: layer, profile: profile, offerBake: $0)
                }
            }
        }
        return names.flatMap {
            [destinationNote($0), unchangedNote($0, own: false), conversionNote($0)]
        } + optionRefusals + calibrated
            + [unchangedNote(currentName, own: true), Self.preflightCancelled]
    }

    /// The core's refusals of the options this document's depth or RAW layers
    /// cannot take, in its own words. Cheap: none of them moves a pixel.
    private var optionRefusals: [String] {
        guard let other = WorkingSpace.allCases.map(\.profileData).first(where: { $0 != currentProfile })
        else { return [] }
        func refusal(_ options: ConversionOptions) -> String? {
            do {
                _ = try baseDoc.conversionPreflight(other, options: options)
                return nil
            } catch { return error.localizedDescription }
        }
        if baseDoc.isFloat {
            return [ConversionOptions(intent: .absolute), ConversionOptions(blackPointCompensation: true),
                    ConversionOptions(adjustments: .preserveAppearance)].compactMap(refusal)
        }
        guard !baseDoc.retainedSourceIndices.isEmpty else { return [] }
        return [ConversionOptions(blackPointCompensation: true)].compactMap(refusal).map(rasterizeNote)
    }

    /// The report of a conversion that bakes every adjustment layer, the
    /// longest there is, up to `policyNoteLines`.
    private var longestPolicyNoteHeight: CGFloat {
        let baked = ConversionReport(adjustments: adjustmentNames.enumerated().map {
            AdjustmentOutcome(index: $0.offset, name: $0.element, op: "", action: "baked", reason: "")
        })
        let lines = Array(repeating: "1", count: Self.policyNoteLines).joined(separator: "\n")
        return min(ColorProfileControls.noteHeight([baked.notice]), ColorProfileControls.noteHeight([lines]))
    }

    private var sourceNote: String {
        "Doctored cannot convert from “\(currentName)” — it carries neither a "
            + "matrix/TRC model nor a colour table this build can read. Assign Profile can "
            + "still relabel the document."
    }

    private func destinationNote(_ name: String) -> String {
        // A float document cannot be relabelled with a LUT profile
        // either, so this is the core's `float_model_sentence`, which
        // points at no Assign.
        if baseDoc.isFloat {
            return "Doctored cannot convert a 32-bit float document into “\(name)” — it "
                + "has no matrix/TRC model, and a float document's linear values are defined "
                + "by its profile's primaries. Choose a matrix/TRC RGB profile."
        }
        return "Doctored cannot convert into “\(name)” — it carries neither a "
            + "matrix/TRC model nor a colour table this build can read. Assign Profile "
            + "can still relabel the document."
    }

    /// The core's own sentence, verbatim, then the choice below it.
    private func rasterizeNote(_ refusal: String) -> String {
        refusal.prefix(1).uppercased() + refusal.dropFirst()
            + ". Rasterizing keeps each RAW layer's current pixels and drops its camera "
            + "original, which is why it is a separate choice."
    }

    /// The core's refusal for a calibrated (`document_v2`) Exposure or White Balance layer named
    /// `layer` carried into `profile`, which has no matrix/TRC model: the host copy of
    /// `calibrated_sentence(layer, profile, "convert to", offer_bake)` in
    /// `core/src/doc_color_destination.rs`, whose wording `core/tests/precision_lut_conversion.rs`
    /// pins. The core finds it only by rendering a projection, so the note's height is reserved
    /// from this copy.
    static func calibratedNote(layer: String, profile: String, offerBake: Bool) -> String {
        "\"\(layer)\" uses calibrated Exposure/White Balance (document_v2), which only a "
            + "matrix/TRC profile can evaluate, and \"\(profile)\" is not one. Merge it down or "
            + "delete it, or convert to a matrix/TRC profile."
            + (offerBake ? " Or choose preserve appearance to bake it." : "")
    }

    /// Two spellings of one refusal: the same profile, and a different profile
    /// for the same space. Naming both sides in the second case is the whole
    /// point — the two names are often identical, and a user who picked a
    /// profile off disk deserves to be told that it lands where the document
    /// already is.
    private func unchangedNote(_ name: String, own: Bool) -> String {
        own ? "This document is already in “\(currentName)”, so there is nothing to convert."
            : "“\(name)” and “\(currentName)” already describe the same colour "
                + "space, so there is nothing to convert."
    }

    private func conversionNote(_ name: String) -> String {
        if baseDoc.isFloat {
            return "Converts every layer's linear values between the two profiles' primaries with "
                + "no clamp, so a colour outside the destination gamut keeps a negative component. "
                + "Live adjustment parameters stay unchanged, so their evaluated appearance may "
                + "change. The preview shows that result."
        }
        if baseDoc.isHighDepth {
            return "Converts stored 16-bit RGB through the document profiles and preserves alpha. Destination gamut may clip. "
                + "Live adjustment parameters stay unchanged, so their evaluated appearance may change. The preview shows that result."
        }
        // What "the picture looks the same" is actually worth is a property
        // of THIS stack, not of the conversion: blend math, an adjustment's
        // parameters and a Blend If threshold are evaluated on the numbers
        // being changed, so a layered composite genuinely moves. The sheet
        // says which case the document is in rather than promising the
        // pleasant one — the live preview behind it is showing the truth
        // either way.
        return "Every layer's pixels move from “\(currentName)” to “\(name)”. "
            + appearanceSentence
            + " Layer-style and text colours are authored in sRGB and convert where they are "
            + "used rather than here, so their own colours are unaffected."
    }

    /// Re-asks the CORE what this selection would do, and is the only
    /// authority on the refusal, so it runs on every change of the
    /// destination, the intent, BPC or the policy. Usually cheap (no pixels
    /// move); a preserve-appearance check that can bake renders per
    /// adjustment layer at 8 and 16 bits, so `ProfileConversionWork.preflight`
    /// runs that one as a cancellable worker wait while this sheet stays up;
    /// a cancel leaves Apply disabled until a setting changes.
    private func refreshPreflight() {
        preflightRefusal = nil
        sourceRefusal = nil
        report = ConversionReport()
        options.rasterizeSources = false
        guard sourceIsConvertible, choiceIsDestination else { return }
        do {
            report = try ProfileConversionWork.preflight(
                baseDoc, profile: choice.data, options: options,
                title: "Checking Profile Conversion")
        } catch is JobCancelled {
            preflightRefusal = Self.preflightCancelled
        } catch {
            let refusal = error.localizedDescription
            // When the same request passes once it may rasterize the
            // bound layers, they are all that stands in the way, and the
            // checkbox offers exactly that.
            var consenting = options
            consenting.rasterizeSources = true
            guard !baseDoc.retainedSourceIndices.isEmpty,
                  let allowed = try? ProfileConversionWork.preflight(
                      baseDoc, profile: choice.data, options: consenting,
                      title: "Checking Profile Conversion")
            else {
                preflightRefusal = refusal
                return
            }
            sourceRefusal = refusal
            if rasterizeBox.state == .on {
                options = consenting
                report = allowed
            } else {
                preflightRefusal = refusal
            }
        }
    }

    private func syncControls() {
        rasterizeBox.isHidden = sourceRefusal == nil
        note.stringValue = noteText
        policyNote.stringValue = preflightRefusal == nil ? report.notice : ""
        policyNote.toolTip = policyNote.stringValue.isEmpty ? nil : policyNote.stringValue
        applyButton.isEnabled = canApply
    }

    // MARK: - Preview

    /// The document as the conversion would leave it, tagged with the
    /// DESTINATION profile so the canvas draws it through the space its new
    /// numbers belong to — which is the whole point: a correct conversion
    /// looks unchanged, and only the clipped colours move.
    ///
    /// A nil result clears the preview and puts the real document back on
    /// screen, which is the honest picture of "this would change nothing".
    private func requestPreview() {
        if let precisionCapture {
            do {
                try precisionCapture.requestProfilePreview(
                    renderer, profile: choice.data, options: options)
            } catch { canvas?.previewImage = nil }
            return
        }
        guard canApply else {
            // Cleared THROUGH the renderer, not by assigning the canvas
            // directly: a render already in flight still delivers its
            // result, and only a request queued behind it is guaranteed to
            // land last.
            renderer.request { nil }
            return
        }
        let bytes = choice.data
        let source = baseDoc
        let options = self.options
        if retainedState != nil {
            do {
                let scratch = try ProfileConversionWork.scratch(source, profile: bytes, options: options)
                let reservation = try SelectionWorkBudget.reservePreview(
                    bytes: scratch + source.projectionScratchEstimate(), outputBytes: 0)
                renderer.cancelCompute?()
                renderer.cancelCompute = { reservation.control.cancel() }
                // The conversion's own plan and the display preparation each
                // charge this lease, so the worker leaves it out of
                // `otherRetained`.
                renderer.request { reservation.runAsOwnLease { token in
                    do {
                        guard token.setScratchLimit(scratch) else { return nil }
                        let result = try source.convertingToProfile(
                            bytes, options: options, control: token)?.document
                        guard let converted = result, !token.isCancelled else { return nil }
                        let preview = PreparedDocumentEdit(converted).preview
                        return token.isCancelled ? nil : preview
                    } catch { return nil }
                } }
            } catch { canvas?.previewImage = nil }
            return
        }
        renderer.request {
            guard let converted = try? source.convertingToProfile(bytes, options: options)
            else { return nil }
            return converted.document.flattened()?
                .makeCGImage(in: ColorProfile.space(for: bytes))
        }
    }

    // MARK: - Actions

    @objc private func profileChanged(_ sender: Any?) {
        ColorProfileControls.resolveSelection(
            profilePopup, presenter: self, previous: choice
        ) { [weak self] picked in
            guard let self = self else { return }
            self.choice = picked
            self.choiceKind = picked.kind
            self.choiceIsCurrentSpace = ColorProfileControls.describesCurrentSpace(
                picked.data, current: self.currentProfile)
            self.refreshPreflight()
            self.syncControls()
            self.requestPreview()
        }
    }

    /// The intent, BPC, policy and rasterize controls share one action: each
    /// one changes what the conversion would do, so each one re-asks the
    /// preflight (which sets `options.rasterizeSources` from the checkbox).
    @objc private func optionsChanged(_ sender: Any?) {
        options.intent = RenderingIntent.allCases
            .first { Int($0.code) == intentPopup.selectedTag() } ?? .relative
        options.blackPointCompensation = bpcBox.state == .on
        let policies = AdjustmentPolicy.allCases
        options.adjustments = policies.indices.contains(adjustmentsPopup.selectedTag())
            ? policies[adjustmentsPopup.selectedTag()] : .keep
        refreshPreflight()
        syncControls()
        requestPreview()
    }

    @objc private func applyClicked(_ sender: Any?) {
        if let retainedState, let document = editor?.document,
           document.revision != capturedRevision || !document.isCurrentEditingState(retainedState) {
            document.presentError(DoctoredCoreError(message: "The document changed after this profile preview was opened. Reopen Convert to Profile."))
            return
        }
        guard canApply else {
            NSSound.beep()
            return
        }
        let choice = self.choice
        let options = self.options
        renderer.cancel()
        // The preview stays up until the publication replaces it (`AdjustmentSheet`'s rule).
        let docBeforeApply = editor?.document?.doc
        defer { if editor?.document?.doc === docBeforeApply { canvas?.previewImage = nil } }
        dismiss(self)
        if let precisionCapture, let document = editor?.document {
            do {
                let landed = try precisionCapture.commitProfile(
                    choice, convert: true, options: options, to: document)
                if landed.bakes { editor?.presentConversionNotice(landed, document: document) }
            } catch is JobCancelled {
                return
            } catch { document.presentError(error) }
            return
        }
        // The commit lives in the editor's extension, not here: the sheet
        // chooses, `commitProfileConversion` re-runs the conversion on the
        // document's current handle as one undo step.
        editor?.commitProfileConversion(choice, options: options)
    }

    @objc private func cancelClicked(_ sender: Any?) {
        renderer.cancel()
        canvas?.previewImage = nil
        dismiss(self)
    }
}
