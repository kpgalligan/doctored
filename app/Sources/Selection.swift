import AppKit

// `CanvasSelection` caps display contour vertices at 200,000; past the cap it retraces a
// box-reduced copy of the mask (factor 2, 4, 8 …) and scales that outline up, keeping a bounds
// outline only when no reduction fits, while retaining exact coverage either way;
// construction/optional feather have their own admission.
//
// `CanvasSelection.mask16` owns u16 samples while byte images remain display derivatives.
//
// `maskSamples16` is the typed transfer; legacy `maskBytes` keeps its ABI. `maskSamples16(in:)`
// reads one canvas rect of it (a stroke's `coverage_rect`).

/// How a newly made selection combines with the existing one (modifier
/// conventions: Shift = add, Option = subtract, both = intersect).
enum SelectionCombineMode {
    case replace
    case add
    case subtract
    case intersect
}

/// A selection region on the canvas: exact geometry for marquee drawing
/// and CG clipping, plus a coverage mask for the core's region operations
/// (fill, gradient) and for mask-shaped (magic wand) selections.
///
/// Coverage masks are canvas-sized byte or native u16 buffers, row 0 = top:
/// 0 outside, the storage maximum inside, intermediate values at soft edges.
struct CanvasSelection {
    enum Shape: Equatable {
        case rect(CGRect)
        case ellipse(CGRect)
        case polygon([CGPoint])
        /// Canvas-sized coverage bytes (magic wand).
        case mask([UInt8])
        /// Authoritative native coverage; byte images are display derivatives only.
        case mask16([UInt16])

        /// The shape with its Anti-alias option off: an ellipse or a
        /// polygon rasterized as `maskBytes` does, then thresholded at half
        /// coverage (≥ 128 → 255, else 0) into a hard-edged `.mask`. A rect is
        /// already pixel-exact and a mask is someone else's coverage, so both
        /// come back unchanged.
        func aliased(canvasWidth: Int, canvasHeight: Int) -> Shape {
            switch self {
            case .ellipse, .polygon:
                guard let soft = CanvasSelection(
                    shape: self, canvasWidth: canvasWidth, canvasHeight: canvasHeight)
                else { return self }
                return .mask(soft.maskBytes().map { $0 >= 128 ? 255 : 0 })
            case .rect, .mask, .mask16:
                return self
            }
        }
    }

    /// The marquee/lasso gesture's recorded `anti_alias` argument: empty when
    /// the options bar's Anti-alias is on (the default), so older recordings,
    /// and those made with it on, stay byte-identical.
    static var antiAliasArguments: [String: Any] {
        ToolOptionsStore.shared.select.antiAlias ? [:] : ["anti_alias": false]
    }

    let shape: Shape
    let canvasWidth: Int
    let canvasHeight: Int
    /// Integral bounding box of the selected region, clamped to the canvas.
    let bounds: CGRect
    /// True when every canvas pixel is fully covered — inverting such a
    /// selection selects nothing. Exact for masks and rects, conservative
    /// (false) for ellipses and polygons. The empty fact needs no cache:
    /// a CanvasSelection is never empty (init returns nil instead).
    let isFullCanvas: Bool
    /// Grayscale CGImages of the wand mask and its inverse (alpha sources
    /// for clipping and outside-dimming); nil for geometric shapes.
    let maskImage: CGImage?
    let inverseMaskImage: CGImage?
    /// Traced outline of a mask selection (marching squares at coverage
    /// >= 128, holes included), computed once at creation; nil for
    /// geometric shapes.
    let maskContour: NSBezierPath?
    /// How `maskContour` was traced. Very fragmented coverage keeps exact
    /// pixels and dimming, while its display marquee is traced on a
    /// box-reduced copy of the mask (`reduced`), or is the bounds rectangle
    /// (`bounds`, `maskContour` nil) when no reduction fits the vertex cap.
    enum ContourTrace: Equatable {
        case exact
        case reduced(factor: Int)
        case bounds
    }

