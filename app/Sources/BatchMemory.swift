import Foundation

/// File ▸ Automate ▸ Batch…'s memory of its last run: the input and output folders, the flat
/// copy's format, JPEG quality, embed and strip choices, the naming template as typed, and the
/// Deliver-with preset by name. The window restores it on every opening and records it when Run
/// starts a run (`BatchWindowController+Setup.swift`); Cancel records nothing.
///
/// It lives in a hidden `.last-batch` file in the actions folder rather than in UserDefaults:
/// owned test launches share the person's `com.kgalligan.Doctored` defaults, so a drive's
/// scratch folders would become the person's remembered ones, while `DR_ACTIONS_DIR` gives each
/// owned launch and probe a folder of its own. `ActionLibrary` lists with `.skipsHiddenFiles` and
/// reads only `.json`, so the file never shows as an action or a broken row. A remembered folder
/// that no longer exists reads "None chosen" (`existingFolder`), and a preset that has gone
/// falls back to Flat copy.
///
/// No MCP twin: this is window state, not an edit, and `run_batch` takes every setting as an
/// explicit argument; it neither reads nor writes the file.
struct BatchMemory: Equatable {
    /// The absolute path of the input folder.
    var inputFolder: String?
    /// The window's own Output choice, kept while a preset supplies the destination too.
    var outputFolder: String?
    /// One of `ExportFormat.flatSaveCases`.
    var format: ExportFormat
    var jpegQuality: Int
    var embedProfile: Bool
    var stripMetadata: Bool
    var nameTemplate: String
    /// The Deliver-with preset's name; nil is Flat copy.
    var presetName: String?

    static let fileName = ".last-batch"
    static let maximumBytes = 4096
    private static let schemaVersion = 1

    static var url: URL { ActionLibrary.directory.appendingPathComponent(fileName) }

    /// The stored record, or nil when the file is absent, larger than `maximumBytes`,
    /// unreadable or not this schema whole. Never throws.
    static func load() -> BatchMemory? {
        let path = url.path
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: path),
              let size = attributes[.size] as? NSNumber, size.intValue <= maximumBytes,
              let data = FileManager.default.contents(atPath: path), data.count <= maximumBytes,
              let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else { return nil }
        return decode(object)
    }

    /// Writes the record, creating the actions folder. A failed write is ignored: the memory
    /// never fails or reports on the run that is starting.
    func record() {
        guard let data = try? JSONSerialization.data(withJSONObject: json, options: [.sortedKeys]),
              data.count <= Self.maximumBytes else { return }
        try? FileManager.default.createDirectory(
            at: ActionLibrary.directory, withIntermediateDirectories: true)
        try? DurableFile.write(data, to: Self.url)
    }

    /// `path` as a folder URL when it names an existing directory, else nil.
    static func existingFolder(_ path: String?) -> URL? {
        guard let path, path.hasPrefix("/") else { return nil }
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory),
              isDirectory.boolValue else { return nil }
        return URL(fileURLWithPath: path, isDirectory: true)
    }

    // MARK: - Schema

    private var json: [String: Any] {
        var object: [String: Any] = [
            "schema_version": Self.schemaVersion,
            "format": format.fileExtension,
            "jpeg_quality": jpegQuality,
            "embed_profile": embedProfile,
            "strip_metadata": stripMetadata,
            "name_template": nameTemplate,
        ]
        if let inputFolder { object["input_folder"] = inputFolder }
        if let outputFolder { object["output_folder"] = outputFolder }
        if let presetName { object["preset"] = presetName }
        return object
    }

    /// The record `object` holds, or nil for anything not read whole: another
    /// `schema_version`, a missing or unknown key, a format that is not a flat save's, or a
    /// folder that is not an absolute path.
    private static func decode(_ object: [String: Any]) -> BatchMemory? {
        let required: Set<String> = [
            "schema_version", "format", "jpeg_quality", "embed_profile", "strip_metadata",
            "name_template",
        ]
        let keys = Set(object.keys)
        guard required.isSubset(of: keys),
              keys.isSubset(of: required.union(["input_folder", "output_folder", "preset"])),
              (object["schema_version"] as? NSNumber)?.intValue == schemaVersion,
              let formatName = object["format"] as? String,
              let format = ExportFormat.from(fileExtension: formatName),
              ExportFormat.flatSaveCases.contains(format),
              let quality = (object["jpeg_quality"] as? NSNumber)?.intValue,
              let embed = object["embed_profile"] as? Bool,
              let strip = object["strip_metadata"] as? Bool,
              let template = object["name_template"] as? String
        else { return nil }
        var folders: [String?] = []
        for key in ["input_folder", "output_folder"] {
            guard let value = object[key] else {
                folders.append(nil)
                continue
            }
            guard let path = value as? String, path.hasPrefix("/") else { return nil }
            folders.append(path)
        }
        var preset: String?
        if let value = object["preset"] {
            guard let name = value as? String else { return nil }
            preset = name
        }
        return BatchMemory(
            inputFolder: folders[0], outputFolder: folders[1], format: format,
            jpegQuality: quality, embedProfile: embed, stripMetadata: strip,
            nameTemplate: template, presetName: preset)
    }
}
