import Foundation

/// File ▸ Export As's items: each raster item opens the export sheet scoped to one format, and
/// Other… to the formats the submenu does not name. The scope decides which formats the sheet
/// lists, which bit depths it offers for each and where it starts. The core owns every range and
/// cross-field rule (`core/src/doc_export.rs`); these facts only keep the sheet from offering a
/// combination it would refuse.
enum ExportScope: Equatable {
    case format(ExportFormat)
    case other

    /// Order is the submenu's and the persisted shortcut identity (tag = index + 1): append only.
    static let menuFormats: [ExportFormat] = [.jpeg, .png, .webp, .gif, .heic, .avif, .tiff]
    static let otherFormats: [ExportFormat] = [.bmp, .jxl, .exr, .hdr]

    /// Tags 1…7 name `menuFormats`; every other tag (Other…'s 0, a nil or non-menu sender) is
    /// `.other`.
    init(menuTag: Int) {
        if Self.menuFormats.indices.contains(menuTag - 1) {
            self = .format(Self.menuFormats[menuTag - 1])
        } else {
            self = .other
        }
    }

    /// The scope whose sheet lists `format`: its own item when the submenu names it, else
    /// Other… (File ▸ Export Again).
    init(containing format: ExportFormat) {
        self = Self.menuFormats.contains(format) ? .format(format) : .other
    }

    var menuTag: Int {
        switch self {
        case .format(let format): return (Self.menuFormats.firstIndex(of: format) ?? -1) + 1
        case .other: return 0
        }
    }

    var sheetTitle: String {
        switch self {
        case .format(let format): return "Export as \(format.menuName)"
        case .other: return "Export"
        }
    }

    /// The formats the sheet lists for `source`. OpenEXR and Radiance hold float RGB samples
    /// only: a 32-bit Grayscale document is float too, but the core keeps gray only in PNG,
    /// TIFF and JPEG, and a 32-bit export keeps the document profile, so neither is offered there.
    func formats(for source: RasterDocument) -> [ExportFormat] {
        switch self {
        case .format(let format): return [format]
        case .other:
            let floatRGB = source.isFloat && !source.isGray
            return Self.otherFormats.filter { !$0.isFloatOnly || floatRGB }
        }
    }
}

extension ExportFormat {
    /// The name the Export As submenu, the sheet's title and Quick Export's title use.
    var menuName: String {
        switch self {
        case .png: return "PNG"
        case .jpeg: return "JPEG"
        case .tiff: return "TIFF"
        case .bmp: return "BMP"
        case .gif: return "GIF"
        case .webp: return "WebP"
        case .heic: return "HEIC"
        case .avif: return "AVIF"
        case .jxl: return "JPEG XL"
        case .exr: return "OpenEXR"
        case .hdr: return "Radiance HDR"
        }
    }

    /// The lossy formats, which take the quality dial. JPEG XL and WebP are written lossless.
    var takesQuality: Bool { self == .jpeg || self == .heic || self == .avif }

    /// The depths this format can deliver from `source`, ascending and never empty. A byte
    /// document has only its 8 bits. OpenEXR and Radiance exist only at 32 bits; PNG, TIFF, HEIC
    /// and AVIF take 16; 32 is TIFF's from any float document (a 32-bit Grayscale TIFF included)
    /// and HEIC's (the HDR photo) from a float RGB one. AVIF never offers 32: no HDR AVIF encoder
    /// exists on this system (`HostImageEncoder.hdrAVIFUnavailable`).
    func bitDepths(for source: RasterDocument) -> [Int] {
        guard source.precision != nil else { return [8] }
        switch self {
        case .exr, .hdr: return [32]
        case .png, .avif: return [8, 16]
        case .tiff: return source.isFloat ? [8, 16, 32] : [8, 16]
        case .heic: return source.isFloat && !source.isGray ? [8, 16, 32] : [8, 16]
        case .jpeg, .bmp, .gif, .webp, .jxl: return [8]
        }
    }
}

