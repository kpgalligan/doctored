import AppKit
import UniformTypeIdentifiers

// `ImageDocument.contactSheet` is the recordable form; `ContactSheet.build` encodes layer cells
// CANVAS-FRAMED (`trimmed: false`), which is why an empty item is a background-coloured cell rather
// than a refusal, and a 16-bit document's cell is its display projection re-tagged with the
// document profile. `build` is ONE action (`BackgroundWork.oneAction`): every layer or file cell
// and the compose are stages of one compound control under one panel, so Cancel/Esc stops it
// wherever it is. `ContactSheet.bitDepthRefusal` is checked in `deliver` and in both
// `contact_sheet*` handlers BEFORE any cell is built. Captions are the ONE place this feature draws
// type: `Bitmap.renderStraightRGBA(appKit: true, space: sRGB)` with `DS.sans(11)`, black on a light
// background and white on a dark one by Rec.709 luma — the core places bitmaps and rasterizes no
// text.

/// Phase 11B contact sheets: a grid of thumbnails composed from a document's
/// layers, from other open documents or from files, delivered as a new
/// document or as an exported file through an 11A preset.
///
/// The CORE composes (`contact_sheet.rs`): the geometry, the fit, the
/// placement and the background are all its. This side decides what the cells
/// ARE, renders the caption BITMAPS — type is a platform concern, so the core
/// places bitmaps and rasterizes no text — and delivers the result.
///
/// **Nothing here changes a source.** Every cell comes from a captured
/// immutable handle, and the sheet is a new picture.

// MARK: - The layout

struct ContactSheetLayout: Equatable {
    var columns: Int
    var cellWidth: Int
    var cellHeight: Int
    var gutter: Int
    var captionHeight: Int
    /// Whether a caption bitmap is rendered at all. A caption strip with no
    /// caption is a deliberate state — it is how a sheet gets even spacing
    /// under its cells — so the two are separate.
    var captions: Bool
    var background: String
    var filterName: String

    static let defaults = ContactSheetLayout(columns: 4, cellWidth: 256, cellHeight: 256,
                                             gutter: 16, captionHeight: 24, captions: true,
                                             background: "#ffffff", filterName: "lanczos3")

    /// The core's request object. Every bound is the core's, so this side
    /// never restates one.
    var json: [String: Any] {
        [
            "columns": columns,
            "cell_width": cellWidth,
            "cell_height": cellHeight,
            "gutter": gutter,
            "caption_height": captions ? captionHeight : 0,
            "background": background,
            "filter": filterName,
        ]
    }

