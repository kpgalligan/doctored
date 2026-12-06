"""Develop RAW, from the camera's own settings to a development that keeps the floodlights'
highlights, opens the shadows and warms the night, and back again: the fifth feature video
(issue #90).

The explainer draws the three ideas (graphics/dr-raw.js); the app beats then do them in
Doctored through the demo driver. The take opens the photo over MCP, which develops a camera
RAW with the camera's own settings and shows no card; File > Open would show the same Develop
RAW card first, but its open panel cannot be driven and its new window would open outside the
recorded crop. So the card comes from Layer > Redevelop RAW... (EditorViewController.redevelopRaw):
the camera file is kept inside the layer with its recipe, and the card opens on the saved
settings. It is a modal window, not a sheet: the driver searches it first and centres it over
the recorded window (DemoDriver.placeModal), and it is 1050 x 852 pt on the built-in
display, so the take records 1600 x 900 pt of content (`content`). Its controls column scrolls,
with the main sliders below the camera and lens block, so a `scroll` step brings Exposure to
the top first; White balance, Temperature and Shadows sit just below it.

Every change develops the whole 48-megapixel file again before the preview shows it (the
status reads "Native development ready · Apply uses this exact result"), and Apply stays
disabled until then; a `wait {until: {"button": "Apply"}}` follows each change. Measured on
the Release app, 2026-12-06: an MCP preview develop of this file takes 2.4-2.7 s. The develop
needs 4.4 GB of working memory, past the 2 GiB test pin, so the take runs at 8 GiB, the
automatic limit of a 16 GB Mac (`working_limit_gib`).

The photo is the owner's own iPhone RAW (holiday-courtyard.dng, 8064 x 6048): holiday
inflatables and lights in a brick courtyard at night under two floodlights. The camera
developed it bright (as shot 3944 K, tint 3.7, shadows 0.9, highlight recovery already on), so
the floodlit wall and the glowing decorations run close to white. Headless variants, judged at
the card's size (2026-12-06): exposure -0.8 EV leaves no clipped pixel (722 as shot) and gives
the wall and the decorations their detail back; shadows 2.0 opens the garden and the dark
building; 4700-5100 K reads as a warm holiday glow (3400 K as a cold blue night, and take 1's
2568 K as a blue cast). Luminance noise and highlight recovery change nothing visible at the
card's size.
"""

