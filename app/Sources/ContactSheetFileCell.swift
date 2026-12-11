import Foundation
import UniformTypeIdentifiers

/// A contact sheet's file cell: what a file may be, which of File ▸ Open's decodes opens it and
/// what that open is charged, as a stage of `ContactSheet.build`. The route follows
/// `ImageDocument.openDocument(at:)`'s order — a native file, then a camera RAW, then a host
/// still, then the core — and every cell is 8-bit: the sheet is composed at 8 bits, so no cell
/// pays for a 16-bit master it would only reduce. Every opened file is then reduced to its cell
/// (`dr_contact_sheet_cell`, the compose's own per-cell step) before the next file opens, so the
/// built cells hold reduced pictures and a folder is charged by its largest file.
enum ContactSheetFileCell {
    /// The containers the core's flat open (`RasterDocument.open`) reads.
    static let coreTypes: [UTType] = [.png, .jpeg, .tiff, .bmp, .gif, .webP]
        + [UTType("com.adobe.photoshop-image")].compactMap { $0 }

    /// The stills the platform decodes (`HostStillDecoder`), as File ▸ Open's host open does.
    static let hostStillTypes: [UTType] = [.heic, .heif]
        + ["public.jpeg-xl", "public.avif", "public.jpeg-2000"].compactMap { UTType($0) }

    /// Which decode opens a file cell.
    enum Route {
        /// `RasterDocument.open`, whose error names the file when it cannot read it.
        case core
        /// `HostSourceWork`'s 8-bit decode of the still alone.
        case hostStill
        /// `ImageDocument.openRetainedRaw`'s default development at 8 bits, rasterized.
        case cameraRaw(RawProbe)
    }

    /// A file's type: its content type, else its extension's.
    static func contentType(of url: URL) -> UTType? {
        (try? url.resourceValues(forKeys: [.contentTypeKey]))?.contentType
            ?? UTType(filenameExtension: url.pathExtension)
    }

    /// `openDocument(at:)`'s ladder for a cell: a native file never takes a platform decode, a
    /// camera RAW is one only when Core Image can develop it, and a host still is known by its
    /// type. Anything else takes the core's open.
    static func route(_ url: URL) -> Route {
        if ImageDocument.hasNativeSignature(at: url) { return .core }
        if RawImage.isRawFile(url), let probe = RawImage.inspect(url: url) {
            return .cameraRaw(probe)
        }
        if let type = contentType(of: url),
           hostStillTypes.contains(where: { type.conforms(to: $0) }) {
            return .hostStill
        }
        return .core
    }

    /// Main thread. Charges, admits and opens one file cell, then reduces it to `layout`'s cell
    /// (`reduce`), as `span` of `control`'s compound operation, with the cells already built as
    /// its `own` bytes: the open takes the first half of the span (the core's open reports into
    /// it) and the reduction the second. Each route is charged the figure its File ▸ Open
    /// admits: a core JPEG/PNG open `FlatOpenAdmission.charge(for:)` (other core containers are
    /// not charged before decoding, there as here), an 8-bit host still the larger of
    /// `HostStillDecoder.openScratch` and its capture's `scratch` (a deeper one the capture's),
    /// and a camera RAW `RawSourceWork.scratch`. Every route's document is then reduced, so the
    /// cell keeps only its reduced picture and the full-size document ends with this call. A host
    /// still's and a camera RAW's own inner waits and the reduction join the action's one panel;
    /// their failures name the file (`cellRefusal`).
    static func open(_ url: URL, layout: ContactSheetLayout, built: UInt64,
                     control: RasterJobControl, span: (Double, Double)) throws -> ContactSheetCell {
        let label = (url.lastPathComponent as NSString).deletingPathExtension
        let mid = (span.0 + span.1) / 2
        let source: RasterDocument
        var profileRefusal: String?
        switch route(url) {
        case .core:
            (source, profileRefusal) = try openCore(url, built: built, control: control,
                                                    span: (span.0, mid))
        case .hostStill:
            source = try openHostStill(url, built: built, control: control)
        case .cameraRaw(let probe):
            source = try openCameraRaw(probe, built: built, control: control)
        }
        let reduced = try reduce(source, url: url, layout: layout, built: built, control: control,
                                 span: (mid, span.1))
        return ContactSheetCell(source: reduced, label: label, profileRefusal: profileRefusal,
                                file: url)
    }

    /// A failure opening `url` as a cell, naming the file; a cancel passes through unchanged.
    static func cellRefusal(_ url: URL, _ error: Error) -> Error {
        if error is JobCancelled { return error }
        if let cocoa = error as? CocoaError, cocoa.code == .userCancelled { return error }
        return DoctoredCoreError(message: "“\(url.lastPathComponent)” could not be opened as a "
            + "contact sheet cell: " + error.localizedDescription)
    }

    /// `body`, its failure worded by `cellRefusal`.
    private static func refusing<T>(_ url: URL, _ body: () throws -> T) throws -> T {
        do { return try body() } catch { throw cellRefusal(url, error) }
    }

