import AppKit

// "contact sheet file cells": a contact sheet's file cells are reduced to their cell as they open
// (`ContactSheetFileCell`), so a folder is charged by its largest file rather than by the sum of
// its files. Three independent sub-checks, each collecting its own failure: (1) under the 2 GiB
// pin, `contact_sheet_from_sources` over five white 8000×6000 PNGs builds a 1104×608 sheet of 5
// cells whose compose plan is `composeScratch` over a 256×192 largest cell, and no 8000×6000
// document is left alive (refused before: the built cells' full size plus the next open's charge
// passed the limit at the fourth file); (2) `ContactSheet.build` over an sRGB, a Display P3, a
// translucent and a small PNG makes 256×171, 146×256, 256×256 and 100×80 one-layer 8-bit cells
// whose sheet equals, byte for byte, the compose over the full-size opens (the pipeline before
// the reduction), with the worker free and no step; (3) the host still heic8.heic in a 32×32 cell
// is a 32×24 cell, not its own 64×48. Every verdict is a count, a size or a byte, never a time.

/// Straight RGBA8 of a `width`×`height` busy pattern with the alpha `alpha` gives.
private func cscfPattern(_ width: Int, _ height: Int, alpha: (Int, Int) -> UInt8) -> [UInt8] {
    var bytes = [UInt8](repeating: 0, count: width * height * 4)
    for y in 0..<height {
        for x in 0..<width {
            let p = (y * width + x) * 4
            bytes[p] = UInt8((x * 7 + y * 3) % 256)
            bytes[p + 1] = UInt8(((x * 5) ^ (y * 11)) % 256)
            bytes[p + 2] = UInt8((x + y * 2) % 256)
            bytes[p + 3] = alpha(x, y)
        }
    }
    return bytes
}

/// Opaque straight RGBA8 written as a PNG tagged Display P3, through ImageIO.
private func cscfWriteDisplayP3PNG(_ rgba: [UInt8], width: Int, height: Int, to url: URL) throws {
    guard let space = CGColorSpace(name: CGColorSpace.displayP3),
          let provider = CGDataProvider(data: Data(rgba) as CFData),
          let image = CGImage(
            width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
            bytesPerRow: width * 4, space: space,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
            provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent),
          let destination = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString,
                                                            1, nil) else {
        throw ProbeFailure(description: "no Display P3 PNG to write at \(url.path)")
    }
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else {
        throw ProbeFailure(description: "the Display P3 PNG at \(url.path) did not finalize")
    }
}

/// A raster image's straight RGBA8 bytes.
private func cscfBytes(_ image: RasterImage, _ what: String) throws -> [UInt8] {
    guard let bytes = image.withPlateBytes({
        Array(UnsafeBufferPointer(start: $0, count: image.width * image.height * 4))
    }) else {
        throw ProbeFailure(description: "\(what): the sheet has no pixels")
    }
    return bytes
}

/// (1) Five 8000×6000 files under the 2 GiB pin: admitted, charged by one file.
private func cscfAdmission(_ tag: String) throws -> String {
    let folder = try uiCaseFolder("contact-sheet-file-cells-big")
    let first = folder.appendingPathComponent("big-1.png")
    try uiWritePNG([UInt8](repeating: 255, count: 8000 * 6000 * 4), width: 8000, height: 6000,
                   to: first)
    var files = [first]
    for k in 2...5 {
        let copy = folder.appendingPathComponent("big-\(k).png")
        try FileManager.default.copyItem(at: first, to: copy)
        files.append(copy)
    }
    let call = try csSheetCall("contact_sheet_from_sources",
                               ["files": files.map(\.path), "output": ["kind": "document"]],
                               document: nil, "\(tag) five 8000×6000 PNGs")
    defer { call.sheet.close() }
    let reply = call.reply
    try require(reply["cells"] as? Int == 5 && reply["width"] as? Int == 1104
                    && reply["height"] as? Int == 608,
                "\(tag) five 8000×6000 PNGs build a 1104×608 sheet of 5 cells: "
                + "\(reply["cells"] ?? "?") cells, \(reply["width"] ?? "?")×\(reply["height"] ?? "?")")
    let plan = try ContactSheetAdmission.composeScratch(sheetWidth: 1104, sheetHeight: 608,
                                                        largestCellPixels: 256 * 192)
    let replied = (reply["working_memory_plan_bytes"] as? NSNumber)?.uint64Value
    try require(replied == plan,
                "\(tag) the compose plan is composeScratch over a 256×192 largest cell, \(plan): "
                + "\(replied.map { "\($0)" } ?? "none")")
    let live = RasterResources.shared.liveHandleSummary()
    try require(!live.contains("doc8 8000×6000"),
                "\(tag) no 8000×6000 document outlives the build: \(live)")
    return "five 8000×6000 PNGs admitted at 2 GiB (5 cells, 1104×608, plan \(plan))"
}

