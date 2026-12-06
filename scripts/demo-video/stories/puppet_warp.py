"""Puppet Warp, as a quick tip: pin a motel sign's pole, drag the sign, and the pole bends
between the pins (issue #90).

The one explainer beat draws a meshed bar, two pins that hold it and a third dragged up while
the bar bends past the middle pin (graphics/dr-puppet.js, a drawn arc, not the solve).

Edit > Puppet Warp (EditorViewController.showPuppetWarp) opens an on-canvas session on the
active layer, with no sheet: PuppetWarpSession meshes the layer's opaque pixels (grown by
Expansion, 2 px) and draws the mesh and the pins over the canvas (ImageCanvasView+PuppetWarp).
A press inside the mesh adds a pin at the nearest mesh vertex, selects it and starts dragging
it (`press(at:)`), so one `drag` step both adds the sign's pin and moves it; every move
re-solves the pose as rigidly as it can and re-renders the layer's proxy (the layer itself for
a layer of at most 2048 px on its longest side). Show Mesh (`puppet.mesh`, an options-bar
checkbox) only stops drawing the mesh. Return, on the canvas, commits every pin as ONE undo
step named Puppet Warp (`commitPuppetWarp`); the options bar's Commit and Cancel sit behind its
More menu at a 1280 pt window, so the story presses Return.

The session meshes the whole layer, so a flat photo bends as one sheet. The take therefore
opens a prepared two-layer document, motel-sign.doctored (`document`, a builder key), made in
Doctored from motel-sign.jpg (Steven Lewis on Unsplash, picsum 451, 1545 x 1024: a weathered
MOTEL sign on a rust-red pole against a pale blue sky with wispy cloud) by `make_document`
below: the pole's TV antenna is filled away first (Select Subject leaves its thin elements
behind, and they showed in the sky once the sign moved), Select Subject and Layer via Copy put
the sign and pole on a layer named Sign (the active layer, content 382, 321, 844 x 703), and
the Background under it is filled by Content-Aware Fill over the grown selection, so the sky
shows where the pole used to stand. `photo` stays the JPEG, for its size and its credit.

Checked over MCP (`puppet_warp`, the same mesh and solve) in a background instance of the
Release app, 2026-12-06: the Sign layer meshes to 1222 vertices and 2184 triangles; pins at the
pole's foot (785, 1005) and middle (783, 840) with the sign's T box (770, 557) dragged to
(1000, 600) curve the lower pole up to the right and carry the sign level and whole, and each
warp commits in 0.16-0.17 s. Dragged left to (570, 600) instead, the sign tilted 20 degrees and
the pole crossed behind it; with no middle pin the bend runs down to the foot.

The captions sit at the top, centred over the canvas's empty sky below the menu chip and clear
of the Layers panel: the default bar (910-990 of 1080 lines) covers the pole's foot and its pin
at the fitted zoom. The pins' beat zooms 1.6x on its clicks, where the top caption would cover
the sign, so its caption sits low on the right, over sky in both the fitted and zoomed frames.

Canvas points are designed in the 1545 x 1024 photo's pixels and scaled to the photo given.
"""

FOOT = (785, 990)    # the pole's foot, inside its mesh, above the canvas's bottom edge
MIDDLE = (783, 840)  # halfway up the pole, below the sign
SIGN = (770, 560)    # the T box, in front of the pole
BENT = (1000, 600)   # where the sign's pin is dragged: up and to the right of the foot
AWAY = (300, 300)    # empty sky at the left: the pointer rests here so the bend is not under it
ASIDE = (880, 930)   # sky right of the pinned pole: the pointer leaves both pins in sight
CAPTION = {"x": -180, "y": -280, "width": 1100}
PIN_CAPTION = {"x": 450, "y": 150, "width": 700}