    var requestJSON: String {
        guard let data = try? JSONSerialization.data(withJSONObject: json, options: [.sortedKeys])
        else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    static func decode(_ object: [String: Any]) throws -> ContactSheetLayout {
        let allowed: Set<String> = ["columns", "cell_width", "cell_height", "gutter",
                                    "caption_height", "captions", "background", "filter"]
        guard Set(object.keys).isSubset(of: allowed) else {
            throw DoctoredCoreError(message: "A contact sheet layout carries an unknown key.")
        }
        func integer(_ key: String, _ fallback: Int) throws -> Int {
            guard let value = object[key], !(value is NSNull) else { return fallback }
            if let number = value as? NSNumber { return number.intValue }
            if let text = value as? String, let parsed = Int(text) { return parsed }
            throw DoctoredCoreError(message: "A contact sheet \(key) must be a number.")
        }
        var layout = ContactSheetLayout.defaults
        layout.columns = try integer("columns", layout.columns)
        layout.cellWidth = try integer("cell_width", layout.cellWidth)
        layout.cellHeight = try integer("cell_height", layout.cellHeight)
        layout.gutter = try integer("gutter", layout.gutter)
        layout.captionHeight = try integer("caption_height", layout.captionHeight)
        if let value = object["captions"], !(value is NSNull) {
            guard let flag = value as? NSNumber else {
                throw DoctoredCoreError(message: "A contact sheet captions flag must be true or false.")
            }
            layout.captions = flag.boolValue
        }
        if let value = object["background"], !(value is NSNull) {
            guard let text = value as? String else {
                throw DoctoredCoreError(message: "A contact sheet background must be a string.")
            }
            layout.background = text
        }
        if let value = object["filter"], !(value is NSNull) {
            guard let text = value as? String,
                  ExportSettings.filterNames.contains(where: { $0.1 == text }) else {
                throw DoctoredCoreError(
                    message: "A contact sheet filter must be nearest, bilinear, catmull-rom or lanczos3.")
            }
            layout.filterName = text
        }
        return layout
    }

    /// The size a layer cell is encoded at, so no cell is encoded full size only to be reduced
    /// in the compose. The geometry is the core's `ContactSheetRequest::fitted` (the scale is
    /// the smaller of the two ratios, never above 1, rounded): a source that already fits is
    /// `.none`, else the side whose ratio binds is set to the cell's, and the compose then
    /// places a cell already that size unresampled. The ratios are compared by
    /// cross-multiplication, because `cellWidth / width` in `Int` is integer division.
    func encodeSize(width: Int, height: Int) -> OutputSize {
        if width <= cellWidth && height <= cellHeight { return .none }
        return cellWidth * height <= cellHeight * width ? .width(cellWidth) : .height(cellHeight)
    }
}

// MARK: - Sources and outputs

/// The order of a document's layer cells: the Layers panel's, top first (the
/// default, and what a step recorded before the choice replays), or the
/// stack's, bottom first — which is name order for a folder loaded with Load
/// Files into Stack.
enum ContactSheetOrder: String, CaseIterable {
    case panel
    case stack

    var displayName: String {
        switch self {
        case .panel: return "Panel order"
        case .stack: return "Stack order"
        }
    }
}

/// Where the cells come from. Every case produces 8-bit sRGB byte documents,
/// because that is what a contact sheet is composed at.
enum ContactSheetSource {
    case layers(ImageDocument, LayerExportItems, ContactSheetOrder)
    case documents([ImageDocument])
    /// Files only: a folder is expanded first (`ContactSheet.expandingFolders`).
    case files([URL])
}

/// Where the sheet goes.
enum ContactSheetOutput {
    case document
    case export(settings: ExportSettings, destination: String, pattern: String, preset: String?)
}

struct ContactSheetCell {
    let source: RasterDocument
    let label: String
    /// A file cell's core-open profile refusal: the sentence naming
    /// an embedded profile the open converted from or ignored; nil otherwise.
    var profileRefusal: String? = nil
    /// The file a file cell was opened from; nil for every other cell.
    var file: URL? = nil
}

struct ContactSheetOutcome {
    let document: ImageDocument?
    let url: URL?
    let result: RasterExportResult?
    let cells: Int
    let width: Int
    let height: Int
    /// The compose's admitted working-memory plan
    /// (`ContactSheetAdmission`); `deliver` leaves it 0 and the caller fills it.
    let planBytes: UInt64
    /// Each file cell's profile refusal, in cell order (`fromSources`).
    var profileRefusals: [(file: URL, sentence: String)] = []
}

/// A composed sheet, before it is delivered: the picture, the cells it was
/// composed from and the compose's admitted plan.
struct ContactSheetBuild {
    let sheet: RasterImage
    let cells: [ContactSheetCell]
    let planBytes: UInt64
}

// MARK: - The builder

enum ContactSheet {
    /// The action's title: its one progress panel and its default document title.
    static let title = "Contact Sheet"

    /// The panel's line while cell `number` of `count` is built.
    static func cellStageLine(_ number: Int, of count: Int) -> String {
        "Building cell \(number) of \(count)…"
    }

    /// What a file cell may be: the containers the core's flat open
    /// (`RasterDocument.open`) reads. HEIC, JPEG XL, camera RAW and video are
    /// decoded by the platform when a document opens, so a folder's files of
    /// those types are left out of a sheet and counted (`expandingFolders`).
    static let fileTypes: [UTType] = [.png, .jpeg, .tiff, .bmp, .gif, .webP]
        + [UTType("com.adobe.photoshop-image")].compactMap { $0 }

