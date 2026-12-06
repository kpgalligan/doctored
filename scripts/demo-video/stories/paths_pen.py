"""Paths and the Pen: outline a coffee cup with the Pen, keep the path, make a selection from it
and use it as an adjustment layer's mask (issue #90).

The explainer draws the Pen's two gestures, the closed path in the Paths panel, and the path's
fill becoming a selection (graphics/dr-pen.js); the app beats then do each in Doctored through
the demo driver.

The Pen: Tools > Pen Tool (`selectPenTool`). The canvas hands each press to `PenSession.press`
(PenSession.swift, ImageCanvasView+Pen.swift): a press on nothing places an anchor at the end of
the open subpath (the first one starts a work path, "New Work Path"); dragging it more than 2
screen points pulls the anchor's out handle to the pointer and mirrors its in handle, a smooth
anchor, so the segment into it and the one out of it curve; a press that does not travel stays a
corner. A press within 6 screen points of the open subpath's first anchor closes it ("Close
Path"); one on any other anchor deletes it, and one within 4 points of a segment inserts an
anchor there, so every press here lands well clear of the path drawn so far. Each gesture is one
undo step (`commitPenPath`, recorded as `set_path`). The canvas draws the path with a dark halo,
its anchors as squares (the open end filled) and, while the Pen is the tool, every handle as a
stem and a round tip; the current path stays drawn under every tool.

The Paths panel (the right panel's Paths tab, PathsPanelViewController.swift) lists the work
path as "Work Path", "work path · 8 anchors". A double-click on the row renames it in place
with its name selected, and renaming the work path saves it ("Save Path"); Return commits the
field there (the panel, not a sheet). The footer's third button, "Make Selection from Path…"
(an icon-only GhostButton, a dashed circle, `makeSelectionFromPath`), opens the Make selection
sheet (PathSheets.swift: Feather Radius 0 px, Anti-aliased on, Operation New Selection, Cancel
and Apply), whose Apply runs `path_to_selection`. A click on the list's empty part makes no
path current (`allowsEmptySelection`), which hides the outline and its handles. Select > Invert
Selection (⇧⌘I) turns the selection inside out, and Layer > New Adjustment Layer > Black &
White... takes the canvas selection as the new layer's mask (`newAdjustmentLayer`), so the
counter turns grey and the cup keeps its colour.

The photo is coffee-cup.jpg (Carli Jean on Unsplash, picsum 431), 5000 x 3334: a black cup of
latte with a cream rim on a black saucer with a cream edge, on a red-brown wooden counter, a
brass bell and a spike of receipts to its right. The outline leaves the handle out: it is black,
which Black & White leaves black, so the counter seen through it goes grey with the rest. The
gestures (GESTURES) were laid on the photo with a simulation of PenSession's press and drag
(a drag's out handle at the pointer, its in handle mirrored) drawn over crops of it, and moved
until the outline ran on the outer edge of the rim and the saucer: the saucer's back edge meets
the handle's foot at (2366, 1188), not where the cup's side is.

Checked over MCP in a background instance of a renamed copy of the Release app (2026-12-06):
the simulated path set with `set_path` (8 anchors, closed), `rename_path` to Cup (saved),
`path_to_selection` (feather 0, anti-aliased: 0.09 s, bounds 612,696 2016 x 1576),
`modify_selection` invert (0.26 s) and `add_adjustment_layer` black_and_white (0.44 s): the
counter, the bell and the receipts turn grey, and the latte, the cup and the saucer's cream edge
keep their colour, the edge on the rim and the saucer within a few pixels. Every beat's runs
parse (`demo_run` with a bogus last step); the Paths row is a `{"row"}` target (DV-21).
The background window fits the photo at 0.30; the take's 1280 x 720 one at about 0.19, where
the shortest drag (the rim's right end, 112 px) is about 21 pt and anchors stay 26 pt apart or
more, clear of the Pen's 6 pt anchor and 4 pt segment reach.

Taken 2026-12-06 in three takes (the history each time: New Work Path, 7 New Anchor Point, Close
Path, Save Path, Make Selection, Invert Selection, New Black & White Layer, Deselect, Hide and Show
Layer). Take 1's posted drags made smooth anchors, the closing click hit anchor 0, the double-click
renamed the row and Return saved it, and the click below the list hid the path; but dr-pen.js named
a font the graphic set lacks (its sans text was missing), the pointer's rest below the saucer sat
under the caption bar, and the click below the list came 0.4 s before the next beat. Take 3 is the
cut: 95.6 s at -14.0 LUFS, the hide click its own beat.
"""

