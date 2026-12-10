import Foundation

// MARK: - The Layers panel's 8-bit scrub cache

/// One Opacity or Fill drag's cache over entry `index` (`dr_scrub_cache_*`): each tick renders
/// exactly what `RasterDocument.render()` renders, from the composite below the entry's unit and,
/// for an unstyled adjustment layer, its adjusted targets, both kept from the first tick. The
/// core holds the planes in its resident-cache registry; this object owns the handle and frees it
/// (and them) when the drag ends (`ImageDocument.liveScrub`).
final class RasterScrubCache {
    struct Counts: Equatable {
        let belowBuilds: UInt64
        let adjustedBuilds: UInt64
        let reusedRenders: UInt64
    }

    private let ptr: OpaquePointer

    /// Nil at high depth (the typed drag has its own session) or for an index past the stack.
    init?(_ document: RasterDocument, index: Int) {
        guard !document.isHighDepth, index >= 0,
              let ptr = dr_scrub_cache_create(document.ptr, index) else { return nil }
        self.ptr = ptr
    }

    deinit { dr_scrub_cache_free(ptr) }

    /// `document.render()` through the cache, under the same group budget.
    func render(_ document: RasterDocument) throws -> RasterImage {
        guard !document.isHighDepth else {
            throw DoctoredCoreError(
                message: "High-depth pixels require an authoritative typed projection.")
        }
        var err: UnsafeMutablePointer<CChar>?
        guard let handle = dr_scrub_cache_render(
            ptr, document.ptr, RasterDocument.renderGroupPixelBudget, nil, &err) else {
            throw DoctoredCoreError(
                message: takeErrorMessage(err, fallback: "Could not render document."))
        }
        return RasterImage(owning: handle)
    }

    /// The planes built and the renders that reused them (the probe's observable).
    var counts: Counts {
        var below: UInt64 = 0
        var adjusted: UInt64 = 0
        var reused: UInt64 = 0
        _ = dr_scrub_cache_counts(ptr, &below, &adjusted, &reused)
        return Counts(belowBuilds: below, adjustedBuilds: adjusted, reusedRenders: reused)
    }
}

// MARK: - The typed twin

/// One 16-bit, 32-bit float or colour-mode Opacity or Fill drag's cache over record `index`
/// (`dr_precision_scrub_cache_*`): each tick renders exactly what
/// `RasterDocument.renderPrecision` renders, from the composite below the record's unit and, for an
/// unstyled adjustment record, its adjusted targets, both kept from the first tick. The drag
/// session (`PrecisionOpacityDrag`) owns it; its renders run on the preview worker, so `render`
/// and `counts` both hold a private lock.
final class RasterPrecisionScrubCache {
    typealias Counts = RasterScrubCache.Counts

    private let ptr: OpaquePointer
    private let lock = NSLock()

    /// Nil for a byte document or an index past the records.
    init?(_ document: RasterDocument, index: Int) {
        guard let precision = document.precision, index >= 0,
              let ptr = dr_precision_scrub_cache_create(precision.ptr, index) else { return nil }
        self.ptr = ptr
    }

    deinit { dr_precision_scrub_cache_free(ptr) }

    /// `document.renderPrecision(control:additionalRetainedBytes:)` through the cache, under the
    /// same working context.
    func render(_ document: RasterDocument, control: RasterJobControl? = nil,
                additionalRetainedBytes: UInt64 = 0) throws -> RasterPrecisionImage {
        guard let precision = document.precision else {
            throw DoctoredCoreError(message: "This document stores byte pixels.")
        }
        let context = try PrecisionWorkContext(source: precision,
                                               additionalRetainedBytes: additionalRetainedBytes)
        lock.lock()
        defer { lock.unlock() }
        var error: UnsafeMutablePointer<CChar>?
        guard let result = dr_precision_scrub_cache_render(
            ptr, precision.ptr, context.limit, context.otherRetained, control?.ptr, &error) else {
            throw DoctoredCoreError(
                message: takeErrorMessage(error, fallback: "High-depth rendering failed."))
        }
        return RasterPrecisionImage(owning: result)
    }

    /// The planes built and the renders that reused them (the probe's observable).
    var counts: Counts {
        lock.lock()
        defer { lock.unlock() }
        var below: UInt64 = 0
        var adjusted: UInt64 = 0
        var reused: UInt64 = 0
        _ = dr_precision_scrub_cache_counts(ptr, &below, &adjusted, &reused)
        return Counts(belowBuilds: below, adjustedBuilds: adjusted, reusedRenders: reused)
    }
}

extension RasterDocument {
    /// The group-buffer budget a byte render passes the core: 0 (the production limit) unless the
    /// `RenderGroupPixelBudget` default lowers it. Argv-style defaults keep qualification limits
    /// local to a test instance.
    static var renderGroupPixelBudget: UInt64 {
        UInt64(max(0, UserDefaults.standard.integer(forKey: "RenderGroupPixelBudget")))
    }
}
