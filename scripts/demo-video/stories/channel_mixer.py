"""A Channel Mixer adjustment layer in Monochrome: green trees turned light and a blue sky turned
dark, a look like infrared film. A short quick tip (issue #90).

The explainer draws the Gray mix (graphics/dr-mixer.js: the Red, Green and Blue weights, the
Total they sum to, and a leaf green and a sky blue with the grey each makes; Green slides up
and both greys clip, then Red and Blue slide down and the sky's grey darkens while the leaf's
stays light); the app beats then do it in Doctored through the demo driver. Layer > New
Adjustment Layer > Channel Mixer... (EditorViewController.newAdjustmentLayerOp,
AdjustmentMenuOrder.newOps) opens ChannelMixerSheet in its create mode ("New Channel Mixer
layer") over the window. It previews the whole stack on the captured handles as each control
moves (AdjustmentSheet.requestPreview, debounced by PreviewRenderer) and adds the layer on Apply,
named Channel Mixer, with a reveal-all mask, as one undo step. Under the Preset row: the Output
pop-up (Red, Green, Blue; no identifier), the Monochrome checkbox (`{"button": "Monochrome"}`),
then "Red:", "Green:" and "Blue:" sliders on the house grid (-200...200 % on 180 pt, about
2.2 % a point of knob travel, whole-percent readouts), the "Total:" readout (the three weights
summed, signed, amber above 100 %), "Constant:", a note and the footnote "total is advisory ·
one undo step". Ticking Monochrome swaps the pop-up for a single greyed-out Gray entry and
loads the sliders from the gray row, 40, 40 and 20 % (core adjust_mix.rs MIXER_GRAY); the colour
rows are kept. The op multiplies the encoded channels by the row's weights and adds the
constant, clamped, so a Total above 100 % pushes bright pixels past white. The sheet is about
420 x 417 pt (the docs capture, 840 x 834 px), inside the recorded content.

The photo is valley-pines.jpg (Christian Joudrey on Unsplash, picsum 1043), 5000 x 3333: a
granite cliff under a pale blue sky with streaks of cloud, dark pines at the left, sunlit
yellow-green trees at the right (about x 0.72-0.95, y 0.3-0.7), a sandy bank and a still river
at the foot. The sky left of the cliff reads RGB 139, 164, 211, the lit leaves 113, 105, 40.
Checked over MCP in a background instance of a renamed copy of the Release app, 2026-12-06
(add_adjustment_layer and edit_adjustment_layer with the gray row, render), greys as
sky / lit leaves / cliff:
- Monochrome at 40/40/20: 163 / 95 / 115, a plain grey picture with the sky lighter than the
  trees.
- Green 160 (Total 220 %): 255 / 194 / 220, the trees glow and the sky and the cliff's face
  clip to white.
- Then Blue -60 (Total 140 %): 192 / 179 / 146, the streaked sky comes back as a light grey.
- Then Red 0 (Total 100 %): 136 / 143 / 101, the trees lighter than the sky, which is now a
  stormy grey with the cloud streaks drawn: the infrared-film look. Green 180 and Blue -80 is
  much the same (127 / 155 / 98); Red -50, Green 200, Blue -50 leaves the sky lighter (154).
- Each edit took 0.26-0.43 s and each 1024 px render 0.1-0.2 s, so the sheet's preview lands
  well inside a second after a knob rests; every slide is held afterwards.

Slides: Green travels about 46 pt (40 to 160 %), Blue about 31 pt (20 to -60 %) and Red about
16 pt (40 to 0 %), all past the driver's 10 pt nudge (DV-18). The driver places a value at
0.4 pt a percent from the slider's centre (the cell's bar less its knob, 160 pt for 400 %),
but these sliders track at about 2.587 % a point (about 154.6 pt), so a slide lands about
1.035 times its aim: take 1 (2026-12-06) aimed at 160, -60 and 0 and landed at 165, -62 and 0
(Total +103 % in amber under "back to 100%"), and take 2's Green aim of 155.5 landed at 161
(Total +101 %). The beats therefore aim at GREEN_AIM and BLUE_AIM, about 1 / 1.035 of 160 and
-60, for a Total near +100 % out of amber (take 3: 159, -60 and 0, Total +99 %, so the line
says "about 100%"); the explainer card still draws 160, -60 and 0.

Layout: the take records 1600 x 900 pt of content (`content`), as Black & White and
Hue/Saturation do: macOS 26 centres the sheet in the window's frame, and at 1600 x 900 it covers
about x 0.42-0.76, y 0.22-0.72 of the fitted photo, leaving the sky band above it, the lit trees
at the right and the dark pines at the left in view. The default menu chip sits over the
photo's top-left (pines and the sky's left end) for 3 s; the sky point the pointer visits is
right of it, above the sheet.
"""

GREEN = 160  # percent, on the Gray row
BLUE = -60
RED = 0
# What the slides aim at so the sliders land on GREEN and BLUE (see the docstring); Red's 40 %
# change lands where it aims.
GREEN_AIM = 154.4  # lands near 159.8, so the Total rounds to +100 rather than +101
BLUE_AIM = -58
SIZE = 1000


