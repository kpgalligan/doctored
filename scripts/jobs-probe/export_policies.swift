import AppKit
import ImageIO
import UniformTypeIdentifiers

// "export sheet preset policy" and "layer export preset policy": the metadata policy an Export
// sheet writes is the one its controls name. Both open a JPEG that carries EXIF, GPS and IPTC,
// drive the sheet through its own pop-ups, Export… and Manage…, and read the written file back
// with ImageIO. The runner's DR_EXPORT_PRESETS_DIR and DR_METADATA_POLICIES_DIR are its own.

private let policyDrop = MetadataPolicy(exif: .drop, xmp: .drop, iptc: .drop, density: .default,
                                        stamp: nil)
private let policyKeep = MetadataPolicy(exif: .keep, xmp: .keep, iptc: .keep, density: .default,
                                        stamp: nil)
private let policyOther = MetadataPolicy(exif: .drop, xmp: .default, iptc: .default,
                                         density: .default, stamp: nil)

/// A 64 × 48 JPEG with a camera model, a GPS position and an IPTC byline, opened off screen.
private func policyFixture(_ folder: URL) throws -> ImageDocument {
    let url = folder.appendingPathComponent("tagged.jpg")
    let side = (width: 64, height: 48)
    var pixels = [UInt8](repeating: 255, count: side.width * side.height * 4)
    for index in stride(from: 0, to: pixels.count, by: 4) { pixels[index] = UInt8(index / 4 % 251) }
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let provider = CGDataProvider(data: Data(pixels) as CFData),
          let image = CGImage(
            width: side.width, height: side.height, bitsPerComponent: 8, bitsPerPixel: 32,
            bytesPerRow: side.width * 4, space: space,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
            provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent),
          let destination = CGImageDestinationCreateWithURL(
            url as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else {
        throw ProbeFailure(description: "the tagged JPEG could not be made")
    }
    let properties: [CFString: Any] = [
        kCGImagePropertyTIFFDictionary: [kCGImagePropertyTIFFModel: "Probe Camera"],
        kCGImagePropertyExifDictionary: [kCGImagePropertyExifLensModel: "Probe Lens"],
        kCGImagePropertyGPSDictionary: [
            kCGImagePropertyGPSLatitude: 12.5, kCGImagePropertyGPSLatitudeRef: "N",
            kCGImagePropertyGPSLongitude: 45.25, kCGImagePropertyGPSLongitudeRef: "E",
        ] as [CFString: Any],
        kCGImagePropertyIPTCDictionary: [kCGImagePropertyIPTCByline: ["Probe Author"]],
    ]
    CGImageDestinationAddImage(destination, image, properties as CFDictionary)
    guard CGImageDestinationFinalize(destination) else {
        throw ProbeFailure(description: "the tagged JPEG was not written")
    }
    let precision = PrecisionImportRequest.mode
    PrecisionImportRequest.mode = .rgba8
    defer { PrecisionImportRequest.mode = precision }
    let document = try ImageDocument(contentsOf: url, ofType: UTType.jpeg.identifier)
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

/// Which of the fixture's private values the file at `url` still carries.
private func policyCarried(_ url: URL) throws -> Set<String> {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
          let found = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] else {
        throw ProbeFailure(description: "\(url.lastPathComponent) does not read back")
    }
    func value(_ dictionary: CFString, _ key: CFString) -> Any? {
        (found[dictionary] as? [CFString: Any])?[key]
    }
    var carried = Set<String>()
    if value(kCGImagePropertyTIFFDictionary, kCGImagePropertyTIFFModel) != nil {
        carried.insert("camera")
    }
    if value(kCGImagePropertyGPSDictionary, kCGImagePropertyGPSLatitude) != nil {
        carried.insert("GPS")
    }
    if value(kCGImagePropertyIPTCDictionary, kCGImagePropertyIPTCByline) != nil {
        carried.insert("IPTC")
    }
    return carried
}

private func policyRow(_ sheet: ExportWorkspaceSheetController) throws -> String {
    try uiControl(sheet.view, id: "export.metadata", as: NSPopUpButton.self)
        .titleOfSelectedItem ?? "nothing"
}

/// Clicks Export…, answers its save panel with `url`, waits for the sheet to close and reads the
/// written file.
private func policyExport(_ sheet: ExportWorkspaceSheetController, to url: URL,
                          _ what: String) throws -> Set<String> {
    try sheetSaves(sheet, what)
    let original = ExportWorkspaceSheetController.askDestination
    ExportWorkspaceSheetController.askDestination = { _, _, _, _, answer in
        RunLoop.main.perform(inModes: [.common]) { answer(url) }
    }
    defer { ExportWorkspaceSheetController.askDestination = original }
    try uiSend(try uiControl(sheet.view, id: "export.save", as: NSButton.self), "\(what) Export…")
    try pumpUntil({ sheet.view.window?.isVisible != true }, seconds: 60)
    return try policyCarried(url)
}

/// Saves the policies and presets both cases choose from, runs `body` and removes them.
private func withPolicyLibraries(_ settings: ExportSettings, _ folder: URL,
                                 _ body: () throws -> Void) throws {
    let policies = [("Policy Drop", policyDrop), ("Policy Gone", policyDrop),
                    ("Policy Keep", policyKeep)]
    func preset(_ name: String, quality: Int, embeds: MetadataPolicy? = nil,
                names: String? = nil) -> ExportPreset {
        var own = settings
        own.jpegQuality = quality
        own.metadata = embeds
        return ExportPreset(name: name, settings: own, destination: folder.path,
                            pattern: "{name}-{index}", metadataPolicy: names)
    }
    let presets = [preset("Names Drop", quality: 71, names: "Policy Drop"),
                   preset("Names Gone", quality: 72, names: "Policy Gone"),
                   preset("No Policy", quality: 73),
                   preset("Embeds Keep", quality: 74, embeds: policyKeep),
                   preset("Embeds Other", quality: 75, embeds: policyOther)]
    defer {
        for (name, _) in policies { try? MetadataPolicyLibrary.delete(name: name) }
        for preset in presets { try? ExportPresetLibrary.delete(name: preset.name) }
    }
    for (name, policy) in policies {
        try MetadataPolicyLibrary.save(NamedMetadataPolicy(name: name, policy: policy), replace: true)
    }
    for preset in presets { try ExportPresetLibrary.save(preset, replace: true) }
    try MetadataPolicyLibrary.delete(name: "Policy Gone")
    try body()
}

/// "export sheet preset policy": a preset that names a policy, chosen in the Preset pop-up or
/// loaded through Manage…, writes under that policy, and so does the sheet's own Metadata policy
/// pop-up. After a preset the pop-up shows the policy in force: the named row, the row equal to an
/// embedded policy, None, or Custom. A preset naming a deleted policy changes nothing and says so
/// in the status line, which an encode that lands later does not overwrite.
func verifyExportSheetPresetPolicy() throws {
    let tag = "[export sheet preset policy]"
    let folder = directory.appendingPathComponent("export-policies")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let document = try policyFixture(folder)
    defer { document.close() }
    let controller = try editor(document)
    var problems: [String] = []
    func check(_ holds: Bool, _ problem: String) { if !holds { problems.append(problem) } }
    let all: Set<String> = ["camera", "GPS", "IPTC"]

    try withPolicyLibraries(ExportSettings.defaults(for: document, scope: .format(.jpeg)), folder) {
        /// Opens the sheet, runs `steps`, checks the pop-up's row and what the export carries.
        func written(_ name: String, row: String, carries: Set<String>,
                     _ steps: (ExportWorkspaceSheetController) throws -> Void) throws {
            let sheet = try sheetOpen(controller, .format(.jpeg), tag)
            defer { sheetClose(sheet) }
            try steps(sheet)
            let shown = try policyRow(sheet)
            check(shown == row, "\(name): the pop-up reads \(shown), not \(row)")
            let found = try policyExport(
                sheet, to: folder.appendingPathComponent("\(name).jpg"), "\(tag) \(name)")
            check(found == carries, "\(name): the file carries \(found.sorted()), not "
                  + "\(carries.sorted())")
        }
        try written("no choice", row: "None", carries: all) { _ in }
        try written("pop-up policy", row: "Policy Drop", carries: []) {
            try sheetChoose($0, "export.metadata", title: "Policy Drop", tag)
        }
        try written("preset naming a policy", row: "Policy Drop", carries: []) {
            try sheetChoose($0, "export.presets", title: "Names Drop", tag)
        }
        try written("preset loaded through Manage", row: "Policy Drop", carries: []) { sheet in
            guard let manage = buttons(sheet.view).first(where: { $0.title == "Manage…" }) else {
                throw ProbeFailure(description: "\(tag) no Manage… button")
            }
            try ModalSteps(title: "Export Presets", steps: [("Load", { window in
                guard let card = window.contentView else { return false }
                let list = try uiControl(card, id: "export-preset-manager-list",
                                         as: NSPopUpButton.self)
                guard let load = buttons(card).first(where: { $0.title == "Load" }) else {
                    return false
                }
                list.selectItem(withTitle: "Names Drop")
                try uiSend(list, "\(tag) the manager's list")
                try uiSend(load, "\(tag) Load")
                return true
            })]).run { try uiSend(manage, "\(tag) Manage…") }
        }
        try written("policy, then a preset without one", row: "None", carries: all) {
            try sheetChoose($0, "export.metadata", title: "Policy Drop", tag)
            try sheetChoose($0, "export.presets", title: "No Policy", tag)
        }
        try written("policy, then a preset embedding a library policy", row: "Policy Keep",
                    carries: all) {
            try sheetChoose($0, "export.metadata", title: "Policy Drop", tag)
            try sheetChoose($0, "export.presets", title: "Embeds Keep", tag)
        }
        try written("policy, then a preset embedding another", row: "Custom", carries: ["IPTC"]) {
            try sheetChoose($0, "export.metadata", title: "Policy Drop", tag)
            try sheetChoose($0, "export.presets", title: "Embeds Other", tag)
        }

        // The deleted policy, chosen while the previous choice is still encoding.
        try written("preset naming a deleted policy", row: "Policy Drop", carries: []) { sheet in
            try sheetChoose(sheet, "export.presets", title: "Names Drop", tag)
            try sheetChoose(sheet, "export.presets", title: "Names Gone", tag)
            try sheetSaves(sheet, "\(tag) after the refused preset")
            let status = sheetStatus(sheet)
            check(status.contains("Policy Gone") && status.contains("Names Gone"),
                  "deleted policy: the status line reads \"\(status)\"")
            let quality = try uiControl(sheet.view, id: "export.quality", as: NSTextField.self)
            check(quality.stringValue == "71",
                  "deleted policy: Quality is \(quality.stringValue), not the kept 71")
            let presets = try uiControl(sheet.view, id: "export.presets", as: NSPopUpButton.self)
            check(presets.indexOfSelectedItem == 0,
                  "deleted policy: Preset reads \(presets.titleOfSelectedItem ?? "nothing")")
        }
    }
    try require(problems.isEmpty, "\(tag) \(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    print("PASS: export sheet preset policy — a policy named by a preset (Preset pop-up and "
        + "Manage…) or chosen in the sheet drops the camera, GPS and IPTC values from the file; "
        + "after a preset the pop-up reads the policy in force; a deleted policy is refused in "
        + "the status line and changes nothing")
}

/// "layer export preset policy": Export Layers writes under the policy its preset names; a policy
/// row chosen in the sheet stays in force when a preset is chosen after it; a preset naming a
/// deleted policy is refused in the sheet and not chosen.
func verifyLayerExportPresetPolicy() throws {
    let tag = "[layer export preset policy]"
    let folder = directory.appendingPathComponent("layer-export-policies")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let document = try policyFixture(folder)
    defer { document.close() }
    let controller = try editor(document)
    var problems: [String] = []
    func check(_ holds: Bool, _ problem: String) { if !holds { problems.append(problem) } }

    try withPolicyLibraries(ExportSettings.defaults(for: document, scope: .format(.jpeg)), folder) {
        func opened() throws -> LayerExportSheetController {
            let sheet = try LayerExportSheetController(document: document)
            controller.presentAsSheet(sheet)
            try pumpUntil({ sheet.view.window?.isVisible == true }, seconds: 30)
            return sheet
        }
        func choose(_ sheet: LayerExportSheetController, _ id: String, _ title: String) throws {
            let popup = try uiControl(sheet.view, id: id, as: NSPopUpButton.self)
            popup.selectItem(withTitle: title)
            try uiSend(popup, "\(tag) \(title)")
        }
        func written(_ name: String, carries: Set<String>,
                     _ steps: (LayerExportSheetController) throws -> Void) throws {
            let own = folder.appendingPathComponent(name)
            try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
            let sheet = try opened()
            defer { if sheet.presentingViewController != nil { controller.dismiss(sheet) } }
            try steps(sheet)
            let destination = try uiControl(sheet.view, id: "layer-export.destination",
                                            as: NSTextField.self)
            destination.stringValue = own.path
            try uiSend(try uiControl(sheet.view, id: "layer-export.run", as: NSButton.self),
                       "\(tag) \(name) Export Layers")
            let files = try FileManager.default.contentsOfDirectory(
                at: own, includingPropertiesForKeys: nil)
            guard files.count == 1 else {
                check(false, "\(name): \(files.count) files written")
                return
            }
            let found = try policyCarried(files[0])
            check(found == carries, "\(name): the file carries \(found.sorted()), not "
                  + "\(carries.sorted())")
        }
        try written("no policy", carries: ["camera", "GPS", "IPTC"]) {
            try choose($0, "layer-export.preset", "No Policy")
        }
        try written("named", carries: []) { try choose($0, "layer-export.preset", "Names Drop") }
        try written("policy then preset", carries: []) {
            try choose($0, "layer-export.metadata", "Policy Drop")
            try choose($0, "layer-export.preset", "No Policy")
        }
        try written("policy then back to the preset's", carries: []) {
            try choose($0, "layer-export.preset", "Names Drop")
            try choose($0, "layer-export.metadata", "Policy Keep")
            try choose($0, "layer-export.metadata", "Preset / custom")
        }
        let sheet = try opened()
        defer { controller.dismiss(sheet) }
        try choose(sheet, "layer-export.preset", "Names Gone")
        let texts = uiViews(sheet.view, as: NSTextField.self).map(\.stringValue)
        check(texts.contains { $0.contains("Policy Gone") },
              "deleted policy: the sheet does not name it")
        let presets = try uiControl(sheet.view, id: "layer-export.preset", as: NSPopUpButton.self)
        check(presets.indexOfSelectedItem == 0,
              "deleted policy: Preset reads \(presets.titleOfSelectedItem ?? "nothing")")
    }
    try require(problems.isEmpty, "\(tag) \(problems.count) problems:\n  "
                + problems.joined(separator: "\n  "))
    print("PASS: layer export preset policy — a named policy and a policy chosen before the preset "
        + "drop the camera, GPS and IPTC values; a preset naming a deleted policy is refused")
}
