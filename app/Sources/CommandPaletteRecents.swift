import Foundation

/// The commands the Command Palette ran last, which an empty query lists
/// first (`CommandPalette.matches`).
///
/// Each is remembered by its menu PATH (`CommandPaletteItem.path`,
/// `Image ▸ Adjustments ▸ Levels…`), not by its title or selector: two rows
/// can share a title, and items can share an action and tell themselves
/// apart by tag, while a path names exactly the row a person picked. A
/// command that is renamed, moved or removed simply stops matching and
/// drops out of the list, with nothing to migrate.
///
/// An app-wide VIEW PREFERENCE in `UserDefaults`, like `EditorWindowMemory`,
/// so it has no MCP twin (app/CLAUDE.md's exemption): it changes no
/// document, has no undo step, and a model names its commands outright
/// rather than opening a palette. It is never read or written under
/// automation (`AutomationLaunch.isCurrent`, which a demo take's scratch
/// socket sets too), so an owned launch neither shows the owner's recent
/// commands nor adds to them.
enum CommandPaletteRecents {
    /// Eight: the palette shows eight rows without scrolling, so a full list
    /// of recents is still one glance, and the menu's own commands start
    /// right under it.
    static let limit = 8
    /// `[String]` of menu paths, most recent first.
    static let defaultsKey = "CommandPaletteRecentCommands"

    static var isEnabled: Bool { !AutomationLaunch.isCurrent }

    /// The stored paths, most recent first, at most `limit`; empty when
    /// there are none or the stored value is not a list of strings.
    static func paths(in defaults: UserDefaults) -> [String] {
        guard let stored = defaults.array(forKey: defaultsKey) as? [String] else { return [] }
        return Array(stored.prefix(limit))
    }

    /// Puts `path` first, removing any earlier copy of it, and keeps at most
    /// `limit`.
    static func record(_ path: String, in defaults: UserDefaults) {
        var list = paths(in: defaults).filter { $0 != path }
        list.insert(path, at: 0)
        defaults.set(Array(list.prefix(limit)), forKey: defaultsKey)
    }
}
