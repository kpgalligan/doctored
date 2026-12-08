"""Presence, Grain and the Split comparison in the Develop RAW card: Clarity and Dehaze give a
night courtyard's brick and floodlights their bite back, Grain adds a film texture judged at
100%, and Split keeps Before beside After throughout. A short quick tip (issue #90).

No explainer graphic: the card's own Split preview shows each change against the camera's
development. The take opens the photo over MCP, which develops a camera RAW with the camera's
own settings and shows no card, so the card comes from Layer > Redevelop RAW...
(EditorViewController.redevelopRaw, RawDevelopWindowController), a modal window the driver
searches first and centres over the recorded window (DV-18), 1050 pt wide and as tall as the
window it opens over allows, so the take records 1600 x 900 pt (`content`).

The card: the preview panel on the left (RawDevelopPreviewPanel: the Fit / 100% segments,
`raw-develop-zoom`; After / Before / Split, `raw-develop-comparison`; Clipping; the canvas,
`raw-develop-canvas`; the X and Y position sliders, `raw-develop-center-x` / `-y`, enabled only
at 100%; the histogram and status lines), and the controls column on the right, a scroll view.
Split draws the camera's development (Before) on the canvas's left half and the new one (After)
on its right half, about a fixed divider in the middle (RawDevelopCanvasView.draw), at Fit or at
100%. Neither segmented control has a per-segment target, so the clicks use `{"id", "at"}` at
fractions of the control: measured with NSSegmentedControl's fitting width and its labels'
widths (2026-12-06), Fit/100% is 92 pt wide with 100% from about 0.40 to 1.00, and
After/Before/Split 160 pt with Split from about 0.70 to 1.00.

The controls column opens on Exposure and the main sliders; Presence ("Texture:", "Clarity:",
"Dehaze:", -100...100 from 0, whole numbers) and Grain ("Amount:" 0...100 from 0, then "Size:"
and "Roughness:", disabled while Amount is 0) follow them, after Colour noise
(RawEnhancementControls), with the camera and lens block at the column's foot. A `scroll` to
Colour noise's slider brings both groups into view.

Every change develops the whole 48-megapixel file again before the preview shows it, with the
last picture dimmed and Apply disabled until then, so a `wait {until: {"button": "Apply"}}` follows
each change; Presence makes each develop slow, so its waits are cut (`cut`). Measured over MCP
(`inspect_raw_development`, the same RawSourceWork.prepare develop) in a background instance of
a renamed copy of the Release app, 2026-12-06, at an 8 GiB working limit: as shot 2.5 s; Clarity
alone 10.9 s, Texture alone 10.9 s, Dehaze alone 8.2 s, all three 32.6 s; Grain alone 3.9 s;
Clarity 60 with Dehaze 40 24.9 s, and with Grain 60 27.5-27.7 s. A redevelop card runs its
preview through the layer's local session (RawLocalDevelopSession), which cancels the develop in
flight when the settings change, so Dehaze moved while Clarity's develop runs restarts it with
both: about 25 s after the Dehaze slide. Its candidate is what Apply publishes ("Apply uses this
exact result"), so Apply does not develop again (the MCP mirror, redevelop_raw, develops anew:
28.4 s for these settings; the history then reads Initial State, Redevelop RAW). A change of view (100%, a pan) reuses the candidate and is quick, but dims the
preview too (RawDevelopPreviewPanel.setStatus).

The photo is the owner's own iPhone RAW (holiday-courtyard.dng, 8064 x 6048): holiday
inflatables and lights in a brick courtyard at night under two floodlights. Judged over MCP
(Fit at divisor 8, and 100% regions), 2026-12-06:
- Clarity 60 with Dehaze 40 darkens and firms the floodlit brick and clears the haze of glow
  around the upper floodlight (image x 0.54, y 0.20, just right of the Split divider), a change
  that reads at the card's size; the left half (Before) keeps the lighter, hazier wall.
- Grain 60 at the default Size 1.00 px and Roughness 50 is invisible at Fit and plain at 100%:
  on the gingerbread inflatable's smooth face and body (centred near image x 2960, y 3024, so X
  0.367 and Y 0.5 put the divider down its middle) the After half is finely speckled beside the
  smooth Before half. A 100% view is 1024 x 856 native pixels here (the canvas's backing size,
  its width capped at 1024 by RawDevelopViewport.region, so a band of the canvas stays empty at
  each side), x 2425-3449 and y 2596-3452 at that centre: the lower face, the candy cane, an arm
  and the body (take 2, 2026-12-06).

Slides: Clarity 0 to 60 is about 48 pt of knob travel, Dehaze 0 to 40 about 32 pt, Amount 0 to
60 about 96 pt and X 0.5 to 0.367 about 33 pt, all past the driver's 10 pt nudge (DV-18).

Layout: canvas points inside the card's preview are `{"id": "raw-develop-canvas", "at"}`
fractions of the canvas view (586 pt wide, about 410 tall, the 4:3 photo height-fitted and
centred: an image x fraction fx is at about 0.03 + 0.94 fx of the view). The menu chip sits over
the card's controls column, as in raw_develop.py, clear of the preview.
"""

