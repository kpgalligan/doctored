"""Filters > Blur > Tilt-Shift: a city seen from above turned into a miniature. A short quick
tip (issue #90).

The explainer draws the filter's geometry (graphics/dr-tiltshift.js: a drawn city, the focus
line and its cross, the Focus band and the Transition ramp, as the core's TiltShiftRadius computes
them); the app beats then do it in Doctored through the demo driver. Filters > Blur >
Tilt-Shift... (EditorViewController.showTiltShift, MotionLensBlurSheets.swift) opens a
SliderSheetController titled Tilt-Shift: four sliders on the house grid, labelled "Blur:" (1-100
px, 15), "Angle:" (-90...90 degrees, 0), "Focus:" and "Transition:" (0-100 % of the layer's
height, 15 and 25), each 180 pt wide with its readout; a muted note that Focus and Transition are
percentages of the layer's height (FilterNoteAccessory); then Blur Center (RadialBlurCenterAccessory,
`{"id": "blur-center"}`, DV-20), a 180 x 120 pt well showing the whole layer with a cross at
(0.5, 0.5), where a click or a drag places the centre (CenterWell.place, fractions from the top
left), and the band drawn over it (TiltShiftBand: the focus line through the cross, the Focus
edges solid, the Transition edges dashed, redrawn on every change); the footnote "one undo step",
Cancel and Apply. Every change previews the whole stack on
the canvas (ByteFilterPreview), and Apply runs the same kernel at full size as one undo step
(applyCapturedByteFilter). The kernel blurs each pixel by a disc whose radius is Blur x
clamp((d - Focus x H) / (Transition x H), 0, 1), d its distance from the line through the centre.

The photo is chicago-sunset.jpg (Kevin Young on Unsplash, picsum 1067), 2400 x 1600: Chicago
from a tower at sunset, the sky and the lake above a horizon at y 0.49, and the city's towers
from there to the foot, the tallest near (0.45-0.75, 0.55-0.8). It is picsum's 2400 x 1600 resize
of the 5000 x 3333 original, on purpose: above 4.19 MP (ProxyScale.minCanvasPixels) the sheet's
preview first shows a proxy sized to the canvas as displayed (ProxyDisplay), and the exact
preview runs the full-size kernel behind it, which took 6.3-9.5 s per Blur 100 apply over MCP on
the original. At 3.84 MP there is no proxy stage. Checked over MCP (apply_filter tilt_shift, render, undo) in a
background instance of a renamed copy of the Release app, 2026-12-06:
- The sheet's defaults (Blur 15, the centre at 0.5) barely show at fit. Blur 70 with the centre
  at 0.5 keeps the horizon and the far towers sharp and turns the near city to soft shapes.
- The centre at y 0.72 and Focus 5 % (Transition left at 25 %) keep one row of towers sharp,
  the green-roofed one (0.69, 0.71) among them, with the lake, the far city and the foreground
  soft: the miniature. Blur 50 was a little weak at fit and Blur 100 no better than 70.
- An apply took 0.32 s at the defaults, 0.71 s at Blur 50 and 1.15 s at Blur 70 with Focus 5 %
  (a narrower band blurs more pixels), so each preview lands about a second after a change.

Slides: Blur travels about 100 pt (15 to 70), Focus about 20 pt (15 to 4), past the driver's
10 pt nudge (DV-18). Take 1 landed Blur at 71 and Focus at 3, whose band still holds the row of
towers. The Blur Center drag moves the cross 26 pt down the 120 pt well (0.5 to 0.72).

Apply's full-size job runs about 1.5 s under its progress panel. Take 1 cleared the sheet's
preview first, so the photo as it was showed under the panel while the Undo line had already
begun; SliderSheetController.applyClicked now keeps the preview until the result publishes, and
Apply is a beat of its own, so the Undo line starts only once the result is on screen.

Layout: the sheet is 420 x 399 pt (jobs-probe "tilt-shift band well" prints it over a 3:2
fixture, so its well is this photo's 180 x 120 pt), well inside the default 720 pt of content.
The take records 1600 x 900 pt (`content`), as Black & White and Depth Blur do: macOS 26 centres
the sheet in the window's frame. Take 1's 351 pt sheet covered about x 590-1010 and y 261-612 pt
of the content, over about x 0.42-0.80 and y 0.24-0.72 of the fitted photo; the note row's 48 pt
grow it about 24 pt up and down. The towers left of it (x below 0.38) and the near city below
it (NEAR, at y 0.88) stay in view, which is where the pointer goes; at 1280 x 720 the sheet would
cover the band's middle and all but x 0.88-1 on the right. The photo is opaque, so the fit zoom
shows no checkerboard.
"""

BLUR = 70    # px; Blur 100 looked no stronger at fit (2026-12-06)
FOCUS = 4    # percent; a short slide lands short, about 5 is the aim
LINE = 0.72  # the band's height in the photo: the middle rows of towers
SIZE = 1000

FAR = (0.22, 0.52)      # the far city on the horizon, left of the sheet
TOWERS = (0.24, 0.71)   # a row of towers on the band, left of the sheet
NEAR = (0.6, 0.88)      # the near city below the sheet, above the captions