SIZE = 1000
DESIGN = (5000, 3334)  # coffee-cup.jpg

# The Pen's gestures, in the photo's pixels: ("drag", anchor, where the out handle ends),
# ("click", anchor) or ("close", the first anchor). A drag's handle points the way the path
# goes next, and its length sets how far the curve bows (a quarter ellipse's handle is 0.55 of
# its half axis: the saucer is about 1010 x 580 px across its halves, the rim 706 x 382).
RIM_TOP = ("drag", (1600, 696), (1990, 696))
RIM_RIGHT = ("drag", (2298, 1068), (2298, 1180))
BACK_RIGHT = ("click", (2366, 1188))
SAUCER_RIGHT = ("drag", (2628, 1600), (2628, 1900))
SAUCER_BOTTOM = ("drag", (1600, 2272), (1043, 2272))
SAUCER_LEFT = ("drag", (604, 1692), (604, 1366))
BACK_LEFT = ("click", (905, 1240))
RIM_LEFT = ("drag", (886, 1100), (886, 980))
CLOSE = ("close", (1600, 696))
GESTURES = [RIM_TOP, RIM_RIGHT, BACK_RIGHT, SAUCER_RIGHT, SAUCER_BOTTOM, SAUCER_LEFT, BACK_LEFT,
            RIM_LEFT, CLOSE]

COUNTER = (330, 1900)   # the counter left of the saucer, inside the focus: the pointer rests
#                         here (take 1's rest below the saucer sat under the caption bar)
LATTE = (1600, 1080)    # the middle of the latte


def gestures(width, height):
    """GESTURES scaled from the 5000 x 3334 design to a photo of this size (the background
    check simulates the Pen over them)."""
    def scale(point):
        return (round(point[0] * width / DESIGN[0]), round(point[1] * height / DESIGN[1]))
    return [(g[0],) + tuple(scale(p) for p in g[1:]) for g in GESTURES]


