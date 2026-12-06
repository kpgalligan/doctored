"""Layer Styles: a bevel, a drop shadow and Fill Opacity on a title, then the Styles panel
(issue #90).

The explainer draws the three ideas on a word over a gold sky (graphics/dr-styles.js); the app
beats then do them in Doctored through the demo driver. The take opens the photo and adds the
title over MCP before it records (`setup`, the builder's own key): add_text_layer is the Type
tool's own commit (AgentServer+Text.swift, `addTextLayer`), and the new layer is the active one.

What the beats lean on (EditorViewController+LayerStyle.swift, LayerStyleSheetController.swift):
- Layer > Layer Style > Bevel & Emboss... (`layerStyleEffect`) opens the one Layer Style sheet
  on that effect and turns it on with its defaults (Inner Bevel, Size 5 px, Depth 100 %, Angle
  120 deg and Altitude 30 deg with Use Global Light), so the first preview already shows it.
  The canvas previews live behind the sheet (dimmed while it is up); Apply commits the whole
  style as one undo step named Layer Style.
- The checklist down the left (StyleListRow): a click on an effect's name turns it on with its
  defaults (Drop Shadow: Distance 5 px, Size 5 px, Opacity 75 %) and shows its pane
  (`selectEffect`); Blending Options holds Fill Opacity, which "scales the pixels but not the
  effects" (the sheet's own hint).
- The sliders sit on label rows (`PaneRows`): Distance: and Size: 0-250 px, Depth: 1-1000 %,
  Fill Opacity: 0-100 %, each 180 pt wide.
- Effects render from the layer's shape on every composite, so the Move tool (V, auto-select off
  by default, so a drag moves the active layer) carries them with the title.
- Window > Styles (StylesPanelController) is a floating panel of swatches; a click applies the
  preset to the selected layers as one undo step (Apply Style). A preset without blending keeps
  the layer's own Fill Opacity. Its New Style... (NewStyleSheetController, a sheet on the
  document's window) saves the active layer's style into the library: no undo step.

The sheet's height follows its tallest pane so far: the public-docs captures show 541 pt on
Drop Shadow and 548 pt on Blending Options, and the takes logged 640 x 981 pt on Bevel & Emboss.
A taller pane grows the sheet, and it does not shrink back (only a low-priority constraint asks
for the smaller height): takes 1 and 2 logged the one 981 pt size through Drop Shadow and
Blending Options. macOS centres a sheet in its window's frame, so the take records 1728 x 972
pt (`content`, the largest 16:9 window the built-in display's 1728 x 1117 pt holds), where the
sheet's top meets the content's top edge and its foot reaches 9 pt past the bottom, below
Apply; at the default 720 pt, 261 pt of it would be outside the content. The story opens the
sheet on Bevel & Emboss, so it is presented at its full height and never grows under the take.

The sheet is 640 pt wide and centred, so at 1728 pt it covers x 544-1184 of the window. The
title therefore sits in the strip left of it, over the cloud above the pier, where the live
preview stays in sight: at the fit zoom (25 %, about 0.254 pt per pixel, the canvas about
1270 x 843 pt from (110, 78) pt, as take 1 measured) the sheet's left edge is at x 1713 of the
photo. The sheet dims the window behind it, so the close-up of the bevel waits for Apply. Captions move beside the sheet over
the pier (`SHEET_CAPTION`), and menu chips sit there too, off the title.

The photo is west-pier.jpg (Victoria Alexander on Unsplash, picsum 270), 5000 x 3320: the West
Pier's ruin on the left, its domes topping out about y 690, a gold sky above a calm sea, birds
from y 1500 down. Checked over the MCP mirror in a background instance of a renamed Release
copy, 2026-12-06: set_layer_style takes 0.12-0.22 s on this photo and a render 0.2 s. The title
(Helvetica Neue, weight 9, 240 px, white) at (120, 220) has bounds x 72-1479, y 172-561; a
shadow of 40 px at 50 px soft and an inner bevel of 30 px at 250 % read clearly at the fit zoom,
Fill Opacity 0 leaves a carved glass title, and move_layers by (2500, 380) puts it in the
bright sky at x 2572-3979, y 552-941. Of the built-in presets on that title, Glass Pill (blue
overlays) changes it most plainly; Sticker Cut and Embossed Label barely read with the fill at
0, which a preset without blending keeps. save_style_preset with include_blending saved the
style as "Style 1" (blending normal, 100 %), the name New Style... offers first.
"""

