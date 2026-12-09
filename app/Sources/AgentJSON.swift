import Foundation

// The MCP tool result's JSON text (`AgentServer.jsonResult` and the image-plus-text replies):
// compact, keys sorted, each decimal in its shortest round-trip form (`0.15`, not
// `0.14999999999999999`, which `JSONSerialization` writes from a Double's 17 significant
// digits). A Double or Float that is a whole number below 1e15 keeps `JSONSerialization`'s
// integer digits (`2`, never `2.0`), so a reader that tells an integer from a float by its text
// sees the same value as before. `/` and every non-ASCII character are written as they are.
// The envelope (`callResult`, `errorResult`) and the catalog stay on `JSONSerialization`.

/// Why a result could not be written: a non-finite number, or a value JSON has no form for,
/// named by its key path.
struct AgentJSONError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

enum AgentJSON {
    /// Compact JSON of `object`, keys sorted, no whitespace. Throws `AgentJSONError` for a
    /// non-finite number or a value that is not a string, number, Bool, null, array or
    /// string-keyed object, as `JSONSerialization` refuses them.
    static func string(_ object: [String: Any]) throws -> String {
        var out: [UInt8] = []
        try write(object as AnyObject, path: "", into: &out)
        return String(decoding: out, as: UTF8.self)
    }

    /// Below this a whole-number Double or Float is written as integer digits, as
    /// `JSONSerialization` writes it; at and above it, in the type's own shortest form, where a
    /// Double's integer digits would print digits its 53-bit mantissa does not hold.
    private static let integerDigitsLimit = 1e15

    private static func write(_ value: AnyObject, path: String, into out: inout [UInt8]) throws {
        if value is NSNull {
            out.append(contentsOf: "null".utf8)
        } else if let number = value as? NSNumber {
            try write(number, path: path, into: &out)
        } else if let text = value as? String {
            writeString(text, into: &out)
        } else if let array = value as? [Any] {
            out.append(UInt8(ascii: "["))
            for (index, element) in array.enumerated() {
                if index > 0 { out.append(UInt8(ascii: ",")) }
                try write(element as AnyObject, path: "\(path)[\(index)]", into: &out)
            }
            out.append(UInt8(ascii: "]"))
        } else if let object = value as? [String: Any] {
            out.append(UInt8(ascii: "{"))
            for (index, key) in object.keys.sorted().enumerated() {
                if index > 0 { out.append(UInt8(ascii: ",")) }
                writeString(key, into: &out)
                out.append(UInt8(ascii: ":"))
                try write((object[key] ?? NSNull()) as AnyObject,
                          path: path.isEmpty ? key : "\(path).\(key)", into: &out)
            }
            out.append(UInt8(ascii: "}"))
        } else {
            throw AgentJSONError(message: "the result holds a value JSON cannot write "
                + "(\(type(of: value))) at \(described(path))")
        }
    }

    private static func write(_ number: NSNumber, path: String, into out: inout [UInt8]) throws {
        if let decimal = number as? NSDecimalNumber {
            let text = decimal.stringValue
            guard text != "NaN" else { throw nonFinite(path) }
            out.append(contentsOf: text.utf8)
            return
        }
        if CFGetTypeID(number) == CFBooleanGetTypeID() {
            out.append(contentsOf: (number.boolValue ? "true" : "false").utf8)
            return
        }
        let text: String
        switch String(cString: number.objCType) {
        case "d":
            let value = number.doubleValue
            guard value.isFinite else { throw nonFinite(path) }
            text = isIntegerDigits(value) ? String(Int64(value)) : value.description
        case "f":
            let value = number.floatValue
            guard value.isFinite else { throw nonFinite(path) }
            text = isIntegerDigits(Double(value)) ? String(Int64(value)) : value.description
        case "Q", "L":
            text = String(number.uint64Value)
        case "c", "C", "s", "S", "i", "I", "l", "q":
            text = String(number.int64Value)
        case let encoding:
            throw AgentJSONError(message: "the result holds a value JSON cannot write "
                + "(NSNumber \(encoding)) at \(described(path))")
        }
        out.append(contentsOf: text.utf8)
    }

    /// A whole number small enough that its integer digits are exact.
    private static func isIntegerDigits(_ value: Double) -> Bool {
        value.rounded(.towardZero) == value && abs(value) < integerDigitsLimit
    }

    /// `text` quoted, escaping `"`, `\` and U+0000–U+001F; every other byte, `/` and each
    /// non-ASCII character's UTF-8 included, is copied as it is.
    private static func writeString(_ text: String, into out: inout [UInt8]) {
        out.append(UInt8(ascii: "\""))
        for byte in text.utf8 {
            switch byte {
            case UInt8(ascii: "\""): out.append(contentsOf: #"\""#.utf8)
            case UInt8(ascii: "\\"): out.append(contentsOf: #"\\"#.utf8)
            case 0x08: out.append(contentsOf: #"\b"#.utf8)
            case 0x0C: out.append(contentsOf: #"\f"#.utf8)
            case 0x0A: out.append(contentsOf: #"\n"#.utf8)
            case 0x0D: out.append(contentsOf: #"\r"#.utf8)
            case 0x09: out.append(contentsOf: #"\t"#.utf8)
            case 0..<0x20: out.append(contentsOf: String(format: "\\u%04x", byte).utf8)
            default: out.append(byte)
            }
        }
        out.append(UInt8(ascii: "\""))
    }

    private static func nonFinite(_ path: String) -> AgentJSONError {
        AgentJSONError(message: "the result holds a non-finite number at \(described(path))")
    }

    private static func described(_ path: String) -> String {
        path.isEmpty ? "the top level" : path
    }
}
