"""A Color Balance adjustment layer: the highlights warmed and the shadows cooled, a split-tone
look. A short quick tip (issue #90).

The explainer draws the dialog's three tones over a dark-to-bright ramp and its three
opposed-colour sliders (graphics/dr-colorbalance.js: the ramp is the op's own form, warming at
its bright end as Highlights moves toward Red and Yellow and cooling at its dark end as Shadows
moves toward Cyan and Blue); the app beats then do it in Doctored through the demo driver.
Layer > New Adjustment Layer > Color Balance... (EditorViewController.newAdjustmentLayerOp,
AdjustmentMenuOrder.newOps) opens ColorBalanceSheet in its create mode over the window. It
previews the whole stack on the captured handles as each slider moves (AdjustmentSheet's
debounced PreviewRenderer) and adds the layer on Apply, named Color Balance, with a reveal-all
mask, as one undo step. Under the Preset row are the Tone pop-up (Shadows, Midtones,
Highlights; Midtones first), three sliders on the house grid labelled "Cyan / Red:",
"Magenta / Green:" and "Yellow / Blue:", each -100...100 % on a 180 pt slider (about 1.1 % a
point of knob travel) with a whole-percent readout, and Preserve Luminosity (on). The pop-up only
chooses which tone's three values the same sliders show and write (`selectTone` retunes them;
`changesValues: false`, so choosing re-previews nothing). The sheet is 420 x 293 pt (the docs
capture, 840 x 586 px), well inside the recorded content.

The op (core adjust_color_balance.rs) is a Levels per channel. With Preserve Luminosity on, a
highlights push lowers each channel's white point by how far it sits above the lowest
(w = 255 - (H_c - min H)), so Red +25 and Yellow / Blue -25 brighten red most, green half as much
and blue not at all: the bright haze turns gold. A shadows push raises each channel's black point
by how far it sits below the highest (b = max S - S_c), so Cyan -20 and Blue +20 darken red most
and leave blue: the dark water and walls turn navy.

The photo is hamburg-canal.jpg (Nick Scheerbart on Unsplash, picsum 826), 4545 x 3000: a canal
between dark brick warehouses, late sun haze at the far end over a bridge (the sky glow about
x 0.42-0.65, y 0-0.3; #F6F6F6 at 0.50, 0.12), lit water under it (#EFE1BA at 0.45, 0.62), a
small boat at about (0.60, 0.82), sunlit facades at the top left, and the right wall and the
foreground water in shadow. Checked over MCP in a background instance of a renamed copy of the
Release app, 2026-12-06 (add_adjustment_layer and edit_adjustment_layer, render):
- Preserve on at 30 % each way crushes the walls to blue-black and blows the haze out; 20 % each
  way is a clear split with the walls' brick still there; highlights 25 % alone turns the haze and
  the lit water gold. So highlights take 25 and shadows 20.
- Preserve off at the same values moves only the red channel: off, a push toward Blue in Shadows
  or toward Yellow in Highlights moves no black or white point, only the channel's gamma by half
  the two tones' sum (t = M_c + trunc((S_c + H_c) / 2)), and the split's opposite pushes cancel
  there. Yellow / Blue -40 in Highlights with +40 in Shadows changed no sampled pixel. So the
  story leaves the checkbox on.
- Each edit took 0.6-0.8 s and each render 0.1-0.2 s on this photo, so the sheet's preview lands
  about a second after a knob rests; the beats hold after each pair of slides.

Slides: 0 to 25 is about 22 pt of knob travel and 0 to 20 about 18, both past the driver's 10 pt
nudge (DV-18), so each aims at its value (Black & White's longer slides landed 2-7 % past).

Layout: the take records 1600 x 900 pt of content (`content`), as Hue/Saturation and Black &
White do. macOS 26 centres the sheet in the window's frame, so its top is about 287 pt down
(Black & White's 448 pt sheet sat 210 pt down at this size), and with the photo fitted at about
x 102-1262, y 80-848 pt (Black & White's take, 24 %) it covers about x 0.42-0.78, y 0.27-0.65 of
the photo: the sky glow, the sunlit facades, the right wall, the boat and the foreground water
all show around it, the water just above the caption bar. The default menu chip sits over the
photo's top-left for 3 s, clear of the sky glow the first beat points at. The window behind the
sheet is dimmed while it is up, so the shadows' change reads in full only after Apply.
"""

HIGH_RED = 25      # percent, Highlights' Cyan / Red (toward Red)
HIGH_YELLOW = -25  # percent, Highlights' Yellow / Blue (toward Yellow)
SHADOW_CYAN = -20  # percent, Shadows' Cyan / Red (toward Cyan)
SHADOW_BLUE = 20   # percent, Shadows' Yellow / Blue (toward Blue)
SIZE = 1000

SKY = (0.50, 0.10)         # the haze at the canal's end, above the sheet
RIGHT_WALL = (0.90, 0.62)  # the shaded warehouse wall, right of the sheet
WATER = (0.30, 0.90)       # the dark foreground water, below the sheet


