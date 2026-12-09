"""Export As, from a full-size photo to a web JPEG, then Export Again (issue #90).

The explainer draws the three ideas (graphics/dr-export.js: the preview decoded from the bytes
Export writes, what pixels and quality weigh, and what Export Again remembers); the app beats
then do them in Doctored through the demo driver. File > Export As > JPEG...
(EditorViewController.showExportWorkspace, tag 1) presents ExportWorkspaceSheetController
scoped to JPEG: the encoded preview (`export.preview`, 300 x 260 pt) with the encoded size
under it (`export.fileSize`, 15 pt, "<size>") and the status line under that (`export.status`,
"<w>x<h> px · 8-bit"), and the options column: Quality (`export.quality`, a text field
committed by Tab or Return, and Return presses Export..., with a 1-100 slider beside it),
Size (`export.size`: Original size, Width, Height, Long edge, Scale %) with its Value and
Resample rows hidden until a size is chosen, Profile, Output sharpening (`export.sharpen`; on,
it shows Method `export.sharpenMethod`, Radius, Amount and Threshold, Unsharp Mask 1 / 0.8 /
0.02 by default), Embed colour profile, Strip capture metadata, Metadata policy and Preset,
over Save Preset..., Manage..., Cancel and Export... (`export.save`). Every change re-encodes:
Export... is disabled until the new preview lands, so each change waits for the button.
Export... opens the save panel as a sheet on the sheet (`askDestination`), proposing
"fjord-cliff-export.jpg"; its Save writes the file, the sheet closes with no dialog and the status
bar names the file and its size for 5 s, and LastExport
records the settings and folder in the export preset folder, which unhides File > Export Again
(JPEG). Export Again reopens the same sheet with the recorded settings.

The driver and builder pieces it leans on (DV-20): identifiers on the sheet's Value field
(`export.sizeValue`), status line (`export.status`) and Radius field (`export.sharpenRadius`);
a `panel {answer}` step that answers the save panel in front with its own Save (served out
of process on macOS 26, the panel took no posted event and ignored `ok:` in take 1, so the step
ends its sheet itself 0.7 s later with the URL its folder and name make); and a
take whose save panel starts in its own Exports folder (`DR_DEMO_SAVE_FOLDER`, inside the take's
private folder), emptied before each attempt, so nothing is written into the person's folders
and a retake's Save is not met by a Replace question. report.json's take.exports names what
the take wrote there.

Measured over MCP (export_preview) on a background copy of the Release app, 2026-12-06, on
fjord-cliff.jpg (5000 x 3333, Alexey Topolyanskiy on Unsplash, picsum 1015: Preikestolen over
the Lysefjord; its EXIF is the one packet it carries). The size line reads the byte count
through ByteCountFormatter (.file):
- quality 90 (the default), original size: 3,586,610 bytes, "3.6 MB" (0.9 s an encode);
- long edge 2048 (2048 x 1365), quality 90: 1,038,179, "1 MB";
- long edge 2048, quality 80: 707,949, "708 KB" (0.4 s an encode);
- with Output sharpening (Unsharp Mask 1, 0.8, 0.02): 828,370, "828 KB";
- with Strip capture metadata too: 828,144 (EXIF dropped; the profile and density stay).
Choosing Long edge over an empty Value used to read it as 0, which the core refused ("export
size value must be a positive number of pixels"), blanking the preview until 2048 was typed;
the sheet now fills Value with the photo's own size in that mode (5000), so the beat selects
it before typing.

The sheet is 680 pt wide at one height whatever rows show (651 pt in the jobs probe's
"export sheet fit"): its options are a grid in a fixed-height column that scrolls once its rows
outgrow it, so no row grows or moves the sheet. That fits the default 1280 x 720 pt of content,
but its Cancel and Export... sit where the captions do: every beat puts its captions right of
the sheet, over the Layers panel. The photo is opaque, so the fit zoom shows no
checkerboard.
"""

SIZE = 1000
# Right of the sheet (x 450-1470 of the 1920 frame), over the Layers panel: a 420 px box
# centred at x 1680.
SIDE_CAPTION = {"x": 720, "y": 300, "width": 420}
# The preview beat's focus zoom brings Cancel and Export... under the right-hand box, so its
# caption goes left, over the dimmed canvas the zoom keeps.
LEFT_CAPTION = {"x": -720, "y": 300, "width": 420}
# The pointer rests on the status line's bottom-right corner, its arrow below and right of the
# text: centred, it hid "8-bit" (take 2). The label is as wide as its text.
STATUS = {"id": "export.status", "at": [1.0, 1.0]}
# Left of the sheet, over the dimmed canvas: the chip's bottom-left corner in 1080-line units.
# "File > Export As > JPEG..." is about 450 px wide, so it ends before the sheet's left edge.
MENU_CHIP = {"x": 16, "y": 420}
EXPORT = "Export…"


