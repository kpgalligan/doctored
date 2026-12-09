"""Navigator and Zoom: the zoom keys, the Zoom tool's click and box, the Navigator's box and
slider, 100% and Fit. A short quick tip (issue #90).

No explainer graphic: the canvas and the Navigator explain themselves. The paths:

- View > Zoom In (the menu shows ⌘+; a hidden twin takes plain ⌘=, which is what the run
  presses), Zoom Out (⌘-), Actual Size (⌘1) and Zoom to Fit (⌘0) (AppDelegate+ViewMenu.swift;
  EditorViewController.zoomIn, zoomOut, zoomActual, zoomToFit). In and out step a fixed ladder
  (EditorViewController.zoomLadder: ... 0.1, 0.125, 0.1667, 0.2, 0.25, 0.33, 0.5, 0.67, 1, 1.5,
  2 ...) around the middle of the window; Fit fits the photo inside a 16 pt margin, clear of the
  zoom HUD. The zoom HUD at the well's
  bottom left (ZoomPillView, its steppers titled "−" and "+") reads the percentage.
- The Zoom tool (Z; ImageCanvasView's .zoom cases): a click steps the ladder in keeping the
  clicked pixel under the pointer (EditorViewController.zoomStep, Option steps out), and a drag
  of at least 4 pt draws a box and fits the window to it (zoomToRect, NSScrollView
  magnify(toFit:)). Scrubby zoom, off by default, would scrub instead; the story leaves it off.
- The Navigator, the right panel's fifth tab (NavigatorPanelViewController; View > Navigator,
  ⌃⌘N): the whole photo in NavigatorView (`navigator.view`), which takes the photo's aspect at
  the panel's width (280 x 187 pt at the take's size, by arithmetic from the 280 pt panel and the
  photo's 3:2) with its controls right under it and the panel's empty space below them. A 2 pt
  coral box (DS.marquee), drawn inside its edge, marks the part the window shows, and the rest of
  the thumbnail is dimmed (DS.navigatorVeil). A press inside the box grabs it and a drag pans
  the window with it (EditorViewController.navigatorDidCenter -> scrollCanvasCenter); a press
  outside centres there. Under it, a log2 zoom slider (`navigator.zoom.slider`, 2 % to 3200 %:
  its value is log2 of the zoom, 155 pt wide, about 13 pt a doubling), a percentage field
  (`navigator.zoom.percent`) and Fit (`navigator.zoom.fit`).

The photo is alpine-hikers.jpg (Samuel Zeller on Unsplash), 4896 x 3264: two hikers stand on
a sunlit knoll at the lower right (the woman's head near (3225, 2610), the man's near (3345,
2575), their feet at y 2885), a snow and rock peak at the top left of centre (its summit near
(1920, 440), a glacier under it), cliffs below that, and a yellow tree at the left. At the fit
the hikers are about 50 pt tall; at 100 % they are sharp.

Checked in a background instance of a renamed copy of the Release app, 2026-12-06, with the
window set through a workspace to the take's 1280 x 720 pt of content: the well's clip view is
892 x 619 pt and the fit 17.6 % (17.9 % at a second Fit, once the scroll bars have gone)
(before Fit cleared the zoom HUD);
set_view took 0.01-0.07 s for every state below, so no beat waits for work. Every run parses
(each sent with a bogus last step), every id, tab and canvas point the story names resolved
(`wait {until}`) at the states below, and the Zoom tool's options bar reports `view.fit`,
`view.actual`, `view.fill` and `view.zoom`.
- Beat 1: the fit -> ⌘= the stop above the fit -> ⌘= the next -> ⌘- back one -> ⌘0 the fit.
- Beat 2: two clicks on the hikers step to the stop above the fit and the next with them held
  under the pointer (their place at the fit, about (597, 501) pt into the well, stays inside the
  scroll range at both), and the box (2980, 2470)-(3600, 2930) fits at min(892/620, 619/460) =
  1.35, the two
  hikers filling the window from their heads to the grass.
- Beat 3: the box is then 38 x 26 pt on the thumbnail; the drag carries its middle from the
  hikers to the peak (1920, 600), 80 pt left and 120 pt up, and the window shows the summit and
  the glacier at 1.35. A focus zoom keeps the 2 pt box legible at 1080p.
- Beat 4: the slider to log2(0.33) (about 26 pt of travel) zooms out round the peak (the clip
  view holds the centre down at y 938, so the view shows the whole range), ⌘1 shows the cliffs
  and the glacier below the summit at 100 %, and the Navigator's Fit the whole photo again.

The Navigator's box is pressed and dragged through `{"navigator": [x, y]}`, a photo pixel on
the thumbnail mapped through NavigatorView.imageRect (DV-23), so it holds whatever size the
panel gives the view (280 x 187 pt at the take's 1280 x 720 pt of content, by arithmetic; a
taller photo is capped by the panel's height).

Layout: the default 1280 x 720 pt. Captions sit at the top of the well (CAPTION), clear of the
zoom HUD at the bottom left, the hikers at the lower right and the Navigator panel at the right,
whose controls sit right under its thumbnail; the default bar spans the Navigator panel.
"""

