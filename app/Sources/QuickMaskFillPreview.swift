import AppKit

// Edit ▸ Fill… in Quick Mask previews its Apply on the rubylith: the Quick Mask coverage the sheet
// opened over, filled with the colour's gray through the chosen mode at the chosen opacity, drawn
// in place of the stored coverage (`ImageCanvasView.quickMaskPreviewCoverage`). It is Apply's own
// fill: the settings resolve through `quickMaskFill` (EditorViewController+FillStroke.swift), the
// depth follows `QuickMaskFill.fillsNatively`, and the work is `QuickMaskFill`'s byte or native
// piece, run on a `PreviewRenderer` inside a `SelectionWorkBudget` preview reservation made on
// main (SelectionMorphPreview's pattern); a native result is shown through the canvas's own byte
// adapter (`CanvasSelection.maskBytes()`). Settings Apply would refuse show the stored coverage,
// silently: Apply names the refusal. The preview never writes the document, its selection or
// History; Cancel puts the stored coverage back, and Apply commits as it always has.
//
// Every `show`, `apply` and `cancel` bumps a serial, and a landing is accepted on main only at the
// current serial while the selection history is still the one the sheet opened over, so nothing
// requested before an Apply, a Cancel or a cleared request lands after it; after Apply or Cancel
// a `show` (the dismissal's end of editing sends one) requests nothing.

/// The rubylith preview of one Edit ▸ Fill… sheet opened in Quick Mask.
final class QuickMaskFillPreview {
    private weak var editor: EditorViewController?
    /// The Quick Mask state the sheet opened over; a landing shows only while it is the document's.
    private let expected: SelectionHistoryState
    private let width: Int
    private let height: Int
    private let space: NSColorSpace
    /// Apply's depth rule for the captured coverage.
    private let native: Bool
    /// The captured coverage, read once: bytes, or u16 samples when `native`.
    private let bytes: [UInt8]?
    private let samples: [UInt16]?
    private let renderer = PreviewRenderer()
    private let delivery = QuickMaskFillDelivery()
    private var serial = 0
    /// Set by Apply and Cancel: the sheet's dismissal ends its Opacity field's editing, which
    /// sends one more `show`, and a finished preview requests nothing.
    private var finished = false
    /// Every `SelectionWorkBudget` reservation this preview made, pruned to those still registered.
    private var reservationIDs = Set<UUID>()

    init(editor: EditorViewController, expected: SelectionHistoryState) {
        self.editor = editor
        self.expected = expected
        let doc = editor.document?.doc
        width = doc?.width ?? 0
        height = doc?.height ?? 0
        space = editor.document?.nsColorSpace ?? .sRGB
        native = doc.map { QuickMaskFill.fillsNatively(expected.selection, in: $0) } ?? false
        bytes = native ? nil : expected.selection?.maskBytes()
        samples = native ? expected.selection?.maskSamples16() : nil
    }

    /// Main: previews `settings` (the sheet's controls now); nil, a refused setting or a Quick
    /// Mask that changed shows the stored coverage.
    func show(_ settings: FillSettings?) {
        assert(Thread.isMainThread)
        guard !finished else { return }
        serial += 1
        let version = serial
        renderer.cancelCompute?()
        renderer.cancelCompute = nil
        guard let editor, let document = editor.document, document.quickMaskActive,
              document.selectionHistory == expected, width > 0, height > 0, let settings,
              case let .success(resolved)? = editor.quickMaskFill(settings)
        else {
            clear()
            return
        }
        renderer.onRender = { [weak self] _ in self?.deliver() }
        do {
            if native {
                try requestNative(resolved.fill, version: version)
            } else {
                try requestBytes(resolved.fill, version: version)
            }
        } catch {
            clear()
        }
    }

    /// Main: Apply. Nothing in flight lands; the preview's reservations leave (up to 5 s) before
    /// `commit` admits, and the stored coverage shows again.
    func apply(_ commit: () -> Void) {
        finished = true
        serial += 1
        renderer.cancel()
        _ = SelectionWorkBudget.awaitRelease(reservationIDs, timeout: 5)
        reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
        commit()
        editor?.canvas.quickMaskPreviewCoverage = nil
    }

