import Foundation

/// The Assistant transcript's text for one `tool_call`: a one-line summary of its
/// arguments after the tool's name, and every argument, pretty-printed, as that line's
/// tooltip.
enum AssistantToolCallText {
    /// The summary's length in characters before it is cut.
    static let limit = 70

    /// ` (key: value, …)`, keys sorted and `document_id` left out (the panel's document is
    /// implied), cut to `limit` characters at a word boundary with "…"; "" when nothing remains.
    /// A string prints as it is, its newlines and tabs as spaces; a nested object or array
    /// prints as `{…}` or `[…]` (`{}` or `[]` when empty), so the line never breaks.
    static func summary(_ arguments: Any?) -> String {
        guard let arguments = arguments as? [String: Any] else { return "" }
        let joined = arguments.keys.sorted()
            .filter { $0 != "document_id" }
            .map { "\($0): \(value(arguments[$0]))" }
            .joined(separator: ", ")
        let text = cut(joined)
        return text.isEmpty ? "" : " (\(text))"
    }

    /// Every argument as pretty-printed JSON with sorted keys; nil when there are none.
    static func detail(_ arguments: Any?) -> String? {
        guard let arguments = arguments as? [String: Any], !arguments.isEmpty,
            JSONSerialization.isValidJSONObject(arguments),
            let data = try? JSONSerialization.data(
                withJSONObject: arguments,
                options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private static func value(_ value: Any?) -> String {
        switch value {
        case let text as String:
            return String(text.map { $0.isNewline || $0 == "\t" ? " " : $0 })
        case let number as NSNumber:
            // JSONSerialization reads true and false as CFBoolean, every other number as NSNumber.
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                return number.boolValue ? "true" : "false"
            }
            return number.stringValue
        case let object as [String: Any]:
            return object.isEmpty ? "{}" : "{…}"
        case let array as [Any]:
            return array.isEmpty ? "[]" : "[…]"
        case nil, is NSNull:
            return "null"
        case let other?:
            return String(describing: other)
        }
    }

    /// `text` within `limit`: the longest prefix that ends before a space (a trailing comma
    /// dropped), else the first `limit` characters, then "…".
    private static func cut(_ text: String) -> String {
        guard text.count > limit else { return text }
        let characters = Array(text)
        var end = limit
        while end > 0 && characters[end] != " " { end -= 1 }
        var prefix = end > 0 ? characters[..<end] : characters[..<limit]
        if prefix.last == "," { prefix = prefix.dropLast() }
        return String(prefix) + "…"
    }
}
