"""Free Transform and Warp: fit a photo onto a notebook's page, then bend it (issue #90).

The explainer draws the transform box, a corner pull and the warp grid (graphics/dr-transform.js);
the app beats then do each in Doctored through the demo driver.

Free Transform (Layer > Free Transform, EditorViewController+TransformSession.swift) opens a
session on the active layer: the canvas draws the box, its eight handles and the pivot, and owns
every click and key until Return commits or Escape cancels. What a press grabs
(`transformDrag`): a handle (8 screen points of slop), scaling with the opposite handle pinned
and Shift keeping the proportions (`LayerTransform.scaling`); with Command on a corner handle,
that corner alone (`distorting`); the ring up to 36 points outside a corner, turning about the
box's centre (`rotating`); the inside of the box, moving it. There is no skew drag. The options
bar's Angle, Scale X/Y and W/H (`transform.angle` and the rest) follow every drag. Return
commits the session as one "Transform Layer" step, a perspective resample once a corner has
moved (`commitTransformSession`). Only the move snaps here (8 points, View > Snap): its
bounding box stays 110 px clear of the canvas's top edge, and the corners' targets 55 px.

Layer > Warp... (PersistedWarpSheetController, a 420 pt sheet) edits a re-openable displacement
lattice over the layer's own rect: Columns and Rows (`warp-columns`, `warp-rows`, 3 by 3 by
default), Node (`warp-node`, "Row r, Column c", with " (moved)" once either value is not 0), Move
X and Move Y (`warp-dx`, `warp-dy`, canvas pixels), Sampler, Reset Nodes, Remove Warp
(`warp-clear`), Bake Warp, Cancel and Apply (`warp-apply`). The displaced lattice draws on the
canvas while the sheet is up; the bend itself shows after Apply, one "Warp Layer" step. The field
stays with the layer (`get_warp`), so the reopened sheet opens on its first moved node ("Row 2,
Column 2 (moved)", Move Y -100.0) with no pick, and Remove Warp clears it. Tab ends the field's
edit, which saves the node, retitles it " (moved)" and redraws the lattice. The core refuses a
cell past its non-folding bound: on this layer (1025 x 1107 px after the fit) a centre Move Y of
-150 keeps the sheet open with the range (-133.0 to 133.0), so the story types -100. The sheet is
centred over the window, which it dims, and covers the print's middle: of the grid only the top
row and the right column show beside it, so no line names the grid (the presenter question is
#135).

The photo is typewriter-desk.jpg (Dustin Lee on Unsplash), 4000 x 2667: a top-down wooden desk
with a typewriter, and an open notebook at the top right whose left page is a 587 x 957 px
rectangle turned 33 degrees, corners TL (3275, 55), TR (3767, 375), BR (3250, 1162) and BL
(2742, 850). The take places pug-print.jpg (pug-blanket.jpg cropped to the page's shape and
enlarged to 1017 x 1650) as the layer "Pug" at (1067, 417) before recording (`setup`), upright
and large over the desk's left half.

The gestures were worked out with LayerTransform's own arithmetic (`scaling`, `rotating`,
`moving`, `distorting`), in a 2400 x 1600 design scaled to the photo: Shift-drag the
bottom-right handle to 0.52 of the size (the top-left corner pinned), turn 25 degrees from 30
units outside the top-right corner, move the centre to the page's centre, then Command-drag each
corner 50-62 units onto the page's (about 21-26 points on screen at the fitted zoom, near
0.236). Checked over the MCP mirror in a background instance of a copy of the Release app,
2026-12-12: `distort_layer` of the Pug layer to the page's corners (0.16 s) lands the photo on
the page with a thin paper margin (the layer then 1025 x 1107 at (2742, 55)); `warp_layer` with
the centre node at dy -150 is refused ("its dy must be from -133.052 to 133.052"), and at -100
(0.55 s) lifts the middle of the photo, the pug and the blanket's stripes curving up; `get_warp`
reads the -100 back, and a clear leaves it null.
"""

