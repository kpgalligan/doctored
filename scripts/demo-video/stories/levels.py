"""Levels as an adjustment layer, on a hazy photo: a short quick tip (issue #90).

The explainer draws a histogram (graphics/dr-levels.js: the photo's own luma histogram, its
empty ends, Black and White sliding in to them and the tones stretching to fill the range); the
app beats then do it in Doctored through the demo driver. Layer > New Adjustment Layer >
Levels... (EditorViewController.newAdjustmentLayerLevels) opens LevelsAdjustmentEditor in its
create mode as a sheet: Preset and Channel rows, then one grid: the histogram of the backdrop
below the new layer (`levels-histogram`, with Black, White and midtone markers), the live After
histogram (`levels-after-histogram`) and the sliders lined up under them, Black and White
(`levels-black`, `levels-white`, both 0...1, so a knob sits over the histogram's x for its value;
Black stops at 0.99 and White at 0.01), Gamma (slider units are LevelsGammaScale positions,
-1...1: 0.1, 1 and 10 at the left, the centre and the right, finer near 1; right of centre
brightens: the sheet's footnote says "gamma > 1 brightens"), Output black and white; then Fine
entry, closed behind its disclosure, and Auto Tone / Auto Color with Reset on their row, over
Cancel and Apply.

Take 1's sheet was 420 x 778 pt in this mode, taller than the default 720 pt of content, so the
take records 1440 x 810 pt (`content`). The sheet now fits a 720 pt window (548 pt of content in
this mode, the jobs probe's "levels dialog fit"), and `content` keeps 1440 x 810, which the
captions' placement was laid out for: the app beats put their captions right of the sheet, over
the empty Layers panel (`caption`, build.place_captions).

The photo is hazy-deer.jpg (3220 x 2147, rebecca johnston on Unsplash, picsum 790): a stag in a
misty park at sunrise. Measured (numpy, 800 px wide): luma runs 0.236 to 0.951 at the 0.1 and
99.9 percentiles, so nothing is near black and the sky stops short of white. Checked over MCP in
a background instance of the Release copy, 2026-12-06 (add_adjustment_layer, render): black
0.24 and white 0.93 lift the haze without losing the sun (Auto Tone measures r 0.25-1.00,
g 0.22-0.95, b 0.22-0.87, per channel); gamma 0.8 deepens the midtones, while 1.25 washes them
out again. Each add and render took under 0.5 s, so the preview keeps up with a slide.

Slides: on the old sliders each landed a little short (a background run, 2026-12-06: 0.232 for
0.24, 0.944 for 0.93), so both aim past 0.24 and 0.93; the sliders' widths and Gamma's scale
have changed since, so each slide's travel in points is re-measured at the next take. Take 1
recorded Black and White standing still: the sliders' class (`ClipTrackingSlider`) overrode
`mouseDown`, and its knob never followed posted drags.
"""

import math

BLACK = 0.25    # lands near 0.24
WHITE = 0.915   # lands near 0.93
# Slider units: the Gamma slider's position for gamma 0.75, a duplicate of
# LevelsGammaScale.position(ofGamma:) (app/Sources/LevelsGammaScale.swift, the master copy);
# aims past 0.8, since a nudged knob lands short.
GAMMA = 2 / math.sqrt(6) * math.sinh(math.asinh(9 * math.sqrt(6) / 2 * math.log10(0.75)) / 3)
SIZE = 1000
# The menu chip's bottom-left corner in 1080-line units: right of the sheet (x 680-1240), over
# the Layers panel below its one row. The chip is about 686 px wide; the default top-left chip
# would cover the sheet's labels, and take 1's bottom-left one ran into the captions.
MENU_CHIP = {"x": 1228, "y": 420}
# The app beats' captions: a 460 px box centred at x 1560, right of the sheet, over the empty
# Layers panel; take 1's taller sheet put its Reset, footnote, Cancel and Apply where the
# captions' bar does.
SIDE_CAPTION = {"x": 600, "y": 330, "width": 460}


