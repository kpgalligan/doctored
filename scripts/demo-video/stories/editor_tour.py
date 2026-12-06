"""A tour of the editor window, for someone opening Doctored for the first time: a feature
video (issue #90).

The explainer draws the window's five parts and the rail's grouped slots (graphics/dr-tour.js);
the app beats then visit each part in Doctored through the demo driver. The take opens the
photo over MCP, so the welcome window (WelcomeWindowController, which closes as soon as a
document opens) is never on screen, and File > Open's panel cannot be driven: the first line
says how a photo is opened while the canvas shows it.

What the beats lean on, all checked in a background instance of the Release app (2026-12-06):
- The rail (ToolRailView): a click on a slot picks the tool standing there, and the slot's
  corner triangle marks a group (EditorTool.railGroups). `{"tool"}` resolves only while that
  tool is its slot's current member, so a fresh launch resolves select, brush and gradient.
- The options bar (ToolOptionsBar) shows the picked tool's clusters, each control identified
  by its descriptor id: the Brush's paint.size and paint.opacity, the Gradient's
  gradient.preview (the strip) and gradient.type (the five shapes).
- A bare key shared by several tools cycles them in rail order (EditorTool.tool(forKey:)):
  W from the Gradient gives the Magic Wand, then Quick Selection, then Object Selection, and
  the selection slot redraws as each. M then gives Rectangle Select again.
- The status bar (EditorViewController.updateStatus) reads "2048 × 1367 px · 72 ppi",
  "RGB · 8-bit · sRGB IEC61966-2.1", "Selection: none" until a drag makes one, and the tool
  with its key on the right. The Rectangle Select drag below selects 292 × 566 px.
- The right panel's tabs (PanelTabsView: Layers, Channels, Assistant, Info, Navigator, Paths).
  The Info tab's readout follows the pointer over the canvas (cursorMoved); the Navigator's
  slider is log2 of the zoom, so 0 is 100 %, and Fit returns to the fitted zoom.
- File > New... (NewDocumentSheetController) is a modal card, 460 x 616 pt with its frame
  (measured by the driver's hit), which the driver centres over the recorded window
  (DemoDriver.placeModal); it opened in 0.2 s, and Cancel closes it. Create would open a
  window outside the crop.

Three keys came with this story (DV-19): the `{"tab": title}` target for the right panel's
tabs (`PanelTabsView.tabCenter`), the identifiers `status-dims`, `status-selection` and
`status-tool` on the status bar's segments (beside `status-mode`), and a focus on where each
move step's glide came to rest (`"on": "moves"`) rather than on strokes. Take 1 added two
more: `"at"` beside `{"tool"}` (a point of the slot, so the arrow rests by the glyph or the
corner triangle instead of over it) and an explainer overlay's `mark_words` (the builder
lights each part when the voice speaks its words).

The Info beat deselects first (⌘D): with a selection, Info's "Weight by selection" (on by
default) reads a selection-weighted mean, with HSB, Lab and CMYK as dashes and every row a
dash for a pointer outside the selection.

The photo is red-tram.jpg (Gabriel Garcia Marengo on Unsplash, picsum 670), 2048 x 1367: a
red tram comes down a shopping street, its body at about x 850-1110, y 430-980. It is opaque,
so the take keeps the fitted view, and the Navigator's 100 % never shows a checkerboard (#92).
"""

SIZE = 1000

PARTS_SAY = ("The window has five parts: the tool rail, the options bar, the canvas, the "
             "panels, and the status bar.")
TOOLS_SAY = ("Related tools share a slot on the rail, marked with a small triangle. Pick a "
             "tool, and the options bar shows its settings.")


