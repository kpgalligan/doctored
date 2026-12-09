"""Layer Comps: two layouts of one poster saved as comps, then switched with Apply and the
arrows. A short quick tip (issue #90).

No explainer graphic: the window's list and the canvas show the idea. The take opens the photo
and adds two text layers over MCP before it records (`setup`): add_text_layer is the Type
tool's own commit, and the last one added, the title, is the active layer.

The app beats follow Window > Layer Comps... (EditorViewController.showLayerComps), which opens
LayerCompsWindowController's panel: a floating JobEscapePanel, titled
"Layer Comps — <document>", 500 x 452 pt with its title bar (take 1 found it built 470 wide
under its 500 pt minimum, opening 473 wide; it is now built at 500). Its table lists one
"<name>  ·  V P A" label per comp (the V P A badge is what the comp captures), above a status
line ("1 comp · 0 stale entries · 0 locked", singular since take 1) and the New…, Apply,
◀, ▶, Update, Options… and Delete buttons. New… runs LayerCompOptionsSheetController.runNew, an
app-modal card (ModalCardWindowController, which the driver centres over the window) titled New
Layer Comp: the name field (`layer-comp-name`, empty), a comment, the Visibility, Position and
Appearance boxes (all on) and Save Layer Comp (`layer-comp-apply`). Saving records each layer's
visibility, offset and appearance (opacity, blend mode and layer style), never pixels
(ImageDocument.saveLayerComp, one undo step, Save Layer Comp). Apply (or a double click)
applies the selected comp (applyLayerComp, one undo step, Apply Layer Comp); ◀ and ▶ apply the
comp before or after the last one applied (applyAdjacentLayerComp), and the table's selection
follows them (take 1 found it stayed on the comp selected before, which Update then re-recorded).

Take 1 (2026-12-06) also found the panel vanishing behind the document window each time the
New Layer Comp card closed: the card is app-modal, and closing it handed the key to the document
window. The panel now floats over the document window and takes the key back when its card
closes (frontAfterCard), so the row moves after each save show the new row.

The panel floats over the document window. The second layout is made in the window (the Layers
row, the Move tool's drag on the canvas, the Layers panel's OPACITY slider and an eye), and the
panel stays in front of the window's clicks (take 2 showed it for the run's posted clicks while
the two shared a level, since a posted event skips the window server's click-to-front), so the
third beat clicks New… again with no menu step; take 2 chose Window > Layer Comps… there to
bring back a panel that was already up. The second layout's first click goes to a Layers row,
which selects the title (already the active layer) and makes the window key, so the V key and
the drag that follow land whether or not that first click was passed through to the table.
`--plan` (2026-12-06): about 57 s with the menu step; take 2 ran 50 s.

The photo is rock-island.jpg (Mikkel Schmidt on Unsplash, picsum 913), 4522 x 3015: a pale blue
sky over the top two thirds, a reddish rock island in the middle (x 1750-2545, y 1717-2010), and
a deep blue sea from the horizon at y 2020 down. Navy reads on the sky and white on the sea.
Checked over MCP (add_text_layer, save_layer_comp, move_layers, set_layer_properties,
apply_layer_comp, render) in a background instance of a renamed copy of the Release app,
2026-12-06: the title "OPEN SEA" (Helvetica Neue, weight 9, 520 px, #0b2545) at (937, 420) has
bounds x 873-3650, y 356-1120, centred over the island; the line "AEGEAN SUMMER" (weight 5,
170 px, white) at (1523, 2420) has bounds x 1489-3034, y 2386-2657, centred on the sea. Moving
the title by (-700, 620) puts it at x 173-2950, y 976-1740, low on the left above the horizon;
at opacity 0.6 it reads as a faded navy, and with the line hidden the poster is the sky, the
title and the island. Each edit and each apply took 0.1-0.2 s over MCP and a render 0.2 s, so
no beat waits for work. The two comps' entries read back as recorded (V P A, no stale or locked
entry, nothing unrecorded), and the history read Save Layer Comp, Move Layer, Layer Properties
x2, Save Layer Comp, Apply Layer Comp x2.

Layout: the take records 1600 x 900 pt of content (`content`), as History does. The Layer Comps
panel (500 x 452 pt with its title bar) goes to the bottom right, against the window's right
edge, over the Layers panel's empty lower half (its three rows and OPACITY sit above y 320 pt).
The panel first opens against the window's right edge at the top of its panels column (or where
one was last left), so its menu step (settle 0) is followed at once by a `place`, which runs in the menu action's own pass (DemoRun.placeAtOnce). The view is zoom
0.18 (`view`): the photo spans about x 273-1087 and y 193-735 pt, clear of the panel, which
starts at x 1100. Captions go under the photo (CAPTION). The photo is opaque, so the fractional
zoom shows no checkerboard (#92).
"""

