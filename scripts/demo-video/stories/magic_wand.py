"""Selecting by colour: the Magic Wand on one tile, a Shift-click, Contiguous off and a higher
Tolerance, then Select > Color Range and its coverage preview, and a Hue/Saturation layer that
takes the selection as its mask (issue #90).

The explainer draws the three ideas on a drawn tile floor (graphics/dr-wand.js); the app beats
then do them in Doctored through the demo driver.

The Magic Wand: Tools > Magic Wand Tool (`selectWandTool`). A canvas click runs
`EditorViewController.wandClicked` with the options bar's values (Sample Size, Tolerance
`select.tolerance`, Contiguous `select.contiguous`, Sample), combined as
`SelectionCombineMode.from` reads the event: Shift adds, Option subtracts, both intersect. The
canvas dims what is not selected (`ImageCanvasView.drawSelection`) and runs ants round it; a
very fragmented selection keeps its exact coverage and dimming but draws an outline traced on a
box-reduced copy of it, or its bounds when no reduction traces anything
(`CanvasSelection.contourTrace`). Tolerance is typed into the field (click, cmd-A,
the digits, Return, which commits in the options bar and hands the keys back to the canvas,
DV-17), so a retake in the same launch, whose tool options persist, starts from 32 again, and
Contiguous is clicked with `state`. The options bar's beat moves to each control before
clicking it, so its focus (`"on": "moves"`) has points to centre on.

Color Range: Select > Color Range... (`showColorRange`) presents ColorRangeSheetController, 556
x 686 pt when the take was recorded (the docs capture, public-docs color-range.sheet); it now
hides the rows a range does not use and is about 540 pt tall with Sampled Colors (the
`color range layout` case of scripts/jobs-probe), centred in the 720 pt window. A
click on its Captured image (SelectionPreviewView, 250 x 188 pt, the photo fitted inside it)
samples one colour, and the coverage preview beside it renders white for selected and grey for
partly selected (Tolerance ΔE 20 and Softness 10, the dialog's defaults). The `{"canvas"}`
target does not reach the two previews, so the story names them by their ids,
`colorRange.source` and `colorRange.coverage` (DV-20), with `at` fractions. Its fields
send their action only on Return, which presses Apply, so the story leaves Tolerance ΔE at 20
(reported). Apply replaces the wand's selection (Combine: Replace) and computes it on the main
thread, about a second here.

The Hue/Saturation layer: Layer > New Adjustment Layer > Hue/Saturation... passes the canvas
selection to the sheet (`newAdjustmentLayer`, `.create(selection:)`), so its preview and the new
layer's mask come from it (`addingAdjustmentLayer`, mask from selection). Hue +180 turns the
clay blue.

The photo is terracotta-cafe.jpg (Bino Storyteller on Unsplash, picsum 882), 4896 x 3264: a
stool with a camera, a phone and a cup of tea on terracotta tiles with grey grout, a woman on a
bench at the right. Checked over MCP in a background instance of the Release app (2026-12-06):
- Wand, Tolerance 32, Contiguous, at (996, 1189): exactly that tile (924 x 887 px), 0.20 s.
  Shift-click at (996, 2133) adds the tile below, 0.32 s. Tolerance 60 at the same point leaks
  across the grout into four tiles, so the contiguous beats stay at 32.
- Contiguous off at (1975, 944): Tolerance 32 takes most tiles with speckled gaps where the
  clay is darker (0.28 s); 60 takes the whole floor, clean, and a little of the hand (0.36 s).
- Color Range on the tile's colour (192, 112, 79), Tolerance ΔE 20, Softness 10: the floor
  white, the grout, stool and bench black, and the tea and much of the hand and arm white
  (0.9 s for the MCP mirror). ΔE 30 takes in the grout too; 40 almost everything.
- Hue/Saturation +180 over that selection: the tiles turn blue, and so do the tea and the back
  of the hand (the last line says so); each new layer took 0.5-0.7 s.

Takes (2026-12-06, the Release app): take 1 hid and showed the layer inside one line, so the old
floor held 1.3 s, and chose the Hue/Saturation menu on its line's last words. Take 2 splits that
beat in two and chooses the menu on the first words; it is the cut, 107.4 s at -14.0 LUFS, peaks
-1.9 dBTP, no limiting. Apply in Color Range puts up a "Rendering…" panel for about 0.75 s, and
the first sample's coverage takes about a second to appear.
"""