def card(stage, title, footer="", words=None):
    """A dr-export overlay centred across the 1920 x 1080 frame and 50 px above its middle,
    so a two-line caption (the size explainer's) clears the card's footer. Its box is
    size + 52 wide and 0.62 size + 111 tall; `words` light its parts as the narration speaks
    them."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2 - 50}
    overlay = {"name": "dr-export", "props": props}
    if words:
        overlay["mark_words"] = words
    return overlay


def encoded():
    """Waits until the sheet's new preview has landed: Export... is enabled only then."""
    return {"action": "wait", "until": {"button": EXPORT}, "timeout": 20, "expect": 0.6,
            "settle": 0.2}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (fjord-cliff.jpg is 5000 x 3333)."""
    # The crowd on the cliff's edge, above the fjord.
    cliff = [round(width * 0.42), round(height * 0.74)]
    return [
        {
            "name": "Export As",
            "zoom": False,  # the sheet opens at the end of the beat
            "caption": SIDE_CAPTION,
            "say": "Here's a photo five thousand pixels wide. Choose File, Export As, JPEG.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": cliff}, "glide": 1.3, "settle": 0.3},
                {"cue": "Choose File", "lead": 0.3},
                {"action": "menu", "path": ["File", "Export As", "JPEG…"], "settle": 0.2,
                 "chip": MENU_CHIP},
                # The sheet and its first encode of the full-size photo: 0.9 s measured.
                {"action": "wait", "until": {"button": EXPORT}, "timeout": 20, "expect": 1.2,
                 "settle": 0.6},
            ],
            "tail": 1.0,
        },
        {
            "name": "The preview is the file",
            "zoom": False,  # in the sheet
            "caption": LEFT_CAPTION,
            # The size line is 15 pt and the status line under it 12 pt: zoom on the preview
            # and the lines under it.
            "focus": {"scale": 1.6, "beats": 1, "on": "moves"},
            "say": "The preview is decoded from the file's own bytes. Under it: five thousand "
                   "pixels, 3.6 megabytes.",
            "steps": [
                {"cue": "The preview", "lead": 0.2},
                {"action": "move", "target": {"id": "export.preview"}, "glide": 0.9,
                 "settle": 0.3},
                {"cue": "Under it", "lead": 0.2},
                {"action": "move", "target": STATUS, "glide": 0.8, "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Long edge",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            "say": "For the web, set Size to Long edge, and type 2048. Now the file is one "
                   "megabyte.",
            "steps": [
                {"cue": "set Size", "lead": 0.3},
                {"action": "choose", "target": {"id": "export.size"}, "item": "Long edge",
                 "glide": 0.8, "settle": 0.4},
                # Choosing Long edge fills Value with the photo's own long edge (5000);
                # the click leaves the caret after it, so select it, then type. Tab commits
                # it (Return would press Export...).
                {"action": "click", "target": {"id": "export.sizeValue"}, "glide": 0.6,
                 "settle": 0.2},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": "2048", "rate": 8, "settle": 0.2},
                {"action": "key", "keys": "tab", "settle": 0.2},
                encoded(),
                {"cue": "one megabyte", "lead": 0.3},
                {"action": "move", "target": STATUS, "glide": 0.8, "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Quality",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            "say": "Lower Quality to 80, and it drops to about 700 kilobytes.",
            "steps": [
                {"cue": "Lower Quality", "lead": 0.3},
                {"action": "click", "target": {"id": "export.quality"}, "glide": 0.8,
                 "settle": 0.2},
                # The click leaves the caret after 90: select it first.
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": "80", "rate": 8, "settle": 0.2},
                {"action": "key", "keys": "tab", "settle": 0.2},
                encoded(),
                {"cue": "700 kilobytes", "lead": 0.3},
                {"action": "move", "target": STATUS, "glide": 0.8, "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Output sharpening",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            "say": "Shrinking softens detail, so turn on Output sharpening: Unsharp Mask, at a "
                   "one pixel radius.",
            "steps": [
                {"cue": "turn on Output sharpening", "lead": 0.3},
                # "state": the box is a toggle, so the click only ever turns it on.
                {"action": "click", "target": {"id": "export.sharpen"}, "state": True,
                 "glide": 0.8, "settle": 0.3},
                encoded(),
                {"cue": "Unsharp Mask", "lead": 0.2},
                {"action": "move", "target": {"id": "export.sharpenMethod"}, "glide": 0.6,
                 "settle": 0.2},
                {"cue": "one pixel radius", "lead": 0.2},
                {"action": "move", "target": {"id": "export.sharpenRadius"}, "glide": 0.5,
                 "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Metadata",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            "say": "Keep Embed colour profile on, and turn on Strip capture metadata to leave "
                   "out the camera's details.",
            "steps": [
                {"cue": "Embed colour profile", "lead": 0.2},
                {"action": "move", "target": {"button": "Embed colour profile"}, "glide": 0.8,
                 "settle": 0.3},
                {"cue": "turn on Strip", "lead": 0.2},
                {"action": "click", "target": {"button": "Strip capture metadata"},
                 "state": True, "glide": 0.6, "settle": 0.3},
                encoded(),
            ],
            "tail": 1.6,
        },
        {
            "name": "Export",
            "zoom": False,  # the click and the panel are in the sheet
            "caption": SIDE_CAPTION,
            "say": "Click Export, choose where it goes, and save.",
            "steps": [
                {"cue": "Click Export", "lead": 0.3},
                {"action": "click", "target": {"button": EXPORT}, "glide": 0.8, "settle": 0.3},
                # The save panel slides down over the sheet, proposing fjord-cliff-export.jpg
                # in the take's Exports folder (DR_DEMO_SAVE_FOLDER, set by take.py), and
                # holds 2 s before Return saves.
                {"action": "wait", "seconds": 1.9},
                {"cue": "and save", "lead": 0.2},
                # The save panel may be served out of process, where a posted Return never
                # reaches it: `panel` sends the panel in front its own Save (NSSavePanel.ok).
                {"action": "panel", "answer": "save", "settle": 1.0,
                 "chip": {"text": "Return  ·  Save"}},
            ],
            "tail": 1.4,
        },
        {
            "name": "Export Again",
            "zoom": False,  # the sheet opens again
            "caption": SIDE_CAPTION,
            "say": "Next time, File, Export Again opens the sheet with every setting as you "
                   "left it.",
            "steps": [
                {"cue": "Export Again", "lead": 0.3},
                # The item is hidden until an export is recorded, then titled with its format.
                {"action": "menu", "path": ["File", "Export Again (JPEG)"], "settle": 0.2,
                 "chip": MENU_CHIP},
                {"action": "wait", "until": {"button": EXPORT}, "timeout": 20, "expect": 0.6,
                 "settle": 0.4},
                {"cue": "every setting", "lead": 0.2},
                # Long edge 2048, then the size and status lines: 828 KB, 2048x1365 px, as
                # exported.
                {"action": "move", "target": {"id": "export.sizeValue"}, "glide": 0.8,
                 "settle": 0.3},
                {"action": "move", "target": STATUS, "glide": 0.8, "settle": 1.4},
                # Closed, so the take can close the document.
                {"action": "click", "target": {"button": "Cancel"}, "glide": 0.7,
                 "settle": 0.6},
            ],
            "tail": 0.6,
        },
    ]


STORY = {
    "slug": "export",
    "format": "long",
    "pages": ["export-jpeg", "export-16-bit-sharpening"],
    "photo": "fjord-cliff.jpg",
    "captions": True,
    "title": {
        "kicker": "FILE",
        "title": "Export",
        "subtitle": "Size, quality, sharpening and metadata, with a preview of the real file.",
    },
    "intro": "Export turns your picture into a file to share. Here's how.",
    "explain": [
        {
            "name": "What you see is the file",
            "say": "The sheet encodes your picture, and decodes those bytes for its preview. "
                   "Export writes the same bytes; the document never changes.",
            "overlays": [card("bytes", "WHAT YOU SEE IS THE FILE", "FILE ▸ EXPORT AS",
                              words=["encodes", "decodes", "Export writes"])],
        },
        {
            "name": "Pixels and quality",
            "say": "Fewer pixels and a lower quality make a smaller file: here, from 3.6 "
                   "megabytes, to one, to 708 kilobytes.",
            "overlays": [card("size", "PIXELS AND QUALITY SET THE SIZE",
                              "FJORD-CLIFF.JPG  ·  MEASURED IN DOCTORED",
                              words=["Fewer pixels", "to one", "to 708"])],
        },
        {
            "name": "Export Again",
            "say": "Export Again remembers the last export: its format, its settings, and the "
                   "folder it went to.",
            "overlays": [card("again", "EXPORT AGAIN", "FILE ▸ EXPORT AGAIN",
                              words=["Export Again", "its format", "the folder"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Export, in Doctored."},
    "youtube": {
        "title": "Export a photo in Doctored: size, quality and Export Again",
        "description": "File > Export As > JPEG opens the export sheet: its preview is decoded "
                       "from the bytes the file will hold, and the status line under it shows "
                       "the file's size. Set Size to Long edge, lower Quality, turn on Output "
                       "sharpening to win back what the resize softened, and choose what "
                       "metadata goes out. File > Export Again reopens the sheet with the last "
                       "export's settings and folder.\n\n"
                       "Photo: Alexey Topolyanskiy on Unsplash.",
        "tags": ["Doctored", "photo editing", "export", "JPEG", "resize for web",
                 "output sharpening", "metadata", "macOS"],
    },
}
