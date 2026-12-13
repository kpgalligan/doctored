"""Local adjustments in Develop RAW: darken a floodlit wall with a radial mask, lighten a dark
garden with a linear one and paint a figure into it with the brush, all inside the RAW
development (issue #90).

The explainer draws the idea and the three ways to draw a mask (graphics/dr-local.js); the app
beats then do them in Doctored through the demo driver, and the Apply beat says where the masks
live.

The path. The take opens the photo over MCP (a camera RAW layer, no card), and Layer > Redevelop
RAW... (EditorViewController.redevelopRaw, RawDevelopWindowController.runRetained) opens the
Develop card on the layer's saved recipe with a local session: only this card has the Local
Masks tab (File > Open's card has none). It is a modal window, 1050 pt wide and as tall as the
window it opens over allows, so the take records 1600 x 900 pt of content, as Develop RAW's
does (`content`). RawDevelopWindowController+Locals.swift builds the sidebar: a segmented
control (`raw-develop-section`: "Global" | "Local Masks") over the global stack and
RawLocalControls' stack, one hidden at a time. RawLocalControls.swift: the local list
(`raw-local-list`), New Radial / New Linear / New Empty, New Range, New Subject / People / Sky
(StickerButtons, `{"button"}` targets, enabled only while the preview is ready), the local's
name, Enabled, Density, Feather px, Camera EV, White balance, Temperature, Tint, then
RawLocalToneControls' rows (Exposure EV -4...4, Contrast, Highlights 0...100, Shadows 0...100,
...), the range rows, Mask tool (`raw-local-tool`: Pan, Brush Add, Brush Subtract, Replace
Radial, Replace Linear, Sample Colour), Radius px (0.5...1024 on the card's 180 pt slider, a
fiftieth of the source's long side by default, 161 here), Hardness (with a note that it also
sets each radial's edge), Flow and the local's actions. The "Mask overlay" checkbox
(`raw-local-overlay`, on by default) sits at the end of the preview's toolbar, after Clipping,
on this tab only. At the top of the column everything from New Radial to Shadows shows
without a scroll (the public-docs screen of this tab), so only the brush beat scrolls.

New Radial and New Linear start a new local on the next drag in the preview
(RawLocalGestureView): a radial's drag is its oval's bounding box (hardness 0.7, the brush's,
a smoothstep from 70 % of the radius out), a linear's coverage is 0 where the drag starts and
full where it ends (raw_local_coverage.rs). The drag creates "Local 1" / "Local 2", selects it
and leaves Mask tool on Replace Radial / Replace Linear, so the brush beat chooses Brush Add to
paint into the linear local. The selected local shows as a 40 % red overlay while Mask overlay
is on; a new local's button clears the selection, so the radial's result shows without its
overlay once New Linear is clicked. The brush beat keeps the overlay on, so the stroke's red
column shows what it added to the linear's red gradient. Turning Mask overlay off only redraws
the kept result (a redisplay, "Updating the view…", which develops nothing): the "Judge it" beat
turns it off to show the finished picture without red, and Before and After then run on the
Local Masks tab. That tab's After is the development before explicit lens geometry, Presence
and grain (RawLocalEvaluation.developStages' `editing`); this recipe has none of them, so it is
the finished picture, and the story skips the Global tab. The tone rows adjust the global
development inside the mask without developing the camera data again; a camera local (Camera
EV, white balance) would, and a 48-megapixel source allows few of them, so the story uses tone
only.

While a tone slider moves at Fit, the card develops each tick on a Fit-size proxy of the last
exact base and shows it undimmed and without the overlay ("Preview while the control moves",
RawDevelopProxy.swift), so the wall and the garden change under the drag. On release the exact
development runs: the last frame stays up dimmed (RawDevelopPreviewPanel.setStatus) with Apply
and the New buttons disabled, and a drag in the preview does nothing meanwhile (the canvas takes
no gesture until it is ready). So each change is followed by `ready()`, a wait for Apply, which
the builder shortens (`cut`). This source has no manual lens geometry, so Apply is enabled on
the Local Masks tab too (RawLocalDevelopSession.canApply). Measured over MCP on a tagged copy of
the Release app (2026-12-12, `edit_raw_development`, which evaluates and publishes, with other
agents' instances running): the radial's shape 1.8 s, its tone 9.5 s, the linear as a second
local 11.5 s, its tone 18.4 s, the 22-dab brush on it 23.0 s (2026-12-06, on a quiet machine:
6.6, 15.0-16.7 and 15.5 s; the card measured 6.7, 6.5, 13.6 and 13.7 s in that take). The
card's preview runs the same evaluation (RawLocalDevelopSession), so `expect` follows these,
rounded up.

The drags and the brush stroke land through `{"canvas": [x, y]}` in oriented source pixels,
which while the card is up maps through the Local Masks preview's gesture view (DV-22;
`preview`), so they hold whatever height the preview canvas comes out (about 586 x 452 pt in
this card).

The photo is the owner's own iPhone RAW (holiday-courtyard.dng, 8064 x 6048): holiday
inflatables and lights in a brick courtyard at night under two floodlights. Checked over MCP in
a background instance of a renamed copy of the Release app (2026-12-06), rendered at 1600 px: a
radial centred (4300, 1900) with radii 1150 over the upper floodlight's glare, Exposure -1.2 EV
and Highlights 80, calms the wall and leaves the inflatable's hat (1300 px from its centre)
untouched; a linear from (4032, 4300) to (4032, 5800), Exposure +0.7 and Shadows 50, lifts the
dark garden along the bottom; 22 brush dabs of radius 320 down the green figure at x 6560 lift
it with the garden: the constants below (checked again 2026-12-12 at 1200 px: the same looks; the
brush lifts the figure's red body and sack, which reads at the card's size mainly through the
overlay's red column, hence the brush beat's overlay). A local's Highlights is 0...100, and a
negative value is refused.

Length. `--plan` counts each cue as a second and each pointer step 0.9 s past its own, so the
2026-12-06 cut (about 100 s) planned near 116 s; this version trims settles and pointer moves
that only paced the old take, and the overlay beat replaces the Global tab's, to plan inside
the long format.
"""

