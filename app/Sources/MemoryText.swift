import Foundation

/// Memory amounts in binary units: the one style of the History and Snapshots
/// panels' memory lines and of History's budget pop-up, so the two panels
/// never write the same amount two ways.
enum MemoryText {
    private static let units = ["KiB", "MiB", "GiB", "TiB"]

    /// `bytes` in the largest of KiB, MiB, GiB, TiB it reaches (KiB at the least); one decimal
    /// under 10 of that unit, none from 10 up, a trailing ".0" dropped; a value that rounds to
    /// 1024 of its unit moves up one unit; 0 is "0 KiB"; a nonzero amount never prints 0
    /// ("0.1 KiB").
    static func binary(_ bytes: UInt64) -> String {
        guard bytes > 0 else { return "0 KiB" }
        var value = Double(bytes) / 1024
        var unit = 0
        while unit < units.count - 1, value >= 1024 {
            value /= 1024
            unit += 1
        }
        var text = digits(value)
        // 1,048,524 bytes is 1023.95 KiB, which would print "1024 KiB".
        if text == "1024", unit < units.count - 1 {
            value /= 1024
            unit += 1
            text = digits(value)
        }
        // A few bytes are still memory in use: never "0" for a nonzero amount.
        if text == "0" { text = "0.1" }
        return "\(text) \(units[unit])"
    }

    /// One decimal under 10, none from 10 up, a trailing ".0" dropped.
    private static func digits(_ value: Double) -> String {
        guard value < 10 else { return String(Int(value.rounded())) }
        let tenths = Int((value * 10).rounded())
        return tenths % 10 == 0 ? String(tenths / 10) : "\(tenths / 10).\(tenths % 10)"
    }
}
