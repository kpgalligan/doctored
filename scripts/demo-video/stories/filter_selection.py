"""Filters in a Selection: a circle round a wind turbine's blades, the tower taken out of it,
the edge feathered, and Radial Blur's Spin run inside it, so only the blades turn. A short
quick tip (issue #90).

No explainer graphic: the sheet's live preview shows the blur inside the selection and the
still sky outside it. The app beats follow Tools > Ellipse Select Tool and a drag (the canvas's
marquee: corner to corner, committed as Select Ellipse), Tools > Rectangle Select Tool and an
Option-drag (Option subtracts, SelectionCombineMode.from; the drag step's `modifiers: ["opt"]`,
DV-19, which the cursor file cannot show, so the step's chip says it), then Select > Modify >
Feather... (FeatherSheetController, "Feather selection": one Radius slider on a log10 scale,
0.5-250 px from 4 px; log10(20) is 1.30), and Filters > Blur > Radial Blur...
(EditorViewController.showRadialBlur, SliderSheetController.radialBlur in BlurSheets.swift):
Amount (1-100, 10: the arc in degrees for Spin), Blur Method (Spin, the default) and Quality
(Good), then Blur Center (RadialBlurCenterAccessory, `{"id": "blur-center"}`), a well showing
the FRAME, the selection's bounding box cropped from the canvas, with the cross at its centre;
the footnote "one undo step", Cancel and Apply. The centre is a fraction of the frame
(FilterFrame), so a circle drawn round the hub puts the default (0.5, 0.5) on the hub with no
drag. Every change previews on the canvas through OperationCapture, which writes only through
the selection's coverage, and Apply runs the same kernel as one undo step.

The photo is road-turbines-1800.jpg (Andrea Boldizsar on Unsplash), road-turbines.jpg resized to
1800 x 1208. Take 1 (2026-12-07) ran on the 2400 x 1611 copy (road-turbines-2400.jpg): its Apply
took about 0.3 s, just past the progress panel's then 0.25 s reveal (`DocumentJobs.panelDelay`,
now 0.75 s), so "Reading pixels..." flashed over the turbine for two frames. Over MCP the apply took 0.24-0.29 s
at 2400 px, 0.18-0.20 s at 2000 and 0.14-0.17 s at 1800, so the take runs on the 1800 copy,
which is also under the sheet previews' 4.19 MP proxy threshold (ProxyScale.minCanvasPixels).
The strokes below are designed in the 2400 copy's pixels and scaled: a road curving through pale
dunes under a deep blue sky with wispy clouds above y 340, and two white turbines. The near
one's hub is at (750, 512), its three
blades reach about 190 px (tips near (880, 388), (565, 468) and (810, 687)), and its tower,
about 16 px wide (x 746-762), runs from the hub down to the dunes at about y 850. The far
turbine (hub near (1430, 635)) sits under the sheet and is left alone.
- The circle, (545, 307) to (955, 717), is 205 px round the hub, clear of most of the clouds.
  Spun inside it, the tower's top 200 px went to a faint smear and the tower looked cut below
  the rotor, so the beat takes the tower out with an Option-drag from (742, 528) to (766, 760),
  past the circle's foot; the feather (after both shapes, so the notch stays narrow) leaves the
  tower whole.
- Checked over MCP (select_ellipse, select_rect mode subtract, modify_selection feather 20,
  apply_filter radial_blur, render) in a background instance of a renamed copy of the Release
  app, 2026-12-06: Amount 30 leaves three streaked blades, 55-60 a soft disc; 45 turns them
  with each blade still readable at the hub. The feathered selection's bounds are x 527-973,
  y 289-734, centred on the hub, so the default centre is the hub. Each apply took
  0.26-0.31 s, a selection change 0.002-0.1 s, the feather 0.06 s, so no beat waits for work.
  A background parse of every run of the story passed, and its canvas targets resolved.

Layout: the take records 1600 x 900 pt of content (`content`), as Tilt-Shift does. In take 1 the
fitted photo spanned x 93-1268 and y 70-857 pt, so the circle sat at about x 360-560 and
y 220-420 pt of the content, under the menu chips' foot (158 pt). The sheets (Feather 420 x 240
pt, Radial Blur 420 x 401 pt: the well keeps the frame's square at 180 pt) are centred in the
window's frame, from x 590, so the turbine stays in view left of them while the preview
changes. The photo is opaque, so the fit zoom shows no checkerboard (#92).
"""

PHOTO_SIZE = (2400, 1611)               # the copy the strokes were designed on
HUB = (750, 512)
CIRCLE = ((545, 307), (955, 717))       # Ellipse Select's drag, corner to corner
TOWER = ((742, 528), (766, 760))        # the Option-drag down the tower, past the circle's foot
# log10 of the radius: about 16 px on the 1800 px photo, the 21 px take 1 gave the 2400 px copy
# (it aimed at 1.31 and landed at 20.8 px).
FEATHER = 1.2
AMOUNT = 45      # degrees of arc: the blades blur into a turn, still readable at the hub


