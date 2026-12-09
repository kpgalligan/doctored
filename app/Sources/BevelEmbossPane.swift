import AppKit

/// Layer Style > Bevel & Emboss — the relief pane: structure (style,
/// technique — Smooth, Chisel Hard, Chisel Soft (#2) —, depth, direction,
/// size, soften), the light (angle and altitude, both
/// following the document's global light while Use Global Light is on, the
/// DropShadowPane pattern), and the highlight and shadow halves, each with
/// its own blend mode and colour on one row, then its opacity; then the
/// Contour and Texture sub-panels as sections of the pane. The Texture
/// section is its checkbox, the Pattern Overlay's rows without Angle
/// (`PatternFillRows`: Pattern, Scale, Link with Layer, Snap to Origin),
/// Depth −1000…+1000 % and Invert. Each section's rows show while its
/// checkbox is on; switched off, its settings are kept. Every control writes
/// through the binding; the sheet previews through the projection.
final class BevelEmbossPane: NSObject, LayerStylePane {
    let view: NSView
    private let rows: [PaneRow]
    private let binding: EffectBinding<BevelEmbossEffect>
    private let sections: BevelSectionRows

    /// `layerOrigin` and `layerOffset` are the Pattern Overlay pane's (`PatternFillRows`): the
    /// layer content's top left and the layer's offset, for the texture's Snap to Origin.
    init(binding: EffectBinding<BevelEmbossEffect>, context: LayerStylePaneContext,
         layerOrigin: @escaping () -> CGPoint?,
         layerOffset: @escaping () -> (x: Int, y: Int)?) {
        self.binding = binding
        // The sections exist before the rows so the two checkboxes' closures
        // can reach them; they learn the grid once it is built below.
        let sections = BevelSectionRows()
        self.sections = sections
        // -- Structure --
        let style = PaneRows.popup(
            "Style:",
            titles: ["Outer Bevel", "Inner Bevel", "Emboss", "Pillow Emboss"],
            values: BevelEmbossEffect.styles,
            get: { binding.read().style },
            set: { value in binding.update { $0.style = value } })
        // Smooth is nil and writes no key (#2).
        let technique = PaneRows.popup(
            "Technique:",
            titles: ["Smooth", "Chisel Hard", "Chisel Soft"],
            values: BevelEmbossEffect.techniques,
            get: { binding.read().technique ?? "smooth" },
            set: { value in binding.update { $0.technique = value == "smooth" ? nil : value } })
        // Depth runs 1…1000 %; the model holds 1.0 = 100 %.
        let depth = PaneRows.slider(
            "Depth:", min: 1, max: 1000, integer: true,
            format: { String(format: "%.0f %%", $0) },
            get: { binding.read().depth * 100 },
            set: { value in binding.update { $0.depth = value / 100 } })
        let direction = PaneRows.popup(
            "Direction:",
            titles: ["Up", "Down"],
            values: BevelEmbossEffect.directions,
            get: { binding.read().direction },
            set: { value in binding.update { $0.direction = value } })
        let size = PaneRows.pixels(
            "Size:", max: 250,
            get: { binding.read().size },
            set: { value in binding.update { $0.size = value } })
        let soften = PaneRows.pixels(
            "Soften:", max: 16,
            get: { binding.read().soften },
            set: { value in binding.update { $0.soften = value } })

        // -- Shading -- With Use Global Light on, Angle and Altitude show
        // and edit the document's light (what the core actually reads);
        // off, the effect's own.
        let angle = PaneRows.angle(
            "Angle:",
            get: {
                let fx = binding.read()
                return fx.useGlobalLight ? context.globalLight.read().angle : fx.angle
            },
            set: { value in
                if binding.read().useGlobalLight {
                    context.globalLight.update { $0.angle = value }
                } else {
                    binding.update { $0.angle = value }
                }
            })
        let altitude = PaneRows.slider(
            "Altitude:", min: 0, max: 90, integer: true,
            format: { String(format: "%.0f°", $0) },
            get: {
                let fx = binding.read()
                return fx.useGlobalLight ? context.globalLight.read().altitude : fx.altitude
            },
            set: { value in
                if binding.read().useGlobalLight {
                    context.globalLight.update { $0.altitude = value }
                } else {
                    binding.update { $0.altitude = value }
                }
            })
        let useGlobalLight = PaneRows.checkbox(
            "Use Global Light",
            get: { binding.read().useGlobalLight },
            set: { on in
                // Turning it OFF keeps the light being shown: the effect
                // adopts the global angle and altitude rather than jumping
                // back to whatever it held before.
                let shown = context.globalLight.read()
                binding.update { fx in
                    fx.useGlobalLight = on
                    if !on {
                        fx.angle = shown.angle
                        fx.altitude = shown.altitude
                    }
                }
                angle.reload()
                altitude.reload()
            })

        // -- Highlight and shadow: each mode with its colour on one row --
        let highlightBlend = PaneRows.blendPopup(
            "Highlight Mode:", modes: context.blendModes,
            get: { binding.read().highlightBlend },
            set: { value in binding.update { $0.highlightBlend = value } })
        let highlightColor = PaneRows.slotColor(
            "Highlight Color:",
            get: {
                let fx = binding.read()
                return StyleSlotColor(hex: fx.highlightColor, linear: fx.highlightLinear)
            },
            set: { value in
                binding.update {
                    $0.highlightColor = value.hex
                    $0.highlightLinear = value.linear
                }
            })
        let highlightOpacity = PaneRows.percent(
            "Highlight Opacity:",
            get: { binding.read().highlightOpacity },
            set: { value in binding.update { $0.highlightOpacity = value } })
        let shadowBlend = PaneRows.blendPopup(
            "Shadow Mode:", modes: context.blendModes,
            get: { binding.read().shadowBlend },
            set: { value in binding.update { $0.shadowBlend = value } })
        let shadowColor = PaneRows.slotColor(
            "Shadow Color:",
            get: {
                let fx = binding.read()
                return StyleSlotColor(hex: fx.shadowColor, linear: fx.shadowLinear)
            },
            set: { value in
                binding.update {
                    $0.shadowColor = value.hex
                    $0.shadowLinear = value.linear
                }
            })
        let shadowOpacity = PaneRows.percent(
            "Shadow Opacity:",
            get: { binding.read().shadowOpacity },
            set: { value in binding.update { $0.shadowOpacity = value } })

        // -- Gloss Contour, and the Contour sub-panel: a section of
        // the pane (its checkbox, the contour and its Range).
        let glossContour = PaneRows.contour(
            "Gloss Contour:",
            get: { binding.read().glossContour },
            set: { value in binding.update { $0.glossContour = value } },
            antiAliased: { binding.read().glossAntiAliased },
            setAntiAliased: { value in binding.update { $0.glossAntiAliased = value } })
        let contour = PaneRows.contour(
            get: { binding.read().contour },
            set: { value in binding.update { $0.contour = value } },
            antiAliased: { binding.read().contourAntiAliased },
            setAntiAliased: { value in binding.update { $0.contourAntiAliased = value } })
        let contourRange = PaneRows.range(
            get: { binding.read().contourRange },
            set: { value in binding.update { $0.contourRange = value } })
        let contourEnabled = PaneRows.checkbox(
            "Contour",
            get: { binding.read().contourEnabled ?? false },
            set: { on in
                binding.update { $0.contourEnabled = on ? true : nil }
                sections.apply(binding.read())
                context.relayout()
                if on { revealRow(contourRange) }
            })

        // -- The Texture sub-panel: the texture is written
        // whole once the checkbox is first turned on, the defaults until
        // edited; switched off it is kept for the sheet.
        let texture = EffectBinding<BevelTexture>(
            get: { binding.read().texture ?? BevelTexture() },
            set: { value in binding.update { $0.texture = value } })
        let textureFill = PatternFillRows.make(
            binding: EffectBinding<PatternFill>(
                get: { texture.read().fill },
                set: { value in texture.update { $0.fill = value } }),
            layerOrigin: layerOrigin, layerOffset: layerOffset, showsAngle: false)
        // The texture Depth runs −1000…+1000 %; the model holds 1.0 = +100 %.
        let textureDepth = PaneRows.slider(
            "Texture Depth:", min: -1000, max: 1000, integer: true,
            format: { readoutNumber($0, sign: .always) + " %" },
            get: { texture.read().depth * 100 },
            set: { value in texture.update { $0.depth = value / 100 } })
        let invert = PaneRows.checkbox(
            "Invert",
            get: { texture.read().invert },
            set: { value in texture.update { $0.invert = value } })
        let textureEnabled = PaneRows.checkbox(
            "Texture",
            get: { binding.read().textureEnabled ?? false },
            set: { on in
                binding.update {
                    $0.textureEnabled = on ? true : nil
                    if on, $0.texture == nil { $0.texture = BevelTexture() }
                }
                sections.apply(binding.read())
                context.relayout()
                if on { revealRow(invert) }
            })

        let highlight = ModeColorRow(
            mode: highlightBlend, color: highlightColor, colorName: "Highlight Color")
        let shadow = ModeColorRow(mode: shadowBlend, color: shadowColor, colorName: "Shadow Color")
        let contourRows: [PaneRow] = [contour, contourRange]
        let textureRows: [PaneRow] = textureFill + [textureDepth, invert]
        let all: [PaneRow] = [
            style, technique, depth, direction, size, soften,
            angle, altitude, useGlobalLight, glossContour,
            highlight, highlightOpacity,
            shadow, shadowOpacity,
            contourEnabled,
        ] + contourRows + [textureEnabled] + textureRows
        rows = all
        let grid = PaneRows.grid(all)
        // 8 pt between rows (the shared stop editor's, `GradientStopsPane`), not the panes'
        // 10: this pane's 16 rows at open then fit the 467 pt the 668 pt sheet gives a pane.
        grid.rowSpacing = 8
        // The grid indices of each section's rows, from the row array.
        let index = { (row: PaneRow) in all.firstIndex { $0 === row } }
        sections.grid = grid
        sections.contourRows = contourRows.compactMap(index)
        sections.textureRows = textureRows.compactMap(index)
        sections.apply(binding.read())
        let stack = NSStackView(views: [grid])
        stack.orientation = .vertical
        stack.alignment = .leading
        view = stack
        super.init()
    }