    /// Why a Files… choice or a `files` list yields no cell.
    static let noFilesRefusal = "None of the chosen files is a PNG, JPEG, TIFF, BMP, GIF, WebP "
        + "or PSD file, which is what a contact sheet opens."

    /// Each folder in `urls` replaced, in place, by its files a sheet can open
    /// in Finder's name order (`BatchRun.imageURLs(in:)`, natural order); the
    /// listing's other image files are `skipped`. Any other URL is kept as it
    /// is, in the order given.
    static func expandingFolders(_ urls: [URL]) -> (files: [URL], skipped: [URL]) {
        var files: [URL] = []
        var skipped: [URL] = []
        for url in urls {
            var isDirectory: ObjCBool = false
            guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory),
                  isDirectory.boolValue else {
                files.append(url)
                continue
            }
            for entry in BatchRun.imageURLs(in: url) {
                let type = (try? entry.resourceValues(forKeys: [.contentTypeKey]))?.contentType
                    ?? UTType(filenameExtension: entry.pathExtension)
                if let type, fileTypes.contains(where: { type.conforms(to: $0) }) {
                    files.append(entry)
                } else {
                    skipped.append(entry)
                }
            }
        }
        return (files, skipped)
    }

    /// Items ▸ Open documents: every open document with an image, in the
    /// document controller's order.
    static func openDocuments() -> [ImageDocument] {
        NSDocumentController.shared.documents.compactMap { $0 as? ImageDocument }
            .filter { $0.doc != nil }
    }

    /// The sources are read-only (no path commits them), so an open canvas
    /// session refuses by name rather than being committed; nil when none has one.
    static func pendingSessionRefusal(_ documents: [ImageDocument]) -> String? {
        guard let pending = documents.first(where: { $0.hasPendingCanvasSession }) else {
            return nil
        }
        return "“\(pending.displayName ?? "Untitled")” has an uncommitted text, shape or Free "
            + "Transform edit on the canvas; commit or cancel it first. Nothing was written."
    }

    /// A sheet is composed at 8 bits, so an export output asking for 16 is
    /// refused BEFORE any cell is built — otherwise the byte encoder's own
    /// "convert it to 16-bit first" would be the message, which describes a
    /// document rather than the sheet.
    static let bitDepthRefusal =
        "Contact sheets are composed at 8 bits; use an 8-bit preset or settings."

    /// Why an export output cannot land, asked BEFORE any cell is built:
    /// `bitDepthRefusal` first, then the export destination refusal —
    /// the sheet is always sRGB, so only a `.file` destination is described.
    /// nil for a document output.
    static func outputRefusal(_ output: ContactSheetOutput) -> String? {
        guard case .export(let settings, _, _, _) = output else { return nil }
        if settings.bitDepth != 8 { return bitDepthRefusal }
        return settings.profile.destinationRefusal
    }

