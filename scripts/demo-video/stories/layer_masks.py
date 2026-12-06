"""Layer masks, as a colour splash: the fourth feature video (issue #90).

The explainer draws the three ideas (graphics/dr-splash.js); the app beats then do them in
Doctored through the demo driver. Layer > New Adjustment Layer > Grayscale
(EditorViewController.newAdjustmentLayerGrayscale) needs no dialog: it adds the layer at once,
with a reveal-all mask, and selects it. With an adjustment layer active the paint target is its
mask (EditorViewController.syncPaintTarget), so strokes paint the mask, never pixels. A stroke on
a mask is coverage, not colour (ImageCanvasView.beginStroke): the Eraser paints black, which
hides the adjustment, and the Brush paints white, which shows it, whatever the colour well
holds. So the Eraser brings the van's colour back, and the Brush paints the grey back over a
spill. Take 1 painted with the Brush and black in front, and nothing changed.

Each tool's size is typed into the options bar's Size field (`paint.size`, after Select All:
a click leaves the caret after the old value): an absolute value, so a retake in the same launch
starts from the same brushes (`]` would grow whatever size the last attempt left). E and B pick
the Eraser and the Brush, which share one rail slot. The strokes are designed on blue-van.jpg,
2000 x 1125: the van's blue body spans about x 310-1650, y 365-790, its front edge at x 305-315
below y 530. The middle stroke runs on past the front on purpose, into the green leaves, for
the fix to paint back.
"""

SIZE = 1000
BIG = 180    # px: the Eraser's size for the splash
SMALL = 100  # px: the Brush's size for the fix


