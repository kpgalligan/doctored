import AppKit

// `PreviewRenderer.cancel()` can now return without waiting; fill previews cancel their Rust token,
// other immutable previews discard completion.

// MARK: - PreviewRenderer

/// Debounced, coalescing background renderer shared by the live-preview
/// sheets. Requests made while a render is in flight replace any queued one;
/// only the newest pending request runs next.
final class PreviewRenderer {
    private let queue = DispatchQueue(label: "com.kgalligan.doctored.preview")
    private var pending: (() -> CGImage?)?
    // Held here, not in the work item, so `cancel()` releases a not-yet-run
    // request's inputs and reservation at once.
    private var debounced: (() -> CGImage?)?
    private(set) var isRendering = false
    private var debounce: DispatchWorkItem?

    var onRender: ((CGImage?) -> Void)?
    var cancelCompute: (() -> Void)?
    /// Main: after a delivery, when nothing is rendering. Not cleared by `cancel()`.
    var onIdle: (() -> Void)?

    func request(_ compute: @escaping () -> CGImage?) {
        debounce?.cancel()
        debounced = compute
        let work = DispatchWorkItem { [weak self] in
            guard let self = self else { return }
            // An executed debounce must not retain its compute closure (and
            // full-resolution inputs/reservation) until the next UI event.
            self.debounce = nil
            self.pending = self.debounced
            self.debounced = nil
            self.drain()
        }
        debounce = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.06, execute: work)
    }

    func cancel() {
        debounce?.cancel()
        debounce = nil
        debounced = nil
        pending = nil
        onRender = nil
        // Immutable handles and synchronized core caches permit the caller
        // to proceed. The closure owns its inputs until cancellation returns.
        cancelCompute?()
        cancelCompute = nil
    }

    /// Drops the debounced and pending closures; `onRender` and an in-flight render stay.
    func dropPending() {
        debounce?.cancel()
        debounce = nil
        debounced = nil
        pending = nil
    }

    /// Main only: returns once no render is in flight (its delivery still hops to main).
    func waitUntilIdle() { queue.sync {} }

    private func drain() {
        guard !isRendering, let compute = pending else { return }
        pending = nil
        isRendering = true
        queue.async { [weak self] in
            let result = compute()
            DispatchQueue.main.async {
                guard let self = self else { return }
                self.isRendering = false
                self.onRender?(result)
                self.drain()
                if !self.isRendering { self.onIdle?() }
            }
        }
    }
}
