import AppKit

/// The Info tab's entry points and the live cursor readout that feeds it.
extension EditorViewController {
    /// View > Info (also the other panels' Info tab).
    @objc func showInfo(_ sender: Any?) {
        layersPanelVisible = true
        showInfoTab()
    }

    func showInfoTab() {
        panelTab = 3
        // The panel PULLS the selection when it starts a background scan:
        // it needs the struct (not the bounds) to build the mask its
        // histogram is gated by, and it must take it on the main thread.
        // Installed here because this is the only path that makes the tab
        // visible, and a hidden panel never scans.
        infoPanel?.selectionProvider = { [weak self] in self?.canvas.selection }
        updatePanelVisibility()
        seedInfoReadout()
    }

    /// The exact number of selected pixels for the Info panel's Area row,
    /// or nil when the editor cannot answer for free — the panel then
    /// measures it on its own background queue, in the same pass that
    /// builds the mask its histogram is gated by, so one canvas scan per
    /// completed gesture buys both answers and the main thread pays for
    /// neither.
    ///
    /// "Free" means the shape's coverage IS its bounds: a pixel-aligned
    /// rectangle (Select All, a snapped marquee) is 255 inside and 0
    /// outside, so width × height is exactly the count under the >= 128
    /// rule everything else in the app measures coverage by. An ellipse, a
    /// lasso polygon or a wand mask is not, and a bounding-box estimate
    /// would overstate an ellipse by a fifth.
    func selectedPixelArea() -> Int? {
        guard let selection = canvas.selection else { return nil }
        if selection.isFullCanvas {
            return selection.canvasWidth * selection.canvasHeight
        }
        guard case .rect(let rect) = selection.shape, rect == rect.integral else { return nil }
        let bounds = selection.bounds
        return Int(bounds.width) * Int(bounds.height)
    }

    /// Every cursor move over the canvas, in image pixels — pure reporting,
    /// so nothing here touches `needsDisplay`.
    ///
    /// nil means the cursor LEFT the canvas. Off the image (nil, or a point
    /// past its edges) the readout keeps its last values, since the pixel
    /// just left is often the one wanted, but draws the pointer rows dimmed,
    /// so a reading is never taken for the pointer's current point; the next
    /// reading on the image restores them.
    func cursorMoved(to point: CGPoint?) {
        // The ruler marks track the pointer whether or not the Info tab is
        // open, so this goes ABOVE the early-out below. Each strip dirties
        // only its mark's own two rectangles and never the canvas, which is
        // what onCursorMove's contract requires.
        rulerCursorMoved(point)
        // Only the visible Info tab reads pixels; every other tab pays
        // nothing for mouse tracking.
        guard layersPanelVisible, panelTab == 3, let infoPanel = infoPanel else { return }
        guard let document, let doc = document.doc else { return }
        let pixel = point.map { (x: Int(floor($0.x)), y: Int(floor($0.y))) }
        guard let pixel, doc.sampleBlockTouchesCanvas(pixel, reach: 0) else {
            infoPointerLeftImage()
            return
        }
        // Coalesce on the pixel, not the point: a mouse-moved stream inside
        // one pixel at 800 % zoom would otherwise re-sample the composite
        // dozens of times for the same answer.
        if let last = lastCursorPixel, last.x == pixel.x, last.y == pixel.y { return }
        lastCursorPixel = pixel
        infoPanel.setPointerOnImage(true)
        // reach 0 — THE pixel under the cursor, not a neighbourhood mean.
        // The eyedropper's sample size is a paint-picking convenience; a
        // readout that quietly averaged a 5×5 block would report a colour
        // no pixel of the document actually holds.
        if doc.isHighDepth { infoPanel.setPrecisionCursor(pixel); return }
        do { infoPanel.setCursor(try PixelReadout.at(pixel, in: document, reach: 0)) }
        catch { infoPanel.setCursorFailure(pixel, message: error.localizedDescription) }
    }

    /// The pointer is off the image: the pointer rows dim, and the coalescing
    /// key is dropped so the next reading, even of the same pixel, restores them.
    private func infoPointerLeftImage() {
        lastCursorPixel = nil
        infoPanel?.setPointerOnImage(false)
    }

    /// Reads the pixel the pointer is ALREADY over when the Info tab opens,
    /// so the panel does not sit on em dashes until the mouse happens to
    /// move. With the pointer anywhere but over the canvas, the pointer rows
    /// dim instead.
    private func seedInfoReadout() {
        guard layersPanelVisible, panelTab == 3, infoPanel != nil else { return }
        guard let window = view.window else { return }
        let inWindow = window.convertPoint(fromScreen: NSEvent.mouseLocation)
        let point = canvas.convert(inWindow, from: nil)
        // `visibleRect`, not `bounds`: at any zoom past fit the canvas view
        // extends well beyond its clip view, so a pointer resting over the
        // panel maps to a canvas point the user cannot even see.
        guard canvas.visibleRect.contains(point) else {
            infoPointerLeftImage()
            return
        }
        // The seed must not be swallowed by the coalescing key: opening the
        // tab a second time over the same pixel still has a readout to fill.
        lastCursorPixel = nil
        cursorMoved(to: point)
    }
}
