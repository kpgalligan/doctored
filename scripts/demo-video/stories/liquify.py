"""Liquify: a tour of the workspace's tools on a plaid blanket (issue #90).

The explainer draws the tools' shapes on a plaid (graphics/dr-liquify.js); the app beats then
use them in Doctored through the demo driver. Filters > Liquify... (EditorViewController
.showLiquify) opens LiquifySheetController as a sheet over the active raster layer: a preview sized
from the editor window (LiquifyCanvasView, in proxy pixels, which are the layer's own pixels for a
layer of at most 2048 px on its longest side, so this 1400 x 990 photo's) and a column of controls,
Tool (`liquify.tool`), Size, Pressure and Density (a label, slider and field on each row), Show
Mesh (`liquify.mesh`), Show Mask (`liquify.mask`, on), Undo Stroke (`liquify.undo`) and Restore
All.
The document is untouched until Apply (`liquify.apply`), which runs every stroke at full size as
one undo step named Liquify (EditorViewController.commitLiquify).

The driver's `{"canvas": [x, y]}` target lands on the sheet's preview while it is open (canvas
pixels through the layer's frame, `LiquifyCanvasView.point(canvasPixel:)`), and the Size slider
is `liquify.size.slider` (both DV-19). Every tool but Forward Warp keeps working while the
pointer rests (three dabs a second, LiquifySheetController.dwellTick; fifteen when these takes
were made), so Bloat, Pucker and Twirl are holds: a stroke whose two points are the same. A drag
shorter than an eighth of the brush radius no longer stops the dwell; at the takes it did. The
driver still posts no drag where the last one was (DV-19).

The strokes are designed on pug-blanket.jpg (Matthew Wiebe on Unsplash), 1400 x 990: the
blanket's vertical grey stripes run down its upper body at x 670-750, the pink band of its lower
half sits at y 600-640, the lap and its fringe spread right to x 1110, and the pug's face spans
about x 620-770, y 120-270. Checked over the MCP mirror (`liquify`, the same stroke model; a
repeated point is one dwell dab) in a background instance of the Release app, 2026-12-06: each
liquify ran in 0.1-0.3 s, and every effect reads with the whole photo in view. The 235 px
Forward Warp bows the upper stripes right; sixteen dabs of Bloat (a 1 s hold at fifteen a
second) swell the stripes' crossing with the pink band, below the warp's reach (on the warped
stripes at y 490 the bulge was lost); sixteen of Pucker pinch the band and fringe on the lap (at
its right edge they pulled the forest floor in); two Reconstruct passes bring that pinch back and
leave the bloat; and nineteen dabs of Twirl at 470 px turn the hood and the path behind it while
the frozen face stays upright. Thirty dabs were too many: Bloat became a glass ball and Twirl a
whirlpool. One dab, what a hold gave while the driver still posted drags at a resting point,
barely shows. At three dabs a second the beats' holds of s seconds give 1 + ⌊3s⌋ dabs (1.4 s:
five).

Three takes, 2026-12-06, on a copy of the Release app. Take 1's captions sat over the sheet's
Cancel and Apply (the sheet's bottom edge is at 969 of 1080 lines), so every beat puts them
below it; its Bloat read only on the mesh (now a 1.4 s hold), and the brush outline rested on
the warp and on the frozen face, so the pointer moves AWAY after those strokes. Take 2's freeze
stroke waited for a cue and ended inside "A red tint", so it now follows the choice at once.
Take 3 is the cut: 100.5 s, history Initial State, Liquify.
"""

SIZE = 1000
BRUSH = 235  # px: aimed past 220, as the Size knob lands short on a short drag (DV-18)
BIG = 470    # px: the Twirl's brush, aimed past 460
# The sheet is 668 pt tall in the 720 pt window, so its bottom edge sits at 1017 of the video's
# 1080 lines, and take 1's captions (910-990) covered its Cancel and Apply as the line said
# "Apply". Below the sheet they cover only the dimmed status bar behind it.
SHEET_CAPTION = {"y": 490}
AWAY = [1080, 330]  # trees right of the pug: the pointer rests here so a result is not under it


