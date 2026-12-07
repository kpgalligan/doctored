"""Dodge and Burn: a copy of the photo, the Dodge / Burn tool's brush options, the dark walls
dodged and the bright haze burned, then before and after. A short quick tip (issue #90).

No explainer graphic: the intro says what the two do, and each change is on the whole photo.

Layer > Layer Via Copy (Command-J, EditorViewController.layerViaCopy) with nothing selected
copies the whole layer, named "Background copy", and makes it active, so the tool works on the
copy and the original stays below for the comparison. The Dodge / Burn tool is picked by its
rail slot (`{"tool": "dodge"}`), not by O: O cycles Dodge / Burn and Sponge, so in a retake in
the same launch, with Dodge already current, it would pick Sponge.

The options bar (EditorViewController+ToolOptions.paintClusters) holds, at the take's 1280 pt
width, Size (`paint.size`), Hardness (`paint.hardness`), Exposure (`paint.opacity`, which
Dodge / Burn reads as its strength, paintAmountLabel), the mode pop-up (`paint.mode`: Dodge,
Burn), Range (`paint.range`: Shadows, Midtones, Highlights) and Protect Tones
(`paint.protectTones`), with Flow, Spacing and the rest in More (the docs' dodge-burn capture,
also 1280 pt wide). A fresh preferences domain starts the tool at Size 24, Hardness 100,
Exposure 50%, Dodge, Midtones and Protect Tones off (ToolOptionsStore). Each field is typed
(click, Command-A, the digits, Return, which commits there and hands the keys back to the
canvas, DV-17), so a retake in the same launch ends as the first attempt did; the checkbox click
carries `state` (DV-19) for the same reason, and the pop-ups are `choose` steps (DV-19).

A stroke recomputes the whole layer from its base on every tick
(EditorViewController.updateBytePaintStroke -> RasterDocument.dodgeBurnLayer), so the change
grows under the brush as it moves. The tone curves (core doc_retouch.rs `shaped`): Midtones is
a gamma, which brings the dark brick out and keeps black black (Shadows lifts the black point
instead, a flat grey veil, as the first check showed); Burn on Highlights scales the white point
down, so the near-white haze turns a pale grey and black stays put. Protect Tones scales a
pixel's three channels together, so the dodged brick keeps its red.

The photo is hamburg-canal-2400.jpg, 2400 x 1584: hamburg-canal.jpg (Nick Scheerbart on
Unsplash) resized from 4545 x 3000, because each tick's cost grows with the canvas (an MCP
stroke at 2400 px took 0.07-0.15 s). A canal between two brick warehouses: the left wall is lit
at its top and in deep shadow from about y 500 down, the right wall (x 1580-2400) is in shadow
from top to bottom, and the sky between them (x 780-1580, y 0-520) is a near-white haze over a
bridge at y 760-880 and a small boat at (1450, 1050).
Checked over MCP in a background instance of a renamed copy of the Release app (2026-12-06):
layer_via_copy 0.13 s; four dodge strokes, 600 px, hardness 0, exposure 40, Midtones, Protect
Tones, down and up each wall, 0.12-0.15 s each, bring out the brick and the windows of both
walls; two burn strokes, 500 px, Highlights, across the haze, 0.07-0.09 s each, turn it from
white to a pale grey. At exposure 30 on Shadows the walls barely changed and took a grey veil.
The story joins each wall's two strokes, and the haze's two, into one stroke apiece (one
stroke's coverage does not double where it crosses itself), and the burn keeps the 600 px brush.
The story's own strokes and settings, rendered the same way (0.09-0.17 s a stroke), gave the
same walls and haze, and the burn's soft edge left the lit tops of the walls as they were.
A stroke on the full 4545 x 3000 photo took 0.33-0.37 s over MCP, whatever its length.
Every run of the story parsed in that instance (each with a bogus last step), and after a
Layer Via Copy `wait {until}` found the Background copy row and eye, the rail's Dodge slot and
the canvas; the `paint.*` controls show only once Dodge / Burn is the tool, which needs a take.

Layout: the default 1280 x 720 pt content (no sheet opens), the photo fitted.

Takes (2026-12-07): take 1 was right but ended the dodge beat on the glide to the canal, so its
late still caught a blurred pointer over the walls; the dodge beat now rests there 1.2 s (the
burn beat 0.8 s). Take 2 is the video, 57 s; the live dodge and burn grew under the brush with
every tick, and the 2400 px photo kept up.
"""

