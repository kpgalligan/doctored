"""Shape layers: a rounded rectangle styled in the options bar, dragged out on a photo, then
reopened by a double-click on the shape itself and changed. A short quick tip (issue #90).

The Rectangle tool is the rail's shape slot (`{"tool": "shapeRect"}`, Tools > Rectangle, key U;
the slot groups Rectangle, Ellipse and Line, and Rectangle is its member on a take's fresh
preferences). Its options bar (EditorViewController+ToolOptions.shapeClusters) holds the Fill
well (`shape.fill`), the Stroke well (`shape.stroke`) with the stroke weight beside it
(`shape.weight`, a field in px, 0-200), Radius (`shape.radius`, 0-500, rectangles only) and
three pop-ups labelled Corners, Dash and Align: the corner style (`shape.cornerstyle`: Miter,
Round, Bevel), the dash pattern (`shape.dash`: Solid, Dashed, Dotted) and the stroke's alignment
(`shape.alignstroke`). The first line names the Dash pop-up by its label. The two wells open the
Color Picker sheet; the story keeps the house fill and stroke, the store's defaults
(ToolOptions.ShapeToolOptions: fill #C96F4A, stroke #E8E2D4), which read well on the blue water.
The fields size to their widest value with its unit (OptionFieldControl), so "120 px" shows whole.

A drag on the canvas (ImageCanvasView's shape mouse handlers) previews the shape in its place in
the stack and, on release, commits it (EditorViewController+Shapes.commitNewShapeLayer): a new
layer above the active one, named Rectangle (ShapeLayer.layerName) and made active, whose pixels
are drawn from the description kept in the layer (kind, box, fill, stroke, weight, radius, join,
dash, alignment), as one undo step, Add Rectangle Layer. Its Layers row shows the shape badge on
its thumbnail and the kind line "shape".

A Shape-tool double-click inside the active shape layer's box (ImageCanvasView.mouseDown's second
press -> onShapeDoubleClick -> EditorViewController+ShapeReopen.shapeToolDoubleClicked, which
tests the box the reopen draws) reopens it and drops the anchor the first press set, so no new
shape starts: the options bar takes the layer's own style, the layer stays in its place in the
stack, re-rendered as the box changes, in a box with eight handles 8 pt outside its stroke
(ShapeToolPreview.chromeQuad), so the corners and the dots stay in view; a handle drag re-boxes it
(carrying the press's offset to the box's own corner), a bar change restyles it, and a click away
on the canvas commits (commitShapeEditSession: one Edit Shape Layer step, drawn again from the
description). The same reopen is on the Layers row's and its thumbnail's double-click, the row
menu's Edit Shape and Layer > Edit Shape (LayerSourceEditor); the take shows the canvas door, the
one under the pointer, and the beat's chip names the tool it needs.

The photo is jellyfish-blue.jpg (Lance Anderson on Unsplash, picsum 581), 2509 x 1672: blue
jellyfish trailing tentacles through pale water that deepens to blue at the foot, with open water
right of centre (about x 0.45-0.85, y 0.5-0.8). Checked over MCP in a background instance of a
renamed copy of the Release app, 2026-12-06 and again 2026-12-12 (add_shape_layer and
edit_shape_layer, the description and renderer the tool commits; save_copy renders): the default
terracotta fill with a 14 px cream stroke, radius 40, at (1300, 900) 800 x 350 sits in the open
water, clear of every jellyfish; dotted reads as round cream dots at 14 px (dashed as short
bars); re-boxed to (1150, 900) 950 x 450 at radius 120 it is still clear of the tentacles on both
sides. The add and each edit take well under 0.1 s, so nothing is waited for.

Take 1 (2026-12-06) ran clean; the last move then went below the redrawn box rather than on it,
and take 3 pointed at the new row's eye rather than its kind line, whose arrow hid the word
"shape". Takes 1-3 reopened the layer from its Layers row (then the only door), drew the edit box
on the shape's own corners, so radius 40 read square once reopened, and went to 90 for a Radius
field that clipped "120 px" to "120 p". The re-record (prepared 2026-12-12) reopens from the
canvas, goes to 120 and aims the corner handle where the box now draws it.

Retakes run in the same launch and the shape options persist, so the first beat types every
value it shows (14, 40) and picks Dotted, whatever the last attempt left.
"""

