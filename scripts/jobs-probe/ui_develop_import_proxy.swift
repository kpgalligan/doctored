import AppKit

// The import card's preview while a control moves (#251 phase 2, `RawDevelopProxy`): File ▸
// Open's Develop card (`RawDevelopWindowController.runImport`) and its `RawDevelopPreviewSession`,
// through the card's own controls, on the `proxy.dng` fixture `raw_fixtures.py` writes (Fit
// divisor 2). The controller's `motionOverride` stands in for a held mouse, and each step waits
// on a shown frame, never on `previewIsReady` alone: a proxy frame is shown while the card is not
// ready. Then the card's checkbox labels against the sentence-style rule, on `develop.dng`. The
// shared helpers (`developFixture`, `developRun`, …) are `ui_develop.swift`'s.

/// The frame the last step left on screen; the next step waits for another.
private final class ImportProxyWatch {
    var shown: CGImage?
}

/// The import card's inputs for the fixture `name`. Master copy: `developImportInputs` in
/// `ui_develop_card.swift`.
private func importProxyInputs(_ name: String, _ tag: String)
    throws -> (probe: RawProbe, descriptor: RawSourceDescriptor, snapshot: RawSourceSnapshot) {
    let url = try developFixture(name)
    let snapshot = try RawSourceSnapshot.capture(url, maximumBytes: 256 * 1024 * 1024)
    let descriptor = try RetainedRawDecoder.capture(
        url: snapshot.url, filename: url.lastPathComponent, sha256: snapshot.sha256)
    guard let probe = RawImage.inspect(url: snapshot.url) else {
        throw ProbeFailure(description: "\(tag) \(name) is not a camera file the app reads")
    }
    return (probe, descriptor, snapshot)
}

/// A step that runs once the import card shows a frame other than `watch.shown` with nothing
/// developing: with `proxy`, a proxy frame (its after side at the pick's divisor); otherwise an
/// exact one (the card ready, the after side whole). The frame on screen when the action
/// returns is the one the next step waits past. Master copy: `proxyStep` in
/// `ui_develop_proxy.swift`, which reads the Redevelop card's local session.
private func importProxyStep(_ name: String, _ watch: ImportProxyWatch, proxy: Bool,
                             _ action: @escaping (RawDevelopWindowController, NSView,
                                                  RawDevelopPreviewFrame) throws -> Void)
    -> ModalSteps.Step {
    (name, { window in
        guard let develop = developController(window), let card = window.contentView,
              let session = develop.workflowSession, !session.isUpdating,
              let frame = develop.workflowPanel?.canvas.preview,
              frame.afterDisplay !== watch.shown else { return false }
        if proxy {
            guard frame.after.proxyDivisor > 1 else { return false }
        } else {
            guard develop.previewIsReady, frame.after.proxyDivisor == 1 else { return false }
        }
        try action(develop, card, frame)
        watch.shown = develop.workflowPanel?.canvas.preview?.afterDisplay
        return true
    })
}

/// The shown card row labelled `text`. Master copy: `developLabelledRow` in
/// `ui_develop_card.swift`.
private func importLabelledRow(_ root: NSView, _ text: String) throws -> CardControlRow {
    let rows = uiViews(root, as: CardControlRow.self).filter {
        !$0.isHiddenOrHasHiddenAncestor
            && ($0.arrangedSubviews.first as? NSTextField)?.stringValue == text
    }
    guard rows.count == 1 else {
        throw ProbeFailure(description: "\(rows.count) card rows are labelled \"\(text)\"")
    }
    return rows[0]
}

/// Sets the slider of row `id` (or of the row labelled `label`) to `value` and sends it, with
/// the mouse held (`moving`) or at rest. Master copy: `proxySlide` in `ui_develop_proxy.swift`.
private func importSlide(_ develop: RawDevelopWindowController, _ card: NSView, id: String? = nil,
                         label: String? = nil, _ value: Double, moving: Bool) throws {
    let row = try label.map { try importLabelledRow(card, $0) } ?? developRow(card, id ?? "")
    guard let slider = row.slider else {
        throw ProbeFailure(description: "\(id ?? label ?? "") has no slider")
    }
    develop.motionOverride = moving
    slider.doubleValue = value
    try uiSend(slider, id ?? label ?? "")
}

/// Chooses segment `index` of the segmented control `id` and sends its action. Master copy:
/// `viewSegment` in `ui_develop_view.swift`.
private func importSegment(_ card: NSView, _ id: String, _ index: Int) throws {
    let control = try uiControl(card, id: id, as: NSSegmentedControl.self)
    control.selectedSegment = index
    try uiSend(control, id)
}

