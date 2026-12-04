import AppKit

/// File ▸ Export Again's record: the last export made through File ▸ Export As (a raster sheet,
/// PSD… or PDF…), its options and the folder it was written into. It lives in a hidden
/// `.last-export` file in the export preset folder, so the preset listing (which skips hidden
/// files) never shows it as a preset or a broken row. Quick Export, Export Layers, Contact Sheet
/// and the MCP tools never write it: it is an app-wide UI preference, and every MCP export tool
/// takes explicit settings.
struct LastExport: Equatable {
    enum Kind: Equatable {
        case raster(ExportSettings)
        case psd(container: LayeredContainer, mode: PSDExportMode)
        case pdf(PDFExportOptions)
    }

    let kind: Kind
    /// The absolute path of the folder the last file was written into.
    let folder: String

    static let fileName = ".last-export"
    static let maximumBytes = 4096
    private static let schemaVersion = 1

    static var url: URL { ExportPresetLibrary.directory.appendingPathComponent(fileName) }

    /// The format the Export Again item names.
    var menuName: String {
        switch kind {
        case .raster(let settings): return settings.format.menuName
        case .psd(let container, _):
            switch container {
            case .psd: return "PSD"
            case .psb: return "PSB"
            case .tiff: return "Layered TIFF"
            }
        case .pdf: return "PDF"
        }
    }

    var menuTitle: String { "Export Again (\(menuName))" }

    /// The recorded folder, or nil when it is no longer an existing directory: exports never
    /// create a folder.
    var folderURL: URL? {
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: folder, isDirectory: &isDirectory),
              isDirectory.boolValue else { return nil }
        return URL(fileURLWithPath: folder, isDirectory: true)
    }

    // MARK: - The file

    /// The stored record, or nil when the file is absent, larger than `maximumBytes`,
    /// unreadable or not this schema whole. Never throws.
    static func load() -> LastExport? {
        let path = url.path
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: path),
              let size = attributes[.size] as? NSNumber, size.intValue <= maximumBytes,
              let data = FileManager.default.contents(atPath: path), data.count <= maximumBytes,
              let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else { return nil }
        return decode(object)
    }

    /// Records `kind` as written to `url`, then updates the File menu's Export Again item. A
    /// failed record is ignored: it never fails or reports on an export that was written.
    static func record(_ kind: Kind, wrote url: URL) {
        let entry = LastExport(kind: kind, folder: url.deletingLastPathComponent().path)
        if let data = try? JSONSerialization.data(withJSONObject: entry.json,
                                                  options: [.sortedKeys]),
           data.count <= maximumBytes {
            _ = try? PreferenceLibrary<ExportPresetCodec>.locked(create: true) {
                try DurableFile.write(data, to: Self.url)
            }
        }
        AppDelegate.refreshExportAgain(in: NSApp.mainMenu)
    }

    /// `folder/<base>.<extension>` for a direct Export Again write, the first free name
    /// (`QuickExportNaming.firstFree`), so a taken name gets `-2`, `-3`, … and nothing is
    /// replaced. `<base>` is the document's base name through the core's naming pattern
    /// `{name}`, so a name that is not a plain file name throws the core's refusal and the
    /// result is always a direct child of `folder`.
    static func destination(in folder: URL, for document: ImageDocument,
                            format: ExportFormat) throws -> URL {
        // The expansion requires every one of these keys; `{name}` reads only the name.
        let base = try RasterExport.expandName(
            pattern: "{name}",
            tokens: ExportNaming.tokens(name: ExportNaming.baseName(of: document), width: 0,
                                        height: 0, format: format, date: Date(), preset: ""))
        return try QuickExportNaming.firstFree(
            folder.appendingPathComponent(base).appendingPathExtension(format.fileExtension))
    }

    // MARK: - Schema

    private var json: [String: Any] {
        var object: [String: Any] = ["schema_version": Self.schemaVersion, "folder": folder]
        switch kind {
        case .raster(let settings):
            object["kind"] = "raster"
            object["settings"] = settings.json
        case .psd(let container, let mode):
            object["kind"] = "psd"
            object["container"] = container.rawValue
            object["mode"] = mode.rawValue
        case .pdf(let options):
            object["kind"] = "pdf"
            object["compression"] = options.compression.rawValue
            object["bit_depth"] = options.bitDepth
            object["jpeg_quality"] = options.jpegQuality
        }
        return object
    }

    /// The record `object` holds, or nil for anything not read whole: an unknown
    /// `schema_version` or `kind`, a missing or extra key, or `settings` the decoder refuses.
    private static func decode(_ object: [String: Any]) -> LastExport? {
        guard (object["schema_version"] as? NSNumber)?.intValue == schemaVersion,
              let folder = object["folder"] as? String, folder.hasPrefix("/"),
              let kindName = object["kind"] as? String else { return nil }
        let common: Set<String> = ["schema_version", "folder", "kind"]
        let keys = Set(object.keys)
        let kind: Kind
        switch kindName {
        case "raster":
            guard keys == common.union(["settings"]),
                  let settings = object["settings"] as? [String: Any],
                  let decoded = try? ExportSettings.decode(settings) else { return nil }
            kind = .raster(decoded)
        case "psd":
            guard keys == common.union(["container", "mode"]),
                  let containerName = object["container"] as? String,
                  let container = LayeredContainer(rawValue: containerName),
                  let modeName = object["mode"] as? String,
                  let mode = PSDExportMode(rawValue: modeName)
            else { return nil }
            kind = .psd(container: container, mode: mode)
        case "pdf":
            guard keys == common.union(["compression", "bit_depth", "jpeg_quality"]),
                  let compressionName = object["compression"] as? String,
                  let compression = PDFCompression(rawValue: compressionName),
                  let depth = (object["bit_depth"] as? NSNumber)?.intValue,
                  depth == 8 || depth == 16,
                  let quality = (object["jpeg_quality"] as? NSNumber)?.intValue
            else { return nil }
            kind = .pdf(PDFExportOptions(compression: compression, bitDepth: depth,
                                         jpegQuality: quality))
        default:
            return nil
        }
        return LastExport(kind: kind, folder: folder)
    }
}
