"""The Spot Healing Brush and the Clone Stamp: a feature video (issue #90).

The explainer draws the three ideas (graphics/dr-heal.js); the app beats then do them in
Doctored through the demo driver. J picks the Spot Healing Brush (the first of the healing
slot's tools, EditorTool.tool(forKey:)) and S the Clone Stamp. Each size is typed into the
options bar's field (`paint.size`, `paint.hardness`: click, Select All, the digits, Return),
an absolute value, so a retake in the same launch starts from the same brushes.

The Spot Healing Brush needs no source: on release its stroke is inpainted from a ring of
pixels around it and blended into their light (spot_heal_stroke's catalog entry). The Clone
Stamp's source is set with an Option-click on the canvas (ImageCanvasView.mouseDown reads the
click's own modifier flags), and every stroke re-aims from that point, the offset fixed along
the stroke, so the zigzag over the ferry is one stroke. After the Option-click the brush shows
the source at half strength inside its outline (Source overlay, on by default). The
Option-click is a click step's `modifiers: ["opt"]` (DV-19): the press and release carry the
flag, with a flagsChanged before and after; the cursor file has no field for it, so the beat's
chip says it.

The photo is harbor-ferry.jpg (Justin Leibow on Unsplash, picsum 657), 1820 x 2305: a grey
harbour, a small white boat on the horizon at the left (x 20-120, y 749-765 with its wake), a
ferry at x 308-457, y 675-770 standing on the horizon in front of a low headland that runs
from the left edge to about x 305, and the water below. The take shows it at 100 %, its view
centred on the horizon's left end (`view`), and Zoom to Fit shows the whole photo at the end.

Checked over MCP and in demo runs in a background instance of the Release app, 2026-12-06:
the 30 px heal along the boat takes 0.10 s and leaves the horizon clean; a heal stroke that
stopped short of the boat's wake left a white fleck, so the stroke runs past both ends. Smoothing
is not the reason: a canvas stroke ends on its release point at 20 % and at 0 %. A stroke that
ends half way along the boat raises the water there a few pixels above the horizon, on the canvas
and over MCP alike, and a stroke along the boat's whole length raises it less, with a soft edge
(both replayed 2026-12-08). Cloning from the right (the haze there is about 7 levels
lighter, and a lighter column of haze stands right of the ferry) left a pale patch; from the left,
the headland carries on behind where the ferry was and the horizon stays straight. The clone
(80 px, hardness 40, the source 218 px left of the stroke's first point, so its copy stops short
of the ferry's bow) takes 0.22 s.
"""

SIZE = 1000
SPOT = 30         # px: the Spot Healing Brush along the small boat
CLONE = 80        # px: the Clone Stamp over the ferry
HARDNESS = 40     # %: a soft edge for the clone


