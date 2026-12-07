"""Blend modes and a clipping mask: a pink fill layer over the van, put through Multiply, Screen,
Overlay, Soft Light and Color from the Layers panel's blend mode menu, then clipped to a cut-out
of the van so only the van stays pink. A short quick tip (issue #90).

No explainer graphic: each mode's change is on the whole photo, and the line names what it does.
The setup (MCP, before the recording) makes the stack: Select Subject and Layer Via Copy give a
"Van" layer of the van alone (a 0.2-0.6 s Vision pass; its edge follows the body, roof and
tyres; Select Subject needs no catalogue model, so the story sets no "models"),
and add_fill_layer puts a solid "Color Fill" layer (PINK) over it, active, in Normal. The fill
starts hidden, so the take opens on the photo and the first beat shows it with its eye
(`{"eye": "Color Fill"}`, DV-13): a Show Layer step, and the whole frame turns pink.

The blend mode menu is the NSPopUpButton at the top of the Layers tab
(LayersPanelViewController.blendPopup; its items are DrBlendMode.blendModeGroups' display names,
"Multiply", "Screen", "Overlay", "Soft Light", "Color"); a choice runs blendChanged, one "Layer
Blend Mode" undo step for the selected layers. It has no identifier, so the story names it
`{"id": "layers.blendMode"}`, the id this storyboard asks the Layers panel to set (a driver
need). `choose` draws the click on it and picks the item without opening its menu (DV-13).
Layer > Create Clipping Mask (EditorViewController.toggleClippingMask, Option-Command-G, retitled
Release Clipping Mask once the layer is clipped) clips the active layer to the first entry below
it among its siblings (clippingBaseBelowActiveLayer), here Van; the fill then shows only through
Van's pixels, and its row gains a "↳" and an indent (LayerCellView.clipLabel).

The photo is blue-van.jpg (Kyle Szegedi on Unsplash, picsum 655), 2000 x 1125: a turquoise van
with a white roof (y 200-362) and dark windows, black tyres, in front of near-black leaves, on a
dark road. Checked over MCP in a background instance of a renamed copy of the Release app,
2026-12-06 (the setup above, set_layer_properties blend_mode, set_layer_clipped, render), with
pink, amber and violet fills; pink shows each mode best:
- Normal: a flat pink frame. Multiply: the white roof turns pink, the turquoise goes navy, the
  leaves stay black. Screen: everything paler, the leaves and road pink, the roof white.
  Overlay: black and white kept, the van a deeper blue with pink in its pale patches, the
  leaves dark red. Soft Light: the same, gentler. Color: the whole photo pink in the photo's
  own light and shade.
- Clipped in Color: only the van is pink, its rust and shading kept; the leaves, road and the
  orange leaves on the tarmac are back as they were.
- Each blend change took 0.04-0.06 s, the clip 0.06 s and each 900 px render about 0.1 s, so
  every change shows on the next frame.

Layout: the default 1280 x 720 pt content (no sheet opens), the photo fitted. The blend mode
menu sits at the top right of the frame, so the mode beats take "zoom": False to keep the whole
photo in the picture. Each mode is held at least 2 s by the line between its cue and the next.
"""

PINK = "#E8467C"
BLEND = {"id": "layers.blendMode"}  # the Layers panel's blend mode menu (DV-22)


