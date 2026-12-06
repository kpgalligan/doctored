"""Depth Blur on a photo that is sharp from front to back: a short quick tip (issue #90).

No explainer graphic: the app's own Output Depth Map Only shows what the model measured. The
app beats follow Filters > Neural Filters > Depth Blur... (EditorViewController.showDepthBlur,
DepthBlurSheet.swift): the depth model (Depth Anything V2 Small) and Vision's subject run once,
as the "Estimating Depth" job (`DepthBlurRun.capture`), and then DepthBlurSheetController
opens with Focus Subject on when Vision found a subject (`depth-blur-focus-subject`), the
Blur Center thumbnail (RadialBlurCenterAccessory's well, which the focal point is picked in),
the eight sliders (`depth-blur-<key>`: focal_distance, focal_range, blur_strength, ...), Output
Depth Map Only (`depth-blur-depth-only`), Output (`depth-blur-output`), Cancel and Apply. Every
control previews on the canvas; picking a point turns Focus Subject off, and Focus Subject
back on ignores the point (DepthBlurRun.params). Apply runs DepthBlurRun.apply on the layer as
one undo step. The well is `{"id": "blur-center"}` (DV-20; Radial, Motion and Lens Blur share
it), and `at` is a point of it as fractions from its top left.

The photo is lookout-wall.jpg (2592 x 1459, Joshua Earle on Unsplash, picsum 665): a man sits
on a stone wall at the left (x 0.13-0.27, y 0.25-0.62 of the photo), the wall runs from the
bottom left corner to the middle, and a valley and a city lie far below on the right. Checked
over MCP (depth_blur, render) in a background instance of the Release copy with the models
store, 2026-12-06. The depth map puts the wall's near end brightest, the man mid-grey and the
whole valley black. Vision finds the man; his median depth is 70 (0 nearest), the city's 99.
So the sheet's defaults (Focal Range 20, Blur Strength 50) soften the near wall but leave the
city almost sharp (about 4 px of disc on this 2592 px photo), which is why the story lowers
Focal Range to 0 and raises Blur Strength to 100: the valley then blurs by about 19 px and the
near wall by about 64, with the man held sharp. A focal point on the city (0.88, 0.62) at
those settings keeps the city sharp and blurs the man and the wall. The first depth_blur of a
launch took 5.1-5.4 s over MCP (the model's load and run, Vision, and a full-size apply), the
later ones 1.1-2.0 s, so the wait for the sheet is cut to 2 s; in takes 1-3 (2026-12-06) it
opened 0.85 s after the menu, under the "Estimating Depth" panel, and nothing was cut. Every
change in the sheet re-renders the whole photo (no proxy stage under 4.19 MP): 1.4 s after the
Blur Center click, about 2.3 s after Focus Subject, which is why that click holds 3.8 s.

The sheet is 420 pt wide and about 566 pt tall on this photo (the docs capture is 420 x 585 pt
with a 180 x 120 pt well; this photo's well is 180 x 101). The take records 1600 x 900 pt
(`content`), as Hue/Saturation does: macOS centres the sheet in the window, and at that size
the man shows left of it, the city right of it, and the captions' bar below it. The photo is
opaque, so the fit zoom shows no checkerboard (#92).
"""