# make_document's shapes, in the photo's pixels: a polygon round the antenna less the pole, and
# the Background pass's wider polygon and the wire hanging under the O box.
ANTENNA = [(545, 122), (592, 122), (735, 186), (905, 254), (1050, 356), (1050, 392),
           (995, 419), (860, 426), (802, 452), (745, 460), (722, 452), (698, 418), (672, 378),
           (658, 332), (652, 272), (636, 214), (545, 158)]
POLE = [(748, 326), (797, 326), (797, 482), (748, 482)]
ANTENNA_WIDE = [(540, 115), (600, 115), (740, 180), (910, 248), (1058, 352), (1058, 400),
                (1000, 440), (860, 450), (800, 470), (740, 470), (715, 460), (690, 420),
                (665, 380), (650, 332), (645, 272), (628, 218), (540, 165)]
WIRE = [(575, 685), (675, 685), (675, 800), (575, 800)]


SIZE = 1000


def card(title, footer, words):
    """A dr-puppet overlay centred on the 1920 x 1080 frame: the mesh draws, two pins drop and
    a third is dragged up, on the narration's `words` (the builder's `mark_words`). Its box is
    size + 52 wide and 0.62 size + 111 tall, raised 60 lines so the explainer's two-line
    caption (from line 884) leaves its footer in sight."""
    height = SIZE * 0.62 + 111
    props = {"title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2 - 60}
    return {"name": "dr-puppet", "props": props, "mark_words": words}


def make_document(client, photo, out):
    """Makes motel-sign.doctored from motel-sign.jpg over MCP (scripts/mcp_client.py's
    Client, on an owned instance): Content-Aware Fill takes 0.8 s for the antenna and 3.1 s
    for the sky under the sign."""
    def polygon(points, mode="replace"):
        client.call("select_polygon", document_id=doc, points=[list(p) for p in points],
                    mode=mode)

    doc = client.open(photo)
    polygon(ANTENNA)
    polygon(POLE, "subtract")
    client.call("content_aware_fill", document_id=doc)
    client.call("select_subject", document_id=doc)
    client.call("layer_via_copy", document_id=doc)
    client.call("set_layer_properties", document_id=doc, layer=1, name="Sign")
    client.call("set_active_layer", document_id=doc, index=0)
    client.call("modify_selection", document_id=doc, operation="grow", radius=12)
    polygon(ANTENNA_WIDE, "add")
    polygon(WIRE, "add")
    client.call("content_aware_fill", document_id=doc)
    client.call("deselect", document_id=doc)
    client.call("set_active_layer", document_id=doc, index=1)
    client.call("save_copy", document_id=doc, path=str(out))
    client.call("close_document", document_id=doc, discard_changes=True)


def beats(width, height):
    """The app beats, for a photo of this size in pixels (motel-sign.jpg is 1545 x 1024)."""
    def at(x, y):
        return [round(x * width / 1545), round(y * height / 1024)]

    return [
        {
            "name": "Open Puppet Warp",
            "zoom": False,  # keep the whole sign and pole in the picture
            "say": "This sign is on a layer of its own, above the sky. Choose Edit, Puppet Warp, "
                   "and a mesh covers it.",
            "steps": [
                {"action": "wait", "seconds": 0.5},
                {"action": "move", "target": {"canvas": at(*SIGN)}, "glide": 1.2,
                 "settle": 0.2},
                {"cue": "Puppet Warp,", "lead": 0.3},
                {"action": "menu", "path": ["Edit", "Puppet Warp"], "settle": 0.6},
                {"cue": "a mesh covers", "lead": 0.2},
                # Down the pole to its foot, where the first pin goes.
                {"action": "move", "target": {"canvas": at(*MIDDLE)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 0.8,
            "caption": CAPTION,
        },
        {
            "name": "Pin the pole",
            "zoom": False,
            "say": "Click to add pins. Two pins on the pole hold it in place.",
            "steps": [
                {"cue": "Click to add pins", "lead": 0.3},
                {"action": "click", "target": {"canvas": at(*FOOT)}, "glide": 0.9,
                 "settle": 0.5},
                {"cue": "hold it", "lead": 0.6},
                {"action": "click", "target": {"canvas": at(*MIDDLE)}, "glide": 0.8,
                 "settle": 0.4},
                {"action": "move", "target": {"canvas": at(*ASIDE)}, "glide": 0.6,
                 "settle": 0.2},
            ],
            "tail": 1.0,
            # The 4 pt pins are small at 1080p; the beat's pins are clicks, not strokes.
            "focus": {"scale": 1.6, "beats": 1, "on": "presses"},
            "caption": PIN_CAPTION,
        },
        {
            "name": "Bend it",
            "zoom": False,  # the drag carries the sign across the photo
            "say": "Now drag the sign. The pole bends between the pins, and the sign keeps "
                   "its shape. Uncheck Show Mesh to see it clearly.",
            "steps": [
                {"cue": "drag the sign", "lead": 0.5},
                # The press adds the sign's pin; the drag moves it, and the pose follows.
                {"action": "drag", "from": {"canvas": at(*SIGN)}, "to": {"canvas": at(*BENT)},
                 "seconds": 2.0, "glide": 0.8, "settle": 0.6},
                {"cue": "Uncheck Show Mesh", "lead": 0.4},
                {"action": "click", "target": {"id": "puppet.mesh"}, "state": False,
                 "glide": 1.0, "settle": 0.4},
                {"action": "move", "target": {"canvas": at(*AWAY)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 1.4,
            "caption": CAPTION,
        },
        {
            "name": "Commit",
            "zoom": False,  # keep the whole photo in the picture
            "say": "Press Return to commit, as one undo step. Undo shows the straight pole, "
                   "and Redo bends it again.",
            "steps": [
                {"cue": "Press Return", "lead": 0.2},
                {"action": "key", "keys": "return", "settle": 1.0,
                 "chip": {"text": "Return  ·  Commit"}},
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: the straight pole"}},
                # On "bends", not "and Redo": the straight pole then holds about 2 s.
                {"cue": "bends it again", "lead": 0.3},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0,
                 "chip": {"text": "⇧⌘Z  ·  Redo: Puppet Warp"}},
            ],
            "tail": 1.6,
            "caption": CAPTION,
        },
    ]


STORY = {
    "slug": "puppet-warp",
    "format": "short",
    "pages": ["puppet-warp"],
    "photo": "motel-sign.jpg",           # its size and its credit
    "document": "motel-sign.doctored",   # what the take opens: the sign on a layer of its own
    "make_document": make_document,      # how the builder makes it when it is missing
    "captions": True,
    "title": {
        "kicker": "EDIT",
        "title": "Puppet Warp",
        "subtitle": "Pin a layer, drag a pin, and the rest bends around it.",
    },
    "intro": "Puppet Warp bends a layer with pins. Here is how.",
    "explain": [
        {
            "name": "Pins on a mesh",
            "say": "A mesh covers the layer's pixels. Pins hold the mesh where they sit, and when "
                   "you drag one, the rest bends around the others, as rigidly as it can.",
            "overlays": [card("PUPPET WARP", "EDIT ▸ PUPPET WARP", ["mesh", "Pins", "drag one"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Puppet Warp, in Doctored."},
    "youtube": {
        "title": "Bend a layer with pins: Puppet Warp in Doctored",
        "description": "A quick tip: Edit ▸ Puppet Warp covers a layer's pixels with a mesh. "
                       "Click to add pins, drag one, and the mesh bends around the others as "
                       "rigidly as it can. Here two pins hold a motel sign's pole while a "
                       "third carries the sign, and Return commits the bend as one undo "
                       "step.\n\nPhoto: Steven Lewis on Unsplash.",
        "tags": ["Doctored", "photo editing", "puppet warp", "warp", "bend", "pins", "macOS"],
    },
}
