"""Develop RAW, from the camera's own settings to a warmer, brighter development and back
again: the fifth feature video (issue #90).

The explainer draws the three ideas (graphics/dr-raw.js); the app beats then do them in
Doctored through the demo driver. The take opens the photo over MCP, which develops a camera
RAW with the camera's own settings and shows no card; File > Open would show the same Develop
RAW card first, but its open panel cannot be driven and its new window would open outside the
recorded crop. So the card comes from Layer > Redevelop RAW... (EditorViewController.redevelopRaw):
the camera file is kept inside the layer with its recipe, and the card opens on the saved
settings. It is a modal window, not a sheet: the driver searches it first and centres it over
the recorded window (DemoDriver.placeModal), and it is 1050 x 852 pt on the built-in
display, so the take records 1600 x 900 pt of content (`content`). Its controls column scrolls,
with White balance and the main sliders below the camera and lens block, so a `scroll` step
brings White balance to the top first.

Every change develops the whole 48-megapixel file again before the preview shows it (the
status reads "Native development ready · Apply uses this exact result"), and Apply stays
disabled until then; a `wait {until: {"button": "Apply"}}` follows each change. Measured on
the Release app, 2026-12-05: a headless develop of this file takes 2.4-3.0 s. The develop
needs 4.4 GB of working memory, past the 2 GiB test pin, so the take runs at 8 GiB, the
automatic limit of a 16 GB Mac (`working_limit_gib`).

The photo is the owner's own iPhone RAW (owner-iphone.dng, 8064 x 6048, private until the
video is published): a lamp-lit room at night, which the camera rendered cool and neutral (as
shot 2672 K). Its noise reduction and highlight recovery change little at the card's size, so
the beats use white balance, exposure and shadows.
"""

# K, from 2672 as shot. Aimed at 4000 (lamp-warm; 4500 turned orange in headless variants); the
# knob, four points away, lands near 3300 K (take 1: 3290 K), which reads warm too.
TEMPERATURE = 4000
EXPOSURE = 0.5      # EV
SHADOWS = 1.9       # from the camera's 0.9; 1.6 barely showed at the card's size
SIZE = 1000