SIZE = 760
# The Color Range sheet was 686 pt tall in the 720 pt window when the take was recorded (about
# 540 pt with Sampled Colors now), so its last rows and Apply sat where the captions do: its
# beats put them right of the sheet (x 1377-1920 of the frame), over the Layers panel.
SHEET_CAPTION = {"x": 690, "y": 300, "width": 440}
# The sheet's previews: 250 x 188 pt each, the photo fitted inside (SelectionPreviewView).
PREVIEW = (250, 188)


def card(stage, title, footer, words):
    """A dr-wand overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall; its events
    land on the narration's words (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-wand", "props": props, "mark_words": words}


def tolerance(value):
    """Glide to the options bar's Tolerance field, click it, select its text, type the value
    and commit with Return (in the options bar, never in a sheet: DV-15)."""
    return [
        {"action": "move", "target": {"id": "select.tolerance"}, "glide": 0.8, "settle": 0.1},
        {"action": "click", "target": {"id": "select.tolerance"}, "glide": 0, "settle": 0.2},
        {"action": "key", "keys": "cmd+a", "settle": 0.2},
        {"action": "type", "text": str(value), "rate": 6, "settle": 0.2},
        {"action": "key", "keys": "return", "settle": 0.4},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (terracotta-cafe.jpg is 4896 x 3264);
    the points are designed in that photo's pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 4896), round(y * height / 3264)]

    def preview(x, y):
        """A point of the photo inside a Color Range preview, as fractions of the view."""
        scale = min(PREVIEW[0] / width, PREVIEW[1] / height)
        px, py = x * width / 4896, y * height / 3264
        return [round(((PREVIEW[0] - width * scale) / 2 + px * scale) / PREVIEW[0], 4),
                round(((PREVIEW[1] - height * scale) / 2 + py * scale) / PREVIEW[1], 4)]

    tile = at(996, 1189)      # the first tile, left of the stool
    below = at(996, 2133)     # the tile under it
    far = at(1975, 944)       # a tile above the stool, for Contiguous off
    return [
        {
            "name": "The Magic Wand",
            "zoom": False,  # the focus below holds the options bar instead
            # The options bar's type is small at 1080p: zoom where the pointer rests on it.
            "focus": {"scale": 1.8, "beats": 1, "on": "moves"},
            "say": "Choose Tools, Magic Wand Tool. Set Tolerance to 32, with Contiguous on.",
            "steps": [
                {"cue": "Magic Wand Tool", "lead": 0.3},
                {"action": "menu", "path": ["Tools", "Magic Wand Tool"], "settle": 0.2},
                {"cue": "Set Tolerance", "lead": 0.3},
                *tolerance(32),
                # A retake in the same launch keeps the last attempt's options: on, either way.
                # The box sits beside the field, inside the focus centred there.
                {"cue": "with Contiguous", "lead": 0.2},
                {"action": "click", "target": {"id": "select.contiguous"}, "state": True,
                 "glide": 0.5, "settle": 0.6},
            ],
        },
        {
            "name": "One click",
            "zoom": False,  # keep the floor around the tile in the picture
            "say": "Click a tile. The selection stops at the grout.",
            "steps": [
                {"cue": "Click a tile", "lead": 0.2},
                {"action": "click", "target": {"canvas": tile}, "glide": 1.0, "settle": 0.4},
            ],
            "tail": 1.2,
        },
        {
            "name": "Shift adds",
            "zoom": False,
            "say": "Shift-click the tile below to add it.",
            "chip": ("SHIFT-CLICK", "Add to the selection"),
            "steps": [
                {"cue": "Shift-click", "lead": 0.2},
                {"action": "click", "target": {"canvas": below}, "modifiers": ["shift"],
                 "glide": 0.8, "settle": 0.4},
            ],
            "tail": 1.6,
        },
        {
            "name": "Contiguous off",
            "zoom": False,  # the whole floor changes
            "say": "Turn off Contiguous, and click: tiles all over the floor, with gaps.",
            "steps": [
                {"cue": "Turn off Contiguous", "lead": 0.3},
                {"action": "click", "target": {"id": "select.contiguous"}, "state": False,
                 "glide": 0.9, "settle": 0.2},
                {"cue": "and click", "lead": 0.2},
                {"action": "click", "target": {"canvas": far}, "glide": 0.9, "settle": 0.3},
                # The darker clay at the lower left, where the gaps are.
                {"cue": "with gaps", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(700, 2900)}, "glide": 0.9,
                 "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "More tolerance",
            "zoom": False,
            "say": "Raise Tolerance to 60, and click again: the whole floor.",
            "steps": [
                {"cue": "Raise Tolerance", "lead": 0.2},
                *tolerance(60),
                {"cue": "click again", "lead": 0.2},
                {"action": "click", "target": {"canvas": far}, "glide": 0.9, "settle": 0.4},
            ],
            "tail": 1.8,
        },
        {
            "name": "Color Range",
            "zoom": False,  # in the sheet: keep the photo in the picture
            "caption": SHEET_CAPTION,
            "say": "Now choose Select, Color Range, and click a tile in the captured image.",
            "steps": [
                {"cue": "Color Range", "lead": 0.3},
                {"action": "menu", "path": ["Select", "Color Range…"], "settle": 0.2},
                {"action": "wait", "until": {"id": "colorRange.source"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.3},
                {"cue": "click a tile", "lead": 0.3},
                {"action": "click",
                 "target": {"id": "colorRange.source", "at": preview(996, 1189)},
                 "glide": 0.9, "settle": 0.3},
            ],
            # The sample's preview renders in about a second at 16 megapixels.
            "tail": 1.2,
        },
        {
            "name": "The coverage",
            "zoom": False,
            "caption": SHEET_CAPTION,  # Apply sits where the captions do
            "say": "White is selected, grey partly, and the grout and the stool stay out. "
                   "Click Apply.",
            "steps": [
                {"cue": "White is selected", "lead": 0.3},
                {"action": "move",
                 "target": {"id": "colorRange.coverage", "at": preview(700, 900)},
                 "glide": 0.9, "settle": 0.2},
                {"cue": "the grout", "lead": 0.3},
                {"action": "move",
                 "target": {"id": "colorRange.coverage", "at": preview(3100, 1300)},
                 "glide": 0.7, "settle": 0.2},
                {"cue": "Click Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.8, "settle": 0.3},
                # Apply computes the selection on the main thread: about a second here.
                {"action": "move", "target": {"canvas": at(1500, 2400)}, "glide": 1.0,
                 "settle": 0.6},
            ],
            "tail": 1.6,
        },
        {
            "name": "Use the selection",
            "zoom": False,  # the sheet opens over the window
            "say": "Then Layer, New Adjustment Layer, Hue/Saturation: the selection becomes its "
                   "mask.",
            "steps": [
                # On the first words, so the chip's crumbs build as the line names them and
                # the sheet is up for the rest of the line (take 1 chose it on its last words,
                # after 3.8 s of a still canvas, and the mid still caught the chip half built).
                {"cue": "Then Layer", "lead": 0.2},
                {"action": "menu", "path": ["Layer", "New Adjustment Layer", "Hue/Saturation…"],
                 "settle": 0.3},
                {"action": "wait", "until": {"slider": "Hue:"}, "timeout": 10, "expect": 1,
                 "settle": 0.4},
            ],
            "tail": 0.4,
        },
        {
            "name": "Turn the hue",
            "zoom": False,
            "say": "Drag Hue to the right, and the tiles turn blue.",
            "steps": [
                {"cue": "Drag Hue", "lead": 0.4},
                # -180...180 degrees on a 180 pt slider: 90 pt of travel to the right end.
                {"action": "slide", "target": {"slider": "Hue:"}, "value": 180, "seconds": 1.0,
                 "settle": 0.3},
                # Off the knob to the tiles left of the sheet; the preview waits for the knob
                # to rest, then takes about a second here.
                {"action": "move", "target": {"canvas": at(500, 1400)}, "glide": 1.0,
                 "settle": 0.6},
            ],
            "tail": 1.4,
        },
        {
            "name": "Before and after",
            "zoom": False,  # keep the whole floor in the picture
            # Its own beat, so the old floor holds to the end of the line and 2 s past it:
            # take 1 hid and showed the layer in one line, and the old floor held 1.3 s.
            "say": "Apply, and hide the layer to compare.",
            "steps": [
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "settle": 0.3},
                # Deselect, so the canvas no longer dims what the selection left out.
                {"action": "key", "keys": "cmd+d", "settle": 0.2,
                 "chip": {"text": "⌘D  ·  Deselect"}},
                {"action": "move", "target": {"eye": "Hue/Saturation"}, "glide": 0.7},
                {"cue": "hide the layer", "lead": 0.3},
                {"action": "click", "target": {"eye": "Hue/Saturation"}, "settle": 0},
            ],
            "tail": 2.0,
        },
        {
            "name": "Show it again",
            "zoom": False,
            "say": "Show it again. The tea and the hand share the colour, so they changed too.",
            "steps": [
                {"cue": "Show it again", "lead": 0.2},
                {"action": "click", "target": {"eye": "Hue/Saturation"}, "settle": 0.2},
                # The tip at the tea's lower right, so the arrow covers the saucer, not the
                # blue tea; then the back of the hand that holds the cup.
                {"cue": "The tea", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(3010, 1690)}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "the hand", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(3150, 1120)}, "glide": 0.6,
                 "settle": 0.6},
            ],
            "tail": 1.0,
        },
    ]


STORY = {
    "slug": "magic-wand",
    "format": "long",
    "pages": ["magic-wand", "color-range"],  # the public-docs/screens pages it belongs on
    "photo": "terracotta-cafe.jpg",
    "captions": True,
    "title": {
        "kicker": "SELECTIONS",
        "title": "Magic Wand and Color Range",
        "subtitle": "Select by colour: one tile, every tile, or a soft range.",
    },
    "intro": "The Magic Wand and Color Range select by colour. Here's how.",
    "explain": [
        {
            "name": "One click, one area",
            "say": "Click a tile, and the wand selects the colour around it, until the grout "
                   "stops it. Shift-click adds another.",
            "overlays": [card("wand", "MAGIC WAND", "TOLERANCE  ·  CONTIGUOUS  ·  SHIFT ADDS",
                              ["Click a tile", "the grout", "Shift-click"])],
        },
        {
            "name": "Every match",
            "say": "Turn off Contiguous, and one click selects that colour everywhere. Raise "
                   "Tolerance for the darker tiles.",
            "overlays": [card("everywhere", "CONTIGUOUS OFF", "ONE CLICK, THE WHOLE FLOOR",
                              ["Turn off", "one click", "Raise Tolerance"])],
        },
        {
            "name": "Color Range",
            "say": "Color Range samples colours, and previews the result: white is selected, "
                   "grey partly.",
            "overlays": [card("range", "SELECT  ▸  COLOR RANGE",
                              "SAMPLE A COLOUR  ·  SEE THE COVERAGE",
                              ["samples", "white is selected", "grey"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's selecting by colour, in Doctored."},
    "youtube": {
        "title": "Select by colour: the Magic Wand and Color Range in Doctored",
        "description": "Two ways to select by colour in Doctored. The Magic Wand selects the "
                       "connected area within Tolerance of the colour you click; Shift-click "
                       "adds to it, and with Contiguous off one click takes that colour "
                       "everywhere. Select > Color Range samples a colour and previews the "
                       "coverage, with soft edges. Then a Hue/Saturation adjustment layer takes "
                       "the selection as its mask and turns the floor blue.\n\n"
                       "Photo: Bino Storyteller on Unsplash.",
        "tags": ["Doctored", "photo editing", "magic wand", "color range", "selections",
                 "select by colour", "Hue/Saturation", "macOS"],
    },
}
