"""Gradients and Fill: the Gradient tool's stops set in its Edit… sheet and dragged down a grey
sky, a white frame made with Edit > Fill, and a vignette kept on a gradient fill layer masked to
the photo inside the frame. A short quick tip (issue #90).

No explainer graphic: each step's result is on the photo, and the line names it.

The Gradient tool (the rail's own slot, `{"tool": "gradient"}`: the G key cycles it with the Paint
Bucket) shows its ramp in the options bar beside Edit… (`gradient.stops`,
EditorViewController+ToolOptions.gradientClusters), which opens GradientStopsSheetController over
the shared stop editor (GradientStopsPane: the ramp, GradientEditorView, 376 x 72 pt, then
Preset, Position, Opacity, Color, Midpoint, and the sheet's Smoothness; about 420 x 464 pt). A
fresh take's sheet opens on Foreground -> Background (black to white), since the tool stores no
stops yet. The Preset pull-down (`gradient-preset`, GradientPresetRow) lists the five built-ins
above the user's library; the setup saves the two gradients the story uses there with
`save_gradient` (the take's DR_GRADIENTS_DIR is its own private folder): Dusk (navy at 90 %,
pink at 60 %, a clear amber) and Vignette (clear black to 80 % black from the middle out).
Choosing Dusk replaces the
stops, so a retake in the same launch, whose tool options persist, starts from the preset's
pink stop at 50 % again. A stop is dragged on the ramp's stop bar (GradientEditorView.mouseDown
and mouseDragged: a press within 9 pt of a marker, the bar the bottom 20 pt of the view); the
ramp is `gradient-stops-ramp` in every dialog that shares GradientStopsPane (DV-23), and the
pink stop's marker sits at x = (8 + 360 p) / 376 of its width and y 0.861 from its top. Apply
stores the stops in the tool's options (no undo step). A drag on the canvas then paints the ramp
on the photo layer as one "Gradient" step (EditorViewController.gradientLayer, the stops path,
`gradientedStops`): position 0 where the drag starts, 1 where it ends, and the last stop past
it, here clear, so everything below the drag's end keeps its pixels.

Edit > Fill… (EditorViewController+FillStroke, FillSheetController, 420 x 331 pt) fills the
selection with its Contents (`fill-contents`: Foreground Color, Background Color, Color…, Black,
50% Gray, White, Pattern; Pattern shows a Pattern row of the four built-ins and the library),
Mode and Opacity, one undo step. The frame is a Rectangle Select drag 40 px inside the edges,
then Select > Invert Selection (⇧⌘I), then White. Choosing Pattern first shows its row for a
moment, which is all the line says of it.

Layer > New Fill Layer > Gradient… (EditorViewController+FillLayers.newGradientFillLayer,
FillLayerSheetController, titled New Gradient Fill Layer) opens on Foreground -> Background,
Linear, 90°, Scale 100 %; the canvas previews it as each row changes (e766b201), as it does Edit > Fill's. With a
selection, Apply adds the layer above the active one and a mask from the selection, one undo step
(commitNewFillLayer), named Gradient Fill. Its rows: the stop editor (Preset `gradient-preset`
again), Style (`fill-layer-style`), Angle, Scale (`fill-layer-scale`), Smoothness, Reverse, Align
with Layer; about 420 x 626 pt, inside the 720 pt content. A radial fill's radius is the canvas's half extent along Angle (half the
height at 90°), so Scale 150 % reaches 742 px from the centre, the side edges at 94 % of the ramp
and only the corners at its full 80 %.

The photo is misty-hills.jpg (Andrew Ridley on Unsplash), 1400 x 990: an overcast white-grey sky
over the top half, the far plain's horizon at about y 490 on the left, green hills rising on the
right to y 240 at x 1100, a road at the bottom left. Checked over MCP in a background instance of
a renamed copy of the Release app, 2026-12-06 (save_gradient, gradient with the stops from
(700, 8) to (700, 560), select_rect, modify_selection invert, fill_selection, add_fill_layer
radial with {"name": "Vignette"} at scale 1.5, add_layer_mask from_selection, render): Dusk in
Normal turns the sky navy at the top and pink over the hilltops, with the plain and the valley
below y 560 untouched; the pink stop at 62 % puts the glow lower, nearer the hills, than at 50 %.
Multiply was darker and Soft Light, Overlay and Color too faint or too pink, so the tool stays
in Normal. The frame is 40 px of white; the masked vignette darkens the photo's corners and
leaves the frame white. Each step took 0.01-0.1 s over MCP (the gradient 0.05 s, the fill layer
0.09 s), so every result shows on the next frame.

Layout: the default 1280 x 720 pt content, the photo fitted; every beat keeps the whole photo
("zoom": False): the sky, the frame and the vignette are the whole picture. The three sheets
(stops about 464 pt, Fill 331 pt and one row more while Pattern shows, Gradient Fill about
657 pt) are under the 720 pt content.

The take logged the sheets at 420 x 474 (stops), 343 and 377 (Fill, with the Pattern row) and
660 pt (Gradient Fill, 14 pt from the content's top and 46 from its foot), so beat 4's captions
sit beside it, over the Layers panel.

Takes (2026-12-07): take 1 stopped at a cue's case ("drag down" in "Drag down the sky"); take 2
ran, but the caption bar covered the Gradient Fill dialog's Cancel and Apply, and its History
named the new layer's step Add Layer Mask (fixed: `addLayerMaskFromSelection(actionName:)`);
take 3's ⌘D chip covered the frame's corner in the last still; take 4 is the cut, 49.9 s at
−14.0 LUFS, peaks −2.0 dBTP, no limiting, History Initial State → Gradient → Selection →
Invert Selection → Fill → Invert Selection → New Gradient Fill Layer → Deselect.
"""

