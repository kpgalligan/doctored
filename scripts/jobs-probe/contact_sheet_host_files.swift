import AppKit

// "contact sheet host files": a contact sheet's file cells open HEIC, JPEG XL, AVIF, JPEG 2000 and
// camera RAW files through File ▸ Open's decodes (`ContactSheetFileCell`). A folder of a PNG, five
// host stills, a camera RAW and an SVG expands to eight files with the SVG left out; `build` makes
// eight 8-bit one-layer cells with no retained source under ONE delayed "Contact Sheet" panel (the
// camera cell reduced to its cell), the lossless encodes matching the PNG's cell; the dialog's
// Files… and `contact_sheet_from_sources` agree; a folder holding only an SVG is refused with
// `ContactSheet.noFilesRefusal`; an unreadable HEIC is refused by name. The stills are the
// repository's `core/tests/fixtures/host_stills_opaque` and the camera file is `develop.dng`
// (`raw_fixtures.py`). Every verdict is a count, a state or a pixel, never a time; the Files… open
// panel itself is never shown (`useFiles` is its completion).

/// Straight RGBA8 of a cell's layer 0.
private func cshfPixels(_ source: RasterDocument, _ what: String) throws -> [UInt8] {
    guard let image = source.layerCanvasImage(0),
          let bytes = image.withPlateBytes({
              Array(UnsafeBufferPointer(start: $0, count: image.width * image.height * 4))
          }) else {
        throw ProbeFailure(description: "\(what): the cell has no pixels")
    }
    return bytes
}

/// The largest RGB difference between two RGBA8 buffers, or nil when their lengths or any
/// alpha differ.
private func cshfMaxRGB(_ a: [UInt8], _ b: [UInt8]) -> Int? {
    guard a.count == b.count else { return nil }
    var worst = 0
    for p in stride(from: 0, to: a.count, by: 4) {
        guard a[p + 3] == b[p + 3] else { return nil }
        for c in 0..<3 { worst = max(worst, abs(Int(a[p + c]) - Int(b[p + c]))) }
    }
    return worst
}

/// The dialog's message line, by reflection (`csSummary`'s way).
private func cshfMessage(_ sheet: ContactSheetSheetController, _ what: String) throws
    -> NSTextField
{
    guard let message = Mirror(reflecting: sheet).children
        .first(where: { $0.label == "message" })?.value as? NSTextField else {
        throw ProbeFailure(description: "\(what): the dialog has no message field")
    }
    return message
}

/// `url` with its symlinks resolved, so a listing's path compares with the folder's.
private func cshfPath(_ url: URL) -> String {
    url.resolvingSymlinksInPath().standardizedFileURL.path
}