SIZE = 1000
TITLE = {"text": "WEST PIER", "font": "Helvetica Neue", "weight": 9, "size": 240,
         "color": "#ffffff", "x": 120, "y": 220}
# Captions beside the sheet, over the pier: a 520 px box centred at x 300 of the 1920 x 1080
# frame, left of the sheet's edge at 604 and below the title (build.place_captions).
SHEET_CAPTION = {"x": -660, "y": 330, "width": 520}
# Menu and key chips over the pier as well: the default chip (x 96, y 190) sits on the title.
LOW_CHIP = {"x": 60, "y": 640}
PRESET = "Glass Pill"


def card(stage, title, footer, words):
    """A dr-styles overlay, centred across the frame and in the 880 px above where a two-line
    caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. Each step lights as the
    narration speaks its words (`mark_words`, from the voice's timestamps)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE, "word": "PIER",
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-styles", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the title and strokes are designed in
    west-pier.jpg's 5000 x 3320 pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 5000), round(y * height / 3320)]

    title = at(760, 360)       # the title's middle, between EST and PIER
    moved = at(3260, 740)      # the same point after the Move tool's drag of (2500, 380)
    beside = at(1500, 560)     # in the canvas just right of the title, left of the sheet
    sheet_beats = [
        {
            "name": "Bevel & Emboss",
            "zoom": False,  # the sheet opens: keep the whole window in the picture
            # Opened on its tallest pane, so the sheet is presented at its full 945 pt, centred,
            # and never grows under the take (see the docstring).
            "say": "Here's a title on its own text layer. Choose Layer, Layer Style, Bevel and "
                   "Emboss.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": title}, "glide": 1.2, "settle": 0.3},
                {"cue": "Layer Style", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Layer Style", "Bevel & Emboss…"],
                 "settle": 0.2, "chip": LOW_CHIP},
                {"action": "wait", "until": {"id": "layerStyle.apply"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.6},
            ],
            "tail": 1.0,
        },
        {
            "name": "Size and Depth",
            "zoom": False,  # in the sheet: keep the title beside it in the picture
            "say": "Size widens the raised edge, and Depth deepens its light and shade.",
            "steps": [
                {"cue": "Size", "lead": 0.3},
                # 5 -> 32 px (19 pt of a 180 pt slider over 0-250), then 100 -> 260 % (29 pt of
                # 1-1000 %): aimed past 30 and 250, which read clearly at the fit zoom over MCP.
                {"action": "slide", "target": {"slider": "Size:"}, "value": 32,
                 "seconds": 0.9, "settle": 0.3},
                {"cue": "Depth", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Depth:"}, "value": 260,
                 "seconds": 0.9, "settle": 0.2},
                # Rest beside the title, so the eye follows the pointer to the edge.
                {"action": "move", "target": {"canvas": beside}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 1.4,
        },
        {
            "name": "Drop Shadow",
            "zoom": False,  # in the sheet: keep the title beside it in the picture
            "say": "Click Drop Shadow to add one. Distance moves it off the letters, and Size "
                   "softens it.",
            "steps": [
                {"cue": "Click Drop Shadow", "lead": 0.3},
                {"action": "click", "target": {"id": "layer-style.row.drop_shadow"},
                 "settle": 0.5},
                {"cue": "Distance", "lead": 0.3},
                # 5 -> 42 px: 27 pt of a 180 pt slider over 0-250, aimed past 40 (DV-18).
                {"action": "slide", "target": {"slider": "Distance:"}, "value": 42,
                 "seconds": 1.0, "settle": 0.3},
                {"cue": "and Size", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Size:"}, "value": 52,
                 "seconds": 1.0, "settle": 0.2},
                {"action": "move", "target": {"canvas": beside}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 1.4,
        },
        {
            "name": "Fill Opacity",
            "zoom": False,  # in the sheet: keep the title beside it in the picture
            "say": "In Blending Options, drag Fill Opacity down to zero. The letters fade, but "
                   "their effects stay.",
            "steps": [
                {"cue": "In Blending Options", "lead": 0.3},
                {"action": "click", "target": {"id": "layer-style.row.blending_options"},
                 "settle": 0.4},
                {"cue": "Fill Opacity", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Fill Opacity:"}, "value": 0,
                 "seconds": 1.3, "settle": 0.3},
                {"cue": "The letters fade", "lead": 0.3},
                {"action": "move", "target": {"canvas": beside}, "glide": 0.9, "settle": 0.4},
            ],
            "tail": 1.4,
        },
    ]
    for beat in sheet_beats:
        beat["caption"] = SHEET_CAPTION  # the sheet is up in every one of these beats

    after = [
        {
            "name": "Move it",
            "zoom": False,  # the title crosses half the canvas: keep it all in the picture
            "caption": SHEET_CAPTION,  # Apply sits at the sheet's foot as the line begins
            "say": "Apply. Nothing is baked in: drag the title with the Move tool, and its "
                   "shadow and bevel go with it.",
            "steps": [
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"id": "layerStyle.apply"}, "settle": 0.8},
                {"cue": "drag the title", "lead": 0.5},
                {"action": "key", "keys": "v", "settle": 0.3,
                 "chip": dict(LOW_CHIP, text="V  ·  Move tool")},
                {"action": "drag", "from": {"canvas": title}, "to": {"canvas": moved},
                 "seconds": 1.8, "glide": 0.8, "settle": 0.4},
                # Off the title, so the pointer does not sit on the result.
                {"action": "move", "target": {"canvas": at(3300, 1250)}, "glide": 0.7,
                 "settle": 0.3},
            ],
            "tail": 1.4,
        },
        {
            "name": "Up close",
            "zoom": False,  # the focus below holds the title instead
            # The bevel is about 8 pt wide at the fit zoom: zoom on where the pointer rests.
            # After Apply, not in the sheet: take 1 zoomed on the title while the sheet was up,
            # and the window's dimming behind the sheet left the bevel's light murky.
            "focus": {"scale": 2.0, "beats": 1, "on": "moves"},
            "say": "The light comes from the upper left: bright top edges, and a soft shadow "
                   "below.",
            "steps": [
                {"cue": "The light", "lead": 0.2},
                {"action": "move", "target": {"canvas": moved}, "glide": 1.0, "settle": 0.4},
                {"cue": "soft shadow", "lead": 0.3},
                # Under "ER", just below the shadow: the caps end near y 820 after the move.
                {"action": "move", "target": {"canvas": at(3700, 930)}, "glide": 0.8,
                 "settle": 0.6},
            ],
            "tail": 1.2,
        },
        {
            "name": "The Styles panel",
            "zoom": False,  # the panel and the title are at opposite corners of the canvas
            "say": "Window, Styles opens ready-made styles. One click puts Glass Pill on the "
                   "title.",
            "steps": [
                {"cue": "Window, Styles", "lead": 0.3},
                # No settle: the panel opens at the screen's centre, and `place` (DV-20), which
                # waits for it, sets it over the pier at once, in the recorded window and clear
                # of the title, so the jump lasts a frame or two.
                {"action": "menu", "path": ["Window", "Styles"], "settle": 0},
                {"action": "place", "window": "Styles", "at": [0.03, 0.40], "settle": 0.4},
                {"cue": "One click", "lead": 0.4},
                {"action": "click", "target": {"swatch": PRESET}, "glide": 1.0, "settle": 0.3},
                {"action": "move", "target": {"canvas": at(3300, 1250)}, "glide": 0.9,
                 "settle": 0.4},
            ],
            "tail": 1.6,
        },
        {
            "name": "Save your own",
            "zoom": False,  # the panel, the sheet and the title are all in play
            "caption": {"x": 520, "y": 330, "width": 560},  # right of the New Style sheet
            "say": "Undo brings our style back. New Style saves it to the panel, for any "
                   "document.",
            "steps": [
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.4,
                 "chip": {"text": "⌘Z  ·  Undo"}},
                {"cue": "New Style", "lead": 0.3},
                {"action": "click", "target": {"button": "New Style…"}, "glide": 0.9,
                 "settle": 0.3},
                {"action": "wait", "until": {"button": "Save"}, "timeout": 10, "expect": 0.4,
                 "settle": 0.3},
                # Fill Opacity is a blending option: without it the saved style would show the
                # letters filled again.
                {"action": "click", "target": {"button": "Include Layer Blending Options"},
                 "state": True, "glide": 0.7, "settle": 0.3},
                {"action": "click", "target": {"button": "Save"}, "glide": 0.7, "settle": 1.0},
                # The new swatch lands in the panel's Ungrouped section. Point at it, then rest
                # just right of it, so the late still shows the swatch: a canvas point under the
                # panel (the canvas starts at x 110 pt, 0.254 pt a pixel; the swatch's centre is
                # near (85, 663) pt), since a swatch target takes no `at`.
                {"action": "move", "target": {"swatch": "Style 1"}, "glide": 0.9, "settle": 0.5},
                {"action": "move", "target": {"canvas": at(190, 2390)}, "glide": 0.4,
                 "settle": 0.4},
            ],
            "tail": 1.6,
        },
    ]
    return sheet_beats + after


STORY = {
    "slug": "layer-styles",
    "format": "long",
    "pages": ["layer-style-drop-shadow", "layer-style-bevel-emboss",
              "layer-style-blending-options", "styles-panel"],
    "photo": "west-pier.jpg",
    "captions": True,
    # The Bevel & Emboss pane makes the sheet 945 pt tall; see the docstring.
    "content": [1728, 972],
    # Run over MCP after the photo opens and before the recording starts (`setup`, DV-20).
    "setup": [{"tool": "add_text_layer", "args": TITLE}],
    "title": {
        "kicker": "LAYERS",
        "title": "Layer Styles",
        "subtitle": "Shadows, bevels and blending on a layer, editable to the end.",
    },
    "intro": "Layer styles add shadows, bevels and more to a layer, and they stay editable.",
    "explain": [
        {
            "name": "Effects from the shape",
            "say": "A layer style is a set of effects drawn from the layer's shape: a drop "
                   "shadow beneath it, a bevel along its edges.",
            "overlays": [card("effects", "LAYER STYLE", "EVERY EFFECT FOLLOWS THE LAYER'S SHAPE",
                              ["drop shadow", "bevel"])],
        },
        {
            "name": "Fill and effects",
            "say": "Fill Opacity fades the layer's own pixels, but not its effects. The "
                   "letters can vanish and leave the relief.",
            "overlays": [card("fill", "BLENDING OPTIONS", "FILL OPACITY SCALES THE PIXELS, NOT "
                              "THE EFFECTS", ["Fill Opacity", "letters can vanish"])],
        },
        {
            "name": "Live and reusable",
            "say": "Nothing is baked in. Effects follow every move and edit, and the Styles "
                   "panel keeps a look for any layer.",
            "overlays": [card("live", "STYLES", "MOVE IT, EDIT IT, SAVE IT",
                              ["follow every", "Styles"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's layer styles, in Doctored."},
    "youtube": {
        "title": "Layer Styles in Doctored: drop shadow, bevel and emboss, fill opacity",
        "description": "Layer ▸ Layer Style opens one sheet for every effect on a layer: here "
                       "a drop shadow pushed out and softened, a bevel shaped with Size and "
                       "Depth, and Fill Opacity taken to zero so only the effects remain. The "
                       "canvas previews live, and Apply makes the whole style one undo step. "
                       "Effects render from the layer's shape, so they follow the Move tool, "
                       "and the Styles panel applies a ready-made style in one click or saves "
                       "your own for any document.\n\nPhoto: Victoria Alexander on Unsplash.",
        "tags": ["Doctored", "photo editing", "layer styles", "drop shadow", "bevel and emboss",
                 "fill opacity", "styles panel", "text effects", "macOS"],
    },
}