WEIGHT = "14"      # px: about 5 pt of stroke at the fitted zoom (a 2 px stroke vanishes)
RADIUS = "40"      # px, the first rectangle's corners
ROUNDER = "120"    # px, the reopened rectangle's corners
DASH = "Dotted"    # round dots at 14 px; Dashed reads as short bars


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the points are designed in
    jellyfish-blue.jpg's 2509 x 1672 pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 2509), round(y * height / 1672)]

    water = at(1700, 1080)     # the open water the rectangle goes into, inside the drawn box
    top_left = at(1300, 900)   # the drag: the box's corners
    bottom_right = at(2100, 1250)
    # The reopened box's bottom-left handle as drawn: outside the shape's raster bound (9 px of
    # padded stroke, ShapeLayer.sourceRect at 14 px centred) by 8 pt, about 25 px at the fitted
    # zoom (~0.32 since Fit clears the zoom pill: the 1280 x 720 window's canvas well is about
    # 907 x 640 pt, and the pill's band leaves (640 - 108) / 1672), so about 34 px out on each
    # axis from the corner at (1300, 1250). A handle answers within 8 pt (about 25 px) either way.
    handle = at(1266, 1284)
    # Where that handle is dragged: the same 150 x 100 move, which the grab offset carries to the
    # box's own corner, so it is 950 x 450 from the same top right (its foot about y 0.81, above
    # a two-line caption at the fitted zoom).
    grown = at(1116, 1384)
    away = at(620, 1180)       # a click away from the box, in the water left of it
    rest = at(1650, 1440)      # where the pointer rests at the end: below the grown box's foot

    return [
        {
            "name": "The Rectangle tool",
            # The options bar and the rail: keep the whole window, the bar reads at 1080p.
            "zoom": False,
            # Each cue's steps take about a second (a glide, a click, two typed digits, Return),
            # so the line leaves a few words between cues for them.
            "say": "Here's a photo with open water. Choose the Rectangle tool. The options bar "
                   "holds its fill and stroke. Make the stroke 14 pixels, set Dash to Dotted, "
                   "and round the corners to 40.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "open water", "lead": 0.3},
                {"action": "move", "target": {"canvas": water}, "glide": 0.9, "settle": 0.2},
                {"cue": "Rectangle tool", "lead": 0.3},
                {"action": "click", "target": {"tool": "shapeRect"}, "settle": 0.5},
                {"cue": "fill and stroke", "lead": 0.3},
                {"action": "move", "target": {"id": "shape.fill"}, "glide": 0.6, "settle": 0.15},
                {"action": "move", "target": {"id": "shape.stroke"}, "glide": 0.35,
                 "settle": 0.2},
                {"cue": "14 pixels", "lead": 0.4},
                # A click leaves the caret after the old value (STYLE.md): select it, then type.
                # Return commits the field and hands the keys back to the canvas.
                {"action": "click", "target": {"id": "shape.weight"}, "glide": 0.4,
                 "settle": 0.1},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": WEIGHT, "rate": 10, "settle": 0.1},
                {"action": "key", "keys": "return", "settle": 0.2},
                {"cue": "set Dash", "lead": 0.3},
                {"action": "choose", "target": {"id": "shape.dash"}, "item": DASH, "glide": 0.5,
                 "settle": 0.2},
                {"cue": "round the corners", "lead": 0.3},
                {"action": "click", "target": {"id": "shape.radius"}, "glide": 0.5,
                 "settle": 0.1},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": RADIUS, "rate": 10, "settle": 0.1},
                {"action": "key", "keys": "return", "settle": 0.3},
                # Off the field, so the held bar reads "40 px" whole (take 1 of the re-record
                # rested on its unit), and into the water the drag starts from.
                {"action": "move", "target": {"canvas": water}, "glide": 0.6, "settle": 0.2},
            ],
            "tail": 0.8,
        },
        {
            "name": "Drag it out",
            "zoom": False,  # the drag and the new Layers row together
            "say": "Drag on the photo, and the rectangle lands on a shape layer of its own.",
            "steps": [
                {"cue": "Drag on the photo", "lead": 0.3},
                {"action": "move", "target": {"canvas": top_left}, "glide": 0.7, "settle": 0.2},
                {"action": "drag", "from": {"canvas": top_left}, "to": {"canvas": bottom_right},
                 "seconds": 1.3, "settle": 0.6},
                {"cue": "a shape layer", "lead": 0.3},
                # The new row's eye: {"row"} aims at the kind line, and take 2's arrow hid the
                # word "shape" the line is about.
                {"action": "move", "target": {"eye": "Rectangle"}, "glide": 0.9,
                 "settle": 0.6},
            ],
            "tail": 1.6,  # hold the drawn rectangle 2 s
        },
        {
            "name": "Edit it later",
            "zoom": False,  # the options bar and the box at once
            # The reopen needs a shape tool and the shape's layer active: both hold here, and the
            # chip says so for a viewer who comes back to a shape later.
            "chip": ("EDIT LATER", "Double-click it with a shape tool"),
            "say": "It stays editable. Double-click the shape, and its handles come back. "
                   "Round the corners more, and drag a corner to make it bigger.",
            "steps": [
                {"cue": "Double-click the shape", "lead": 0.3},
                # Inside the box: the first press only sets an anchor, the second reopens the
                # layer and drops it (no new shape), and the release leaves the session open.
                {"action": "click", "target": {"canvas": water}, "count": 2, "glide": 0.8,
                 "settle": 0.9},
                {"cue": "Round the corners", "lead": 0.3},
                {"action": "click", "target": {"id": "shape.radius"}, "settle": 0.1},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": ROUNDER, "rate": 8, "settle": 0.1},
                {"action": "key", "keys": "return", "settle": 0.6},
                {"cue": "drag a corner", "lead": 0.3},
                {"action": "move", "target": {"canvas": handle}, "glide": 0.9, "settle": 0.2},
                {"action": "drag", "from": {"canvas": handle}, "to": {"canvas": grown},
                 "seconds": 1.2, "settle": 0.6},
            ],
            "tail": 1.4,  # hold the reopened box with its handles
        },
        {
            "name": "Click away to finish",
            "zoom": False,  # keep the whole rectangle and its row in the picture
            # The reopened shape already shows in its place in the stack, re-rendered as the box
            # and the bar change, so the click away changes only the chrome (gone) and the
            # row's thumbnail; the line says what stays, not that it is drawn again.
            "say": "Click away to finish. The layer keeps its new settings, and stays editable.",
            "steps": [
                {"cue": "Click away", "lead": 0.3},
                {"action": "click", "target": {"canvas": away}, "settle": 0.8},
                {"cue": "stays editable", "lead": 0.2},
                {"action": "move", "target": {"canvas": rest}, "glide": 0.9, "settle": 0.4},
            ],
            "tail": 2.2,  # hold the result before the outro
        },
    ]