    /// The sheet a source names, built as ONE action titled `title`: one
    /// compound `RasterJobControl`, one panel revealed `DocumentJobs.panelDelay`
    /// after the action began, a stage per layer or file cell (stage k spans
    /// `[k/(n+1), (k+1)/(n+1)]`, its line `cellStageLine`) and the compose last,
    /// so Cancel/Esc stops it at any stage with `JobCancelled` and nothing built.
    /// The layout is checked against the cell count before the first stage.
    ///
    /// Layer cells are encoded CANVAS-FRAMED, so an empty item is a
    /// background-coloured cell rather than a refusal and every cell of one
    /// document lines up, and at the cell's size (`ContactSheetLayout.encodeSize`).
    /// Each layer encode and each core JPEG/PNG file open is admitted on main
    /// before its stage runs, with the cells already built as its `own` bytes:
    /// a layer cell charges `ExportCapture.scratchEstimate` as Export Layers
    /// does, a file cell `FlatOpenAdmission.charge(for:)` as `openDocument(at:)`
    /// does — other containers are not charged before decoding, there as here.
    /// A document cell is built on main (its projection is already held).
    static func build(_ source: ContactSheetSource, layout: ContactSheetLayout) throws
        -> ContactSheetBuild {
        try BackgroundWork.oneAction(title: title) {
            let request = layout.requestJSON
            let control = try RasterJobControl()
            var cells: [ContactSheetCell] = []
            // The cell stages before the compose; a document cell is built on main.
            var stages = 0
            switch source {
            case .layers(let document, let mode, let order):
                let panelItems = LayerExport.items(document, mode)
                let items = order == .stack ? Array(panelItems.reversed()) : panelItems
                stages = items.count
                guard !items.isEmpty else {
                    throw DoctoredCoreError(message: "There are no \(mode.rawValue) layers to compose.")
                }
                _ = try RasterExport.contactSheetSize(request: request, count: items.count)
                let capture = try ExportCapture(document)
                var settings = ExportSettings.defaults(for: document)
                settings.format = .png
                settings.bitDepth = 8
                settings.dither = "none"
                settings.size = layout.encodeSize(width: capture.sourceSize.width,
                                                  height: capture.sourceSize.height)
                settings.filter = ExportSettings.filterNames.first { $0.1 == layout.filterName }?.0
                    ?? settings.filter
                settings.profile = .srgb
                settings.sharpen = nil
                settings.embedProfile = true
                settings.stripMetadata = true
                settings.metadata = nil
                let scratch = try capture.scratchEstimate(settings)
                try control.beginCompoundOperation()
                var built: UInt64 = 0
                for (k, item) in items.enumerated() {
                    control.hostStage = cellStageLine(k + 1, of: items.count)
                    _ = try RasterResources.shared.admit(
                        scratch: scratch,
                        own: PrecisionDocumentDescriptor.sum(capture.ownRetainedBytes, built),
                        remedy: capture.refusalRemedy(for: settings))
                    let index = item.index
                    let span = stageSpan(k, of: items.count)
                    let made = try BackgroundWork.wait(title: title, control: control) {
                        try WorkerTask(scratchEstimate: scratch) {
                            try control.withChildOperation(from: span.0, to: span.1) { child in
                                let result = try capture.encodeLayer(
                                    index: index, trimmed: false, settings: settings, control: child)
                                return RasterDocument.from(image: try result.preview())
                            }
                        }
                    }
                    try control.checkCancelled()
                    guard let cell = made else {
                        throw DoctoredCoreError(message: "Could not build a cell for “\(item.name)”.")
                    }
                    built = try PrecisionDocumentDescriptor.sum(built, cell.ownRetainedBytes())
                    cells.append(ContactSheetCell(source: cell, label: item.name))
                }
            case .documents(let documents):
                guard !documents.isEmpty else {
                    throw DoctoredCoreError(message: "A contact sheet needs at least one document.")
                }
                _ = try RasterExport.contactSheetSize(request: request, count: documents.count)
                try control.beginCompoundOperation()
                cells = try documents.map(documentCell)
            case .files(let urls):
                guard !urls.isEmpty else {
                    throw DoctoredCoreError(message: "A contact sheet needs at least one file.")
                }
                _ = try RasterExport.contactSheetSize(request: request, count: urls.count)
                try control.beginCompoundOperation()
                stages = urls.count
                var built: UInt64 = 0
                for (k, url) in urls.enumerated() {
                    control.hostStage = cellStageLine(k + 1, of: urls.count)
                    let charge = try FlatOpenAdmission.charge(for: url)
                    if let charge {
                        _ = try RasterResources.shared.admit(scratch: charge, own: built,
                                                             remedy: ContactSheetAdmission.remedy)
                    }
                    let span = stageSpan(k, of: urls.count)
                    let opened = try BackgroundWork.wait(title: title, control: control) {
                        try WorkerTask(scratchEstimate: charge ?? 0) {
                            try control.withChildOperation(from: span.0, to: span.1) { child in
                                try RasterDocument.open(url: url, control: child)
                            }
                        }
                    }
                    try control.checkCancelled()
                    built = try PrecisionDocumentDescriptor.sum(built, opened.ownRetainedBytes())
                    cells.append(ContactSheetCell(
                        source: opened,
                        label: (url.lastPathComponent as NSString).deletingPathExtension,
                        profileRefusal: RasterDocument.flatOpenProfileRefusal(at: url), file: url))
                }
            }
            let (sheet, planBytes) = try compose(cells, layout: layout, control: control,
                                                 from: Double(stages) / Double(stages + 1))
            return ContactSheetBuild(sheet: sheet, cells: cells, planBytes: planBytes)
        }
    }

