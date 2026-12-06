"""Sky Replacement, from a flat white sky to a blue one with clouds, on its own group of layers
(issue #90).

The explainer draws the three ideas (graphics/dr-sky.js); the app beats then do them in
Doctored through the demo driver. Edit > Sky Replacement... (`showSkyReplacement`) runs the sky
model once (`SkyReplacementRun.mask`, Select > Sky's own run) and presents
SkyReplacementSheetController; on misty-hills.jpg the model and the sheet together take about
0.5 s on a warm Release app (2026-12-06), and the first run in a launch loads the model (1.3 s
cold over MCP), when the model's progress panel (titled "Sky Replacement" since take 2; it
said "Select Sky" before) may show for a moment. So the run waits for the preview
(`sky-replacement-preview`) rather than guessing. The Sky pop-up (`sky-replacement-sky`) lists
the library by category, its items indented with three spaces in their titles, so `choose`
names the item with them. Dragging the preview moves the sky (`SkyPreviewView.onDrag`, canvas
fractions of the drawn image: the 1400 x 990 proxy is drawn 368 x 260 pt in the 420 x 260 pt
preview, so 110 pt right is +0.30 and 39 pt up is -0.15). The sky is anchored at the canvas top
(sky_harmonize.rs, Placement), so the drag goes up and sideways only: a downward move uncovers
the canvas top, which fills with the sky's top row smeared down (reported). Lighting Adjustment
is the opacity of the group's Multiply curve at the new sky's mean colour; 50 -> 85 darkens and
blues the valley. OK runs `SkyReplacementRun.apply` (about 0.15 s here) and writes the Sky
Replacement Group above the photo: Sky (masked), Foreground Lighting, Foreground Color and,
with Decontaminate Edge on (the dialog's default), Foreground Edge. The run waits for the
group's row in the Layers panel, then points at its rows and hides and shows the group. The
group is the active layer once OK lands (take 1 still highlighted Background; fixed for take 2).

The sheet is 520 x 758 pt and macOS centres it in the window, so at the default 1280 x 720 pt
of content its title and buttons fall outside the recording (reported as too tall). The take
records 1440 x 810 pt (`content`), and the sheet's beats move their captions beside it
(`caption`), since its Cancel and OK sit where the captions do. The models store holds the sky model and the sky library
(`models`). The photo is opaque throughout, so the fit zoom shows no checkerboard (#92).
"""

SKY = "Kloofendal 48d Partly Cloudy"
# The pop-up's library items are indented with three spaces in their titles
# (`SkyReplacementSheetController.rebuildPopup`); `choose` matches the title exactly.
SKY_ITEM = "   " + SKY
GROUP = "Sky Replacement Group"
SIZE = 760
# The sheet runs down to 1022 of the 1080 lines, and its Cancel and OK sit under the
# captions' bar (911-990), so the sheet's beats put their captions beside it, over the
# dimmed canvas: a 500 px wide box centred at x 310, left of the sheet's edge at 615 (take 1,
# 2026-12-06; build.place_captions).
SHEET_CAPTION = {"x": -650, "y": 350, "width": 500}