def beats(width, height):
    """The app beats, for a photo of this size in pixels (road-turbines-1800.jpg is
    1800 x 1208); the strokes are designed in the 2400 x 1611 copy's pixels and scaled."""
    def at(point):
        return [round(point[0] * width / PHOTO_SIZE[0]), round(point[1] * height / PHOTO_SIZE[1])]

    beside = at((1040, 560))   # right of the blades, in clear sky, left of where the sheets sit
    below = at((470, 780))     # left of the tower, above the dunes
    return [
        {
            "name": "Select the blades",
            "say": "This turbine is standing still. Choose Ellipse Select, and drag a circle "
                   "round its blades. Then choose Rectangle Select, and Option-drag down the "
                   "tower to leave it out.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": beside}, "glide": 1.1, "settle": 0.3},
                {"cue": "Ellipse Select", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Ellipse Select Tool"], "settle": 0.3},
                {"cue": "drag a circle", "lead": 0.3},
                {"action": "drag", "from": {"canvas": at(CIRCLE[0])},
                 "to": {"canvas": at(CIRCLE[1])}, "seconds": 1.3, "settle": 0.4},
                {"cue": "Rectangle Select", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Rectangle Select Tool"], "settle": 0.3},
                {"cue": "Option-drag", "lead": 0.2},
                {"action": "drag", "from": {"canvas": at(TOWER[0])},
                 "to": {"canvas": at(TOWER[1])}, "modifiers": ["opt"], "seconds": 1.0,
                 "glide": 0.8, "settle": 0.4,
                 "chip": {"text": "⌥-drag  ·  Subtract from the selection"}},
                {"action": "move", "target": {"canvas": beside}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 1.0,  # the ants round the circle and down both sides of the tower
        },
        {
            "name": "Feather",
            "zoom": False,  # in the sheet: keep the turbine in the picture
            "say": "Choose Select, Modify, Feather, so the blur will fade out at the edge.",
            "steps": [
                {"cue": "Feather", "lead": 0.3},
                {"action": "menu", "path": ["Select", "Modify", "Feather…"], "settle": 0.3},
                {"action": "wait", "until": {"slider": "Radius:"}, "timeout": 10, "expect": 0.5,
                 "settle": 0.3},
                {"cue": "fade out", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Radius:"}, "value": FEATHER,
                 "seconds": 0.9, "settle": 0.4},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.8, "settle": 0.4},
                {"action": "move", "target": {"canvas": beside}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 0.8,
        },
        {
            "name": "Radial Blur",
            "zoom": False,  # in the sheet: keep the turbine in the picture
            "say": "Now choose Filters, Blur, Radial Blur. Blur Center frames the selection, "
                   "with its cross on the hub. Raise Amount, and only the blades spin.",
            "steps": [
                {"cue": "Radial Blur", "lead": 0.2},
                {"action": "menu", "path": ["Filters", "Blur", "Radial Blur…"], "settle": 0.3},
                {"action": "wait", "until": {"slider": "Amount:"}, "timeout": 10, "expect": 1,
                 "settle": 0.3},
                {"cue": "Blur Center", "lead": 0.3},
                # Just under the cross, so the arrow does not hide it.
                {"action": "move", "target": {"id": "blur-center", "at": [0.56, 0.64]},
                 "glide": 1.0, "settle": 0.3},
                {"cue": "Raise Amount", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Amount:"}, "value": AMOUNT,
                 "seconds": 1.0, "settle": 0.3},
                # Off the knob to beside the blades as the preview lands (about 0.3 s).
                {"cue": "only the blades", "lead": 0.2},
                {"action": "move", "target": {"canvas": below}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 2.0,  # hold the turning blades in the preview
        },
        {
            "name": "Apply",
            "zoom": False,  # the focus below holds the turbine instead
            # At the fit the rotor is about 210 pt across: zoomed, the turn and the sharp tower
            # read at 1080p.
            "focus": {"scale": 1.7, "beats": 1, "on": "moves"},
            "say": "Apply, and deselect. Only the selection changed, and its edge fades into "
                   "the sky.",
            "steps": [
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.2},
                # The full-size kernel: about 0.3 s here. The applied blades hold with their ants
                # for a second before Deselect.
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 0.5, "settle": 0.8},
                {"cue": "deselect", "lead": 0.2},
                {"action": "key", "keys": "cmd+d", "settle": 0.3,
                 "chip": {"text": "⌘D  ·  Deselect"}},
                # Below the rotor and right of it, clear of the blur: the focus centres here,
                # with the whole turbine in its frame.
                {"action": "move", "target": {"canvas": at((980, 790))}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 2.2,  # hold the spinning blades and the sharp tower
        },
    ]


STORY = {
    "slug": "filter-selection",
    "format": "short",
    "pages": ["filter-in-selection-radial-blur"],  # the public-docs/screens pages it belongs on
    "photo": "road-turbines-1800.jpg",
    "captions": True,
    # The sheets are centred in the window: at 1600 x 900 the turbine stays in view left of them.
    "content": [1600, 900],
    "title": {
        "kicker": "FILTERS",
        "title": "Filters in a Selection",
        "subtitle": "Blur only the part you select.",
    },
    "intro": "Here's how to run a filter on just one part of a photo.",
    "explain": [],  # the sheet's preview shows the blur inside the selection
    "beats": beats,
    "outro": {"say": "That's filters in a selection, in Doctored."},
    "youtube": {
        "title": "Run a filter inside a selection in Doctored",
        "description": "A quick tip: a filter changes only what is selected. Select a wind "
                       "turbine's blades with Ellipse Select, Option-drag with Rectangle Select "
                       "to take the tower out, feather the edge with Select > Modify > "
                       "Feather, then run Filters > Blur > Radial Blur: Blur Center frames the "
                       "selection, and Spin turns only the blades.\n\nPhoto: Andrea Boldizsar "
                       "on Unsplash.",
        "tags": ["Doctored", "photo editing", "selections", "radial blur", "feather",
                 "filters", "macOS"],
    },
}