SIZE = 1000
SOURCE = (8064, 6048)          # holiday-courtyard.dng, oriented source pixels

RADIAL = ((3150, 750), (5450, 3050))      # the oval's corners: centre (4300, 1900), radii 1150
LINEAR = ((4032, 4300), (4032, 5800))     # empty on the lawn, full at the path
STROKE = ((6560, 2950), (6560, 4650))     # down the green figure on the right, hat to feet
# The tested looks (docstring). Exposure EV spans -4...4 on a 180 pt slider, so -1.2 is a drag of
# about 24 pt, past the 10 pt below which the driver nudges and lands short (DV-18).
WALL = {"exposure": -1.2, "highlights": 80}
GARDEN = {"exposure": 0.7, "shadows": 50}
RADIUS = 320                   # px, from the default 161: about 25 pt of the slider's travel
# The footprint ring at the Fit preview's scale (about 0.073 pt a source pixel in the 586 pt
# preview): 161 px draws about 23 pt across, 320 px about 47 pt, the figure's width.
# The menu chip's bottom-left corner in 1080-line units: over the card's controls column, clear
# of its title and file name (Develop RAW's take).
MENU_CHIP = {"x": 1084, "y": 760}
SHORTENED = ["SHORTENED", "The 48 MP development took {seconds:.0f} s"]


def preview(sx, sy):
    """A point in the card's Local Masks preview, in oriented source pixels: a `{"canvas"}`
    target lands there through the gesture view's own mapping (Fit or 100%) while the card is
    up (DV-22), whatever height the preview comes out."""
    return {"canvas": [sx, sy]}


def brush_path(start, end, count=12):
    """The brush stroke's points, in source pixels, from `start` to `end`: a stroke takes
    canvas points only, and paints at an even speed."""
    (x0, y0), (x1, y1) = start, end
    return [[round(x0 + (x1 - x0) * i / (count - 1)), round(y0 + (y1 - y0) * i / (count - 1))]
            for i in range(count)]


