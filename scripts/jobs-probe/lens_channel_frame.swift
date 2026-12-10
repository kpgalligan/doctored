import AppKit

// "lens channel frame": Filters ▸ Lens Correction… on a saved channel matches its Lens Profile at
// the canvas, the plane the kernel runs on, in the sheet, its Apply and `apply_filter` alike, while
// the active layer is a 200 × 200 square on the 600 × 400 frame the EXIF names. ImageIO writes the
// JPEG with the core test's Z6 identity (`filter_lens_profiles.rs`), so the case needs no fixture.

/// The EXIF frame and the square layer above it.
private let lcfFrame = (width: 600, height: 400)
private let lcfSquare = 200

/// A `lcfFrame` JPEG whose TIFF and Exif name a Nikon Z 6 with the NIKKOR Z 24-70mm f/4 S at 30 mm
/// f/4.
private func lcfJPEG(to url: URL) throws {
    let (width, height) = lcfFrame
    var bytes = [UInt8](repeating: 255, count: width * height * 4)
    for y in 0..<height {
        for x in 0..<width {
            let p = (y * width + x) * 4
            bytes[p] = UInt8((x * 5 + y * 3) % 256)
            bytes[p + 1] = UInt8((x * 2 + y * 7) % 256)
            bytes[p + 2] = UInt8((x + y) % 256)
        }
    }
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let provider = CGDataProvider(data: Data(bytes) as CFData),
          let image = CGImage(
            width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
            bytesPerRow: width * 4, space: space,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
            provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent),
          let destination = CGImageDestinationCreateWithURL(url as CFURL, "public.jpeg" as CFString,
                                                            1, nil) else {
        throw ProbeFailure(description: "no JPEG to write at \(url.path)")
    }
    let properties: [CFString: Any] = [
        kCGImagePropertyTIFFDictionary: [
            kCGImagePropertyTIFFMake: "NIKON CORPORATION",
            kCGImagePropertyTIFFModel: "NIKON Z 6",
        ] as [CFString: Any],
        kCGImagePropertyExifDictionary: [
            kCGImagePropertyExifLensModel: "NIKKOR Z 24-70mm f/4 S",
            kCGImagePropertyExifFocalLength: 30,
            kCGImagePropertyExifFNumber: 4,
            kCGImagePropertyExifPixelXDimension: width,
            kCGImagePropertyExifPixelYDimension: height,
        ] as [CFString: Any],
    ]
    CGImageDestinationAddImage(destination, image, properties as CFDictionary)
    guard CGImageDestinationFinalize(destination) else {
        throw ProbeFailure(description: "the JPEG at \(url.path) was not written")
    }
}

/// `url` opened as `open_document` opens it (8 bits), installed off screen
/// (`ui_lens_correction.swift`'s `lensOpen`).
private func lcfOpen(_ url: URL) throws -> ImageDocument {
    let precision = PrecisionImportRequest.mode
    PrecisionImportRequest.mode = .rgba8
    defer { PrecisionImportRequest.mode = precision }
    let type = try NSDocumentController.shared.typeForContents(of: url)
    let document = try ImageDocument(contentsOf: url, ofType: type)
    document.undoManager?.groupsByEvent = false
    NSDocumentController.shared.addDocument(document)
    document.makeWindowControllers()
    if let window = document.windowControllers.first?.window {
        window.setFrameOrigin(NSPoint(x: -10000, y: -10000))
        window.orderFront(nil)
    }
    document.undoManager?.removeAllActions()
    return document
}

/// The Lens Correction sheet `showLensCorrection(_:)` just presented.
private func lcfSheet(_ controller: EditorViewController, _ tag: String) throws -> SliderSheetController {
    let known = (controller.presentedViewControllers ?? []).map(ObjectIdentifier.init)
    controller.showLensCorrection(nil)
    let opened = {
        (controller.presentedViewControllers ?? []).compactMap { $0 as? SliderSheetController }
            .last { !known.contains(ObjectIdentifier($0)) }
    }
    try pumpUntil({ opened()?.view.window?.isVisible == true }, seconds: 30)
    guard let sheet = opened() else { throw ProbeFailure(description: "\(tag) no Lens Correction sheet") }
    return sheet
}

/// Apply, pumped until the sheet has closed and every worker is done.
private func lcfApply(_ sheet: SliderSheetController, _ tag: String) throws {
    guard let apply = buttons(sheet.view).first(where: { $0.keyEquivalent == "\r" }) else {
        throw ProbeFailure(description: "\(tag) the sheet has no Apply")
    }
    try uiSend(apply, "\(tag) Apply")
    try pumpUntil({ sheet.view.window?.isVisible != true && !BackgroundWork.occupied
                    && DocumentJobs.active == nil }, seconds: 120)
}

/// Channel 0's samples, u8 widened at 8 bits and u16 at 16.
private func lcfChannel(_ document: ImageDocument, _ tag: String) throws -> [Int] {
    guard let doc = document.doc else { throw ProbeFailure(description: "\(tag) no document") }
    if doc.isHighDepth {
        return try PrecisionScalarOperations.read(doc, target: "channel", index: 0).samples.map(Int.init)
    }
    guard let plane = doc.channelPlane(0) else { throw ProbeFailure(description: "\(tag) no channel 0") }
    return plane.map(Int.init)
}

