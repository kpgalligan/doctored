import AppKit

// The text tool's typography: the style the tool types with (built from the
// controller's live family/size/alignment plus the options store's weight,
// italic, tracking, leading, baseline shift, underline and strikethrough),
// and the restore of a reopened layer's description into the bar and the
// canvas session. One builder in each direction, so the session previews
// exactly what the commit renders (TextStyle.attributes): the canvas
// session's NSTextView and TextLayer.render both take their attributes from
// the very TextStyle built here, and the commit's payload is built from
// the session's copy of it (ImageCanvasView.commitTextSession).
extension EditorViewController {
    /// The style the text tool types with: the live family/size/alignment
    /// plus the store's typography (weight, italic, tracking, leading,
    /// baseline shift, underline, strikethrough). The canvas session and
    /// every new payload are built from it. The store's numbers are read
    /// through the bar's own ranges (`TextToolOptions.clampingTypography`),
    /// so a bad UserDefaults blob can neither produce a description `decode`
    /// would reject as "not text" nor type with a value the bar cannot
    /// show.
    func currentTextStyle() -> TextStyle {
        let text = ToolOptionsStore.shared.text.clampingTypography()
        return TextStyle(
            family: fontFamily, size: Double(fontSize),
            weight: text.weight,
            italic: text.italic,
            tracking: text.tracking,
            leading: text.leading,
            baselineShift: text.baselineShift,
            underline: text.underline,
            strikethrough: text.strikethrough,
            alignment: textAlignment)
    }

    /// Restores a layer's description into the options bar (live copies +
    /// store) and the canvas session style, so the session draws with the
    /// description's OWN face — a family that is not installed here still
    /// previews exactly what an explicit re-render produces (the fallback
    /// face), while the bar's family popup keeps its last installed choice.
    ///
    /// EVERY typography field lands in the store, CLAMPED to the bar's
    /// ranges (`TextToolOptions.clampingTypography`): a description can
    /// carry a size, tracking or leading the bar cannot express, and stored
    /// raw it would poison every new session until the field was reset. The
    /// session keeps the layer's EXACT values, and the bar's style as it
    /// now reads becomes `textBarBaseline`: an options-bar edit gives the
    /// session only the fields that edit changed (`textStyleAfterOptionsEdit`),
    /// so a size, family or tracking the bar could not show survives every
    /// edit that does not touch it.
    func applyTextOptions(_ payload: TextLayerPayload) {
        let style = payload.style
        if style.isInstalled {
            fontFamily = style.family
        }
        setPaintColor(payload.nsColor)
        textAlignment = payload.nsAlignment
        var text = ToolOptionsStore.shared.text
        text.family = fontFamily
        text.size = style.size
        text.alignmentIndex = Self.alignmentIndex(textAlignment)
        text.weight = payload.weight
        text.italic = payload.italic
        text.tracking = payload.tracking
        text.leading = payload.leading
        text.baselineShift = payload.baselineShift
        text.underline = payload.underline
        text.strikethrough = payload.strikethrough
        let stored = text.clampingTypography()
        ToolOptionsStore.shared.text = stored
        fontSize = CGFloat(stored.size)
        canvas.textStyle = style
        textBarBaseline = currentTextStyle()
        optionsBar.refreshValues()
    }

    /// The style a live session takes after an options-bar edit. With a
    /// re-edit session open, only the fields the edit changed move: the
    /// session's style merged from the bar's previous reading
    /// (`textBarBaseline`) to its current one, which becomes the new
    /// baseline. Otherwise the bar's style whole.
    func textStyleAfterOptionsEdit() -> TextStyle {
        let bar = currentTextStyle()
        guard canvas.hasActiveTextSession, let baseline = textBarBaseline else { return bar }
        textBarBaseline = bar
        return canvas.textStyle.merging(from: baseline, to: bar)
    }

    /// A numeric Text field's `retyped`: true when `value`, the bound the
    /// field already shows, was typed over a reopened layer whose own `field`
    /// differs (a 1200 px layer shows Size's 1000 px), so the commit is an
    /// edit. The baseline's `field` becomes NaN, which differs from every
    /// value, so `textStyleAfterOptionsEdit` moves it into the session, as the
    /// Font setter's "" does for a pick of the checked family.
    func textFieldRetyped(_ field: WritableKeyPath<TextStyle, Double>, to value: Double) -> Bool {
        guard canvas.hasActiveTextSession, textBarBaseline != nil,
              canvas.textStyle[keyPath: field] != value else { return false }
        textBarBaseline?[keyPath: field] = .nan
        return true
    }
}

extension TextStyle {
    /// This style with every field that differs between `before` and
    /// `after` taken from `after`: an edit applied to a style that never
    /// held `before`.
    func merging(from before: TextStyle, to after: TextStyle) -> TextStyle {
        var merged = self
        if before.family != after.family { merged.family = after.family }
        if before.size != after.size { merged.size = after.size }
        if before.weight != after.weight { merged.weight = after.weight }
        if before.italic != after.italic { merged.italic = after.italic }
        if before.tracking != after.tracking { merged.tracking = after.tracking }
        if before.leading != after.leading { merged.leading = after.leading }
        if before.baselineShift != after.baselineShift { merged.baselineShift = after.baselineShift }
        if before.underline != after.underline { merged.underline = after.underline }
        if before.strikethrough != after.strikethrough { merged.strikethrough = after.strikethrough }
        if before.alignment != after.alignment { merged.alignment = after.alignment }
        return merged
    }
}
