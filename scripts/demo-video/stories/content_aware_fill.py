"""Edit > Content-Aware Fill: a kid taken out of a skatepark bowl. A short quick tip (issue #90).

No explainer: the sheet itself shows the idea (green source area, red exclusions, Before and
After). Edit > Content-Aware Fill... (EditorViewController.contentAwareFill) opens
ContentAwareFillSheetController over the current selection, and it differs from the Remove
tool's Content-Aware mode: Remove fills each brush stroke as soon as it is let go, while this
sheet fills a selection, lets the source area be edited, and shows an exact candidate before
Apply publishes it (Cancel discards it). viewDidAppear prepares a first candidate at once;
every change (Output, a source rectangle) invalidates it ("Settings changed. Prepare a new final
result.") until Prepare Final Result (`caf.prepare`) runs again, and Apply (`caf.apply`) is
enabled only while a candidate is ready, so `wait {until: {"button": "Apply"}}` follows each.
The rows: Sample (`caf.sample`), Ignore adjustment layers, Output (`caf.output`: This Layer or
New Layer); Ring (px) 48 (`caf.ring`), Seed 0, Prepare Final Result; the source tool pop-up
(`caf.sourceMode`: Pan, Include/Exclude Brush, Include/Exclude Rectangle; Exclude Brush by
default), Radius (px), Include All, Exclude All, then the Source Area / Before / After
(`caf.compare`) and Fit / 100% (`caf.zoom`) segmented controls; the preview (`caf.source`,
ContentAwareFillCanvasView, 926 x 330 pt, `PREVIEW_HEIGHT`) and the status line.

The preview is not laid out in image pixels, so `{"canvas"}` does not reach it (DV-15's list
names the document canvas, Select and Mask's and Liquify's previews only); the story aims with
`{"id": "caf.source", "at": [x, y]}` (DV-19) instead. At Fit the photo (4022 x 2681) is scaled
by min(926 / 4022, 330 / 2681) = 0.1231 to 495 x 330 pt, centred with 215.5 pt bars each side,
so a pixel (px, py) is at ((215.5 + 0.1231 px) / 926, 0.1231 py / 330). The rectangle mode keeps
the press and the release as opposite corners (ContentAwareFillCanvasView.gestureOperation), so
a `drag` draws it. At 100% one image pixel is one backing pixel (0.5 pt on the Retina display a
take records), centred on the selection's bounds (the lasso round the kid, about (2249, 1322)):
the kid sits in the middle, about 78 x 122 pt. Segment centres were read off the docs capture
(content-aware-fill.sheet): After at 0.87 and Before at 0.6 of `caf.compare`, 100% at 0.72 of
`caf.zoom`.

Take 1's sheet was 970 x 774 pt (its title, a five-line hint, three rows, a 430 pt preview, the
status line and the buttons, with nothing to scroll), taller than the default 720 pt of content,
so the take records 1440 x 810 pt (`content`). The sheet is now about 970 x 659 pt (a one-line
hint, the 330 pt preview and a three-line status line), which a 720 pt window holds; `content`,
the captions and the chip below still follow take 1's layout. In take 1 the sheet covered all
but 235 pt each side of the window, and its status line, Cancel and Apply sat where the captions
do, so the sheet's beats move their captions onto the foot of the preview
(`caption`, build.place_captions), and the menu chip goes to the bottom left, below the status
line and left of Cancel (a menu step's `chip`). Take 1 showed the 100% view drawn over the whole
sheet (ContentAwareFillCanvasView did not clip to its bounds); the view now sets clipsToBounds.

The photo is skatepark-sunset.jpg (Matteo Paganelli on Unsplash, picsum 904), 4022 x 2681: a
skater in the air over a concrete bowl at sunset, and behind him a kid in a striped top standing
in the bowl with a board, about 156 x 255 px at (2172-2328, 1195-1450). Checked over MCP in a
background instance of the Release copy, 2026-12-06 (select_freehand on the lasso below,
preview_content_aware_fill, content_aware_fill, render): Ring 48, Sample Current Layer, the
skater excluded (x 1560-2050, y 930-1650) and Output New Layer take the kid out cleanly; the
bowl's wall and its coping carry on behind, with a faint warm smudge where the kid's head met
the coping. A candidate took 0.7-0.8 s (the sheet prepares about as fast; MCP adds the PNG
encoding), Apply 0.01 s; the new layer is named Content-Aware Fill, and the history reads
Initial State, Freehand Lasso, Content-Aware Fill. The skater lies outside the effective ring
(48 px, widened to half the hole's radius, 53 px) so excluding him changes nothing here, and the
line says only what red means. The same check on a wood-plank desk (typewriter-desk.jpg)
smeared the grain and broke the plank seams, which is why this photo was chosen.
"""