/// A displayed image's bytes. Master copy: `proxyBytes` in `ui_develop_proxy.swift`.
private func importBytes(_ image: CGImage?) -> [UInt8] {
    guard let data = image?.dataProvider?.data as Data? else { return [] }
    return [UInt8](data)
}

private func importText(_ card: NSView, _ id: String) throws -> String {
    try uiControl(card, id: id, as: NSTextField.self).stringValue
}

/// The card's preview session, or a failure.
private func importSession(_ develop: RawDevelopWindowController, _ tag: String) throws
    -> RawDevelopPreviewSession {
    guard let session = develop.workflowSession else {
        throw ProbeFailure(description: "\(tag) the import card has no preview session")
    }
    return session
}

/// An exact frame at Fit: the whole development, the rest strings, Apply on, no proxy.
private func importRestChecks(_ develop: RawDevelopWindowController, _ card: NSView,
                              _ frame: RawDevelopPreviewFrame, whole: (width: Int, height: Int),
                              _ tag: String) throws {
    try require(frame.after.image.width == whole.width && frame.after.image.height == whole.height,
                "\(tag) the exact frame is the whole \(whole.width) x \(whole.height): "
                + "\(frame.after.image.width) x \(frame.after.image.height)")
    try require(develop.workflowPanel?.canvas.alphaValue == 1, "\(tag) the exact frame is undimmed")
    try require(develop.applyButton?.isEnabled == true, "\(tag) Open is on at rest")
    let session = try importSession(develop, tag)
    try require(!session.showsProxy, "\(tag) no proxy is shown")
    let status = try developStatus(card)
    try require(status == "Native 16-bit preview ready", "\(tag) the ready status: \(status)")
    let title = try importText(card, "raw-develop-histogram-title")
    try require(title == "After · entire \(whole.width) × \(whole.height) image · RGB",
                "\(tag) the whole-image title: \(title)")
    let location = try importText(card, "raw-develop-location")
    try require(location == "Fit · whole image · histogram counts every pixel",
                "\(tag) the whole-image location line: \(location)")
    let endpoints = try importText(card, "raw-develop-endpoints")
    try require(endpoints.hasPrefix("Clipped (R / G / B): shadows "),
                "\(tag) the exact endpoint counts: \(endpoints)")
}

/// A proxy frame as the import card shows it: the pick's size at divisor 2 beside a whole
/// before side, undimmed, Apply off, the proxy's four strings, and no exact develop since
/// `exact`.
private func importProxyChecks(_ develop: RawDevelopWindowController, _ card: NSView,
                               _ frame: RawDevelopPreviewFrame, pick: (width: Int, height: Int),
                               exact: Int, _ tag: String) throws {
    let session = try importSession(develop, tag)
    try require(frame.after.image.width == pick.width && frame.after.image.height == pick.height,
                "\(tag) the proxy frame is \(pick.width) x \(pick.height): "
                + "\(frame.after.image.width) x \(frame.after.image.height)")
    try require(frame.after.proxyDivisor == 2, "\(tag) proxyDivisor 2: \(frame.after.proxyDivisor)")
    try require(frame.before.proxyDivisor == 1,
                "\(tag) the before side is whole: \(frame.before.proxyDivisor)")
    try require(develop.workflowPanel?.canvas.alphaValue == 1,
                "\(tag) the proxy frame is not dimmed")
    try require(develop.applyButton?.isEnabled == false, "\(tag) Open is off on a proxy")
    try require(session.showsProxy, "\(tag) the session shows a proxy")
    try require(session.exactDevelops == exact,
                "\(tag) no exact develop ran: \(session.exactDevelops) after \(exact)")
    let status = try developStatus(card)
    try require(status == RawDevelopProxy.status, "\(tag) the proxy status: \(status)")
    let title = try importText(card, "raw-develop-histogram-title")
    try require(title == "After · preview sample, 1 pixel in 4 · RGB", "\(tag) the title: \(title)")
    let location = try importText(card, "raw-develop-location")
    try require(location == "Fit · whole image · preview while the control moves · histogram and "
                + "Clipping read its samples", "\(tag) the location line: \(location)")
    let endpoints = try importText(card, "raw-develop-endpoints")
    try require(endpoints == "Exact endpoint counts follow when the control rests.",
                "\(tag) the endpoints line: \(endpoints)")
}

