import AppKit

// The app's vendored fonts, registered for the whole probe process. A probe has no app bundle,
// so `ATSApplicationFontsPath` (project.yml's Info.plist key) never loads `app/Resources/Fonts`,
// and `DS.sans`, `DS.mono` and `DS.display` fall back to system fonts, which lay text out wider
// than the app does. A probe set lists this file in its `ProbeSet.support`
// (`scripts/probe_build.py`) and calls `registerProbeAppFonts()` at start, before any window or
// `DS` font exists. The folder comes from this file's own compile-time path (`#filePath`, as the
// probe's sources are named absolutely), so the probe finds it from any working directory.

/// `app/Resources/Fonts` of the checkout this file was compiled from: this file's folder, up two.
let probeAppFontsDirectory: URL = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .appendingPathComponent("app/Resources/Fonts", isDirectory: true)

/// The faces `DS` asks for by name (`Theme.swift`).
let probeAppFontNames = ["SourceSans3-Regular", "SourceSans3-SemiBold", "SourceSans3-Bold",
                         "IBMPlexMono-Regular", "IBMPlexMono-Medium", "DarkerGrotesque-Black"]

/// Registers every `.ttf` and `.otf` in `probeAppFontsDirectory` for this process. Nil when each
/// file registered, or was already registered (`CTFontManagerError.alreadyRegistered`), and every
/// `probeAppFontNames` entry then resolves; otherwise one sentence naming the folder, each file
/// that failed with its CFError code, and the names that do not resolve. A folder with no font
/// file is a failure: a system copy of a face must not stand in for the vendored one unnoticed.
func registerProbeAppFonts() -> String? {
    let folder = probeAppFontsDirectory
    let listed = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
    let files = listed.filter { ["ttf", "otf"].contains($0.pathExtension.lowercased()) }
        .sorted { $0.lastPathComponent < $1.lastPathComponent }
    guard !files.isEmpty else {
        return "the app's fonts: \(folder.path) is missing or holds no .ttf or .otf file"
    }
    var failed: [String] = []
    for file in files {
        var error: Unmanaged<CFError>?
        if CTFontManagerRegisterFontsForURL(file as CFURL, .process, &error) { continue }
        let code = error.map { CFErrorGetCode($0.takeRetainedValue()) } ?? 0
        if code == CTFontManagerError.alreadyRegistered.rawValue { continue }
        failed.append("\(file.lastPathComponent) (CFError \(code))")
    }
    let unresolved = probeAppFontNames.filter { NSFont(name: $0, size: 13) == nil }
    guard !failed.isEmpty || !unresolved.isEmpty else { return nil }
    var parts: [String] = []
    if !failed.isEmpty { parts.append("\(failed.joined(separator: ", ")) did not register") }
    if !unresolved.isEmpty { parts.append("\(unresolved.joined(separator: ", ")) do not resolve") }
    return "the app's fonts in \(folder.path): " + parts.joined(separator: "; ")
}
