import Foundation
import UniformTypeIdentifiers

/// A contact sheet's file cell: what a file may be and how one is charged,
/// admitted and opened as a stage of `ContactSheet.build`.
enum ContactSheetFileCell {
    /// The containers the core's flat open (`RasterDocument.open`) reads.
    static let coreTypes: [UTType] = [.png, .jpeg, .tiff, .bmp, .gif, .webP]
        + [UTType("com.adobe.photoshop-image")].compactMap { $0 }

    /// A file's type: its content type, else its extension's.
    static func contentType(of url: URL) -> UTType? {
        (try? url.resourceValues(forKeys: [.contentTypeKey]))?.contentType
            ?? UTType(filenameExtension: url.pathExtension)
    }

    /// Main thread. Charges, admits and opens one file cell as `span` of `control`'s compound
    /// operation: a core JPEG/PNG open is charged `FlatOpenAdmission.charge(for:)` as
    /// `openDocument(at:)` charges it, with the cells already built as its `own` bytes.
    static func open(_ url: URL, built: UInt64, control: RasterJobControl,
                     span: (Double, Double)) throws -> ContactSheetCell {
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
        return ContactSheetCell(
            source: opened,
            label: (url.lastPathComponent as NSString).deletingPathExtension,
            profileRefusal: RasterDocument.flatOpenProfileRefusal(at: url), file: url)
    }
}