def card(stage, title, footer="", words=None):
    """A dr-liquify overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall. `words` are the narration's words each step of the stage starts on
    (the builder's `mark_words`, from the voice's timestamps)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    overlay = {"name": "dr-liquify", "props": props}
    if words:
        overlay["mark_words"] = words
    return overlay


def hold(point, seconds):
    """Press at a point of the preview and rest there: a dwelling tool dabs while it rests."""
    return {"action": "stroke", "points": [point, point], "seconds": seconds, "settle": 0.6}


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the strokes are designed in
    pug-blanket.jpg's 1400 x 990 pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 1400), round(y * height / 990)]

    blanket = at(700, 430)
    crossing = at(745, 625)   # the grey stripes and the pink band, below the warp's reach
    lap = at(930, 670)        # the pink band and the fringe on the right of the lap
    face = at(693, 200)
    away = at(*AWAY)
    app_beats = [
        {
            "name": "Open Liquify",
            "zoom": False,  # the sheet opens: keep the whole window in the picture
            "say": "Here is a pug in a plaid blanket. Choose Filters, Liquify, and the layer "
                   "opens in a workspace of its own.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": blanket}, "glide": 1.2, "settle": 0.2},
                {"cue": "Liquify,"},
                {"action": "menu", "path": ["Filters", "Liquify…"], "settle": 1.0},
                {"cue": "a workspace", "lead": 0.3},
                {"action": "move", "target": {"canvas": blanket}, "glide": 1.0, "settle": 0.3},
            ],
        },
        {
            "name": "Forward Warp",
            "zoom": False,  # in the sheet: keep the whole workspace in the picture
            "say": "Make the brush bigger, then drag across the stripes. Forward Warp bends "
                   "them with the brush.",
            "steps": [
                {"cue": "Make the brush", "lead": 0.4},
                {"action": "slide", "target": {"id": "liquify.size.slider"}, "value": BRUSH,
                 "seconds": 0.9, "settle": 0.3},
                {"cue": "drag across", "lead": 0.5},
                {"action": "stroke", "points": [at(600, 410), at(705, 410), at(810, 410)],
                 "seconds": 1.6, "settle": 0.4},
                # Take 1's pointer and brush outline rested on the bent stripes.
                {"cue": "Forward Warp bends", "lead": 0.2},
                {"action": "move", "target": {"canvas": away}, "glide": 0.8, "settle": 0.2},
            ],
            "tail": 1.2,
        },
        {
            "name": "Show Mesh",
            "zoom": False,  # in the sheet: keep the whole workspace in the picture
            "say": "Show Mesh draws a grid, bent the same way.",
            "steps": [
                {"cue": "Show Mesh", "lead": 0.4},
                {"action": "click", "target": {"id": "liquify.mesh"}, "settle": 0.8},
                {"action": "move", "target": {"canvas": crossing}, "glide": 1.0, "settle": 0.2},
            ],
            "tail": 1.0,
        },
        {
            "name": "Bloat and Pucker",
            "zoom": False,  # in the sheet: keep the whole workspace in the picture
            "say": "Choose Bloat, and hold the brush still. It swells as long as you hold. "
                   "Pucker pulls the picture in.",
            "steps": [
                {"cue": "Choose Bloat", "lead": 0.3},
                {"action": "choose", "target": {"id": "liquify.tool"}, "item": "Bloat",
                 "settle": 0.3},
                {"cue": "hold the brush", "lead": 0.4},
                hold(crossing, 1.4),  # take 1's 1.0 s made a bulge that read only on the mesh
                {"cue": "Pucker", "lead": 0.3},
                {"action": "choose", "target": {"id": "liquify.tool"}, "item": "Pucker",
                 "settle": 0.3},
                hold(lap, 1.0),
            ],
            "tail": 1.2,
        },
        {
            "name": "Reconstruct",
            "zoom": False,  # in the sheet: keep the whole workspace in the picture
            "say": "Reconstruct brushes the picture back toward the original.",
            "steps": [
                {"cue": "Reconstruct", "lead": 0.3},
                {"action": "choose", "target": {"id": "liquify.tool"}, "item": "Reconstruct",
                 "settle": 0.3},
                # Two passes over the pinch take most of it away, and miss the bloat.
                {"action": "stroke", "points": [at(850, 675), at(1015, 675), at(850, 675)],
                 "seconds": 1.8, "settle": 0.8},
            ],
            "tail": 1.0,
        },
        {
            "name": "Freeze Mask",
            "zoom": False,  # in the sheet: keep the whole workspace in the picture
            "say": "Freeze Mask protects what you paint. A red tint marks the pug's face.",
            "steps": [
                {"cue": "Freeze Mask", "lead": 0.3},
                {"action": "choose", "target": {"id": "liquify.tool"}, "item": "Freeze Mask",
                 "settle": 0.2},
                # The stroke follows the choice at once: take 2 waited for "what you paint", and
                # the stroke ended after "A red tint" had begun, so the brush outline sat on
                # the face for the first second of that line (take 1 left it there throughout).
                {"action": "stroke", "points": [at(655, 190), at(735, 190)], "seconds": 0.9,
                 "settle": 0.1},
                {"cue": "A red tint", "lead": 0.5},
                {"action": "move", "target": {"canvas": away}, "glide": 0.7, "settle": 0.2},
            ],
            "tail": 1.2,
        },
        {
            "name": "Twirl around it",
            "zoom": False,  # in the sheet: keep the whole workspace in the picture
            "say": "Take a big brush, and twirl over the head. Everything turns but the frozen "
                   "face. Undo Stroke takes it back.",
            "steps": [
                {"cue": "a big brush", "lead": 0.3},
                {"action": "slide", "target": {"id": "liquify.size.slider"}, "value": BIG,
                 "seconds": 0.8, "settle": 0.1},
                {"action": "choose", "target": {"id": "liquify.tool"}, "item": "Twirl",
                 "settle": 0.2},
                {"cue": "twirl over", "lead": 0.2},
                hold(face, 1.2),
                {"cue": "Undo Stroke", "lead": 0.3},
                {"action": "click", "target": {"id": "liquify.undo"}, "settle": 0.8},
            ],
            "tail": 1.0,
        },
        {
            "name": "Apply",
            "zoom": False,  # keep the whole photo in the picture after the sheet closes
            "say": "Apply makes every stroke one edit on the full-size layer. Undo shows the "
                   "original, and Redo the change.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"id": "liquify.apply"}, "settle": 1.2},
                {"action": "move", "target": {"canvas": blanket}, "glide": 0.8, "settle": 0.2},
                {"cue": "Undo shows", "lead": 0.3},
                {"action": "key", "keys": "cmd+z", "settle": 0},
                {"cue": "and Redo", "lead": 0.3},
                {"action": "key", "keys": "cmd+shift+z", "settle": 0.8},
            ],
            "tail": 1.2,
        },
    ]
    for beat in app_beats:
        beat["caption"] = SHEET_CAPTION  # the sheet is up, or Apply is clicked, in every beat
    return app_beats


STORY = {
    "slug": "liquify",
    "photo": "pug-blanket.jpg",
    "format": "long",
    "pages": ["liquify"],  # the public-docs/screens pages it belongs on
    "captions": True,
    "title": {
        "kicker": "FILTERS",
        "title": "Liquify",
        "subtitle": "Push, pinch, swell and twirl a picture, then apply it as one edit.",
    },
    "intro": "Liquify reshapes a picture with brush strokes. Here is how its tools work, and "
             "how to use them on a photo.",
    "explain": [
        {
            "name": "Pixels that move",
            "say": "Liquify moves pixels instead of painting them. Forward Warp pushes them "
                   "along your drag.",
            "overlays": [card("push", "FORWARD WARP", "THE PICTURE FOLLOWS THE BRUSH")],
        },
        {
            "name": "Tools that work in place",
            "say": "Pucker pulls the picture in, Bloat pushes it out, Twirl turns it, and "
                   "Reconstruct eases it back.",
            "overlays": [card("tools", "PUCKER  ·  BLOAT  ·  TWIRL  ·  RECONSTRUCT",
                              "HOLD THE BRUSH STILL, AND THEY KEEP WORKING",
                              ["Pucker", "Bloat", "Twirl", "Reconstruct"])],
        },
        {
            "name": "Freeze, then apply",
            "say": "Freeze Mask protects an area. You work on a preview, and Apply makes all of "
                   "it one undo step.",
            "overlays": [card("freeze", "FREEZE MASK  ·  APPLY", "THE PHOTO IS UNTOUCHED UNTIL APPLY",
                              ["preview", "Apply"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Liquify, in Doctored."},
    "youtube": {
        "title": "Liquify in Doctored: warp, bloat, pucker, twirl and freeze",
        "description": "A tour of the Liquify workspace: Forward Warp pushes the picture along "
                       "a drag, Bloat and Pucker swell and pinch it while you hold the brush, "
                       "Reconstruct brushes it back, and Freeze Mask protects an area from "
                       "later strokes. The photo is untouched until Apply, which runs every "
                       "stroke on the full-size layer as one undo step.\n\nPhoto: Matthew "
                       "Wiebe on Unsplash.",
        "tags": ["Doctored", "photo editing", "liquify", "warp", "bloat", "pucker", "twirl",
                 "freeze mask", "macOS"],
    },
}
