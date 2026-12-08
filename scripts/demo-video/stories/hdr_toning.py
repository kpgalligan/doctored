"""HDR Toning on a street that faces the sun: the Open Shadows preset lifts its black facades,
Detail brings out the brick, a larger Radius widens the glow, Exposure holds the clouds, and
Undo and Redo compare. A short quick tip (issue #90).

No explainer graphic: the canvas's live preview shows what Local Adaptation does. The take
opens the photo and converts it to 32-bit float over MCP before it records (`setup`:
convert_precision rgba32, structure preserve, the MCP side of Image > Mode > 32
Bits/Channel...; the catalog says it invents no HDR information), so the dialog shows its
Mode row and the 32-bit line, as the public-docs capture does. The app beats follow Image > Adjustments > HDR
Toning... (EditorViewController+HdrToning.swift, `showHdrToning`): one layer needs no flatten
prompt, and HdrToningSheetController opens on Local Adaptation at its defaults (Preset Default,
Radius 16 px, Strength 0.52, Detail +30 %, Saturation +20 %) with Mode 16 Bits/Channel. It
reads the Toning Curve's histogram once, then previews the flattened, toned document on the
canvas (`canvas.previewImage`) after each change, at full size: there is no proxy. The Preset
pop-up (`hdr-toning-preset-popup`) loads a built-in look's values silently and shows its
purpose under the row (Open Shadows: gamma 1.30, exposure +0.20, shadow +35, "Lifts dark
areas, for backlit subjects and interiors."). The sliders sit on label rows ("Radius:" 1-500
px, "Detail:" -100...300 %, "Exposure:" -5...5 under Tone and Detail; Exposure and Gamma's own
rows of the same names are hidden under Local Adaptation, so the label lookup finds the
pane's). OK (HdrToningRun) tones the document again as one job and publishes one undo step,
"HDR Toning", a 16-bit document.

The photo is sunset-street.jpg (Danka & Peter on Unsplash, picsum 320), 2689 x 1795: a street
shot into a low sun, its left facades near black (the sign and balcony about x 380-650, y
440-670; brick above, about x 190-770, y 100-380), the sun's glare at about x 1700-1800, y
450-600, a red-lit shop front and sun rays at the right (about x 2100-2690, y 575-1345), and a
pale sky with faint clouds at the top between the roofs (about x 1150-1800, y 0-450).
Checked over MCP in a background instance of a renamed copy of the Release app, 2026-12-06
(convert_precision, hdr_toning with each built-in preset and with explicit values, render at
1400 px): the conversion took 0.8-0.9 s, each hdr_toning 1.0-1.5 s (2.2 s for Hold
Highlights) and each undo 0.3 s, so a preview lands about 1.5 s after a knob rests and every
slide is held at least 2 s past that.
- Default: warmer, the facades a little lighter, the clouds kept.
- Open Shadows: the facades' brick and the sign come out of the black (the plainest change of
  the nine looks on this photo); the clouds go white.
- Then Detail 120: the brick's texture, and the JPEG's grain with it.
- Then Radius 100: a wider, softer glow around the sun and over the red shop front.
- Then Exposure -0.45 or -0.40: the clouds come back (the sky's mean level 0.90 at -0.40).
  At -0.62 the sun's clipped plateau in the JPEG shows as a flat grey patch with an edge, so
  the slide aims at -0.5. Highlight -100 does not bring them back (the sky's mean stays
  0.9995): Shadow and Highlight work on the already clipped result.
Each beat's run parsed in that instance (each with a bogus last step, so none started); the
menu, sheet and slides need a take. OK tones the document again under a progress panel
(HdrToningRun.compute, about 1.3 s here); take 1 showed the untoned street under it, because
OK cleared the preview first, so the preview now stays until the result publishes, and the
toning and its display are one "HDR Toning" panel revealed past DocumentJobs.panelDelay
(0.75 s). `wait {until: "idle"}` follows it, and the result holds
about 3.5 s before Undo.

Slides (180 pt sliders, about 160 pt of knob travel): Detail 30 -> 120 is about 36 pt, Radius
16 -> 105 about 28 pt (it lands near 95-100: the sliders track about 1.035 times the aim from
their centre, channel_mixer.py), Exposure +0.20 -> -0.5 about 11 pt, just past the driver's
10 pt nudge (DV-18).

Layout: take 1 (2026-12-06) logged the sheet at 420 x 989 pt on this 32-bit document, and
1010 pt while Open Shadows' purpose line shows under the Preset row; in the 1728 x 972 pt
content (the largest 16:9 window the built-in display holds) its OK row went 38 pt past the
bottom edge, half cut off, and the OK click landed out of the picture. So the take records
1728 x 1044 pt (`content`, taller than 16:9: the window frame is 1076 pt of the display's 1084
visible), which the cut fits to 1080 lines with black at its sides (about 66 px each), and no
beat zooms; at the default 720 pt the sheet would not fit (reported as dialog-too-tall). The
centred sheet covers about x 654-1074 pt of the content, frame x 743-1177: the left facades
show left of it and the right shop fronts right of it; the sky and the sun are under it until
OK. Every canvas point a beat names is in those strips. Captions sit over the dark street at
the bottom left (`SIDE_CAPTION`), and menu and key chips below the facades (`LOW_CHIP`), off
the brick the beats point at and left of the sheet.

Canvas points are designed in the 2689 x 1795 photo's pixels and scaled to the photo given.
"""

