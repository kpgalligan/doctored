"""Crop and Straighten, as a quick tip: level a tilted horizon with the Crop tool's Draw line,
frame the result at 16 : 9 and commit both as one crop (issue #90).

Everything happens in the Crop tool's options bar and on the canvas, with no sheet
(EditorViewController+Crop.swift). The box opens over the whole canvas with the Original ratio
and the thirds grid (ToolOptions.swift's defaults). Draw line (`crop.straighten.line`, a
checkbox) turns the next press on the canvas into a line; a line at least 4 screen points long
sets the Straighten angle that levels it, unchecks itself, and the box re-fits inside the
turned photo (`cropMouseUp`, `CropFit`), so no transparent corner shows. Ratio (`crop.ratio`,
an options-bar pop-up) keeps the box's top-left corner and re-derives its height, so a 16 : 9
box from the fitted 3 : 2 one sits against the top of the photo; a drag inside the box moves it
down (`movedInsideRotation` keeps it inside the turned photo). Return commits the straighten and
the crop as one Crop step (`commitCropSession`); the canvas then fits the new size and the box
reopens over all of it, so the story presses V for the Move tool before Undo and Redo.

The photo is lifeguard-tilted.jpg, 1500 x 1000: Fré Sonneveld's lifeguard tower on a beach at
dusk (picsum 641), turned 3.5 degrees clockwise with the corners cropped away, which with the
original's own lean puts the horizon about 4 degrees downhill to the right: y = 484 + 0.0707 x,
measured from the sea/sky edge at seven columns. Checked over MCP on a background copy of the
Release app, 2026-12-06: fit_crop with the story's line [80, 490, 1420, 585] answers 4.055
degrees and the box (74, 49) 1352 x 902; at 16 : 9 the box is 1352 x 760 from y 49 and may slide
down to y 191; the story's 80 px move (y 129) fits unchanged; the straightened crop commits in
0.14 s. detect_horizon (the Auto button) answers 3.875 degrees in 0.04-0.1 s.

The straighten preview turns the photo under the level box, and the canvas's checkerboard shows
in the corner wedges it uncovers. At a fractional zoom that checkerboard draws a hairline at
every tile (#92), so the take runs at zoom 0.5 (`view`), and the photo is 1500 x 1000 so that
0.5 shows all of it (750 x 500 pt) in the canvas of a 1280 x 720 window. After the commit the
canvas fits the cropped photo, which covers the whole canvas, so no checkerboard shows there.

Canvas points are designed in the 1500 x 1000 photo's pixels and scaled to the photo given.
"""

