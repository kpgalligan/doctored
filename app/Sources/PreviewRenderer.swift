import AppKit

// `PreviewRenderer.cancel()` can now return without waiting; fill previews cancel their Rust token,
// other immutable previews discard completion.

// MARK: - PreviewRenderer

/// Debounced, coalescing background renderer shared by the live-preview
/// sheets. Requests made while a render is in flight replace any queued one;
/// only the newest pending request runs next.
///
/// A request runs once no newer one has arrived for `debounceDelay`. A stream
/// of requests closer together than that (a slider drag) would otherwise run
/// nothing until it rests, so it also starts a render at most `maxWait` after
/// its first unserved request: the newest request's `interim` when it has one
/// (a cheaper picture of the same result, such as a reduced render), its
/// compute otherwise. An interim leaves its compute waiting on the debounce,
/// so the full render still runs once the stream rests and is the last
/// delivery. A lone request runs only its compute.
final class PreviewRenderer {
    /// Trailing: a request runs once none newer arrives for this long.
    static let debounceDelay: TimeInterval = 0.06
    /// A stream of requests starts a render at most this long after its first
    /// unserved request. Above `debounceDelay`, so a lone request's debounce
    /// fires first and runs its compute, never its interim.
    static let maxWait: TimeInterval = 0.1

    private let queue = DispatchQueue(label: "com.kgalligan.doctored.preview")
    private var pending: (() -> CGImage?)?
    // Held here, not in the work items, so `cancel()` releases a not-yet-run
    // request's inputs and reservation at once.
    private var debounced: (() -> CGImage?)?
    private var debouncedInterim: (() -> CGImage?)?
    private(set) var isRendering = false
    private var debounce: DispatchWorkItem?
    /// The stream's deadline. Armed while `debounce` is, and kept by
    /// `dropPending(keepingDeadline: true)` with nothing waiting (it then
    /// starts nothing unless a request came), so `debounce` nil still means
    /// nothing is waiting to start.
    private var throttle: DispatchWorkItem?

    var onRender: ((CGImage?) -> Void)?
    var cancelCompute: (() -> Void)?
    /// Main: after a delivery, when nothing is rendering. Not cleared by `cancel()`.
    var onIdle: (() -> Void)?

    func request(_ compute: @escaping () -> CGImage?, interim: (() -> CGImage?)? = nil) {
        debounce?.cancel()
        debounced = compute
        debouncedInterim = interim
        let work = DispatchWorkItem { [weak self] in
            guard let self = self else { return }
            // An executed debounce must not retain its compute closure (and
            // full-resolution inputs/reservation) until the next UI event.
            self.debounce = nil
            self.throttle?.cancel()
            self.throttle = nil
            self.pending = self.debounced
            self.debounced = nil
            self.debouncedInterim = nil
            self.drain()
        }
        debounce = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.debounceDelay, execute: work)
        guard throttle == nil else { return }
        let deadline = DispatchWorkItem { [weak self] in
            guard let self = self else { return }
            self.throttle = nil
            if let interim = self.debouncedInterim {
                // The compute stays debounced and runs once the stream rests.
                self.debouncedInterim = nil
                self.pending = interim
            } else {
                self.debounce?.cancel()
                self.debounce = nil
                self.pending = self.debounced
                self.debounced = nil
            }
            self.drain()
        }
        throttle = deadline
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.maxWait, execute: deadline)
    }

    func cancel() {
        debounce?.cancel()
        debounce = nil
        throttle?.cancel()
        throttle = nil
        debounced = nil
        debouncedInterim = nil
        pending = nil
        onRender = nil
        // Immutable handles and synchronized core caches permit the caller
        // to proceed. The closure owns its inputs until cancellation returns.
        cancelCompute?()
        cancelCompute = nil
    }

    /// Drops the debounced and pending closures; `onRender` and an in-flight render stay.
    /// `keepingDeadline` leaves the stream's `maxWait` deadline armed, so the next request
    /// keeps it: a caller that drops and re-requests on every change
    /// (`StagedPreview.supersede()`) still starts a render within `maxWait` of the first.
    func dropPending(keepingDeadline: Bool = false) {
        debounce?.cancel()
        debounce = nil
        if !keepingDeadline {
            throttle?.cancel()
            throttle = nil
        }
        debounced = nil
        debouncedInterim = nil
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