SIZE = 600      # px: the brush, about 220 pt across at the window's fit
HARDNESS = 0    # %: soft from the centre out
EXPOSURE = 40   # %: the strength, for both the dodge and the burn (the burn keeps the brush)


def set_field(field, value):
    """Click an options-bar field, select its text, type `value` and commit with Return (in
    the options bar, never in a sheet: DV-15), which hands the keys back to the canvas."""
    return [
        {"action": "click", "target": {"id": field}, "glide": 0.7, "settle": 0.15},
        {"action": "key", "keys": "cmd+a", "settle": 0.15},
        {"action": "type", "text": str(value), "rate": 8, "settle": 0.15},
        {"action": "key", "keys": "return", "settle": 0.3},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (hamburg-canal-2400.jpg is 2400 x
    1584); the strokes are designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 2400), round(y * height / 1584)]

    middle = at(1200, 1100)  # the canal, below the bridge
    # Each wall in one stroke: down its shadow and back up beside it (the left wall's shadow
    # starts near y 500, the right wall's at the top). One stroke's coverage never doubles
    # where it crosses itself, so the U is as even as two strokes.
    left_wall = [at(150, 560), at(150, 1060), at(160, 1580), at(420, 1500), at(450, 1100),
                 at(470, 600)]
    right_wall = [at(1820, 250), at(1830, 900), at(1800, 1560), at(2220, 1570),
                  at(2230, 900), at(2220, 200)]
    # Across the haze, left to right near the top, then back lower down, above the bridge.
    haze = [at(780, 110), at(1180, 130), at(1580, 110), at(1560, 380), at(1180, 400),
            at(800, 380)]
    return [
        {
            "name": "The tool and its brush",
            # Auto zoom follows the pointer to the rail and the options bar, where the fields
            # are 11 pt type.
            "say": "Press Command J to copy the photo to a new layer. Then pick Dodge and Burn, "
                   "and set a big, soft brush: Size 600, Hardness 0. Exposure is the strength: "
                   "40 percent. Protect Tones keeps the colours.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"cue": "Command J", "lead": 0.3},
                {"action": "key", "keys": "cmd+j", "settle": 0.3,
                 "chip": {"text": "⌘J  ·  Layer Via Copy"}},
                {"cue": "new layer", "lead": 0.3},
                {"action": "move", "target": {"row": "Background copy"}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "Dodge and Burn", "lead": 0.4},
                {"action": "click", "target": {"tool": "dodge"}, "glide": 1.0, "settle": 0.4,
                 "chip": {"label": "TOOL", "text": "Dodge / Burn"}},
                {"cue": "big, soft brush", "lead": 0.4},
                *set_field("paint.size", SIZE),
                *set_field("paint.hardness", HARDNESS),
                {"cue": "Exposure", "lead": 0.3},
                *set_field("paint.opacity", EXPOSURE),
                {"cue": "Protect Tones", "lead": 0.3},
                {"action": "click", "target": {"id": "paint.protectTones"}, "state": True,
                 "glide": 0.7, "settle": 0.4},
            ],
            "tail": 0.8,
        },
        {
            "name": "Dodge",
            "zoom": False,  # the change is on both walls: keep the whole photo in the picture
            # Mode and Range are chosen, not assumed: a retake in the same launch keeps the
            # last attempt's Burn and Highlights.
            "say": "With the mode on Dodge, Range picks the tones it changes most: Midtones. "
                   "Paint the dark walls, and the brick comes out of the shadow.",
            "steps": [
                {"cue": "mode on Dodge", "lead": 0.3},
                {"action": "choose", "target": {"id": "paint.mode"}, "item": "Dodge",
                 "glide": 0.8, "settle": 0.2, "chip": {"label": "MODE", "text": "Dodge"}},
                {"cue": "Midtones", "lead": 0.3},
                {"action": "choose", "target": {"id": "paint.range"}, "item": "Midtones",
                 "glide": 0.4, "settle": 0.2, "chip": {"label": "RANGE", "text": "Midtones"}},
                {"cue": "Paint the dark walls", "lead": 0.4},
                {"action": "stroke", "points": left_wall, "seconds": 1.8, "glide": 0.9,
                 "settle": 0.1},
                {"action": "stroke", "points": right_wall, "seconds": 1.8, "glide": 0.8,
                 "settle": 0.2},
                # Off the wall to the canal, so the outline does not sit on the dodged brick,
                # and rest there: the steps outrun the line, so this settle is the walls'
                # hold (take 1 ended on the glide, its late still on a blurred pointer).
                {"action": "move", "target": {"canvas": middle}, "glide": 0.7, "settle": 1.2},
            ],
            "tail": 1.4,  # the dodged walls
        },
        {
            "name": "Burn",
            "zoom": False,  # the haze and both walls stay in the picture
            "say": "Now switch to Burn, and Range to Highlights. Paint the bright haze down.",
            "steps": [
                {"cue": "switch to Burn", "lead": 0.3},
                {"action": "choose", "target": {"id": "paint.mode"}, "item": "Burn",
                 "glide": 0.8, "settle": 0.2, "chip": {"label": "MODE", "text": "Burn"}},
                {"cue": "Range to Highlights", "lead": 0.2},
                {"action": "choose", "target": {"id": "paint.range"}, "item": "Highlights",
                 "glide": 0.4, "settle": 0.2, "chip": {"label": "RANGE", "text": "Highlights"}},
                {"cue": "Paint the bright haze", "lead": 0.3},
                {"action": "stroke", "points": haze, "seconds": 2.0, "glide": 0.8,
                 "settle": 0.2},
                {"action": "move", "target": {"canvas": middle}, "glide": 0.7, "settle": 0.8},
            ],
            "tail": 1.4,  # the grey haze
        },
        {
            "name": "Before and after",
            "zoom": False,  # the whole photo, and the eye in the Layers panel
            "say": "Hide the copy to compare. This is before. And after.",
            "steps": [
                {"cue": "Hide the copy", "lead": 0.3},
                {"action": "move", "target": {"eye": "Background copy"}, "glide": 0.9},
                {"cue": "This is before", "lead": 0.3},
                {"action": "click", "target": {"eye": "Background copy"}, "settle": 0},
                # The original holds 2 s, whenever "And after" comes.
                {"action": "wait", "seconds": 2.0},
                {"cue": "And after", "lead": 0.2},
                {"action": "click", "target": {"eye": "Background copy"}, "settle": 0.8},
            ],
            "chip": ("COMPARE", "Click the eye beside the layer"),
            "tail": 1.8,  # the finished photo, about 2.6 s from the click to the outro card
        },
    ]


