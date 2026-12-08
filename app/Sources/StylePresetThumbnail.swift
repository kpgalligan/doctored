import AppKit

/// A style preset's swatch for the Styles panel — the preset's style on a 36 px rounded square
/// centred on a 64 × 64 light-grey canvas, rendered by the core like any styled layer
/// (`withLayerStyle`, then `flattened`). A style within `reach` px is drawn at its own sizes. A
/// wider one is scaled down as Image Size scales a layer's style, so its widest effect reaches
/// at most `reach` px: the canvas and square are drawn 1 / `scale(for:)` times larger with the
/// style at its own sizes, then resized to 64 px through the core's Image Size, which scales the
/// style with the layer. Never enlarged, never below `minimumScale`. Cached by the style's JSON:
/// two presets with one style share one image.
enum StylePresetThumbnail {
    static let canvas = 64
    static let shape = 36
    /// The farthest a swatch draws an effect from its square, in swatch px: 24 px reaches past
    /// the 14 px margin into the square without hiding it.
    static let reach = 24.0
    /// The smallest scale, so a swatch is drawn on at most a 1024 px canvas (16 × 64) whatever
    /// distance its style declares; a style reaching past 384 px is cut at the swatch's edge.
    static let minimumScale = 1.0 / 16

    private static let cache: NSCache<NSString, NSImage> = {
        let cache = NSCache<NSString, NSImage>()
        cache.countLimit = 512
        return cache
    }()

    /// The swatch of `style`, or nil when the core could not render it.
    static func image(for style: String) -> NSImage? {
        if let cached = cache.object(forKey: style as NSString) { return cached }
        guard let rendered = render(style) else { return nil }
        cache.setObject(rendered, forKey: style as NSString)
        return rendered
    }

    /// The factor the swatch draws `style` at: `reach` over its widest effect, at most 1 and at
    /// least `minimumScale`; 1 for a style with no sized effect or one that does not decode.
    static func scale(for style: String) -> Double {
        let widest = LayerStyle.decode(style).map(widest) ?? 0
        guard widest > 0 else { return 1 }
        return min(1, max(minimumScale, reach / widest))
    }

    private static func render(_ style: String) -> NSImage? {
        let scale = scale(for: style)
        let side = scale < 1 ? Int((Double(canvas) / scale).rounded()) : canvas
        let square = scale < 1 ? Int((Double(shape) / scale).rounded()) : shape
        let inset = (side - square) / 2
        guard let sample = roundedSquare(side: square),
              let blank = RasterDocument.blank(width: side, height: side, rgba: (236, 236, 236, 255)),
              let layered = blank.addingImageLayer(above: 0, sample, name: "Swatch",
                                                   offset: (x: inset, y: inset))
        else { return nil }
        let styled = (try? layered.withLayerStyle(1, style)) ?? layered
        var shown = styled
        if side != canvas {
            // Image Size scales the style by 64 / `side` with the layer.
            guard let resized = try? styled.resized(w: canvas, h: canvas, filter: DR_FILTER_LANCZOS3)
            else { return nil }
            shown = resized
        }
        guard let flat = shown.flattened(), let cg = flat.makeCGImage(in: ColorProfile.sRGB)
        else { return nil }
        return NSImage(cgImage: cg, size: NSSize(width: canvas, height: canvas))
    }

    /// The farthest an ENABLED effect reaches from the shape by its declared settings: a
    /// shadow's or the satin's distance plus size, a glow's or a stroke's size, the bevel's size
    /// plus soften; 0 with none. A display rule over the settings, not the core's render pad.
    private static func widest(_ style: LayerStyle) -> Double {
        var reaches: [Double] = []
        reaches += style.dropShadows.filter(\.enabled).map { $0.distance + $0.size }
        reaches += style.innerShadows.filter(\.enabled).map { $0.distance + $0.size }
        if let fx = style.satin, fx.enabled { reaches.append(fx.distance + fx.size) }
        if let fx = style.outerGlow, fx.enabled { reaches.append(fx.size) }
        if let fx = style.innerGlow, fx.enabled { reaches.append(fx.size) }
        reaches += style.strokes.filter(\.enabled).map(\.size)
        if let fx = style.bevelEmboss, fx.enabled { reaches.append(fx.size + fx.soften) }
        return reaches.max() ?? 0
    }

    /// A mid-grey anti-aliased rounded square `side` px wide drawn by Core Graphics, as the
    /// STRAIGHT-alpha RGBA8 the core takes; its corner is 7 px at 36 px and scales with it.
    private static func roundedSquare(side: Int) -> RasterImage? {
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let corner = CGFloat(7 * side) / 36
        let drawn: Bool = pixels.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(
                data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8,
                bytesPerRow: side * 4, space: ColorProfile.sRGB,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return false }
            context.setFillColor(CGColor(srgbRed: 0.62, green: 0.64, blue: 0.67, alpha: 1))
            let rect = CGRect(x: 0, y: 0, width: side, height: side)
            context.addPath(CGPath(roundedRect: rect, cornerWidth: corner, cornerHeight: corner,
                                   transform: nil))
            context.fillPath()
            return true
        }
        guard drawn else { return nil }
        // Un-premultiply the anti-aliased edge.
        for at in stride(from: 0, to: pixels.count, by: 4) {
            let alpha = Int(pixels[at + 3])
            guard alpha > 0, alpha < 255 else { continue }
            for channel in 0..<3 {
                pixels[at + channel] = UInt8(min(255, (Int(pixels[at + channel]) * 255 + alpha / 2) / alpha))
            }
        }
        return RasterImage.from(rgba: pixels, width: side, height: side)
    }
}
