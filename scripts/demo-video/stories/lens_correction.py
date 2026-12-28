"""Lens Correction on an alley whose walls lean in toward the top: Vertical stands them up
against the sheet's grid, Auto scale fills the corners it empties, and Undo and Redo compare. A
short quick tip (issue #90).

No explainer graphic: the sheet's own alignment grid shows what a true vertical is. The app beats
follow Filters > Lens Correction... (EditorViewController.showLensCorrection,
LensCorrectionSheet.swift): a SliderSheetController titled "Lens Correction" with nine sliders
under five headings (Distortion, Chromatic Aberration, Vignette, Perspective, Transform), each
with a value that takes typing and the arrow keys (whole units, Angle tenths of a degree),
labelled "Distortion:", "Red/Cyan:", "Blue/Yellow:", "Vignette:", "Midpoint:", "Vertical:",
"Horizontal:", "Angle:" and "Scale:" (each 180 pt, the signed ones over the words for their two
ends; Vertical -100...100 from 0, about 1.1 units a point of knob travel; Scale 50...150 % from
100, about 0.56 a point), then the "Auto scale" checkbox (`lens-correction.auto-scale`, off when the sheet opens; ticked,
it holds Scale, disabled, at the smallest value with no empty edge), the Lens Profile pop-up (`lens-correction.profile`; this photo has no
EXIF, so it reads None and the line under it "No lens profile."), the Show Grid checkbox (on
whenever the sheet opens;
LensGridOverlay.swift lays a square grid over the canvas, lines every max(W, H)/16 px out from
the centre, for as long as the sheet is up), the footnote "one undo step", Cancel and Apply.
Every control previews on the canvas; Apply runs the core's `lens_correction` filter on the
layer as one undo step. The kernel (core sampling_lens.rs) maps each output point n (units of
half the longer side, about the centre) to the source point n / (1 + 0.004 v n.y): negative
Vertical widens the top, and what falls outside the picture turns transparent.

The photo is leaning-alley.jpg, 2250 x 1500: sergee bee's brick alley (picsum 1047) put through
that same map at Vertical +50 and cropped, so its walls lean in as a camera tilted up makes
them (CREDITS.md), and Vertical -50 stands them up again. Checked over MCP (apply_filter
lens_correction, render) in a background instance of a renamed copy of the Release app,
2026-12-06: each apply took 0.39-0.45 s and each render 0.1 s on this 3.4 MP photo, under the
sheet previews' 4.19 MP proxy threshold, so each preview lands well under a second after a knob
rests. Vertical -50 alone leaves the left wall's corner upright at x 718-725 (it ran from 687 at
its foot to 757 at the top) with a transparent band along the bottom (from y about 1412) and
wedges up both sides from the middle; Scale must reach 114 % to fill them (115 at -55), and
-45/116, -50/120 and -56/120 all render with no transparent pixel, so a slide that lands a few
units off is still filled. At Scale 120 the corner stands at x about 645.

Until 2026-12-27 the story dragged Scale to 120 by hand; Auto scale (c1dc1af2) now sets the fill
itself, about 114 % at Vertical -50, so the Scale beat ticks it instead.

Slides: Vertical travels about 45 pt (0 to -50), past the driver's 10 pt nudge (DV-18); black_white's 19-32 pt slides landed 5-7 units past their aims.

Layout: the take records 1600 x 900 pt (`content`), as Black & White and Depth Blur do, at zoom
0.5 (`view`): the corners the correction empties are transparent, and the take was recorded at
a zoom that avoided the seams the canvas's checkerboard then drew at a fractional zoom. The photo is then 1125 x 750 pt with its left edge about
118 pt into the content and its top about 91 pt down (estimated from the docs capture's rail,
rulers, panel and status bar; a background launch cannot size the window, as demo_prepare and a
menu step need a take); the sheet (420 x 616 pt on an 8-bit picture with no EXIF, as the jobs
probe's "lens sheet groups" measures it; the docs capture's 840 x 858 px predates its headings)
is centred in the window, about 590-1010 pt across and 142-758 down, so the left wall
(x below about 944 px) and the bottom-left wedge show left of it, and the photo's top 100 px
above it. Every canvas point a beat names is in those parts. The captions sit in the Layers
panel's empty column (`caption`, as export.py's SIDE_CAPTION does), because at the foot they
would cover the bottom band and wedges the Scale beat is about.

Canvas points are designed in the 2250 x 1500 photo's pixels and scaled to the photo given.
"""