LINE_FROM, LINE_TO = (80, 490), (1420, 585)  # along the tilted horizon, left to right
GRAB = (760, 380)    # inside the 16 : 9 box (74, 49, 1352 x 760), clear of its handles
MOVE = 80            # px down: the horizon lands just below the middle, the tower's feet clear
# The app beats' captions sit lower and narrower than the Caption preset (0, 410; 1536 wide):
# at zoom 0.5 the photo's bottom edge is at 935 of 1080 lines, and the preset's bar covered the
# box's bottom edge and handles as the line said "its box covers the whole photo" (take 1); x -40
# keeps the bar clear of the Layers panel's buttons and the zoom control.
CAPTION = {"x": -40, "y": 462, "width": 1060}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (lifeguard-tilted.jpg is
    1500 x 1000)."""
    def at(x, y):
        return [round(x * width / 1500), round(y * height / 1000)]

    return [
        {
            "name": "A tilted horizon",
            "zoom": False,  # keep the whole photo in the picture
            "say": "This beach photo leans: the horizon runs downhill. Choose the Crop tool, "
                   "and its box covers the whole photo.",
            "steps": [
                {"action": "wait", "seconds": 0.5},
                # Along the horizon, so the pointer shows the tilt.
                {"action": "move", "target": {"canvas": at(*LINE_FROM)}, "glide": 1.1,
                 "settle": 0.1},
                {"action": "move", "target": {"canvas": at(*LINE_TO)}, "glide": 1.6,
                 "settle": 0.3},
                {"cue": "Choose the Crop tool", "lead": 0.4},
                {"action": "click", "target": {"tool": "crop"}, "glide": 1.0, "settle": 0.5},
                {"cue": "its box", "lead": 0.3},
                # The box's top-right handle, at the photo's corner.
                {"action": "move", "target": {"canvas": at(1490, 10)}, "glide": 1.1,
                 "settle": 0.5},
            ],
            "tail": 0.8,
            "caption": CAPTION,
        },
        {
            "name": "Draw a line along the horizon",
            "zoom": False,  # the line spans the photo
            "say": "Check Draw line, and drag along the horizon. The photo turns level, and the "
                   "box shrinks to stay inside it. The Auto button can find a horizon for you, "
                   "too.",
            "steps": [
                {"cue": "Check Draw line", "lead": 0.4},
                {"action": "click", "target": {"id": "crop.straighten.line"}, "glide": 1.0,
                 "settle": 0.3},
                # The press lands on "drag" and the release, which turns the photo, before
                # "The photo turns level".
                {"cue": "drag along the horizon", "lead": 0.7},
                {"action": "drag", "from": {"canvas": at(*LINE_FROM)},
                 "to": {"canvas": at(*LINE_TO)}, "seconds": 1.5, "glide": 0.8, "settle": 0.6},
                {"cue": "the box shrinks", "lead": 0.2},
                # The fitted box's top-left corner, beside the wedge the turn uncovered.
                {"action": "move", "target": {"canvas": at(70, 45)}, "glide": 1.0,
                 "settle": 0.8},
                {"cue": "The Auto button", "lead": 0.3},
                {"action": "move", "target": {"id": "crop.straighten.auto"}, "glide": 1.0,
                 "settle": 0.6},
            ],
            "tail": 1.0,
            "caption": CAPTION,
        },
        {
            "name": "A 16 by 9 frame",
            "zoom": False,  # keep the whole photo in the picture
            "say": "Set Ratio to 16 by 9, then drag the box down to frame the tower.",
            "steps": [
                {"cue": "Set Ratio", "lead": 0.4},
                {"action": "choose", "target": {"id": "crop.ratio"}, "item": "16 : 9",
                 "glide": 1.0, "settle": 0.9},
                {"cue": "drag the box", "lead": 0.5},
                {"action": "drag", "from": {"canvas": at(*GRAB)},
                 "to": {"canvas": at(GRAB[0], GRAB[1] + MOVE)}, "seconds": 1.0, "glide": 0.9,
                 "settle": 1.0},
            ],
            "tail": 1.2,
            "caption": CAPTION,
        },
        {
            "name": "Crop",
            "zoom": False,  # keep the whole photo in the picture
            "say": "Press Return to straighten and crop in one step. Undo shows the tilted "
                   "original. Redo brings the straightened crop back.",
            "steps": [
                {"cue": "Press Return", "lead": 0.2},
                {"action": "key", "keys": "return", "settle": 1.6,
                 "chip": {"text": "Return  ·  Crop"}},
                # The box reopens over the cropped photo; the Move tool shows it clean.
                {"action": "key", "keys": "v", "settle": 0.6,
                 "chip": {"text": "V  ·  Move tool"}},
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: the tilted original"}},
                {"cue": "Redo", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0,
                 "chip": {"text": "⇧⌘Z  ·  Redo: straightened and cropped"}},
            ],
            "tail": 1.5,
            "caption": CAPTION,
        },
    ]


STORY = {
    "slug": "crop",
    "format": "short",
    "pages": ["crop", "crop-straighten"],
    "photo": "lifeguard-tilted.jpg",
    "captions": True,
    # Zoom 0.5, not fit: the straighten preview uncovers the checkerboard in the canvas's
    # corners, which draws a hairline at every tile at a fractional zoom (#92).
    "view": {"zoom": 0.5},
    "title": {
        "kicker": "CROP",
        "title": "Crop and Straighten",
        "subtitle": "Level a tilted horizon and crop to a ratio, in one step.",
    },
    "intro": "A tilted horizon is a quick fix. Here is how the Crop tool straightens and crops "
             "a photo in one step.",
    "explain": [],  # a quick tip: the title goes straight to the app
    "beats": beats,
    "outro": {"say": "That's Crop and Straighten, in Doctored."},
    "youtube": {
        "title": "Straighten and crop a photo in Doctored",
        "description": "A quick tip: the Crop tool levels a tilted horizon and crops in one "
                       "step. Check Draw line and drag along the horizon: the photo turns "
                       "level under the box, which shrinks to stay inside the photo, so the "
                       "crop has no empty corners (the Auto button can find the horizon for "
                       "you). Set Ratio to 16 : 9, drag the "
                       "box to frame the picture, and press Return.\n\nPhoto: Fré Sonneveld "
                       "on Unsplash, turned for the demonstration.",
        "tags": ["Doctored", "photo editing", "crop", "straighten", "horizon", "macOS"],
    },
}