def card(stage, title, footer, words):
    """A dr-tour overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts (take 1's two-line caption covered a centred card's footer). Its
    box is size + 52 wide and 0.62 size + 111 tall. Each part lights as the narration speaks
    its words (`mark_words`, from the voice's timestamps)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-tour", "props": props, "mark_words": words}


def key(letter, text):
    """A bare tool key, with the chip that names it (a bare key has no keycap, DV-17)."""
    return {"action": "key", "keys": letter.lower(), "settle": 0.3,
            "chip": {"text": f"{letter}  ·  {text}"}}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (red-tram.jpg is 2048 x 1367)."""
    def at(x, y):
        return [round(x * width / 2048), round(y * height / 1367)]

    return [
        {
            "name": "The canvas",
            "say": "Open a photo with File, Open, and it appears on the canvas.",
            "steps": [
                {"action": "wait", "seconds": 0.6},
                {"cue": "on the canvas", "lead": 0.5},
                {"action": "move", "target": {"canvas": at(985, 760)}, "glide": 1.3,
                 "settle": 0.4},
            ],
            "tail": 0.9,
        },
        {
            "name": "The tool rail",
            "zoom": False,
            "say": "The tool rail runs down the left.",
            "steps": [
                {"cue": "tool rail", "lead": 0.3},
                {"action": "move", "target": {"tool": "select"}, "glide": 1.0, "settle": 0.1},
                {"action": "move", "target": {"tool": "zoom"}, "glide": 1.3, "settle": 0.3},
            ],
        },
        {
            "name": "Grouped slots",
            "zoom": False,
            # The triangle is 5 pt: zoom on the rail's top, the pointer's tip resting on the
            # Brush slot's corner so the arrow leaves the triangle in sight (take 1 hid it).
            "focus": {"scale": 2.4, "beats": 1, "on": "moves"},
            "say": "A small triangle marks a slot with more tools inside.",
            "steps": [
                {"cue": "small triangle", "lead": 0.4},
                {"action": "move", "target": {"tool": "brush", "at": [1, 1]}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "tail": 1.0,
        },
        {
            "name": "Pick a tool",
            "zoom": False,  # the pointer crosses from the rail to the options bar and back
            "say": "Click a slot to pick its tool, and the options bar shows its settings. Pick "
                   "the Gradient, and the bar changes to match.",
            "steps": [
                {"cue": "Click a slot", "lead": 0.2},
                {"action": "click", "target": {"tool": "brush"}, "settle": 0.3},
                {"cue": "options bar", "lead": 0.3},
                {"action": "move", "target": {"id": "paint.size"}, "glide": 0.9, "settle": 0.2},
                {"action": "move", "target": {"id": "paint.opacity"}, "glide": 0.7,
                 "settle": 0.3},
                {"cue": "Pick the Gradient", "lead": 0.1},
                {"action": "click", "target": {"tool": "gradient"}, "glide": 0.9, "settle": 0.3},
                {"cue": "changes to match", "lead": 0.3},
                {"action": "move", "target": {"id": "gradient.preview"}, "glide": 0.9,
                 "settle": 0.2},
                {"action": "move", "target": {"id": "gradient.type"}, "glide": 0.6,
                 "settle": 0.6},
            ],
            "tail": 1.2,
        },
        {
            "name": "Keys step through a slot",
            "zoom": False,
            "say": "Each tool has a key. W picks the Magic Wand, and W again steps through the "
                   "selection tools in its slot.",
            "steps": [
                {"cue": "W picks", "lead": 0.2},
                key("W", "Magic Wand"),
                # Resting on the slot's right edge, so the glyph that changes stays in sight.
                {"action": "move", "target": {"tool": "wand", "at": [1, 0.5]}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "W again", "lead": 0.2},
                key("W", "Quick Selection"),
                {"action": "wait", "seconds": 1.9},
                key("W", "Object Selection"),
                {"action": "wait", "seconds": 1.5},
            ],
            "tail": 0.8,
        },
        {
            "name": "A selection",
            "zoom": False,  # keep the whole tram and its marching ants in the picture
            "say": "Press M for the Rectangle Select, and drag across the tram.",
            "steps": [
                {"cue": "Press M", "lead": 0.2},
                key("M", "Rectangle Select"),
                {"cue": "drag across", "lead": 0.3},
                {"action": "drag", "from": {"canvas": at(835, 425)}, "to": {"canvas": at(1125, 990)},
                 "seconds": 1.3, "glide": 0.9, "settle": 0.8},
            ],
            "tail": 1.2,
        },
        {
            "name": "The status bar",
            "zoom": False,  # the focus below holds the status bar's left half instead
            # The status bar's 10 pt type is small at 1080p: zoom on where the pointer rests.
            "focus": {"scale": 1.8, "beats": 1, "on": "moves"},
            "say": "The status bar shows the photo's size, its colour mode and depth, and the "
                   "selection.",
            "steps": [
                # Each glide ends at its segment's right end, just past the text (a segment is
                # as wide as its label): resting on the middle, the arrow hid take 2's "291".
                {"cue": "status bar", "lead": 0.2},
                {"action": "move", "target": {"id": "status-dims", "at": [1, 0.5]}, "glide": 1.1,
                 "settle": 0.2},
                {"cue": "colour mode", "lead": 0.3},
                {"action": "move", "target": {"id": "status-mode", "at": [1, 0.5]}, "glide": 0.7,
                 "settle": 0.2},
                {"cue": "the selection", "lead": 0.3},
                {"action": "move", "target": {"id": "status-selection", "at": [1, 0.5]},
                 "glide": 0.7, "settle": 0.6},
            ],
            "tail": 1.3,
        },
        {
            "name": "Layers and Info",
            "zoom": False,  # the panel and the canvas both matter here
            "say": "On the right are the panels. Layers lists the layers, and Info shows the "
                   "colour under the pointer.",
            "steps": [
                # Deselect first. While there is a selection, Info's "Weight by selection" (on
                # by default) reads a selection-weighted mean: RGB as "r, g, b, a / 255", HSB,
                # Lab and CMYK as dashes, and every row a dash outside the selection (take 1's
                # yellow banner, take 2's HSB). Without one it reads the pixel in full.
                {"action": "key", "keys": "cmd+d", "settle": 0.4,
                 "chip": {"text": "⌘D  ·  Deselect"}},
                {"cue": "Layers lists", "lead": 0.3},
                {"action": "move", "target": {"eye": "Background"}, "glide": 1.1, "settle": 0.1},
                {"cue": "and Info", "lead": 0.2},
                {"action": "click", "target": {"tab": "Info"}, "glide": 0.6, "settle": 0.3},
                {"cue": "the colour under", "lead": 0.3},
                # The tram's red front, then the yellow banner on the right, above its letters
                # (take 3 rested on the S and read a khaki 117, 110, 81).
                {"action": "move", "target": {"canvas": at(985, 880)}, "glide": 1.0,
                 "settle": 0.9},
                {"action": "move", "target": {"canvas": at(1555, 168)}, "glide": 1.1,
                 "settle": 1.0},
            ],
            "tail": 0.8,
        },
        {
            "name": "The Navigator",
            "zoom": False,
            # Over the canvas only: take 1's caption covered the Navigator's slider and Fit.
            "caption": {"x": -229, "width": 1380},
            "say": "In the Navigator, drag the slider to zoom in, and Fit shows the whole photo "
                   "again.",
            "steps": [
                {"cue": "the Navigator", "lead": 0.2},
                {"action": "click", "target": {"tab": "Navigator"}, "glide": 0.9, "settle": 0.3},
                {"cue": "drag the slider", "lead": 0.3},
                # log2 of the zoom: 0 is 100 %, from the fitted zoom near 0.45 (-1.15).
                {"action": "slide", "target": {"id": "navigator.zoom.slider"}, "value": 0,
                 "seconds": 1.1, "settle": 1.8},
                {"cue": "Fit", "lead": 0.2},
                {"action": "click", "target": {"id": "navigator.zoom.fit"}, "glide": 0.6,
                 "settle": 1.2},
            ],
            "tail": 1.2,
        },
        {
            "name": "A new document",
            "zoom": False,  # the card fills the middle of the window
            # Beside the card: take 1's two-line caption covered its Cancel and Create.
            "caption": {"x": 652, "y": 150, "width": 540},
            "say": "To start from scratch, File, New opens the New Document card: size, "
                   "resolution, colour mode and depth.",
            "steps": [
                {"cue": "File, New", "lead": 0.2},
                {"action": "menu", "path": ["File", "New…"], "settle": 0.3},
                {"action": "wait", "until": {"button": "Create"}, "timeout": 10, "expect": 0.5,
                 "settle": 0.2},
                {"cue": "colour mode", "lead": 0.3},
                {"action": "move", "target": {"id": "new-document-color-mode"}, "glide": 0.9,
                 "settle": 2.0},
                {"action": "click", "target": {"button": "Cancel"}, "glide": 0.8, "settle": 0.8},
            ],
            "tail": 1.4,
        },
    ]


STORY = {
    "slug": "editor-tour",
    "format": "long",
    "pages": ["welcome-window", "new-document-card", "editor-window", "tool-rail", "options-bar"],
    "photo": "red-tram.jpg",
    "captions": True,
    "title": {
        "kicker": "GETTING STARTED",
        "title": "A Tour of the Editor",
        "subtitle": "The window's five parts, and how they work together.",
    },
    "intro": "New to Doctored? Here is a quick tour of the editor window.",
    "explain": [
        {
            "name": "Five parts",
            "say": PARTS_SAY,
            "overlays": [card("parts", "THE EDITOR WINDOW",
                              "TOOLS  ·  OPTIONS  ·  CANVAS  ·  PANELS  ·  STATUS",
                              ["tool rail", "options bar", "canvas", "panels", "status bar"])],
            "tail": 1.4,  # the five labels hold together for a moment
        },
        {
            "name": "Tools and their options",
            "say": TOOLS_SAY,
            "overlays": [card("tools", "TOOLS AND THEIR OPTIONS",
                              "ONE SLOT, RELATED TOOLS  ·  THE BAR FOLLOWS THE TOOL",
                              ["Related tools", "Pick a", "options bar"])],
            "tail": 1.6,  # the Gradient's face of the bar comes last: hold it
        },
    ],
    "beats": beats,
    "outro": {"say": "That's the editor window, in Doctored."},
    "youtube": {
        "title": "A tour of the Doctored editor window",
        "description": "A first look at Doctored's editor window and its five parts: the tool "
                       "rail, where related tools share a slot and each tool has a key; the "
                       "options bar, which shows the settings of the tool you pick; the canvas; "
                       "the status bar, with the photo's size, colour mode and selection; and "
                       "the panels, with Layers, Info and the Navigator in tabs. File > New "
                       "opens the New Document card.\n\nPhoto: Gabriel Garcia Marengo on "
                       "Unsplash.",
        "tags": ["Doctored", "photo editing", "getting started", "editor tour", "tool rail",
                 "options bar", "macOS"],
    },
}
