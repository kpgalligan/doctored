"""Shape layers: a rounded rectangle styled in the options bar, dragged out on a photo, then
reopened from the Layers panel and changed. A short quick tip (issue #90).

The Rectangle tool is the rail's shape slot (`{"tool": "shapeRect"}`, Tools > Rectangle, key U;
the slot groups Rectangle, Ellipse and Line, and Rectangle is its member on a take's fresh
preferences). Its options bar (EditorViewController+ToolOptions.shapeClusters) holds the Fill
well (`shape.fill`), the Stroke well (`shape.stroke`) with the stroke weight beside it
(`shape.weight`, a field in px, 0-200), Radius (`shape.radius`, 0-500, rectangles only) and
three pop-ups labelled Corners, Dash and Align: the corner style (`shape.cornerstyle`: Miter,
Round, Bevel), the dash pattern (`shape.dash`: Solid, Dashed, Dotted) and the stroke's alignment
(`shape.alignstroke`). At 8 bits the two wells open the macOS Colors panel, which the driver
cannot reach (#156 covers the two pickers), so the story keeps the house fill and stroke, the
store's defaults (ToolOptions.ShapeToolOptions: fill #C96F4A, stroke #E8E2D4).

A drag on the canvas (ImageCanvasView's shape mouse handlers) previews the shape and, on release,
commits it (EditorViewController+Shapes.commitShapeLayer): a new layer above the active one,
named Rectangle (ShapeLayer.layerName), whose pixels are drawn from the description kept in the
layer (kind, box, fill, stroke, weight, radius, join, dash, alignment), as one undo step, Add
Rectangle Layer. A double-click on the layer's row in the Layers panel
(LayersPanelViewController.rowDoubleClicked -> editLayerSource -> editShapeLayer) reopens it: the
options bar takes the layer's own style, the layer stays in its place in the stack, re-rendered as
the box changes, in a box with eight handles just outside its stroke; a handle drag re-boxes it, a
bar change restyles it, and a click away on the canvas commits (commitShapeEditSession: one Edit
Shape Layer step, drawn again from the description).

The double-click is on `{"row": name}` (DV-21): a Layers row by its layer name, aimed at its kind
line ("shape", `LayerCellView.kindLabel`), which takes no clicks, so the table gets both presses
and sends its double action. The name field renames on a click, so it does not reopen it; the
thumbnail's double-click, Layer > Edit Shape, the row menu's Edit Shape and a Shape-tool
double-click on the box reopen it too (LayerSourceEditor, EditorViewController+ShapeReopen).

The photo is jellyfish-blue.jpg (Lance Anderson on Unsplash, picsum 581), 2509 x 1672: blue
jellyfish trailing tentacles through pale water that deepens to blue at the foot, with open water
right of centre (about x 0.45-0.85, y 0.5-0.8). Checked over MCP in a background instance of a
renamed copy of the Release app, 2026-12-06 (add_shape_layer and edit_shape_layer, the
description and renderer the tool commits; save_copy renders): the default terracotta fill with a
14 px cream stroke, radius 40, at (1300, 900) 800 x 350 sits in the open water, clear of every
jellyfish; dotted reads as round cream dots at 14 px (dashed as short bars); re-boxed to (1150,
900) 950 x 450 at radius 120 it is still clear of the tentacles on both sides. The add took
0.09 s and each edit 0.06 s, so nothing is waited for.

Take 1 (2026-12-06) ran clean, with two changes after it: the Radius field is too narrow for a
three-digit value ("120 p", reported), so the reopened corners go to 90; and the last move rests
the pointer below the redrawn box rather than on it. Take 2 pointed at the new row with
{"row"}, whose arrow covered the word "shape", so take 3 points at the row's eye again.

Retakes run in the same launch and the shape options persist, so the first beat types every
value it shows (14, 40) and picks Dotted, whatever the last attempt left.
"""

WEIGHT = "14"      # px: about 5 pt of stroke at the fitted zoom (a 2 px stroke vanishes)
RADIUS = "40"      # px, the first rectangle's corners
ROUNDER = "90"     # px, the reopened rectangle's corners (two digits: "120 px" shows "120 p")
DASH = "Dotted"    # round dots at 14 px; Dashed reads as short bars


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the points are designed in
    jellyfish-blue.jpg's 2509 x 1672 pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 2509), round(y * height / 1672)]

    water = at(1700, 1080)     # the open water the rectangle goes into
    top_left = at(1300, 900)   # the drag: the box's corners
    bottom_right = at(2100, 1250)
    # The reopened box's bottom-left handle as drawn: outside the shape's raster bound (9 px of
    # padded stroke, ShapeLayer.sourceRect at 14 px centred) by 8 pt, about 23 px at the fitted
    # zoom (~0.34), so about 32 px out on each axis from the corner at (1300, 1250).
    handle = at(1268, 1282)
    # Where that handle is dragged: the same 150 x 100 move, which the grab offset carries to the
    # box's own corner, so it is still 950 x 450 from the same top right (its foot about y 0.81,
    # above a two-line caption at the fitted zoom).
    grown = at(1118, 1382)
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
                   "holds its fill and stroke. Make the stroke 14 pixels and dotted, and round "
                   "the corners to 40.",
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
                {"cue": "dotted", "lead": 0.3},
                {"action": "choose", "target": {"id": "shape.dash"}, "item": DASH, "glide": 0.5,
                 "settle": 0.2},
                {"cue": "round the corners", "lead": 0.3},
                {"action": "click", "target": {"id": "shape.radius"}, "glide": 0.5,
                 "settle": 0.1},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": RADIUS, "rate": 10, "settle": 0.1},
                {"action": "key", "keys": "return", "settle": 0.4},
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
            "zoom": False,  # the Layers row, the options bar and the box at once
            "chip": ("EDIT LATER", "Double-click the shape layer"),
            "say": "It stays editable. Double-click the layer, and its handles come back. "
                   "Round the corners more, and drag a corner to make it bigger.",
            "steps": [
                {"cue": "Double-click the layer", "lead": 0.3},
                {"action": "click", "target": {"row": "Rectangle"}, "count": 2,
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
            "name": "Drawn again",
            "zoom": False,  # keep the whole rectangle and its row in the picture
            "say": "Click away, and it is drawn again from its new settings.",
            "steps": [
                {"cue": "Click away", "lead": 0.3},
                {"action": "click", "target": {"canvas": away}, "settle": 0.8},
                {"cue": "drawn again", "lead": 0.2},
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
                       "double-click the layer to bring back its handles, round the corners "
                       "more, drag a corner to resize it, and click away to draw it again."
                       "\n\nPhoto: Lance Anderson on Unsplash.",
        "tags": ["Doctored", "photo editing", "shapes", "shape layers", "rectangle tool",
                 "vector shapes", "macOS"],
    },
}
