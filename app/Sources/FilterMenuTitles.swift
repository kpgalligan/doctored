import Foundation

/// What a filter id is called where a person reads it: the menu command's title. The History
/// step an agent `apply_filter` adds, an Actions row and the Repeat Last menu item all read it, so
/// an agent's Sepia and the menu's Sepia are one name. The ids themselves stay the agent's
/// vocabulary (a reply's `filter`, a recorded step's arguments).
enum FilterMenuTitles {
    /// The menu title of `filter`, nil for an id neither table knows. An adjustment op's
    /// `AdjustmentLayerOp.displayName` (`adjust` is the Brightness/Contrast/Saturation
    /// command's id, `bcs` its op's), else `FloatDocument.filterNames`, the Filter menu's titles.
    static func title(for filter: String) -> String? {
        AdjustmentLayerOp(rawValue: filter == "adjust" ? "bcs" : filter)?.displayName
            ?? FloatDocument.filterNames[filter]
    }

    /// The History name of a filter edit: its menu title, or "Apply <id>" for an id with none.
    static func historyName(for filter: String) -> String {
        title(for: filter) ?? "Apply \(filter)"
    }
}
