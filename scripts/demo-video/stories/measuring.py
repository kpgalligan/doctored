"""Rulers, Guides and Measuring: the rulers, a guide dragged out of the top ruler onto a tilted
horizon, the Ruler tool measuring that horizon and Straighten Layer, with Crop ticked, levelling
it on the guide and cropping the picture, then the Info tab's pointer readout and three Color
Samplers. A short quick tip (issue #90).

No explainer graphic: every reading is on screen, in the options bar or the Info tab.

The rulers are on by default (`ViewToolOptions.rulers`), so the take opens with them; View ▸
Rulers (⌘R, EditorViewController.toggleRulers) hides and shows them, an app-wide view
preference with no undo step, and the picture stays where it is on screen while the strips
come and go (`keepingCanvasInPlace`). A press in the top strip (RulerView.mouseDown, `onDragOut`)
starts a horizontal guide that follows the pointer onto the canvas (GuideDragSession, snapping
8 screen points to the canvas edges and centre) and lands at the release: one "New Guide" step.
The strips carry `rulers.horizontal`, `rulers.vertical` and `rulers.corner` (DV-23), so the
story names the top one `{"id": "rulers.horizontal"}`, with `at` [0.5, 0.5] its middle.

Tools ▸ Ruler Tool (the Eyedropper's I slot; Tools menu items are "<name> Tool") draws a line
with a drag on the canvas (ImageCanvasView+Ruler.swift): view state, no undo step. The options
bar (EditorViewController+Ruler.rulerClusters) reads X and Y of its start, W and H the signed run,
A the angle (counter-clockwise, y up, so a line falling to the right reads negative) and L the
length, ids `ruler.<x|y|w|h|a|l>`; then Straighten Layer, its Crop option and Clear
(`ruler.straighten`, `ruler.crop`, `ruler.clear`: OptionButtonControls and an
OptionCheckboxControl, not NSButtons, so a `{"button"}` target misses them). Straighten Layer
turns by the smallest angle that lays the line along an axis, as one "Straighten Layer" step,
and clears the line. Without Crop it turns the selected layers about the canvas centre and the
canvas keeps its size, so the corners it uncovers are transparent. With Crop
(`ToolOptionsStore.ruler.crop`, off by default and remembered; `straightenCropWithRuler`) it
straightens the whole picture and crops it to the Crop tool's fit for the line's angle
(`RulerMeasurement.straightenCropWindow`, CropFit), so no corner is left empty, and the view
fits the new canvas (`zoomToFit`). The take's copy starts with fresh preferences, so the click
turns Crop on; its `state` makes a retake in the same launch, which finds it on, draw the
click and post nothing.

The Info tab (`{"tab": "Info"}`) reads the pixel under the pointer: Position, RGB, hex, HSB,
Lab and CMYK; while the pointer is off the image those rows dim to the faint text colour and
keep the last reading (`setPointerOnImage`), so the last frame, with the pointer on the sampler
rows, shows them dimmed. Tools ▸ Color Sampler Tool pins a reading per click (at most ten; a
click shows the Info tab, EditorViewController+ColorSamplers.addColorSampler): a numbered
marker on the canvas and a row "#1 1×1  217, 161, 112" in Info's Color Samplers section, under
the footnote, ids `info.colorSamplers.row<n>`; saved with the document, no undo step.

The photo is lifeguard-tilted.jpg, 1500 x 1000: Fré Sonneveld's lifeguard tower on a beach at
dusk (picsum 641), turned 3.5 degrees for the Crop video, so its horizon runs downhill to the
right, y = 484 + 0.0707 x. The guide at 538 crosses the tilted horizon near the middle (x 764),
24 pt above it at the left and 24 pt below at the right at zoom 0.5. Checked over MCP on a
tagged background copy of the Release app, 2026-12-12: straighten_layers with crop on the
story's line (80, 490)-(1420, 585) turned the picture 4.055 degrees and cropped it to the box
(74, 49) 1352 x 902 (CROP_BOX); the guide rode with the crop to 489, and the levelled horizon
lies at y 488 at columns 30 to 1320, so it lies on the guide. The samplers, at the same photo
points in the cropped canvas, read #D9A170 for the orange sky, #A08E6A for the sunlit sea and
#3A394B for the sand. In a 1280 x 720 pt window (saved workspaces with the Ruler tool, and with
the Color Sampler tool and the Info tab, restored in the background instance) the six
readouts, Straighten Layer, Crop and Clear all fit the options bar, the cropped canvas fits at
zoom 0.59 (797 x 532 pt, its foot about 640 pt down, clear of a one-line caption), and the
three Color Samplers rows sit on screen with no scroll, about 100 pt above the window's foot;
every target resolved with `wait {until}`.

Timing: the rulers stay hidden about 2 s between the two ⌘R presses; the guide shows from about
7.6 s into the first beat; the Ruler's line and readouts hold about 6 s, zoomed; the levelled,
cropped photo about 6 s; the three markers and their rows about 2.2 s before the outro card.

Layout: the default 1280 x 720 pt content. The take opens at zoom 0.5 (750 x 500 pt), where the
guide's and the line's moves were designed; Straighten Layer's crop refits the view to 0.59,
and with Crop no transparent corner shows. No sheet opens. Every beat takes "zoom": False to
keep the photo, the rulers, the options bar and the panel in the picture; the Ruler beat's
focus zooms on the options bar's readouts, a region that also holds the whole measured line.
Each of the Straighten beat's sentences is one caption line, so the bar stays below the
cropped photo's foot as the result lands (a two-line bar would cover its bottom-right corner).

Canvas points are designed in the 1500 x 1000 photo's pixels and scaled to the photo given;
`cropped` moves a point into the canvas Straighten Layer's crop leaves.
"""

