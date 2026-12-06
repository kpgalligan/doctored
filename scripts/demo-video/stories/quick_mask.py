"""Quick Mask: a selection painted with the Brush, tidied with the Eraser, turned back into
marching ants and used for a Hue/Saturation layer. A short quick tip (issue #90).

The explainer draws the mode on a drawn van (graphics/dr-quickmask.js: the red tint, the Brush
clearing it over the body and past the front, the Eraser putting it back there, then the ants);
the app beats then do it in Doctored through the demo driver.

Select > Quick Mask Mode (EditorViewController.toggleQuickMask; the item has no key equivalent,
and the bare Q toggles it from the canvas's keyDown, ImageCanvasView) turns the selection into
a coverage buffer under a red tint, NSColor.systemRed at half opacity wherever the coverage is 0
(drawQuickMaskOverlay); with nothing selected the buffer is all zeros, so the whole photo is red.
The status bar reads Quick Mask. In the mode only the Brush, Pencil and Eraser stroke (and the
Gradient, Zoom and Hand work; every other tool beeps, ImageCanvasView.mouseDown), and a stroke is
coverage, not colour (beginStroke): the Brush adds (the red clears), the Eraser removes (the red
comes back), whatever the colour well holds. Each stroke is a transient selection step ("Quick
Mask Stroke"), undoable and never dirtying the file. Q again rasterizes nothing: the buffer
becomes the selection and the ants run round it. Layer > New Adjustment Layer > Hue/Saturation...
opens HueSaturationSheet in its create mode, and Apply adds the layer with the selection as its
mask (EditorViewController.newAdjustmentLayer, "marquee left up").

Each tool's size is typed into the options bar's Size field (`paint.size`, after cmd-A, then
Return, which commits there and hands the keys back to the canvas, DV-17): the Brush and the
Eraser keep their own sizes, and a retake in the same launch keeps the last attempt's.

The photo is blue-van.jpg (Kyle Szegedi on Unsplash, picsum 655), 2000 x 1125: the turquoise
body spans about x 310-1650, y 362-800 under a white roof (y 200-362), with dark windows at
y 385-510, black wheels at x 500-700 and 1270-1490 (y 720-900) and dark leaves at both ends. The
windscreen pillar's dark glass runs from about (435, 375) down to (350, 515), with the turquoise
pillar some 20 px inside it; the wing's top corner is near (320, 530), and the front stays near
x 310 below that. The back curves from (1605, 380) out to x 1650 by y 550. The red tint suits
it: turquoise under red turns a dull purple-grey, so each pass of the Brush shows.
- The three Brush passes cover the body from the roof's edge down to the tyres' feet. The first
  runs up the pillar parallel to it, so the brush's edge falls inside the dark glass rather than
  on the leaves; the middle pass runs on past the front to x 130, into the leaves. The Eraser,
  from beside the wing's top corner and then down x 205 (105-305), clears that spill and leaves
  the front edge alone.
- Hue 180 turns the van orange-red, its faded patches beige, while the white roof and the dark
  windows stay as they were (a hue turn leaves greys alone). The tyres are a cool dark grey that
  the turn warms, so the lower pass takes them whole, down into the shadow under the van: take 2
  ended it at y 806, and its edge ran across both tyres as a visible seam.
- Take 1 (2026-12-06) ran the first design, whose passes started at (460, 450) and ran down the
  back at x 1580: the brush's round end reached past the slanted pillar, and the leaves there
  turned purple, the front apron stayed turquoise, and a few leaves past the back turned blue.
  The strokes now come from a simulation of the round brush (each stroke a round-capped
  polyline 200 px wide, the Eraser's drawn back in black, the result put through a 180-degree
  hue turn), which reproduced all three faults of take 1 before the fix.
- set_quick_mask, each stroke and the exit took 0.01-0.1 s over MCP, and the new layer 0.05 s.

Layout: the take records 1600 x 900 pt of content (`content`), as Hue/Saturation and Black &
White do: the sheet (420 x 331 pt on Master) is centred in the window, and at that size the
van's front and back show either side of it while Hue moves.
"""