def card(title, footer, words):
    """A dr-tiltshift overlay, centred across the 1920 x 1080 frame and in the 880 px above where
    a two-line caption starts. Its box is size + 52 wide and 0.62 size + 151 tall. The line, the
    Focus band and the blur appear as the narration speaks `words` (`mark_words`)."""
    height = SIZE * 0.62 + 151
    props = {"title": title, "footer": footer, "size": SIZE, "line": 0.66, "focus": 0.07,
             "transition": 0.16, "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-tiltshift", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (chicago-sunset.jpg is 2400 x 1600)."""
    def at(point):
        return [round(width * point[0]), round(height * point[1])]

    return [
        {
            "name": "A city from above",
            "zoom": False,  # the sheet opens at the end of the beat
            "say": "Here's a city from high above. Choose Filters, Blur, Tilt-Shift.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": at(FAR)}, "glide": 1.2, "settle": 0.3},
                {"cue": "Tilt-Shift.", "lead": 0.2},
                {"action": "menu", "path": ["Filters", "Blur", "Tilt-Shift…"], "settle": 0.3},
                {"action": "wait", "until": {"slider": "Blur:"}, "timeout": 10, "expect": 1,
                 "settle": 0.4},
            ],
            # The defaults' preview (Blur 15) lands about 0.5 s after the sheet: hold it before
            # Blur moves, so the change reads as the slider's.
            "tail": 1.8,
        },
        {
            "name": "Raise Blur",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Raise Blur. Away from a sharp band, the city goes soft.",
            "steps": [
                {"cue": "Raise Blur", "lead": 0.4},
                {"action": "slide", "target": {"slider": "Blur:"}, "value": BLUR,
                 "seconds": 1.0, "settle": 0.3},
                # Off the knob to the near city as its preview lands (about 1 s).
                {"cue": "the city goes soft", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(NEAR)}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 2.0,  # hold the soft foreground under a sharp horizon
        },
        {
            "name": "Move the band, narrow Focus",
            "zoom": False,  # in the sheet
            "say": "Drag the cross in Blur Center down to the towers. Narrow Focus, and the "
                   "city looks like a model.",
            "steps": [
                {"cue": "Drag the cross", "lead": 0.4},
                {"action": "drag", "from": {"id": "blur-center", "at": [0.5, 0.5]},
                 "to": {"id": "blur-center", "at": [0.5, LINE]}, "seconds": 0.9, "settle": 0.3},
                {"cue": "to the towers", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(TOWERS)}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "Narrow Focus", "lead": 0.4},
                {"action": "slide", "target": {"slider": "Focus:"}, "value": FOCUS,
                 "seconds": 0.8, "settle": 0.3},
                {"cue": "looks like a model", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(TOWERS)}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "tail": 2.2,  # hold the miniature
        },
        {
            # A beat of its own, so the Undo line waits for the result: Apply's job shows its
            # progress panel for about 1.5 s, and take 1's "Undo shows the photo as it was"
            # began over that panel.
            "name": "Apply",
            "zoom": False,  # keep the whole photo in the picture
            "say": "Apply it, as one undo step.",
            "steps": [
                {"cue": "Apply it", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.2},
                # The full-size kernel: about 1.5 s on this photo, its panel included.
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 1.5, "settle": 0.4},
                {"action": "move", "target": {"canvas": at(TOWERS)}, "glide": 0.9,
                 "settle": 0.2},
            ],
            "tail": 2.0,  # hold the applied miniature before Undo
        },
        {
            "name": "Undo and Redo",
            "zoom": False,  # keep the whole photo in the picture
            # "Undo shows ... sharp." holds the photo about 2.5 s before Redo.
            "say": "Undo shows the photo as it was, every tower sharp. Redo brings the "
                   "miniature back.",
            "steps": [
                {"cue": "Undo shows", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: the photo as it was"}},
                {"cue": "Redo brings", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+z", "settle": 0.8,
                 "chip": {"text": "⇧⌘Z  ·  Redo: the miniature"}},
            ],
            "tail": 1.5,  # with "the miniature back.", about 2.7 s on the result
        },
    ]


STORY = {
    "slug": "tilt-shift",
    "format": "short",
    "pages": ["tilt-shift"],  # the public-docs/screens pages it belongs on
    "photo": "chicago-sunset.jpg",
    "captions": True,
    # The sheet (420 x 399 pt) is centred in the window: at 1600 x 900 the towers left of it and
    # the near city below it stay in view.
    "content": [1600, 900],
    "title": {
        "kicker": "FILTERS",
        "title": "Tilt-Shift",
        "subtitle": "Make a real city look like a model.",
    },
    "intro": "Turn a real city into a miniature with Tilt-Shift.",
    "explain": [
        {
            "name": "A sharp band",
            "say": "Tilt-Shift keeps a band sharp along a line. Focus sets its width, and "
                   "Transition how gently the blur grows.",
            "overlays": [card("TILT-SHIFT: A SHARP BAND",
                              "FOCUS: ITS WIDTH  ·  TRANSITION: THE BLUR GROWS",
                              ["band sharp", "Focus", "Transition"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Tilt-Shift, in Doctored."},
    "youtube": {
        "title": "Tilt-Shift in Doctored",
        "description": "A quick tip: Filters > Blur > Tilt-Shift keeps a band sharp along a "
                       "line and blurs away from it, so a city seen from above looks like a "
                       "model. Raise Blur, drag the cross in Blur Center onto the towers, "
                       "narrow Focus, and Apply as one undo step; Undo and Redo compare."
                       "\n\nPhoto: Kevin Young on Unsplash.",
        "tags": ["Doctored", "photo editing", "tilt-shift", "miniature effect", "blur",
                 "filters", "macOS"],
    },
}