extension ExportSettings {
    /// Where File ▸ Export As's item `scope` starts on `document`: the document's own defaults
    /// (`defaults(for:)`), moved to the scope's format with the depth and profile that format
    /// wants for the document's colour mode, then `fitted`.
    static func defaults(for document: ImageDocument, scope: ExportScope) -> ExportSettings {
        var settings = defaults(for: document)
        guard let source = document.doc else { return settings }
        let listed = scope.formats(for: source)
        let format: ExportFormat
        switch scope {
        case .format(let only): format = only
        case .other:
            format = listed.contains(settings.format) ? settings.format
                : listed.contains(.exr) ? .exr : .bmp
        }
        settings.format = format
        // The depth the document's colour mode wants in this format, first match; `fitted`
        // then takes the nearest one the format can deliver.
        if source.isGray || source.isDuotone {
            settings.bitDepth = GrayDocument.defaultBitDepth(source, format: format)
        } else if source.isFloat {
            settings.bitDepth = 32
        } else if source.isCmyk {
            let declared = (source.precision?.cmykInfo()?["depth"] as? Int) ?? 16
            settings.bitDepth = format == .tiff ? declared : 8
        } else if source.isLab || source.isBitmap || source.isIndexed {
            settings.bitDepth = 8
        } else if source.precision != nil {
            settings.bitDepth = document.exportBitDepth
        } else {
            settings.bitDepth = 8
        }
        // Gray stays gray only in PNG, TIFF and JPEG, and a Bitmap document keeps its 1-bit
        // plane only in its kept formats (JPEG goes through 8-bit Grayscale); every other
        // format converts to sRGB.
        if source.isGray && !source.isDuotone && ![.png, .tiff, .jpeg].contains(format) {
            settings.profile = .srgb
        } else if source.isBitmap && !BitmapDocument.keptFormats.contains(format)
                    && format != .jpeg {
            settings.profile = .srgb
        }
        return settings.fitted(to: source)
    }

    /// Where File ▸ Export Again starts on `document` from the recorded `last`: the scope that
    /// lists its format, and `last` itself, except that a format this document cannot deliver
    /// there (an OpenEXR record, an 8-bit document now) starts at the scope's defaults, and a
    /// colour-mode document takes the depth and profile its mode wants from those defaults.
    static func repeating(_ last: ExportSettings, for document: ImageDocument)
        -> (scope: ExportScope, settings: ExportSettings) {
        let scope = ExportScope(containing: last.format)
        guard let source = document.doc, scope.formats(for: source).contains(last.format) else {
            return (scope, defaults(for: document, scope: scope))
        }
        var settings = last
        if source.isGray || source.isDuotone || source.isBitmap || source.isIndexed
            || source.isLab || source.isCmyk {
            let fresh = defaults(for: document, scope: scope)
            settings.bitDepth = fresh.bitDepth
            settings.profile = fresh.profile
        }
        return (scope, settings.fitted(to: source))
    }

    /// These settings with the pins the core's request validation implies for `source`, in one
    /// place: the depth is the nearest one the format delivers (the highest at or below the
    /// asked depth, else the lowest); only a typed 8-bit export dithers, and a kept-CMYK JPEG or
    /// TIFF never does; a 32-bit export writes the document profile unsharpened; half samples
    /// are a 32-bit TIFF's or OpenEXR's; the HDR encoding is a 32-bit HEIC's.
    func fitted(to source: RasterDocument) -> ExportSettings {
        var next = self
        let depths = format.bitDepths(for: source)
        next.bitDepth = depths.last { $0 <= bitDepth } ?? depths.first ?? 8
        if next.bitDepth == 32 {
            next.profile = .document
            next.sharpen = nil
        }
        let keepsCmyk = source.isCmyk && next.profile == .document
            && (next.format == .jpeg || next.format == .tiff)
        if next.bitDepth != 8 || source.precision == nil || keepsCmyk {
            next.dither = "none"
        }
        if !(next.bitDepth == 32 && (next.format == .tiff || next.format == .exr)) {
            next.floatSamples = .f32
        }
        next.hdrEncoding = next.bitDepth == 32 && next.format == .heic
            ? (hdrEncoding ?? .gainMap) : nil
        return next
    }
}