def card(stage, title, footer=""):
    """A dr-sky overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    return {"name": "dr-sky", "props": props}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (misty-hills.jpg is 1400 x 990)."""
    # Open sky at the top left, above the far hills.
    sky = [round(width * 0.36), round(height * 0.2)]
    return [
        {
            "name": "A flat sky",
            "say": "Here is a green valley, under a flat, white sky.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"action": "move", "target": {"canvas": sky}, "glide": 1.4, "settle": 0.4},
            ],
        },
        {
            "name": "Open the dialog",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SHEET_CAPTION,
            "say": "Choose Edit, Sky Replacement. The preview shows the photo under the first "
                   "sky in the library.",
            "steps": [
                {"cue": "Sky Replacement", "lead": 0.3},
                {"action": "menu", "path": ["Edit", "Sky Replacement…"], "settle": 0.2},
                # The model and the sheet: about 0.5 s measured (2026-12-06).
                {"action": "wait", "until": {"id": "sky-replacement-preview"}, "timeout": 30,
                 "expect": 1, "settle": 0.6},
                {"cue": "The preview", "lead": 0.2},
                {"action": "move", "target": {"id": "sky-replacement-preview"}, "glide": 0.9,
                 "settle": 0.4},
            ],
            "tail": 1.0,
        },
        {
            "name": "Pick a sky",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SHEET_CAPTION,
            "say": "Pick another from the Sky menu: a deep blue sky, with big white clouds.",
            "chip": ("SKY LIBRARY", "24 skies in 4 groups"),
            "steps": [
                {"cue": "Pick another", "lead": 0.3},
                {"action": "choose", "target": {"id": "sky-replacement-sky"}, "item": SKY_ITEM,
                 "settle": 0.6},
                {"action": "move", "target": {"id": "sky-replacement-preview"}, "glide": 0.8,
                 "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Move it",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SHEET_CAPTION,
            "say": "Drag the preview to move the sky, until a cloud sits beside the far peak.",
            "steps": [
                {"cue": "Drag the preview", "lead": 0.3},
                # Up and to the right only: the sky is anchored at the canvas top, and a
                # downward move smears its top row over the uncovered band (2026-12-06).
                {"action": "drag", "from": {"id": "sky-replacement-preview"}, "by": [110, -39],
                 "seconds": 1.6, "settle": 0.4},
            ],
            "tail": 1.6,
        },
        {
            "name": "Match the light",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SHEET_CAPTION,
            "say": "Lighting Adjustment lays the new sky's colour over the land. Raise it, and "
                   "the valley takes on the deeper blue.",
            "steps": [
                {"action": "move", "target": {"slider": "Lighting Adjustment:"}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Raise it", "lead": 0.3},
                {"action": "slide", "target": {"slider": "Lighting Adjustment:"}, "value": 85,
                 "seconds": 1.4, "settle": 0.4},
            ],
            "tail": 1.8,
        },
        {
            "name": "Apply",
            "zoom": False,  # the click is in the sheet
            "caption": SHEET_CAPTION,  # OK sits where the captions do
            "say": "Click OK. The whole replacement is one undo step.",
            "steps": [
                {"cue": "Click OK", "lead": 0.3},
                {"action": "click", "target": {"button": "OK"}, "settle": 0.1},
                # The full-size apply: about 0.15 s measured (2026-12-06).
                {"action": "wait", "until": {"eye": GROUP}, "timeout": 60, "expect": 1,
                 "settle": 0.6},
            ],
            "tail": 1.6,
        },
        {
            "name": "An editable group",
            "say": "It lands in a group: the masked sky, and Curves layers for the land. The "
                   "photo underneath is untouched.",
            "steps": [
                {"action": "move", "target": {"eye": GROUP}, "glide": 1.0, "settle": 0.2},
                {"cue": "the masked sky", "lead": 0.2},
                {"action": "move", "target": {"eye": "Sky"}, "glide": 0.6, "settle": 0.2},
                {"cue": "Curves layers", "lead": 0.2},
                {"action": "move", "target": {"eye": "Foreground Lighting"}, "glide": 0.6,
                 "settle": 0.4},
                {"action": "move", "target": {"eye": "Foreground Color"}, "glide": 0.5,
                 "settle": 0.2},
                {"cue": "The photo underneath", "lead": 0.2},
                {"action": "move", "target": {"eye": "Background"}, "glide": 0.8, "settle": 0.4},
            ],
            "tail": 1.0,
        },
        {
            "name": "Before and after",
            # The whole photo changes: take 1's zoom on the eye kept only the plain top right.
            "zoom": False,
            "say": "Hide the group, and the white sky is back. Show it, and the new sky "
                   "returns.",
            "steps": [
                {"action": "move", "target": {"eye": GROUP}, "glide": 0.8},
                {"cue": "Hide the group", "lead": 0.3},
                {"action": "click", "target": {"eye": GROUP}, "settle": 0},
                {"cue": "Show it", "lead": 0.3},
                {"action": "click", "target": {"eye": GROUP}, "settle": 0.8},
            ],
            "tail": 1.4,
        },
    ]


STORY = {
    "slug": "sky-replacement",
    "format": "long",
    "pages": ["sky-replacement"],
    "photo": "misty-hills.jpg",
    "models": True,            # the sky model and the sky library, from the read-only store
    "content": [1440, 810],    # the Sky Replacement sheet is 520 x 758 pt, centred in the window
    "captions": True,
    "title": {
        "kicker": "SKY",
        "title": "Sky Replacement",
        "subtitle": "Swap a dull sky for a new one, and match the land to its light.",
    },
    "intro": "Sky Replacement swaps a dull sky for a new one, and matches the land to its "
             "light. Here is how it works.",
    "explain": [
        {
            "name": "Find the sky",
            "say": "As the dialog opens, a sky model finds the sky. It runs on your Mac, and "
                   "downloads once, with the sky library, from Settings, Models.",
            "overlays": [card("find", "FIND THE SKY", "A SKY MODEL, ON YOUR MAC")],
        },
        {
            "name": "Place a new sky",
            "say": "Pick a sky from the library, or add one of your own photos. Drag it into "
                   "place, and match the land to its light.",
            "overlays": [card("place", "PICK  ·  MOVE  ·  MATCH", "THE LIBRARY, OR A PHOTO OF YOUR OWN")],
        },
        {
            "name": "An editable group",
            "say": "OK writes a group of layers: the masked sky, and Curves layers that light "
                   "and colour the land. The photo itself never changes.",
            "overlays": [card("group", "A GROUP OF ITS OWN", "THE PHOTO IS NEVER CHANGED")],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Sky Replacement, in Doctored."},
    "youtube": {
        "title": "Sky Replacement in Doctored",
        "description": "Edit > Sky Replacement finds the sky with a model that runs on your "
                       "Mac, and swaps in a sky from the built-in library or a photo of your "
                       "own. Drag the preview to move it, and Lighting Adjustment and Color "
                       "Adjustment match the land to the new light. OK writes an editable "
                       "group: the masked sky and Curves layers for the land, above the "
                       "untouched photo, as one undo step.\n\n"
                       "Photo: Andrew Ridley on Unsplash. Sky: Kloofendal 48d Partly Cloudy, "
                       "Poly Haven (CC0).",
        "tags": ["Doctored", "photo editing", "sky replacement", "replace sky", "landscape",
                 "layers", "macOS"],
    },
}