def chip(mode):
    """The mode a choose step picks, over the canvas's top-left while it holds: at 1080p the
    menu's own 13 pt title is small."""
    return {"label": "BLEND MODE", "text": mode}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (blue-van.jpg is 2000 x 1125)."""
    def at(x, y):
        return [round(x * width / 2000), round(y * height / 1125)]

    van = at(980, 600)       # the van's side, below the windows
    roof = at(1000, 290)     # the white roof
    leaves = at(1800, 200)   # near-black leaves, top right

    def choose(mode, glide=0.8):
        return {"action": "choose", "target": BLEND, "item": mode, "glide": glide,
                "settle": 0.2, "chip": chip(mode)}

    return [
        {
            "name": "A fill layer",
            "zoom": False,  # the whole photo and the panel's top
            # The take opens on the photo with the fill hidden: shown at once, the first frame
            # after the title would be flat pink, and the photo never seen.
            "say": "A pink fill layer sits above the photo. Show it, and it covers everything. "
                   "Its blend mode, at the top of the Layers panel, is Normal.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"cue": "fill layer", "lead": 0.3},
                {"action": "move", "target": {"row": "Color Fill"}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "Show it", "lead": 0.5},
                {"action": "click", "target": {"eye": "Color Fill"}, "glide": 0.5,
                 "settle": 0.3},
                {"cue": "Its blend mode", "lead": 0.3},
                {"action": "move", "target": BLEND, "glide": 0.8, "settle": 0.3},
            ],
            "tail": 0.6,
        },
        {
            "name": "Four modes",
            "zoom": False,  # the change is on the whole photo; the menu is in a corner
            # Each mode holds from its word to the next mode's, 2 s or more.
            "say": "Multiply darkens: white takes the pink, and black stays black. Screen "
                   "lightens, so black turns pink. Overlay keeps black and white, and tints the "
                   "tones between. Soft Light is a gentler Overlay.",
            "steps": [
                {"cue": "Multiply", "lead": 0.2},
                choose("Multiply", glide=0.3),
                {"cue": "white takes", "lead": 0.3},
                {"action": "move", "target": {"canvas": roof}, "glide": 0.8, "settle": 0.2},
                {"cue": "Screen", "lead": 0.7},
                choose("Screen"),
                {"cue": "black turns pink", "lead": 0.3},
                {"action": "move", "target": {"canvas": leaves}, "glide": 0.8, "settle": 0.2},
                {"cue": "Overlay", "lead": 0.7},
                choose("Overlay"),
                {"cue": "Soft Light", "lead": 0.2},
                choose("Soft Light", glide=0.3),
            ],
            "tail": 1.8,  # hold Soft Light
        },
        {
            "name": "Color",
            "zoom": False,
            "say": "Color keeps the photo's light and shade, and gives it the layer's colour.",
            "steps": [
                {"cue": "Color", "lead": 0.2},
                choose("Color", glide=0.3),
                {"cue": "light and shade", "lead": 0.3},
                {"action": "move", "target": {"canvas": van}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 1.6,  # the whole photo pink
        },
        {
            "name": "Clipping mask",
            "zoom": False,  # the leaves coming back are the point: keep them in the picture
            "say": "Now choose Layer, Create Clipping Mask. The fill clips to the Van layer below "
                   "it, so only the van stays pink.",
            "steps": [
                {"cue": "Create Clipping Mask", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Create Clipping Mask"], "settle": 0.3,
                 "chip": {"text": "Layer ▸ Create Clipping Mask  ·  ⌥⌘G"}},
                # The fill's row now indents under a "↳": rest beside it, on Van's row.
                {"cue": "Van layer", "lead": 0.3},
                {"action": "move", "target": {"row": "Van"}, "glide": 0.9, "settle": 0.3},
                {"cue": "only the van", "lead": 0.3},
                {"action": "move", "target": {"canvas": leaves}, "glide": 0.9, "settle": 0.2},
                {"action": "move", "target": {"canvas": van}, "glide": 0.8, "settle": 0.3},
            ],
            "tail": 2.4,  # the pink van against its own leaves, before the outro
        },
    ]


STORY = {
    "slug": "blend-modes",
    "format": "short",
    "pages": ["layers-panel", "layers-panel-structure"],  # the blend mode menu; a clipped row
    "photo": "blue-van.jpg",
    "captions": True,
    "setup": [
        {"tool": "select_subject", "args": {}},
        {"tool": "layer_via_copy", "args": {}},
        {"tool": "set_layer_properties", "args": {"index": 1, "name": "Van"}},
        {"tool": "deselect", "args": {}},
        {"tool": "add_fill_layer", "args": {"kind": "solid", "color": PINK}},
        # Hidden, so the take opens on the photo; the first beat shows it with its eye.
        {"tool": "set_layer_properties", "args": {"index": 2, "visible": False}},
    ],
    "title": {
        "kicker": "LAYERS",
        "title": "Blend Modes and Clipping",
        "subtitle": "Mix a layer into the photo, then keep it to one layer.",
    },
    "intro": "A blend mode sets how a layer mixes with the layers below it.",
    "explain": [],  # each mode's change is on the whole photo
    "beats": beats,
    "outro": {"say": "That's blend modes and clipping masks, in Doctored."},
    "youtube": {
        "title": "Blend modes and clipping masks in Doctored",
        "description": "A quick tip: the blend mode menu at the top of the Layers panel sets how "
                       "a layer mixes with the layers below it. A pink fill layer goes through "
                       "Multiply, Screen, Overlay, Soft Light and Color, then Layer > Create "
                       "Clipping Mask (Option-Command-G) clips it to the van's own layer, so "
                       "only the van stays pink.\n\nPhoto: Kyle Szegedi on Unsplash.",
        "tags": ["Doctored", "photo editing", "blend modes", "clipping mask", "layers",
                 "fill layer", "macOS"],
    },
}