    /// Cell stage `k` of `count`'s share of the bar: the compose takes the last share.
    private static func stageSpan(_ k: Int, of count: Int) -> (Double, Double) {
        (Double(k) / Double(count + 1), Double(k + 1) / Double(count + 1))
    }

    /// One open document's cell, on main.
    private static func documentCell(_ document: ImageDocument) throws -> ContactSheetCell {
        guard let source = document.doc else {
            throw DoctoredCoreError(message: "A contact sheet source has no image loaded.")
        }
        let label = ExportNaming.baseName(of: document)
        if source.precision != nil {
            // A 16-bit document has no byte handle; its display
            // projection is the reduction a cell wants anyway, and it
            // is re-tagged so the core knows which space it is in.
            let display = try document.currentDisplayProjection()
            guard let byte = RasterDocument.from(image: display) else {
                throw DoctoredCoreError(message: "Could not build a cell for “\(label)”.")
            }
            // A Lab document's display projection is its Display P3 view, never
            // the twin's codes (#1 Lab close), so it is tagged Display P3.
            let profile = source.isLab ? RasterProfile.builtin(.displayP3) : source.iccProfile
            let tagged = try profile.flatMap { try byte.assigningProfile($0) } ?? byte
            return ContactSheetCell(source: tagged, label: label)
        }
        return ContactSheetCell(source: source, label: label)
    }

    /// One caption strip, rendered with AppKit into straight sRGB RGBA8 — the
    /// ONE place this feature draws type. Black on a light background, white
    /// on a dark one, by Rec.709 luma, so the text is legible on whatever the
    /// layout's background colour is.
    static func captionImage(_ text: String, width: Int, height: Int,
                             background: String) -> RasterImage? {
        guard width > 0, height > 0, !text.isEmpty else { return nil }
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        let dark = luma(of: background) < 0.5
        let colour = dark ? NSColor.white : NSColor.black
        let attributes: [NSAttributedString.Key: Any] = [
            .font: DS.sans(11),
            .foregroundColor: colour,
        ]
        guard let pixels = Bitmap.renderStraightRGBA(
            width: width, height: height, appKit: true, space: space, { _ in
                let string = NSAttributedString(string: text, attributes: attributes)
                let size = string.size()
                let origin = NSPoint(x: max(0, (CGFloat(width) - size.width) / 2),
                                     y: max(0, (CGFloat(height) - size.height) / 2))
                string.draw(at: origin)
                return true
            }) else { return nil }
        return RasterImage.from(rgba: pixels, width: width, height: height)
    }

