"""The Text tool: a title typed into a misty sky, then opened again and edited (issue #90).

The explainer draws the three ideas (graphics/dr-text.js: type into a box and commit, the layer's
description, the description edited and drawn again); the app beats then do them in Doctored
through the demo driver. The rail's Text slot (`{"tool": "text"}`, Tools > Text Tool, key T)
selects the tool. Its options bar (EditorViewController+ToolOptions.textClusters) holds Font
(`text.font`, an OptionPopupControl of every installed family), Weight (`text.weight`: Light,
Regular, Medium, Semibold, Bold), Italic, Underline, Strikethrough, Size (`text.size`, a field
in px, 4-1000), Tracking, the alignment segments (`text.align`), the Color well (`text.color`:
the foreground colour; a click opens Doctored's Color Picker sheet at every depth), and Leading
and Baseline under More.

A click on the canvas (EditorViewController+Text.textClicked) opens an on-canvas NSTextView at
the click as point text, a box that grows as it is typed and breaks only at Return; a drag
(TextBoxSession, the Text tool's press: a click until it travels 6 screen points and one em of
the Size) draws a paragraph box of the dragged width, previewed while dragging, and a word that
passes that box's right edge wraps to the next line. So the "Drag and type" beat drags a BOX px
box from the corner, and "mist" wraps. Return types a new line, Command-Return commits
(CanvasTextView.keyDown), a click elsewhere on the canvas commits too, and Esc cancels. The
commit is one undo step, Add Text Layer: a new layer above the active one, named after its words
(TextLayer.layerName), whose pixels are rendered from a description kept in the layer (font,
weight, size, colour runs, box). A Text-tool click on a text layer opens it again
(openTextSession) with its settings back in the options bar and the caret at the clicked
character (placeTextSessionCaret); while it is open the canvas draws only the session's outline.
The commit re-renders it from its own anchor as one Edit Text Layer step; an options-bar edit
changes only the fields it touched (textBarBaseline). While a session is open, a typography change
(font, weight, size) restyles every character, but a colour applies only to the selected
characters (ArtworkTextEditing.restyle), kept as a colour run. The text colour IS the
foreground colour (setPaintColor), so the rail's foreground swatch, which opens Doctored's own
Color Picker sheet at every depth, colours a selected word.

The beats are designed on misty-hills.jpg (1400 x 990, Andrew Ridley on Unsplash): a pale grey
sky fills the top third, down to about y 480 on the left, above green ridges. Checked over MCP
in a background instance of a renamed copy of the Release app, 2026-12-06 and again 2026-12-12
(add_text_layer and edit_text_layer with wrap_width, the same description and renderer the tool
commits; save_copy renders): Avenir Next Bold at 130 px with its corner at (90, 70) in a 600 px
box sets "Into the" on one line (x 98-578, caps y 105-200; bounds 575 x 408 from (64, 44)) and
wraps "mist" to the second (x 98-358, y 285-380); at 150 px "Into the" still fits (ink to about
x 650; bounds 660 x 470 from (60, 40)), and a box of 598 or 602 px sets the same two lines, so a
drag that lands a pixel off changes nothing. Black reads on the sky, white does not; an amber
#D9822B "mist" reads against both the sky and the green. Each edit took 0.03 s.

The colour beats use `{"rail": "foreground"}`, the rail's foreground swatch (ToolRailView draws
it, so no view carries an id), and the id `picker-hex` on the Color Picker sheet's hex field
(DV-20). With RAIL_COLOUR False the story drops its three colour beats and still tells the rest
truthfully. A colour pick with no characters selected changes only the typing colour
([#157](https://github.com/kpgalligan/doctored/issues/157)), so the word is double-clicked first.
"""

RAIL_COLOUR = True   # the per-word colour beats need {"rail": "foreground"} and `picker-hex`
SIZE = 1000
FONT = "Avenir Next"
BOX = 600            # px: the dragged box's width, where the lines wrap
FIRST_SIZE = "130"   # px: "Into the" fits a 600 px box, "mist" wraps
BIGGER = "150"       # px: "Into the" still fits a 600 px box at this size
AMBER = "D9822B"
TEXT = "Into the mist"