SIZE = 1000
# The page's corners and the print's, in the 2400 x 1600 design (the photo's pixels x 0.6).
PAGE = [(1965, 33), (2260, 225), (1950, 697), (1645, 510)]           # TL TR BR BL
PRINT = (640, 250, 610, 990)                                          # x, y, w, h of "Pug"
BR_TO = (957, 765)            # Shift-drag of the bottom-right handle: 0.52 of the size
TURN_FROM, TURN_TO = (987, 220), (1091, 327)   # 30 units outside the top-right corner; 25 deg
MOVE_FROM, MOVE_TO = (799, 507), (1955, 366)   # the scaled box's centre to the page's centre
CORNERS = [(1920, 66), (2208, 200), (1990, 666), (1702, 532)]         # after the move
AWAY = (2000, 1000)           # empty planks below the notebook: the pointer rests off the print
# Just left of the page, on the planks: the warp beats' resting place, near enough the print
# that the before-and-after beat's focus (centred on it) holds the whole print at 2.2x.
BESIDE = (1640, 380)
# Captions beside the Warp sheet (420 pt wide, centred: 645-1275 of the video's 1920 columns),
# over the dimmed canvas on its left, as Sky Replacement's sheet beats do.
SHEET_CAPTION = {"x": -650, "y": 350, "width": 500}