def card(stage, title, footer, words):
    """A dr-pen overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall; each step of
    its stage starts on one of the narration's `words` (the builder's `mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-pen", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the design is coffee-cup.jpg's
    5000 x 3334."""
    def at(point):
        return [round(point[0] * width / DESIGN[0]), round(point[1] * height / DESIGN[1])]

    def pen(gesture, glide, seconds=0.7, settle=0.4):
        """One Pen gesture as a driver step: a drag pulls a smooth anchor's handles, a click
        (or the closing click on the first anchor) places a corner."""
        if gesture[0] == "drag":
            return {"action": "drag", "from": {"canvas": at(gesture[1])},
                    "to": {"canvas": at(gesture[2])}, "seconds": seconds, "glide": glide,
                    "settle": settle}
        return {"action": "click", "target": {"canvas": at(gesture[1])}, "glide": glide,
                "settle": settle}

    return [
        {
            "name": "The Pen",
            "zoom": False,  # the focus on the next beat holds the cup
            "say": "Choose Tools, Pen Tool.",
            "steps": [
                {"action": "wait", "seconds": 0.2},
                {"cue": "Pen Tool", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Pen Tool"], "settle": 0.2},
                {"action": "move", "target": {"canvas": at(RIM_TOP[1])}, "glide": 1.0,
                 "settle": 0.2},
            ],
            "tail": 0.3,
        },
        {
            "name": "Drag for a curve",
            "zoom": False,  # the focus below holds the cup instead
            # At the fitted zoom (about 0.19) the cup is some 380 x 300 pt and an anchor's square
            # 6 pt: zoom on the cup while the path goes round it.
            "focus": {"scale": 1.7, "beats": 5, "on": "presses"},  # to the closing click
            "say": "Press on the rim and drag: two handles. Drag again, and the line curves.",
            "steps": [
                {"cue": "Press on the rim", "lead": 0.3},
                pen(RIM_TOP, glide=0.2, seconds=1.0, settle=0.6),
                {"cue": "Drag again", "lead": 0.3},
                pen(RIM_RIGHT, glide=0.9, seconds=0.6, settle=0.6),
            ],
            "tail": 1.0,
        },
        {
            "name": "Click for a corner",
            "zoom": False,
            "say": "Where the saucer meets the cup, just click: a corner.",
            "steps": [
                {"cue": "just click", "lead": 0.3},
                pen(BACK_RIGHT, glide=0.8, settle=0.6),
            ],
            "tail": 1.2,
        },
        {
            "name": "Around the saucer",
            "zoom": False,
            # Three drags (about 4.5 s) under one short line: a line naming the next corner too
            # would be spoken while the saucer is still being drawn.
            "say": "Drag at each turn of the saucer.",
            "steps": [
                {"cue": "Drag at each turn", "lead": 0.3},
                pen(SAUCER_RIGHT, glide=0.7, seconds=0.5, settle=0.15),
                pen(SAUCER_BOTTOM, glide=0.9, seconds=0.6, settle=0.15),
                pen(SAUCER_LEFT, glide=0.9, seconds=0.5, settle=0.3),
            ],
            "tail": 0.5,
        },
        {
            "name": "The other side",
            "zoom": False,
            "say": "Click the other corner, and drag up the rim.",
            "steps": [
                {"cue": "Click the other corner", "lead": 0.3},
                pen(BACK_LEFT, glide=0.7, settle=0.3),
                {"cue": "drag up the rim", "lead": 0.3},
                pen(RIM_LEFT, glide=0.5, seconds=0.5, settle=0.3),
            ],
            "tail": 0.8,
        },
        {
            "name": "Close the path",
            "zoom": False,
            "say": "Click the first anchor to close the path.",
            "steps": [
                {"cue": "Click the first anchor", "lead": 0.3},
                pen(CLOSE, glide=0.9, settle=0.5),
                # Off the path, onto the counter left of the saucer.
                {"action": "move", "target": {"canvas": at(COUNTER)}, "glide": 0.9,
                 "settle": 0.3},
            ],
            "tail": 1.4,
        },
        {
            "name": "The Paths panel",
            "zoom": False,  # the panel is at the window's right edge, the path at its left
            "say": "The Paths tab lists it as Work Path. Double-click it and type a name to "
                   "save it.",
            "steps": [
                {"cue": "The Paths tab", "lead": 0.3},
                {"action": "click", "target": {"tab": "Paths"}, "glide": 1.0, "settle": 0.3},
                # The pointer stays on the tab while the row's name is read (take 1's rest on
                # the row covered "Work Path"), and goes to the row on "Double-click".
                {"cue": "Double-click", "lead": 0.6},
                {"action": "move", "target": {"row": "Work Path"}, "glide": 0.5, "settle": 0.1},
                {"action": "click", "target": {"row": "Work Path"}, "count": 2, "settle": 0.3},
                # The field opens with its name selected (PathCellView.beginRename), and Return
                # commits it: this is the panel, not a sheet.
                {"cue": "type a name", "lead": 0.1},
                {"action": "type", "text": "Cup", "rate": 6, "settle": 0.3},
                {"action": "key", "keys": "return", "settle": 0.5,
                 "chip": {"text": "Return  ·  Save Path"}},
            ],
            "tail": 1.2,
        },
        {
            "name": "Make Selection",
            "zoom": False,  # the sheet opens over the window
            "say": "The dashed circle below makes a selection from the path. Apply.",
            "steps": [
                {"cue": "The dashed circle", "lead": 0.3},
                {"action": "click", "target": {"id": "paths.selection"}, "glide": 1.0,
                 "settle": 0.2},
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 10, "expect": 0.4,
                 "settle": 0.2},
                {"action": "move", "target": {"button": "Apply"}, "glide": 0.8, "settle": 0.1},
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.1, "settle": 0.2},
                # The ants over the path, held 2 s.
                {"action": "wait", "until": "selection", "timeout": 10, "expect": 0.3,
                 "settle": 1.1},
            ],
            "tail": 1.0,
        },
        {
            # Its own beat and line (take 2 had this click and its 2 s hold at the end of the
            # Make Selection beat, which moved that beat's middle still onto the Apply click,
            # with the sheet already gone).
            "name": "Hide the path",
            "zoom": False,
            "say": "Click below the list to hide the path.",
            "steps": [
                # The current path stays drawn, with every anchor and handle while the Pen is
                # the tool: a click on the list's empty part makes no path current, so the
                # result below shows clean.
                {"cue": "Click below the list", "lead": 0.3},
                {"action": "click", "target": {"id": "paths.list", "at": [0.5, 0.85]},
                 "glide": 0.9, "settle": 0.5},
            ],
            "tail": 1.6,
        },
        {
            "name": "Black & White",
            "zoom": False,  # the sheet opens over the window
            "say": "Invert the selection, and add a Black and White adjustment layer.",
            "steps": [
                {"cue": "Invert the selection", "lead": 0.3},
                {"action": "menu", "path": ["Select", "Invert Selection"], "settle": 0.5},
                {"cue": "add a Black and White", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Black & White…"],
                 "settle": 0.2},
                {"action": "wait", "until": {"slider": "Blues:"}, "timeout": 10, "expect": 1,
                 "settle": 0.4},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.8, "settle": 0.2},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.5, "settle": 0.1},
                # Deselect, so the canvas no longer dims what the selection left out.
                {"action": "key", "keys": "cmd+d", "settle": 0.3,
                 "chip": {"text": "⌘D  ·  Deselect"}},
                {"action": "move", "target": {"canvas": at(LATTE)}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 1.8,
        },
        {
            "name": "Before",
            "zoom": False,  # keep the whole counter in the picture
            # Its own beat, so the colour photo holds to the end of the line and past it.
            "say": "In the Layers tab, hide the new layer to compare.",
            "steps": [
                {"cue": "the Layers tab", "lead": 0.2},
                {"action": "click", "target": {"tab": "Layers"}, "glide": 1.0, "settle": 0.2},
                {"action": "move", "target": {"eye": "Black & White"}, "glide": 0.6,
                 "settle": 0.1},
                {"cue": "hide the new layer", "lead": 0.3},
                {"action": "click", "target": {"eye": "Black & White"}, "settle": 0},
            ],
            "tail": 2.0,
        },
        {
            "name": "After",
            "zoom": False,
            "say": "Show it again: the counter is grey, and the cup keeps its colour.",
            "steps": [
                {"cue": "Show it again", "lead": 0.2},
                {"action": "click", "target": {"eye": "Black & White"}, "settle": 0.3},
                {"cue": "the cup keeps", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(SAUCER_RIGHT[1])}, "glide": 1.1,
                 "settle": 0.4},
            ],
            "tail": 1.6,
        },
    ]