CLARITY = 60
DEHAZE = 40
GRAIN = 60          # Amount, at the default Size 1.00 px and Roughness 50
CENTER_X = 0.367    # the 100% view's centre: the gingerbread inflatable's face and body
# The menu chip's bottom-left corner in 1080-line units: over the card's controls column,
# clear of its title and the preview (raw_develop.py's place, the same card and content).
MENU_CHIP = {"x": 1084, "y": 760}
SHORTENED = ("SHORTENED", "Developing the whole RAW took {seconds:.0f} s")


def preview(fx, fy):
    """A point on the card's preview canvas, at fractions of the canvas view."""
    return {"id": "raw-develop-canvas", "at": [fx, fy]}


def ready(expect=3, settle=0.4, cut=False):
    """Waits until the preview shows the latest settings: Apply is enabled only then. A cut
    wait (`cut`) comes out of the recording but 1.5 s of it, from the end of the line on."""
    step = {"action": "wait", "until": {"button": "Apply"}, "timeout": 120, "expect": expect,
            "settle": settle}
    if cut:
        step["cut"] = {"keep": 1.5, "chip": SHORTENED}
    return step


def beats(width, height):
    """The app beats. Every point is in the card's own views, so the photo's size is not used
    (holiday-courtyard.dng is 8064 x 6048)."""
    return [
        {
            "name": "Redevelop RAW and Split",
            "zoom": False,  # the card fills the window
            # The card develops the file once as it opens (about 2.5-4 s), so the menu goes at
            # the line's start and a sentence runs before "Split": a Split click held back by
            # that develop would land after its word.
            "say": "Choose Layer, Redevelop RAW. The card opens on the layer's own settings. Set "
                   "the preview to Split: Before on the left, After on the right.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"action": "menu", "path": ["Layer", "Redevelop RAW…"], "settle": 0.5,
                 "chip": MENU_CHIP},
                ready(expect=4),
                {"cue": "Split", "lead": 0.3},
                {"action": "click", "target": {"id": "raw-develop-comparison", "at": [0.86, 0.5]},
                 "settle": 0.3},
                {"cue": "Before on the", "lead": 0.2},
                {"action": "move", "target": preview(0.25, 0.42), "glide": 0.8, "settle": 0.2},
                {"cue": "After on the", "lead": 0.2},
                {"action": "move", "target": preview(0.75, 0.42), "glide": 0.8, "settle": 0.4},
            ],
            "tail": 0.8,
        },
        {
            "name": "Presence",
            "zoom": False,  # in the card
            # The line ends before the develop does, so the cut never shortens it (wait_cuts).
            "say": "Under Presence, raise Clarity for crisper brick, and Dehaze to clear the "
                   "glow around the floodlight.",
            "steps": [
                {"cue": "Under Presence", "lead": 0.4},
                {"action": "scroll", "target": {"slider": "Colour noise:"}, "seconds": 0.9,
                 "settle": 0.2},
                {"cue": "raise Clarity", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Clarity:"}, "value": CLARITY,
                 "seconds": 0.9, "settle": 0.2},
                {"cue": "Dehaze", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Dehaze:"}, "value": DEHAZE,
                 "seconds": 0.8, "settle": 0.2},
                # Clarity's develop, restarted with Dehaze: about 25-30 s, cut.
                ready(expect=30, settle=0.3, cut=True),
                # To the clearer wall right of the divider, and held there.
                {"action": "move", "target": preview(0.60, 0.27), "glide": 0.9, "settle": 1.8},
            ],
            "tail": 0.6,
        },
        {
            "name": "Grain at 100%",
            "zoom": False,  # in the card
            # Grain is invisible at Fit: 100% shows one native pixel per screen pixel.
            "say": "For Grain, choose 100% and move to the gingerbread man. Raise Amount for a "
                   "film look.",
            "steps": [
                {"cue": "choose 100%", "lead": 0.3},
                {"action": "click", "target": {"id": "raw-develop-zoom", "at": [0.72, 0.5]},
                 "settle": 0.2},
                ready(expect=1.5, settle=0.2),
                {"cue": "gingerbread", "lead": 0.4},
                {"action": "slide", "target": {"id": "raw-develop-center-x"}, "value": CENTER_X,
                 "seconds": 0.9, "settle": 0.2},
                ready(expect=1.5, settle=0.2),
                {"cue": "Raise Amount", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Amount:"}, "value": GRAIN,
                 "seconds": 0.9, "settle": 0.2},
                # Presence and Grain together: about 28 s, cut.
                ready(expect=32, settle=0.3, cut=True),
                # Over the grained half of the face, and held there.
                {"action": "move", "target": preview(0.62, 0.40), "glide": 0.9, "settle": 1.8},
            ],
            "tail": 0.6,
        },
        {
            "name": "Apply",
            "zoom": False,  # keep the whole courtyard in the picture
            "say": "Apply keeps exactly this develop on the layer.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.3},
                {"action": "wait", "until": "idle", "timeout": 60, "expect": 2, "settle": 0.3},
                # The upper floodlight on the document's canvas, its glow now cleared.
                {"action": "move", "target": {"canvas": [round(width * 0.56), round(height * 0.24)]},
                 "glide": 1.0, "settle": 0.4},
            ],
            "tail": 1.6,
        },
    ]