# The city far below, right of the sheet, as fractions of the photo; the same point in the
# Blur Center well (the well shows the whole layer).
CITY = (0.88, 0.62)
MAN = (0.19, 0.42)        # his shoulder, left of the sheet
NEAR_WALL = (0.30, 0.86)  # the wall's near end, the brightest depth
SHORTENED = ["SHORTENED", "Estimating depth took {seconds:.0f} s"]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (lookout-wall.jpg is 2592 x 1459)."""
    def at(point):
        return [round(width * point[0]), round(height * point[1])]

    return [
        {
            "name": "Sharp from front to back",
            "zoom": False,  # the sheet opens at the end of the beat
            "say": "Everything here is sharp, from the wall to the city below. Choose Filters, "
                   "Neural Filters, Depth Blur.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": at(NEAR_WALL)}, "glide": 1.2,
                 "settle": 0.2},
                {"cue": "the city below", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(CITY)}, "glide": 1.1, "settle": 0.3},
                {"cue": "Depth Blur.", "lead": 0.2},
                {"action": "menu", "path": ["Filters", "Neural Filters", "Depth Blur…"],
                 "settle": 0.2},
                # The model's first run in the launch, then Vision: about 4 s (2026-12-06). The
                # sheet's own Output pop-up, so no Apply elsewhere in the window can end it.
                {"action": "wait", "until": {"id": "depth-blur-output"}, "timeout": 60,
                 "expect": 5, "settle": 0.8, "cut": {"keep": 2.0, "chip": SHORTENED}},
            ],
            "tail": 0.8,
        },
        {
            "name": "The depth map",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "A depth model on your Mac has mapped every distance. Output Depth Map Only "
                   "shows it: near is bright, far is dark.",
            "steps": [
                {"cue": "Output Depth Map Only", "lead": 0.3},
                {"action": "click", "target": {"id": "depth-blur-depth-only"}, "state": True,
                 "settle": 0.3},
                {"cue": "near is bright", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(NEAR_WALL)}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "far is dark", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(CITY)}, "glide": 1.0, "settle": 1.2},
                # Back to the photo, held before the next beat changes it.
                {"action": "click", "target": {"id": "depth-blur-depth-only"}, "state": False,
                 "settle": 0.4},
            ],
            "tail": 1.6,
        },
        {
            "name": "Blur by depth",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "say": "Focus Subject keeps him sharp. Lower Focal Range, raise Blur Strength, and "
                   "the valley falls away.",
            "steps": [
                {"cue": "Focus Subject", "lead": 0.3},
                {"action": "move", "target": {"id": "depth-blur-focus-subject"}, "glide": 0.8,
                 "settle": 0.1},
                {"cue": "keeps him sharp", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(MAN)}, "glide": 0.9, "settle": 0.2},
                # 20 -> 0 is about 32 pt of knob travel and 50 -> 100 about 80, both past the
                # driver's 10 pt nudge; the ends clamp, so a short landing changes little.
                {"cue": "Lower Focal Range", "lead": 0.4},
                {"action": "slide", "target": {"id": "depth-blur-focal_range"}, "value": 0,
                 "seconds": 0.8, "settle": 0.2},
                {"cue": "raise Blur Strength", "lead": 0.4},
                {"action": "slide", "target": {"id": "depth-blur-blur_strength"}, "value": 100,
                 "seconds": 1.0, "settle": 0.3},
                {"cue": "falls away", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(CITY)}, "glide": 0.9, "settle": 0.4},
            ],
            "tail": 1.8,  # hold the blurred valley
        },
        {
            "name": "A focal point, then Apply",
            "zoom": False,  # in the sheet, then the whole photo once it closes
            "say": "Click the city in Blur Center, and the focus moves there: now he goes soft. "
                   "Turn Focus Subject back on, and he's sharp again. Then Apply.",
            "steps": [
                {"cue": "Click the city", "lead": 0.3},
                {"action": "click", "target": {"id": "blur-center", "at": list(CITY)},
                 "settle": 0.3},
                {"cue": "now he goes soft", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(MAN)}, "glide": 1.0, "settle": 0.6},
                {"cue": "Turn Focus Subject", "lead": 0.3},
                # The preview has no proxy stage under 4.19 MP, so each change re-renders the
                # whole 3.8 MP photo: the well's click showed 1.4 s later, and Focus Subject
                # (which also sends the subject mask) had not shown 2.3 s later, when takes 1-2
                # pressed Apply. So hold here: the preview lands, then shows for about 1.5 s.
                {"action": "click", "target": {"id": "depth-blur-focus-subject"}, "state": True,
                 "settle": 3.8},
                {"cue": "Then Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.2},
                # The full-size filter: about 2 s on this photo, under its progress panel.
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 2.2, "settle": 0.6},
                {"action": "move", "target": {"canvas": at(MAN)}, "glide": 0.8, "settle": 0.8},
                {"action": "move", "target": {"canvas": at(CITY)}, "glide": 1.0, "settle": 0.4},
                # A beat's tail holds after its narration, and these steps outlast it: take 1
                # showed the applied photo for about 1.4 s before the outro card. This hold also
                # puts the beat's middle still on the sharp preview before Apply (about 19 s).
                {"action": "wait", "seconds": 2.8},
            ],
            "tail": 2.0,  # hold the applied result, no longer dimmed by the sheet
        },
    ]


STORY = {
    "slug": "depth-blur",
    "format": "short",
    "pages": ["depth-blur"],  # the public-docs/screens pages it belongs on
    "photo": "lookout-wall.jpg",
    "models": True,           # the depth model, from the read-only store
    "captions": True,
    "content": [1600, 900],   # the sheet sits between the man and the city, above the captions
    "title": {
        "kicker": "NEURAL FILTERS",
        "title": "Depth Blur",
        "subtitle": "Blur a photo by distance, with a depth model on your Mac.",
    },
    "intro": "Depth Blur blurs a photo by distance. Here's how.",
    "explain": [],  # the app's own depth map explains it, in the second beat
    "beats": beats,
    "outro": {"say": "That's Depth Blur, in Doctored."},
    "youtube": {
        "title": "Depth Blur in Doctored",
        "description": "A quick tip: Filters > Neural Filters > Depth Blur runs a depth model on "
                       "your Mac and blurs each part of a photo by its distance. Output Depth "
                       "Map Only shows the map, Focus Subject keeps the subject sharp, Focal "
                       "Range and Blur Strength set how much falls away, and a click in Blur "
                       "Center moves the focus. Apply is one undo step.\n\n"
                       "Photo: Joshua Earle on Unsplash.",
        "tags": ["Doctored", "photo editing", "depth blur", "background blur", "depth map",
                 "neural filters", "macOS"],
    },
}
