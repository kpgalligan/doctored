import AppKit

/// Color Range's coverage preview source: the captured document reduced to the
/// coverage well's pixel size, so a preview computes over at most 500 × 376
/// pixels instead of the whole canvas. Apply never reads it: the selection is
/// always computed on the captured full-size document.
///
/// 8 bits: the captured projection resized bilinearly, as a one-layer document
/// carrying the captured document's profile (the Lab distances are measured in
/// it). Higher depths: the typed document resized bilinearly, whose composite
/// the native selection kind reads.
struct ColorRangePreviewSource {
    let doc: RasterDocument
    /// The reduced projection at 8 bits; nil for a typed document.
    let source: RasterImage?
    let width: Int
    let height: Int

    /// The canvas fitted inside twice the well (`SelectionPreviewView.size`,
    /// a 2x backing's pixels) at its exact aspect; nil when it already fits.
    static func size(width: Int, height: Int) -> (width: Int, height: Int)? {
        let limitWidth = Int(SelectionPreviewView.size.width * 2)
        let limitHeight = Int(SelectionPreviewView.size.height * 2)
        guard width > 0, height > 0, width > limitWidth || height > limitHeight else { return nil }
        if width * limitHeight >= height * limitWidth {
            let reduced = Int((Double(height) * Double(limitWidth) / Double(width)).rounded())
            return (limitWidth, max(1, reduced))
        }
        let reduced = Int((Double(width) * Double(limitHeight) / Double(height)).rounded())
        return (max(1, reduced), limitHeight)
    }

    /// Off main (the sheet's `ProxySourceLoader`).
    init(capture: SelectionCapture, width: Int, height: Int) throws {
        if capture.doc.isHighDepth {
            guard let reduced = try capture.doc.resized(w: width, h: height, filter: DR_FILTER_BILINEAR) else {
                throw DoctoredCoreError(message: "Could not reduce the document for the coverage preview.")
            }
            doc = reduced
            source = nil
        } else {
            guard let image = capture.source?.resized(w: width, h: height, filter: DR_FILTER_BILINEAR),
                  var reduced = RasterDocument.from(image: image) else {
                throw DoctoredCoreError(message: "Could not reduce the image for the coverage preview.")
            }
            if let profile = capture.doc.iccProfile, profile != reduced.iccProfile,
               let assigned = try reduced.assigningProfile(profile) {
                reduced = assigned
            }
            doc = reduced
            source = image
        }
        self.width = width
        self.height = height
    }

    /// `parameters` for this reduced canvas: each Localized point mapped onto
    /// it. Range % is a share of the longer side, so it stays as it is.
    func scaled(_ parameters: ColorRangeParameters, canvasWidth: Int, canvasHeight: Int) -> ColorRangeParameters {
        var scaled = parameters
        scaled.points = parameters.points.map { point in
            guard point.count == 2, canvasWidth > 0, canvasHeight > 0 else { return point }
            return [min(width - 1, point[0] * width / canvasWidth),
                    min(height - 1, point[1] * height / canvasHeight)]
        }
        return scaled
    }
}

/// What the sheet's loader builds: a reduced source, or nil when reducing
/// failed (the preview then computes at full size).
struct ColorRangePreviewBuild {
    let source: ColorRangePreviewSource?
}
