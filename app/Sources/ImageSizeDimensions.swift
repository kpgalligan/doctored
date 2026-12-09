import Foundation

enum ImageSizeUnit: Int, CaseIterable {
    case pixels = 0
    case percent = 1

    var title: String {
        switch self {
        case .pixels: return "Pixels"
        case .percent: return "Percent"
        }
    }
}

enum ImageSizeAxis {
    case width
    case height
}

/// Why Image Size refuses one edit: a side outside 1 … `PrintSize.maxPixelsPerAxis`
/// (or a value that names no side), or a size past `RasterImage.maxResizePixels`.
/// Each message is one short line, the longest 33 characters (about 238 pt in
/// `DS.mono(12)`), inside the grid's 258 pt value column, as Canvas Size's is.
enum ImageSizeRefusal: Equatable {
    case side(ImageSizeAxis)
    case area

    var message: String {
        switch self {
        case .side(let axis):
            let bound = PrintSize.maxPixelsPerAxis
                .formatted(.number.locale(Locale(identifier: "en_US")))
            return "New \(axis == .width ? "width" : "height") must be 1 to \(bound) px"
        case .area:
            return "New size must be at most \(RasterImage.maxResizePixels / 1_000_000) MP"
        }
    }
}

/// Checked dimension conversion for Image > Image Size. The sheet keeps the
/// resolved integer result in `PrintSize`; this type only converts one edit.
enum ImageSizeDimensions {
    static func displayedValue(
        pixels: Int, originalPixels: Int, unit: ImageSizeUnit
    ) -> Double {
        switch unit {
        case .pixels:
            return Double(pixels)
        case .percent:
            guard originalPixels > 0 else { return .nan }
            return Double(pixels) * 100 / Double(originalPixels)
        }
    }

    static func resolve(
        value: Double, axis: ImageSizeAxis, unit: ImageSizeUnit,
        original: (width: Int, height: Int),
        current: (width: Int, height: Int), lockAspect: Bool
    ) -> (width: Int, height: Int)? {
        guard let result = proposed(value: value, axis: axis, unit: unit, original: original,
                                    current: current, lockAspect: lockAspect),
              let width = checkedPixels(result.width),
              let height = checkedPixels(result.height),
              width <= PrintSize.maxPixelsPerAxis,
              height <= PrintSize.maxPixelsPerAxis,
              Int64(width) * Int64(height) <= Int64(RasterImage.maxResizePixels)
        else { return nil }
        return (width, height)
    }

    /// Why `resolve` answers no size for the same arguments, `value` nil when
    /// the field does not parse; nil exactly when it answers one. A value
    /// that names no side refuses its own axis; a side outside the per-axis
    /// bound refuses that side, width first; anything else is the area cap.
    static func refusal(
        value: Double?, axis: ImageSizeAxis, unit: ImageSizeUnit,
        original: (width: Int, height: Int),
        current: (width: Int, height: Int), lockAspect: Bool
    ) -> ImageSizeRefusal? {
        guard let value, let result = proposed(value: value, axis: axis, unit: unit,
                                               original: original, current: current,
                                               lockAspect: lockAspect)
        else { return .side(axis) }
        guard let width = checkedPixels(result.width), width <= PrintSize.maxPixelsPerAxis else {
            return .side(.width)
        }
        guard let height = checkedPixels(result.height), height <= PrintSize.maxPixelsPerAxis else {
            return .side(.height)
        }
        guard Int64(width) * Int64(height) <= Int64(RasterImage.maxResizePixels) else {
            return .area
        }
        return nil
    }

    /// The unrounded size one edit asks for, or nil when the value or the
    /// sizes cannot name one: not finite, not positive, or fractional in
    /// Pixels. `resolve` and `refusal` share it, so they cannot disagree.
    private static func proposed(
        value: Double, axis: ImageSizeAxis, unit: ImageSizeUnit,
        original: (width: Int, height: Int),
        current: (width: Int, height: Int), lockAspect: Bool
    ) -> (width: Double, height: Double)? {
        guard value.isFinite, value > 0,
              original.width > 0, original.height > 0,
              current.width > 0, current.height > 0 else { return nil }

        switch unit {
        case .pixels:
            guard value.rounded(.towardZero) == value else { return nil }
            if lockAspect {
                switch axis {
                case .width:
                    return (value, value * Double(original.height) / Double(original.width))
                case .height:
                    return (value * Double(original.width) / Double(original.height), value)
                }
            }
            return axis == .width
                ? (value, Double(current.height))
                : (Double(current.width), value)
        case .percent:
            let scale = value / 100
            let width = Double(original.width) * scale
            let height = Double(original.height) * scale
            if lockAspect { return (width, height) }
            return axis == .width
                ? (width, Double(current.height))
                : (Double(current.width), height)
        }
    }

    private static func checkedPixels(_ value: Double) -> Int? {
        guard value.isFinite, value > 0 else { return nil }
        let rounded = value.rounded(.toNearestOrAwayFromZero)
        // Positive percentages always resolve to at least one pixel. Pixel
        // input is integral before it reaches this helper, so it is unchanged.
        let bounded = max(1, rounded)
        guard bounded <= Double(PrintSize.maxPixelsPerAxis) else { return nil }
        return Int(bounded)
    }
}
