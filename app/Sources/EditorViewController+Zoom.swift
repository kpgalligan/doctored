import AppKit

/// The fit rule every Fit reaches through `zoomToFit` (View ▸ Zoom to Fit, the options bar's
/// and the Navigator's Fit, `set_view fit`, the refit after a canvas-size change), the zoom a
/// window opens at, and the clearance a new window's default size leaves around its canvas.
///
/// A fit keeps a 16 pt margin on every side and keeps the canvas clear of the floating zoom
/// pill at the well's bottom-leading corner: when the centred canvas would reach under the
/// pill, the fit takes the largest scale at which it clears the pill by 8 pt, below it or
/// beside it, whichever is larger.
extension EditorViewController {
    /// The fit's margin on every side.
    static let fitMargin: CGFloat = 16
    /// The zoom pill's inset from the well's leading and bottom edges (`loadView`).
    static let zoomPillInset: CGFloat = 16
    /// The space a fitted canvas keeps beyond the pill.
    static let fitPillGap: CGFloat = 8

    /// Added around the canvas by a new window's default size (`EditorWindowController`), so an
    /// unclamped document opens at 100 % inside the fit's margins and clear of the pill:
    /// (2 × fitMargin, 2 × (zoomPillInset + DS.zoomHUDHeight + fitPillGap)) = (32, 108). Both
    /// vertical margins take the pill's band because the canvas is centred.
    static var openingClearance: CGSize {
        CGSize(width: 2 * fitMargin,
               height: 2 * (zoomPillInset + DS.zoomHUDHeight + fitPillGap))
    }

    /// The fit's scale, uncapped, for `content` (w × h) centred in `viewport` (W × H).
    ///
    /// s0 = min(max(W − 2·fitMargin, 1)/w, max(H − 2·fitMargin, 1)/h) is the margins' fit.
    /// s_h = (H − 2·(pill.maxY + fitPillGap))/h and s_w = (W − 2·(pill.maxX + fitPillGap))/w are
    /// the largest scales at which the centred canvas clears the pill below it or beside it; the
    /// result is min(s0, max(s_h, s_w)), or s0 when max(s_h, s_w) ≤ 0 (a well too small for
    /// either). `pill` is the pill's offset from the viewport's bottom-leading corner, y up.
    /// E.g. pill (16, 16, 106, 30) in 800 × 500: 1600 × 1000 → 0.392 (s_h); 1000 × 1600 →
    /// 0.2925 (= s0, the pill already clear beside the canvas).
    static func fitScale(content: CGSize, viewport: CGSize, pill: CGRect) -> CGFloat {
        let margins = min(max(viewport.width - fitMargin * 2, 1) / content.width,
                          max(viewport.height - fitMargin * 2, 1) / content.height)
        let below = (viewport.height - 2 * (pill.maxY + fitPillGap)) / content.height
        let beside = (viewport.width - 2 * (pill.maxX + fitPillGap)) / content.width
        let clear = max(below, beside)
        return clear > 0 ? min(margins, clear) : margins
    }

    /// `fitScale` for the well as it is laid out now; nil without a document or with an empty
    /// canvas host.
    func fitZoom() -> CGFloat? {
        guard document?.doc != nil else { return nil }
        let size = canvasHost.frame.size
        guard size.width > 0, size.height > 0 else { return nil }
        // The viewport as it is once the canvas fits: legacy scrollers a larger zoom showed
        // take their width out of `contentSize` and hide after the fit, so measuring with them
        // fitted short (30.1 % from 100 %, 30.6 % from fit, for a 5000 px photo) and a second
        // Fit, or the first after an open, reframed the canvas.
        let viewport = NSScrollView.contentSize(
            forFrameSize: scrollView.frame.size, horizontalScrollerClass: nil,
            verticalScrollerClass: nil, borderType: scrollView.borderType,
            controlSize: .regular, scrollerStyle: scrollView.scrollerStyle)
        // The pill as its offset from the well's bottom-leading corner, y up: a plain
        // NSScrollView is flipped, so its own y runs from the top.
        let inWell = scrollView.convert(zoomPill.frame, from: zoomPill.superview)
        let y = scrollView.isFlipped ? scrollView.bounds.height - inWell.maxY : inWell.minY
        let pill = CGRect(x: inWell.minX, y: y, width: inWell.width, height: inWell.height)
        return Self.fitScale(content: size, viewport: viewport, pill: pill)
    }

    /// The zoom a window opens at: 100 % when the canvas fits inside the fit's margins clear of
    /// the pill, else the fit. The window is laid out first, so a frame set after
    /// `EditorWindowController.init`'s layout pass (window memory, `DemoDriver.placeNewEditor`)
    /// is the one measured. nil without a document. Nothing re-fits after the opening, so a
    /// zoom the user chose is never overridden.
    func openingZoom() -> CGFloat? {
        guard let doc = document?.doc else { return nil }
        view.window?.layoutIfNeeded()
        layoutCanvasHost(canvasSize: doc.canvasSize)
        return min(fitZoom() ?? 1, 1)
    }
}
