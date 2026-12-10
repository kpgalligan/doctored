import AppKit

/// Shared native detail, comparison and full-image histogram panel for Develop
/// and explicit decoder migration. Pixel work stays in the native source APIs.
final class RawDevelopPreviewPanel: NSView {
    let canvas = RawDevelopCanvasView()
    /// The pane the canvas is centred in. At Fit the canvas fills it; at 100%
    /// the canvas takes the shown region's size (`fitCanvas`), while the region
    /// itself follows the pane (`paneBackingSize`), so no empty band shows.
    private let canvasHost = NSView()
    private var fillConstraints: [NSLayoutConstraint] = []
    private lazy var detailWidth = canvas.widthAnchor.constraint(equalToConstant: 1)
    private lazy var detailHeight = canvas.heightAnchor.constraint(equalToConstant: 1)
    private let histogram = HistogramView()
    private let zoom = NSSegmentedControl(labels: ["Fit", "100%"], trackingMode: .selectOne,
        target: nil, action: nil)
    private let comparison = NSSegmentedControl(labels: ["After", "Before", "Split"], trackingMode: .selectOne,
        target: nil, action: nil)
    private let clipping = NSButton(checkboxWithTitle: "Clipping", target: nil, action: nil)
    /// Visualize HDR (`RawDevelopHDRPreview.swift`), enabled while a side is
    /// a 32-bit float development; its swatch is the marker's colour.
    private let visualizeHDR = NSButton(checkboxWithTitle: "Visualize HDR", target: nil, action: nil)
    private let hdrSwatch = NSView()
    private let horizontal = NSSlider(value: 0.5, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let vertical = NSSlider(value: 0.5, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let location = NSTextField(labelWithString: "Fit — entire image")
    private let histogramTitle = NSTextField(labelWithString: "After · whole-image RGB histogram")
    private let endpoints = NSTextField(wrappingLabelWithString: "Exact endpoints appear after native development.")
    private let status = NSTextField(wrappingLabelWithString: "Preparing native preview…")
    private let toolbar = NSStackView()
    private var previewFrame: RawDevelopPreviewFrame?
    private var heightConstraint: NSLayoutConstraint?
    var onChange: (() -> Void)?
    private(set) var viewport = RawDevelopViewport()
    /// True while the frame on screen is the last one, dimmed, and a newer one
    /// is developing (`setStatus(_:ready:updating:)`).
    private(set) var showsStaleFrame = false

    init(width: CGFloat, height: CGFloat) {
        super.init(frame: .zero)
        widthAnchor.constraint(equalToConstant: width).isActive = true
        let fixedHeight = heightAnchor.constraint(equalToConstant: height)
        fixedHeight.isActive = true
        heightConstraint = fixedHeight
        zoom.selectedSegment = 0
        comparison.selectedSegment = 0
        for control in [zoom, comparison] {
            control.target = self
            control.action = #selector(controlChanged(_:))
        }
        zoom.setAccessibilityIdentifier("raw-develop-zoom")
        comparison.setAccessibilityIdentifier("raw-develop-comparison")
        clipping.setAccessibilityIdentifier("raw-develop-clipping")
        clipping.target = self
        clipping.action = #selector(controlChanged(_:))
        clipping.toolTip = "Blue: any RGB component is 0 (at or below 0.0 in a 32-bit float development). "
            + "Red: any RGB component is 65535 (at or above white, 1.0, in a 32-bit float development). "
            + "Magenta: both. Checks every pixel."
        configureVisualizeHDR()
        for (index, slider) in [horizontal, vertical].enumerated() {
            slider.isContinuous = true
            slider.target = self
            slider.action = #selector(locationChanged(_:))
            slider.isEnabled = false
            slider.setAccessibilityIdentifier(index == 0 ? "raw-develop-center-x" : "raw-develop-center-y")
            slider.setAccessibilityLabel(index == 0 ? "Detail horizontal position" : "Detail vertical position")
        }
        for control in [zoom, comparison, clipping] { toolbar.addArrangedSubview(control) }
        toolbar.orientation = .horizontal
        toolbar.spacing = 8
        toolbar.alignment = .centerY
        let hdrRow = NSStackView(views: [visualizeHDR, hdrSwatch])
        hdrRow.orientation = .horizontal
        hdrRow.spacing = 6
        hdrRow.alignment = .centerY
        let navigation = NSStackView(views: [fieldLabel("X"), horizontal, fieldLabel("Y"), vertical])
        navigation.orientation = .horizontal
        navigation.spacing = 6
        horizontal.widthAnchor.constraint(equalToConstant: max(80, (width - 52) / 2)).isActive = true
        vertical.widthAnchor.constraint(equalTo: horizontal.widthAnchor).isActive = true
        histogram.display = .rgb
        histogram.setAccessibilityIdentifier("raw-develop-histogram")
        histogram.widthAnchor.constraint(equalToConstant: width).isActive = true
        histogram.heightAnchor.constraint(equalToConstant: 66).isActive = true
        canvasHost.widthAnchor.constraint(equalToConstant: width).isActive = true
        canvasHost.heightAnchor.constraint(greaterThanOrEqualToConstant: 140).isActive = true
        canvas.translatesAutoresizingMaskIntoConstraints = false
        canvasHost.addSubview(canvas)
        fillConstraints = [canvas.widthAnchor.constraint(equalTo: canvasHost.widthAnchor),
                           canvas.heightAnchor.constraint(equalTo: canvasHost.heightAnchor)]
        detailWidth.priority = NSLayoutConstraint.Priority(999)
        detailHeight.priority = NSLayoutConstraint.Priority(999)
        NSLayoutConstraint.activate([
            canvas.centerXAnchor.constraint(equalTo: canvasHost.centerXAnchor),
            canvas.centerYAnchor.constraint(equalTo: canvasHost.centerYAnchor),
            canvas.widthAnchor.constraint(lessThanOrEqualTo: canvasHost.widthAnchor),
            canvas.heightAnchor.constraint(lessThanOrEqualTo: canvasHost.heightAnchor)
        ] + fillConstraints)
        for label in [location, histogramTitle, endpoints, status] {
            label.font = DS.mono(10)
            label.textColor = DS.textMuted
        }
        endpoints.preferredMaxLayoutWidth = width
        status.preferredMaxLayoutWidth = width
        status.setAccessibilityIdentifier("raw-develop-status")
        location.setAccessibilityIdentifier("raw-develop-location")
        histogramTitle.setAccessibilityIdentifier("raw-develop-histogram-title")
        endpoints.setAccessibilityIdentifier("raw-develop-endpoints")
        let stack = NSStackView(views: [toolbar, hdrRow, canvasHost, navigation, location,
                                        histogramTitle, histogram, endpoints, status])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 7
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([stack.topAnchor.constraint(equalTo: topAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor), stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor)])
        canvas.onPan = { [weak self] delta in
            guard let self else { return }
            self.viewport.center = CGPoint(x: min(1, max(0, self.viewport.center.x + delta.x)),
                y: min(1, max(0, self.viewport.center.y + delta.y)))
            self.horizontal.doubleValue = self.viewport.center.x
            self.vertical.doubleValue = self.viewport.center.y
            self.requestChange()
        }
        canvas.onViewportChange = { [weak self] in self?.requestChange() }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("RawDevelopPreviewPanel does not support NSCoder") }

    func currentViewport() -> RawDevelopViewport {
        var viewport = self.viewport
        viewport.backingSize = paneBackingSize
        viewport.extendedRange = screenHasHeadroom
        return viewport
    }

    /// The pane's backing-pixel size, which a 100% region follows; never the
    /// canvas's, which 100% narrows to the region shown.
    private var paneBackingSize: CGSize {
        let size = canvasHost.bounds.size
        let scale = canvasHost.window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 1
        return CGSize(width: max(1, size.width * scale), height: max(1, size.height * scale))
    }

    /// At 100% the canvas takes `frame`'s region size, centred in the pane, so
    /// it is exactly the picture it draws; at Fit, or with no frame, it fills
    /// the pane. Called only where the canvas's frame changes, so the two match.
    private func fitCanvas(to frame: RawDevelopPreviewFrame?) {
        if let frame, frame.viewport.nativeDetail {
            // The canvas draw's scale: one region pixel per backing pixel.
            let scale = canvas.window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 1
            detailWidth.constant = CGFloat(frame.afterDisplay.width) / scale
            detailHeight.constant = CGFloat(frame.afterDisplay.height) / scale
            NSLayoutConstraint.deactivate(fillConstraints)
            NSLayoutConstraint.activate([detailWidth, detailHeight])
        } else {
            NSLayoutConstraint.deactivate([detailWidth, detailHeight])
            NSLayoutConstraint.activate(fillConstraints)
        }
    }

    /// The window's screen can show more than SDR white
    /// (`DR_EDR_HEADROOM` overrides it in a test instance).
    private var screenHasHeadroom: Bool {
        EDRDisplay.potentialHeadroom(of: canvas.window?.screen ?? window?.screen) > 1
    }

    /// A result that no longer matches the controls is never shown as current.
    /// While a newer one develops (`updating`) the last frame, its histogram
    /// and endpoints stay up dimmed, under the status line that says so, until
    /// `present` replaces them; the caller keeps Apply off meanwhile. A
    /// not-ready status with nothing developing (an error, a closed session)
    /// clears them. A proxy frame (`proxy`, the preview while a control moves,
    /// `RawDevelopProxy`) stays up undimmed while the next proxy develops.
    func setStatus(_ text: String, ready: Bool, updating: Bool = false, proxy: Bool = false) {
        status.stringValue = text
        if ready { setStale(false); return }
        if proxy, previewFrame != nil {
            setStale(false)
            return
        }
        if updating, previewFrame != nil {
            setStale(true)
            return
        }
        previewFrame = nil
        fitCanvas(to: nil)
        canvas.preview = nil
        histogram.bins = nil
        endpoints.stringValue = ""
        setStale(false)
    }

    /// The status line alone: the frame, its dimming, the histogram and the
    /// endpoints stay as they are (a refused canvas gesture).
    func setStatusLine(_ text: String) {
        status.stringValue = text
    }

    /// One more control at the end of the toolbar above the canvas.
    func addToolbarItem(_ view: NSView) {
        toolbar.addArrangedSubview(view)
    }

    /// The panel's fixed height (`RawDevelopWindowController.fitWorkflowCard`).
    func setHeight(_ height: CGFloat) {
        heightConstraint?.constant = height
    }

    private func setStale(_ stale: Bool) {
        showsStaleFrame = stale
        for view in [canvas, histogram, endpoints, location] as [NSView] {
            view.alphaValue = stale ? 0.4 : 1
        }
    }

    func present(_ frame: RawDevelopPreviewFrame) {
        self.previewFrame = frame
        fitCanvas(to: frame)
        canvas.preview = frame
        setStale(false)
        // Only a 32-bit float side holds values above white.
        visualizeHDR.isEnabled = frame.before.extendedMaster != nil || frame.after.extendedMaster != nil
        updateReadout()
    }

    func showAfter() {
        comparison.selectedSegment = RawDevelopCanvasView.Comparison.after.rawValue
        canvas.comparison = .after
        updateReadout()
    }

    func clear() {
        onChange = nil
        previewFrame = nil
        fitCanvas(to: nil)
        canvas.preview = nil
        canvas.applyExtendedRange(false)
        canvas.onPan = nil
        canvas.onViewportChange = nil
        histogram.bins = nil
        status.stringValue = ""
        endpoints.stringValue = ""
        setStale(false)
    }

    private func requestChange() {
        viewport.backingSize = paneBackingSize
        viewport.extendedRange = screenHasHeadroom
        onChange?()
    }

    @objc private func controlChanged(_ sender: Any?) {
        canvas.comparison = RawDevelopCanvasView.Comparison(rawValue: comparison.selectedSegment) ?? .after
        let detail = zoom.selectedSegment == 1
        let clip: UInt32 = clipping.state == .on ? 3 : 0
        let hdr = visualizeHDR.state == .on
        if detail != viewport.nativeDetail || clip != viewport.clipping || hdr != viewport.visualizeHDR {
            viewport.nativeDetail = detail
            viewport.clipping = clip
            viewport.visualizeHDR = hdr
            horizontal.isEnabled = detail
            vertical.isEnabled = detail
            requestChange()
        } else { updateReadout() }
    }

    @objc private func locationChanged(_ sender: Any?) {
        viewport.center = CGPoint(x: horizontal.doubleValue, y: vertical.doubleValue)
        requestChange()
    }

    private func updateReadout() {
        guard let frame = previewFrame else { return }
        let before = comparison.selectedSegment == RawDevelopCanvasView.Comparison.before.rawValue
        let source = before ? frame.before : frame.after
        histogram.bins = source.bins
        let name = before ? "Before" : "After"
        let float = source.extendedMaster != nil
        // A proxy side (`RawDevelopProxy`) is one sample in d² of the development: its histogram
        // and Clipping read those samples, and the exact endpoint counts wait for the rest.
        let proxy = source.proxyDivisor > 1
        histogramTitle.stringValue = (proxy
            ? "\(name) · preview sample, 1 pixel in \(source.proxyDivisor * source.proxyDivisor) · RGB"
            : "\(name) · entire \(source.image.width) × \(source.image.height) image · RGB")
            + (float ? " · stops −12…+6 EV" : "")
        func counts(_ keys: [String]) -> String {
            let rows = keys.compactMap { source.histogram[$0] as? [NSNumber] }
            guard rows.count == keys.count, rows.allSatisfy({ $0.count >= 3 }) else { return "—" }
            return (0..<3).map { c in String(rows.reduce(UInt64(0)) { $0 + $1[c].uint64Value }) }
                .joined(separator: " / ")
        }
        if proxy {
            endpoints.stringValue = "Exact endpoint counts follow when the control rests."
        } else if float {
            // #4: a float side's endpoints are the float histogram's
            // inclusive counts, the clipping markers' rule.
            endpoints.stringValue = "Clipped (R / G / B): shadows (≤ 0) "
                + counts(["exact_zero_rgba", "below_zero_rgba"])
                + " · at or above white (≥ 1.0) \(counts(["exact_one_rgba", "above_white_rgba"]))"
                + " · above white (> 1.0, HDR) \(counts(["above_white_rgba"]))"
        } else {
            endpoints.stringValue = "Clipped (R / G / B): shadows \(counts(["exact_zero_rgba"]))"
                + " · highlights \(counts(["exact_max_rgba"]))"
        }
        let r = frame.detailRegion ?? frame.viewport.region(source.image)
        // An f32 side says whether it shows values above white (#4), and
        // with Visualize HDR how many output pixels mark them.
        let range: String
        if float {
            let peak = before ? frame.beforeExtendedPeak : frame.afterExtendedPeak
            let marked = frame.viewport.visualizeHDR ? (before ? frame.beforeHDRMarked : frame.afterHDRMarked) : nil
            range = (peak.map { String(format: " · HDR, peak %.2f", $0) } ?? " · clipped to SDR")
                + (marked.map { " · \($0) above white marked" } ?? "")
        } else { range = "" }
        location.stringValue = frame.viewport.nativeDetail
            ? "100% · x \(r.x), y \(r.y) · \(r.width) × \(r.height) pixels · drag to pan\(range)"
            : proxy
                ? "Fit · whole image · preview while the control moves · histogram and Clipping read its samples\(range)"
                : "Fit · whole image · histogram counts every pixel\(range)"
    }

    /// The Visualize HDR checkbox, its tooltip (the rule) and its swatch (the
    /// legend). Disabled until a frame shows a 32-bit float side.
    private func configureVisualizeHDR() {
        visualizeHDR.setAccessibilityIdentifier("raw-develop-visualize-hdr")
        visualizeHDR.target = self
        visualizeHDR.action = #selector(controlChanged(_:))
        visualizeHDR.isEnabled = false
        let rule = "Marks in this colour every cell holding a value above SDR white (an RGB component "
            + "above 1.0) in a 32-bit float development, on any screen. Exactly 1.0 is white, not "
            + "above it. With Clipping on, this marker wins, so red means at white with nothing "
            + "above. Checks every pixel."
        visualizeHDR.toolTip = rule
        hdrSwatch.wantsLayer = true
        hdrSwatch.layer?.backgroundColor = DS.hdrMarker.cgColor
        hdrSwatch.toolTip = rule
        hdrSwatch.setAccessibilityElement(true)
        hdrSwatch.setAccessibilityRole(.image)
        hdrSwatch.setAccessibilityLabel("Visualize HDR marker colour")
        hdrSwatch.setAccessibilityIdentifier("raw-develop-hdr-swatch")
        hdrSwatch.widthAnchor.constraint(equalToConstant: 12).isActive = true
        hdrSwatch.heightAnchor.constraint(equalToConstant: 12).isActive = true
    }
}
