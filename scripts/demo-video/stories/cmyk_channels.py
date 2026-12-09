"""CMYK and Channels: a photo converted to CMYK through Image > Mode > CMYK Color..., then the
Channels tab's four ink rows, each ink shown alone on the canvas, and back to the composite.
A short quick tip (issue #90).

No explainer graphic: the canvas shows each plate as its row is clicked, and the striped wall
makes the four plates tell apart at a glance.

Image > Mode > CMYK Color... (EditorViewController.convertToCMYKMode) presents
CmykModeSheetController in its CMYK arm: the Profile popup (`cmyk-mode-profile`, "U.S. Web
Coated (SWOP) v2 (working)" on this Mac with Color Settings untouched), Intent
(`cmyk-mode-intent`, Relative Colorimetric), Black point compensation (on) and Flatten image
(off, disabled: a one-layer photo needs no flatten), above Cancel and Apply (`cmyk-mode-apply`,
whose key equivalent is Return, makeButtonRow). Apply runs commitColorMode: the conversion job
(PrecisionCapturedWork, then the display, as one "Converting to CMYK Color" panel revealed past
DocumentJobs.panelDelay, 0.75 s) and one
undo step. The status bar's mode segment (`status-mode`, updateStatus) then reads CMYK and the
profile's name, "U.S. Web Coated (SWOP) v2".

Every run after the conversion is a demo_run on a CMYK document, which the CMYK gate refused in
the first background check ("demo_run is unavailable in a CMYK document", and demo_prepare and
set_view the same). Since DV-23 every colour mode answers demo_prepare and demo_run
(`.everyMode`), and a CMYK document answers get_view and set_view; the first beat's own last
run, the move to the status bar, is already on the CMYK document.

The sheet's hint carried CmykDocument.limitation, the whole list of what a CMYK document can do
(about 3,100 characters), which made the sheet about 1,070 pt tall, past the 720 pt content at
both edges (macOS 26 centres a sheet in its window's frame). This batch cut the hint to what the
conversion does and one sentence on RGB (CmykModeSheetController.inkNote), so the whole sheet,
about 400 pt, sits in the middle of the window and the beat clicks Apply.

The Channels tab (`{"tab": "Channels"}`, ChannelsPanelViewController) of a CMYK document lists
the composite row "CMYK" and one row per ink, "Cyan", "Magenta", "Yellow" and "Black" (meta
line "active layer's ink"), each with a thumbnail of its plate, ink dark; its footer counts
alpha and spot channels only, and with none it shows no count. Selecting a row (`{"row": name}`, aimed at the name's text;
the fixed rows' name fields are not editable) makes it the edit target and reveals it
(revealOnSelect): an ink row puts that ink of the composite, on paper and ink dark, on the
canvas in grayscale (EditorViewController.refreshChannelDisplay, `.ink`), and the CMYK row puts
the colour composite back. Neither is an undo step. In the background check `{"row"}` resolved
an RGB document's Channels rows (RGB, Red, Green and Blue, ChannelCellView) once a workspace had
shown the tab, and each beat's runs parsed; the CMYK rows need a take (and the need above).

The photo is striped-wall.jpg (Sérgio Rola on Unsplash), 4472 x 2803: a navy louvred grille
across the top (y 0-590), then horizontal stripes about 195 px tall in four columns (seams near
x 904, 2236 and 3569): red, white and yellow in turn. Checked over MCP in a background instance
of a renamed copy of the Release app, 2026-12-06 (convert_mode cmyk, render of each ink,
sample_color): the conversion took 1.2 s and each ink render 0.2 s. Ink read off the plates
(0-255, 255 = full ink):
- Red stripes: magenta 231-253, yellow 194-251, cyan and black under 13. Yellow stripes:
  yellow 206-253, magenta 33-80. White stripes: cyan 24-42, the rest under 33.
- The grille: cyan 148-225, magenta 99-238, yellow 37-161, black 14-108 in its slats; the only
  black on the wall, and the only cyan above a light tint.
So the Cyan and Black plates are white but for the grille, Magenta is dark on the red stripes
alone, and Yellow is dark on the red and the yellow stripes: red is printed as magenta plus
yellow. Points: a red stripe (1500, 1300), a yellow stripe (1500, 1700), the grille (1700, 300)
and (2800, 300).

Layout: the default 1280 x 720 pt content; the photo fitted. Every beat takes "zoom": False:
the first is in a sheet, and in the third and fourth the plate on the canvas is the point, with
the clicked row at the window's right edge. The Channels tab's beat takes a focus on where its
moves rest (the four ink rows) instead, so their names and plate thumbnails are large while
they are named. `--plan` (2026-12-07): about 60 s; take 3 is the cut, 55.6 s at -14.0 LUFS.
Take 1 showed the previous target's name left in accent after a row click (the CMYK row's name
stayed blue over the Magenta plate); ChannelCellView.setTargetHighlight now restyles the name
with the thumbnail ring.
"""

RED = (1500, 1300)       # a red stripe, second column
YELLOW = (1500, 1700)    # a yellow stripe, second column
GRILLE = (1700, 300)     # the louvred grille across the top
GRILLE_RIGHT = (2800, 300)
MIDDLE = (2236, 1500)    # the middle of the wall


