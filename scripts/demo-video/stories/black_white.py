"""A Black & White adjustment layer: a blue sky darkened and a yellow tree lit by the colour
weights, then a warm tint. A short quick tip (issue #90).

The explainer draws the dialog's six colour rows (graphics/dr-bw.js: each colour, the grey it
turns to and its weight, then Blues sliding down and Yellows up); the app beats then do it in
Doctored through the demo driver. Layer > New Adjustment Layer > Black & White...
(EditorViewController.newAdjustmentLayerOp, AdjustmentMenuOrder.newOps) opens BlackAndWhiteSheet
in its create mode ("New Black & White layer") over the window. It previews the whole stack on
the captured handles as each control moves (AdjustmentSheet.requestPreview, debounced by
PreviewRenderer) and adds the layer on Apply, named Black & White, with a reveal-all mask, as
one undo step. Under the Preset row are six sliders on the house grid, labelled "Reds:",
"Yellows:", "Greens:", "Cyans:", "Blues:" and "Magentas:" (the schema keys capitalized), each
-200...300 % on a 180 pt slider (about 3 % a point of knob travel) with a whole-percent readout,
starting at 40, 60, 40, 60, 20 and 80 %; then a Tint checkbox (off, `{"button": "Tint"}`) and
a Tint color well (#998a66, a warm brown, greyed out until Tint is on, with no identifier, so no
beat points at it); a note; the footnote "greys stay grey · one undo step"; Cancel and Apply. The sheet is 420 x 441 pt (the docs capture, 840 x 882 px), well inside the
recorded content. The op (core adjust_mix.rs) is grey = min + (mid - min) x the secondary's
weight + (max - mid) x the primary's weight, so a weight moves only the pixels of its hue and a
neutral pixel stays as it is; Tint brings the swatch's colour to each grey's brightness.

The photo is alpine-hikers.jpg (Samuel Zeller on Unsplash, picsum 678), 4896 x 3264: a deep
blue sky with white streaks of cloud over snowy peaks, dark pines, a bright yellow autumn tree
at the left (about x 0.07-0.22, y 0.5-0.95) and two hikers on a lit meadow at the right. The
sky's deepest blue, a band at about x 0.55-0.95, y 0-0.12, reads RGB 23, 115, 156 (hue about
200 degrees, so its secondary is cyan and its primary blue); the paler sky at x 0.83, y 0.05
reads 113, 156, 190. Checked over MCP in a background instance of a renamed copy of the Release
app, 2026-12-06 (add_adjustment_layer and edit_adjustment_layer, render):
- The starting mix leaves the sky a flat mid grey. Blues -80 % darkens it to a stormy grey
  with the clouds standing out and no edge between bands; -120 % shows the JPEG's 8 px chroma
  blocks in the deepest band, and Cyans -50 % (alone or with Blues) drops that band to a black
  blotch, so the story moves Blues only.
- Yellows 120 % makes the autumn tree and the meadow glow with their leaves still drawn; 150 %
  blows them out. Tint with the factory colour turns the whole picture a warm sepia.
- Each edit took 0.46-0.8 s and each render 0.1-0.2 s on this photo, so the sheet's preview
  lands about a second after a knob rests; every slide is short and is held afterwards.

Slides: Blues travels about 32 pt (20 to -80 %) and Yellows about 19 pt (60 to 120 %), both past
the driver's 10 pt nudge (DV-18). Take 1 aimed a few points past each value, as short slides land
short, but these longer ones landed past it (-89 for -85, 127 for 125), so each now aims at the
value the explainer shows.

Layout: the take records 1600 x 900 pt of content (`content`), as Hue/Saturation does. macOS 26
centres the sheet in the window's frame, so at 1600 x 900 its top is about 214 pt down and the
whole sky band (the fitted photo's top fifth) shows above it, the deepest blue included; at the
default 1280 x 720 the sheet's top (about 124 pt) would cover all but the top 6 % of the sky's
middle. The tree, at the photo's left, is clear of the sheet at either size. The default menu
chip sits over the photo's top-left sky for 3 s, clear of the sheet's top and of the deepest
blue at the right.
"""

BLUES = -80    # percent; take 1 landed -89 for an aim of -85
YELLOWS = 120  # percent; take 1 landed 127 for an aim of 125
SIZE = 1000


