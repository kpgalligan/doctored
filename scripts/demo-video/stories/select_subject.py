"""Select Subject, refined in Select and Mask, out to a layer mask: the second feature video
(issue #90).

The explainer draws the three ideas (graphics/dr-mask.js); the app beats then do them in
Doctored through the demo driver. Select > Select Subject (EditorViewController.selectSubject)
runs Vision's foreground mask on the Mac, and the run waits until the selection is there
(`wait {until: "selection"}`). Select > Select and Mask... opens RefineSelectionSheetController:
its Background pop-up (`refine.background`) shows the cutout on black, the Edge Radius slider
(`refine.edgeRadius.slider`) re-reads the edge, the Refine Edge brush (`refine.brush`) is
painted on the sheet's own preview (a `canvas` stroke lands on RefinementCanvasView while the
sheet is open), and Output (`refine.output`) New Layer Mask plus
Apply masks the photo's one layer, Background. Layer > Mask > Enable Layer Mask then turns
the mask off and on: the background was hidden, never deleted.

Measured on the Release app, 2026-12-05: Select Subject answers in 0.22-0.32 s cold and
0.05-0.07 s warm on this 1400 x 990 photo, and each refinement preview in about 0.12 s.
Edge Radius 8 keeps the halo that 10 and above leave round the hood faint; the brush at its
default 30 px, out and back along the bottom-right fringe, brings its strands in.
"""

PAPER = "#FBF8F1"
SIZE = 760
# The bottom-right fringe the brush paints along, out and back, in image pixels (the photo is
# 1400 x 990).
FRINGE = [[855, 900], [900, 865], [935, 815], [970, 770], [1030, 735], [1085, 703], [1125, 698],
          [1100, 722], [1045, 755], [995, 792], [962, 845], [925, 895], [880, 930]]


def card(stage, title, footer=""):
    """A dr-mask overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall, and the mask stage adds the 112-unit layer row."""
    height = SIZE * 0.62 + 111 + (112 if stage == "mask" else 0)
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-mask", "props": props}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (pug-blanket.jpg is 1400 x 990)."""
    face = [round(width * 0.493), round(height * 0.19)]
    edge = [round(width * 0.70), round(height * 0.83)]
    return [
        {
            "name": "A busy background",
            "say": "Here is a pug in a blanket, on a busy forest floor.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"action": "move", "target": {"canvas": face}, "glide": 1.4, "settle": 0.4},
            ],
        },
        {
            "name": "Select Subject",
            "say": "Choose Select, Select Subject. A moment later, the pug and its blanket "
                   "are selected.",
            "steps": [
                {"cue": "Select Subject."},
                {"action": "menu", "path": ["Select", "Select Subject"], "settle": 0},
                # Vision takes a fraction of a second; go on the moment the ants are up.
                {"action": "wait", "until": "selection", "timeout": 20, "settle": 0.8},
                {"action": "move", "target": {"canvas": edge}, "glide": 1.2, "settle": 0.4},
            ],
        },
        {
            "name": "Open Select and Mask",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Up close, the fringe is cut short. Open Select and Mask, and show the "
                   "cutout on black.",
            "steps": [
                {"cue": "Open Select and Mask"},
                {"action": "menu", "path": ["Select", "Select and Mask…"], "settle": 1.2},
                {"cue": "on black", "lead": 0.6},
                {"action": "choose", "target": {"id": "refine.background"}, "item": "Black",
                 "settle": 0.6},
            ],
        },
        {
            "name": "Edge Radius",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Raise Edge Radius, and the selection re-reads the picture near its edge.",
            "steps": [
                {"cue": "Raise Edge Radius", "lead": 0.4},
                {"action": "slide", "target": {"id": "refine.edgeRadius.slider"}, "value": 8,
                 "seconds": 1.2, "settle": 0.8},
            ],
        },
        {
            "name": "Paint the fringe",
            "zoom": False,  # in the sheet: keep the photo in the picture
            # Zoomed on the stroke: at the sheet's fit zoom the refined fringe is too small to
            # read at 1080p (take 2). The brush pop-up stays in frame; the slider above would not.
            "focus": {"scale": 1.8, "beats": 1},
            "min": 9.5,  # the zoomed, refined fringe held about 2 s after the stroke
            "say": "For the fringe, turn on the Refine Edge brush, and paint back and forth "
                   "along the edge.",
            # The default 30 px brush: Return in the size field would press Apply, the sheet's
            # default button, and close the sheet (take 1, 2026-12-05).
            "steps": [
                {"cue": "turn on the Refine Edge brush", "lead": 0.4},
                {"action": "choose", "target": {"id": "refine.brush"}, "item": "Add",
                 "settle": 0.3},
                {"cue": "paint back and forth", "lead": 0.3},
                {"action": "stroke", "points": FRINGE, "seconds": 2.6, "settle": 1.0},
            ],
        },
        {
            "name": "Out to a layer mask",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Set Output to New Layer Mask, and Apply.",
            "steps": [
                {"cue": "New Layer Mask", "lead": 0.5},
                {"action": "choose", "target": {"id": "refine.output"}, "item": "New Layer Mask",
                 "settle": 0.2},
                # Apply is enabled once the new output's preview has rendered.
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 10, "settle": 0.2},
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.8},
                {"action": "key", "keys": "cmd+d", "settle": 0.4},  # Deselect: no ants
            ],
        },
        {
            "name": "Hidden, not deleted",
            "say": "The background is hidden by the mask, not deleted. Turn the mask off, and "
                   "the whole photo is back. Turn it on, and the cutout returns.",
            "steps": [
                {"action": "move", "target": {"canvas": face}, "glide": 1.0},
                # The item toggles under one title, so each chip says what its click did.
                {"cue": "Turn the mask off", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Mask", "Enable Layer Mask"], "settle": 0,
                 "chip": {"label": "MASK OFF", "text": "Layer ▸ Mask ▸ uncheck Enable Layer Mask"}},
                {"cue": "Turn it on", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Mask", "Enable Layer Mask"],
                 "settle": 0.8,
                 "chip": {"label": "MASK ON", "text": "Layer ▸ Mask ▸ check Enable Layer Mask"}},
            ],
            "tail": 1.2,
        },
    ]