def card(stage, title, footer=""):
    """A dr-splash overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-splash", "props": props}


def set_size(px):
    """Click the options bar's Size field, select its text, type `px` and commit with Return
    (in the options bar, never in a sheet: DV-15), which hands the keys back to the canvas."""
    return [
        {"action": "click", "target": {"id": "paint.size"}, "settle": 0.2},
        {"action": "key", "keys": "cmd+a", "settle": 0.2},
        {"action": "type", "text": str(px), "rate": 6, "settle": 0.2},
        {"action": "key", "keys": "return", "settle": 0.3},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (blue-van.jpg is 2000 x 1125); the
    strokes are designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 2000), round(y * height / 1125)]

    middle = at(980, 560)
    # Three passes over the blue body with the 180 px Eraser, left, right, left.
    upper = [at(490, 458), at(800, 452), at(1100, 456), at(1400, 452), at(1545, 455)]
    centre = [at(1560, 600), at(1250, 604), at(900, 598), at(560, 603), at(300, 600)]
    lower = [at(400, 722), at(700, 718), at(1000, 721), at(1300, 717), at(1560, 720)]
    # The middle pass ends past the front, over the green leaves at x 210-305: the 100 px
    # Brush paints them back (checked over MCP in a background instance, 2026-12-05; take 2's
    # 92 px left one leaf green at the van's edge).
    fix = [at(262, 505), at(262, 590), at(262, 675)]
    return [
        {
            "name": "A blue van",
            "say": "Here is a blue van, parked against dark leaves.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"action": "move", "target": {"canvas": middle}, "glide": 1.4, "settle": 0.4},
            ],
        },
        {
            "name": "Add a Grayscale layer",
            "say": "Choose Layer, New Adjustment Layer, Grayscale. The photo turns black and "
                   "white, and the new layer comes with a white mask.",
            "steps": [
                {"cue": "Grayscale."},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Grayscale"],
                 "settle": 0.6},
                {"cue": "a white mask", "lead": 0.5},
                {"action": "move", "target": {"mask": "Grayscale"}, "glide": 1.1, "settle": 0.4},
            ],
        },
        {
            "name": "The Eraser paints black",
            "say": "On a mask, the Eraser paints black. Press E for the Eraser, and set its size "
                   "to 180 pixels.",
            "steps": [
                {"cue": "Press E", "lead": 0.3},
                {"action": "key", "keys": "e", "settle": 0.3,
                 "chip": {"text": "E  ·  Eraser: paints a mask black"}},
                {"cue": "set its size", "lead": 0.3},
                *set_size(BIG),
                {"action": "move", "target": {"canvas": middle}, "glide": 1.0, "settle": 0.3},
            ],
        },
        {
            "name": "Paint the colour back",
            "zoom": False,  # keep the whole van in the picture
            "say": "Now paint over the van. Where the mask turns black, the grey is hidden, "
                   "and the colour comes back.",
            "steps": [
                {"cue": "paint over the van", "lead": 0.6},
                {"action": "stroke", "points": upper, "seconds": 1.4, "settle": 0.15},
                {"action": "stroke", "points": centre, "seconds": 1.5, "settle": 0.15},
                {"action": "stroke", "points": lower, "seconds": 1.4, "settle": 0.6},
            ],
        },
        {
            "name": "The Brush paints white",
            "say": "That went past the front. Press B for the Brush, which paints white, and "
                   "set it to 100 pixels.",
            "steps": [
                {"cue": "Press B", "lead": 0.3},
                {"action": "key", "keys": "b", "settle": 0.3,
                 "chip": {"text": "B  ·  Brush: paints a mask white"}},
                {"cue": "set it to", "lead": 0.3},
                *set_size(SMALL),
                {"action": "move", "target": {"canvas": fix[0]}, "glide": 1.0, "settle": 0.3},
            ],
        },
        {
            "name": "Paint the grey back",
            "zoom": False,  # the focus below holds the front of the van instead
            # Zoomed on the fix: at the window's fit the spilled leaves are a small patch.
            "focus": {"scale": 2.0, "beats": 1},
            # The stroke waits for "the spill", so the zoom has settled on the green leaves.
            "say": "Now paint over the spill, and the grey comes back.",
            "steps": [
                {"cue": "the spill", "lead": 0.1},
                {"action": "stroke", "points": fix, "seconds": 1.3, "settle": 0.8},
            ],
            "tail": 1.2,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole van in the picture
            "say": "The mask's thumbnail shows where you painted. Hide the layer to compare. "
                   "This is before. And this is after.",
            "steps": [
                {"cue": "thumbnail", "lead": 0.4},
                {"action": "move", "target": {"mask": "Grayscale"}, "glide": 1.2, "settle": 0.2},
                {"cue": "Hide the layer", "lead": 0.3},
                {"action": "move", "target": {"eye": "Grayscale"}, "glide": 0.6},
                {"cue": "This is before", "lead": 0.3},
                {"action": "click", "target": {"eye": "Grayscale"}, "settle": 0},
                {"cue": "And this is after", "lead": 0.3},
                {"action": "click", "target": {"eye": "Grayscale"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.2,
        },
        {
            "name": "A softer splash",
            "zoom": False,  # keep the whole van in the picture
            "say": "For a softer look, lower the layer's opacity, and a little colour comes "
                   "back everywhere.",
            "steps": [
                {"cue": "lower the layer", "lead": 0.4},
                {"action": "slide", "target": {"slider": "OPACITY"}, "value": 0.6,
                 "seconds": 1.4, "settle": 0.8},
            ],
            "tail": 1.0,
        },
    ]


STORY = {
    "slug": "layer-masks",
    "format": "long",
    "pages": ["mask-properties", "mask-edit-overlay"],  # the public-docs/screens pages
    "photo": "blue-van.jpg",
    "captions": True,
    "title": {
        "kicker": "LAYERS",
        "title": "Layer Masks",
        "subtitle": "Paint where a layer shows. The photo stays untouched.",
    },
    "intro": "A layer mask decides where a layer shows. Here is how masks work, and how to "
             "paint one for a colour splash.",
    "explain": [
        {
            "name": "What a mask is",
            "say": "A layer mask is a picture in shades of grey, beside a layer. Where it's "
                   "white, the layer shows. Grey shows it partly, and black hides it.",
            "overlays": [card("mask", "A LAYER AND ITS MASK",
                              "WHITE SHOWS  ·  GREY SHOWS PART  ·  BLACK HIDES")],
        },
        {
            "name": "An adjustment layer has one",
            "say": "A Grayscale adjustment layer turns the whole picture black and white. It "
                   "comes with a mask of its own, all white, so its change shows everywhere.",
            "overlays": [card("adjust", "AN ADJUSTMENT LAYER", "A GRAYSCALE LAYER ABOVE THE PHOTO")],
        },
        {
            "name": "Paint the mask",
            "say": "On that mask, the Eraser paints black, so the grey is hidden and the colour "
                   "comes back. The Brush paints white to bring the grey back. The photo never "
                   "changes.",
            "overlays": [card("paint", "PAINT ITS MASK", "THE PHOTO IS NEVER CHANGED")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's layer masks, in Doctored."},
    "youtube": {
        "title": "Layer masks and a colour splash in Doctored",
        "description": "What a layer mask is, and how to paint one: a Grayscale adjustment "
                       "layer turns a photo black and white, and on its mask the Eraser paints "
                       "black, which brings the colour back, while the Brush paints white, "
                       "which brings the grey back. The photo itself is never changed. The "
                       "layer's eye shows before and after, and its opacity softens the "
                       "splash.\n\nPhoto: Kyle Szegedi on Unsplash.",
        "tags": ["Doctored", "photo editing", "layer masks", "colour splash",
                 "adjustment layers", "macOS"],
    },
}