FACADE = (470, 330)    # the dark left facade, above the sign
SIGN = (560, 600)      # the sign and balcony on the left facade
BRICK = (700, 230)     # brick and windows high on the left facade
SHOPS = (2420, 1000)   # the red-lit shop front at the right, in the sun's rays
RIGHT = (2420, 560)    # the right facade above it
SKY = (1450, 250)      # the clouds between the roofs, under the sheet until OK
DETAIL = 120           # percent, from Default's (and Open Shadows') 30
RADIUS_AIM = 105       # px, from 16; lands near 95-100
EXPOSURE_AIM = -0.5    # stops, from Open Shadows' +0.20
# Over the dark street at the bottom left, left of the sheet (its edge about x 743 of the
# 1920 x 1080 frame): a 480 px box centred at x 430 (1080-line units from the frame's centre),
# below the sign.
SIDE_CAPTION = {"x": -530, "y": 330, "width": 480}
# Menu and key chips below the sign, above the captions (a chip's y is its foot, so it spans
# about frame y 490-600): the default chip (x 96, y 190) sits on the facade the beats are
# about. The menu chip, about 630 px wide, ends about 20 px left of the sheet (take 1's, from
# x 135, covered the sheet's edge).
LOW_CHIP = {"x": 96, "y": 600}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (sunset-street.jpg is 2689 x 1795)."""
    def at(point):
        return [round(point[0] * width / 2689), round(point[1] * height / 1795)]

    return [
        {
            "name": "Into the sun",
            "zoom": False,  # the sheet opens in this beat
            "caption": SIDE_CAPTION,
            "say": "Facing the sun, these facades are nearly black. Choose Image, Adjustments, "
                   "HDR Toning.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": at(FACADE)}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "nearly black", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(SIGN)}, "glide": 0.9, "settle": 0.2},
                {"cue": "HDR Toning.", "lead": 0.2},
                {"action": "menu", "path": ["Image", "Adjustments", "HDR Toning…"],
                 "settle": 0.3, "chip": LOW_CHIP},
                {"action": "wait", "until": {"slider": "Detail:"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.3},
                # Off the sheet to the facade while the histogram and the first preview land.
                {"action": "move", "target": {"canvas": at(FACADE)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            # The Default preview lands about 2 s after the sheet; it holds through this tail
            # and the next beat's first sentence, which changes nothing.
            "tail": 1.2,
        },
        {
            "name": "Open Shadows",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SIDE_CAPTION,
            "say": "Local Adaptation compresses the tones region by region. The Open Shadows "
                   "preset lifts the dark facades.",
            "steps": [
                {"cue": "region by region", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(RIGHT)}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Open Shadows", "lead": 0.4},
                {"action": "choose", "target": {"id": "hdr-toning-preset-popup"},
                 "item": "Open Shadows", "settle": 0.3},
                {"cue": "lifts the dark", "lead": 0.1},
                {"action": "move", "target": {"canvas": at(SIGN)}, "glide": 1.0, "settle": 0.3},
            ],
            # The preset's preview lands about 1.5 s after the choice and holds through this
            # tail and the next beat's lead.
            "tail": 1.6,
        },
        {
            "name": "Detail and Radius",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            # The Radius cue sits late in its sentence, so the Detail preview holds about 2 s.
            "say": "Raise Detail to bring out the brick. Under Edge Glow, a larger Radius "
                   "widens the glow around the light.",
            "steps": [
                {"cue": "Raise Detail", "lead": 0.4},
                {"action": "slide", "target": {"slider": "Detail:"}, "value": DETAIL,
                 "seconds": 0.9, "settle": 0.3},
                {"cue": "the brick", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(BRICK)}, "glide": 0.9,
                 "settle": 0.3},
                {"cue": "Radius widens", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Radius:"}, "value": RADIUS_AIM,
                 "seconds": 0.9, "settle": 0.3},
                {"cue": "around the light", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(SHOPS)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 2.2,  # the Radius preview lands about 1.5 s after the knob rests
        },
        {
            "name": "OK, Undo and Redo",
            "zoom": False,  # the sheet closes: keep the whole photo in the picture
            "caption": SIDE_CAPTION,
            # A whole sentence between OK's result and Undo, and between Undo and Redo, so
            # each holds about 2 s.
            "say": "Lower Exposure to hold the clouds, and click OK. The street is now 16 bits, "
                   "toned in one undo step. Undo shows the street as it was. Redo brings the "
                   "toning back.",
            "steps": [
                {"cue": "Lower Exposure", "lead": 0.4},
                {"action": "slide", "target": {"slider": "Exposure:"}, "value": EXPOSURE_AIM,
                 "seconds": 0.8, "settle": 0.3},
                {"cue": "click OK", "lead": 0.3},
                {"action": "click", "target": {"button": "OK"}, "settle": 0.2},
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 2,
                 "settle": 0.3},
                {"cue": "16 bits", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 1.0, "settle": 0.3},
                {"cue": "Undo shows", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": dict(LOW_CHIP, text="⌘Z  ·  Undo: as it was")},
                {"action": "move", "target": {"canvas": at(SIGN)}, "glide": 1.0, "settle": 0.2},
                {"cue": "Redo", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0,
                 "chip": dict(LOW_CHIP, text="⇧⌘Z  ·  Redo: toned")},
            ],
            "tail": 2.0,  # hold the toned street before the outro
        },
    ]


STORY = {
    "slug": "hdr-toning",
    "format": "short",
    "pages": ["hdr-toning"],  # the public-docs/screens pages it belongs on
    "photo": "sunset-street.jpg",
    "captions": True,
    # The sheet is 420 x 989 pt on a 32-bit document, 1010 with a look's purpose line, so the
    # content is taller than 16:9 and the cut pillarboxes it; see the docstring.
    "content": [1728, 1044],
    # Run over MCP after the photo opens and before the recording starts (`setup`, DV-20):
    # the dialog's 32-bit form, with its Mode row.
    "setup": [{"tool": "convert_precision", "args": {"mode": "rgba32", "structure": "preserve"}}],
    "title": {
        "kicker": "ADJUSTMENTS",
        "title": "HDR Toning",
        "subtitle": "Tone a 32-bit picture into 16 bits, and open its shadows.",
    },
    "intro": "HDR Toning tones a 32-bit picture into 16 or 8 bits, and opens its shadows.",
    "explain": [],  # the live preview shows each change
    "beats": beats,
    "outro": {"say": "That's HDR Toning, in Doctored."},
    "youtube": {
        "title": "HDR Toning in Doctored",
        "description": "A quick tip: Image > Adjustments > HDR Toning tones a 32-bit picture "
                       "into 16 or 8 bits. Its Local Adaptation method compresses the tones "
                       "region by region: the Open Shadows preset lifts dark facades in a "
                       "street shot into the sun, Detail brings out texture, a larger Radius "
                       "widens the glow around the light, and Exposure holds a bright sky. "
                       "The canvas previews every change, and OK is one undo step."
                       "\n\nPhoto: Danka & Peter on Unsplash.",
        "tags": ["Doctored", "photo editing", "HDR toning", "tone mapping", "local adaptation",
                 "32-bit", "shadows", "macOS"],
    },
}
