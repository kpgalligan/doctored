import AppKit

/// The transparency checkerboard under the image: squares of `checkerSquare`
/// image pixels, so they scale with the zoom, drawn as rectangles whose edges
/// fall on device pixels. A pattern tile drawn at a fractional zoom puts its
/// tile edges between device pixels, where the partly covered pixels blend into
/// a hairline at every tile; device-rounded edges leave each pixel one checker
/// colour or the other.
extension ImageCanvasView {
    static let checkerSquare: CGFloat = 10

    /// Fills `rect` (image pixels, the view's flipped space) with the
    /// checkerboard. Square (0, 0) is `DS.checkerA`: the rect is filled with A,
    /// then one path of the odd columns and the odd rows is filled with B
    /// even-odd (a square in exactly one of them is B), antialiasing off and
    /// clipped to `rect`. Below one device pixel a square has no edges to
    /// place, so the rect stays A.
    static func drawCheckerboard(_ rect: CGRect, in context: CGContext) {
        guard !rect.isEmpty else { return }
        context.saveGState()
        defer { context.restoreGState() }
        context.setFillColor(DS.checkerA.cgColor)
        context.fill(rect)
        let device = context.convertToDeviceSpace(CGSize(width: checkerSquare, height: checkerSquare))
        guard abs(device.width) >= 1, abs(device.height) >= 1 else { return }
        // An edge at image coordinate `value`, moved to the nearest device pixel boundary.
        func snappedX(_ value: CGFloat) -> CGFloat {
            let point = context.convertToDeviceSpace(CGPoint(x: value, y: 0))
            return context.convertToUserSpace(CGPoint(x: point.x.rounded(), y: point.y)).x
        }
        func snappedY(_ value: CGFloat) -> CGFloat {
            let point = context.convertToDeviceSpace(CGPoint(x: 0, y: value))
            return context.convertToUserSpace(CGPoint(x: point.x, y: point.y.rounded())).y
        }
        let firstColumn = Int((rect.minX / checkerSquare).rounded(.down))
        let lastColumn = Int((rect.maxX / checkerSquare).rounded(.up))
        let firstRow = Int((rect.minY / checkerSquare).rounded(.down))
        let lastRow = Int((rect.maxY / checkerSquare).rounded(.up))
        let top = snappedY(CGFloat(firstRow) * checkerSquare)
        let bottom = snappedY(CGFloat(lastRow) * checkerSquare)
        let left = snappedX(CGFloat(firstColumn) * checkerSquare)
        let right = snappedX(CGFloat(lastColumn) * checkerSquare)
        let path = CGMutablePath()
        for column in firstColumn..<lastColumn where column & 1 == 1 {
            let x0 = snappedX(CGFloat(column) * checkerSquare)
            let x1 = snappedX(CGFloat(column + 1) * checkerSquare)
            path.addRect(CGRect(x: min(x0, x1), y: min(top, bottom),
                                width: abs(x1 - x0), height: abs(bottom - top)))
        }
        for row in firstRow..<lastRow where row & 1 == 1 {
            let y0 = snappedY(CGFloat(row) * checkerSquare)
            let y1 = snappedY(CGFloat(row + 1) * checkerSquare)
            path.addRect(CGRect(x: min(left, right), y: min(y0, y1),
                                width: abs(right - left), height: abs(y1 - y0)))
        }
        context.setShouldAntialias(false)
        context.clip(to: rect)
        context.addPath(path)
        context.setFillColor(DS.checkerB.cgColor)
        context.fillPath(using: .evenOdd)
    }
}