    let contourTrace: ContourTrace
    /// The display outline is not the exact trace (MCP `outline_simplified`).
    var contourIsSimplified: Bool { contourTrace != .exact }
    static let maxContourVertices = 200_000
    /// The trace's edge table. A retrace past the vertex cap holds at most
    /// pixels / 4 more bytes (the factor-2 copy, plus the core's equal copy
    /// while it reduces) after the init's inverse-image temporaries are
    /// freed, which stays inside the `pixels * 8` every caller charges beside
    /// this figure; this still bounds the edge table.
    static let contourWorkingBytes: UInt64 = 32 * 1024 * 1024

    var outlineNotice: String? {
        switch contourTrace {
        case .exact: return nil
        case .reduced: return "Complex selection: simplified outline shown; coverage remains exact."
        case .bounds: return "Complex selection: bounds outline shown; coverage remains exact."
        }
    }

    /// The status bar's suffix for an outline that is not the exact trace.
    var outlineStatus: String? {
        switch contourTrace {
        case .exact: return nil
        case .reduced: return "simplified outline"
        case .bounds: return "bounds outline"
        }
    }


    /// nil when the selection would be empty.
    init?(shape: Shape, canvasWidth: Int, canvasHeight: Int) {
        guard canvasWidth > 0, canvasHeight > 0 else { return nil }
        let canvas = CGRect(x: 0, y: 0, width: canvasWidth, height: canvasHeight)
        var maskImage: CGImage? = nil
        var inverseMaskImage: CGImage? = nil
        var maskContour: NSBezierPath? = nil
        var contourTrace = ContourTrace.exact
        var isFullCanvas = false
        let bounds: CGRect
        switch shape {
        case .rect(let rect):
            bounds = rect.integral.intersection(canvas)
            isFullCanvas = rect.contains(canvas)
        case .ellipse(let rect):
            bounds = rect.integral.intersection(canvas)
        case .polygon(let points):
            guard points.count >= 3 else { return nil }
            var box = CGRect(origin: points[0], size: .zero)
            for point in points.dropFirst() {
                box = box.union(CGRect(origin: point, size: .zero))
            }
            bounds = box.integral.intersection(canvas)
        case .mask, .mask16:
            let native: [UInt16]?
            let mask: [UInt8]
            switch shape {
            case .mask(let bytes):
                guard bytes.count == canvasWidth * canvasHeight else { return nil }
                native = nil; mask = bytes
            case .mask16(let samples):
                guard samples.count == canvasWidth * canvasHeight else { return nil }
                native = samples; mask = samples.map { UInt8((UInt32($0) + 128) / 257) }
            default: preconditionFailure()
            }
            var minX = canvasWidth
            var minY = canvasHeight
            var maxX = -1
            var maxY = -1
            var full = true
            for y in 0..<canvasHeight {
                let row = y * canvasWidth
                for x in 0..<canvasWidth {
                    let value = native?[row + x] ?? UInt16(mask[row + x]) * 257
                    if value > 0 {
                        minX = min(minX, x)
                        minY = min(minY, y)
                        maxX = max(maxX, x)
                        maxY = max(maxY, y)
                    }
                    if value < 65535 { full = false }
                }
            }
            guard maxX >= minX, maxY >= minY else { return nil }
            bounds = CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1)
            isFullCanvas = full
            maskImage = Self.grayImage(mask, canvasWidth, canvasHeight)
            inverseMaskImage = Self.grayImage(
                mask.map { 255 - $0 }, canvasWidth, canvasHeight)
            let contour = Self.contourPath(mask, canvasWidth, canvasHeight, bounds: bounds)
            maskContour = contour.path
            contourTrace = contour.trace
        }
        guard !bounds.isEmpty, bounds.width >= 1, bounds.height >= 1 else { return nil }
        self.shape = shape
        self.canvasWidth = canvasWidth
        self.canvasHeight = canvasHeight
        self.bounds = bounds
        self.isFullCanvas = isFullCanvas
        self.maskImage = maskImage
        self.inverseMaskImage = inverseMaskImage
        self.maskContour = maskContour
        self.contourTrace = contourTrace
    }

    /// Exact outline for geometric shapes; nil for mask selections.
    var path: NSBezierPath? {
        switch shape {
        case .rect(let rect):
            return NSBezierPath(rect: rect)
        case .ellipse(let rect):
            return NSBezierPath(ovalIn: rect)
        case .polygon(let points):
            let path = NSBezierPath()
            path.move(to: points[0])
            for point in points.dropFirst() {
                path.line(to: point)
            }
            path.close()
            return path
        case .mask, .mask16:
            return nil
        }
    }

    /// Outline for the dashed marching-ants stroke (the canvas's
    /// `MarchingAntsView` layer): the exact path for geometric shapes, the
    /// traced contour for mask selections.
    var marqueePath: NSBezierPath? {
        path ?? maskContour
    }

    /// Set algebra over canvas-sized coverage masks. `replace` returns the
    /// new selection as-is (keeping its geometric kind); the other modes
    /// rasterize both operands per-byte — add max(a, b), subtract
    /// min(a, 255 − b), intersect min(a, b) — into a mask-kind selection.
    /// With no existing selection, add behaves as replace while subtract
    /// and intersect select nothing. nil means deselect. The four per-byte
    /// formulas themselves live in `PlaneAlgebra` (Channel.swift) — a
    /// channel is not a CanvasSelection (it may legitimately be all-zero),
    /// so both need them and only one may spell them out.
    static func combine(
        _ existing: CanvasSelection?, with new: CanvasSelection, mode: SelectionCombineMode
    ) -> CanvasSelection? {
        guard mode != .replace else { return new }
        guard let existing = existing,
            existing.canvasWidth == new.canvasWidth,
            existing.canvasHeight == new.canvasHeight
        else {
            return mode == .add ? new : nil
        }
        if existing.hasNativeCoverage || new.hasNativeCoverage {
            let samples = PlaneAlgebra.combine(existing.maskSamples16(), new.maskSamples16(), mode: mode)
            return CanvasSelection(shape: .mask16(samples), canvasWidth: new.canvasWidth, canvasHeight: new.canvasHeight)
        }
        let a = PlaneAlgebra.combine(existing.maskBytes(), new.maskBytes(), mode: mode)
        return CanvasSelection(
            shape: .mask(a), canvasWidth: new.canvasWidth, canvasHeight: new.canvasHeight)
    }

    /// The selection's complement over the full canvas, per-byte 255 − a
    /// (nil — deselect — when the selection already covers everything).
    func inverted() -> CanvasSelection? {
        guard !isFullCanvas else { return nil }
        if hasNativeCoverage {
            return CanvasSelection(shape: .mask16(maskSamples16().map { 65535 - $0 }),
                canvasWidth: canvasWidth, canvasHeight: canvasHeight)
        }
        let bytes = maskBytes().map { 255 - $0 }
        return CanvasSelection(
            shape: .mask(bytes), canvasWidth: canvasWidth, canvasHeight: canvasHeight)
    }

    /// Gaussian-feathers the selection's coverage into a soft-edged
    /// mask-kind selection (nil when nothing remains, or on an invalid
    /// radius).
    func feathered(by radius: Double) -> CanvasSelection? {
        if hasNativeCoverage { return nativeModifiedForUI("feather", radius: radius) }
        var bytes = maskBytes()
        guard
            RasterSelection.featherMask(
                &bytes, width: canvasWidth, height: canvasHeight, radius: radius)
        else { return nil }
        return CanvasSelection(
            shape: .mask(bytes), canvasWidth: canvasWidth, canvasHeight: canvasHeight)
    }

    /// Grows (dilates) the selection by `radius` px of Euclidean distance
    /// from its 50% contour into a mask-kind selection (nil when nothing
    /// remains, or on an invalid radius).
    func grown(by radius: Double) -> CanvasSelection? {
        if hasNativeCoverage { return nativeModifiedForUI("grow", radius: radius) }
        return morphed { bytes in
            RasterSelection.growMask(
                &bytes, width: canvasWidth, height: canvasHeight, radius: radius)
        }
    }

    /// Shrinks (erodes) the selection by `radius` px (nil when nothing
    /// remains — a shrink can consume the whole selection — or on an
    /// invalid radius).
    func shrunk(by radius: Double) -> CanvasSelection? {
        if hasNativeCoverage { return nativeModifiedForUI("shrink", radius: radius) }
        return morphed { bytes in
            RasterSelection.shrinkMask(
                &bytes, width: canvasWidth, height: canvasHeight, radius: radius)
        }
    }

    /// Replaces the selection with an anti-aliased band `width` px wide
    /// straddling its 50% contour (nil when nothing remains, or on an
    /// invalid width).
    func bordered(width: Double) -> CanvasSelection? {
        if hasNativeCoverage { return nativeModifiedForUI("border", radius: width) }
        return morphed { bytes in
            RasterSelection.borderMask(
                &bytes, width: canvasWidth, height: canvasHeight, widthPx: width)
        }
    }

    /// Smooths the selection's outline — corners round, jagged edges
    /// reconcile, soft coverage stays soft (nil when nothing remains, or
    /// on an invalid radius).
    func smoothed(by radius: Double) -> CanvasSelection? {
        if hasNativeCoverage { return nativeModifiedForUI("smooth", radius: radius) }
        return morphed { bytes in
            RasterSelection.smoothMask(
                &bytes, width: canvasWidth, height: canvasHeight, radius: radius)
        }
    }

    /// Shared shape of feathered(by:) for the morphology ops: rasterize,
    /// run the in-place mask op, rebuild a mask-kind selection (contour,
    /// bounds, empty check — an all-zero result comes back nil, which the
    /// callers treat as deselect).
    private func morphed(_ op: (inout [UInt8]) -> Bool) -> CanvasSelection? {
        var bytes = maskBytes()
        guard op(&bytes) else { return nil }
        return CanvasSelection(
            shape: .mask(bytes), canvasWidth: canvasWidth, canvasHeight: canvasHeight)
    }

    var hasNativeCoverage: Bool { if case .mask16 = shape { return true }; return false }

    /// A lossless legacy promotion or the original native samples. This is the
    /// authoritative transfer for typed tools; maskBytes is a display/byte-ABI adapter.
    func maskSamples16() -> [UInt16] {
        if case .mask16(let samples) = shape { return samples }
        return maskBytes().map { UInt16($0) * 257 }
    }

    /// `maskSamples16()`'s samples over the canvas rect `rect` only, row-major, equal to its
    /// crop: stored u16 rows copied, stored bytes widened ×257, a rect rasterized over the rect
    /// alone. An ellipse or a polygon widens the rect's rows of `maskBytes()`, so its canvas
    /// byte plane is still made: CG's anti-aliased curved and slanted edges can move by one or
    /// two codes under an integer translation, so only the canvas raster equals the canvas
    /// read. nil = the canvas (`maskSamples16()`). Throws on an empty rect or one not inside
    /// the canvas.
    func maskSamples16(in rect: CoverageRect?) throws -> [UInt16] {
        guard let rect else { return maskSamples16() }
        guard rect.x >= 0, rect.y >= 0, rect.width > 0, rect.height > 0,
              rect.width <= canvasWidth - rect.x, rect.height <= canvasHeight - rect.y else {
            throw DoctoredCoreError(
                message: "A selection's rect read must name a nonempty rect inside its canvas.")
        }
        var samples = [UInt16]()
        samples.reserveCapacity(rect.width * rect.height)
        let rows = rect.y..<(rect.y + rect.height)
        func widened(_ bytes: [UInt8]) {
            for row in rows {
                let at = row * canvasWidth + rect.x
                samples.append(
                    contentsOf: bytes[at..<(at + rect.width)].lazy.map { UInt16($0) * 257 })
            }
        }
        switch shape {
        case .mask16(let stored):
            for row in rows {
                let at = row * canvasWidth + rect.x
                samples.append(contentsOf: stored[at..<(at + rect.width)])
            }
        case .mask(let stored):
            widened(stored)
        case .rect:
            samples.append(contentsOf: pathCoverage(over: rect).lazy.map { UInt16($0) * 257 })
        case .ellipse, .polygon:
            widened(maskBytes())
        }
        return samples
    }

    /// Canvas-sized coverage bytes: geometric shapes rasterize with
    /// anti-aliased edges; wand masks return their stored bytes.
    func maskBytes() -> [UInt8] {
        if case .mask16(let samples) = shape {
            return samples.map { UInt8((UInt32($0) + 128) / 257) }
        }
        if case .mask(let mask) = shape {
            return mask
        }
        return pathCoverage(over: (0, 0, canvasWidth, canvasHeight))
    }

    /// The path's coverage bytes over canvas rect `rect` (row 0 = its top row): `maskBytes()`'s
    /// CG fill with the CTM moved by the rect's origin.
    private func pathCoverage(over rect: CoverageRect) -> [UInt8] {
        var bytes = [UInt8](repeating: 0, count: rect.width * rect.height)
        guard let cgPath = path?.cgPath else { return bytes }
        bytes.withUnsafeMutableBufferPointer { buffer in
            guard
                let context = CGContext(
                    data: buffer.baseAddress, width: rect.width, height: rect.height,
                    bitsPerComponent: 8, bytesPerRow: rect.width,
                    space: CGColorSpaceCreateDeviceGray(),
                    bitmapInfo: CGImageAlphaInfo.none.rawValue)
            else { return }
            // Flip so byte row 0 is the rect's top row, then move the rect's
            // origin to the context's; white = selected.
            context.translateBy(x: 0, y: CGFloat(rect.height))
            context.scaleBy(x: 1, y: -1)
            context.translateBy(x: CGFloat(-rect.x), y: CGFloat(-rect.y))
            context.addPath(cgPath)
            context.setFillColor(gray: 1, alpha: 1)
            context.fillPath()
        }
        return bytes
    }

    /// Clips `context` — whose coordinates are canvas top-left-origin
    /// (flipped) — to the selected region.
    func clip(_ context: CGContext) {
        if let cgPath = path?.cgPath {
            context.addPath(cgPath)
            context.clip()
            return
        }
        clipToMask(context, maskImage)
    }

    /// Clips to the INVERSE of the selection (for dimming the outside of
    /// mask-shaped selections).
    func clipOutside(_ context: CGContext) {
        clipToMask(context, inverseMaskImage)
    }

    /// clip(to:mask:) places the image through the CTM, which is flipped
    /// here — un-flip around the call; the clip region itself survives in
    /// device space.
    private func clipToMask(_ context: CGContext, _ mask: CGImage?) {
        guard let mask = mask else { return }
        let height = CGFloat(canvasHeight)
        context.translateBy(x: 0, y: height)
        context.scaleBy(x: 1, y: -1)
        context.clip(
            to: CGRect(x: 0, y: 0, width: CGFloat(canvasWidth), height: height), mask: mask)
        context.scaleBy(x: 1, y: -1)
        context.translateBy(x: 0, y: -height)
    }

    /// The display outline of a coverage mask: its exact trace
    /// (`latticeContour`) while that stays within `maxContourVertices`.
    /// Past the cap the FULL mask is box-reduced by 2, 4, 8 … (the core's
    /// box mean, `RasterSelection.boxReduce`) and each copy is traced at the
    /// same 128 threshold over its whole plane; the first trace within the
    /// cap is scaled back up to the canvas, so the ants follow the selected
    /// areas at that resolution. A reduction that traces empty (every box
    /// mean under half), that the core refuses, or a factor past a side ends
    /// in the bounds rectangle (path nil). Coverage is never touched.
    private static func contourPath(
        _ mask: [UInt8], _ width: Int, _ height: Int, bounds: CGRect
    ) -> (path: NSBezierPath?, trace: ContourTrace) {
        let exact = latticeContour(mask, width, height, bounds: bounds)
        guard exact.overCap else { return (exact.path, .exact) }
        var factor = 2
        while factor <= min(width, height) {
            guard let reduced = RasterSelection.boxReduce(
                mask, width: width, height: height, factor: factor) else { break }
            let plane = CGRect(x: 0, y: 0, width: reduced.width, height: reduced.height)
            let trace = latticeContour(reduced.bytes, reduced.width, reduced.height, bounds: plane)
            if !trace.overCap {
                guard let path = trace.path else { break }
                path.transform(using: AffineTransform(
                    scaleByX: CGFloat(width) / CGFloat(reduced.width),
                    byY: CGFloat(height) / CGFloat(reduced.height)))
                return (path, .reduced(factor: factor))
            }
            factor *= 2
        }
        return (nil, .bounds)
    }

    /// Marching-squares contour of a coverage mask at threshold >= 128:
    /// every border between a covered and an uncovered pixel contributes a
    /// directed unit edge along the pixel lattice (covered side on the
    /// left, y down), and the edges link head-to-tail into closed loops —
    /// holes included. Collinear runs collapse, so the path size tracks
    /// the outline's corner count, not its length. `overCap` (path nil)
    /// when the edge table would pass `maxContourVertices`.
    private static func latticeContour(
        _ mask: [UInt8], _ width: Int, _ height: Int, bounds: CGRect
    ) -> (path: NSBezierPath?, overCap: Bool) {
        let x0 = max(Int(bounds.minX), 0)
        let y0 = max(Int(bounds.minY), 0)
        let x1 = min(Int(bounds.maxX), width)
        let y1 = min(Int(bounds.maxY), height)
        func covered(_ x: Int, _ y: Int) -> Bool {
            x >= 0 && y >= 0 && x < width && y < height && mask[y * width + x] >= 128
        }
        // Lattice corner (x, y) encodes as y * (width + 1) + x. Each corner
        // starts at most two edges (only where covered pixels touch
        // diagonally), so a pair with -1 = unused suffices.
        let stride = width + 1
        var edges: [Int: (Int, Int)] = [:]
        var reachedLimit = false
        func addEdge(_ start: Int, _ end: Int) {
            guard !reachedLimit else { return }
            if let first = edges[start]?.0 {
                edges[start] = (first, end)
            } else {
                guard edges.count < maxContourVertices else { reachedLimit = true; return }
                edges[start] = (end, -1)
            }
        }
        for y in y0..<y1 {
            for x in x0..<x1 where covered(x, y) {
                let corner = y * stride + x
                if !covered(x, y - 1) { addEdge(corner, corner + 1) }
                if !covered(x + 1, y) { addEdge(corner + 1, corner + 1 + stride) }
                if !covered(x, y + 1) { addEdge(corner + 1 + stride, corner + stride) }
                if !covered(x - 1, y) { addEdge(corner + stride, corner) }
                if reachedLimit { return (nil, true) }
            }
        }
        guard !edges.isEmpty else { return (nil, false) }

        // Corner-index delta of the clockwise turn from a travel delta
        // (+1 →, +stride ↓, -1 ←, -stride ↑). Where two covered pixels
        // touch diagonally a corner has two outgoing edges; taking the
        // clockwise turn keeps the two regions' outlines separate loops.
        func clockwise(_ delta: Int) -> Int {
            switch delta {
            case 1: return stride
            case stride: return -1
            case -1: return -stride
            default: return 1
            }
        }
        func takeEdge(from corner: Int, incoming: Int?) -> Int? {
            guard let (first, second) = edges[corner] else { return nil }
            guard second >= 0 else {
                edges[corner] = nil
                return first
            }
            let preferred = incoming.map { corner + clockwise($0) }
            if second == preferred {
                edges[corner] = (first, -1)
                return second
            }
            edges[corner] = (second, -1)
            return first
        }
        func point(_ corner: Int) -> CGPoint {
            CGPoint(x: CGFloat(corner % stride), y: CGFloat(corner / stride))
        }

        let path = NSBezierPath()
        for start in edges.keys.sorted() {
            // A diagonal-touch corner starts two loops; drain them both.
            while edges[start] != nil {
                var corner = start
                var incoming: Int? = nil
                var began = false
                while let next = takeEdge(from: corner, incoming: incoming) {
                    let delta = next - corner
                    if delta != incoming {
                        // Direction change: emit a vertex (collinear steps
                        // merge into one segment).
                        if began {
                            path.line(to: point(corner))
                        } else {
                            path.move(to: point(corner))
                            began = true
                        }
                    }
                    incoming = delta
                    corner = next
                    if corner == start { break }
                }
                if began { path.close() }
            }
        }
        return (path.isEmpty ? nil : path, false)
    }

    /// Grayscale coverage bytes as a DeviceGray CGImage — an alpha source
    /// for clip(to:mask:). Also used by the canvas's Quick Mask rubylith.
    static func grayImage(_ bytes: [UInt8], _ width: Int, _ height: Int) -> CGImage? {
        guard let provider = CGDataProvider(data: Data(bytes) as CFData) else { return nil }
        return CGImage(
            width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 8,
            bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue),
            provider: provider, decode: nil, shouldInterpolate: false,
            intent: .defaultIntent)
    }
}
