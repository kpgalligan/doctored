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

extension RasterDocument {
    /// The group-buffer budget a byte render passes the core: 0 (the production limit) unless the
    /// `RenderGroupPixelBudget` default lowers it. Argv-style defaults keep qualification limits
    /// local to a test instance.
    static var renderGroupPixelBudget: UInt64 {
        UInt64(max(0, UserDefaults.standard.integer(forKey: "RenderGroupPixelBudget")))
    }
}
