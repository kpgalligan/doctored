import AppKit

/// Quick Mask's rubylith as Select ▸ Quick Mask Options… sets it: a colour, an opacity and the
/// side it marks. DISPLAY only: the mode's strokes, fills and coverage never read it, so Selected
/// Areas changes the overlay's alpha source and nothing a Brush or Eraser stroke does.
///
/// An app-wide view preference stored flat in `ViewToolOptions` (`quickMaskColor`,
/// `quickMaskOpacity`, `quickMaskMarksSelected`) and pushed into the canvas through
/// `CanvasChromeSettings`: no undo, no dirty flag, no Action step and no MCP twin (app/CLAUDE.md's
/// view-preference exemption).
struct QuickMaskTint: Equatable {
    /// `NSColor.systemRed`'s sRGB value in the light appearance, the tint the mode drew there (the
    /// dark appearance drew `#FF453A`).
    static let defaultColorHex = "#FF3B30"
    static let defaultOpacityPercent = 50.0
    /// `defaultColorHex`'s bytes, for a stored colour that does not parse.
    private static let defaultRGB: (UInt8, UInt8, UInt8) = (0xFF, 0x3B, 0x30)

    var red: UInt8
    var green: UInt8
    var blue: UInt8
    /// 0…1.
    var opacity: Double
    /// Color Indicates: false Masked Areas (the unselected area), true Selected Areas.
    var marksSelected: Bool

    /// The defaults: the red at 50 % over the masked area.
    init() {
        (red, green, blue) = Self.defaultRGB
        opacity = Self.defaultOpacityPercent / 100
        marksSelected = false
    }

    /// `opacity` clamped to 0…1; a non-finite one takes the default.
    init(red: UInt8, green: UInt8, blue: UInt8, opacity: Double, marksSelected: Bool) {
        self.red = red
        self.green = green
        self.blue = blue
        self.opacity = opacity.isFinite
            ? min(max(opacity, 0), 1) : Self.defaultOpacityPercent / 100
        self.marksSelected = marksSelected
    }

    /// The stored preference: an unparsable colour takes the default colour, and the percent is
    /// clamped to 0…100 (a non-finite one takes the default), whatever an older blob holds.
    init(view: ViewToolOptions) {
        let rgb = TextLayer.color(fromHex: view.quickMaskColor).map(Self.bytes) ?? Self.defaultRGB
        let percent = view.quickMaskOpacity.isFinite
            ? min(max(view.quickMaskOpacity, 0), 100) : Self.defaultOpacityPercent
        self.init(red: rgb.0, green: rgb.1, blue: rgb.2, opacity: percent / 100,
                  marksSelected: view.quickMaskMarksSelected)
    }

    func write(to view: inout ViewToolOptions) {
        view.quickMaskColor = RasterImage.hexString((r: red, g: green, b: blue, a: 255))
        view.quickMaskOpacity = opacity * 100
        view.quickMaskMarksSelected = marksSelected
    }

    /// The colour, opaque, in sRGB: the sheet's well.
    var color: NSColor {
        NSColor(srgbRed: CGFloat(red) / 255, green: CGFloat(green) / 255,
                blue: CGFloat(blue) / 255, alpha: 1)
    }

    /// The overlay's fill: the colour in sRGB at `opacity`; the alpha source scales it per pixel.
    var fillColor: CGColor {
        CGColor(srgbRed: CGFloat(red) / 255, green: CGFloat(green) / 255,
                blue: CGFloat(blue) / 255, alpha: CGFloat(opacity))
    }

    /// The overlay's per-pixel alpha from the mode's byte coverage: its complement for Masked
    /// Areas (the unselected area tinted), the coverage itself for Selected Areas.
    func alphaSource(_ coverage: [UInt8]) -> [UInt8] {
        marksSelected ? coverage : PlaneAlgebra.inverted(coverage)
    }

    /// `color`'s sRGB bytes; the default colour's for one with no sRGB form. The picker can hand
    /// back a colour whose sRGB components fall outside 0…1, so each is clamped before the byte
    /// conversion (`ChannelOptionsSheetController`'s rule).
    static func bytes(_ color: NSColor) -> (UInt8, UInt8, UInt8) {
        guard let srgb = color.usingColorSpace(.sRGB) else { return defaultRGB }
        let byte: (CGFloat) -> UInt8 = { UInt8((min(max($0, 0), 1) * 255).rounded()) }
        return (byte(srgb.redComponent), byte(srgb.greenComponent), byte(srgb.blueComponent))
    }
}
