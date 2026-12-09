import AppKit

// The numbers an MCP tool result writes: a decimal in its shortest round-trip form (0.15, not
// 0.14999999999999999), every other value meaning what it meant, keys sorted. Every expected text
// is a literal written here; the meaning is checked against JSONSerialization's own round trip of
// the same object. No window is shown on screen and no event is synthesized.

/// The text item of a CallToolResult `reply`.
private func resultText(_ reply: String) throws -> String {
    guard let object = try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any],
          let content = object["content"] as? [[String: Any]],
          let text = content.first?["text"] as? String else {
        throw ProbeFailure(description: "[agent result numbers] malformed result: \(reply)")
    }
    return text
}

/// "agent result numbers": `add_adjustment_layer` bcs with contrast 0.15 echoes `"contrast":0.15`
/// and `crop` at 3.875° `"angle":3.88`; `jsonResult` of a fixed object (Bools, integers to
/// Int64.max and UInt64.max, whole and fractional Doubles, an NSDecimalNumber, null, a nil
/// Optional, nested arrays and objects, a string holding a quote, a backslash, a newline, U+0001,
/// `/` and é) parses back equal to JSONSerialization's round trip, its Bools still CFBoolean and
/// its keys in sorted order, writing `2`, `0.15` and `"/"`; a Float 0.15 writes `0.15`; and the
/// writer refuses NaN, +∞ and −∞.
func verifyAgentResultNumbers() throws {
    let tag = "[agent result numbers]"
    var failures: [String] = []
    let document = try fixture(width: 96, height: 72)
    defer { document.close() }
    _ = try editor(document)
    let bcs = try agentCall("add_adjustment_layer", document, ["op": "bcs", "params": ["contrast": 0.15]])
    print("\(tag) add_adjustment_layer bcs: \(bcs.text)")
    if bcs.isError || !bcs.text.contains("\"contrast\":0.15") || bcs.text.contains("0.1499") {
        failures.append("add_adjustment_layer bcs does not echo \"contrast\":0.15: \(bcs.text)")
    }
    let crop = try agentCall("crop", document, ["x": 8, "y": 6, "width": 70, "height": 50, "angle": 3.875])
    print("\(tag) crop: \(crop.text.prefix(160))")
    if crop.isError || !crop.text.contains("\"angle\":3.88") || crop.text.contains("3.8799") {
        failures.append("crop does not echo \"angle\":3.88: \(crop.text.prefix(200))")
    }
    let missing: Int? = nil
    let object: [String: Any] = [
        "a_true": true, "b_false": false, "c_one": NSNumber(value: 1), "d_int64": Int64.max,
        "e_uint64": UInt64.max, "f_two": 2.0, "g_negative": -3.0, "h_tiny": 1e-7, "i_huge": 1e20,
        "j_decimal": NSDecimalNumber(string: "0.15"), "k_null": NSNull(), "l_missing": missing as Any,
        "m_nested": ["inner": [1, 2.5, ["deep": "value"]], "empty": [] as [Any]],
        "n_text": "quote\" backslash\\ newline\n control\u{1} slash/ é", "o_slash": "/",
    ]
    let text = try resultText(try AgentServer.shared.jsonResult(object))
    print("\(tag) jsonResult: \(text)")
    let reference = try JSONSerialization.jsonObject(with: JSONSerialization.data(withJSONObject: object))
    let parsed = try JSONSerialization.jsonObject(with: Data(text.utf8))
    if let parsed = parsed as? NSDictionary, let reference = reference as? NSDictionary {
        if !parsed.isEqual(reference) {
            failures.append("jsonResult's text does not mean what JSONSerialization's does: \(text)")
        }
        for key in ["a_true", "b_false"] {
            guard let value = parsed[key] else {
                failures.append("\(key) is missing")
                continue
            }
            if CFGetTypeID(value as CFTypeRef) != CFBooleanGetTypeID() {
                failures.append("\(key) does not read back as a Bool")
            }
        }
    } else {
        failures.append("jsonResult's text is not an object: \(text)")
    }
    let positions = object.keys.sorted().map { text.range(of: "\"\($0)\":")?.lowerBound }
    if positions.contains(where: { $0 == nil })
        || zip(positions, positions.dropFirst()).contains(where: { pair in
            guard let a = pair.0, let b = pair.1 else { return true }
            return a > b
        }) {
        failures.append("jsonResult's keys are not in sorted order: \(text)")
    }
    for fragment in ["\"f_two\":2,", "\"j_decimal\":0.15,", "\"o_slash\":\"/\""] where !text.contains(fragment) {
        failures.append("jsonResult does not write \(fragment): \(text)")
    }
    let float = try resultText(try AgentServer.shared.jsonResult(["float": Float(0.15)]))
    print("\(tag) Float 0.15: \(float)")
    if float != "{\"float\":0.15}" { failures.append("a Float 0.15 writes \(float)") }
    for value in [Double.nan, .infinity, -.infinity] {
        if let written = try? AgentJSON.string(["nested": ["value": [value]]]) {
            failures.append("AgentJSON writes \(value) as \(written)")
        }
    }
    if let first = failures.first {
        for line in failures { print("\(tag) FAILED: \(line)") }
        throw ProbeFailure(description: "\(tag) \(failures.count) failures, the first: \(first)")
    }
    print("PASS: agent result numbers — contrast 0.15 and angle 3.88 echo as written; a fixed object "
        + "means what JSONSerialization's text means, its Bools Bools and its keys sorted, writing "
        + "2, 0.15 and \"/\"; a Float 0.15 writes 0.15; NaN, +∞ and −∞ are refused")
}