def card(title, footer, words):
    """A dr-colorbalance overlay, centred across the 1920 x 1080 frame and in the 880 px above
    where a two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. The
    tones appear, the sliders appear, the highlights warm and the shadows cool as the narration
    speaks `words` (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": "split", "title": title, "footer": footer, "size": SIZE,
             "warm": HIGH_RED / 100, "cool": SHADOW_BLUE / 100,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-colorbalance", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (hamburg-canal.jpg is 4545 x 3000)."""
    def at(point):
        return [round(width * point[0]), round(height * point[1])]

    return [
        {
            "name": "Late sun on a canal",
            "zoom": False,  # the sheet opens at the end of the beat
            "say": "Bright haze, and dark walls. Choose Layer, New Adjustment Layer, Color "
                   "Balance.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 1.2, "settle": 0.3},
                {"cue": "dark walls", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(RIGHT_WALL)}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "Color Balance.", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Color Balance…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"slider": "Cyan / Red:"}, "timeout": 10,
                 "expect": 1, "settle": 0.4},
            ],
            "tail": 1.2,
        },
        {
            "name": "Warm the highlights",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Set Tone to Highlights. Drag toward Red, and toward Yellow, and the haze "
                   "turns gold.",
            "steps": [
                {"cue": "Set Tone", "lead": 0.4},
                # The sheet's own Tone pop-up (popupRow's `id:`), as Hue/Saturation's Range.
                {"action": "choose", "target": {"id": "color-balance-tone"},
                 "item": "Highlights", "settle": 0.4},
                {"cue": "toward Red", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Cyan / Red:"}, "value": HIGH_RED,
                 "seconds": 0.8, "settle": 0.2},
                {"cue": "toward Yellow", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Yellow / Blue:"},
                 "value": HIGH_YELLOW, "seconds": 0.8, "settle": 0.2},
                # Off the knob to the haze as its preview lands.
                {"cue": "turns gold", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 0.9, "settle": 0.4},
            ],
            "tail": 1.6,  # hold the gold
        },
        {
            "name": "Cool the shadows",
            "zoom": False,  # in the sheet
            "say": "Set Tone to Shadows, and go the other way: toward Cyan, and toward Blue. The "
                   "shadows cool.",
            "steps": [
                {"cue": "Set Tone to Shadows", "lead": 0.4},
                {"action": "choose", "target": {"id": "color-balance-tone"}, "item": "Shadows",
                 "settle": 0.4},
                {"cue": "toward Cyan", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Cyan / Red:"}, "value": SHADOW_CYAN,
                 "seconds": 0.8, "settle": 0.2},
                {"cue": "toward Blue", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Yellow / Blue:"},
                 "value": SHADOW_BLUE, "seconds": 0.8, "settle": 0.2},
                # Down to the dark water below the sheet as the preview lands.
                {"cue": "The shadows cool", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(WATER)}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "tail": 1.6,  # hold the split
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole photo in the picture
            # A whole sentence between the two eye clicks, so the original holds 2 s.
            "say": "Apply adds it as a layer. Hide it to see the original. Show it again to see "
                   "the split.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.6},
                {"action": "move", "target": {"eye": "Color Balance"}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "Hide it", "lead": 0.3},
                {"action": "click", "target": {"eye": "Color Balance"}, "settle": 0},
                {"cue": "again", "lead": 0.1},
                {"action": "click", "target": {"eye": "Color Balance"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.8,
        },
    ]


STORY = {
    "slug": "color-balance",
    "format": "short",
    "pages": ["color-balance"],  # the public-docs/screens pages it belongs on
    "photo": "hamburg-canal.jpg",
    "captions": True,
    # The sheet (420 x 293 pt) is centred in the window: at 1600 x 900 the haze, the sunlit
    # facades, the shaded right wall and the foreground water all show around it.
    "content": [1600, 900],
    "title": {
        "kicker": "ADJUSTMENT LAYERS",
        "title": "Color Balance",
        "subtitle": "Warm the highlights, cool the shadows.",
    },
    "intro": "Color Balance gives shadows and highlights their own colour.",
    "explain": [
        {
            "name": "Three tones",
            "say": "Pick a tone, and push its sliders between opposite colours. Warm the "
                   "highlights, then cool the shadows, for a split-tone look.",
            "overlays": [card("COLOR BALANCE: THREE TONES", "PICK A TONE  ·  PUSH ITS COLOURS",
                              ["Pick a tone", "push its sliders", "Warm the highlights",
                               "cool the shadows"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Color Balance, in Doctored."},
    "youtube": {
        "title": "Split toning with Color Balance in Doctored",
        "description": "A quick tip: a Color Balance adjustment layer tints the shadows, "
                       "midtones and highlights separately. Set Tone to Highlights and push "
                       "toward Red and Yellow to warm a hazy sky, set it to Shadows and push "
                       "toward Cyan and Blue to cool the dark walls, then hide the layer to "
                       "compare.\n\nPhoto: Nick Scheerbart on Unsplash.",
        "tags": ["Doctored", "photo editing", "color balance", "split toning", "color grading",
                 "adjustment layers", "macOS"],
    },
}
