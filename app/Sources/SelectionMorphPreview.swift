import AppKit

// Feather… and Select ▸ Modify ▸ Expand…, Contract…, Border… and Smooth… show their result on the
// canvas while their sheet is open. The byte sheets (`FeatherSheetController`,
// `SelectionMorphSheetController`) and the native sheet (`NativeSelectionMorphSheetController`)
// share this preview. Its rules:
// - Display only. The preview never writes the document: it shows a result through
//   `ImageCanvasView.setSelection` (reserved for live previews and display) and puts the
//   document's selection back through `displaySelectionHistory`. Agents read
//   `document.canvasSelection`, so they never see a preview, and the sheet blocks the editor's
//   menus and canvas. View-only, so no MCP mirror (`modify_selection` is the command's).
// - Every value is computed from the selection captured when the sheet opened, so a preview never
//   compounds an earlier one. A capture gone stale (`SelectionCapture.isCurrent`) shows the
//   document's selection instead.
// - Off the main thread only on `PreviewRenderer`'s queue, inside a `SelectionWorkBudget` preview
//   reservation made on main. The request closure is the reservation's only holder, so the
//   reservation leaves the registry as the closure exits; the worker builds the `CanvasSelection`
//   and hands it to main through a locked box that never holds the reservation.
// - Apply recomputes from the capture with the command's own kernel (it never reuses a preview
//   result) and commits one History step through `ImageDocument.setCanvasSelection`. A native
//   Apply first waits (up to 5 s) for its own cancelled preview's reservations to leave, so they do
//   not count against its admission (`SelectionWorkBudget.swift`'s commit rule); on timeout the
//   admission decides.

/// The canvas preview of a Feather or Select ▸ Modify sheet, and its Apply.
final class SelectionMorphPreview {
    enum Kernel {
        /// A byte sheet's transform. Pure: the preview runs it on `PreviewRenderer`'s queue.
        case bytes((CanvasSelection, Double) -> CanvasSelection?)
        /// The native operation `CanvasSelection.nativeModified` runs: "feather", "grow",
        /// "shrink", "border" or "smooth".
        case native(String)
    }

    /// Apply's input and staleness check.
    let capture: SelectionCapture
    /// The captured selection (`capture.selection.selection`), never nil.
    let selection: CanvasSelection
    private let kernel: Kernel
    private weak var canvas: ImageCanvasView?
    private weak var document: ImageDocument?
    /// The native kernel's input, read from the capture once.
    private let samples: [UInt16]
    private let renderer = PreviewRenderer()
    private let delivery = Delivery()
    private var serial = 0
    /// The newest request whose result is on the canvas, or that showed the document's selection.
    private var shown = 0
    /// Every `SelectionWorkBudget` reservation this preview made, pruned to those still registered.
    private var reservationIDs: Set<UUID> = []

    /// Throws "Make a selection first." without a captured selection; refuses a byte kernel over a
    /// high-depth document or native coverage, which the native sheet takes.
    init(canvas: ImageCanvasView, document: ImageDocument, capture: SelectionCapture,
         kernel: Kernel) throws {
        guard let selection = capture.selection.selection else {
            throw DoctoredCoreError(message: "Make a selection first.")
        }
        if case .bytes = kernel, capture.doc.isHighDepth || selection.hasNativeCoverage {
            throw DoctoredCoreError(message: "This selection keeps native coverage, so the byte sheet cannot preview it.")
        }
        self.canvas = canvas
        self.document = document
        self.capture = capture
        self.selection = selection
        self.kernel = kernel
        if case .native = kernel { samples = selection.maskSamples16() } else { samples = [] }
    }

    /// The preview for `sheet`, which has just appeared over its editor. Reports why it cannot
    /// run (no editor or canvas: a beep), dismisses the sheet and answers nil.
    static func open(for sheet: NSViewController, canvas: ImageCanvasView?,
                     kernel: Kernel) -> SelectionMorphPreview? {
        guard let canvas, let document = (sheet.presentingViewController as? EditorViewController)?.document else {
            NSSound.beep()
            sheet.dismiss(nil)
            return nil
        }
        do {
            let capture = try SelectionCapture(document: document, needsSource: false)
            return try SelectionMorphPreview(canvas: canvas, document: document, capture: capture, kernel: kernel)
        } catch {
            document.presentError(error)
            sheet.dismiss(nil)
            return nil
        }
    }