STOP_FROM = 0.5    # the Dusk preset's pink stop
STOP_TO = 0.62     # where the drag leaves it: the glow nearer the hills
MARGIN = 40        # px: the white frame's width
SCALE = "150"      # %: the vignette's Scale
# Beat 4's captions over the Layers panel (x 1465-1920 of the 1920 frame), below its rows.
SIDE_CAPTION = {"x": 690, "y": 250, "width": 420}
DUSK = [
    {"position": 0, "color": "#27306B", "opacity": 0.9},
    {"position": STOP_FROM, "color": "#D2697A", "opacity": 0.6},
    {"position": 1, "color": "#F6B26B", "opacity": 0},
]
VIGNETTE = [
    {"position": 0, "color": "#000000", "opacity": 0},
    {"position": 0.5, "color": "#000000", "opacity": 0},
    {"position": 1, "color": "#000000", "opacity": 0.8},
]


def stop(position):
    """A point on the stop bar of the stops sheet's ramp (GradientEditorView, 376 x 72 pt): the
    marker of a stop at `position` is 8 + 360 p pt from the left, and the bar is the bottom
    20 pt, so its middle is 62 pt down."""
    return {"id": "gradient-stops-ramp", "at": [round((8 + 360 * position) / 376, 4), 0.861]}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (misty-hills.jpg is 1400 x 990)."""
    def at(x, y):
        return [round(x * width / 1400), round(y * height / 990)]

    sky_top = at(700, 14)       # the drag starts at the top of the sky
    sky_end = at(700, 560)      # and ends just below the far horizon
    hills = at(1080, 760)       # where the pointer rests off the sky
    corner = at(MARGIN, MARGIN)
    opposite = at(1400 - MARGIN, 990 - MARGIN)

    return [
        {
            "name": "Gradient stops",
            "zoom": False,  # the rail, the options bar, then a sheet: keep the whole window
            "say": "Pick the Gradient tool, and click Edit for its stops. Choose Dusk, a "
                   "gradient saved earlier, and drag its pink stop.",
            "steps": [
                {"cue": "Gradient tool", "lead": 0.3},
                {"action": "click", "target": {"tool": "gradient"}, "glide": 0.9,
                 "settle": 0.3, "chip": {"label": "TOOL", "text": "Gradient"}},
                {"cue": "click Edit", "lead": 0.3},
                {"action": "click", "target": {"id": "gradient.stops"}, "glide": 0.8,
                 "settle": 0.2},
                {"action": "wait", "until": {"id": "gradient-preset"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.3},
                {"cue": "Choose Dusk", "lead": 0.3},
                {"action": "choose", "target": {"id": "gradient-preset"}, "item": "Dusk",
                 "glide": 0.7, "settle": 0.4, "chip": {"label": "PRESET", "text": "Dusk"}},
                {"cue": "drag its pink stop", "lead": 0.3},
                # Hold the moved stop (62 % in Position) 2 s before Apply closes the sheet.
                {"action": "drag", "from": stop(STOP_FROM), "to": stop(STOP_TO),
                 "seconds": 0.9, "settle": 1.4},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.7,
                 "settle": 0.5},
            ],
            # Past the sheet's closing: at 0.4 the late still caught it half faded (take 3).
            "tail": 1.2,
        },
        {
            "name": "Drag the sky",
            "zoom": False,  # the whole sky is the result
            "say": "Drag down the sky. The ramp fades out where the drag ends.",
            "steps": [
                {"action": "move", "target": {"canvas": sky_top}, "glide": 0.9, "settle": 0.2},
                {"cue": "Drag down", "lead": 0.2},
                {"action": "drag", "from": {"canvas": sky_top}, "to": {"canvas": sky_end},
                 "seconds": 1.4, "settle": 0.3},
                # Off the sky, so the arrow covers none of the ramp.
                {"cue": "where the drag ends", "lead": 0.3},
                {"action": "move", "target": {"canvas": hills}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 2.0,  # hold the dusk sky
        },
        {
            "name": "Fill a frame",
            "zoom": False,  # the frame runs round the whole photo
            "say": "For a frame, drag a selection and invert it. Edit, Fill takes a colour or a "
                   "pattern. Here, White.",
            "steps": [
                {"action": "click", "target": {"tool": "select"}, "glide": 0.8, "settle": 0.2,
                 "chip": {"label": "TOOL", "text": "Rectangle Select"}},
                {"action": "move", "target": {"canvas": corner}, "glide": 0.8, "settle": 0.1},
                {"cue": "drag a selection", "lead": 0.2},
                {"action": "drag", "from": {"canvas": corner}, "to": {"canvas": opposite},
                 "seconds": 1.1, "settle": 0.3},
                {"cue": "invert it", "lead": 0.3},
                {"action": "menu", "path": ["Select", "Invert Selection"], "settle": 0.4,
                 "chip": {"text": "Select ▸ Invert Selection  ·  ⇧⌘I"}},
                {"cue": "Edit, Fill", "lead": 0.3},
                {"action": "menu", "path": ["Edit", "Fill…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "fill-contents"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.2},
                # Pattern shows its row of tiles for a moment: the line's "or a pattern".
                {"cue": "or a pattern", "lead": 0.3},
                {"action": "choose", "target": {"id": "fill-contents"}, "item": "Pattern",
                 "glide": 0.7, "settle": 0.3},
                {"cue": "Here, White", "lead": 0.2},
                {"action": "choose", "target": {"id": "fill-contents"}, "item": "White",
                 "glide": 0.3, "settle": 0.4},
                # The sheet closes on the white frame, its ants running round it; the arrow
                # rests where Apply was, over the middle of the photo, clear of the frame.
                {"action": "click", "target": {"id": "fill-apply"}, "glide": 0.6, "settle": 1.0},
            ],
            "tail": 2.0,
        },
        {
            "name": "A gradient fill layer",
            "zoom": False,  # the dialog, then the whole photo
            # The 626 pt dialog (660 when take 2 ran) reaches to near the content's foot, so the caption bar
            # covered Cancel and Apply (take 2): the line goes over the Layers panel's empty
            # lower half instead, clear of the photo and of the new layer's row.
            "caption": SIDE_CAPTION,
            "say": "Invert it again, and add a gradient fill layer: Vignette, another saved "
                   "gradient, Radial, at 150 percent. The selection becomes its mask.",
            "steps": [
                # "Invert it again" opens the line, so the menu needs no cue.
                {"action": "menu", "path": ["Select", "Invert Selection"], "settle": 0.4,
                 "chip": {"text": "Select ▸ Invert Selection  ·  ⇧⌘I"}},
                {"cue": "gradient fill layer", "lead": 0.5},
                {"action": "menu", "path": ["Layer", "New Fill Layer", "Gradient…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"id": "fill-layer-style"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.2},
                {"cue": "Vignette", "lead": 0.3},
                {"action": "choose", "target": {"id": "gradient-preset"}, "item": "Vignette",
                 "glide": 0.7, "settle": 0.2, "chip": {"label": "PRESET", "text": "Vignette"}},
                {"action": "choose", "target": {"id": "fill-layer-style"}, "item": "Radial",
                 "glide": 0.5, "settle": 0.2},
                # A click leaves the caret after "100": select it, type, and Tab out (never
                # Return in a sheet: it presses Apply).
                {"action": "click", "target": {"id": "fill-layer-scale"}, "glide": 0.4,
                 "settle": 0.1},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": SCALE, "rate": 8, "settle": 0.2},
                {"action": "key", "keys": "tab", "settle": 0.3},
                # The canvas already previews the vignette behind the dialog; Apply keeps it.
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.6, "settle": 0.4},
                {"cue": "its mask", "lead": 0.3},
                {"action": "move", "target": {"mask": "Gradient Fill"}, "glide": 0.8,
                 "settle": 0.3},
                # Its chip over the Layers panel's empty half: at the default top left it
                # still covered the frame's corner in the last still (take 3).
                {"action": "key", "keys": "cmd+d", "settle": 0.3,
                 "chip": {"text": "⌘D  ·  Deselect", "x": 1490, "y": 600}},
                # The steps outlast the line: hold the framed, vignetted photo before the outro.
                {"action": "wait", "seconds": 2.2},
            ],
        },
    ]


STORY = {
    "slug": "gradients-fill",
    "format": "short",
    # The Gradient Fill dialog, the Gradient tool's stops sheet, Edit > Fill….
    "pages": ["gradient-fill-dialog", "gradient-stops", "fill-command"],
    "photo": "misty-hills.jpg",
    "captions": True,
    "setup": [
        # The stop editor's Preset menu lists only the user's library: the take's own,
        # private DR_GRADIENTS_DIR. `replace`, since every attempt sets up again.
        {"tool": "save_gradient", "args": {"name": "Dusk", "stops": DUSK, "replace": True}},
        {"tool": "save_gradient",
         "args": {"name": "Vignette", "stops": VIGNETTE, "replace": True}},
    ],
    "title": {
        "kicker": "PAINT AND FILL",
        "title": "Gradients and Fill",
        "subtitle": "Drag a ramp, fill a selection, keep a gradient on its own layer.",
    },
    "intro": "Three ways to lay down colour in Doctored.",
    "explain": [],  # each result is on the photo
    "beats": beats,
    "outro": {"say": "That's gradients and fills, in Doctored."},
    "youtube": {
        "title": "Gradients, Fill and gradient fill layers in Doctored",
        "description": "A quick tip: the Gradient tool's Edit… button sets its stops (here "
                       "Dusk, a saved gradient, with its pink stop dragged along the ramp), and a "
                       "drag down the sky paints the ramp, fading out where the drag ends. Edit "
                       "> Fill fills a selection with a colour or a pattern: a white frame "
                       "round the photo. Layer > New Fill Layer > Gradient keeps Vignette, "
                       "another saved gradient, on its own layer, masked by the selection."
                       "\n\nPhoto: Andrew Ridley on Unsplash.",
        "tags": ["Doctored", "photo editing", "gradient tool", "gradient", "fill",
                 "fill layer", "vignette", "macOS"],
    },
}