GUIDE_Y = 538                        # px: where the straightened horizon lies
LINE_FROM, LINE_TO = (80, 490), (1420, 585)  # along the tilted horizon, left to right
# Straighten Layer's crop for that line: CropFit's box at 4.055 degrees, (x, y, width, height).
CROP_BOX = (74, 49, 1352, 902)
# The three samplers, in the straightened photo's pixels (cropped() moves them into the
# cropped canvas).
SKY, SEA, SAND = (1300, 330), (1150, 640), (1100, 880)
CORNER = (1404, 71)  # just inside the cropped photo's top-right corner: (1330, 22) once cropped
# Lower and narrower than the Caption preset, as Crop's (same photo, zoom and window): clear of
# the photo's foot, the Layers panel's buttons, the zoom control and Info's sampler rows.
CAPTION = {"x": -40, "y": 462, "width": 1060}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (lifeguard-tilted.jpg is
    1500 x 1000)."""
    def at(x, y):
        return [round(x * width / 1500), round(y * height / 1000)]

    def cropped(x, y):
        """A point of the straightened photo, in the canvas Straighten Layer's crop leaves.
        The crop turns the picture about its box's centre, which is the canvas centre, so the
        cropped canvas is the straightened one moved by the box's origin."""
        return at(x - CROP_BOX[0], y - CROP_BOX[1])

    return [
        {
            "name": "Rulers and a guide",
            "zoom": False,  # the rulers are the frame's edges
            "caption": CAPTION,
            "say": "Rulers line the canvas. Command-R hides them, and shows them. Drag down "
                   "from the top ruler for a guide: it's level, and the horizon isn't.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                # Over the sky: a mark on each ruler follows the pointer.
                {"action": "move", "target": {"canvas": at(1150, 260)}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Command-R", "lead": 0.2},
                {"action": "key", "keys": "cmd+r", "settle": 0.2,
                 "chip": {"text": "⌘R  ·  Rulers off"}},
                {"cue": "shows them", "lead": 0.1},
                {"action": "key", "keys": "cmd+r", "settle": 0.3,
                 "chip": {"text": "⌘R  ·  Rulers on"}},
                {"cue": "Drag down", "lead": 0.3},
                # Out of the top strip's middle, down to where the horizon will lie.
                {"action": "drag", "from": {"id": "rulers.horizontal", "at": [0.5, 0.5]},
                 "to": {"canvas": at(750, GUIDE_Y)}, "seconds": 1.4, "glide": 0.9,
                 "settle": 0.3},
                {"cue": "it's level", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(1250, GUIDE_Y)}, "glide": 1.0,
                 "settle": 0.1},
                # The horizon at the right, 24 pt below the guide.
                {"cue": "the horizon isn't", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(1400, 583)}, "glide": 0.7,
                 "settle": 0.3},
            ],
            "tail": 1.0,
        },
        {
            "name": "The Ruler tool",
            "zoom": False,
            # On the readouts: the moves rest under A and L, and the region (914 x 514 pt from the
            # window's top) also holds X and the whole line along the horizon, above the caption
            # (take 2's 1.6 put the line's right half behind the caption and cut X off).
            "focus": {"scale": 1.4, "beats": 1, "on": "moves"},
            "caption": CAPTION,
            "say": "Choose the Ruler tool, and drag along the horizon. A reads its angle, about "
                   "four degrees, and L its length.",
            "steps": [
                {"cue": "Ruler tool", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Ruler Tool"], "settle": 0.2,
                 "chip": {"text": "Tools ▸ Ruler Tool  ·  I"}},
                # The press glides to the line's start first, so it leads its words.
                {"cue": "drag along", "lead": 0.8},
                {"action": "drag", "from": {"canvas": at(*LINE_FROM)},
                 "to": {"canvas": at(*LINE_TO)}, "seconds": 1.6, "glide": 0.8,
                 "settle": 0.2},
                # Each rests just under its readout's value: on the field's middle the arrow
                # hid the value's last digits (take 2).
                {"cue": "A reads", "lead": 0.4},
                {"action": "move", "target": {"id": "ruler.a", "at": [0.3, 1.0]}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "L its length", "lead": 0.3},
                {"action": "move", "target": {"id": "ruler.l", "at": [0.3, 1.0]}, "glide": 0.4,
                 "settle": 0.3},
            ],
            "tail": 1.4,  # the readouts, zoomed
        },
        {
            "name": "Straighten Layer",
            "zoom": False,  # the whole photo turns
            "caption": CAPTION,
            # Crop first: the turn and the crop land as one step, and the view fits the
            # cropped canvas. Each sentence is one caption line (see the docstring's Layout).
            "say": "Tick Crop, and Straighten Layer turns the photo by that angle. It crops off "
                   "the corners the turn leaves empty. The horizon lies on the guide.",
            "steps": [
                # The click glides from L past Straighten Layer first, so it leads its words.
                {"cue": "Tick Crop", "lead": 0.6},
                {"action": "click", "target": {"id": "ruler.crop"}, "state": True, "glide": 0.6,
                 "settle": 0.3},
                {"cue": "Straighten Layer", "lead": 0.5},
                {"action": "click", "target": {"id": "ruler.straighten"}, "glide": 0.5,
                 "settle": 0.3},
                # To the cropped photo's top-right corner, where the turn would have left a
                # transparent wedge.
                {"cue": "the corners", "lead": 0.5},
                {"action": "move", "target": {"canvas": cropped(*CORNER)}, "glide": 0.9,
                 "settle": 0.3},
                # Along the guide, left to right, over the levelled horizon.
                {"cue": "lies on the", "lead": 0.6},
                {"action": "move", "target": {"canvas": cropped(180, GUIDE_Y)}, "glide": 0.8,
                 "settle": 0.1},
                {"action": "move", "target": {"canvas": cropped(1320, GUIDE_Y)}, "glide": 1.4,
                 "settle": 0.3},
            ],
            "tail": 1.2,  # the level horizon on its guide
        },
        {
            "name": "Info and Color Samplers",
            "zoom": False,  # the canvas and the Info tab both
            "caption": CAPTION,
            "say": "The Info tab reads the pixel under the pointer. The Color Sampler tool pins "
                   "readings: the sky, the sea, the sand.",
            "steps": [
                # The click glides to the tab first, so it leads the tab's words.
                {"cue": "Info tab", "lead": 0.7},
                {"action": "click", "target": {"tab": "Info"}, "glide": 0.7, "settle": 0.2},
                {"cue": "under the pointer", "lead": 0.5},
                {"action": "move", "target": {"canvas": cropped(*SKY)}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "Color Sampler tool", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Color Sampler Tool"], "settle": 0.2,
                 "chip": {"text": "Tools ▸ Color Sampler Tool  ·  I"}},
                {"cue": "the sky", "lead": 0.3},
                {"action": "click", "target": {"canvas": cropped(*SKY)}, "glide": 0.2,
                 "settle": 0.1},
                {"cue": "the sea", "lead": 0.5},
                {"action": "click", "target": {"canvas": cropped(*SEA)}, "glide": 0.4,
                 "settle": 0.1},
                {"cue": "the sand", "lead": 0.5},
                {"action": "click", "target": {"canvas": cropped(*SAND)}, "glide": 0.4,
                 "settle": 0.2},
                # To Info's rows: one per marker, numbered as the markers are. The arrow rests
                # at the end of row 2, clear of the readings (on its middle it hid them, take 2).
                {"action": "move", "target": {"id": "info.colorSamplers.row2", "at": [1.0, 0.5]},
                 "glide": 0.9, "settle": 0.2},
                # The three markers and their rows, about 2.2 s before the outro card.
                {"action": "wait", "seconds": 2.0},
            ],
        },
    ]