STORY = {
    "slug": "select-subject",
    "format": "long",
    "pages": ["select-and-mask"],  # the public-docs/screens pages it belongs on
    "photo": "pug-blanket.jpg",
    # Zoom 0.5, not fit: at a fractional zoom the canvas's transparency checkerboard drew a
    # hairline at every pattern tile (take 2, 2026-12-05), so the take was recorded at 0.5, a zoom
    # that avoided the seams by keeping the 20 px tile whole device pixels on a Retina screen.
    "view": {"zoom": 0.5},
    "captions": True,
    "title": {
        "kicker": "SELECTIONS",
        "title": "Select Subject",
        "subtitle": "Cut out the subject in one step, then refine its edge.",
    },
    "intro": "Select Subject finds the main subject of a photo in one step. Here is how it "
             "works, and how to turn it into a clean cutout.",
    "explain": [
        {
            "name": "One command finds the subject",
            "say": "Select Subject looks at the whole picture, and selects the people, animals "
                   "or objects in front. It runs on your Mac, so nothing is uploaded.",
            "overlays": [card("find", "SELECT SUBJECT", "VISION  ·  RUNS ON THIS MAC")],
        },
        {
            "name": "Refine the edge",
            "say": "Fine edges, like fur or a fringe, need a closer look. Select and Mask "
                   "re-reads the picture along the edge, and a brush adds detail where you "
                   "paint.",
            "overlays": [card("edge", "SELECT AND MASK", "EDGE RADIUS  +  REFINE EDGE BRUSH")],
        },
        {
            "name": "Keep every pixel",
            "say": "Then send the result to a layer mask. The background is hidden, not "
                   "deleted, so you can bring it back at any time.",
            "overlays": [card("mask", "LAYER MASK", "NO PIXEL IS THROWN AWAY")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Select Subject, in Doctored."},
    "youtube": {
        "title": "Select Subject and Select and Mask in Doctored",
        "description": "Select the subject of a photo in one step with Select Subject, which "
                       "runs on your Mac, then refine its edge in Select and Mask with Edge "
                       "Radius and the Refine Edge brush, and output a layer mask that hides "
                       "the background without deleting it.\n\nPhoto: Matthew Wiebe on "
                       "Unsplash.",
        "tags": ["Doctored", "photo editing", "select subject", "select and mask",
                 "layer mask", "cutout", "macOS"],
    },
}