def card(stage, title, footer=""):
    """A dr-heal overlay centred across the 1920 x 1080 frame and 40 px above its middle, so
    a two-line caption (its top near y 884) clears the footer. Its box is size + 52 wide and
    0.62 size + 111 tall."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2 - 40}
    return {"name": "dr-heal", "props": props}


def set_field(field, value):
    """Click an options-bar field, select its text, type `value` and commit with Return (in
    the options bar, never in a sheet: DV-15), which hands the keys back to the canvas."""
    return [
        {"action": "click", "target": {"id": field}, "settle": 0.2},
        {"action": "key", "keys": "cmd+a", "settle": 0.2},
        {"action": "type", "text": str(value), "rate": 6, "settle": 0.2},
        {"action": "key", "keys": "return", "settle": 0.3},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (harbor-ferry.jpg is 1820 x 2305);
    the strokes are designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 1820), round(y * height / 2305)]

    boat = [at(17, 757), at(58, 757), at(94, 759), at(131, 760)]
    # On the headland and the horizon left of the ferry, level with the stroke's first point.
    source = at(254, 758)
    # Three rows over the ferry, right to left, then back, then over the masts: one stroke.
    ferry = [at(472, 758), at(385, 758), at(294, 758), at(294, 724), at(385, 724),
             at(472, 724), at(457, 688), at(385, 688), at(301, 688)]
    return [
        {
            "name": "A grey harbour",
            "say": "Here is a grey harbour, with a small boat on the left, and a big ferry.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"cue": "small boat", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(70, 740)}, "glide": 1.2, "settle": 0.3},
                {"cue": "big ferry", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(385, 700)}, "glide": 1.0, "settle": 0.4},
            ],
        },
        {
            "name": "The Spot Healing Brush",
            "say": "Press J for the Spot Healing Brush, and set its size to 30 pixels.",
            "steps": [
                {"cue": "Press J", "lead": 0.3},
                {"action": "key", "keys": "j", "settle": 0.3,
                 "chip": {"text": "J  ·  Spot Healing Brush"}},
                {"cue": "set its size", "lead": 0.3},
                *set_field("paint.size", SPOT),
                {"action": "move", "target": {"canvas": boat[0]}, "glide": 1.0, "settle": 0.3},
            ],
        },
        {
            "name": "Paint over the boat",
            "zoom": False,  # the focus below holds the boat instead
            "focus": {"scale": 2.0, "beats": 1},
            "say": "Paint over the boat and its wake. When you let go, it's gone.",
            "steps": [
                {"cue": "Paint over", "lead": 0.2},
                {"action": "stroke", "points": boat, "seconds": 1.2, "settle": 1.6},
            ],
            "tail": 1.2,
        },
        {
            "name": "The Clone Stamp",
            "say": "The ferry is bigger, and the horizon behind it must stay straight. Press S "
                   "for the Clone Stamp.",
            "steps": [
                {"action": "move", "target": {"canvas": at(385, 720)}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "Press S", "lead": 0.3},
                {"action": "key", "keys": "s", "settle": 0.4,
                 "chip": {"text": "S  ·  Clone Stamp"}},
            ],
        },
        {
            "name": "Size and hardness",
            "say": "Set its size to 80 pixels, and its hardness to 40 percent, for a soft edge.",
            "steps": [
                {"cue": "Set its size", "lead": 0.3},
                *set_field("paint.size", CLONE),
                {"cue": "its hardness", "lead": 0.3},
                *set_field("paint.hardness", HARDNESS),
            ],
            "tail": 0.6,
        },
        {
            "name": "Pick the source",
            "zoom": False,  # the focus below holds the ferry and its source
            # Centred between the source and where the brush rests over the ferry, and held
            # through the next beat's stroke, which stays inside that region.
            "focus": {"scale": 1.6, "beats": 2, "on": "moves"},
            "say": "Option-click the hills beside the ferry to pick the source. Now the brush "
                   "shows what it will copy.",
            "steps": [
                {"action": "move", "target": {"canvas": source}, "glide": 1.1, "settle": 0.2},
                {"cue": "Option-click", "lead": 0.1},
                {"action": "click", "target": {"canvas": source}, "modifiers": ["opt"],
                 "settle": 0.4},
                {"cue": "Now the brush", "lead": 0.3},
                # Over the ferry's middle: inside the outline the hills show at half strength
                # over it. (Take 2 rested at its right end, where the ghost was hard to see.)
                {"action": "move", "target": {"canvas": at(395, 730)}, "glide": 1.4,
                 "settle": 0.6},
            ],
            "chip": ("SOURCE", "⌥-click sets where the Clone Stamp copies from"),
            "tail": 1.0,
        },
        {
            "name": "Paint over the ferry",
            "zoom": False,  # the last beat's focus holds the ferry
            "say": "Paint over the ferry. Every dab copies from the same distance away, so the "
                   "horizon carries straight on.",
            "steps": [
                {"cue": "Paint over", "lead": 0.2},
                {"action": "stroke", "points": ferry, "seconds": 2.8, "settle": 1.4},
            ],
            "tail": 1.2,
        },
        # Undo and Redo are a beat each, so each state is held and has its own stills.
        {
            "name": "Undo",
            "zoom": False,  # keep the whole horizon in the picture
            "say": "Undo brings the ferry back.",
            "steps": [
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: the ferry is back"}},
            ],
            "tail": 1.6,
        },
        {
            "name": "Redo",
            "zoom": False,  # keep the whole horizon in the picture
            "say": "Redo takes it away again.",
            "steps": [
                {"cue": "Redo", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+z", "settle": 0.8,
                 "chip": {"text": "⇧⌘Z  ·  Redo: gone again"}},
            ],
            "tail": 1.4,
        },
        {
            "name": "The whole photo",
            "zoom": False,  # the whole photo, as Zoom to Fit shows it
            "say": "Zoom to Fit shows the whole photo: an empty harbour.",
            "steps": [
                {"cue": "Zoom to Fit", "lead": 0.2},
                {"action": "menu", "path": ["View", "Zoom to Fit"], "settle": 0.8},
            ],
            "tail": 2.0,
        },
    ]


STORY = {
    "slug": "healing",
    "format": "long",
    "pages": ["spot-healing-brush", "clone-stamp"],
    "photo": "harbor-ferry.jpg",
    "captions": True,
    # 100 %, the horizon's left end in the middle: the clip view keeps the left edge in place.
    "view": {"zoom": 1, "center": {"x": 440, "y": 760}},
    "title": {
        "kicker": "RETOUCHING",
        "title": "Spot Healing and Clone Stamp",
        "subtitle": "Paint away a small spot, or copy over something bigger.",
    },
    "intro": "Two brushes take things out of a photo. Here is how each one works, and when to "
             "use it.",
    "explain": [
        {
            "name": "The Spot Healing Brush",
            "say": "The Spot Healing Brush needs no source. Paint over a spot, and it is filled "
                   "from the pixels around it, then blended into their light.",
            "overlays": [card("spot", "SPOT HEALING BRUSH",
                              "NO SOURCE TO PICK  ·  IT BLENDS INTO THE LIGHT AROUND IT")],
        },
        {
            "name": "The Clone Stamp",
            "say": "The Clone Stamp copies. Option-click where to copy from, then paint, and it "
                   "copies from the same distance away all along the stroke.",
            "overlays": [card("clone", "CLONE STAMP",
                              "⌥-CLICK THE SOURCE  ·  PAINT  ·  THE OFFSET STAYS FIXED")],
        },
        {
            "name": "Which one",
            "say": "Use spot healing for small things like dust and specks. Use the Clone Stamp "
                   "for bigger things, where a line has to carry on.",
            "overlays": [card("which", "WHICH ONE")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's the Spot Healing Brush and the Clone Stamp, in Doctored."},
    "youtube": {
        "title": "Spot Healing Brush and Clone Stamp in Doctored",
        "description": "Two ways to take things out of a photo in Doctored. The Spot Healing "
                       "Brush needs no source: paint over a small spot and it is filled from the "
                       "pixels around it and blended into their light. The Clone Stamp copies: "
                       "Option-click a source, then paint, and every dab copies from the same "
                       "distance away, so a horizon carries straight on. Here a small boat and a "
                       "ferry leave a grey harbour.\n\nPhoto: Justin Leibow on Unsplash.",
        "tags": ["Doctored", "photo editing", "spot healing brush", "clone stamp", "retouching",
                 "object removal", "macOS"],
    },
}