PHOTO_W, PHOTO_H = 4896, 3264
HIKERS = (3290, 2700)              # between the two hikers, at their waists
BOX = ((2980, 2470), (3600, 2930))  # the Zoom tool's box: heads to the grass under their feet
PEAK = (1920, 600)                 # the summit with the glacier under it
SLIDER_OUT = -1.6                  # log2(0.33): the slider's value for 33 %
# Above the photo's middle and left of the Navigator panel (it starts at x 1464 of the 1920
# frame): the default bar at (0, 410) would cover the hikers, the zoom HUD and the slider. Its
# box (535-1409) starts right of the key chips at the top left (the longest, "⌘0 · View ▸
# Zoom to Fit", ends at x 512): at x -110 and 1060 wide the bar covered each chip's item name.
CAPTION = {"x": 12, "y": -380, "width": 850}
# The Navigator beat's focus (1.3 on its presses) brings the panel in to x 1325, so its bar
# ends at 1289, clear of the panel's tabs. It has no chip, so it starts further left (300),
# which keeps each of its sentences on one line (about 905 and 750 px).
CAPTION_NAVIGATOR = {"x": -166, "y": -380, "width": 965}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (alpine-hikers.jpg is 4896 x 3264)."""
    def at(point):
        return [round(point[0] * width / PHOTO_W), round(point[1] * height / PHOTO_H)]

    def on_thumbnail(point):
        """The Navigator thumbnail's point that shows this photo pixel (the 4896 x 3264 design
        space, scaled to the photo): `{"navigator": [x, y]}` (DV-23)."""
        return {"navigator": at(point)}

    hikers = at(HIKERS)
    box_from, box_to = at(BOX[0]), at(BOX[1])
    return [
        {
            "name": "Zoom keys",
            "zoom": False,  # the app's own zoom is the subject: no video zoom over it
            "say": "Command-plus zooms in, step by step, and Command-minus zooms out. The "
                   "corner shows the zoom. Command-zero fits the photo.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "Command-plus", "lead": 0.2},
                {"action": "key", "keys": "cmd+=", "settle": 0.9,
                 "chip": {"text": "⌘+  ·  View ▸ Zoom In"}},
                # A second step, to the next stop, under the first press's chip.
                {"action": "key", "keys": "cmd+=", "settle": 0.3},
                {"cue": "Command-minus", "lead": 0.2},
                {"action": "key", "keys": "cmd+-", "settle": 0.3,
                 "chip": {"text": "⌘−  ·  View ▸ Zoom Out"}},
                # To the zoom HUD at the bottom left, which reads the stop above the fit.
                {"cue": "The corner", "lead": 0.4},
                {"action": "move", "target": {"button": "+"}, "glide": 0.9, "settle": 0.3},
                {"cue": "Command-zero", "lead": 0.2},
                {"action": "key", "keys": "cmd+0", "settle": 0.3,
                 "chip": {"text": "⌘0  ·  View ▸ Zoom to Fit"}},
            ],
            "caption": CAPTION,
            "tail": 2.0,  # the whole photo again
        },
        {
            "name": "The Zoom tool",
            "zoom": False,
            "say": "Press Z for the Zoom tool. Each click zooms in where you click. Drag a box, "
                   "and the hikers fill the window.",
            "steps": [
                {"cue": "Press Z", "lead": 0.2},
                {"action": "key", "keys": "z", "settle": 0.2,
                 "chip": {"text": "Z  ·  Zoom tool"}},
                {"action": "move", "target": {"canvas": hikers}, "glide": 0.9, "settle": 0.2},
                {"cue": "Each click", "lead": 0.2},
                {"action": "click", "target": {"canvas": hikers}, "glide": 0.2, "settle": 1.0},
                {"action": "click", "target": {"canvas": hikers}, "glide": 0.2, "settle": 0.3},
                # To the box's top-left corner, above the woman's head; it is on screen at the
                # second stop above the fit whichever way the clicks held the hikers.
                {"action": "move", "target": {"canvas": box_from}, "glide": 0.6, "settle": 0.2},
                {"cue": "Drag a box", "lead": 0.2},
                {"action": "drag", "from": {"canvas": box_from}, "to": {"canvas": box_to},
                 "seconds": 1.0, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 2.0,  # the two hikers at 135 %
        },
        {
            "name": "The Navigator",
            "zoom": False,
            # The box is a 2 pt line on a 280 pt thumbnail: zoomed, it reads at 1080p.
            "focus": {"scale": 1.3, "beats": 1, "on": "presses"},
            "say": "In the Navigator tab, a box marks what the window shows. Drag it, and the "
                   "window follows, up to the peak.",
            "steps": [
                {"cue": "Navigator tab", "lead": 0.6},
                {"action": "click", "target": {"tab": "Navigator"}, "glide": 1.0,
                 "settle": 0.4},
                {"cue": "a box", "lead": 0.3},
                # Onto the box, round the hikers on the thumbnail (38 x 26 pt at 135 %).
                {"action": "move", "target": on_thumbnail(HIKERS), "glide": 0.9,
                 "settle": 0.3},
                {"cue": "Drag it", "lead": 0.2},
                # A press inside the box grabs it, so the window's centre follows the drag
                # from the hikers to the peak (80 pt left, 120 pt up on the thumbnail).
                {"action": "drag", "from": on_thumbnail(HIKERS), "to": on_thumbnail(PEAK),
                 "seconds": 1.8, "settle": 0.3},
            ],
            "caption": CAPTION_NAVIGATOR,
            "tail": 2.0,  # the summit and the glacier
        },
        {
            "name": "Slider, 100% and Fit",
            "zoom": False,
            "say": "Drag the slider to zoom out, and the box grows. Command-1 shows 100 "
                   "percent. Fit shows the whole photo.",
            "steps": [
                # From the beat's start, under "Drag the slider": the glide from the thumbnail
                # to the knob and the slide end about 1.4 s in, so 33 % holds about 2 s before
                # Command-1 (a cue on "Drag the slider" left it 1.3 s).
                {"action": "slide", "target": {"id": "navigator.zoom.slider"},
                 "value": SLIDER_OUT, "seconds": 0.9, "settle": 0.3},
                {"cue": "Command-1", "lead": 0.2},
                {"action": "key", "keys": "cmd+1", "settle": 0.3,
                 "chip": {"text": "⌘1  ·  View ▸ Actual Size"}},
                {"cue": "Fit shows", "lead": 0.5},
                {"action": "click", "target": {"id": "navigator.zoom.fit"}, "glide": 0.6,
                 "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 2.4,  # the whole photo, the box round all of the thumbnail
        },
    ]


STORY = {
    "slug": "navigator-zoom",
    "format": "short",
    "pages": ["navigator-zoom"],  # the public-docs/screens page it belongs on
    "photo": "alpine-hikers.jpg",
    "captions": True,
    "title": {
        "kicker": "VIEW",
        "title": "Navigator and Zoom",
        "subtitle": "The zoom keys, the Zoom tool and the Navigator.",
    },
    "intro": "Zoom in close, and find your way around a big photo.",
    "explain": [],  # the canvas and the Navigator show it
    "beats": beats,
    "outro": {"say": "That's zooming and the Navigator, in Doctored."},
    "youtube": {
        "title": "Zoom and the Navigator in Doctored",
        "description": "A quick tip: Command-plus and Command-minus zoom in and out a step at a "
                       "time, Command-zero fits the photo to the window and Command-1 shows it "
                       "at 100 percent (View > Zoom In, Zoom Out, Zoom to Fit, Actual Size). "
                       "The Zoom tool (Z) zooms in where you click, Option-click zooms out, and "
                       "a dragged box fills the window. The Navigator tab shows the whole photo "
                       "with a box round the part in the window: drag the box to move around, "
                       "and use its slider, percentage field and Fit to zoom. The Zoom tool's "
                       "options bar has Fit, 100% and Fill too.\n\nPhoto: Samuel Zeller on "
                       "Unsplash.",
        "tags": ["Doctored", "photo editing", "zoom", "navigator", "macOS"],
    },
}