# The left wall's corner, the line every beat traces: (foot, top) as the photo leans, after
# Vertical -50 and after Auto scale (about 114 %).
LEANING = ((687, 1290), (757, 40))
UPRIGHT = ((724, 1230), (719, 40))
SCALED = ((666, 1300), (660, 60))
GRID = ((703, 1250), (703, 60))   # the grid's third line left of centre, beside the corner
WEDGE = (60, 1440)                # the bottom-left corner Vertical empties and Auto scale fills
VERTICAL = -50
# In the Layers panel's empty column (about x 1554-1920 of the 1920 frame at 1600 x 900 pt):
# a 380 px box centred at x 1710, right of the photo's edge (about 1492) and below the
# Background row (1080-line units from the frame's centre; export.py's SIDE_CAPTION is 420).
# The box is about 404 px wide with its padding: at x 765 (centre 1725) take 1 cut its right
# edge off at the frame's.
SIDE_CAPTION = {"x": 750, "y": 240, "width": 380}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (leaning-alley.jpg is 2250 x 1500)."""
    def at(point):
        return [round(point[0] * width / 2250), round(point[1] * height / 1500)]

    return [
        {
            "name": "Walls that lean",
            "zoom": False,  # the sheet opens at the end of the beat
            "caption": SIDE_CAPTION,
            "say": "Tilt a camera up, and the walls lean in. Choose Filters, Lens Correction.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": at(LEANING[0])}, "glide": 1.0,
                 "settle": 0.2},
                # Up the corner, so the pointer draws the lean.
                {"cue": "lean in", "lead": 0.4},
                {"action": "move", "target": {"canvas": at(LEANING[1])}, "glide": 1.4,
                 "settle": 0.3},
                {"cue": "Lens Correction.", "lead": 0.2},
                {"action": "menu", "path": ["Filters", "Lens Correction…"], "settle": 0.3},
                {"action": "wait", "until": {"slider": "Vertical:"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.3},
            ],
            "tail": 1.2,  # the grid over the leaning walls
        },
        {
            "name": "Vertical",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SIDE_CAPTION,
            "say": "Its grid shows true verticals. Drag Vertical to the left, and the walls "
                   "stand up straight.",
            "steps": [
                # Down a grid line, beside the corner that crosses it.
                {"cue": "true verticals", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(GRID[1])}, "glide": 0.9,
                 "settle": 0.1},
                {"action": "move", "target": {"canvas": at(GRID[0])}, "glide": 1.2,
                 "settle": 0.2},
                {"cue": "Drag Vertical", "lead": 0.4},
                {"action": "slide", "target": {"slider": "Vertical:"}, "value": VERTICAL,
                 "seconds": 1.2, "settle": 0.3},
                # Up the corner again, now upright beside the grid line.
                {"cue": "stand up straight", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(UPRIGHT[0])}, "glide": 0.9,
                 "settle": 0.2},
                {"action": "move", "target": {"canvas": at(UPRIGHT[1])}, "glide": 1.2,
                 "settle": 0.3},
            ],
            "tail": 1.4,
        },
        {
            "name": "Auto scale",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            "say": "That leaves empty corners at the bottom. Tick Auto scale, and it fills the frame.",
            "steps": [
                {"cue": "empty corners", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(WEDGE)}, "glide": 1.0, "settle": 0.3},
                {"cue": "Tick Auto scale", "lead": 0.4},
                {"action": "click", "target": {"id": "lens-correction.auto-scale"},
                 "state": True, "glide": 0.8, "settle": 0.4},
                {"cue": "fills the frame", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(WEDGE)}, "glide": 1.0, "settle": 0.4},
            ],
            "tail": 2.0,  # hold the filled frame
        },
        {
            "name": "Apply, Undo and Redo",
            "zoom": False,  # the whole photo, no longer dimmed by the sheet
            "caption": SIDE_CAPTION,
            # A whole sentence between Undo and Redo, so the leaning walls hold about 2 s.
            "say": "Apply makes it one undo step. Undo brings back the leaning walls. Redo "
                   "stands them up again.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.2},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.5,
                 "settle": 0.3},
                {"action": "move", "target": {"canvas": at(SCALED[1])}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Undo brings", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: the walls lean"}},
                {"cue": "Redo", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0,
                 "chip": {"text": "⇧⌘Z  ·  Redo: upright"}},
            ],
            "tail": 2.0,  # hold the corrected alley before the outro
        },
    ]


STORY = {
    "slug": "lens-correction",
    "format": "short",
    "pages": ["lens-correction"],  # the public-docs/screens pages it belongs on
    "photo": "leaning-alley.jpg",
    "captions": True,
    # The sheet (420 x 429 pt) is centred in the window: at 1600 x 900 the left wall and the
    # bottom-left corner show beside it.
    "content": [1600, 900],
    # The corrected preview's empty corners are transparent: the take was recorded at zoom 0.5,
    # which avoided the checkerboard's seams then, and shows the whole 2250 x 1500 photo.
    "view": {"zoom": 0.5},
    "title": {
        "kicker": "FILTERS",
        "title": "Lens Correction",
        "subtitle": "Stand up walls that lean, and fix what the lens bends.",
    },
    "intro": "Lens Correction straightens leaning walls, and fixes a lens's distortion, colour "
             "fringes and vignetting.",
    "explain": [],  # the sheet's own grid shows the true verticals, in the second beat
    "beats": beats,
    "outro": {"say": "That's Lens Correction, in Doctored."},
    "youtube": {
        "title": "Lens Correction in Doctored",
        "description": "A quick tip: Filters > Lens Correction straightens walls that lean "
                       "in when a camera tilts up. Its grid shows true verticals; drag Vertical "
                       "until the walls stand straight, then raise Scale to fill the corners "
                       "the correction empties. The same sheet corrects barrel and pincushion "
                       "distortion, colour fringes and vignetting, and can apply a bundled "
                       "Lensfun profile for the camera and lens. Apply is one undo step."
                       "\n\nPhoto: sergee bee on Unsplash, its walls tilted for the "
                       "demonstration.",
        "tags": ["Doctored", "photo editing", "lens correction", "perspective correction",
                 "converging verticals", "architecture", "macOS"],
    },
}