# The menu chip's bottom-left corner in 1080-line units: at the frame's foot, left of Cancel and
# Apply and below the sheet's status line (take 1's chip at 1030 hid "Preparing…").
MENU_CHIP = {"x": 96, "y": 1064}
# The sheet's beats' captions: over the foot of the sheet's preview (about 710-790 of 1080:
# the foreground concrete at Fit, the bowl below the kid at 100%), above the status line, the
# width of the preview. The caption bar is translucent: take 1 put it over the hint paragraph,
# and the two texts read as one jumble. The status line and the buttons are where the default
# bar sits, and Apply's beat keeps the same place, clear of its COMPARE chip.
# 2026-12-27: the preview is 330 pt tall now and ends at about 774 of 1080, so the bar moved up
# with it; at y 320 it touched Cancel and Apply.
SHEET_CAPTION = {"x": 0, "y": 208, "width": 1200}
# The kid and the board in one loop, clockwise from the top, 15-25 px clear of them.
LASSO = [(2250, 1195), (2300, 1198), (2322, 1240), (2326, 1300), (2322, 1380), (2316, 1440),
         (2260, 1450), (2190, 1446), (2172, 1400), (2174, 1340), (2188, 1290), (2196, 1240),
         (2215, 1200), (2250, 1195)]
# The skater, arm to board, in image pixels: the Exclude Rectangle's corners.
SKATER = ((1560, 930), (2050, 1650))
# The preview's height (ContentAwareFillSheetController.previewHeight); its width is 926 pt.
PREVIEW_HEIGHT = 330
FIT_SCALE = min(926 / 4022, PREVIEW_HEIGHT / 2681)