    /// Shows `amount`'s result on the canvas once it is computed; nil shows the document's
    /// selection, as do a stale capture and a request that cannot be planned or reserved.
    func request(_ amount: Double?) {
        serial += 1
        let version = serial
        renderer.cancelCompute?()
        renderer.cancelCompute = nil
        renderer.onRender = { [weak self] _ in self?.deliver() }
        guard let amount, let document, capture.isCurrent(in: document) else {
            showDocument()
            return
        }
        let width = selection.canvasWidth, height = selection.canvasHeight
        let pixels = UInt64(width) * UInt64(height)
        let delivery = delivery
        do {
            switch kernel {
            case .bytes(let transform):
                // The larger of `SelectionCapture.commit`'s two stage figures: the stages run one
                // after the other.
                let reservation = try SelectionWorkBudget.reservePreview(
                    bytes: pixels * 12 + CanvasSelection.contourWorkingBytes, outputBytes: pixels)
                track(reservation)
                let token = reservation.control
                renderer.cancelCompute = { token.cancel() }
                let selection = selection
                // The transform takes no token: a cancel stops only a request that has not begun.
                renderer.request { reservation.run { token in
                    delivery.put(version, token.isCancelled ? .failed : .selection(transform(selection, amount)))
                    return nil
                } }
            case .native(let operation):
                let work = try NativeSelectionWork(width: width, height: height,
                    operation: ["kind": operation, "radius": amount], input: samples)
                // Select and Mask's native figure: the plan's scratch, the output and its display
                // derivatives, and the contour.
                let total = work.scratchEstimate + pixels * 7 + CanvasSelection.contourWorkingBytes
                let reservation = try SelectionWorkBudget.reservePreview(bytes: total, outputBytes: pixels * 2)
                track(reservation)
                let token = reservation.control
                renderer.cancelCompute = { token.cancel() }
                renderer.request { reservation.run { token in
                    guard let samples = try? work.compute(control: token, ownReservation: total),
                          !token.isCancelled else {
                        delivery.put(version, .failed)
                        return nil
                    }
                    delivery.put(version, .selection(CanvasSelection(shape: .mask16(samples),
                        canvasWidth: width, canvasHeight: height)))
                    return nil
                } }
            }
        } catch {
            showDocument()
        }
    }

    /// Cancels the renderer; the canvas stays as it is.
    func stop() {
        renderer.cancel()
    }

    /// Cancels the renderer and shows the document's selection (Cancel, and every Apply's end).
    func end() {
        stop()
        restore()
    }

    /// Apply: `amount`'s result recomputed from the capture and committed as one History step.
    /// Throws when the image or selection changed since the sheet opened, or the native work is
    /// refused; the canvas shows the document's selection either way.
    func commit(_ amount: Double, actionName: String, record: [ActionStep]) throws {
        defer { end() }
        stop()
        guard let document else { throw DoctoredCoreError(message: "The document is no longer open.") }
        try capture.requireCurrent(in: document)
        let result: CanvasSelection?
        switch kernel {
        case .bytes(let transform):
            result = transform(selection, amount)
        case .native(let operation):
            _ = SelectionWorkBudget.awaitRelease(reservationIDs, timeout: 5)
            reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
            result = try selection.nativeModified(operation, radius: amount)
            try capture.requireCurrent(in: document)
        }
        document.setCanvasSelection(result, actionName: actionName, record: record)
    }

    private func track(_ reservation: SelectionWorkBudget.Reservation) {
        reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
        reservationIDs.insert(reservation.id)
    }

    private func showDocument() {
        renderer.dropPending()
        shown = serial
        restore()
    }

    /// Main: a delivery older than the canvas's is dropped; a failure shows the document's
    /// selection only when it is the newest request's.
    private func deliver() {
        guard let taken = delivery.take(), taken.serial > shown else { return }
        switch taken.outcome {
        case .failed:
            if taken.serial == serial { restore() }
        case .selection(let result):
            guard let document, capture.isCurrent(in: document) else {
                restore()
                return
            }
            shown = taken.serial
            canvas?.setSelection(result)
        }
    }

    private func restore() {
        guard let canvas, let document else { return }
        canvas.displaySelectionHistory(document.selectionHistory)
    }
}

/// The worker's result, tagged with its request. Locked: put on the preview queue, taken on main.
private final class Delivery {
    enum Outcome {
        /// nil deselects, as Apply would.
        case selection(CanvasSelection?)
        case failed
    }

    private let lock = NSLock()
    private var value: (serial: Int, outcome: Outcome)?

    func put(_ serial: Int, _ outcome: Outcome) {
        lock.lock()
        value = (serial, outcome)
        lock.unlock()
    }

    func take() -> (serial: Int, outcome: Outcome)? {
        lock.lock()
        defer { lock.unlock() }
        let taken = value
        value = nil
        return taken
    }
}
