import AppKit

/// Each loop of `path`: the vertices (moveTo and lineTo points) of every subpath that draws a
/// segment. A lone moveTo (the path's trailing current point after its last close) is no loop.
private func subpathVertices(_ path: NSBezierPath) -> [[CGPoint]] {
    var subpaths: [[CGPoint]] = []
    var points = [NSPoint](repeating: .zero, count: 3)
    for index in 0..<path.elementCount {
        switch path.element(at: index, associatedPoints: &points) {
        case .moveTo: subpaths.append([points[0]])
        case .lineTo: if !subpaths.isEmpty { subpaths[subpaths.count - 1].append(points[0]) }
        default: break
        }
    }
    return subpaths.filter { $0.count > 1 }
}

/// The bounds of `vertices`.
private func vertexBounds(_ vertices: [CGPoint]) -> CGRect {
    guard let first = vertices.first else { return .null }
    return vertices.dropFirst().reduce(CGRect(origin: first, size: .zero)) {
        $0.union(CGRect(origin: $1, size: .zero))
    }
}

/// A mask whose exact contour passes the vertex cap gets an outline retraced on a box-reduced copy
/// (or the bounds rectangle when no reduction traces anything), and its coverage stays exact.
/// (a) A one-pixel checker reduces to box means of 127.5 → 128, so its outline is the canvas
/// rectangle. (b) 32-px tiles, in when (tx + ty) is even, an in-tile 255 with a 0 hole at every
/// even (x, y) and an out-tile 0 with a 255 speck there: its exact edges are about 790,000, and
/// the factor-2 means (191 in, 64 out) trace one loop per in-tile, every vertex on the 32-px grid.
/// (c) One pixel every 4 px reduces to means of 64, under half, so it keeps the bounds outline.
private func verifyRetracedOutlines() throws {
    let width = 512, height = 512
    var checker = [UInt8](repeating: 0, count: width * height)
    for y in 0..<height { for x in 0..<width where (x + y) % 2 == 0 { checker[y * width + x] = 255 } }
    guard let selection = CanvasSelection(shape: .mask(checker), canvasWidth: width, canvasHeight: height) else {
        throw ProbeFailure(description: "Fragmented coverage fixture")
    }
    guard let outline = selection.maskContour else {
        throw ProbeFailure(description: "The one-pixel checker past the vertex cap has no outline "
            + "(simplified \(selection.contourIsSimplified), notice \(selection.outlineNotice ?? "none"))")
    }
    let checkerLoops = subpathVertices(outline)
    try require(selection.contourIsSimplified && checkerLoops.count == 1
                && vertexBounds(checkerLoops[0]) == CGRect(x: 0, y: 0, width: width, height: height),
                "The one-pixel checker's retraced outline is the canvas rectangle: "
                + "\(checkerLoops.count) loops, bounds \(checkerLoops.map(vertexBounds))")
    try require(selection.maskBytes() == checker && selection.maskImage != nil && selection.inverseMaskImage != nil,
                "Contour fallback changes only display geometry, preserving exact coverage and outside dimming")
    let notice = selection.outlineNotice ?? ""
    try require(notice.contains("simplified outline") && notice.contains("coverage remains exact"),
                "A retraced outline says it is simplified and that coverage is exact: \(notice)")

    let tileWidth = 1024, tileHeight = 768, tile = 32
    var tiles = [UInt8](repeating: 0, count: tileWidth * tileHeight)
    var inTiles: Set<[Int]> = []
    for y in 0..<tileHeight {
        for x in 0..<tileWidth {
            let inside = (x / tile + y / tile) % 2 == 0
            if inside { inTiles.insert([x / tile, y / tile]) }
            let speck = x % 2 == 0 && y % 2 == 0
            tiles[y * tileWidth + x] = inside != speck ? 255 : 0
        }
    }
    guard let tiled = CanvasSelection(shape: .mask(tiles), canvasWidth: tileWidth, canvasHeight: tileHeight) else {
        throw ProbeFailure(description: "Speckled tile fixture")
    }
    guard let tileOutline = tiled.maskContour else {
        throw ProbeFailure(description: "The speckled tiles past the vertex cap have no outline "
            + "(simplified \(tiled.contourIsSimplified))")
    }
    let loops = subpathVertices(tileOutline)
    let onGrid = loops.allSatisfy { $0.allSatisfy {
        $0.x.truncatingRemainder(dividingBy: CGFloat(tile)) == 0
            && $0.y.truncatingRemainder(dividingBy: CGFloat(tile)) == 0 } }
    let loopTiles = Set(loops.map { loop -> [Int] in
        let box = vertexBounds(loop)
        guard box.width == CGFloat(tile), box.height == CGFloat(tile) else { return [-1, -1] }
        return [Int(box.minX) / tile, Int(box.minY) / tile]
    })
    try require(tiled.contourIsSimplified && loops.count == inTiles.count && onGrid && loopTiles == inTiles,
                "The speckled tiles' outline is one loop per in-tile on the 32-px grid: \(loops.count) loops "
                + "for \(inTiles.count) in-tiles, on the grid \(onGrid), "
                + "\(loopTiles.intersection(inTiles).count) loops bound an in-tile")
    try require(tiled.maskBytes() == tiles, "The speckled tiles' coverage is unchanged")

    let gridSide = 1024
    var sparse = [UInt8](repeating: 0, count: gridSide * gridSide)
    for y in stride(from: 0, to: gridSide, by: 4) { for x in stride(from: 0, to: gridSide, by: 4) {
        sparse[y * gridSide + x] = 255 } }
    guard let grid = CanvasSelection(shape: .mask(sparse), canvasWidth: gridSide, canvasHeight: gridSide) else {
        throw ProbeFailure(description: "Sparse grid fixture")
    }
    try require(grid.maskContour == nil && grid.contourIsSimplified
                && grid.outlineNotice?.contains("bounds outline") == true && grid.maskBytes() == sparse,
                "A grid whose box means stay under half keeps the bounds outline and exact coverage: "
                + "\(grid.outlineNotice ?? "no notice")")
    print("PASS: past the vertex cap the outline is retraced on box means (the canvas rectangle for a "
          + "one-pixel checker, \(loops.count) tile loops for speckled tiles) or kept as the bounds; "
          + "coverage stays exact")
}