/// "develop import proxy": on File ▸ Open's Develop card, an Edge exposure, Clarity and Grain
/// drag develop on the pick at Fit (the Edge proxy within a code of the release's exact frame)
/// and each release develops exactly once; a Texture drag (H1), a camera setting (H3) and a drag
/// at 100 % develop exactly; Open returns the settings whose direct development the card showed.
func verifyDevelopImportProxy() throws {
    let tag = "[develop import proxy]"
    let inputs = try importProxyInputs("proxy.dng", tag)
    let watch = ImportProxyWatch()
    var whole = (width: 0, height: 0)
    var pick = (width: 0, height: 0)
    var exact = 0, proxies = 0
    var proxied: [UInt8] = []
    var worst = 0
    var shownAfter: RasterPrecisionImage?
    var developed = RawDevelopSettings()
    var pending = RawDevelopSettings()
    var imported: (settings: RawDevelopSettings, highDepth: Bool)?
    try developRun([
        importProxyStep("the first exact frame; Edge exposure −1 at rest", watch, proxy: false) {
            develop, card, frame in
            whole = (frame.after.image.width, frame.after.image.height)
            let divisor = RawDevelopProxy.divisor(width: whole.width, height: whole.height)
            try require(divisor == 2, "\(tag) proxy.dng's Fit divisor is 2: \(divisor) at "
                        + "\(whole.width) x \(whole.height)")
            pick = RawDevelopProxy.size(width: whole.width, height: whole.height, divisor: divisor)
            try importRestChecks(develop, card, frame, whole: whole, tag + " open")
            let session = try importSession(develop, tag)
            exact = session.exactDevelops
            try require(session.proxyDevelops == 0, "\(tag) no proxy before the first frame")
            try importSlide(develop, card, id: "raw-develop-vignette-edge", -1, moving: false)
        },
        importProxyStep("the exact Edge −1; Edge −2 moving", watch, proxy: false) {
            develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " edge −1")
            let session = try importSession(develop, tag)
            try require(session.exactDevelops == exact + 1 && session.proxyDevelops == 0,
                        "\(tag) Edge −1 at rest develops exactly once: exact "
                        + "+\(session.exactDevelops - exact), proxy \(session.proxyDevelops)")
            exact = session.exactDevelops
            try importSlide(develop, card, id: "raw-develop-vignette-edge", -2, moving: true)
            try require(session.requestsProxy, "\(tag) a moving Edge exposure requests a proxy")
        },
        importProxyStep("the Edge −2 proxy; the release", watch, proxy: true) { develop, card, frame in
            try importProxyChecks(develop, card, frame, pick: pick, exact: exact, tag + " edge −2")
            proxied = importBytes(frame.afterDisplay)
            try importSlide(develop, card, id: "raw-develop-vignette-edge", -2, moving: false)
        },
        importProxyStep("the exact Edge −2; Clarity 30 moving", watch, proxy: false) {
            develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " edge release")
            let session = try importSession(develop, tag)
            try require(session.exactDevelops == exact + 1,
                        "\(tag) the release develops exactly once: \(session.exactDevelops - exact)")
            let exactBytes = importBytes(frame.afterDisplay)
            try require(!exactBytes.isEmpty && exactBytes.count == proxied.count,
                        "\(tag) the exact and proxy frames are the same size: \(exactBytes.count) "
                        + "and \(proxied.count) bytes")
            worst = zip(exactBytes, proxied).reduce(0) { max($0, abs(Int($1.0) - Int($1.1))) }
            try require(worst <= 1, "\(tag) the Edge proxy is within 1 code of the exact frame: \(worst)")
            exact = session.exactDevelops
            proxies = session.proxyDevelops
            try importSlide(develop, card, id: "raw-develop-clarity", 30, moving: true)
            try require(session.requestsProxy, "\(tag) a moving Clarity requests a proxy")
        },
        importProxyStep("the Clarity 30 proxy; Clarity 50 moving", watch, proxy: true) {
            develop, card, frame in
            try importProxyChecks(develop, card, frame, pick: pick, exact: exact, tag + " clarity 30")
            try importSlide(develop, card, id: "raw-develop-clarity", 50, moving: true)
            let session = try importSession(develop, tag)
            try require(session.requestsProxy, "\(tag) a second moving Clarity requests a proxy")
        },
        importProxyStep("the Clarity 50 proxy; the release", watch, proxy: true) {
            develop, card, frame in
            try importProxyChecks(develop, card, frame, pick: pick, exact: exact, tag + " clarity 50")
            let session = try importSession(develop, tag)
            try require(session.proxyDevelops == proxies + 2,
                        "\(tag) two proxies developed: \(session.proxyDevelops - proxies)")
            try importSlide(develop, card, id: "raw-develop-clarity", 50, moving: false)
            try require(!session.requestsProxy, "\(tag) the release requests the exact develop")
        },
        importProxyStep("the exact Clarity 50; Texture moving", watch, proxy: false) {
            develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " clarity release")
            let session = try importSession(develop, tag)
            try require(session.exactDevelops == exact + 1,
                        "\(tag) the release develops exactly once: \(session.exactDevelops - exact)")
            exact = session.exactDevelops
            proxies = session.proxyDevelops
            try importSlide(develop, card, id: "raw-develop-texture", 20, moving: true)
            try require(!session.requestsProxy, "\(tag) a Texture move stays exact (H1)")
        },
        importProxyStep("the exact Texture; Grain Amount moving", watch, proxy: false) {
            develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " texture")
            let session = try importSession(develop, tag)
            try require(session.exactDevelops == exact + 1 && session.proxyDevelops == proxies,
                        "\(tag) Texture moving develops exactly: exact +\(session.exactDevelops - exact), "
                        + "proxy +\(session.proxyDevelops - proxies)")
            exact = session.exactDevelops
            try importSlide(develop, card, id: "raw-develop-grain-amount", 30, moving: true)
            try require(session.requestsProxy, "\(tag) a moving Grain Amount requests a proxy")
        },
        importProxyStep("the Grain proxy; the release", watch, proxy: true) { develop, card, frame in
            try importProxyChecks(develop, card, frame, pick: pick, exact: exact, tag + " grain")
            try importSlide(develop, card, id: "raw-develop-grain-amount", 30, moving: false)
        },
        importProxyStep("the exact Grain; Exposure moving", watch, proxy: false) {
            develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " grain release")
            let session = try importSession(develop, tag)
            exact = session.exactDevelops
            proxies = session.proxyDevelops
            try importSlide(develop, card, label: "Exposure:", 0.3, moving: true)
            try require(!session.requestsProxy, "\(tag) a camera setting stays exact (H3)")
        },
        importProxyStep("the exact Exposure; Clarity 40 moving", watch, proxy: false) {
            develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " exposure")
            let session = try importSession(develop, tag)
            try require(session.exactDevelops == exact + 1 && session.proxyDevelops == proxies,
                        "\(tag) Exposure moving develops exactly once: exact "
                        + "+\(session.exactDevelops - exact), proxy +\(session.proxyDevelops - proxies)")
            exact = session.exactDevelops
            try importSlide(develop, card, id: "raw-develop-clarity", 40, moving: true)
            try require(session.requestsProxy, "\(tag) Clarity moving after Exposure requests a proxy")
        },
        importProxyStep("the Clarity 40 proxy on the new pick; the release", watch, proxy: true) {
            develop, card, frame in
            try importProxyChecks(develop, card, frame, pick: pick, exact: exact, tag + " clarity 40")
            try importSlide(develop, card, id: "raw-develop-clarity", 40, moving: false)
        },
        importProxyStep("the exact Clarity 40; 100%", watch, proxy: false) { develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " clarity 40 release")
            develop.motionOverride = false
            try importSegment(card, "raw-develop-zoom", 1)
        },
        importProxyStep("100%; Clarity 45 moving", watch, proxy: false) { develop, card, frame in
            try require(frame.viewport.nativeDetail, "\(tag) the frame is at 100%")
            let session = try importSession(develop, tag)
            proxies = session.proxyDevelops
            try importSlide(develop, card, id: "raw-develop-clarity", 45, moving: true)
            try require(!session.requestsProxy, "\(tag) a move at 100% stays exact")
        },
        importProxyStep("the exact Clarity 45 at 100%; Fit", watch, proxy: false) {
            develop, card, frame in
            try require(frame.viewport.nativeDetail, "\(tag) the exact frame is at 100%")
            let session = try importSession(develop, tag)
            try require(session.proxyDevelops == proxies,
                        "\(tag) no proxy at 100%: +\(session.proxyDevelops - proxies)")
            develop.motionOverride = false
            try importSegment(card, "raw-develop-zoom", 0)
        },
        importProxyStep("Fit at rest; Open", watch, proxy: false) { develop, card, frame in
            try importRestChecks(develop, card, frame, whole: whole, tag + " fit")
            shownAfter = frame.after.image
            developed = develop.developSettings()
            pending = develop.pendingSettings()
            try developPress(card, "raw-develop-apply")
        },
    ]) {
        imported = RawDevelopWindowController.runImport(inputs.probe, descriptor: inputs.descriptor,
                                                        snapshot: inputs.snapshot)
    }
    try require(imported?.settings == pending,
                "\(tag) Open returns the card's settings: \(String(describing: imported?.settings))")
    guard let shownAfter else {
        throw ProbeFailure(description: "\(tag) the last frame kept no after side")
    }
    var desired = inputs.descriptor
    desired.recipe = try inputs.descriptor.recipe.updating(developed)
    let request = desired
    let whiteBalanceChanged = request.recipe.values.customWhiteBalance
        && (request.recipe.values.temperature != inputs.descriptor.recipe.values.temperature
            || request.recipe.values.tint != inputs.descriptor.recipe.values.tint)
    let url = inputs.snapshot.url
    let direct = try BackgroundWork.wait(try WorkerTask { () throws -> [UInt16] in
        let decoded = try RetainedRawDecoder.develop(url: url, descriptor: request,
                                                     whiteBalanceChanged: whiteBalanceChanged)
        guard let image = decoded.0.precision?.layerSource(0) else {
            throw ProbeFailure(description: "\(tag) the direct development has no native samples")
        }
        return try image.withRGBA16 { Array($0) }
    }, title: "Developing the proxy fixture")
    let shown = try shownAfter.withRGBA16 { Array($0) }
    try require(shown == direct,
                "\(tag) the card's last after side is the direct development (\(shown.count) samples)")
    print("PASS: develop import proxy — on File ▸ Open's card for a \(whole.width) x \(whole.height) "
        + "RAW at Fit divisor 2, an Edge exposure drag lands a \(pick.width) x \(pick.height) proxy "
        + "within \(worst) code of the release's exact frame; Clarity 30 and 50, Grain and Clarity "
        + "after Exposure each land a proxy, undimmed, Open off, with the preview-sample strings and "
        + "no exact develop; each release develops exactly once with the whole-image strings and "
        + "Open on; Texture moving, Exposure moving and a move at 100% develop exactly; Open "
        + "returns the card's settings, and its last after side is their direct development")
}