STORY = {
    "slug": "develop-finishing",
    "format": "short",
    # the public-docs/screens pages it belongs on
    "pages": ["develop-presence-grain", "develop-tone-split"],
    "photo": "holiday-courtyard.dng",
    "captions": True,
    "content": [1600, 900],    # the Develop RAW card is 1050 pt wide, its height the window's
    "working_limit_gib": 8,    # a 16 GB Mac's automatic limit; the develop needs 4.4 GB
    "title": {
        "kicker": "RAW",
        "title": "Presence, Grain and Split",
        "subtitle": "Finish a RAW in the Develop card, with Before beside After.",
    },
    "intro": "Finish a RAW in the Develop card: Presence, Grain, and Split to compare.",
    "explain": [],  # the card's own Split preview shows each change
    "beats": beats,
    "outro": {"say": "That's Presence, Grain and Split, in Doctored."},
    "youtube": {
        "title": "Presence, Grain and Split in Doctored's Develop RAW card",
        "description": "A quick tip: Layer > Redevelop RAW opens the Develop card on a camera "
                       "RAW layer's saved settings. Split shows the camera's development on the "
                       "left and yours on the right. Presence's Clarity and Dehaze firm up a "
                       "night courtyard's brick and clear the glow around a floodlight, and "
                       "Grain, judged at 100%, adds a fine film texture. Each change develops "
                       "the whole file, so Apply keeps exactly what the preview showed."
                       "\n\nPhoto: an iPhone RAW (DNG).",
        "tags": ["Doctored", "photo editing", "camera RAW", "DNG", "clarity", "dehaze",
                 "film grain", "before and after", "macOS"],
    },
}