func verifySelectionConstructionBounds() throws {
    try verifyRetracedOutlines()
    guard let simple = CanvasSelection(shape: .mask(Array(repeating: 255, count: 100 * 100)),
                                       canvasWidth: 100, canvasHeight: 100) else {
        throw ProbeFailure(description: "Simple contour fixture")
    }
    try require(!simple.contourIsSimplified && simple.maskContour != nil,
                "Simple masks retain exact contour geometry")
    var parameters = ColorRangeParameters()
    parameters.range = "highlights"
    parameters.lower = .nan
    parameters.tolerance = .nan
    let valid = try parameters.validated()
    try require(JSONSerialization.isValidJSONObject(valid.arguments)
                && valid.arguments["lower"] == nil && valid.arguments["tolerance"] == nil,
                "Changing to a tonal preset ignores and never records invalid disabled fields")
    print("PASS: simple masks keep their exact contour and range presets ignore unused fields")

    let document = try fixture(width: 600, height: 400)
    defer { document.close() }
    let capture = try SelectionCapture(document: document, needsSource: false)
    let newSelection = CanvasSelection(shape: .rect(CGRect(x: 1, y: 1, width: 4, height: 4)),
                                      canvasWidth: 600, canvasHeight: 400)
    // The worker queue is held (capped at 10 s) ahead of the feather's `WorkerTask`, and the
    // first tick inside `BackgroundWork.wait` changes the selection and only then releases it.
    // The queue is serial, so the feather cannot even start before main has changed the
    // selection inside the wait, however fast the kernel is; the refusal can only come from the
    // stale check after the wait. A wait that never services the run loop still fails, after the
    // cap. The same hold as `jobs-probe/transforms.swift`'s transform commit.
    var serviced = false
    let hold = DispatchSemaphore(value: 0)
    let timer = Timer.scheduledTimer(withTimeInterval: 0.001, repeats: true) { timer in
        guard BackgroundWork.isWaiting else { return }
        serviced = true
        document.setCanvasSelection(newSelection)
        timer.invalidate()
        hold.signal()
    }
    RunLoop.main.add(timer, forMode: .modalPanel)
    defer { timer.invalidate(); hold.signal() }
    BackgroundWork.queue.async { _ = hold.wait(timeout: .now() + 10) }
    do {
        try capture.commit(.rect(CGRect(x: 30, y: 30, width: 200, height: 180)),
                           in: document, name: "Feather stale test", feather: 25)
        throw ProbeFailure(description: "Feather committed across changed selection")
    } catch is DoctoredCoreError {}
    try require(serviced && document.canvasSelection?.bounds.width == 4 && !BackgroundWork.occupied,
                "Nonzero selection feather runs off-main and refuses its stale result after servicing newer input")
    print("PASS: feathered selection construction uses responsive bounded work and preserves a newer selection")
}
