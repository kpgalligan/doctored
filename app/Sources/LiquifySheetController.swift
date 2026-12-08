import AppKit

/// Filters ▸ Liquify…: a modal workspace on the active raster layer.
/// Drags in the preview push, twirl, pucker, bloat, reconstruct, freeze or
/// thaw through `LiquifySession`, which previews on a proxy; the document is
/// untouched until Apply, which runs the same strokes at full size as one
/// undo step (`EditorViewController.commitLiquify`). Settings are not kept
/// between openings.
final class LiquifySheetController: NSViewController {
    /// The popup's tools, in order. Twirl is one entry (clockwise); ⌥ at
    /// mouse-down turns it, and every other tool, the other way.
    static let tools = LiquifyTool.allCases.filter { $0 != .twirlCounterclockwise }
    /// The smallest preview, whatever the window.
    static let previewMinimum = CGSize(width: 400, height: 300)
    /// The editor window's content size less this is the most the sheet's content may take: macOS 26
    /// centres a sheet in the window's frame and the sheet window is about 20 pt taller than its
    /// content, so a 720 pt content height leaves 668 pt.
    static let windowMargin = CGSize(width: 64, height: 52)

    /// `window.contentLayoutRect.size` less `windowMargin`; a 1280 x 720 pt content size when nil.
    static func sheetRoom(in window: NSWindow?) -> CGSize {
        let content = window?.contentLayoutRect.size ?? CGSize(width: 1280, height: 720)
        return CGSize(width: content.width - windowMargin.width, height: content.height - windowMargin.height)
    }

    /// The magnification as a rounded whole percentage: 0.369 -> "37%".
    static func zoomText(_ magnification: CGFloat) -> String { "\(Int((magnification * 100).rounded()))%" }

    private weak var editor: EditorViewController?
    /// The edit's captured inputs: one of the two, by the document's depth.
    private let byte: OperationCapture?
    private let precision: PrecisionEditorCapture?
    private let colorSpace: CGColorSpace
    private(set) var session: LiquifySession
    let canvasView = LiquifyCanvasView(frame: .zero)
    let status = NSTextField(wrappingLabelWithString: "")
    private let scroll = NSScrollView()
    private let zoomLabel = NSTextField(labelWithString: "")
    private let toolPopup = NSPopUpButton()
    private let showMesh = NSButton(checkboxWithTitle: "Show Mesh", target: nil, action: nil)
    private let showMask = NSButton(checkboxWithTitle: "Show Mask", target: nil, action: nil)
    /// Size, Pressure, Density, in that order (a control's tag is its index).
    private var fields: [NSTextField] = []
    private var sliders: [NSSlider] = []
    private var undoButton: NSButton!
    private var restoreButton: NSButton!
    private var applyButton: NSButton!
    /// Runs while the mouse is down with a tool that dwells.
    private var dwellTimer: Timer?
    private var movedSinceTick = false
    /// The pointer in proxy pixels, for the brush outline.
    private var pointer: CGPoint?
    /// The magnification the readout shows.
    private var shownMagnification: CGFloat = 0

    /// Captures the editor's document, active layer and selection. Throws
    /// when the layer cannot be liquified or the workspace does not fit.
    init(editor: EditorViewController) throws {
        guard let document = editor.document, let doc = document.doc else {
            throw DoctoredCoreError(message: "Liquify needs an open document.")
        }
        if doc.isHighDepth {
            precision = try PrecisionEditorCapture(document)
            byte = nil
        } else {
            guard let capture = document.captureOperation(), capture.target == .layer else {
                throw DoctoredCoreError(message: "Liquify edits layer pixels only; select the layer's pixels first.")
            }
            byte = capture
            precision = nil
        }
        colorSpace = doc.colorSpace
        session = try LiquifySession(document: document)
        self.editor = editor
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("LiquifySheetController does not support NSCoder") }