def card(stage, title, footer, words):
    """A dr-local overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. Each stage's
    steps come in as the narration speaks `words` (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-local", "props": props, "mark_words": words}


def ready(expect=8, settle=0.6, cut=True):
    """Waits until the card's preview shows the latest change: Apply is enabled only then. The
    builder cuts a long wait to 1.5 s once the beat's line is spoken, and a chip says how long
    it really took. `settle` holds the new picture before the next change dims it again."""
    step = {"action": "wait", "until": {"button": "Apply"}, "timeout": 90, "expect": expect,
            "settle": settle}
    if cut:
        step["cut"] = {"keep": 1.5, "chip": SHORTENED}
    return step


def tab(fraction):
    """A segment of the sidebar's Global | Local Masks control: 0.15 of its width lands in
    Global and 0.65 in Local Masks (the labels set the segments' widths)."""
    return {"id": "raw-develop-section", "at": [fraction, 0.5]}


def comparison(fraction):
    """A segment of the preview's After | Before | Split control: 0.16, 0.51 and 0.85."""
    return {"id": "raw-develop-comparison", "at": [fraction, 0.5]}


# The preview toolbar's "Mask overlay" checkbox. Its click carries a `state`, so a retake in
# the same launch ends as the first attempt did (DV-19).
OVERLAY = {"id": "raw-local-overlay"}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (holiday-courtyard.dng is
    8064 x 6048)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    return [
        {
            "name": "Redevelop RAW",
            "zoom": False,  # the card fills the window
            "say": "An iPhone RAW at night. Choose Layer, Redevelop RAW, and open the Local "
                   "Masks tab.",
            "steps": [
                # The upper floodlight's glare on the wall.
                {"action": "move", "target": {"canvas": at(0.53, 0.3)}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Redevelop RAW", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Redevelop RAW…"], "settle": 0.5,
                 "chip": MENU_CHIP},
                # The card's first development: no cut, so the tab's click follows the line.
                ready(expect=5, settle=0.2, cut=False),
                {"action": "click", "target": tab(0.65), "settle": 0.4},
                ready(expect=3),
            ],
        },
        {
            "name": "A radial mask",
            "zoom": False,
            "say": "Click New Radial, and drag an oval over the glare on the wall.",
            "steps": [
                {"cue": "New Radial", "lead": 0.4},
                {"action": "click", "target": {"button": "New Radial"}, "settle": 0.3},
                # The click asks for a preview with no local selected (a redisplay, which
                # develops nothing); the drag needs it shown.
                ready(expect=0.5, settle=0.2, cut=False),
                {"cue": "drag an oval", "lead": 0.3},
                {"action": "drag", "from": preview(*RADIAL[0]), "to": preview(*RADIAL[1]),
                 "seconds": 1.3, "settle": 0.2},
                ready(expect=8, settle=0.8),
            ],
        },
        {
            "name": "Darken it",
            "zoom": False,
            # Each slide shows its proxy under the drag, without the overlay; the release's
            # exact development brings the red oval back over the calmer wall. The pointer
            # rests at the drag's end, by the oval, while the first sentence names it.
            "say": "The red overlay shows the mask. Lower Exposure inside it, and raise "
                   "Highlights to calm the glare.",
            "steps": [
                {"cue": "Lower Exposure", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Exposure EV:"},
                 "value": WALL["exposure"], "seconds": 0.8, "glide": 0.8, "settle": 0.2},
                {"cue": "raise Highlights", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Highlights:"},
                 "value": WALL["highlights"], "seconds": 1.0, "settle": 0.2},
                ready(expect=10, settle=1.5),
            ],
            "tail": 0.6,
        },
        {
            "name": "A linear mask",
            "zoom": False,
            "say": "New Linear clears the overlay: the wall is calmer. Now drag from the lawn "
                   "down to the path.",
            "steps": [
                {"cue": "New Linear", "lead": 0.4},
                {"action": "click", "target": {"button": "New Linear"}, "settle": 0.3},
                # The calmer wall, without its overlay, held while the line names it.
                ready(expect=0.5, settle=2.0, cut=False),
                {"cue": "drag from", "lead": 0.3},
                {"action": "drag", "from": preview(*LINEAR[0]), "to": preview(*LINEAR[1]),
                 "seconds": 1.3, "settle": 0.2},
                ready(expect=14, settle=0.8),
            ],
        },
        {
            "name": "Brighten it",
            "zoom": False,
            # The garden lifts under the drags (the proxy); the release's exact development
            # brings the red gradient back, and the "Judge it" beat names the result.
            "say": "Now raise Exposure and Shadows.",
            "steps": [
                {"cue": "raise Exposure", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Exposure EV:"},
                 "value": GARDEN["exposure"], "seconds": 0.8, "settle": 0.2},
                {"cue": "Shadows", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Shadows:"},
                 "value": GARDEN["shadows"], "seconds": 1.0, "settle": 0.2},
                ready(expect=18, settle=1.2),
            ],
            "tail": 0.4,
        },
        {
            "name": "The brush",
            "zoom": False,
            "say": "Choose Brush Add as the Mask tool, make it bigger, and paint the figure on "
                   "the right into this mask.",
            "steps": [
                # Down to Mask tool and its brush rows, below the range rows; the choice
                # follows the scroll.
                {"cue": "Choose Brush Add", "lead": 0.3},
                {"action": "scroll", "target": {"id": "raw-local-tool"}, "seconds": 0.9,
                 "settle": 0.3},
                {"action": "choose", "target": {"id": "raw-local-tool"}, "item": "Brush Add",
                 "settle": 0.4},
                {"cue": "bigger", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Radius px:"}, "value": RADIUS,
                 "seconds": 0.9, "settle": 0.2},
                # The glide crosses the preview to the figure's hat with the footprint ring
                # under the pointer (the driver hands its moves to the gesture view's tracking
                # area), and the ring follows the stroke down to the feet. The overlay is on, so
                # the result is the stroke's red column joining the linear's red gradient.
                {"cue": "paint the figure", "lead": 0.6},
                {"action": "stroke", "points": brush_path(*STROKE), "seconds": 1.4,
                 "glide": 1.0, "settle": 0.2},
                ready(expect=22, settle=1.6),
            ],
        },
        {
            "name": "Judge it",
            "zoom": False,
            # Mask overlay off redraws the kept result (a redisplay, nothing developed again).
            "say": "Turn off Mask overlay: the dark garden opens up.",
            "steps": [
                {"cue": "Turn off Mask overlay", "lead": 0.3},
                {"action": "click", "target": OVERLAY, "state": False, "glide": 0.8,
                 "settle": 0.2},
                ready(expect=0.5, settle=2.4, cut=False),
            ],
            "tail": 0.6,
        },
        {
            "name": "Before and after",
            "zoom": False,
            # On the Local Masks tab: its After is the finished picture for this recipe (the
            # docstring), and the brush beat's scroll leaves the Global switch out of view.
            "say": "Before is the camera's development. After has both masks.",
            "steps": [
                {"cue": "Before", "lead": 0.2},
                {"action": "click", "target": comparison(0.51), "settle": 2.0},
                {"cue": "After", "lead": 0.2},
                {"action": "click", "target": comparison(0.16), "settle": 1.2},
            ],
            "tail": 1.0,
        },
        {
            "name": "Apply",
            "zoom": False,
            "say": "Apply, and the masks stay with the RAW layer, ready to change again.",
            "steps": [
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.5},
                {"action": "wait", "until": "idle", "timeout": 90, "expect": 6, "settle": 0.6,
                 "cut": {"keep": 1.5, "chip": ["SHORTENED", "Applying took {seconds:.0f} s"]}},
                {"action": "move", "target": {"canvas": at(0.5, 0.82)}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "tail": 0.8,
        },
    ]


STORY = {
    "slug": "develop-local",
    "format": "long",
    "pages": ["redevelop-local-masks", "redevelop-local-tools"],
    "photo": "holiday-courtyard.dng",
    "captions": True,
    "content": [1600, 900],    # the Develop RAW card is 1050 pt wide, its height the window's
    "working_limit_gib": 8,    # a 16 GB Mac's automatic limit; the develop needs 4.4 GB
    "title": {
        "kicker": "RAW",
        "title": "Local Adjustments",
        "subtitle": "Darken one part of a RAW photo and brighten another, inside the development.",
    },
    "intro": "Some fixes belong to one part of the picture. Here is how Develop RAW makes "
             "them.",
    "explain": [
        {
            "name": "A mask with settings",
            "say": "A local adjustment is a mask with its own settings: the mask says where, the "
                   "settings how much, and the rest stays as it was.",
            "overlays": [card("mask", "A LOCAL ADJUSTMENT", "MASK  +  SETTINGS",
                              ["a mask", "says where", "the settings", "the rest"])],
        },
        {
            "name": "Three ways to draw it",
            "say": "Draw it as a radial oval, a linear fade, or with a brush that adds or takes "
                   "away.",
            "overlays": [card("tools", "THREE WAYS TO DRAW A MASK",
                              "LAYER  ▸  REDEVELOP RAW…  ·  LOCAL MASKS",
                              ["radial", "linear", "brush"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's local adjustments in Develop RAW, in Doctored."},
    "youtube": {
        "title": "Local adjustments in a RAW development, in Doctored",
        "description": "A local adjustment is a mask with settings of its own. In Layer > "
                       "Redevelop RAW, the Local Masks tab draws masks as a radial oval, a "
                       "linear fade or with a brush, and adjusts exposure, highlights and "
                       "shadows inside them: here a floodlit wall is darkened and a dark "
                       "garden brightened in an iPhone RAW at night. Mask overlay shows the "
                       "selected mask in red and turns off to judge the result, and the preview "
                       "follows the tone sliders as they move. The masks stay with the RAW "
                       "layer's recipe, so Redevelop RAW can change them again at any time."
                       "\n\nPhoto: an iPhone RAW (DNG).",
        "tags": ["Doctored", "photo editing", "camera RAW", "DNG", "local adjustments",
                 "masks", "radial filter", "graduated filter", "macOS"],
    },
}