    /// The core's flat open and its profile refusal, its errors as they are.
    private static func openCore(_ url: URL, built: UInt64, control: RasterJobControl,
                                 span: (Double, Double)) throws
        -> (RasterDocument, String?) {
        let charge = try FlatOpenAdmission.charge(for: url)
        if let charge {
            _ = try RasterResources.shared.admit(scratch: charge, own: built,
                                                 remedy: ContactSheetAdmission.remedy)
        }
        let opened = try BackgroundWork.wait(title: ContactSheet.title, control: control) {
            try WorkerTask(scratchEstimate: charge ?? 0) {
                try control.withChildOperation(from: span.0, to: span.1) { child in
                    try RasterDocument.open(url: url, control: child)
                }
            }
        }
        return (opened, RasterDocument.flatOpenProfileRefusal(at: url))
    }

    /// `source` reduced to `layout`'s cell exactly as the compose reduces it
    /// (`RasterExport.contactSheetCell`), as `span` of `control`'s compound operation. Admitted
    /// at `ContactSheetAdmission.cellScratch` with the full-size source and the cells already
    /// built as its `own` bytes, before the next file opens; its failure names the file.
    private static func reduce(_ source: RasterDocument, url: URL, layout: ContactSheetLayout,
                               built: UInt64, control: RasterJobControl,
                               span: (Double, Double)) throws -> RasterDocument {
        let request = layout.requestJSON
        let plan = try ContactSheetAdmission.cellScratch(
            cellWidth: layout.cellWidth, cellHeight: layout.cellHeight,
            sourcePixels: UInt64(source.width) * UInt64(source.height))
        _ = try RasterResources.shared.admit(
            scratch: plan, own: PrecisionDocumentDescriptor.sum(built, source.ownRetainedBytes()),
            remedy: ContactSheetAdmission.remedy)
        return try refusing(url) { () throws -> RasterDocument in
            try BackgroundWork.wait(title: ContactSheet.title, control: control) {
                try WorkerTask(scratchEstimate: plan) {
                    try control.withChildOperation(from: span.0, to: span.1) { child in
                        try RasterExport.contactSheetCell(request: request, source: source,
                                                          control: child)
                    }
                }
            }
        }
    }

    /// `ImageDocument.openHostSource`'s 8-bit still, without its metadata, PPI and mattes pass
    /// (a cell needs only pixels and profile) and without Live Photo pairing: the still alone.
    /// A gain-map photo is its SDR base and a PQ or HLG still is refused, by the decoder.
    private static func openHostStill(_ url: URL, built: UInt64,
                                      control: RasterJobControl) throws -> RasterDocument {
        let (input, charge) = try refusing(url) { () throws -> (HostSourceInput, UInt64) in
            let input = try HostSourceInput(files: [("still", url)])
            guard let still = input.entries.first, let depth = still.depth, depth <= 8 else {
                return (input, input.scratch)
            }
            let open = try HostStillDecoder.openScratch(width: still.width, height: still.height,
                                                        encoded: still.bytes)
            return (input, max(open, input.scratch))
        }
        _ = try RasterResources.shared.admit(scratch: charge, own: built,
                                             remedy: ContactSheetAdmission.remedy)
        return try refusing(url) { () throws -> RasterDocument in
            let prepared = try HostSourceWork.capture(input)
            return try BackgroundWork.wait(title: ContactSheet.title, control: control) {
                try WorkerTask(scratchEstimate: input.scratch) {
                    try HostSourceWork.initialDocument(prepared, highDepth: false)
                }
            }
        }
    }

    /// `ImageDocument.openRetainedRaw`'s default development at 8 bits (`StackLoad.opened`'s
    /// headless modes, with `.rgba8`), rasterized (`StackLoad.plainRaster`) so the cell keeps
    /// neither the camera file nor its master.
    private static func openCameraRaw(_ probe: RawProbe, built: UInt64,
                                      control: RasterJobControl) throws -> RasterDocument {
        let url = probe.url
        let charge = try refusing(url) {
            try RawSourceWork.scratch(width: Int(probe.pixelSize.width),
                                      height: Int(probe.pixelSize.height),
                                      encoded: RawSourceSnapshot.size(url))
        }
        _ = try RasterResources.shared.admit(scratch: charge, own: built,
                                             remedy: ContactSheetAdmission.remedy)
        return try refusing(url) { () throws -> RasterDocument in
            let opened: ImageDocument.Opened
            do {
                let previousRaw = RawImportRequest.mode
                RawImportRequest.mode = .headless(RawDevelopSettings())
                defer { RawImportRequest.mode = previousRaw }
                let previousPrecision = PrecisionImportRequest.mode
                PrecisionImportRequest.mode = .rgba8
                defer { PrecisionImportRequest.mode = previousPrecision }
                opened = try ImageDocument.openRetainedRaw(probe)
            }
            let developed = opened.doc
            return try BackgroundWork.wait(title: ContactSheet.title, control: control) {
                try WorkerTask(scratchEstimate: charge) { try StackLoad.plainRaster(developed) }
            }
        }
    }
}