STORY = {
    "slug": "shapes",
    "format": "short",
    "pages": ["shape-edit"],  # the public-docs/screens pages it belongs on
    "photo": "jellyfish-blue.jpg",
    "captions": True,
    "title": {
        "kicker": "SHAPES",
        "title": "Shape Layers",
        "subtitle": "Draw a shape, style it, and edit it any time.",
    },
    "intro": "The shape tools draw rectangles, ellipses and lines that stay editable. Here's "
             "how.",
    "explain": [],  # the reopened box explains it, in the third beat
    "beats": beats,
    "outro": {"say": "That's shape layers, in Doctored."},
    "youtube": {
        "title": "Shape layers in Doctored: draw, style and edit shapes",
        "description": "A quick tip: choose the Rectangle tool, set the stroke weight, dash "
                       "pattern and corner radius in the options bar, and drag on a photo. "
                       "The rectangle lands on a shape layer of its own that stays editable: "
                       "double-click the shape with a shape tool to bring back its handles, "
                       "round the corners more, drag a corner to resize it, and click away to "
                       "finish."
                       "\n\nPhoto: Lance Anderson on Unsplash.",
        "tags": ["Doctored", "photo editing", "shapes", "shape layers", "rectangle tool",
                 "vector shapes", "macOS"],
    },
}
