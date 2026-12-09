import AppKit

// The canvas's transparency checkerboard at fractional zooms. The case renders the canvas's own
// `draw(_:)` into a bitmap context whose CTM maps one image pixel to 2 × magnification device
// pixels (a 2x backing), so the device grid is the probe's, not the screen's.

/// One render's verdict: pixels that are neither checker colour, and runs of a colour (along rows
/// and columns, the clipped first and last of each excluded) that are not one square long.
private struct CheckerRender {
    let seams: Int
    let badRuns: Int
    let runs: Int
    let lengths: [Int: Int]
}

/// Draws `canvas` for the 200 × 150 image-pixel rect at `origin` into a context of 2 × `m` device
/// pixels per image pixel, flipped as the view is, and classifies its pixels by the two commonest.
private func ccRender(_ canvas: ImageCanvasView, magnification m: CGFloat,
                      origin: CGPoint) throws -> CheckerRender {
    canvas.enclosingScrollView?.magnification = m
    let scale = 2 * m
    let width = Int((200 * scale).rounded(.up)), height = Int((150 * scale).rounded(.up))
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width * 4, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
        throw ProbeFailure(description: "checkerboard render context")
    }
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: scale, y: -scale)
    context.translateBy(x: -origin.x, y: -origin.y)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    canvas.draw(CGRect(x: origin.x, y: origin.y, width: 200, height: 150))
    NSGraphicsContext.restoreGraphicsState()
    guard let data = context.data else { throw ProbeFailure(description: "checkerboard render data") }
    let bytes = data.bindMemory(to: UInt8.self, capacity: width * height * 4)
    func code(_ x: Int, _ y: Int) -> UInt32 {
        let p = (y * width + x) * 4
        var value: UInt32 = 0
        for offset in 0..<4 { value = value << 8 | UInt32(bytes[p + offset]) }
        return value
    }
    func distance(_ a: UInt32, _ b: UInt32) -> Int {
        var largest = 0
        for shift: UInt32 in [0, 8, 16, 24] {
            let first = Int((a >> shift) & 255), second = Int((b >> shift) & 255)
            largest = max(largest, abs(first - second))
        }
        return largest
    }
    // The outer one-pixel ring is excluded: the rect's far edges end inside a device pixel.
    var counts: [UInt32: Int] = [:]
    for y in 1..<(height - 1) { for x in 1..<(width - 1) { counts[code(x, y), default: 0] += 1 } }
    let common = counts.sorted { $0.value > $1.value }.prefix(2).map(\.key)
    guard common.count == 2, distance(common[0], common[1]) >= 10 else {
        throw ProbeFailure(description: "the render at \(m) holds no two checker colours: "
                           + "\(counts.count) codes")
    }
    var classes = [Int](repeating: -1, count: width * height)
    var seams = 0
    for y in 1..<(height - 1) {
        for x in 1..<(width - 1) {
            let value = code(x, y)
            let (a, b) = (distance(value, common[0]), distance(value, common[1]))
            if min(a, b) > 2 { seams += 1 }
            classes[y * width + x] = a <= b ? 0 : 1
        }
    }
    let low = Int((20 * m).rounded(.down)), high = Int((20 * m).rounded(.up))
    var lengths: [Int: Int] = [:]
    var badRuns = 0, runs = 0
    func measure(_ line: [Int]) {
        var lengthsHere: [Int] = []
        var current = 0, previous = -2
        for value in line {
            if value == previous { current += 1 } else {
                if current > 0 { lengthsHere.append(current) }
                current = 1
                previous = value
            }
        }
        if current > 0 { lengthsHere.append(current) }
        for length in lengthsHere.dropFirst().dropLast() {
            runs += 1
            lengths[length, default: 0] += 1
            if length != low && length != high { badRuns += 1 }
        }
    }
    for y in 1..<(height - 1) { measure((1..<(width - 1)).map { classes[y * width + $0] }) }
    for x in 1..<(width - 1) { measure((1..<(height - 1)).map { classes[$0 * width + x] }) }
    return CheckerRender(seams: seams, badRuns: badRuns, runs: runs, lengths: lengths)
}

/// "canvas checkerboard seams": a transparent 1000 × 700 document's canvas drawn at 0.6, its fit
/// zoom, 1.0 and 1/3, from image origins (0, 0) and (0.3, 0.7), shows only the two checker colours
/// (none more than 2 codes from both) in squares 20 × magnification device pixels long, rounded
/// either way.
func verifyCanvasCheckerboardSeams() throws {
    let tag = "[canvas checkerboard seams]"
    let width = 1000, height = 700
    guard let image = RasterImage.from(rgba: [UInt8](repeating: 0, count: width * height * 4),
                                       width: width, height: height),
          let document = ImageDocument.makeUntitled(with: image) else {
        throw ProbeFailure(description: "\(tag) fixture allocation")
    }
    document.undoManager?.groupsByEvent = false
    document.updateChangeCount(.changeCleared)
    NSDocumentController.shared.addDocument(document)
    document.makeWindowControllers()
    if let window = document.windowControllers.first?.window {
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.orderFront(nil)
    }
    document.undoManager?.removeAllActions()
    defer { document.close() }
    let controller = try editor(document)
    controller.view.layoutSubtreeIfNeeded()
    controller.zoomToFit()
    let fit = controller.canvas.magnification
    var report: [String] = []
    var failures: [String] = []
    for m in [0.6, fit, 1.0, 1.0 / 3.0] {
        for origin in [CGPoint(x: 0, y: 0), CGPoint(x: 0.3, y: 0.7)] {
            let render = try ccRender(controller.canvas, magnification: m, origin: origin)
            let lengths = render.lengths.sorted { $0.key < $1.key }
                .map { "\($0.key)×\($0.value)" }.joined(separator: " ")
            let zoom = String(format: "%.4f", Double(m)), square = String(format: "%.2f", Double(20 * m))
            let line = "m \(zoom) at (\(origin.x), \(origin.y)): \(render.seams) seam pixels, "
                + "\(render.badRuns) of \(render.runs) runs off \(square) (lengths \(lengths))"
            report.append(line)
            if render.seams > 0 || render.badRuns > 0 { failures.append(line) }
        }
    }
    for line in report { print("\(tag) \(line)") }
    try require(failures.isEmpty, "\(tag) seams or uneven squares: \(failures.joined(separator: "; "))")
    print("PASS: \(tag) two checker colours only, every interior square 20 × magnification device "
          + "pixels long, at 0.6, fit \(String(format: "%.4f", Double(fit))), 1.0 and 1/3")
}