/// "lens channel frame": with a saved channel the paint target and a 200 × 200 layer active, the
/// sheet's Auto names the lens, Apply is one "Lens Correction" step recording `profile` "auto"
/// and `target` "channel:Edge", and `apply_filter` with those arguments gives the same samples:
/// at 8 bits and, after `convert_precision`, at 16.
func verifyLensChannelFrame() throws {
    let tag = "[lens channel frame]"
    let jpeg = directory.appendingPathComponent("lens-channel-frame.jpg")
    try lcfJPEG(to: jpeg)
    let document = try lcfOpen(jpeg)
    defer {
        if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() }
        document.close()
    }
    let controller = try editor(document)
    guard let base = document.doc, !base.isHighDepth,
          base.lensIdentity.lensModel == "NIKKOR Z 24-70mm f/4 S",
          base.width == lcfFrame.width, base.height == lcfFrame.height else {
        throw ProbeFailure(description: "\(tag) the JPEG is an 8-bit 600 × 400 document whose EXIF "
            + "names the lens: \(String(describing: document.doc?.lensIdentity))")
    }
    let side = lcfSquare
    var square = [UInt8](repeating: 255, count: side * side * 4)
    for at in stride(from: 0, to: square.count, by: 4) { square[at] = 200; square[at + 1] = 90 }
    guard let image = RasterImage.from(rgba: square, width: side, height: side) else {
        throw ProbeFailure(description: "\(tag) the square layer's pixels")
    }
    document.applyEdit("Add", record: .notACommand) {
        $0.addingImageLayer(above: 0, image, name: "Square", offset: (x: 50, y: 50))
    }
    document.activeLayerIndex = 1
    _ = try agentOK("select_rect", document, ["x": 10, "y": 10, "width": 200, "height": 380])
    _ = try agentOK("add_channel", document, ["from": "selection", "name": "Edge"])
    _ = try agentOK("deselect", document)
    document.undoManager?.removeAllActions()
    // Each depth reports its own failure; the 16-bit pass runs after a failed 8-bit one.
    var report: [String] = [], failures: [String] = []
    for depth in [8, 16] {
        let what = "\(tag) \(depth)-bit"
        do { try lcfPass(document, controller, depth: depth, what); report.append("\(depth)-bit") }
        catch { failures.append("\(error)") }
    }
    try require(failures.isEmpty, failures.joined(separator: "; "))
    print("PASS: lens channel frame — at \(report.joined(separator: " and ")), with the saved channel "
        + "\"Edge\" the target and a 200 × 200 layer active on the 600 × 400 Z 6 JPEG, the popup opens "
        + "on \"Auto — NIKKOR Z 24-70mm f/4 S\", Apply is one \"Lens Correction\" step recording "
        + "profile \"auto\" and target \"channel:Edge\", and apply_filter with those arguments gives "
        + "the same channel samples")
}

/// One depth of "lens channel frame": at 16 bits the document is converted first.
private func lcfPass(_ document: ImageDocument, _ controller: EditorViewController, depth: Int,
                     _ what: String) throws {
    let side = lcfSquare
    if depth == 16 {
        _ = try agentOK("convert_precision", document, ["mode": "rgba16", "structure": "preserve"])
        document.undoManager?.removeAllActions()
    }
    controller.setPaintTarget(.channel(0))
    guard let start = document.doc, start.isHighDepth == (depth == 16),
          start.lensIdentity.lensModel == "NIKKOR Z 24-70mm f/4 S",
          let layer = start.layerInfo(1), layer.width == side, layer.height == side,
          document.activeLayerIndex == 1, document.planeEditTarget == .channel(0) else {
        throw ProbeFailure(description: "\(what) the document keeps its EXIF, the 200 × 200 layer "
            + "is active and the channel is the target: layer \(document.activeLayerIndex), "
            + "target \(document.planeEditTarget)")
    }
    let original = try lcfChannel(document, what)
    let entries = document.history.cursor
    let alerts = AutomationAlerts.recorded.count
    let steps = try uiRecorded {
        let sheet = try lcfSheet(controller, what)
        let popup = try uiControl(sheet.view, id: "lens-correction.profile", as: NSPopUpButton.self)
        try require(popup.indexOfSelectedItem == 0
                    && popup.titleOfSelectedItem == "Auto \u{2014} NIKKOR Z 24-70mm f/4 S",
                    "\(what) the popup opens on Auto with the lens: \(popup.titleOfSelectedItem ?? "-")")
        try lcfApply(sheet, what)
    }
    try require(document.history.cursor == entries + 1
                && document.undoManager?.undoActionName == "Lens Correction",
                "\(what) Apply is one \"Lens Correction\" step: "
                + "\(document.history.entries.map(\.name)) \(uiAlerts())")
    try require(steps.count == 1 && steps[0].tool == "apply_filter"
                && steps[0].arguments["filter"] as? String == "lens_correction"
                && steps[0].arguments["profile"] as? String == "auto"
                && steps[0].arguments["target"] as? String == "channel:Edge",
                "\(what) Apply records lens_correction profile \"auto\" on channel:Edge: "
                + "\(steps.map { "\($0.tool) \($0.arguments)" })")
    let applied = try lcfChannel(document, what)
    try require(applied != original, "\(what) Apply changes the channel")
    document.undoManager?.undo()
    let undone = try lcfChannel(document, what)
    try require(undone == original, "\(what) one undo restores the channel")
    _ = try agentOK("apply_filter", document, ["filter": "lens_correction", "profile": "auto",
                                               "target": "channel:Edge"])
    let twin = try lcfChannel(document, what)
    try require(twin == applied,
                "\(what) apply_filter lens_correction profile auto on channel:Edge gives Apply's samples")
    document.undoManager?.undo()
    try require(AutomationAlerts.recorded.count == alerts, "\(what) no alert: \(uiAlerts())")
}