EXPOSURE = -0.8     # EV, from 0
SHADOWS = 2.0       # from the camera's 0.9; the slider's end
# K, from 3944 as shot, aimed past the look wanted: on this 2000-50000 K slider (180 pt) the
# driver's short drag (10 pt toward the value and back) has landed about 720 K below its aim
# both times (2672 -> 3290 K for 4000; 3944 -> 2568 K for 3300, whose 10 pt pass also met the
# slider's left end), so 5600 should land near 4900 K, a warm holiday glow (4700-5100 K read
# well in headless variants).
TEMPERATURE = 5600
SIZE = 1000
# The menu chip's bottom-left corner in 1080-line units: over the card's lens-geometry fields,
# clear of its title and file name, which the default top-left chip covered in the last take.
MENU_CHIP = {"x": 1084, "y": 760}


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
    """The app beats, for a photo of this size in pixels (holiday-courtyard.dng is
    8064 x 6048)."""
    def at(fx, fy):
        return [round(width * fx), round(height * fy)]

    return [
        {
            "name": "A RAW photo",
            "say": "Here is an iPhone RAW: holiday lights in a courtyard at night, opened with "
                   "the camera's own settings as a camera RAW layer.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                # The upper floodlight, then the inflatable it lights.
                {"action": "move", "target": {"canvas": at(0.54, 0.22)}, "glide": 1.4,
                 "settle": 0.4},
                {"cue": "camera RAW layer", "lead": 0.5},
                {"action": "move", "target": {"eye": "Background"}, "glide": 1.2, "settle": 0.4},
            ],
        },
        {
            "name": "Redevelop RAW",
            "zoom": False,  # the card fills the window
            "say": "Choose Layer, Redevelop RAW. The Develop card shows the photo beside its "
                   "settings.",
            "steps": [
                {"cue": "Redevelop RAW", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Redevelop RAW…"], "settle": 0.5,
                 "chip": MENU_CHIP},
                ready(expect=4),
                # Down to the sliders while the line ends, so the next beat starts on them.
                {"action": "scroll", "target": {"slider": "Exposure:"}, "seconds": 1.0,
                 "settle": 0.2},
            ],
        },
        {
            "name": "Highlights and shadows",
            "zoom": False,
            "say": "The floodlights glow almost white. Lower the exposure, and the RAW file gives "
                   "their detail back. Then lift the shadows to open up the garden.",
            "steps": [
                {"cue": "Lower the exposure", "lead": 0.5},
                {"action": "slide", "target": {"slider": "Exposure:"}, "value": EXPOSURE,
                 "seconds": 0.9, "settle": 0.2},
                # Held, so the recovered highlights show before the next slide blanks them.
                ready(expect=3, settle=1.0),
                {"cue": "lift the shadows", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Shadows:"}, "value": SHADOWS,
                 "seconds": 1.1, "settle": 0.2},
                ready(expect=3, settle=0.9),
            ],
            "tail": 0.6,
        },
        {
            "name": "A warmer white balance",
            "zoom": False,
            "say": "White balance is still open, too. Set it to Custom, and warm the "
                   "temperature for a holiday glow.",
            "steps": [
                {"cue": "Set it to Custom", "lead": 0.4},
                {"action": "choose", "target": {"id": "raw-develop-white-balance"},
                 "item": "Custom", "settle": 0.4},
                {"cue": "warm the temperature", "lead": 0.3},
                # The driver passes a short drag's target by 10 pt and comes back to it.
                {"action": "slide", "target": {"slider": "Temperature:"}, "value": TEMPERATURE,
                 "seconds": 0.9, "settle": 0.2},
                ready(expect=3, settle=1.4),
            ],
            "tail": 0.6,
        },
        {
            "name": "Apply",
            "zoom": False,
            "say": "Each change developed the whole file, so Apply keeps exactly what you saw.",
            "steps": [
                {"cue": "Apply keeps", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "settle": 1.2},
                {"action": "move", "target": {"canvas": at(0.45, 0.62)}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "tail": 0.5,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole courtyard in the picture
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
            "say": "The camera file stays inside the layer, so Redevelop RAW opens the card again "
                   "on your settings: lower exposure, open shadows, warmer white balance.",
            # The card stays up to the beat's end (Cancel is the next beat), and the beat is
            # long enough that its middle still (half way) lands after the card has opened,
            # scrolled and developed, about 5 s in; the last take's middle still caught the
            # card's blank preview and its end still the closed card. The scroll starts as
            # soon as the card is up, while it develops.
            "min": 12.0,
            "steps": [
                {"action": "wait", "seconds": 0.3, "settle": 0},
                {"action": "menu", "path": ["Layer", "Redevelop RAW…"], "settle": 0.3,
                 "chip": MENU_CHIP},
                {"action": "wait", "until": {"slider": "Exposure:"}, "timeout": 30,
                 "expect": 2, "settle": 0.3},
                {"action": "scroll", "target": {"slider": "Exposure:"}, "seconds": 1.0,
                 "settle": 0.2},
                ready(expect=3),
                {"action": "move", "target": {"slider": "Shadows:"}, "glide": 0.9,
                 "settle": 0.4},
            ],
            "tail": 0.8,
        },
        {
            "name": "Cancel",
            "zoom": False,
            "say": "Cancel leaves the layer as it is.",
            "steps": [
                {"action": "click", "target": {"button": "Cancel"}, "settle": 1.0},
            ],
            "tail": 0.8,
        },
    ]


STORY = {
    "slug": "develop-raw",
    "format": "long",
    "pages": ["develop", "raw-layer-editor"],  # the public-docs/screens pages it belongs on
    "photo": "holiday-courtyard.dng",
    "captions": True,
    "content": [1600, 900],    # the Develop RAW card is 1050 x 852 pt
    "working_limit_gib": 8,    # a 16 GB Mac's automatic limit; the develop needs 4.4 GB
    "title": {
        "kicker": "RAW",
        "title": "Develop RAW",
        "subtitle": "Develop a camera's RAW file, and develop it again whenever you like.",
    },
    "intro": "A RAW file holds more than a finished photo. Here is what that means, and how "
             "Doctored develops one.",
    "explain": [
        {
            "name": "What a RAW file holds",
            "say": "A RAW file keeps what the sensor recorded: a wider range of light, and no "
                   "white balance decided yet. A JPEG has already thrown that away.",
            "overlays": [card("range", "WHAT A RAW FILE HOLDS",
                              "MORE RANGE TO RECOVER  ·  WHITE BALANCE STILL OPEN")],
        },
        {
            "name": "Developing it",
            "say": "Developing turns that data into pixels, and the same file can be developed "
                   "many ways.",
            "overlays": [card("develop", "DEVELOPING", "ONE FILE, MANY DEVELOPMENTS")],
        },
        {
            "name": "It stays with the layer",
            "say": "In Doctored, the camera file stays inside its layer with its settings, so you "
                   "can develop it again whenever you like.",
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
                       "settings. A lower exposure brings back a night scene's floodlit "
                       "highlights, Shadows opens the dark corners and a custom white balance "
                       "warms the night. Each change develops the whole file, so the preview is "
                       "exactly what Apply keeps. The camera file stays inside its layer with "
                       "its settings, so Layer > Redevelop RAW opens the card again at any "
                       "time.\n\nPhoto: an iPhone RAW (DNG).",
        "tags": ["Doctored", "photo editing", "camera RAW", "DNG", "white balance",
                 "RAW develop", "highlight recovery", "macOS"],
    },
}