def fit(px, py):
    """An image pixel's place in the sheet's preview at Fit, as fractions of the preview."""
    bar = (926 - 4022 * FIT_SCALE) / 2
    return [round((bar + px * FIT_SCALE) / 926, 3), round(py * FIT_SCALE / PREVIEW_HEIGHT, 3)]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (skatepark-sunset.jpg is 4022 x 2681);
    the lasso is designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 4022), round(y * height / 2681)]

    (x0, y0), (x1, y1) = SKATER
    return [
        {
            "name": "Draw around the kid",
            # The canvas opens at 50% (STORY's view), where the kid is about 78 x 128 pt, so the
            # lasso needs no focus zoom (take 1's 2x focus at Fit zoomed out on a dim frame).
            "zoom": False,
            "say": "Choose the Freehand Lasso Tool, and draw around the kid in the bowl.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "Freehand Lasso", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Freehand Lasso Tool"], "settle": 0.3},
                {"action": "move", "target": {"canvas": at(*LASSO[0])}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "draw around", "lead": 0.2},
                {"action": "stroke", "points": [at(x, y) for x, y in LASSO], "seconds": 2.6,
                 "settle": 0.2},
                {"action": "wait", "until": "selection", "timeout": 5, "settle": 0.8},
            ],
        },
        {
            "name": "Content-Aware Fill",
            "zoom": False,  # the sheet opens over the window
            "caption": SHEET_CAPTION,
            "say": "Choose Edit, Content-Aware Fill. Green marks what it may copy from.",
            "steps": [
                {"cue": "Content-Aware Fill", "lead": 0.2},
                {"action": "menu", "path": ["Edit", "Content-Aware Fill…"], "settle": 0.3,
                 "chip": MENU_CHIP},
                # The sheet prepares a first candidate as it appears (0.7-0.8 s here).
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 20, "expect": 1.2,
                 "settle": 0.2},
                # Over the green sky in the preview, clear of the skater and the kid.
                {"cue": "Green marks", "lead": 0.3},
                {"action": "move", "target": {"id": "caf.source", "at": fit(1000, 500)},
                 "glide": 1.0, "settle": 0.4},
            ],
            "tail": 1.2,
        },
        {
            "name": "Leave the skater out",
            "zoom": False,  # in the sheet: keep the preview in the picture
            "caption": SHEET_CAPTION,
            "say": "An Exclude Rectangle keeps the skater out. Red is never copied.",
            "steps": [
                {"cue": "Exclude Rectangle", "lead": 0.4},
                {"action": "choose", "target": {"id": "caf.sourceMode"},
                 "item": "Exclude Rectangle", "settle": 0.2},
                {"cue": "keeps the skater", "lead": 0.4},
                {"action": "drag", "from": {"id": "caf.source", "at": fit(x0, y0)},
                 "to": {"id": "caf.source", "at": fit(x1, y1)}, "seconds": 1.0, "settle": 0.4},
            ],
            "tail": 1.4,  # hold the red rectangle
        },
        {
            "name": "Output and prepare",
            "zoom": False,
            "caption": SHEET_CAPTION,
            "say": "Set Output to New Layer, then click Prepare Final Result.",
            "steps": [
                {"cue": "Set Output", "lead": 0.3},
                {"action": "choose", "target": {"id": "caf.output"}, "item": "New Layer",
                 "settle": 0.4},
                {"cue": "Prepare Final Result", "lead": 0.2},
                {"action": "click", "target": {"button": "Prepare Final Result"}, "settle": 0.1},
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 20, "expect": 1.0,
                 "settle": 0.4},
            ],
            "tail": 1.0,
        },
        {
            "name": "Before and After at 100%",
            "zoom": False,  # the 100% view is the close-up
            "caption": SHEET_CAPTION,
            # Each sentence holds its view about 2 s: take 1's "Before. And after." showed
            # Before for 0.7 s.
            "say": "At 100%, After shows the kid gone. Before shows him in the bowl. "
                   "And After again.",
            "steps": [
                {"cue": "At 100%", "lead": 0.3},
                {"action": "click", "target": {"id": "caf.zoom", "at": [0.72, 0.5]},
                 "settle": 0.3},
                {"cue": "After shows", "lead": 0.3},
                {"action": "click", "target": {"id": "caf.compare", "at": [0.87, 0.5]},
                 "settle": 0.4},
                {"cue": "Before shows", "lead": 0.3},
                {"action": "click", "target": {"id": "caf.compare", "at": [0.6, 0.5]},
                 "settle": 0.4},
                {"cue": "And After again", "lead": 0.3},
                {"action": "click", "target": {"id": "caf.compare", "at": [0.87, 0.5]},
                 "settle": 0.4},
            ],
            "tail": 1.6,  # hold the result
        },
        {
            "name": "Apply",
            "zoom": False,  # keep the whole photo in the picture
            "caption": SHEET_CAPTION,  # Apply is where the captions' bar would be
            # "Hide it" to "Show it" is about 2 s of speech (take 1's "Before, and after." held
            # Before 1.1 s).
            "say": "Apply adds the fill as a new layer. Hide it, and the kid is back. "
                   "Show it, and he's gone.",
            "steps": [
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.4},
                # Select > Deselect, so no marquee runs round the filled spot.
                {"action": "key", "keys": "cmd+d", "settle": 0.3},
                {"action": "move", "target": {"eye": "Content-Aware Fill"}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "Hide it", "lead": 0.3},
                {"action": "click", "target": {"eye": "Content-Aware Fill"}, "settle": 0},
                {"cue": "Show it", "lead": 0.3},
                {"action": "click", "target": {"eye": "Content-Aware Fill"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.6,
        },
    ]


STORY = {
    "slug": "content-aware-fill",
    "format": "short",
    "pages": ["content-aware-fill"],  # the public-docs/screens pages it belongs on
    "photo": "skatepark-sunset.jpg",
    "captions": True,
    "content": [1440, 810],  # sized for take 1's 970 x 774 pt Content-Aware Fill sheet
    # 50% around the skater and the kid: at Fit the kid was about 40 x 66 pt, too small to see
    # the lasso or the eye's before and after at 1080p.
    "view": {"zoom": 0.5, "center": {"x": 1950, "y": 1250}},
    "title": {
        "kicker": "RETOUCH",
        "title": "Content-Aware Fill",
        "subtitle": "Fill a selection from the rest of the photo, and check it first.",
    },
    "intro": "Take something out of a photo with Content-Aware Fill.",
    "explain": [],
    "beats": beats,
    "outro": {"say": "That's Content-Aware Fill, in Doctored."},
    "youtube": {
        "title": "Content-Aware Fill in Doctored",
        "description": "A quick tip: select something, choose Edit > Content-Aware Fill, and "
                       "Doctored fills the selection from the photo around it. Green marks what "
                       "the fill may copy from, and an Exclude Rectangle keeps an area out. "
                       "Output New Layer leaves the photo untouched, and the sheet shows Before "
                       "and After, at Fit or 100%, before Apply changes anything. Unlike the "
                       "Remove tool, which fills each brush stroke as you let go, it works on a "
                       "selection and waits for Apply.\n\nPhoto: Matteo Paganelli on Unsplash.",
        "tags": ["Doctored", "photo editing", "content-aware fill", "object removal",
                 "retouching", "macOS"],
    },
}
