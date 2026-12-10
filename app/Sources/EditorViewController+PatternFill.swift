import AppKit

/// Edit ▸ Fill… with Pattern contents at 8 bits: `applyFill` branches here once the layer's
/// refusals pass. The tile (`FillSettings.pattern`, resolved when the sheet applied) sits on the
/// canvas grid at 100 %, unturned, read per pixel by the core in place of one colour
/// (`dr_doc_fill_selection_pattern`), as one "Fill" undo step recorded as `fill_selection` with
/// the resolved `pattern`: `fillWork`'s work through the one selection-paint commit,
/// `commitSelectionPaint`. A mask, colour plane or alpha channel refuses by name: it holds one
/// gray per pixel. The 16 and 32-bit and colour-mode commit is
/// `EditorViewController+PrecisionFillStroke.swift`'s; the MCP twin is `fill_selection`'s
/// `pattern` (AgentServer+FillStroke.swift).
extension EditorViewController {
    func applyPatternFill(
        _ settings: FillSettings, capture: OperationCapture, document: ImageDocument, note: String
    ) {
        guard !capture.target.isCoverage else {
            showFillAlert(FillSettings.patternCoverageRefusal)
            return
        }
        guard let pattern = settings.pattern, let work = fillWork(settings, capture: capture) else {
            NSSound.beep()
            return
        }
        let record: [ActionStep] = .fillSelection(
            pattern: pattern, blendMode: settings.mode, opacity: work.opacity * 100,
            preserveTransparency: work.preserve,
            target: capture.target.layerEditAgentName(in: capture.doc), note: note)
        // A fill reaching past a trimmed layer grows it, as a colour fill does
        // (never for Clear, which only takes alpha away).
        let base: RasterDocument
        do {
            base = try work.destination()
        } catch {
            document.presentError(error)
            NSSound.beep()
            return
        }
        commitSelectionPaint(
            work, base: base, document: document, actionName: "Fill", record: record,
            noOp: FillSettings.transparentNoOp)
    }
}