def card(stage, title, footer="", words=None):
    """A dr-text overlay centred on the 1920 x 1080 frame. Its box is size + 52 wide and
    0.62 size + 111 tall. `words` are the narration's words each step of the stage starts on
    (the builder's `mark_words`, from the voice's timestamps)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2}
    overlay = {"name": "dr-text", "props": props}
    if words:
        overlay["mark_words"] = words
    return overlay


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the points are designed in
    misty-hills.jpg's 1400 x 990 pixels and scaled to this one."""
    def at(x, y):
        return [round(x * width / 1400), round(y * height / 990)]

    sky = at(980, 130)      # open sky right of the title, above the ridge
    corner = at(90, 70)     # the drag's press: the text block's top-left corner
    # The drag's release: BOX px right of the press, so the box wraps at BOX px; the height only
    # frames the two lines while the drag is drawn (the box then takes the text's own height).
    box_end = at(90 + BOX, 410)
    into = at(170, 150)     # on "Into" once it is committed at 130 px
    mist = at(225, 335)     # on "mist", the second line
    line_end = at(640, 150)  # inside the box, right of "the": the caret goes to the line's end
    colour = []
    if RAIL_COLOUR:
        colour = [
            {
                "name": "One word's colour",
                "zoom": False,  # the rail swatch and then a sheet: keep the whole window
                # "Set the type" already says text takes the foreground colour.
                "say": "Double-click a word to select it. The foreground swatch in the tool rail "
                       "picks its colour.",
                "steps": [
                    {"cue": "Double-click", "lead": 0.3},
                    {"action": "click", "target": {"canvas": mist}, "count": 2, "settle": 0.8},
                    {"cue": "foreground swatch", "lead": 0.4},
                    {"action": "click", "target": {"rail": "foreground"}, "settle": 0.2},
                    {"action": "wait", "until": {"id": "picker-hex"}, "timeout": 5,
                     "settle": 0.6},
                ],
            },
            {
                "name": "Pick it",
                "zoom": False,  # in the Color Picker sheet
                # The beat ends with the typed hex in the open sheet; OK opens the next beat, so
                # neither still lands in the sheet's fade (take 1's middle still caught the rail
                # swatch a frame before it turned amber).
                "say": "Type a hex colour: this one is an amber.",
                "steps": [
                    {"cue": "Type a hex", "lead": 0.3},
                    {"action": "click", "target": {"id": "picker-hex"}, "settle": 0.2},
                    # A click leaves the caret after the old value (STYLE.md).
                    {"action": "key", "keys": "cmd+a", "settle": 0.1},
                    {"action": "type", "text": AMBER, "rate": 7, "settle": 0.6},
                ],
                "tail": 1.0,
            },
            {
                "name": "Only that word",
                "zoom": False,  # the sheet closes over the canvas
                "say": "Click OK, and click past the line. Only the selected word changed.",
                "steps": [
                    {"cue": "Click OK", "lead": 0.3},
                    # OK ends the field's editing first, so the typed hex counts.
                    {"action": "click", "target": {"button": "OK"}, "settle": 0.4},
                    # The word is still selected, and its highlight hides the colour: a click at
                    # the end of the first line drops the selection.
                    {"cue": "click past", "lead": 0.3},
                    {"action": "click", "target": {"canvas": line_end}, "settle": 1.2},
                ],
                "tail": 1.6,
            },
        ]
    return [
        {
            "name": "A big sky",
            "say": "Here is a misty valley, with a big sky for a title. Choose the Text tool.",
            "steps": [
                {"action": "wait", "seconds": 0.5},
                {"action": "move", "target": {"canvas": sky}, "glide": 1.2, "settle": 0.3},
                {"cue": "Text tool", "lead": 0.3},
                {"action": "click", "target": {"tool": "text"}, "settle": 0.6},
            ],
        },
        {
            "name": "Set the type",
            # Return commits the Size field and hands the keys back to the canvas, so the bare D
            # reaches it. D also undoes the amber a retake in the same launch would start with.
            # Auto zoom followed the pointer to Size and cropped the Font pop-up the line names
            # out of the middle still; the whole bar reads at 1080p.
            "zoom": False,
            "say": "The options bar sets the type: Avenir Next, Bold, at 130. Text takes the "
                   "foreground colour, and D sets it to black.",
            "steps": [
                {"cue": "Avenir Next", "lead": 0.4},
                {"action": "choose", "target": {"id": "text.font"}, "item": FONT, "settle": 0.2},
                {"cue": "Bold", "lead": 0.3},
                {"action": "choose", "target": {"id": "text.weight"}, "item": "Bold",
                 "settle": 0.2},
                {"cue": "at 130", "lead": 0.3},
                {"action": "click", "target": {"id": "text.size"}, "settle": 0.1},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": FIRST_SIZE, "rate": 8, "settle": 0.1},
                {"action": "key", "keys": "return", "settle": 0.2},
                {"cue": "and D", "lead": 0.2},
                {"action": "key", "keys": "d", "settle": 0.2,
                 "chip": {"label": "KEY", "text": "D  ·  DEFAULT COLOURS"}},
                {"action": "move", "target": {"id": "text.color"}, "glide": 0.6, "settle": 0.8},
            ],
            # The D chip stays up 2.6 s; at a 1.0 s tail the late still caught it fading.
            "tail": 1.7,
        },
        {
            "name": "Drag and type",
            # Typed keys are not in the cursor file, so auto zoom would centre on the drag and
            # crop the words typed below it.
            "zoom": False,
            # A click makes point text, which breaks only at Return, so the wrap needs a box:
            # the drag sets its width (TextBoxSession).
            "say": "Drag a box in the sky, and type. At its right edge, the last word wraps to "
                   "a new line.",
            "steps": [
                {"cue": "Drag a box", "lead": 0.3},
                {"action": "drag", "from": {"canvas": corner}, "to": {"canvas": box_end},
                 "seconds": 1.0, "settle": 0.3},
                {"cue": "and type", "lead": 0.2},
                {"action": "type", "text": TEXT, "rate": 8, "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "A text layer",
            "zoom": False,  # the Layers row and the title at once
            # The click opens the layer with the caret at the clicked character
            # (placeTextSessionCaret), between letters of "Into".
            "say": "Command-Return makes it a layer, named after its words. It is still text: "
                   "click it, and it opens again, with the caret where you clicked.",
            "steps": [
                {"cue": "Command-Return", "lead": 0.3},
                {"action": "key", "keys": "cmd+return", "settle": 0.4},
                {"cue": "a layer", "lead": 0.3},
                {"action": "move", "target": {"eye": TEXT}, "glide": 0.9, "settle": 0.6},
                {"cue": "click it", "lead": 0.3},
                {"action": "click", "target": {"canvas": into}, "settle": 1.0},
            ],
            "tail": 1.2,
        },
        *colour,
        {
            "name": "Make it bigger",
            "zoom": False,  # the field is in the options bar, the change on the canvas
            "say": "Size applies to the whole layer. At 150, it grows from the same corner. "
                   "Command-Return keeps the edit.",
            "steps": [
                {"cue": "Size applies", "lead": 0.3},
                {"action": "click", "target": {"id": "text.size"}, "settle": 0.2},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": BIGGER, "rate": 6, "settle": 0.2},
                # Return commits the field and hands the keys back to the open text session.
                {"action": "key", "keys": "return", "settle": 1.4},
                {"cue": "Command-Return", "lead": 0.3},
                {"action": "key", "keys": "cmd+return", "settle": 0.4},
                {"action": "move", "target": {"canvas": sky}, "glide": 0.9, "settle": 0.6},
            ],
            "tail": 1.2,
        },
        # Undo and Redo are a beat each, so each state gets its own stills: in one beat held to
        # the outro, take 1's middle still landed after Redo.
        {
            "name": "Before",
            "zoom": False,  # keep the whole title in the picture
            "say": "Undo shows the text as it was.",
            "steps": [
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3},
            ],
            "tail": 1.5,
        },
        {
            "name": "After",
            "zoom": False,
            "say": "Redo brings the edit back.",
            "steps": [
                {"cue": "Redo", "lead": 0.3},
                {"action": "key", "keys": "cmd+shift+z", "settle": 1.0},
            ],
            "tail": 1.2,
        },
    ]


STORY = {
    "slug": "text",
    "photo": "misty-hills.jpg",
    "format": "long",
    "pages": ["text-editing"],  # the public-docs/screens pages it belongs on
    "captions": True,
    "title": {
        "kicker": "TYPE",
        "title": "The Text Tool",
        "subtitle": "Type on a photo, and keep every word editable.",
    },
    "intro": "The Text tool writes on a photo, and the words stay editable.",
    "explain": [
        {
            "name": "Type on the canvas",
            "say": "Drag a box with the Text tool and type. Lines wrap inside it, and "
                   "Command-Return makes the text a layer.",
            "overlays": [card("type", "THE TEXT TOOL", "DRAG  ·  TYPE  ·  COMMAND-RETURN",
                              ["Drag", "Lines wrap", "Command-Return"])],
        },
        {
            "name": "A layer that remembers",
            "say": "A text layer keeps its words, font, size and colours, and draws its pixels "
                   "from them.",
            "overlays": [card("describe", "A TEXT LAYER",
                              "THE PIXELS ARE DRAWN FROM THE DESCRIPTION", ["keeps", "draws"])],
        },
        {
            "name": "Edit it any time",
            "say": "Open it again to change a word's colour or the size. It is drawn again, "
                   "so its edges stay sharp.",
            "overlays": [card("edit", "EDIT IT LATER",
                              "CHANGE THE DESCRIPTION, AND IT IS DRAWN AGAIN",
                              ["colour", "the size", "drawn again"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's the Text tool, in Doctored."},
    "youtube": {
        "title": "The Text tool in Doctored: type, style and edit text layers",
        "description": "Drag a box with the Text tool and type on a photo: the options bar sets "
                       "the font, weight and size in pixels, the text takes the foreground "
                       "colour, and a word that reaches the edge of the box wraps to a new line "
                       "(a click instead starts point text, which breaks only at Return). "
                       "Command-Return "
                       "makes it a text layer that keeps its words, font, size and colours. "
                       "Click it again to edit it: colour one word, change the size, and it is "
                       "drawn again from its description as one undo step.\n\nPhoto: Andrew "
                       "Ridley on Unsplash.",
        "tags": ["Doctored", "photo editing", "text tool", "typography", "text layer",
                 "editable text", "macOS"],
    },
}