    override func loadView() {
        let proxy = session.proxy
        canvasView.frame = NSRect(x: 0, y: 0, width: proxy.width, height: proxy.height)
        canvasView.layerFrame = CGRect(x: session.origin.x, y: session.origin.y,
                                       width: session.width, height: session.height)
        canvasView.onStrokeBegin = { [weak self] in self?.strokeBegan(at: $0, modifiers: $1) ?? false }
        canvasView.onStrokeMove = { [weak self] in self?.strokeMoved(to: $0) }
        canvasView.onStrokeEnd = { [weak self] in self?.strokeEnded() }
        canvasView.onHover = { [weak self] in self?.pointerMoved(to: $0) }
        if let mask = session.clipMask {
            canvasView.baseImage = proxy.makeCGImage(in: colorSpace)
            canvasView.clipMask = CanvasSelection.grayImage(mask, proxy.width, proxy.height)
        }
        // A canvas smaller than the preview floats in its middle, over the void.
        scroll.contentView = CenteringClipView()
        scroll.documentView = canvasView
        scroll.hasHorizontalScroller = true
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = true
        scroll.backgroundColor = DS.canvasVoid
        scroll.allowsMagnification = true
        scroll.minMagnification = 0.01
        scroll.maxMagnification = 8
        // The size follows the editor window once the rest of the sheet is built.
        let previewHeight = scroll.heightAnchor.constraint(equalToConstant: Self.previewMinimum.height)
        let fit = StickerButton(title: "Fit", style: .secondary, target: self, action: #selector(fitClicked(_:)))
        fit.identifier = NSUserInterfaceItemIdentifier("liquify.fit")
        let actual = StickerButton(title: "100%", style: .secondary, target: self, action: #selector(actualClicked(_:)))
        actual.identifier = NSUserInterfaceItemIdentifier("liquify.actual")
        zoomLabel.font = DS.mono(11)
        zoomLabel.textColor = DS.textMuted
        let toolbar = NSStackView()
        toolbar.spacing = 8
        toolbar.addView(fit, in: .leading)
        toolbar.addView(actual, in: .leading)
        toolbar.addView(zoomLabel, in: .trailing)
        let preview = NSStackView(views: [scroll, toolbar])
        preview.orientation = .vertical; preview.alignment = .leading; preview.spacing = 10
        toolbar.widthAnchor.constraint(equalTo: scroll.widthAnchor).isActive = true

        toolPopup.addItems(withTitles: Self.tools.map { $0 == .twirlClockwise ? "Twirl" : $0.title })
        toolPopup.identifier = NSUserInterfaceItemIdentifier("liquify.tool")
        toolPopup.target = self; toolPopup.action = #selector(toolChanged(_:))
        toolPopup.toolTip = "Drag in the preview. Hold ⌥ as you press to reverse the tool."
        let toolRow = NSStackView(views: [fieldLabel("Tool"), toolPopup])
        toolRow.distribution = .fill; toolRow.spacing = 8
        var controls: [NSView] = [toolRow]
        // The slider's reach follows the layer; the field takes any size to 5,000 px.
        let longest = Double(max(session.width, session.height))
        let rows: [(name: String, id: String, value: Double, low: Double, high: Double)] = [
            ("Size (px)", "size", session.size, 1, min(5000, max(100, longest))),
            ("Pressure (%)", "pressure", session.pressure, 0, 100),
            ("Density (%)", "density", session.density, 0, 100),
        ]
        for (index, row) in rows.enumerated() {
            let field = selectionSheetField(row.value, identifier: "liquify.\(row.id)",
                                            target: self, action: #selector(fieldChanged(_:)))
            field.tag = index
            field.stringValue = Self.text(row.value)
            let slider = NSSlider(value: row.value, minValue: row.low, maxValue: row.high,
                                  target: self, action: #selector(sliderChanged(_:)))
            slider.tag = index; slider.isContinuous = true
            // Under its label's line, where the demo driver's label lookup cannot find it.
            slider.identifier = NSUserInterfaceItemIdentifier("liquify.\(row.id).slider")
            slider.widthAnchor.constraint(equalToConstant: 210).isActive = true
            fields.append(field); sliders.append(slider)
            let line = NSStackView(views: [fieldLabel(row.name), field])
            line.distribution = .fill; line.spacing = 8
            controls.append(line); controls.append(slider)
        }
        showMesh.identifier = NSUserInterfaceItemIdentifier("liquify.mesh")
        showMesh.target = self; showMesh.action = #selector(overlayChanged(_:))
        showMask.identifier = NSUserInterfaceItemIdentifier("liquify.mask")
        showMask.state = .on
        showMask.target = self; showMask.action = #selector(overlayChanged(_:))
        showMask.toolTip = "Tint and outline the areas Freeze Mask protects."
        // No key equivalent on either: ⌘Z belongs to Edit ▸ Undo.
        undoButton = StickerButton(title: "Undo Stroke", style: .secondary, target: self,
                                   action: #selector(undoStrokeClicked(_:)))
        undoButton.identifier = NSUserInterfaceItemIdentifier("liquify.undo")
        restoreButton = StickerButton(title: "Restore All", style: .secondary, target: self,
                                      action: #selector(restoreAllClicked(_:)))
        restoreButton.identifier = NSUserInterfaceItemIdentifier("liquify.restore")
        let buttons = NSStackView(views: [undoButton, restoreButton])
        buttons.spacing = 8
        controls += [showMesh, showMask, buttons]
        let options = NSStackView(views: controls)
        options.orientation = .vertical; options.alignment = .leading; options.spacing = 6
        options.widthAnchor.constraint(equalToConstant: 220).isActive = true
        let row = NSStackView(views: [preview, options])
        row.orientation = .horizontal; row.alignment = .top; row.spacing = 24
        // The preview takes the room the editor window leaves beside the options column and
        // above the rest of the sheet, from `previewMinimum` up to the proxy's own size.
        let room = Self.sheetRoom(in: editor?.view.window)
        let chromeWidth = 2 * sheetInset + row.spacing + options.fittingSize.width
        let previewWidth = max(Self.previewMinimum.width,
                               min(CGFloat(proxy.width), room.width - chromeWidth)).rounded(.down)
        scroll.widthAnchor.constraint(equalToConstant: previewWidth).isActive = true
        previewHeight.isActive = true
        status.identifier = NSUserInterfaceItemIdentifier("liquify.status")
        status.font = DS.sans(11); status.textColor = DS.textMuted
        status.preferredMaxLayoutWidth = previewWidth + chromeWidth - 2 * sheetInset
        let content = NSStackView(views: [row, status])
        content.orientation = .vertical; content.alignment = .leading; content.spacing = 12
        applyButton = sheetApplyButton(target: self, action: #selector(applyClicked(_:)))
        applyButton.identifier = NSUserInterfaceItemIdentifier("liquify.apply")
        let cancel = sheetCancelButton(target: self, action: #selector(cancelClicked(_:)))
        cancel.identifier = NSUserInterfaceItemIdentifier("liquify.cancel")
        view = makeSheetView(title: "Liquify",
            hint: "Drag in the preview to reshape the layer. Freeze Mask protects what you paint over. Apply creates one reversible edit.",
            content: content, buttonRow: makeButtonRow(cancel: cancel, apply: applyButton),
            width: previewWidth + chromeWidth)
        previewHeight.constant = max(Self.previewMinimum.height,
                                     min(CGFloat(proxy.height),
                                         Self.previewMinimum.height + room.height - view.fittingSize.height))
            .rounded(.down)
        scroll.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(magnificationChanged(_:)),
                                               name: NSScrollView.didEndLiveMagnifyNotification, object: scroll)
        NotificationCenter.default.addObserver(self, selector: #selector(magnificationChanged(_:)),
                                               name: NSView.boundsDidChangeNotification, object: scroll.contentView)
        refresh()
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        fitClicked(nil)
    }

    override func viewWillDisappear() {
        super.viewWillDisappear()
        stopDwelling()
    }

    // MARK: - Controls

    private static func text(_ value: Double) -> String {
        value == value.rounded() ? String(Int(value)) : String(value)
    }

    @objc private func toolChanged(_ sender: Any?) {
        let index = toolPopup.indexOfSelectedItem
        if Self.tools.indices.contains(index) { session.tool = Self.tools[index] }
    }

    @objc private func sliderChanged(_ sender: NSSlider) { setAmount(sender.tag, sender.doubleValue.rounded()) }
    @objc private func fieldChanged(_ sender: NSTextField) { setAmount(sender.tag, Double(sender.stringValue) ?? .nan) }

    /// Size (1…5,000 px), Pressure or Density (0…100 %), clamped; a value that
    /// is not a number puts the current one back in the field.
    private func setAmount(_ index: Int, _ value: Double) {
        guard fields.indices.contains(index) else { return }
        if value.isFinite {
            switch index {
            case 0: session.size = min(5000, max(1, value))
            case 1: session.pressure = min(100, max(0, value))
            default: session.density = min(100, max(0, value))
            }
        }
        let current = [session.size, session.pressure, session.density][index]
        fields[index].stringValue = Self.text(current)
        sliders[index].doubleValue = current
        showBrush()
    }

    @objc private func overlayChanged(_ sender: Any?) { showOverlays() }

    /// The whole canvas in the preview's content without scrollers, never past 100 %, rounded
    /// down to 1/10,000 so a rounding error never shows a scroller.
    @objc func fitClicked(_ sender: Any?) {
        let size = NSScrollView.contentSize(forFrameSize: scroll.frame.size, horizontalScrollerClass: nil,
                                            verticalScrollerClass: nil, borderType: scroll.borderType,
                                            controlSize: .regular, scrollerStyle: scroll.scrollerStyle)
        let scale = min(size.width / canvasView.bounds.width, size.height / canvasView.bounds.height, 1)
        setMagnification((scale * 10_000).rounded(.down) / 10_000)
    }

    @objc func actualClicked(_ sender: Any?) { setMagnification(1) }

    /// The one way the sheet changes the preview's magnification (Fit, 100 %):
    /// clamped to the scroll view's min/max, set, then `magnificationChanged(nil)`.
    func setMagnification(_ magnification: CGFloat) {
        scroll.magnification = min(scroll.maxMagnification, max(scroll.minMagnification, magnification))
        magnificationChanged(nil)
    }

    /// Every magnification change, the sheet's own and a pinch alike, ends here: a live magnify's
    /// end, or the clip view's bounds changing. A scroll leaves the magnification as shown and
    /// returns; otherwise the readout follows, and the canvas redraws for its sampling and its
    /// outlines' widths, which follow the magnification.
    @objc private func magnificationChanged(_ notification: Notification?) {
        let magnification = scroll.magnification
        guard magnification != shownMagnification else { return }
        shownMagnification = magnification
        zoomLabel.stringValue = Self.zoomText(magnification)
        canvasView.needsDisplay = true
    }

    // MARK: - Display

    private func showPreview() { canvasView.image = session.preview.makeCGImage(in: colorSpace) }

    /// The freeze coverage, tinted by the view, and with `traced` its edge, outlined by the
    /// view. The edge is the selection contour adapter's whole-proxy trace, so it is admitted
    /// first, as every main-thread mask selection is; a refusal keeps the tint without the
    /// edge, silently, since the edge is a display aid. Untraced, the edge stays as it was.
    private func showFreeze(traced: Bool) {
        let proxy = session.proxy
        guard showMask.state == .on, let coverage = session.freezeMask() else {
            canvasView.freezeImage = nil
            canvasView.freezeOutline = nil
            return
        }
        guard traced else {
            canvasView.freezeImage = CanvasSelection.grayImage(coverage, proxy.width, proxy.height)
            return
        }
        let construction = UInt64(proxy.width) * UInt64(proxy.height) * 8 + CanvasSelection.contourWorkingBytes
        guard (try? RasterResources.shared.admit(scratch: construction)) != nil else {
            canvasView.freezeImage = CanvasSelection.grayImage(coverage, proxy.width, proxy.height)
            canvasView.freezeOutline = nil
            return
        }
        let selection = CanvasSelection(shape: .mask(coverage), canvasWidth: proxy.width, canvasHeight: proxy.height)
        canvasView.freezeImage = selection?.maskImage
        canvasView.freezeOutline = selection?.maskContour
    }

    /// The mesh and the freeze overlay. The mesh and the freeze edge are
    /// whole-proxy work, so they follow a stroke when the stroke ends, not as
    /// it is dragged.
    private func showOverlays() {
        canvasView.meshImage = showMesh.state == .on
            ? (try? session.meshImage())?.makeCGImage(in: ColorProfile.sRGB) : nil
        showFreeze(traced: true)
    }

    private func showBrush() {
        canvasView.brush = pointer.map { (center: $0, radius: session.proxyBrushRadius) }
    }

    /// The stroke list changed: the picture, its overlays and the buttons.
    private func refresh() {
        showPreview()
        showOverlays()
        let any = !session.strokes.isEmpty
        undoButton.isEnabled = any
        restoreButton.isEnabled = any
        applyButton.isEnabled = any
    }

    /// One beep and the sentence on the status line.
    private func refuse(_ error: Error) {
        NSSound.beep()
        status.stringValue = error.localizedDescription
    }

    // MARK: - Drags (forwarded by `LiquifyCanvasView`, in proxy pixels)

    func pointerMoved(to point: CGPoint?) {
        pointer = point
        showBrush()
    }

    func strokeBegan(at point: CGPoint, modifiers: NSEvent.ModifierFlags) -> Bool {
        do {
            try session.begin(at: session.canvasPoint(proxy: point), reverse: modifiers.contains(.option))
        } catch {
            refuse(error)
            return false
        }
        status.stringValue = ""
        movedSinceTick = true
        if session.draft?.tool.dwells == true { startDwelling() }
        strokeChanged()
        return true
    }

    func strokeMoved(to point: CGPoint) {
        movedSinceTick = true
        extendStroke(to: session.canvasPoint(proxy: point), dwell: false)
    }

    func strokeEnded() {
        stopDwelling()
        guard session.finish() else { return }
        refresh()
    }

    /// A limit or the core's work refusal ends the stroke at its last
    /// accepted point.
    private func extendStroke(to point: CGPoint, dwell: Bool) {
        do {
            if try session.append(point, dwell: dwell) { strokeChanged() }
        } catch {
            refuse(error)
            strokeEnded()
        }
    }

    /// During a drag: the picture, and the mask while it is being painted.
    private func strokeChanged() {
        showPreview()
        if let tool = session.draft?.tool, tool == .freeze || tool == .thaw { showFreeze(traced: false) }
    }

    /// A tool that dwells keeps working while the pointer rests: fifteen times
    /// a second, a tick that saw no drag since the one before repeats the last
    /// point. `.common`, so it also fires while AppKit tracks the mouse.
    private func startDwelling() {
        stopDwelling()
        let timer = Timer(timeInterval: 1.0 / 15, repeats: true) { [weak self] _ in self?.dwellTick() }
        RunLoop.main.add(timer, forMode: .common)
        dwellTimer = timer
    }

    private func stopDwelling() {
        dwellTimer?.invalidate()
        dwellTimer = nil
    }

    private func dwellTick() {
        if !movedSinceTick, let last = session.draft?.points.last { extendStroke(to: last, dwell: true) }
        movedSinceTick = false
    }

    // MARK: - Buttons

    @objc func undoStrokeClicked(_ sender: Any?) {
        do {
            guard try session.undoStroke() else { NSSound.beep(); return }
        } catch {
            refuse(error)
            return
        }
        status.stringValue = ""
        refresh()
    }

    @objc func restoreAllClicked(_ sender: Any?) {
        do {
            guard try session.restoreAll() else { NSSound.beep(); return }
        } catch {
            refuse(error)
            return
        }
        status.stringValue = ""
        refresh()
    }

    /// The session lets go of its fields, preview and reservation before the
    /// full-size job is admitted; the view keeps its last frame, so the
    /// picture does not snap back while the job runs. A job that changed
    /// nothing (or did not complete) rebuilds the session and keeps the sheet.
    @objc func applyClicked(_ sender: Any?) {
        strokeEnded()
        guard let editor, !session.strokes.isEmpty else { NSSound.beep(); return }
        guard BackgroundWork.awaitSlotForSheetApply(status: status) else { return }
        session.suspend()
        canvasView.meshImage = nil
        canvasView.freezeImage = nil
        canvasView.freezeOutline = nil
        if editor.commitLiquify(session.strokes, byte: byte, precision: precision, record: .liquify(session.strokes)) {
            dismiss(self)
            return
        }
        do {
            try session.resume()
            refresh()
            status.stringValue = "Liquify changed no pixel, or the edit did not complete."
        } catch { status.stringValue = error.localizedDescription }
    }

    @objc func cancelClicked(_ sender: Any?) {
        stopDwelling()
        session.suspend()
        dismiss(self)
    }
}