def card(title, footer, words):
    """A dr-bw overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. The greys
    appear, Blues moves and Yellows moves as the narration speaks `words` (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": "mix", "title": title, "footer": footer, "size": SIZE,
             "blues_to": -0.8, "yellows_to": 1.2,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-bw", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (alpine-hikers.jpg is 4896 x 3264)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    sky = at(0.80, 0.06)    # the deepest blue, right of the menu chip and above the sheet
    tree = at(0.14, 0.62)   # the yellow tree, left of the sheet

    return [
        {
            "name": "A colour photo",
            "zoom": False,  # the sheet opens at the end of the beat
            "say": "Here's a blue sky and a yellow tree. Choose Layer, New Adjustment Layer, "
                   "Black and White.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": sky}, "glide": 1.2, "settle": 0.3},
                {"cue": "yellow tree", "lead": 0.3},
                {"action": "move", "target": {"canvas": tree}, "glide": 1.0, "settle": 0.3},
                {"cue": "Black and White.", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Black & White…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"slider": "Blues:"}, "timeout": 10, "expect": 1,
                 "settle": 0.4},
            ],
            # The sheet's first preview lands about a second after it opens: hold the starting
            # mix's flat grey 2 s before Blues moves.
            "tail": 2.2,
        },
        {
            "name": "Blues and Yellows",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Drag Blues to the left, and the sky darkens. Drag Yellows to the right, and "
                   "the tree lights up.",
            "steps": [
                {"cue": "Drag Blues", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Blues:"}, "value": BLUES,
                 "seconds": 1.0, "settle": 0.3},
                # Off the knob to the sky as its preview lands.
                {"cue": "the sky darkens", "lead": 0.2},
                {"action": "move", "target": {"canvas": sky}, "glide": 0.9, "settle": 0.3},
                {"cue": "Drag Yellows", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Yellows:"}, "value": YELLOWS,
                 "seconds": 1.0, "settle": 0.3},
                {"cue": "the tree lights up", "lead": 0.2},
                {"action": "move", "target": {"canvas": tree}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 2.0,  # hold the tree's glow
        },
        {
            "name": "Tint",
            "zoom": False,  # in the sheet
            "say": "Tick Tint for a warm tone.",
            "steps": [
                {"cue": "Tick Tint", "lead": 0.5},
                {"action": "click", "target": {"button": "Tint"}, "state": True, "settle": 0.4},
                # Back over the photo's left, clear of the sheet, while the tint lands.
                {"action": "move", "target": {"canvas": at(0.22, 0.32)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 2.2,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole photo in the picture
            # A whole sentence between the two eye clicks, so the colour photo holds 2 s (a bare
            # "Before. And after." gave it about 1.1 s). Take 1 clicked Show on "Show it again"
            # less 0.3 s and held the colour photo 1.7 s, so the click now lands on "again".
            "say": "Apply adds it as a layer. Hide it to see the colour photo. Show it again to "
                   "see the result.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.6},
                {"action": "move", "target": {"eye": "Black & White"}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "Hide it", "lead": 0.3},
                {"action": "click", "target": {"eye": "Black & White"}, "settle": 0},
                {"cue": "again", "lead": 0.1},
                {"action": "click", "target": {"eye": "Black & White"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.6,
        },
    ]


STORY = {
    "slug": "black-white",
    "format": "short",
    "pages": ["black-and-white"],  # the public-docs/screens pages it belongs on
    "photo": "alpine-hikers.jpg",
    "captions": True,
    # The sheet (420 x 441 pt) is centred in the window: at 1600 x 900 the whole sky band shows
    # above it.
    "content": [1600, 900],
    "title": {
        "kicker": "ADJUSTMENT LAYERS",
        "title": "Black & White",
        "subtitle": "Choose how each colour turns to grey.",
    },
    "intro": "Black and White turns a photo grey, and you choose how each colour comes out.",
    "explain": [
        {
            "name": "Six weights",
            "say": "Each colour has its own weight. Lower a weight, and that colour turns "
                   "darker. Raise it, and it turns lighter.",
            "overlays": [card("BLACK & WHITE: SIX WEIGHTS", "LOWER: DARKER  ·  HIGHER: LIGHTER",
                              ["own weight", "Lower", "Raise"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Black and White, in Doctored."},
    "youtube": {
        "title": "Black & White adjustment layers in Doctored",
        "description": "A quick tip: a Black & White adjustment layer turns a colour photo "
                       "grey, and its six colour weights choose how dark each colour comes "
                       "out. Lower Blues to darken a blue sky, raise Yellows to light up an "
                       "autumn tree, tick Tint for a warm tone, and hide the layer to compare."
                       "\n\nPhoto: Samuel Zeller on Unsplash.",
        "tags": ["Doctored", "photo editing", "black and white", "monochrome",
                 "adjustment layers", "macOS"],
    },
}