    func reload() {
        rows.forEach { $0.reload() }
        sections.apply(binding.read())
    }
}

/// After a section opened: lays the sheet out, then scrolls the section's
/// last row into the pane's view.
private func revealRow(_ row: PaneRow) {
    guard let last = row.views.last else { return }
    last.window?.layoutIfNeeded()
    last.scrollToVisible(last.bounds)
}

/// Shows the Contour and Texture sections' rows while their checkbox is on and
/// hides them while it is off (the checkbox rows themselves always show).
private final class BevelSectionRows {
    var grid: NSGridView?
    var contourRows: [Int] = []
    var textureRows: [Int] = []

    func apply(_ fx: BevelEmbossEffect) {
        guard let grid = grid else { return }
        for index in contourRows where index < grid.numberOfRows {
            grid.row(at: index).isHidden = fx.contourEnabled != true
        }
        for index in textureRows where index < grid.numberOfRows {
            grid.row(at: index).isHidden = fx.textureEnabled != true
        }
    }
}

/// A blend mode popup with its colour swatch beside it, in the readout
/// column, on one row; the swatch is named for VoiceOver, since the row's
/// label names the mode.
private final class ModeColorRow: NSObject, PaneRow {
    private let mode: PanePopupRow
    private let color: PaneColorRow

    var views: [NSView] { [mode.views[0], mode.views[1], color.views[1]] }

    init(mode: PanePopupRow, color: PaneColorRow, colorName: String) {
        self.mode = mode
        self.color = color
        super.init()
        color.views[1].setAccessibilityLabel(colorName)
    }

    func reload() {
        mode.reload()
        color.reload()
    }
}