/// "contact sheet host files" (module doc).
func verifyContactSheetHostFiles() throws {
    let tag = "[contact sheet host files]"
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let stills = root.appendingPathComponent("core/tests/fixtures/host_stills_opaque")
    let camera = try developFixture("develop.dng")
    let sources: [(String, URL)] = [
        ("a-source8.png", stills.appendingPathComponent("source8.png")),
        ("b-heic8.heic", stills.appendingPathComponent("heic8.heic")),
        ("c-jxl8.jxl", stills.appendingPathComponent("jxl8.jxl")),
        ("d-avif8.avif", stills.appendingPathComponent("avif8.avif")),
        ("e-jp2.jp2", stills.appendingPathComponent("jp2-8.jp2")),
        ("f-gainmap.heic", stills.appendingPathComponent("gainmap.heic")),
        ("g-heic10.heic", stills.appendingPathComponent("heic10.heic")),
        ("h-develop.dng", camera),
    ]
    let source16 = stills.appendingPathComponent("source16.png")
    for url in sources.map(\.1) + [source16] {
        try require(FileManager.default.fileExists(atPath: url.path),
                    "\(tag) fixture missing at \(url.path)")
    }
    let host = try uiCaseFolder("contact-sheet-host")
    for (name, url) in sources {
        try FileManager.default.copyItem(at: url, to: host.appendingPathComponent(name))
    }
    let svg = host.appendingPathComponent("i.svg")
    try Data([0]).write(to: svg)
    let ref = try uiCaseFolder("contact-sheet-host-ref")
    let reference = ref.appendingPathComponent("source16.png")
    try FileManager.default.copyItem(at: source16, to: reference)
    let only = try uiCaseFolder("contact-sheet-host-only")
    try FileManager.default.copyItem(at: stills.appendingPathComponent("heic8.heic"),
                                     to: only.appendingPathComponent("heic8.heic"))
    let none = try uiCaseFolder("contact-sheet-host-none")
    try Data([0]).write(to: none.appendingPathComponent("i.svg"))
    let bad = try uiCaseFolder("contact-sheet-host-bad")
    let badFile = bad.appendingPathComponent("bad.heic")
    try Data([0]).write(to: badFile)

    // (1) The folder lists the eight files in name order and leaves the SVG out.
    let expanded = ContactSheet.expandingFolders([host])
    let listed = expanded.files.map(\.lastPathComponent)
    let left = expanded.skipped.map(\.lastPathComponent)
    try require(listed == sources.map(\.0) && left == ["i.svg"],
                "\(tag) the folder expands to a…h with i.svg left out: \(listed), skipped \(left)")

    let document = try fixture(width: 160, height: 120)
    var opened: [ImageDocument] = []
    defer {
        opened.forEach { $0.close() }
        document.close()
    }
    let controller = try editor(document)

    // (2) Eight cells under one delayed panel: 8-bit, one layer, no retained source.
    var cells: [ContactSheetCell] = []
    var referenceCell: ContactSheetCell?
    var made = 0
    var recent: [(title: String, immediate: Bool)] = []
    let buildSteps = try uiRecorded {
        let count = JobProgressController.checkoutCount
        cells = try ContactSheet.build(.files(expanded.files), layout: .defaults).cells
        made = JobProgressController.checkoutCount - count
        recent = Array(JobProgressController.recentCheckouts.suffix(max(0, made)))
        referenceCell = try ContactSheet.build(.files([reference]), layout: .defaults).cells.first
    }
    try require(cells.count == 8, "\(tag) the folder builds 8 cells: \(cells.count)")
    try require(made == 1 && recent.last?.title == ContactSheet.title
                    && recent.last?.immediate == false,
                "\(tag) the build checks out one delayed \"Contact Sheet\" panel: \(made) "
                + "checkouts \(recent)")
    try require(!BackgroundWork.occupied && BackgroundWork.scratchEstimate == 0,
                "\(tag) the build released the worker slot and its scratch")
    let sizes = cells.map { "\($0.source.width)×\($0.source.height)" }
    try require(sizes == Array(repeating: "64×48", count: 7) + ["192×256"],
                "\(tag) cells a…g are 64×48 and the upright camera file 192×256, reduced to its "
                + "cell: \(sizes)")
    for (cell, name) in zip(cells, listed) {
        try require(cell.source.precision == nil && cell.source.layerCount == 1
                        && !cell.source.hasRetainedSource(0),
                    "\(tag) \(name)'s cell is an 8-bit raster of one layer with no retained "
                    + "source: precision \(cell.source.precision != nil), "
                    + "\(cell.source.layerCount) layers")
    }
    let base = try cshfPixels(cells[0].source, "\(tag) a-source8.png")
    var maxima: [String] = []
    for k in 1...4 {
        let pixels = try cshfPixels(cells[k].source, "\(tag) \(listed[k])")
        let worst = cshfMaxRGB(base, pixels)
        try require(worst.map { $0 <= 1 } == true,
                    "\(tag) \(listed[k]) matches source8.png within 1 with equal alpha: "
                    + "\(worst.map { "\($0)" } ?? "alpha or size differs")")
        maxima.append("\(listed[k]) \(worst ?? -1)")
    }
    guard let referenceCell else {
        throw ProbeFailure(description: "\(tag) source16.png built no cell")
    }
    let ten = try cshfPixels(cells[6].source, "\(tag) g-heic10.heic")
    let sixteen = try cshfPixels(referenceCell.source, "\(tag) source16.png")
    let tenWorst = cshfMaxRGB(sixteen, ten)
    try require(tenWorst.map { $0 <= 2 } == true,
                "\(tag) g-heic10.heic matches source16.png's cell within 2 with equal alpha: "
                + "\(tenWorst.map { "\($0)" } ?? "alpha or size differs")")
    maxima.append("g-heic10.heic \(tenWorst ?? -1)")
    print("\(tag) measured max RGB differences: \(maxima.joined(separator: ", "))")

    // (3)–(5) The dialog's Files… and contact_sheet_from_sources.
    var hostSummary = ""
    var onlySummary = ""
    var noneMessage = ""
    var hostReply: [String: Any] = [:]
    var onlyReply: [String: Any] = [:]
    var refusal = (isError: false, text: "")
    let dialogSteps = try uiRecorded {
        let sheet = try csOpenDialog(controller, tag)
        defer {
            if sheet.view.window?.isVisible == true { try? dialogsDismiss(sheet, "\(tag) dismiss") }
        }
        let summary = try csSummary(sheet, tag)
        let message = try cshfMessage(sheet, tag)
        try require(sheet.useFiles([only]), "\(tag) a folder of one HEIC is used")
        onlySummary = summary.stringValue
        try require(!sheet.useFiles([none]), "\(tag) a folder of only an SVG is not used")
        noneMessage = message.stringValue
        try require(sheet.useFiles([host]), "\(tag) the host folder is used")
        hostSummary = summary.stringValue
        let built = try csBuild(sheet, "\(tag) Files…")
        opened.append(built)
        let call = try csSheetCall("contact_sheet_from_sources",
                                   ["files": [host.path], "output": ["kind": "document"]],
                                   document: nil, "\(tag) folder")
        opened.append(call.sheet)
        hostReply = call.reply
        let dialogPixels = try csPixels(built, "\(tag) dialog")
        let serverPixels = try csPixels(call.sheet, "\(tag) MCP")
        try require(dialogPixels.width == serverPixels.width
                        && dialogPixels.height == serverPixels.height
                        && dialogPixels.bytes == serverPixels.bytes,
                    "\(tag) Build Sheet matches contact_sheet_from_sources pixel for pixel: "
                    + "\(dialogPixels.width)×\(dialogPixels.height) vs "
                    + "\(serverPixels.width)×\(serverPixels.height)")
        let one = try csSheetCall("contact_sheet_from_sources",
                                  ["files": [only.path], "output": ["kind": "document"]],
                                  document: nil, "\(tag) one HEIC")
        opened.append(one.sheet)
        onlyReply = one.reply
        let before = NSDocumentController.shared.documents
        let answer = try uiExecute("contact_sheet_from_sources",
                                   ["files": [none.path], "output": ["kind": "document"]])
        let stray = uiNewDocuments(since: before)
        opened += stray
        try require(stray.isEmpty, "\(tag) the refused call opened no document")
        refusal = (answer.isError, answer.text)
    }
    try require(hostSummary.hasPrefix("8 cells ·") && hostSummary.hasSuffix("· 1 left out"),
                "\(tag) the summary counts 8 cells and 1 left out: \"\(hostSummary)\"")
    let skipped = (hostReply["skipped"] as? [String] ?? []).map {
        cshfPath(URL(fileURLWithPath: $0))
    }
    try require(hostReply["cells"] as? Int == 8 && skipped == [cshfPath(svg)],
                "\(tag) the folder's reply has 8 cells and skips i.svg: "
                + "\(hostReply["cells"] ?? "?") cells, skipped \(skipped)")
    try require(onlySummary.hasPrefix("1 cells ·") && !onlySummary.contains("left out"),
                "\(tag) one HEIC is 1 cell with nothing left out: \"\(onlySummary)\"")
    try require(onlyReply["cells"] as? Int == 1,
                "\(tag) files naming the one-HEIC folder builds 1 cell: "
                + "\(onlyReply["cells"] ?? "?")")
    try require(noneMessage == ContactSheet.noFilesRefusal,
                "\(tag) an SVG-only folder shows the refusal: \"\(noneMessage)\"")
    try require(refusal.isError && refusal.text == ContactSheet.noFilesRefusal,
                "\(tag) files naming the SVG-only folder is refused with the same sentence: "
                + "\(refusal.isError) \"\(refusal.text)\"")
    let named = ["HEIC", "JPEG XL", "camera RAW"].allSatisfy {
        ContactSheet.noFilesRefusal.contains($0)
    }
    try require(named, "\(tag) the refusal names HEIC, JPEG XL and camera RAW: "
                + "\"\(ContactSheet.noFilesRefusal)\"")

    // (6) An unreadable HEIC is refused by name, with nothing opened and the worker free.
    let before = NSDocumentController.shared.documents
    var thrown: Error?
    let badSteps = uiRecorded {
        do {
            _ = try ContactSheet.build(.files([badFile]), layout: .defaults)
        } catch {
            thrown = error
        }
    }
    let stray = uiNewDocuments(since: before)
    stray.forEach { $0.close() }
    let prefix = "“bad.heic” could not be opened as a contact sheet cell: "
    let text = thrown?.localizedDescription ?? "nothing thrown"
    try require(text.hasPrefix(prefix), "\(tag) an unreadable HEIC is refused by name: \"\(text)\"")
    try require(stray.isEmpty, "\(tag) the refused build opened no document: \(stray.count)")
    try require(!BackgroundWork.occupied && BackgroundWork.scratchEstimate == 0,
                "\(tag) the refused build released the worker slot and its scratch")

    let steps = buildSteps + dialogSteps + badSteps
    try require(steps.isEmpty, "\(tag) no build records a step: \(steps.map(\.tool))")
    print("PASS: \(tag) a…h build 8 cells under one delayed panel (64×48 ×7, 192×256); "
        + "\(maxima.joined(separator: ", ")); Files… \"\(hostSummary)\" ≡ folder (skipped i.svg); "
        + "one HEIC \"\(onlySummary)\"; SVG only refused; \"\(text)\"; no step")
}
