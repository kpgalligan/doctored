import Foundation

/// Edit ▸ Sky Replacement: the core's plan, its placement rule and the edit at 8 and 16 bits
/// (`dr_sky_replace_scratch_bytes`, `dr_sky_clamp_offset`, `dr_doc_sky_replace`,
/// `dr_precision_doc_sky_replace`). The only callers of those four exports; the run is
/// `SkyReplacementRun` (SkyReplacement.swift), and the dialog previews through the same edit on
/// a reduced copy of the document (SkyReplacementSheet.swift).
extension RasterDocument {
    /// The core's working-set plan for one replacement on a `width × height` canvas with a
    /// `skyWidth × skyHeight` sky, writing `bits` (8 or 16) as `output`, New Layers with the
    /// "Foreground Edge" layer when `decontaminate`; 0 for a zero size.
    static func skyReplaceScratchBytes(width: Int, height: Int, skyWidth: Int, skyHeight: Int,
                                       bits: Int, output: SkyReplacementOutput,
                                       decontaminate: Bool) -> UInt64 {
        dr_sky_replace_scratch_bytes(UInt32(width), UInt32(height), UInt32(skyWidth), UInt32(skyHeight),
                                     UInt32(bits), output.code, decontaminate)
    }

    /// The offset the core places a `skyWidth × skyHeight` sky at over a `width × height` canvas
    /// at `scale` percent (`sky_harmonize::clamp_offset`, the one rule): x within the travel that
    /// keeps the sky's sides outside the canvas's (inside them when the sky is narrower), y within
    /// −1…0 so its top never comes below the canvas's. `offset` unchanged when the core refuses
    /// the sizes or the scale.
    static func skyClampedOffset(_ offset: CGPoint, width: Int, height: Int, skyWidth: Int,
                                 skyHeight: Int, scale: Double) -> CGPoint {
        guard width > 0, height > 0, skyWidth > 0, skyHeight > 0,
              width <= Int(UInt32.max), height <= Int(UInt32.max),
              skyWidth <= Int(UInt32.max), skyHeight <= Int(UInt32.max) else { return offset }
        var pair = [Double](repeating: 0, count: 2)
        guard dr_sky_clamp_offset(UInt32(width), UInt32(height), UInt32(skyWidth), UInt32(skyHeight),
                                  scale, Double(offset.x), Double(offset.y), &pair) else {
            return offset
        }
        return CGPoint(x: pair[0], y: pair[1])
    }

    /// The document with the output `params["output"]` names above `layer` (one new canvas-sized
    /// raster layer, or the Sky Replacement Group): its sky replaced by `sky` through the
    /// `coverageWidth × coverageHeight` `coverage` (any size; the canvas's in the app, so a
    /// reduced copy of the document previews the commit's edge widths). `budget` is the byte
    /// working-memory context; nil reads `legacyPrecisionWorkContext()`, which is main-only, so an
    /// off-main byte caller MUST pass it. Ignored for a typed document. A cancel throws
    /// `operation cancelled`.
    func skyReplacing(layer: Int, sky: RasterImage, coverage: [UInt16], coverageWidth: Int,
                      coverageHeight: Int, params: [String: Any],
                      budget: (limit: UInt64, other: UInt64)?, control: RasterJobControl?) throws
        -> RasterDocument {
        let json = String(decoding: try JSONSerialization.data(withJSONObject: params), as: UTF8.self)
        guard coverage.count == coverageWidth * coverageHeight, coverageWidth > 0, coverageHeight > 0,
              coverageWidth <= Int(UInt32.max), coverageHeight <= Int(UInt32.max) else {
            throw DoctoredCoreError(message: "The sky coverage does not match its size.")
        }
        let refused = "Sky Replacement was refused."
        var error: UnsafeMutablePointer<CChar>?
        if let precision {
            let context = try PrecisionWorkContext(source: precision)
            guard let result = dr_precision_doc_sky_replace(
                precision.ptr, layer, sky.ptr, coverage, coverage.count, UInt32(coverageWidth),
                UInt32(coverageHeight), json, context.limit, context.otherRetained, control?.ptr,
                &error) else {
                throw DoctoredCoreError(message: takeErrorMessage(error, fallback: refused))
            }
            return try RasterDocument(precision: RasterPrecisionDocument(owning: result))
        }
        guard let ptr else { throw DoctoredCoreError(message: "A document is required for Sky Replacement.") }
        let budget = try budget ?? legacyPrecisionWorkContext()
        guard let document = wrap(dr_doc_sky_replace(
            ptr, layer, sky.ptr, coverage, coverage.count, UInt32(coverageWidth), UInt32(coverageHeight),
            json, budget.limit, budget.other, control?.ptr, &error)) else {
            throw DoctoredCoreError(message: takeErrorMessage(error, fallback: refused))
        }
        return document
    }
}