STORY = {
    "slug": "paths-pen",
    "format": "long",
    "pages": ["paths-panel", "make-selection-from-path"],  # public-docs/screens pages
    "photo": "coffee-cup.jpg",
    "captions": True,
    "title": {
        "kicker": "PATHS",
        "title": "The Pen and the Paths panel",
        "subtitle": "Outline a shape with anchors, keep the path, and select from it.",
    },
    "intro": "The Pen draws exact outlines, and the Paths panel keeps them.",
    "explain": [
        {
            "name": "Click and drag",
            "say": "The Pen draws with anchors. Click for a corner. Press and drag for a curve.",
            "overlays": [card("gestures", "TOOLS  ▸  PEN TOOL  ·  P",
                              "CLICK: CORNER  ·  DRAG: CURVE",
                              ["Click", "Press and drag"])],
        },
        {
            "name": "Close and keep",
            "say": "Click the first anchor to close the path, and name it in the Paths panel "
                   "to keep it.",
            "overlays": [card("close", "CLOSE THE PATH  ·  THE PATHS PANEL",
                              "WORK PATH  ·  NAME IT TO SAVE IT",
                              ["first anchor", "name it"])],
        },
        {
            "name": "From path to selection",
            "say": "Make Selection turns the path into a selection.",
            "overlays": [card("select", "PATHS PANEL  ▸  MAKE SELECTION",
                              "FEATHER RADIUS  ·  ANTI-ALIASED",
                              ["Make Selection", "into a selection"])],
            "tail": 1.0,
        },
    ],
    "beats": beats,
    "outro": {"say": "That's the Pen and the Paths panel, in Doctored."},
    "youtube": {
        "title": "The Pen tool and the Paths panel in Doctored: outline, save, select",
        "description": "Outline a coffee cup with the Pen: click for a corner, press and drag "
                       "for a curve, and click the first anchor to close the path. The Paths "
                       "panel lists it as the work path, and naming it saves it. Make "
                       "Selection turns the path into a selection, and with it inverted a "
                       "Black & White adjustment layer greys the counter while the cup keeps "
                       "its colour.\n\nPhoto: Carli Jean on Unsplash.",
        "tags": ["Doctored", "photo editing", "pen tool", "paths", "bezier", "selections",
                 "layer masks", "macOS"],
    },
}