/// Checkbox labels that name a menu command. Master copy: `stcCommandNames` in
/// `sheet_text_case.swift`.
private let importCommandNames = ["Proof Colors", "Gamut Warning", "Ask When Pasting", "Quick Export"]

/// Sentence style: the first word starts with a capital letter; a later word starts with a
/// lower-case one unless it is an acronym (two or more capital letters), a single letter or part
/// of a command name. Master copy: `stcSentenceStyle` in `sheet_text_case.swift`.
private func importSentenceStyle(_ label: String) -> Bool {
    let words = label.split(separator: " ").map(String.init)
    var named = Set<Int>()
    for name in importCommandNames {
        let parts = name.split(separator: " ").map(String.init)
        guard parts.count <= words.count else { continue }
        for start in 0...(words.count - parts.count)
        where Array(words[start..<(start + parts.count)]) == parts {
            named.formUnion(start..<(start + parts.count))
        }
    }
    for (index, word) in words.enumerated() {
        guard let first = word.first, first.isLetter else { continue }
        if index == 0 {
            if !first.isUppercase { return false }
            continue
        }
        if named.contains(index) { continue }
        if word.filter(\.isUppercase).count >= 2 || word.filter(\.isLetter).count == 1 { continue }
        if first.isUppercase { return false }
    }
    return true
}