def card(title, footer, words):
    """A dr-mixer overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. The greys
    appear, Green moves, and Red and Blue move as the narration speaks `words` (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": "mono", "title": title, "footer": footer, "size": SIZE,
             "red_to": RED / 100, "green_to": GREEN / 100, "blue_to": BLUE / 100,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-mixer", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (valley-pines.jpg is 5000 x 3333)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    trees = at(0.86, 0.45)  # the sunlit trees at the right, clear of the sheet
    sky = at(0.66, 0.06)    # the sky right of the cliff's top, above the sheet
    pines = at(0.20, 0.50)  # the dark pines at the left, clear of the sheet

    return [
        {
            "name": "A colour photo",
            "zoom": False,  # the sheet opens in this beat
            "say": "Choose Layer, New Adjustment Layer, Channel Mixer, then tick Monochrome.",
            "steps": [
                # Over the trees, then the sky, while the menu path is read.
                {"action": "wait", "seconds": 0.3},
                {"action": "move", "target": {"canvas": trees}, "glide": 1.0, "settle": 0.2},
                {"action": "move", "target": {"canvas": sky}, "glide": 0.9, "settle": 0.2},
                {"cue": "Channel Mixer", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Channel Mixer…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"button": "Monochrome"}, "timeout": 10, "expect": 1,
                 "settle": 0.3},
                {"cue": "tick Monochrome", "lead": 0.3},
                {"action": "click", "target": {"button": "Monochrome"}, "state": True,
                 "settle": 0.4},
                # Off the sheet to the pines while the grey preview lands.
                {"action": "move", "target": {"canvas": pines}, "glide": 1.0, "settle": 0.3},
            ],
            # The preview turns grey about a second after the click: hold it 2 s before Green
            # moves.
            "tail": 2.4,
        },
        {
            "name": "Green up",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Drag Green up, and the leaves glow. Total is over 100%, so the sky clips to "
                   "white.",
            "steps": [
                {"cue": "Drag Green", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Green:"}, "value": GREEN_AIM,
                 "seconds": 1.2, "settle": 0.3},
                {"cue": "the leaves glow", "lead": 0.2},
                {"action": "move", "target": {"canvas": trees}, "glide": 0.9, "settle": 0.3},
                {"cue": "the sky", "lead": 0.2},
                {"action": "move", "target": {"canvas": sky}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 2.0,  # hold the white sky
        },
        {
            "name": "Blue and Red down",
            "zoom": False,  # in the sheet
            # "Then" keeps the darker sky on screen about 2 s before Red moves.
            # "about": a slide lands within a percent or so of its aim (take 3 read +99 %).
            "say": "Drag Blue down, and the sky darkens. Then lower Red, until Total is about "
                   "100%.",
            "steps": [
                {"cue": "Drag Blue", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Blue:"}, "value": BLUE_AIM,
                 "seconds": 1.0, "settle": 0.3},
                {"cue": "the sky darkens", "lead": 0.2},
                {"action": "move", "target": {"canvas": sky}, "glide": 0.9, "settle": 0.3},
                {"cue": "lower Red", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Red:"}, "value": RED,
                 "seconds": 0.9, "settle": 0.3},
                # Off the knob to the glowing trees as the last preview lands.
                {"action": "move", "target": {"canvas": trees}, "glide": 1.0, "settle": 0.3},
            ],
            # Red's result holds about 4 s to the beat's end; 2.0 lets take 3's 9.84 s beat
            # carry the reworded line under --reuse (its cues fall where they did).
            "tail": 2.0,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole photo in the picture
            # A whole sentence between the two eye clicks, so the colour photo holds 2 s.
            "say": "Apply adds the layer. Hide it to see the colour photo. Show it again for an "
                   "infrared look.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.6},
                {"action": "move", "target": {"eye": "Channel Mixer"}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "Hide it", "lead": 0.3},
                {"action": "click", "target": {"eye": "Channel Mixer"}, "settle": 0},
                {"cue": "again", "lead": 0.1},
                {"action": "click", "target": {"eye": "Channel Mixer"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.8,
        },
    ]


STORY = {
    "slug": "channel-mixer",
    "format": "short",
    "pages": ["channel-mixer"],  # the public-docs/screens pages it belongs on
    "photo": "valley-pines.jpg",
    "captions": True,
    # The sheet (about 420 x 417 pt) is centred in the window: at 1600 x 900 the sky band shows
    # above it and the lit trees beside it.
    "content": [1600, 900],
    "title": {
        "kicker": "ADJUSTMENT LAYERS",
        "title": "Channel Mixer",
        "subtitle": "Make a picture from your own mix of red, green and blue.",
    },
    "intro": "Mix your own greys with Channel Mixer.",
    "explain": [
        {
            "name": "The Gray mix",
            "say": "In Monochrome, each grey is a mix of red, green and blue. Raise Green and "
                   "lower the others: leaves turn light, and the sky dark.",
            "overlays": [card("CHANNEL MIXER: MONOCHROME",
                              "GREEN UP: LEAVES LIGHT  ·  RED AND BLUE DOWN: SKY DARK",
                              ["a mix", "Raise Green", "lower the others"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Channel Mixer, in Doctored."},
    "youtube": {
        "title": "An infrared look with Channel Mixer in Doctored",
        "description": "A quick tip: a Channel Mixer adjustment layer in Monochrome makes each "
                       "grey from your own mix of red, green and blue. Raise Green and lower "
                       "Red and Blue, and green leaves turn light while a blue sky turns dark, "
                       "a look like infrared film. The Total readout warns when the mix can "
                       "clip, and the layer's eye shows before and after."
                       "\n\nPhoto: Christian Joudrey on Unsplash.",
        "tags": ["Doctored", "photo editing", "channel mixer", "black and white",
                 "infrared", "adjustment layers", "macOS"],
    },
}
