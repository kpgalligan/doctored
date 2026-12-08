import Foundation

// The default names a new group, adjustment layer or fill layer takes: the ONE rule every
// creating site (the UI commits and their MCP twins, at every depth and colour mode) asks, so a
// second layer of a kind never repeats the first one's name.

extension RasterDocument {
    /// `base` when no entry is named `base`; otherwise "\(base) \(n)" with the
    /// lowest n >= 2 that no entry carries. Names are compared exactly, over
    /// every entry (groups included, at any depth), so the number reads as the
    /// next free one after a rename or a delete, not as a count.
    func unusedLayerName(_ base: String) -> String {
        let names = entryNames()
        guard names.contains(base) else { return base }
        var n = 2
        while names.contains("\(base) \(n)") { n += 1 }
        return "\(base) \(n)"
    }

    /// "Group \(n)" with the lowest n >= 1 that no entry carries, so a
    /// document's first group is Group 1 whatever else it holds.
    func unusedGroupName() -> String {
        let names = entryNames()
        var n = 1
        while names.contains("Group \(n)") { n += 1 }
        return "Group \(n)"
    }

    /// Every entry's name, groups included.
    private func entryNames() -> Set<String> {
        Set((0..<layerCount).compactMap { layerInfo($0)?.name })
    }
}