    /// Main: Cancel. Nothing in flight lands, and the stored coverage shows again.
    func cancel() {
        finished = true
        serial += 1
        renderer.cancel()
        editor?.canvas.quickMaskPreviewCoverage = nil
    }

    private func clear() {
        serial += 1
        renderer.dropPending()
        editor?.canvas.quickMaskPreviewCoverage = nil
    }

    /// The byte fill: the colour's gray resolved on main, `applying(gray:…)` on the worker.
    private func requestBytes(_ fill: QuickMaskFill, version: Int) throws {
        let (coverage, width, height, delivery) = (self.bytes, self.width, self.height, self.delivery)
        let gray = try fill.byteGray(in: space)
        let pixels = UInt64(width) * UInt64(height)
        // The coverage, its gray RGBA scratch, the filled scratch and its luma plane.
        let reservation = try SelectionWorkBudget.reservePreview(bytes: pixels * 14, outputBytes: pixels)
        track(reservation)
        let token = reservation.control
        renderer.cancelCompute = { token.cancel() }
        // The fill takes no token: a cancel stops only a request that has not begun.
        renderer.request {
            reservation.run { token in
                guard !token.isCancelled,
                      let result = try? fill.applying(gray: gray, to: coverage, width: width,
                                                      height: height),
                      !token.isCancelled
                else { return nil }
                delivery.put(version, result)
                return nil
            }
        }
    }

    /// The native fill: planned on main (`nativeWork`; nil changes nothing, so the stored
    /// coverage shows), computed on the worker under the reservation's token, shown as bytes.
    private func requestNative(_ fill: QuickMaskFill, version: Int) throws {
        let (width, height, delivery) = (self.width, self.height, self.delivery)
        guard let work = try fill.nativeWork(to: samples, width: width, height: height, space: space)
        else {
            clear()
            return
        }
        let pixels = UInt64(width) * UInt64(height)
        // SelectionMorphPreview's native figure: the plan's scratch, the output and the display
        // derivatives the canvas's own conversion builds, and its contour.
        let total = work.scratchEstimate + pixels * 7 + CanvasSelection.contourWorkingBytes
        let reservation = try SelectionWorkBudget.reservePreview(bytes: total, outputBytes: pixels * 2)
        track(reservation)
        let token = reservation.control
        renderer.cancelCompute = { token.cancel() }
        renderer.request {
            reservation.run { token in
                guard let filled = try? work.compute(control: token, ownReservation: total),
                      !token.isCancelled
                else { return nil }
                // The canvas's own byte adapter; an empty result is no selection, all zero.
                let shown = CanvasSelection(shape: .mask16(filled), canvasWidth: width,
                                            canvasHeight: height)?.maskBytes()
                    ?? [UInt8](repeating: 0, count: width * height)
                guard !token.isCancelled else { return nil }
                delivery.put(version, shown)
                return nil
            }
        }
    }

    /// Main: the newest landing, shown only at the current serial while the Quick Mask is still
    /// the one the sheet opened over.
    private func deliver() {
        guard let taken = delivery.take(), taken.serial == serial, let editor,
              let document = editor.document, document.quickMaskActive,
              document.selectionHistory == expected
        else { return }
        editor.canvas.quickMaskPreviewCoverage = taken.coverage
    }

    private func track(_ reservation: SelectionWorkBudget.Reservation) {
        reservationIDs = Set(reservationIDs.filter(SelectionWorkBudget.contains))
        reservationIDs.insert(reservation.id)
    }
}

/// The worker's filled coverage, tagged with its request. Locked: put on the preview queue, taken
/// on main.
private final class QuickMaskFillDelivery {
    private let lock = NSLock()
    private var value: (serial: Int, coverage: [UInt8])?

    func put(_ serial: Int, _ coverage: [UInt8]) {
        lock.lock()
        value = (serial, coverage)
        lock.unlock()
    }

    func take() -> (serial: Int, coverage: [UInt8])? {
        lock.lock()
        defer { lock.unlock() }
        let taken = value
        value = nil
        return taken
    }
}