STORY = {
    "slug": "measuring",
    "format": "short",
    # The public-docs/screens pages it belongs on.
    "pages": ["rulers-guides", "ruler-tool", "info-panel", "color-samplers"],
    "photo": "lifeguard-tilted.jpg",
    "captions": True,
    "view": {"zoom": 0.5},  # the guide's and the line's moves were designed here
    "title": {
        "kicker": "VIEW",
        "title": "Rulers, Guides and Measuring",
        "subtitle": "Level a horizon, and read the colours.",
    },
    "intro": "Here's how to measure a photo, and read its colours.",
    "explain": [],  # every reading is on screen
    "beats": beats,
    "outro": {"say": "That's measuring, in Doctored."},
    "youtube": {
        "title": "Rulers, guides, the Ruler tool and Color Samplers in Doctored",
        "description": "A quick tip: the rulers run along the canvas (View > Rulers, "
                       "Command-R), and a drag out of the top ruler makes a guide. The Ruler "
                       "tool measures a tilted horizon, its angle and length in the options "
                       "bar, and Straighten Layer, with Crop ticked, levels it on the guide and "
                       "crops off the corners the turn leaves empty. The Info tab reads "
                       "the pixel under the pointer, and the Color Sampler tool pins readings "
                       "of the sky, the sea and the sand.\n\nPhoto: Fré Sonneveld on Unsplash.",
        "tags": ["Doctored", "photo editing", "rulers", "guides", "ruler tool", "straighten",
                 "crop", "info panel", "color sampler", "macOS"],
    },
}
