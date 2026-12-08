"""Hue/Saturation on one range of colours: a red umbrella turned blue while the green lights
behind it stay green. A short quick tip (issue #90).

The explainer draws the colour wheel's six ranges (graphics/dr-huesat.js); the app beats then
do it in Doctored through the demo driver. Layer > New Adjustment Layer > Hue/Saturation...
(EditorViewController.newAdjustmentLayerOp) opens the sheet (HueSaturationSheet, "New
Hue/Saturation layer") over the window; it previews the whole stack as each control moves and
adds the layer on Apply, named Hue/Saturation, with a reveal-all mask. The Range pop-up
(`hue-saturation-range`) picks Master or one of six bands; with a band picked, the Hue,
Saturation and Lightness sliders write that band only, and the band's Center, Inner and Falloff
rows below Colorize, greyed on Master, are enabled (factory: the band's centre, 15 degrees flat
each side, a 30 degree ramp); the hue strip under Range shows the band on the spectrum. The Hue
slider spans -180...180 degrees on a 180 pt slider, so -135 is about 60 pt of knob travel, far
past the driver's 10 pt nudge.

The photo is red-umbrella.jpg (Gabriel Santiago on Unsplash, picsum 797), 5000 x 3333: a red
umbrella at night, green bokeh in trees behind it, a few red and orange lights. Checked over MCP
in a background instance of the Release app, 2026-12-06: a Reds band at -120 turns the umbrella
violet-blue, -150 steel blue, -180 cyan; -135 is a clear blue against the photo's teal grade.
The green lights and the umbrella's dark lower panels (neutral teal-grey, about RGB 46, 56, 64,
though they read as dark red beside the lit top) do not move; the red traffic lights at the
left turn blue with it. An
edit_adjustment_layer on this photo takes 0.65 s, so the sheet's preview steps rather than
glides during the drag, and the slide ends with a hold.

The sheet's view is 420 x 435 pt on Master and with a band picked alike (the jobs probe's
"hue saturation layout"), so it neither grows nor moves when Reds is chosen, and the pop-up
stays under the pointer after the `choose`. macOS 26 centres it in the window. Centred, it
covers the right part of the umbrella's lit top whatever the window size, and the canvas's clip
view keeps a fitted photo centred, so no `view` can slide the umbrella clear. The take records
1600 x 900 pt of content (`content`), where the sheet covers the least of it; the umbrella's
left half shows the change while the sheet is up, and Apply shows all of it.

The sheet's preview follows the drag at reduced size (`PreviewRenderer`'s maximum wait shows a
reduced render while the knob moves), and the full-resolution render, about 1.2 s on this
photo, lands after the knob rests 60 ms (its debounce). The slide is therefore short (1.2 s)
and starts early, so the full-resolution blue lands on "turns blue".
"""

HUE = -135  # degrees, on the Reds band
SIZE = 760


def card(stage, title, footer=""):
    """A dr-huesat overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE, "hue": HUE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-huesat", "props": props}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (red-umbrella.jpg is 5000 x 3333)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    return [
        {
            "name": "A red umbrella",
            "zoom": False,  # keep the whole street in the picture
            "say": "Here is a red umbrella, with green lights behind it.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                # The umbrella's lit top, then the green lights in the trees above it.
                {"action": "move", "target": {"canvas": at(0.40, 0.55)}, "glide": 1.4,
                 "settle": 0.3},
                {"cue": "green lights", "lead": 0.4},
                {"action": "move", "target": {"canvas": at(0.36, 0.17)}, "glide": 1.0,
                 "settle": 0.4},
            ],
        },
        {
            "name": "A Hue/Saturation layer",
            "zoom": False,  # the sheet opens over the window
            "say": "Choose Layer, New Adjustment Layer, Hue/Saturation.",
            "steps": [
                {"cue": "Hue/Saturation.", "lead": 0.4},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Hue/Saturation…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"slider": "Hue:"}, "timeout": 10, "expect": 1,
                 "settle": 0.4},
            ],
            "tail": 0.6,
        },
        {
            "name": "Pick the reds",
            "zoom": False,
            "say": "Set Range to Reds, so only the reds will change.",
            "steps": [
                {"cue": "Set Range", "lead": 0.4},
                {"action": "choose", "target": {"id": "hue-saturation-range"}, "item": "Reds",
                 "settle": 0.5},
                # The sheet holds still (the band's rows are enabled, not added), so this
                # only rests the pointer right of the pop-up's title.
                {"action": "move", "target": {"id": "hue-saturation-range", "at": [0.88, 0.6]},
                 "glide": 0.4, "settle": 0.3},
            ],
            "tail": 0.8,
        },
        {
            "name": "Turn the hue",
            "zoom": False,
            "say": "Now drag Hue to the left. The umbrella turns blue, and the green lights stay "
                   "green.",
            "steps": [
                {"cue": "drag Hue", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Hue:"}, "value": HUE, "seconds": 1.2,
                 "settle": 0.4},
                # Off the knob to the green lights in the left-hand tree, clear of the sheet.
                {"cue": "the green lights", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(0.16, 0.22)}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Apply",
            "zoom": False,
            "say": "Apply adds it as a layer. The photo itself is never changed.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.8},
                {"action": "move", "target": {"eye": "Hue/Saturation"}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 0.8,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole street in the picture
            "say": "Hide the layer to compare. This is before. And this is after.",
            "steps": [
                {"cue": "This is before", "lead": 0.3},
                {"action": "click", "target": {"eye": "Hue/Saturation"}, "settle": 0},
                {"cue": "And this is after", "lead": 0.3},
                {"action": "click", "target": {"eye": "Hue/Saturation"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.4,
        },
    ]


STORY = {
    "slug": "hue-saturation",
    "format": "short",
    "pages": ["hue-saturation"],
    "photo": "red-umbrella.jpg",
    "captions": True,
    # The sheet (420 x 415 pt with Reds picked) is centred in the window: at 1600 x 900 it
    # covers the least of the umbrella.
    "content": [1600, 900],
    "title": {
        "kicker": "ADJUSTMENTS",
        "title": "Hue/Saturation",
        "subtitle": "Change one range of colours, and leave the rest alone.",
    },
    "intro": "Hue/Saturation can change one colour and leave the rest alone.",
    "explain": [
        {
            "name": "Six ranges",
            "say": "It splits the colour wheel into six ranges. Pick one, and Hue turns only "
                   "that range, while the others stay put.",
            "overlays": [card("wheel", "HUE/SATURATION: ONE RANGE",
                              "RANGE: REDS  ·  HUE TURNS ONLY THE REDS")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Hue/Saturation, in Doctored."},
    "youtube": {
        "title": "Change one colour with Hue/Saturation in Doctored",
        "description": "A quick tip: a Hue/Saturation adjustment layer with its Range set to "
                       "Reds turns a red umbrella blue, while the green lights behind it stay "
                       "green. The layer leaves the photo untouched, and its eye shows before "
                       "and after.\n\nPhoto: Gabriel Santiago on Unsplash.",
        "tags": ["Doctored", "photo editing", "Hue/Saturation", "change colour",
                 "adjustment layers", "macOS"],
    },
}
