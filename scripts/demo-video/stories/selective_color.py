"""A Selective Color adjustment layer: the yellow stripes of a striped wall warmed by Magenta,
first Relative and then Absolute, while its red and white stripes stay. A short quick tip
(issue #90).

The explainer draws one yellow's four inks and the same Magenta +40 % in the two methods
(graphics/dr-selcolor.js); the app beats then do it in Doctored through the demo driver.
Layer > New Adjustment Layer > Selective Color... (EditorViewController.newAdjustmentLayerOp,
AdjustmentMenuOrder.newOps) opens SelectiveColorSheet in its create mode over the window. It
previews the whole stack as each control moves (AdjustmentSheet.requestPreview, debounced by
PreviewRenderer) and adds the layer on Apply, named Selective Color, with a reveal-all mask, as
one undo step. Under the Preset row are the Colors pop-up (the nine ranges, capitalized schema
keys: Reds, Yellows, Greens, Cyans, Blues, Magentas, Whites, Neutrals, Blacks; it only picks
which range the sliders write, so choosing from it changes nothing), four sliders labelled
"Cyan:", "Magenta:", "Yellow:" and "Black:" (-100...100 % on a 180 pt slider, about 1.1 % a
point, whole-percent readouts, all at 0), the Method row's Relative and Absolute radio buttons
(Relative on), a note, the footnote "±100 % ink per range · 1 undo", Cancel and Apply. The sheet
is 420 x 394 pt (the take's dialog log, 2026-12-07), well inside the recorded content.

The op (core adjust_mix.rs, selective_color) separates each pixel into naive CMYK (k = 1 - max,
each other ink (1 - channel - k) / (1 - k)), weights each range by the pixel's membership, and
moves each ink by the weighted nudge: Relative multiplies the ink by (1 + nudge), Absolute adds
the nudge. Yellow paint holds little magenta, so Relative barely moves it and Absolute moves it
a long way.

The photo is striped-wall.jpg (Sérgio Rola on Unsplash, picsum 951), 4472 x 2803: a wall of
four panels (x 0-0.2, 0.2-0.5, 0.5-0.8, 0.8-1) of horizontal yellow, red and white stripes about
0.07 of the height each, under a band of navy louvres (y 0-0.21). The outer panels repeat
yellow, red, white from y 0.22: their fourth band (y 0.43-0.5) is yellow, the fifth (0.5-0.57)
red, the sixth (0.57-0.64) white. The yellow reads RGB 242, 207, 50 (C 0, M 14, Y 79, K 5;
0.82 in Yellows, 0.18 in Reds), the red 240, 43, 47 (no Yellows at all) and the white 225, 228,
237 (blue-leaning, no Yellows). Checked over MCP in a background instance of a renamed copy of
the Release app, 2026-12-06 (add_adjustment_layer and edit_adjustment_layer, render):
- Yellows Magenta +40 % Relative turns the yellow 242, 195, 50, a slightly deeper gold; Absolute
  turns it 242, 127, 50, a clear orange beside the red. The red and white stripes read the same.
  Absolute +60 % (242, 88, 50) comes too close to the red; Relative +100 % is only amber.
- Cyan instead: Relative changes nothing (the yellow holds no cyan) and Absolute +60 % turns the
  yellows lime green, so the story uses Magenta, where both methods show something.
- Absolute fades each range's membership with the pixel's chroma (adjust_mix.rs's module doc),
  so near-white and grey pixels barely move. Rechecked the same way on 2026-12-07 at Yellows
  Magenta +41 % Absolute, 100 % crops: the white stripes read 225, 228, 237 before and after,
  the louvres' mean moves under 0.2 %, and only the anti-aliased cream row along each
  yellow-white edge, itself a pale yellow, turns a pale orange. (The first take, before that
  fix, showed pink fringes and specks in the whites and purple louvres.)
- Each edit took 0.45 s and each render 0.2 s on this photo, so the sheet's preview lands under
  a second after a control rests.

Slides: Magenta travels about 32 pt (0 to 40 %), past the driver's 10 pt nudge (DV-18). The
first take aimed at 40 and the second at 39.5 (`MAGENTA_AIM`), and both readouts said 41 %
(a point of travel is about 1.1 %), so the readout is a point past the explainer's +40 %; the
line names no number.

The Colors pop-up is `selective-color-colors` (DV-21), `popupRow`'s `id:` in
SelectiveColorSheet.makeContent, as Hue/Saturation's Range pop-up carries `hue-saturation-range`.

Layout: the take records 1600 x 900 pt of content (`content`), as the other adjustment-layer
quick tips do. The fitted photo spans the canvas's width, and macOS 26 centres the sheet in the
window, so the sheet covers about x 0.43-0.76 of the photo: the outer panels and most of the
second show on both sides of it, and the pointer rests there. The menu chip sits over the
louvres at the top left for 3 s.
"""

MAGENTA = 40  # percent, on the Yellows range
MAGENTA_AIM = 39.5  # where the slide aims (takes 1 and 2: 40 and 39.5 both read 41 %)
SIZE = 1000