def card(stage, title, footer, words):
    """A dr-transform overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall. `words` are the narration's words each step of the stage starts on
    (the builder's `mark_words`, from the voice's timestamps)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-transform", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the design is 2400 x 1600 and
    typewriter-desk.jpg is 4000 x 2667."""
    def at(x, y):
        return [round(x * width / 2400), round(y * height / 1600)]

    x, y, w, h = PRINT
    return [
        {
            "name": "Free Transform",
            "zoom": False,  # keep the desk and the notebook in the picture
            "say": "This pug photo belongs on the notebook's page. Choose Layer, Free "
                   "Transform.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"action": "move", "target": {"canvas": at(x + w / 2, y + h / 2)}, "glide": 1.0,
                 "settle": 0.1},
                {"cue": "the notebook's page", "lead": 0.4},
                {"action": "move", "target": {"canvas": at(*MOVE_TO)}, "glide": 1.0,
                 "settle": 0.1},
                {"cue": "Free", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "Free Transform"], "settle": 0.5},
                # Just past the bottom-right handle, so the arrow leaves it in sight.
                {"action": "move", "target": {"canvas": at(x + w + 20, y + h + 20)},
                 "glide": 1.0, "settle": 0.5},
            ],
            "tail": 1.0,
        },
        {
            "name": "Scale with Shift",
            "zoom": False,  # the box shrinks across a third of the canvas
            "chip": ("SHIFT", "⇧-drag keeps the proportions"),
            "say": "Shift-drag a corner to scale it down.",
            "steps": [
                {"cue": "Shift-drag", "lead": 0.4},
                {"action": "drag", "from": {"canvas": at(x + w, y + h)},
                 "to": {"canvas": at(*BR_TO)}, "modifiers": ["shift"], "seconds": 1.5,
                 "glide": 0.4, "settle": 0.5},
            ],
            "tail": 1.2,
        },
        {
            "name": "Rotate",
            "zoom": False,  # the box turns in place
            "say": "Drag just outside a corner to turn it.",
            "steps": [
                {"cue": "Drag just outside", "lead": 0.4},
                {"action": "drag", "from": {"canvas": at(*TURN_FROM)},
                 "to": {"canvas": at(*TURN_TO)}, "seconds": 1.3, "glide": 0.7, "settle": 0.5},
            ],
            "tail": 1.2,
        },
        {
            "name": "Move",
            "zoom": False,  # the box crosses the desk
            "say": "Drag inside to move it onto the page.",
            "steps": [
                {"cue": "Drag inside", "lead": 0.4},
                {"action": "drag", "from": {"canvas": at(*MOVE_FROM)},
                 "to": {"canvas": at(*MOVE_TO)}, "seconds": 1.5, "glide": 0.8, "settle": 0.3},
                {"action": "move", "target": {"canvas": at(*AWAY)}, "glide": 0.7, "settle": 0.2},
            ],
            "tail": 1.0,
        },
        {
            "name": "Pin the corners",
            "zoom": False,  # the focus below holds the page instead
            # Each pull is about 25 points: zoom on the page while the corners move.
            "focus": {"scale": 2.0, "beats": 1, "on": "presses"},  # drags, not strokes
            "chip": ("⌘", "⌘-drag moves one corner alone"),
            "say": "Command-drag each corner onto a corner of the page.",
            "steps": [
                {"cue": "Command-drag", "lead": 0.4},
            ] + [
                {"action": "drag", "from": {"canvas": at(*corner)}, "to": {"canvas": at(*page)},
                 "modifiers": ["cmd"], "seconds": 0.7, "glide": 0.5, "settle": 0.2}
                for corner, page in zip(CORNERS, PAGE)
            ] + [
                {"action": "move", "target": {"canvas": at(*AWAY)}, "glide": 0.7, "settle": 0.6},
            ],
            "tail": 1.0,
        },
        {
            "name": "Return commits",
            "zoom": False,  # keep the whole desk in the picture for Undo and Redo
            "say": "Press Return to commit, as one undo step. Undo shows where it started, and "
                   "Redo where it ended.",
            "steps": [
                {"cue": "Press Return", "lead": 0.2},
                {"action": "key", "keys": "return", "settle": 0.2,
                 "chip": {"text": "Return  ·  Transform Layer"}},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.3, "settle": 0.3},
                {"cue": "Undo shows", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: where it started"}},
                {"cue": "and Redo", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+z", "settle": 0.8,
                 "chip": {"text": "⇧⌘Z  ·  Redo: on the page"}},
            ],
            "tail": 1.6,
        },
        {
            "name": "Warp a node",
            "zoom": False,  # the sheet opens over the window
            "caption": SHEET_CAPTION,
            "say": "Now choose Layer, Warp. Pick the centre node, and type minus 100 in Move Y, "
                   "to move it up.",
            "steps": [
                {"cue": "Layer, Warp", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Warp…"], "settle": 0.2},
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 10, "expect": 0.4,
                 "settle": 0.2},
                {"cue": "Pick the centre node", "lead": 0.4},
                {"action": "choose", "target": {"id": "warp-node"}, "item": "Row 2, Column 2",
                 "glide": 0.8, "settle": 0.3},
                {"cue": "type minus 100", "lead": 0.5},
                # The field shows 0.0, and a click leaves the caret after it: select it first.
                {"action": "click", "target": {"id": "warp-dy"}, "glide": 0.6, "settle": 0.1},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": "-100", "rate": 10, "settle": 0.2},
                # Tab ends the edit (the sheet saves the node and the pop-up reads "Row 2,
                # Column 2 (moved)"); Return would press Apply.
                {"action": "key", "keys": "tab", "settle": 0.8},
            ],
            "tail": 0.8,
        },
        {
            "name": "Apply the warp",
            # The whole window: a focus zooms from its beat's start, so here it zoomed in on
            # the print while the sheet was still up and left the Apply click out of frame
            # (the 2026-12-12 re-take); the next beat's focus holds the bend instead.
            "zoom": False,
            "caption": SHEET_CAPTION,
            "say": "Apply, and the photo bends around that node.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"id": "warp-apply"}, "glide": 0.6, "settle": 0.1},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.6, "settle": 0.1},
                {"action": "move", "target": {"canvas": at(*AWAY)}, "glide": 0.8,
                 "settle": 1.2},
            ],
            "tail": 1.0,
        },
        {
            "name": "Before and after",
            "zoom": False,  # the focus below holds the photo instead
            "focus": {"scale": 2.2, "beats": 1, "on": "moves"},
            "caption": SHEET_CAPTION,
            # A 100 px lift on a 1107 px layer is plain only side by side, so Undo and Redo
            # flip between the two (take 1 showed the bend once, after the sheet's dimming).
            "say": "Undo and Redo show before and after.",
            "steps": [
                # The focus centres on this move's rest, and the keys wait for its zoom.
                {"action": "move", "target": {"canvas": at(*BESIDE)}, "glide": 0.8,
                 "settle": 0.4},
                {"cue": "Undo and Redo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 1.8,
                 "chip": {"text": "⌘Z  ·  before the warp"}},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0,
                 "chip": {"text": "⇧⌘Z  ·  after"}},
            ],
            "tail": 1.6,
        },
        {
            "name": "Still editable",
            "zoom": False,  # the sheet opens again
            "caption": SHEET_CAPTION,
            "say": "The warp stays editable. Reopen it, and the sheet opens on the moved node, "
                   "still at minus 100. Remove Warp takes it off.",
            "steps": [
                {"cue": "Reopen it", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Warp…"], "settle": 0.2},
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 10, "expect": 0.4,
                 "settle": 0.1},
                # The sheet opens on "Row 2, Column 2 (moved)" by itself: point at the pop-up's
                # arrows, clear of its title, with no pick.
                {"cue": "the moved node", "lead": 0.3},
                {"action": "move", "target": {"id": "warp-node", "at": [0.97, 0.5]},
                 "glide": 0.6, "settle": 0.2},
                # The field is right-aligned: rest on its empty left part, clear of -100.0.
                {"cue": "still at minus 100", "lead": 0.3},
                {"action": "move", "target": {"id": "warp-dy", "at": [0.12, 0.5]}, "glide": 0.5,
                 "settle": 0.4},
                {"cue": "Remove Warp", "lead": 0.4},
                {"action": "click", "target": {"id": "warp-clear"}, "glide": 0.6, "settle": 0.1},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.6, "settle": 0.1},
                {"action": "move", "target": {"canvas": at(*BESIDE)}, "glide": 0.8,
                 "settle": 1.2},
            ],
            "tail": 1.2,
        },
    ]


