import AppKit

/// The role a document's Background mark gives its bottom layer (the core's
/// `doc_background`): set only by a PSD import, from the file's own record 0.
enum BackgroundRole: Int32 {
    /// The file's Background layer.
    case background = 1
    /// An ordinary bottom layer: never the Background a Deep knockout punches
    /// to, whatever its shape.
    case ordinary = 2

    /// The `get_document` spelling.
    var name: String {
        switch self {
        case .background: return "background"
        case .ordinary: return "ordinary"
        }
    }
}

extension RasterDocument {
    /// The role of entry 0, or nil when no mark applies to it and D5's
    /// structural rule decides (`hasQualifyingBackground`).
    var backgroundRole: BackgroundRole? {
        let code = precision.map { dr_precision_doc_background_role($0.ptr) }
            ?? dr_doc_background_role(ptr)
        return BackgroundRole(rawValue: code)
    }

    /// Whether a geometry edit's Background fill (a crop past the canvas, a coloured Canvas
    /// Size) would pad entry 0: the core's record-0 clauses (`doc_crop_extend`), which also ask
    /// that every pixel be opaque, so the host never re-derives them. It scans entry 0 once.
    var padsBackground: Bool {
        precision.map { dr_precision_doc_pads_background($0.ptr) } ?? dr_doc_pads_background(ptr)
    }
}