STORY = {
    "slug": "brushes-dodge-burn",
    "format": "short",
    # The Dodge / Burn options bar, and the Size and Hardness fields every brush tool shares.
    "pages": ["dodge-burn", "brush-options"],
    "photo": "hamburg-canal-2400.jpg",
    "captions": True,
    "title": {
        "kicker": "RETOUCH",
        "title": "Dodge and Burn",
        "subtitle": "Lighten and darken a photo with a brush.",
    },
    "intro": "Dodge lightens and Burn darkens, wherever you paint.",
    "explain": [],  # each change is on the whole photo, and the lines name it
    "beats": beats,
    "outro": {"say": "That's Dodge and Burn, in Doctored."},
    "youtube": {
        "title": "Dodge and Burn in Doctored",
        "description": "A quick tip: Layer Via Copy (Command-J) puts the photo on a layer of "
                       "its own, and the Dodge / Burn tool lightens or darkens it wherever you "
                       "paint. Size and Hardness set the brush, Exposure its strength, Range "
                       "the tones it changes most, and Protect Tones keeps the colours. Here "
                       "Dodge on Midtones brings two shaded brick walls out of the shadow, and "
                       "Burn on Highlights tones down a white haze; the layer's eye shows "
                       "before and after.\n\nPhoto: Nick Scheerbart on Unsplash.",
        "tags": ["Doctored", "photo editing", "dodge and burn", "retouching", "brush options",
                 "macOS"],
    },
}