def card(title, footer, words):
    """A dr-selcolor overlay, centred across the 1920 x 1080 frame and in the 880 px above where
    a two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. The inks
    appear, the magenta is ringed, Relative moves and Absolute moves as the narration speaks
    `words` (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"title": title, "footer": footer, "size": SIZE, "amount": MAGENTA / 100,
             "red": 242, "green": 207, "blue": 50,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-selcolor", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (striped-wall.jpg is 4472 x 2803)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    yellow_left, red_left, white_left = at(0.09, 0.463), at(0.09, 0.535), at(0.09, 0.608)
    yellow_right, red_right, white_right = at(0.91, 0.463), at(0.91, 0.535), at(0.91, 0.608)

    return [
        {
            "name": "A striped wall",
            "zoom": False,  # the sheet opens at the end of the beat
            "say": "Here's a striped wall. Choose Layer, New Adjustment Layer, Selective Color.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                # Down the left-hand panel: a yellow, a red and a white stripe.
                {"action": "move", "target": {"canvas": yellow_left}, "glide": 1.0, "settle": 0.2},
                {"action": "move", "target": {"canvas": red_left}, "glide": 0.5, "settle": 0.1},
                {"action": "move", "target": {"canvas": white_left}, "glide": 0.5, "settle": 0.2},
                {"cue": "Selective Color.", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Selective Color…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"slider": "Magenta:"}, "timeout": 10, "expect": 1,
                 "settle": 0.4},
            ],
            "tail": 1.2,
        },
        {
            "name": "Yellows and Magenta",
            "zoom": False,  # in the sheet: keep the wall in the picture
            "say": "Set Colors to Yellows, and drag Magenta to the right. With Relative, the "
                   "yellows warm only a little.",
            "steps": [
                {"cue": "Set Colors", "lead": 0.4},
                {"action": "choose", "target": {"id": "selective-color-colors"},
                 "item": "Yellows", "settle": 0.5},
                {"cue": "drag Magenta", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Magenta:"}, "value": MAGENTA_AIM,
                 "seconds": 1.0, "settle": 0.3},
                # Off the knob to a yellow stripe left of the sheet as its preview lands.
                {"cue": "warm only a little", "lead": 0.2},
                {"action": "move", "target": {"canvas": yellow_left}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 2.0,  # hold the slight warming
        },
        {
            "name": "Absolute",
            "zoom": False,  # in the sheet
            "say": "Click Absolute to add the amount outright. The yellows turn orange, and the "
                   "reds and whites stay.",
            "steps": [
                {"cue": "Click Absolute", "lead": 0.4},
                {"action": "click", "target": {"button": "Absolute"}, "state": True,
                 "settle": 0.4},
                # Over the right-hand panel, clear of the sheet, while the orange lands.
                {"cue": "turn orange", "lead": 0.3},
                {"action": "move", "target": {"canvas": yellow_right}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "the reds", "lead": 0.2},
                {"action": "move", "target": {"canvas": red_right}, "glide": 0.5, "settle": 0.1},
                {"cue": "whites", "lead": 0.1},
                {"action": "move", "target": {"canvas": white_right}, "glide": 0.5,
                 "settle": 0.3},
            ],
            "tail": 2.0,  # hold the orange
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole wall in the picture
            # A whole sentence between the two eye clicks, so the yellow wall holds 2 s
            # (Black & White's take 1 held a bare "Before." about 1.1 s).
            "say": "Apply adds it as a layer. Hide it to see the yellow stripes. Show it again "
                   "to see the orange.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.6},
                {"action": "move", "target": {"eye": "Selective Color"}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "Hide it", "lead": 0.3},
                {"action": "click", "target": {"eye": "Selective Color"}, "settle": 0},
                {"cue": "again", "lead": 0.1},
                {"action": "click", "target": {"eye": "Selective Color"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.6,
        },
    ]


STORY = {
    "slug": "selective-color",
    "format": "short",
    "pages": ["selective-color"],  # the public-docs/screens pages it belongs on
    "photo": "striped-wall.jpg",
    "captions": True,
    # The sheet (420 x 394 pt) is centred in the window: at 1600 x 900 the wall's outer panels
    # show on both sides of it.
    "content": [1600, 900],
    "title": {
        "kicker": "ADJUSTMENT LAYERS",
        "title": "Selective Color",
        "subtitle": "Change the inks of one family of colours.",
    },
    "intro": "Selective Color changes the inks of one family of colours.",
    "explain": [
        {
            "name": "Two methods",
            "say": "It works in inks. A yellow holds a little magenta. Relative scales that ink, "
                   "so it barely moves. Absolute adds the amount outright.",
            "overlays": [card("SELECTIVE COLOR: TWO METHODS",
                              "RELATIVE SCALES THE INK  ·  ABSOLUTE ADDS IT",
                              ["inks", "little magenta", "Relative", "Absolute"])],
            # Absolute's bar settles about 1 s after its word; at the default 0.8 s tail the
            # first take held it 1.6 s before the cut to the app.
            "tail": 1.4,
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Selective Color, in Doctored."},
    "youtube": {
        "title": "Selective Color adjustment layers in Doctored",
        "description": "A quick tip: a Selective Color adjustment layer changes the cyan, "
                       "magenta, yellow and black of one family of colours. Set Colors to "
                       "Yellows and raise Magenta: Relative scales the little magenta a yellow "
                       "holds, so it warms only slightly, while Absolute adds the amount "
                       "outright and turns the yellow stripes orange. The red and white "
                       "stripes stay as they were, and the layer's eye shows before and after."
                       "\n\nPhoto: Sérgio Rola on Unsplash.",
        "tags": ["Doctored", "photo editing", "Selective Color", "CMYK",
                 "adjustment layers", "macOS"],
    },
}