def card(title, footer, **timing):
    """The dr-levels overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall; `timing` holds its shares of the clip (bars_at, empty_at, slide_at,
    fill_at)."""
    height = SIZE * 0.62 + 111
    props = {"title": title, "footer": footer, "size": SIZE, "black": 0.22, "white": 0.95,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2, **timing}
    return {"name": "dr-levels", "props": props}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (hazy-deer.jpg is 3220 x 2147)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    return [
        {
            "name": "A hazy photo",
            "zoom": False,  # the sheet opens at the end of the beat
            "caption": SIDE_CAPTION,
            "say": "This hazy morning has no true black or white. Choose Layer, New Adjustment "
                   "Layer, Levels.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                # The darkest hollow in the stump, then the pale sky by the sun.
                {"action": "move", "target": {"canvas": at(0.5, 0.73)}, "glide": 1.3,
                 "settle": 0.3},
                {"cue": "or white", "lead": 0.4},
                {"action": "move", "target": {"canvas": at(0.7, 0.14)}, "glide": 1.1,
                 "settle": 0.3},
                {"cue": "Levels.", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Levels…"],
                 "settle": 1.0, "chip": MENU_CHIP},
            ],
            "tail": 1.0,
        },
        {
            "name": "Black and White",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SIDE_CAPTION,
            "say": "The histogram is empty at both ends. Drag Black in to where it starts, and "
                   "White to where it ends.",
            "steps": [
                # Over the histogram's empty dark end, then its empty bright end.
                {"cue": "histogram", "lead": 0.3},
                {"action": "move", "target": {"id": "levels-histogram", "at": [0.12, 0.55]},
                 "glide": 0.9, "settle": 0.2},
                {"cue": "both ends", "lead": 0.1},
                {"action": "move", "target": {"id": "levels-histogram", "at": [0.975, 0.55]},
                 "glide": 0.6, "settle": 0.2},
                # Started early and quick, so the lifted blacks hold 2 s before White moves
                # (take 1 held them 1.6 s).
                {"cue": "Drag Black", "lead": 0.9},
                {"action": "slide", "target": {"id": "levels-black"}, "value": BLACK,
                 "seconds": 0.8, "settle": 0.3},
                {"cue": "White to", "lead": 0.3},
                {"action": "slide", "target": {"id": "levels-white"}, "value": WHITE,
                 "seconds": 0.8, "settle": 0.4},
            ],
            "tail": 1.4,  # hold the lifted picture
        },
        {
            "name": "Midtones",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SIDE_CAPTION,
            # Take 2 said "Now the After histogram fills the range", but the sheet's plots scale
            # to the sky's spike near 0.94, so the After plot stayed a flat line: the line now
            # names what the photo shows, left of the sheet.
            "say": "Now the shadows are dark, and the haze has lifted. Gamma sets the midtones: "
                   "left deepens them.",
            "steps": [
                # The dark tree trunks at the photo's left edge, beside the sheet.
                {"cue": "shadows", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(0.12, 0.42)}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Gamma", "lead": 0.2},
                {"action": "move", "target": {"slider": "Gamma:"}, "glide": 0.8, "settle": 0.2},
                # The driver passes a short drag's target by 10 pt and comes back to it.
                {"cue": "left deepens", "lead": 0.4},
                {"action": "slide", "target": {"slider": "Gamma:"}, "value": GAMMA,
                 "seconds": 0.9, "settle": 0.4},
            ],
            "tail": 1.6,  # hold the deeper midtones
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole photo in the picture
            "caption": SIDE_CAPTION,  # take 1's taller sheet put Apply under the bar
            "say": "Apply, then hide the layer to compare. Before, still hazy. And after.",
            "steps": [
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.6},
                {"action": "move", "target": {"eye": "Levels"}, "glide": 0.8},
                {"cue": "Before,", "lead": 0.3},
                {"action": "click", "target": {"eye": "Levels"}, "settle": 0},
                {"cue": "And after", "lead": 0.3},
                {"action": "click", "target": {"eye": "Levels"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.6,
        },
    ]


STORY = {
    "slug": "levels",
    "format": "short",
    "pages": ["levels"],  # the public-docs/screens pages it belongs on
    "photo": "hazy-deer.jpg",
    "captions": True,
    "content": [1440, 810],  # take 1's 778 pt sheet; the captions' placement assumes it
    "title": {
        "kicker": "ADJUSTMENT LAYERS",
        "title": "Levels",
        "subtitle": "Black, white and midtones: a hazy photo, fixed in seconds.",
    },
    "intro": "Levels fixes a hazy photo in seconds. Here's how.",
    "explain": [
        {
            "name": "Reading a histogram",
            "say": "A histogram counts pixels from dark to bright. Here, both ends are empty. "
                   "Levels moves Black and White in, and the tones spread out to fill the range.",
            "overlays": [card("LEVELS", "BLACK AND WHITE AT THE ENDS  ·  GAMMA FOR THE MIDTONES",
                              # Shares of the 12.3 s clip, on Matilda's "dark to bright"
                              # (2.4 s), "both ends" (4.8 s), "moves Black" (7.2 s) and
                              # "spread out" (9.8 s).
                              bars_at=0.02, empty_at=0.37, slide_at=0.57, fill_at=0.78)],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Levels, in Doctored."},
    "youtube": {
        "title": "Levels adjustment layers in Doctored",
        "description": "A quick tip: what a histogram shows, and how a Levels adjustment layer "
                       "fixes a hazy photo in Doctored. Drag Black and White in to the "
                       "histogram's ends, set the midtones with Gamma, and hide the layer to "
                       "compare.\n\nPhoto: rebecca johnston on Unsplash.",
        "tags": ["Doctored", "photo editing", "levels", "histogram", "adjustment layers",
                 "macOS"],
    },
}
