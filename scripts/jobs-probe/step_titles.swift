import AppKit

// An Actions row and the Repeat Last menu item name a step by the command it records: a filter by
// its menu title, an adjustment layer by its History name, anything unmapped as before
// (`ActionCatalogFacts.displayName`, `EditorViewController.repeatTitle(for:)`). Pure functions:
// no window, document or agent call.

/// "step titles": each step's title against the command's own name.
func verifyStepTitles() throws {
    let cases: [(String, [String: Any], String)] = [
        ("apply_filter", ["filter": "sharpen", "amount": 1.5], "Sharpen"),
        ("apply_filter", ["filter": "black_and_white", "params": ["tint": true]], "Black & White"),
        ("apply_filter", ["filter": "blur", "sigma": 4], "Gaussian Blur"),
        ("apply_filter", ["filter": "adjust", "brightness": 0.1], "Brightness/Contrast/Saturation"),
        ("apply_filter", ["filter": "dust_and_scratches", "radius": 2], "Dust & Scratches"),
        ("apply_filter", ["filter": "nonesuch"], "Apply Filter: nonesuch"),
        ("add_adjustment_layer", ["op": "hue_saturation"], "New Hue/Saturation Layer"),
        ("edit_adjustment_layer", ["layer": 1, "op": "levels"], "Edit Levels Layer"),
        ("edit_adjustment_layer", ["layer": 1], "Edit Adjustment Layer"),
        ("auto_tone", [:], "Auto Tone"),
    ]
    var problems: [String] = []
    for (tool, arguments, want) in cases {
        let got = ActionCatalogFacts.displayName(for: tool, arguments: arguments)
        if got != want { problems.append("\(tool) \(arguments): \(got), want \(want)") }
    }
    let repeated = EditorViewController.repeatTitle(
        for: ActionStep(tool: "apply_filter", arguments: ["filter": "black_and_white"]))
    if repeated != "Repeat “Black & White”" {
        problems.append("Repeat Last: \(repeated), want Repeat “Black & White”")
    }
    guard problems.isEmpty else {
        throw ProbeFailure(description: "step titles: " + problems.joined(separator: "; "))
    }
    print("PASS: step titles name filters by their menu titles and adjustment layers by their "
        + "History names; an unmapped filter and Repeat Last read as the command")
}