    /// Rec.709 luma of `#rrggbb` / `#rrggbbaa`, in [0,1]. An unparsable
    /// colour is treated as light, which is the default background.
    private static func luma(of background: String) -> Double {
        let body = background.hasPrefix("#") ? String(background.dropFirst()) : background
        guard body.count == 6 || body.count == 8,
              let value = UInt32(body.prefix(6), radix: 16) else { return 1.0 }
        let r = Double((value >> 16) & 0xff) / 255.0
        let g = Double((value >> 8) & 0xff) / 255.0
        let b = Double(value & 0xff) / 255.0
        return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// Composes the sheet as `build`'s last stage, off main under a child of
    /// `control` spanning `[start, 1]`. The captions are rendered here, on
    /// main (AppKit text); the compose's plan
    /// (`ContactSheetAdmission.composeScratch`, from the core's own sheet
    /// size and the largest cell) is admitted beside every distinct cell's
    /// own bytes before the stage starts, and returned with the sheet. A cancel
    /// throws `JobCancelled` before anything is delivered.
    private static func compose(_ cells: [ContactSheetCell], layout: ContactSheetLayout,
                                control: RasterJobControl, from start: Double) throws
        -> (sheet: RasterImage, planBytes: UInt64) {
        control.hostStage = nil
        let captions: [RasterImage?] = layout.captions && layout.captionHeight > 0
            ? cells.map { captionImage($0.label, width: layout.cellWidth,
                                       height: layout.captionHeight, background: layout.background) }
            : []
        let request = layout.requestJSON
        let sources = cells.map(\.source)
        let (width, height, _) = try RasterExport.contactSheetSize(request: request,
                                                                  count: sources.count)
        let largest = sources.map { UInt64($0.width) * UInt64($0.height) }.max() ?? 0
        let plan = try ContactSheetAdmission.composeScratch(sheetWidth: width, sheetHeight: height,
                                                            largestCellPixels: largest)
        var seen = Set<ObjectIdentifier>()
        var own: UInt64 = 0
        for source in sources where seen.insert(ObjectIdentifier(source)).inserted {
            own = try PrecisionDocumentDescriptor.sum(own, source.ownRetainedBytes())
        }
        _ = try RasterResources.shared.admit(scratch: plan, own: own,
                                             remedy: ContactSheetAdmission.remedy)
        let sheet = try BackgroundWork.wait(title: title, control: control) {
            try WorkerTask(scratchEstimate: plan) {
                try control.withChildOperation(from: start, to: 1) { child in
                    try RasterExport.contactSheetCompose(request: request, sources: sources,
                                                         captions: captions, control: child)
                }
            }
        }
        try control.checkCancelled()
        return (sheet, plan)
    }

    /// Deliver a composed sheet. `outputRefusal` is checked by the CALLER
    /// before composing as well, so no work is done for a request that cannot
    /// land; it is repeated here because this is the last gate. `title` is
    /// the `.document` output's title ("<base> Contact Sheet" for one
    /// document's sheet, "Contact Sheet" from sources); the export output
    /// names its file from `baseName` and the pattern and ignores `title`.
    static func deliver(_ sheet: RasterImage, output: ContactSheetOutput, baseName: String,
                        title: String, date: Date) throws -> ContactSheetOutcome {
        let width = sheet.width
        let height = sheet.height
        switch output {
        case .document:
            guard let document = ImageDocument.makeUntitled(with: sheet,
                                                            profile: RasterProfile.builtin(.sRGB))
            else {
                throw DoctoredCoreError(message: "Could not create a document for the contact sheet.")
            }
            document.displayName = title
            NSDocumentController.shared.addDocument(document)
            document.makeWindowControllers()
            document.showWindows()
            return ContactSheetOutcome(document: document, url: nil, result: nil, cells: 0,
                                       width: width, height: height, planBytes: 0)
        case .export(let settings, let destination, let pattern, let preset):
            if let refusal = outputRefusal(output) {
                throw DoctoredCoreError(message: refusal)
            }
            guard let source = RasterDocument.from(image: sheet) else {
                throw DoctoredCoreError(message: "Could not prepare the contact sheet for export.")
            }
            let tagged = try source.assigningProfile(RasterProfile.builtin(.sRGB)) ?? source
            let folder = URL(fileURLWithPath: (destination as NSString).expandingTildeInPath,
                             isDirectory: true)
            var isDirectory: ObjCBool = false
            guard FileManager.default.fileExists(atPath: folder.path, isDirectory: &isDirectory),
                  isDirectory.boolValue else {
                throw DoctoredCoreError(
                    message: "The export destination folder \(folder.path) does not exist.")
            }
            let result = try ExportCapture.hostFinish(
                tagged.exportEncoded(flat: nil, request: settings.requestJSON),
                settings: settings)
            let info = try result.info()
            let base = try RasterExport.expandName(
                pattern: pattern,
                tokens: ExportNaming.tokens(
                    name: baseName,
                    width: (info["width"] as? NSNumber)?.intValue ?? width,
                    height: (info["height"] as? NSNumber)?.intValue ?? height,
                    format: settings.format, date: date, preset: preset ?? ""))
            let url = folder.appendingPathComponent(base)
                .appendingPathExtension(settings.format.fileExtension)
            guard !FileManager.default.fileExists(atPath: url.path) else {
                throw DoctoredCoreError(
                    message: "\(url.path) already exists. A contact sheet never overwrites a file.")
            }
            try result.write(to: url, overwrite: false)
            return ContactSheetOutcome(document: nil, url: url, result: result, cells: 0,
                                       width: width, height: height, planBytes: 0)
        }
    }

    /// A sheet from open documents or files, delivered under "Contact Sheet":
    /// Items ▸ Open documents and Files… in the dialog, and MCP
    /// `contact_sheet_from_sources`. It records NO Action step, for the dialog
    /// and MCP alike: such a sheet has no single document to replay against
    /// (`Action.notAStepReason`), so only `contact_sheet` is a step.
    static func fromSources(_ source: ContactSheetSource, layout: ContactSheetLayout,
                            output: ContactSheetOutput) throws -> ContactSheetOutcome {
        if let refusal = outputRefusal(output) {
            throw DoctoredCoreError(message: refusal)
        }
        let built = try build(source, layout: layout)
        let outcome = try deliver(built.sheet, output: output, baseName: title, title: title,
                                  date: Date())
        return ContactSheetOutcome(
            document: outcome.document, url: outcome.url, result: outcome.result,
            cells: built.cells.count, width: outcome.width, height: outcome.height,
            planBytes: built.planBytes,
            profileRefusals: built.cells.compactMap { cell in
                guard let file = cell.file, let sentence = cell.profileRefusal else { return nil }
                return (file: file, sentence: sentence)
            })
    }
}

extension ImageDocument {
    /// The RECORDABLE form: a contact sheet of THIS document's own items, in
    /// `order`. `ContactSheet.fromSources` has no document to replay against and
    /// is deliberately not a step.
    func contactSheet(items: LayerExportItems, order: ContactSheetOrder = .panel,
                      layout: ContactSheetLayout,
                      output: ContactSheetOutput) throws -> ContactSheetOutcome {
        if let refusal = ContactSheet.outputRefusal(output) {
            throw DoctoredCoreError(message: refusal)
        }
        let built = try ContactSheet.build(.layers(self, items, order), layout: layout)
        let base = ExportNaming.baseName(of: self)
        // Always "<base> Contact Sheet", so a sheet of a sheet never repeats its source's title.
        let outcome = try ContactSheet.deliver(built.sheet, output: output, baseName: base,
                                               title: "\(base) Contact Sheet", date: Date())
        var arguments: [String: Any] = ["items": items.rawValue, "order": order.rawValue,
                                        "layout": layout.json]
        switch output {
        case .document:
            arguments["output"] = ["kind": "document"]
        case .export(let settings, let destination, let pattern, let preset):
            arguments["output"] = ["kind": "export", "settings": settings.json,
                                   "destination": destination, "pattern": pattern,
                                   "preset": preset ?? ""]
        }
        ActionRecorder.shared.record(
            [ActionStep(tool: "contact_sheet", arguments: arguments,
                        note: "File ▸ Contact Sheet…")],
            on: self)
        return ContactSheetOutcome(document: outcome.document, url: outcome.url,
                                   result: outcome.result, cells: built.cells.count,
                                   width: outcome.width, height: outcome.height,
                                   planBytes: built.planBytes)
    }
}