def beats(width, height):
    """The app beats, for a photo of this size in pixels (striped-wall.jpg is 4472 x 2803)."""
    def at(point):
        x, y = point
        return [round(x * width / 4472), round(y * height / 2803)]

    def row(name, glide=0.7, settle=0.3):
        return {"action": "click", "target": {"row": name}, "glide": glide, "settle": settle}

    return [
        {
            "name": "Convert to CMYK",
            "zoom": False,  # a sheet
            # "to convert" to "status bar" covers the conversion (1.2 s over MCP); the
            # Profile popup the pointer rests on names the working CMYK profile.
            "say": "Choose Image, Mode, CMYK Color, and press Apply to convert. The status bar "
                   "now reads CMYK.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": at(MIDDLE)}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "CMYK Color", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Mode", "CMYK Color…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "cmyk-mode-profile"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.2},
                # The Profile popup: the working CMYK profile the ink is computed for.
                {"action": "move", "target": {"id": "cmyk-mode-profile"}, "glide": 0.8,
                 "settle": 0.3},
                # The pointer rests on Apply from its word and clicks on "convert": take 2's
                # click on "Apply" put the beat's middle still on the sheet fading out.
                {"cue": "press Apply", "lead": 0.4},
                {"action": "move", "target": {"id": "cmyk-mode-apply"}, "glide": 0.6,
                 "settle": 0.1},
                {"cue": "convert", "lead": 0.05},
                {"action": "click", "target": {"id": "cmyk-mode-apply"}, "glide": 0.1,
                 "settle": 0.2},
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 2.5, "settle": 0.3},
                {"cue": "status bar", "lead": 0.3},
                {"action": "move", "target": {"id": "status-mode"}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 1.2,  # the status bar's "CMYK"
        },
        {
            "name": "The Channels tab",
            # The four ink rows and their plate thumbnails, large while they are named.
            "zoom": False,
            "focus": {"scale": 1.6, "beats": 1, "on": "moves"},
            "say": "Open the Channels tab: one channel for each ink, Cyan, Magenta, Yellow and "
                   "Black.",
            "steps": [
                {"cue": "Channels tab", "lead": 0.4},
                {"action": "click", "target": {"tab": "Channels"}, "glide": 1.0,
                 "settle": 0.4},
                {"cue": "Cyan", "lead": 0.2},
                {"action": "move", "target": {"row": "Cyan"}, "glide": 0.5, "settle": 0.1},
                {"cue": "Magenta", "lead": 0.2},
                {"action": "move", "target": {"row": "Magenta"}, "glide": 0.4, "settle": 0.1},
                {"cue": "Yellow", "lead": 0.2},
                {"action": "move", "target": {"row": "Yellow"}, "glide": 0.4, "settle": 0.1},
                {"cue": "Black", "lead": 0.2},
                {"action": "move", "target": {"row": "Black"}, "glide": 0.4, "settle": 0.2},
            ],
            "tail": 1.0,
        },
        {
            "name": "One ink at a time",
            "zoom": False,  # the plate on the canvas is the point; the rows are at the edge
            # Each plate holds from its row's click to the next row's, 2 s or more.
            "say": "Click one to see that ink alone; dark means more ink. Cyan is only in the "
                   "grille. Magenta is in the red stripes. Yellow is in the red and yellow "
                   "ones: red is magenta plus yellow. Black is only in the grille.",
            "steps": [
                {"cue": "Click one", "lead": 0.3},
                row("Cyan"),
                {"cue": "only in the grille", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(GRILLE)}, "glide": 0.9,
                 "settle": 0.2},
                # Magenta's line is the shortest: its click lands on the word, and Yellow's a
                # little after its own, so the plate holds about 2.4 s (take 1: 2.0 s).
                {"cue": "Magenta", "lead": 0.7},
                row("Magenta", glide=0.7),
                {"cue": "red stripes", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(RED)}, "glide": 0.8, "settle": 0.2},
                {"cue": "Yellow is", "lead": 0.3},
                row("Yellow", glide=0.7),
                {"cue": "red and", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(RED)}, "glide": 0.8, "settle": 0.1},
                {"cue": "yellow ones", "lead": 0.1},
                {"action": "move", "target": {"canvas": at(YELLOW)}, "glide": 0.5,
                 "settle": 0.2},
                {"cue": "Black is", "lead": 0.5},
                row("Black", glide=0.8),
                {"cue": "only in the grille", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(GRILLE_RIGHT)}, "glide": 0.9,
                 "settle": 0.2},
            ],
            "tail": 1.2,  # the Black plate
        },
        {
            "name": "Back to CMYK",
            "zoom": False,
            "say": "Click CMYK to see all four inks together again.",
            "steps": [
                {"cue": "Click CMYK", "lead": 0.3},
                row("CMYK", glide=0.8),
                {"action": "move", "target": {"canvas": at(MIDDLE)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 1.4,  # the colour wall, about 4 s from the click, before the outro
        },
    ]


STORY = {
    "slug": "cmyk-channels",
    "format": "short",
    "pages": ["cmyk-channels", "channels-panel"],  # the public-docs/screens pages
    "photo": "striped-wall.jpg",
    "captions": True,
    "title": {
        "kicker": "COLOUR",
        "title": "CMYK and Channels",
        "subtitle": "See the four inks a press prints.",
    },
    "intro": "Here's how to see the four inks a press prints.",
    "explain": [],  # each plate shows on the canvas as its row is clicked
    "beats": beats,
    "outro": {"say": "That's CMYK and the Channels panel, in Doctored."},
    "youtube": {
        "title": "Convert to CMYK and see each ink in Doctored",
        "description": "A quick tip: Image > Mode > CMYK Color… converts a photo into the ink of "
                       "the working CMYK profile. The Channels tab then lists one channel per "
                       "ink: Cyan, Magenta, Yellow and Black. Click one to see that ink alone, "
                       "darker where it prints more, and click CMYK to see all four together "
                       "again.\n\nPhoto: Sérgio Rola on Unsplash.",
        "tags": ["Doctored", "photo editing", "CMYK", "channels", "print", "color modes",
                 "macOS"],
    },
}
