import AppKit

/// Scalar previews evaluate the same native candidate as Apply and explicitly
/// reduce only its grayscale display. The source owner/target/selection are
/// captured when the existing adjustment sheet opens. Previews run on
/// `StagedPreview`'s exact stage under its rules, as `PrecisionAdjustmentSession`'s
/// do: an exact in flight lands as an interim while a drag lasts, and the next
/// one is planned and reserved once it has returned.
final class PrecisionScalarAdjustmentSession {
    private weak var document: ImageDocument?
    private weak var canvas: ImageCanvasView?
    private let capture: PrecisionEditorCapture
    private let previewBase: ChannelBase
    private let renderer = StagedPreview()
    private var control: RasterJobControl?
    private var generation: UInt64 = 0
    private let result = ScalarPreviewResult()
    let status: NSTextField

    init(document: ImageDocument, canvas: ImageCanvasView, capture: PrecisionEditorCapture, status: NSTextField) {
        self.document = document; self.canvas = canvas; self.capture = capture; self.status = status
        previewBase = canvas.channelDisplay?.baseKind ?? .composite
        renderer.onRender = { [weak self] image in
            guard let self, let document = self.document else { return }
            let delivered = self.result.read()
            guard delivered.0 == self.generation else { return }
            do {
                try self.capture.requireCurrent(document)
                self.canvas?.previewImage = image
                self.status.stringValue = delivered.1 ?? ""
            } catch { self.canvas?.previewImage = nil; self.status.stringValue = error.localizedDescription }
        }
        // An older request's render, shown while a newer one is computed; it sets no status.
        renderer.onProxy = { [weak self] image in
            guard let self, let document = self.document,
                  (try? self.capture.requireCurrent(document)) != nil else { return }
            self.canvas?.previewImage = image
        }
    }

    func request(filter: String, params: [String: Any]) {
        guard let document else { return }
        generation &+= 1; let generation = generation
        // Superseded even if this request is refused, so nothing older lands over the refusal.
        renderer.supersede()
        do {
            try capture.requireCurrent(document)
        } catch { canvas?.previewImage = nil; status.stringValue = error.localizedDescription; return }
        renderer.request(proxy: nil) { [weak self] in
            self?.exactWork(filter: filter, params: params, generation: generation)
        }
    }

    /// The exact stage, planned and reserved on main once no older exact is in flight; a
    /// refusal clears the preview and shows why.
    private func exactWork(filter: String, params: [String: Any], generation: UInt64) -> (() -> CGImage?)? {
        guard let document, self.generation == generation else { return nil }
        do {
            try capture.requireCurrent(document)
            let edit = try PrecisionScalarOperations.filter(capture, filter: filter, params: params)
            let reservedBytes = edit.scratchEstimate + UInt64(capture.facade.width * capture.facade.height) * 24
            let reservation = try SelectionWorkBudget.reservePreview(bytes: reservedBytes, outputBytes: 0)
            control = reservation.control
            let previewControl = reservation.control
            renderer.cancelCompute = { previewControl.cancel() }
            let captured = capture, result = result, base = previewBase
            return { reservation.run { token in
                do {
                    let source = try edit.compute(control: token, ownReservation: reservedBytes) ?? captured.source
                    guard !token.isCancelled else { return nil }
                    let doc = try RasterDocument(precision: source)
                    let image = try PrecisionScalarOperations.preview(doc, base: base, layer: captured.layer, ownReservation: reservedBytes)
                    result.set(generation, nil)
                    return token.isCancelled ? nil : image
                } catch { result.set(generation, error.localizedDescription); return nil }
            } }
        } catch { canvas?.previewImage = nil; status.stringValue = error.localizedDescription; return nil }
    }

    /// `name` and `onLateBusy`: as in
    /// `PrecisionAdjustmentSession.commit(filter:params:name:onLateBusy:)`; without a name the
    /// step is the filter's menu title (`FilterMenuTitles.historyName`).
    func commit(
        filter: String, params: [String: Any], name: String? = nil,
        onLateBusy: (() -> Void)? = nil
    ) {
        stop()
        guard let document else { return }
        do {
            try capture.requireCurrent(document)
            if capture.target.isPlane, !document.confirmRasterize(layer: capture.layer) { return }
            try capture.requireCurrent(document)
            BackgroundWork.waitForAnonymousOccupant()
            let edit = try PrecisionScalarOperations.filter(capture, filter: filter, params: params)
            var steps = SelectedAdjustment.record(filter: filter, params: params)
            for i in steps.indices { steps[i].arguments["target"] = capture.target.agentName(in: capture.facade) }
            let name = name ?? FilterMenuTitles.historyName(for: filter)
            _ = try capture.publish(edit.run(title: name), to: document, name: name, record: steps)
        } catch {
            if let onLateBusy, BackgroundWork.isBusyRefusal(error) {
                NSSound.beep()
                onLateBusy()
            } else { document.presentError(error) }
        }
    }

    /// Stops the preview without clearing it, so a commit keeps it up until the publication
    /// replaces it. `PrecisionAdjustmentSession.stop()` calls it first.
    func stop() {
        generation &+= 1; control?.cancel(); renderer.cancel()
    }

    func cancel() {
        stop(); canvas?.previewImage = nil
    }
}

private final class ScalarPreviewResult {
    private let lock = NSLock()
    private var value: (UInt64, String?) = (0, nil)
    func set(_ generation: UInt64, _ error: String?) { lock.lock(); value = (generation, error); lock.unlock() }
    func read() -> (UInt64, String?) { lock.lock(); defer { lock.unlock() }; return value }
}

extension PrecisionScalarOperations {
    static func preview(_ doc: RasterDocument, base: ChannelBase, layer: Int, ownReservation: UInt64 = 0) throws -> CGImage? {
        let plane: PrecisionScalarBuffer
        switch base {
        case .channel(let index): plane = try read(doc, target: "channel", index: index, ownReservation: ownReservation)
        case .layerMask: plane = try read(doc, target: "mask", index: layer, canvas: true, ownReservation: ownReservation)
        case .plane(let component): plane = try sourcePlane(doc, plane: component, scope: .composite, ownReservation: ownReservation)
        case .composite: return PreparedDocumentEdit(doc).preview
        // #1: one CMYK ink plane previews as the Channels panel shows it (the composite's plate
        // on paper, ink dark), so an edit of that plate shows on the canvas.
        case .ink(let plate):
            return doc.planeImage(for: .ink(plate), composite: nil, activeLayer: layer, maxSide: 0)?
                .makeCGImage(in: ColorProfile.sRGB)
        case .nothing: return nil
        }
        return display(plane)?.makeCGImage(in: ColorProfile.sRGB)
    }
}