TITLE_TEXT = "OPEN SEA"
LINE_TEXT = "AEGEAN SUMMER"
# Made over MCP once the photo is open (`setup`): the line first, so the title, added last, is
# the active layer the Move tool drags.
LINE = {"text": LINE_TEXT, "font": "Helvetica Neue", "weight": 5, "size": 170,
        "color": "#ffffff", "x": 1523, "y": 2420}
TITLE = {"text": TITLE_TEXT, "font": "Helvetica Neue", "weight": 9, "size": 520,
         "color": "#0b2545", "x": 937, "y": 420}
FIRST, SECOND = "Poster", "Minimal"  # the two comps' names
PANEL = "Layer Comps — rock-island.jpg"
# The panel's top-left corner, as fractions of the 1600 x 900 pt content: 500 x 452 pt with its
# title bar, flush with the window's right edge and 2 pt above its foot (x 1100, y 446 pt).
PANEL_AT = [0.6875, 0.4956]
OPACITY = 0.6
# Under the photo (about x 328-1304 of the 1920 frame), clear of the panel, which starts at
# x 1320 and reaches the frame's foot.
CAPTION = {"x": -144, "y": 410, "width": 960}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (rock-island.jpg is 4522 x 3015); the
    points are designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 4522), round(y * height / 3015)]

    title = at(2261, 738)      # the title's middle, over the "N S"
    moved = at(1561, 1358)     # the same point after the drag of (-700, 620)
    sea = at(3300, 2700)       # over the sea, right of the line, left of the panel
    return [
        {
            "name": "Save a comp",
            "zoom": False,  # the panel, the card and the photo together
            "say": "Open Window, Layer Comps. Click New, and save it as Poster. A comp records "
                   "each layer's visibility, position and appearance.",
            "steps": [
                {"action": "move", "target": {"canvas": title}, "glide": 0.6, "settle": 0.1},
                {"cue": "Window, Layer Comps", "lead": 0.3},
                # The panel opens against the window's right edge and is set at the window's
                # bottom right in the menu action's own pass, before a frame shows it there.
                {"action": "menu", "path": ["Window", "Layer Comps…"], "settle": 0},
                {"action": "place", "window": PANEL, "at": PANEL_AT, "settle": 0.3},
                {"cue": "Click New", "lead": 0.3},
                {"action": "click", "target": {"button": "New…"}, "glide": 0.8, "settle": 0.2},
                # The New Layer Comp card is app-modal, centred over the window by the driver.
                {"action": "wait", "until": {"id": "layer-comp-name"}, "timeout": 10,
                 "expect": 0.3, "settle": 0.2},
                # The field is empty, so a click leaves the caret at its start.
                {"action": "click", "target": {"id": "layer-comp-name"}, "glide": 0.6,
                 "settle": 0.1},
                {"cue": "as Poster", "lead": 0.3},
                {"action": "type", "text": FIRST, "rate": 10, "settle": 0.2},
                {"action": "click", "target": {"id": "layer-comp-apply"}, "glide": 0.6,
                 "settle": 0.3},
                # To the new row, "Poster · V P A": V P A is what the comp captures.
                {"cue": "visibility", "lead": 0.4},
                {"action": "move", "target": {"row": FIRST}, "glide": 0.7, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 1.0,
        },
        {
            "name": "A second layout",
            "zoom": False,  # the canvas and the Layers panel are both in play
            # One sentence between each change and the next, so each holds near 2 s.
            "say": "Now change it. Select the title, and drag it lower with the Move tool. In "
                   "the Layers panel, lower its opacity, and click the eye to hide the line of "
                   "text.",
            "steps": [
                {"cue": "Select the title", "lead": 0.3},
                # The first click in the document window: it makes the window key, so the key
                # and the drag that follow land (the panel stays in front: take 2).
                {"action": "click", "target": {"row": TITLE_TEXT}, "glide": 0.9, "settle": 0.2},
                {"cue": "drag it lower", "lead": 0.5},
                {"action": "key", "keys": "v", "settle": 0.1,
                 "chip": {"text": "V  ·  Move tool"}},
                {"action": "drag", "from": {"canvas": title}, "to": {"canvas": moved},
                 "seconds": 1.2, "glide": 0.7, "settle": 0.4},
                {"cue": "lower its opacity", "lead": 0.3},
                # 1.0 -> 0.6: about 68 pt of the Layers panel's slider.
                {"action": "slide", "target": {"slider": "OPACITY"}, "value": OPACITY,
                 "seconds": 0.8, "settle": 0.3},
                # To the eye while "and click the eye" is spoken; the click lands on "hide".
                {"cue": "click the eye", "lead": 0.1},
                {"action": "move", "target": {"eye": LINE_TEXT}, "glide": 0.8, "settle": 0.1},
                {"cue": "hide the line", "lead": 0.2},
                {"action": "click", "target": {"eye": LINE_TEXT}, "glide": 0.1, "settle": 0.3},
                # Back over the photo while the result holds.
                {"action": "move", "target": {"canvas": sea}, "glide": 0.8, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 1.4,
        },
        {
            "name": "Save the second comp",
            "zoom": False,  # the panel and the card
            "say": "Back in the Layer Comps window, click New again, and save this one as "
                   "Minimal.",
            "steps": [
                {"cue": "Back in the Layer", "lead": 0.3},
                # The panel is in front but not key since the last beat's clicks in the document
                # window. A click in the list's empty foot (tables take a first click: History's
                # rows) makes it key, so New… is not a first click, which a push button in a
                # window that is not key may only take as activation.
                {"action": "click", "target": {"id": "layer-comps-table", "at": [0.5, 0.75]},
                 "glide": 0.8, "settle": 0.2},
                {"cue": "click New", "lead": 0.3},
                {"action": "click", "target": {"button": "New…"}, "glide": 0.6, "settle": 0.2},
                {"action": "wait", "until": {"id": "layer-comp-name"}, "timeout": 10,
                 "expect": 0.3, "settle": 0.1},
                {"action": "click", "target": {"id": "layer-comp-name"}, "glide": 0.5,
                 "settle": 0.1},
                {"cue": "as Minimal", "lead": 0.3},
                {"action": "type", "text": SECOND, "rate": 12, "settle": 0.2},
                {"action": "click", "target": {"id": "layer-comp-apply"}, "glide": 0.5,
                 "settle": 0.3},
                {"action": "move", "target": {"row": SECOND}, "glide": 0.5, "settle": 0.2},
            ],
            "caption": CAPTION,
            "tail": 1.2,
        },
        {
            "name": "Switch layouts",
            "zoom": False,  # the panel's buttons and the photo they change
            "say": "Select Poster and click Apply, and the whole layout comes back. The arrows "
                   "step through the list.",
            "steps": [
                {"cue": "Select Poster", "lead": 0.3},
                {"action": "click", "target": {"row": FIRST}, "glide": 0.7, "settle": 0.1},
                {"cue": "click Apply", "lead": 0.3},
                # The pointer rests on Apply while the title, the line and the opacity come back.
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.5, "settle": 0.2},
                {"cue": "The arrows", "lead": 0.2},
                # Poster was the last applied, so ▶ applies Minimal and ◀ Poster again; the
                # table's highlight follows each.
                {"action": "click", "target": {"button": "▶"}, "glide": 0.8, "settle": 2.0},
                {"action": "click", "target": {"button": "◀"}, "glide": 0.3, "settle": 0.3},
                # The steps outlast the line: hold the poster about 2 s before the outro.
                {"action": "wait", "seconds": 1.8},
            ],
            "caption": CAPTION,
        },
    ]


STORY = {
    "slug": "layer-comps",
    "format": "short",
    "pages": ["layer-comps-window"],  # the public-docs/screens pages it belongs on
    "photo": "rock-island.jpg",
    "captions": True,
    # The panel (452 pt tall) sits at the bottom right beside a photo at zoom 0.18; see the
    # docstring.
    "content": [1600, 900],
    "view": {"zoom": 0.18},
    # Run over MCP after the photo opens and before the recording starts (`setup`, DV-20).
    "setup": [{"tool": "add_text_layer", "args": LINE},
              {"tool": "add_text_layer", "args": TITLE}],
    "title": {
        "kicker": "LAYERS",
        "title": "Layer Comps",
        "subtitle": "Several layouts of one document, a click apart.",
    },
    "intro": "Layer comps keep several layouts in one document.",
    "explain": [],  # the window's list and the canvas explain themselves
    "beats": beats,
    "outro": {"say": "That's Layer Comps, in Doctored."},
    "youtube": {
        "title": "Layer Comps in Doctored",
        "description": "A quick tip: Window > Layer Comps saves the current layout of a "
                       "layered document as a comp, recording each layer's visibility, "
                       "position and appearance, never its pixels. Change the layout, save "
                       "another, then select a comp and click Apply to bring it back, or step "
                       "through the list with the arrow buttons.\n\nPhoto: Mikkel Schmidt on "
                       "Unsplash.",
        "tags": ["Doctored", "photo editing", "layer comps", "layers", "layout", "macOS"],
    },
}