/// "develop checkbox text": the Develop card's lens checkbox reads "Enable profile corrections",
/// Visualize HDR keeps its acronym, and every titled checkbox in the card, hidden or not, is
/// sentence style.
func verifyDevelopCheckboxText() throws {
    let tag = "[develop checkbox text]"
    let inputs = try importProxyInputs("develop.dng", tag)
    var titles: [String] = []
    try developRun([
        developStep("the checkbox labels; Cancel") { develop, card in
            let lens = develop.lensRow?.checkbox?.title
            try require(lens == "Enable profile corrections",
                        "\(tag) the lens checkbox: \(lens ?? "none")")
            let hdr = try uiControl(card, id: "raw-develop-visualize-hdr", as: NSButton.self).title
            try require(hdr == "Visualize HDR", "\(tag) the HDR checkbox: \(hdr)")
            titles = buttons(card)
                .filter { $0.cell?.accessibilityRole() == .checkBox && !$0.title.isEmpty }
                .map(\.title)
            let wrong = titles.filter { !importSentenceStyle($0) }
            try require(wrong.isEmpty, "\(tag) checkboxes not in sentence style: \(wrong)")
            try developCancel(card)
        },
    ]) {
        _ = RawDevelopWindowController.runImport(inputs.probe, descriptor: inputs.descriptor,
                                                 snapshot: inputs.snapshot)
    }
    print("PASS: develop checkbox text — the lens checkbox reads \"Enable profile corrections\", "
        + "\"Visualize HDR\" keeps its acronym, and the card's \(titles.count) titled checkboxes "
        + "(\(titles.joined(separator: ", "))) are sentence style")
}