/// (2) The sheet of reduced file cells is the sheet of their full-size opens.
private func cscfEquality(_ tag: String) throws -> String {
    let folder = try uiCaseFolder("contact-sheet-file-cells-equal")
    let a = folder.appendingPathComponent("a-srgb.png")
    try uiWritePNG(cscfPattern(600, 400) { _, _ in 255 }, width: 600, height: 400, to: a)
    let b = folder.appendingPathComponent("b-p3.png")
    try cscfWriteDisplayP3PNG(cscfPattern(400, 700) { _, _ in 255 }, width: 400, height: 700,
                              to: b)
    let c = folder.appendingPathComponent("c-alpha.png")
    try uiWritePNG(cscfPattern(300, 300) { x, _ in UInt8(x * 255 / 299) }, width: 300,
                   height: 300, to: c)
    let d = folder.appendingPathComponent("d-small.png")
    try uiWritePNG(cscfPattern(100, 80) { _, _ in 255 }, width: 100, height: 80, to: d)
    let urls = [a, b, c, d]
    var layout = ContactSheetLayout.defaults
    layout.captions = false

    var built: ContactSheetBuild?
    let steps = try uiRecorded { built = try ContactSheet.build(.files(urls), layout: layout) }
    guard let built else { throw ProbeFailure(description: "\(tag) the build made no sheet") }
    let sizes = built.cells.map { "\($0.source.width)×\($0.source.height)" }
    try require(sizes == ["256×171", "146×256", "256×256", "100×80"],
                "\(tag) the file cells are reduced to 256×171, 146×256, 256×256 and 100×80: "
                + "\(sizes)")
    for (cell, url) in zip(built.cells, urls) {
        try require(cell.source.precision == nil && cell.source.layerCount == 1,
                    "\(tag) \(url.lastPathComponent)'s cell is 8-bit with one layer: precision "
                    + "\(cell.source.precision != nil), \(cell.source.layerCount) layers")
    }
    try require(!BackgroundWork.occupied && BackgroundWork.scratchEstimate == 0,
                "\(tag) the build released the worker slot and its scratch")
    try require(steps.isEmpty, "\(tag) the build records no step: \(steps.map(\.tool))")

    let reference = try RasterExport.contactSheetCompose(
        request: layout.requestJSON, sources: try urls.map { try RasterDocument.open(url: $0) },
        captions: [])
    let mine = try cscfBytes(built.sheet, "\(tag) the built sheet")
    let theirs = try cscfBytes(reference, "\(tag) the full-size compose")
    try require(built.sheet.width == reference.width && built.sheet.height == reference.height
                    && mine == theirs,
                "\(tag) the sheet of reduced cells equals the compose of the full-size opens byte "
                + "for byte: \(built.sheet.width)×\(built.sheet.height) vs "
                + "\(reference.width)×\(reference.height)")
    return "4 PNGs reduced to \(sizes.joined(separator: ", ")), sheet "
        + "\(built.sheet.width)×\(built.sheet.height) byte-identical to the full-size compose"
}

/// (3) A host still is reduced too: heic8.heic in a 32×32 cell.
private func cscfHostStill(_ tag: String) throws -> String {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let still = root.appendingPathComponent("core/tests/fixtures/host_stills_opaque/heic8.heic")
    try require(FileManager.default.fileExists(atPath: still.path),
                "\(tag) fixture missing at \(still.path)")
    guard case .hostStill = ContactSheetFileCell.route(still) else {
        throw ProbeFailure(description: "\(tag) heic8.heic does not route as a host still")
    }
    var small = ContactSheetLayout.defaults
    small.cellWidth = 32
    small.cellHeight = 32
    let cells = try ContactSheet.build(.files([still]), layout: small).cells
    try require(cells.count == 1, "\(tag) one HEIC builds one cell: \(cells.count)")
    let cell = cells[0].source
    try require(cell.width == 32 && cell.height == 24,
                "\(tag) heic8.heic in a 32×32 cell is a 32×24 cell: \(cell.width)×\(cell.height)")
    try require(cell.precision == nil && cell.layerCount == 1 && !cell.hasRetainedSource(0),
                "\(tag) the host still's cell is an 8-bit raster of one layer with no retained "
                + "source: precision \(cell.precision != nil), \(cell.layerCount) layers")
    return "heic8.heic (64×48) is a 32×24 cell in a 32×32 layout"
}

/// "contact sheet file cells" (module doc).
func verifyContactSheetFileCells() throws {
    let tag = "[contact sheet file cells]"
    let checks: [(String, (String) throws -> String)] = [
        ("admission", cscfAdmission), ("equality", cscfEquality), ("host still", cscfHostStill),
    ]
    var failures: [String] = []
    var passed: [String] = []
    for (name, check) in checks {
        do { passed.append(try check(tag)) } catch {
            failures.append("(\(name)) \(String(describing: error))")
        }
    }
    try require(failures.isEmpty, failures.joined(separator: " ;; "))
    print("PASS: \(tag) \(passed.joined(separator: "; "))")
}