def card(stage, title, footer=""):
    """A dr-raw overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-raw", "props": props}


def ready(expect=4, settle=0.4):
    """Waits until the card's preview shows the latest settings: Apply is enabled only then.
    `settle` holds the new picture before the next change blanks it again."""
    return {"action": "wait", "until": {"button": "Apply"}, "timeout": 90, "expect": expect,
            "settle": settle}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (owner-iphone.dng is 8064 x 6048)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    return [
        {
            "name": "A RAW photo",
            "say": "Here is a RAW photo from an iPhone: a room lit by lamps at night. It opened "
                   "with the camera's own settings, as a camera RAW layer.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"action": "move", "target": {"canvas": at(0.7, 0.2)}, "glide": 1.4, "settle": 0.4},
                {"cue": "camera RAW layer", "lead": 0.5},
                {"action": "move", "target": {"eye": "Background"}, "glide": 1.2, "settle": 0.4},
            ],
        },
        {
            "name": "Redevelop RAW",
            "zoom": False,  # the card fills the window
            "say": "Choose Layer, Redevelop RAW. The Develop card shows the photo beside its "
                   "develop settings.",
            "steps": [
                {"cue": "Redevelop RAW", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Redevelop RAW…"], "settle": 0.5},
                ready(expect=6),
            ],
        },
        {
            "name": "A warmer white balance",
            "zoom": False,
            "say": "The camera chose a cool white for this lamp-lit room. Scroll to White "
                   "balance, set it to Custom, and raise the temperature a little.",
            "steps": [
                {"cue": "Scroll to White", "lead": 0.3},
                {"action": "scroll", "target": {"id": "raw-develop-white-balance"},
                 "seconds": 1.1, "settle": 0.3},
                {"cue": "set it to Custom", "lead": 0.4},
                {"action": "choose", "target": {"id": "raw-develop-white-balance"},
                 "item": "Custom", "settle": 0.4},
                {"cue": "raise the temperature", "lead": 0.3},
                # 2000-50000 K on a 180 pt slider: about four points of travel, which the
                # driver passes and comes back to (a shorter drag left the knob still).
                {"action": "slide", "target": {"slider": "Temperature:"}, "value": TEMPERATURE,
                 "seconds": 0.9, "settle": 0.2},
                # Held: take 1 showed the warm picture for half a second before the exposure
                # slide blanked the preview again.
                ready(settle=2.2),
            ],
            "tail": 1.0,
        },
        {
            "name": "Brighter, with open shadows",
            "zoom": False,
            "say": "Raise the exposure, and lift the shadows under the table. Each change "
                   "develops the whole file again, so what you see is exactly what Apply keeps.",
            "steps": [
                {"cue": "Raise the exposure", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Exposure:"}, "value": EXPOSURE,
                 "seconds": 0.9, "settle": 0.2},
                {"cue": "lift the shadows", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Shadows:"}, "value": SHADOWS,
                 "seconds": 1.1, "settle": 0.2},
                ready(),
            ],
            "tail": 1.0,
        },
        {
            "name": "Apply",
            "zoom": False,
            "say": "Click Apply, and the layer takes the new development.",
            "steps": [
                {"cue": "Click Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 1.2},
                {"action": "move", "target": {"canvas": at(0.45, 0.62)}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "tail": 1.0,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole room in the picture
            "say": "Undo shows the camera's own development. Redo brings yours back.",
            "steps": [
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: the camera's development"}},
                {"cue": "Redo", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+z", "settle": 0.8,
                 "chip": {"text": "⇧⌘Z  ·  Redo: yours"}},
            ],
            "tail": 1.2,
        },
        {
            "name": "Develop it again",
            "zoom": False,
            "say": "The camera file stays inside the layer, so you can develop it again at any "
                   "time. Choose Redevelop RAW, and your settings are still there.",
            "steps": [
                {"cue": "Choose Redevelop RAW", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Redevelop RAW…"], "settle": 0.5},
                ready(expect=6),
                {"action": "scroll", "target": {"id": "raw-develop-white-balance"},
                 "seconds": 1.0, "settle": 0.2},
                # Held on the saved values (take 1 cancelled 1.6 s after the scroll).
                {"action": "move", "target": {"slider": "Temperature:"}, "glide": 0.8,
                 "settle": 2.0},
                {"action": "click", "target": {"button": "Cancel"}, "settle": 0.8},
            ],
            "tail": 0.6,
        },
    ]


STORY = {
    "slug": "develop-raw",
    "photo": "owner-iphone.dng",
    "captions": True,
    "content": [1600, 900],    # the Develop RAW card is 1050 x 852 pt
    "working_limit_gib": 8,    # a 16 GB Mac's automatic limit; the develop needs 4.4 GB
    "title": {
        "kicker": "RAW",
        "title": "Develop RAW",
        "subtitle": "Develop a camera's RAW file, and develop it again whenever you like.",
    },
    "intro": "A camera's RAW file holds more than a finished photo. Here is what that means, "
             "and how Doctored develops one.",
    "explain": [
        {
            "name": "What a RAW file holds",
            "say": "A RAW file keeps what the sensor recorded: a wider range of light, and no "
                   "white balance decided yet. A JPEG has already made those choices, and "
                   "thrown the rest away.",
            "overlays": [card("range", "WHAT A RAW FILE HOLDS",
                              "MORE RANGE TO RECOVER  ·  WHITE BALANCE STILL OPEN")],
        },
        {
            "name": "Developing it",
            "say": "Developing turns that data into pixels. White balance, exposure and shadows "
                   "decide how, and the same file can be developed many ways.",
            "overlays": [card("develop", "DEVELOPING", "ONE FILE, MANY DEVELOPMENTS")],
        },
        {
            "name": "It stays with the layer",
            "say": "In Doctored, the camera file stays inside its layer, with its develop "
                   "settings. Save the document, and you can develop it again whenever you like.",
            "overlays": [card("layer", "IT STAYS WITH THE LAYER",
                              "THE ORIGINAL IS NEVER CHANGED")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Develop RAW, in Doctored."},
    "youtube": {
        "title": "Developing camera RAW files in Doctored",
        "description": "What a camera RAW file holds that a JPEG has thrown away, and how "
                       "Doctored develops one: the Develop RAW card shows the photo beside its "
                       "settings, and white balance, exposure and shadows decide how the "
                       "sensor's data becomes pixels. Each change develops the whole file, so "
                       "the preview is exactly what Apply keeps. The camera file stays inside "
                       "its layer with its settings, so Layer > Redevelop RAW opens the card "
                       "again at any time.\n\nPhoto: an iPhone RAW (DNG).",
        "tags": ["Doctored", "photo editing", "camera RAW", "DNG", "white balance",
                 "RAW develop", "macOS"],
    },
}