SIZE = 1000
BRUSH = 200   # px: the Brush's size, for the three passes
ERASER = 200  # px: the Eraser's size, for the spill at the front
HUE = 180     # degrees: turquoise to orange-red; the Hue slider's right end, 90 pt of travel


def card(title, footer, words):
    """A dr-quickmask overlay, centred across the 1920 x 1080 frame and in the 880 px above where
    a two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. The red, the
    Brush, the Eraser and the ants come in as the narration speaks `words` (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": "paint", "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-quickmask", "props": props, "mark_words": words}


def set_size(px):
    """Click the options bar's Size field, select its text, type `px` and commit with Return
    (in the options bar, never in a sheet: DV-15), which hands the keys back to the canvas."""
    return [
        {"action": "click", "target": {"id": "paint.size"}, "settle": 0.2},
        {"action": "key", "keys": "cmd+a", "settle": 0.2},
        {"action": "type", "text": str(px), "rate": 8, "settle": 0.2},
        {"action": "key", "keys": "return", "settle": 0.3},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (blue-van.jpg is 2000 x 1125); the
    strokes are designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 2000), round(y * height / 1125)]

    middle = at(980, 560)
    # Up the windscreen pillar, along under the roof, then down the back. The first leg runs
    # parallel to the pillar, 100 px in from a line inside its dark glass, so the brush's edge
    # stays off the leaves there; the back legs keep 100 px in from the back's curve.
    upper = [at(459, 546), at(528, 415), at(1000, 450), at(1530, 431), at(1552, 521),
             at(1560, 690)]
    # Middle pass, right to left, on past the front into the leaves: the spill the Eraser fixes.
    centre = [at(1560, 690), at(1500, 610), at(900, 605), at(400, 600), at(230, 600)]
    # Down the front to the apron, then the lower pass over the tyres, short of both bumpers.
    lower = [at(400, 600), at(400, 720), at(520, 800), at(1000, 800), at(1480, 800),
             at(1560, 708)]
    # The Eraser over the spill: from beside the wing's top corner, then 200 px down x 205,
    # which clears x 105-305, short of the front at 310.
    fix = [at(271, 445), at(225, 470), at(205, 545), at(205, 735)]
    return [
        {
            "name": "Quick Mask Mode",
            "say": "Choose Select, Quick Mask Mode, or press Q. Nothing's selected, so it's all "
                   "red. Press B, and set the Brush to 200 pixels.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": middle}, "glide": 1.0, "settle": 0.2},
                {"cue": "Quick Mask Mode", "lead": 0.3},
                {"action": "menu", "path": ["Select", "Quick Mask Mode"], "settle": 0.3},
                {"cue": "all red", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(1500, 260)}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "Press B", "lead": 0.3},
                {"action": "key", "keys": "b", "settle": 0.3,
                 "chip": {"text": "B  ·  Brush: clears the red"}},
                {"cue": "set the Brush", "lead": 0.3},
                *set_size(BRUSH),
                {"action": "move", "target": {"canvas": upper[0]}, "glide": 1.0, "settle": 0.3},
            ],
        },
        {
            "name": "Paint the van",
            "zoom": False,  # keep the whole van in the picture
            "say": "Paint over the van. Where the Brush goes, the red clears, and that part is "
                   "selected.",
            "steps": [
                {"cue": "Paint over", "lead": 0.4},
                {"action": "stroke", "points": upper, "seconds": 1.3, "settle": 0.15},
                {"action": "stroke", "points": centre, "seconds": 1.3, "settle": 0.15},
                {"action": "stroke", "points": lower, "seconds": 1.4, "settle": 0.6},
            ],
            # The clear van holds through this and the next line's first words, to "Press E".
            "tail": 0.6,
        },
        {
            "name": "The Eraser",
            "zoom": False,  # the focus below holds the front of the van instead
            # Zoomed on the fix: at the window's fit the spill over the leaves is a small patch.
            "focus": {"scale": 1.8, "beats": 1},
            "say": "That went past the front. Press E for the Eraser, and paint the red back.",
            "steps": [
                {"cue": "Press E", "lead": 0.3},
                {"action": "key", "keys": "e", "settle": 0.3,
                 "chip": {"text": "E  ·  Eraser: puts the red back"}},
                *set_size(ERASER),
                {"action": "move", "target": {"canvas": fix[0]}, "glide": 1.0, "settle": 0.2},
                {"cue": "paint the red back", "lead": 0.2},
                {"action": "stroke", "points": fix, "seconds": 1.2, "settle": 0.8},
            ],
            "tail": 0.8,
        },
        {
            "name": "A selection",
            "zoom": False,  # the sheet opens over the window
            # The ants hold from "selected" to the menu, about 2 s; the sheet is up for the
            # rest of the line, and Hue moves on its words.
            "say": "Press Q again, and the van is selected. Now a Hue/Saturation layer turns "
                   "only the van orange.",
            "steps": [
                {"cue": "Press Q again", "lead": 0.2},
                {"action": "key", "keys": "q", "settle": 0.2,
                 "chip": {"text": "Q  ·  Quick Mask off: marching ants"}},
                {"action": "wait", "until": "selection", "timeout": 10, "expect": 0.1,
                 "settle": 0.2},
                {"action": "move", "target": {"canvas": middle}, "glide": 0.9, "settle": 0.3},
                {"cue": "Hue/Saturation layer", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Hue/Saturation…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"slider": "Hue:"}, "timeout": 10, "expect": 1,
                 "settle": 0.3},
                {"cue": "turns only", "lead": 0.4},
                {"action": "slide", "target": {"slider": "Hue:"}, "value": HUE, "seconds": 1.0,
                 "settle": 0.3},
                # Off the knob to the van's back, right of the sheet, as its preview lands.
                {"action": "move", "target": {"canvas": at(1580, 560)}, "glide": 0.9,
                 "settle": 0.6},
                # The sheet closes, and the orange van shows with its ants for about a second.
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.9, "settle": 1.0},
                # Deselect, so the ants no longer run round the orange van.
                {"action": "key", "keys": "cmd+d", "settle": 0.3,
                 "chip": {"text": "⌘D  ·  Deselect"}},
                # The steps outlast the line, so the beat ends with its last step: this holds
                # the orange van about 2.4 s before the outro card starts to cross it (take 1
                # ended 0.4 s after ⌘D, and its late still caught the sheet closing).
                {"action": "wait", "seconds": 2.6},
            ],
        },
    ]


STORY = {
    "slug": "quick-mask",
    "format": "short",
    "pages": ["quick-mask"],  # the public-docs/screens pages it belongs on
    "photo": "blue-van.jpg",
    "captions": True,
    # The Hue/Saturation sheet (420 x 331 pt) is centred in the window: at 1600 x 900 the van's
    # front and back show either side of it.
    "content": [1600, 900],
    "title": {
        "kicker": "SELECTIONS",
        "title": "Quick Mask",
        "subtitle": "Paint a selection with the Brush.",
    },
    "intro": "Here's how to paint a selection with Quick Mask.",
    "explain": [
        {
            "name": "Red is not selected",
            "say": "Red covers what isn't selected. The Brush clears it, the Eraser puts it "
                   "back, and Q makes a selection.",
            "overlays": [card("QUICK MASK", "SELECT  ▸  QUICK MASK MODE  ·  Q",
                              ["Red covers", "The Brush", "the Eraser", "and Q"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Quick Mask, in Doctored."},
    "youtube": {
        "title": "Paint a selection with Quick Mask in Doctored",
        "description": "A quick tip: Select > Quick Mask Mode, or Q, shows the selection as a "
                       "red tint over everything that isn't selected. Paint with the Brush to "
                       "clear the red and add to the selection, paint with the Eraser to put it "
                       "back, and press Q again for marching ants. Here a Hue/Saturation layer "
                       "then turns only the van orange.\n\nPhoto: Kyle Szegedi on Unsplash.",
        "tags": ["Doctored", "photo editing", "quick mask", "selections",
                 "Hue/Saturation", "macOS"],
    },
}
