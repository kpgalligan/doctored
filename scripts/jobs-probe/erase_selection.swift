import AppKit

// "erase selection record": Edit ▸ Clear records the MCP tool that erases the selected pixels,
// `erase_selection`, noted "Edit ▸ Clear", in one History step on an 8-bit layer and on a 16-bit
// one (`clearPrecisionSelection`'s layer branch); and the neural filters' Action note and menu
// paths name the menu "Filters". The case calls the menu action directly; no event is posted.

func verifyEraseSelectionRecord() throws {
    let tag = "[erase selection record]"
    defer { if ActionRecorder.shared.isRecording { _ = ActionRecorder.shared.stop() } }
    let fixtures: [(String, () throws -> ImageDocument)] = [
        ("8-bit", { try fixture(width: 40, height: 30) }),
        ("16-bit", { try precisionFixture(width: 40, height: 30) }),
    ]
    for (label, make) in fixtures {
        let document = try make()
        defer { document.close() }
        let controller = try editor(document)
        _ = try agentOK("select_rect", document, ["x": 10, "y": 10, "width": 12, "height": 8])
        let entries = document.history.cursor
        ActionRecorder.shared.start()
        controller.clearSelection(nil)
        let steps = ActionRecorder.shared.stop()
        try require(steps.map(\.tool) == ["erase_selection"] && steps.first?.note == "Edit ▸ Clear",
                    "\(tag) \(label) Edit ▸ Clear recorded \(steps.map(\.tool)) noted "
                    + "\(steps.map { $0.note ?? "nil" })")
        try require(document.history.cursor == entries + 1,
                    "\(tag) \(label) Edit ▸ Clear made \(document.history.cursor - entries) steps")
    }

    let paths: [(String, String?, String)] = [
        ("the Depth Blur step's note", [ActionStep].depthBlur(DepthBlurSettings()).first?.note,
         "Filters ▸ Neural Filters ▸ Depth Blur"),
        ("SuperZoomRun.menu", SuperZoomRun.menu, "Filters ▸ Neural Filters ▸ Super Zoom…"),
        ("JpegArtifactsRemovalRun.menu", JpegArtifactsRemovalRun.menu,
         "Filters ▸ Neural Filters ▸ JPEG Artifacts Removal…"),
        ("ColorizeRun.menu", ColorizeRun.menu, "Filters ▸ Neural Filters ▸ Colorize…"),
    ]
    for (what, got, want) in paths {
        try require(got == want, "\(tag) \(what) is \(got ?? "nil"), want \(want)")
    }
    print("PASS: erase selection record — Edit ▸ Clear records one erase_selection step noted "
        + "Edit ▸ Clear and one History entry at 8 and 16 bits; the Depth Blur note and the Super "
        + "Zoom, JPEG Artifacts Removal and Colorize menu paths start Filters ▸ Neural Filters ▸")
}