STORY = {
    "slug": "transform-warp",
    "format": "long",
    "pages": ["free-transform", "warp-dialog"],  # the public-docs/screens pages it belongs on
    "photo": "typewriter-desk.jpg",
    # MCP calls the take makes after opening the photo and before recording; a relative path
    # is in the photos folder (`setup`, DV-20).
    "setup": [{"tool": "place_image",
               "args": {"path": "pug-print.jpg", "name": "Pug", "x": 1067, "y": 417}}],
    "captions": True,
    "title": {
        "kicker": "LAYERS",
        "title": "Free Transform and Warp",
        "subtitle": "Scale, turn, move and pin a layer's corners, then bend it with a grid.",
    },
    "intro": "Free Transform reshapes a layer in one step, and Warp bends it. Here is how.",
    "explain": [
        {
            "name": "The box and its handles",
            "say": "Free Transform puts eight handles around a layer. Shift-drag a corner to "
                   "scale, drag just outside one to turn, and drag inside to move.",
            "overlays": [card("box", "LAYER ▸ FREE TRANSFORM  ·  ⌘T",
                              "THE LAYER IS UNTOUCHED UNTIL YOU COMMIT",
                              ["Shift-drag", "just outside", "drag inside"])],
        },
        {
            "name": "One corner at a time",
            "say": "Command-drag a corner, and it moves alone. Return makes the whole session "
                   "one undo step.",
            "overlays": [card("distort", "⌘-DRAG A CORNER  ·  RETURN",
                              "ESCAPE CANCELS THE WHOLE SESSION",
                              ["Command-drag", "Return"])],
        },
        {
            "name": "A grid that bends",
            "say": "Warp bends a layer through a grid of nodes, and stays editable.",
            "overlays": [card("warp", "LAYER ▸ WARP…",
                              "MOVE X AND MOVE Y SHIFT A NODE, IN CANVAS PIXELS",
                              ["grid of nodes", "stays editable"])],
            "tail": 1.2,  # the bent grid and the kept field hold for a moment
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Free Transform and Warp, in Doctored."},
    "youtube": {
        "title": "Free Transform and Warp in Doctored: scale, rotate, pin corners and bend",
        "description": "Fit a photo onto a notebook's page with Free Transform: Shift-drag a "
                       "corner to scale it, drag outside a corner to rotate it, drag inside to "
                       "move it, and Command-drag each corner to pin it in place. Return makes "
                       "the whole session one undo step. Then Layer > Warp bends the layer "
                       "through a grid of nodes, and the warp stays with the layer to reopen, "
                       "remove or bake.\n\nPhotos: Dustin Lee and Matthew Wiebe on Unsplash.",
        "tags": ["Doctored", "photo editing", "free transform", "warp", "distort", "rotate",
                 "scale", "macOS"],
    },
}
