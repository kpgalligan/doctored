"""Rulers, Guides and Measuring: the rulers, a guide dragged out of the top ruler onto a tilted
horizon, the Ruler tool measuring that horizon and Straighten Layer levelling it on the guide,
then the Info tab's pointer readout and three Color Samplers. A short quick tip (issue #90).

No explainer graphic: every reading is on screen, in the options bar or the Info tab.

The rulers are on by default (`ViewToolOptions.rulers`), so the take opens with them; View ▸
Rulers (⌘R, EditorViewController.toggleRulers) hides and shows them, an app-wide view
preference with no undo step. A press in the top strip (RulerView.mouseDown, `onDragOut`)
starts a horizontal guide that follows the pointer onto the canvas (GuideDragSession, snapping
8 screen points to the canvas edges and centre) and lands at the release: one "New Guide" step.
The strips carry `rulers.horizontal`, `rulers.vertical` and `rulers.corner` (DV-23), so the
story names the top one `{"id": "rulers.horizontal"}`, with `at` [0.5, 0.5] its middle.

Tools ▸ Ruler Tool (the Eyedropper's I slot; Tools menu items are "<name> Tool") draws a line
with a drag on the canvas (ImageCanvasView+Ruler.swift): view state, no undo step. The options
bar (EditorViewController+Ruler.rulerClusters) reads X and Y of its start, W and H the signed run,
A the angle (counter-clockwise, y up, so a line falling to the right reads negative) and L the
length, ids `ruler.<x|y|w|h|a|l>`; then Straighten Layer and Clear (`ruler.straighten`,
`ruler.clear`: OptionButtonControls, not NSButtons, so a `{"button"}` target misses them).
Straighten Layer turns the selected layers about the canvas centre by the smallest angle that
lays the line along an axis, as one "Straighten Layer" step, and clears the line; the canvas
keeps its size, so the corners it uncovers are transparent.

The Info tab (`{"tab": "Info"}`) reads the pixel under the pointer: Position, RGB, hex, HSB,
Lab and CMYK. Tools ▸ Color Sampler Tool pins a reading per click (at most ten; a click shows
the Info tab, EditorViewController+ColorSamplers.addColorSampler): a numbered marker on the
canvas and a row "#1 1×1  217, 161, 112" in Info's Color Samplers section, ids
`info.colorSamplers.row<n>`; saved with the document, no undo step.

The photo is lifeguard-tilted.jpg, 1500 x 1000: Fré Sonneveld's lifeguard tower on a beach at
dusk (picsum 641), turned 3.5 degrees for the Crop video, so its horizon runs downhill to the
right, y = 484 + 0.0707 x. Checked over MCP on a background copy of the Release app,
2026-12-06: straighten_layers on the story's line (80, 490)-(1420, 585) turned the layer
4.055 degrees in 0.13 s, and the levelled horizon lies at y 537-539 at every column, so the
guide at 538 crosses the tilted horizon near the middle (x 764), 24 pt above it at the left
and 24 pt below at the right at zoom 0.5, and lies on it once straightened (the guide stays
at 538: a layer transform moves no guide). The samplers read #D9A170 for the orange sky,
#A08E6A for the sunlit sea and #3A394B for the sand. In a 1280 x 720 pt window with the Info
tab shown (a saved workspace with the Ruler tool, restored in the background instance), the
Color Samplers rows sit at the panel's foot, on screen with no scroll, and the Ruler's readouts
and both buttons fit the options bar; a demo_run parse of every segment passed.

Timing: the rulers stay hidden about 2 s between the two ⌘R presses; the guide shows from about
7.6 s into the first beat; the Ruler's line and readouts hold about 6 s, zoomed; the levelled
horizon about 6 s; the three markers and their rows about 2.2 s before the outro card.

Layout: the default 1280 x 720 pt content and zoom 0.5 (750 x 500 pt), because Straighten
Layer uncovers transparent corners, and the take was recorded at a zoom that avoided the seams a
fractional zoom then drew in the checkerboard.
No sheet opens. Every beat takes "zoom": False to keep the photo, the rulers, the options bar
and the panel in the picture; the Ruler beat's focus zooms on the options bar's readouts, a
region that also holds the whole measured line.

Take 1 (2026-12-07) ended at the guide's drag: every guide drag, out of a ruler or of a guide
on the canvas, trapped on a Swift exclusivity conflict (`canvas.guideDrag?.snap =
guideSnapEngine()` held the property while the engine read it); EditorViewController+Guides
now builds the engine before the write.

Canvas points are designed in the 1500 x 1000 photo's pixels and scaled to the photo given.
"""

GUIDE_Y = 538                        # px: where the straightened horizon lies
LINE_FROM, LINE_TO = (80, 490), (1420, 585)  # along the tilted horizon, left to right
SKY, SEA, SAND = (1300, 330), (1150, 640), (1100, 880)  # the three samplers, after straightening
# Lower and narrower than the Caption preset, as Crop's (same photo, zoom and window): clear of
# the photo's foot, the Layers panel's buttons, the zoom control and Info's sampler rows.
CAPTION = {"x": -40, "y": 462, "width": 1060}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (lifeguard-tilted.jpg is
    1500 x 1000)."""
    def at(x, y):
        return [round(x * width / 1500), round(y * height / 1000)]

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
            # The corners the turn uncovers show the checkerboard; the line leaves them be.
            "say": "Straighten Layer turns the photo by that angle, and the horizon lies on the "
                   "guide.",
            "steps": [
                # The click glides from L first, so it leads the button's words.
                {"cue": "Straighten Layer", "lead": 0.7},
                {"action": "click", "target": {"id": "ruler.straighten"}, "glide": 0.6,
                 "settle": 0.3},
                # Along the guide, left to right, over the levelled horizon.
                {"cue": "lies on the", "lead": 0.6},
                {"action": "move", "target": {"canvas": at(180, GUIDE_Y)}, "glide": 0.8,
                 "settle": 0.1},
                {"action": "move", "target": {"canvas": at(1320, GUIDE_Y)}, "glide": 1.4,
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
                {"action": "move", "target": {"canvas": at(*SKY)}, "glide": 0.9, "settle": 0.2},
                {"cue": "Color Sampler tool", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Color Sampler Tool"], "settle": 0.2,
                 "chip": {"text": "Tools ▸ Color Sampler Tool  ·  I"}},
                {"cue": "the sky", "lead": 0.3},
                {"action": "click", "target": {"canvas": at(*SKY)}, "glide": 0.2,
                 "settle": 0.1},
                {"cue": "the sea", "lead": 0.5},
                {"action": "click", "target": {"canvas": at(*SEA)}, "glide": 0.4,
                 "settle": 0.1},
                {"cue": "the sand", "lead": 0.5},
                {"action": "click", "target": {"canvas": at(*SAND)}, "glide": 0.4,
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
    "view": {"zoom": 0.5},  # Straighten Layer uncovers transparent corners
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
                       "bar, and Straighten Layer levels it on the guide. The Info tab reads "
                       "the pixel under the pointer, and the Color Sampler tool pins readings "
                       "of the sky, the sea and the sand.\n\nPhoto: Fré Sonneveld on Unsplash.",
        "tags": ["Doctored", "photo editing", "rulers", "guides", "ruler tool", "straighten",
                 "info panel", "color sampler", "macOS"],
    },
}
