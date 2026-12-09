"""Contact Sheet, as a quick tip: a folder of nine photos, loaded as one layer each, laid out
as a captioned 3 x 3 grid on a dark background (issue #90).

No explainer graphic: the sheet's result is the explanation. File > Contact Sheet...
(EditorViewController.showContactSheet, ContactSheetSheetController) composes THIS document's
items, so the folder comes in first as layers: the take opens contact-demo.doctored
(`document`), made by `make_document` below through `load_files_into_stack`, the MCP twin of
File > Load Files into Stack... (AppDelegate+LoadFilesIntoStack.swift: the chosen files become
the layers of one new document, bottom-first in name order, each named after its file). That
menu's open panel is out of process and would show the person's folders, so the take does not
drive it. The sheet's Items also offers Open documents and Files… (files and folders; the
same sheet as `contact_sheet_from_sources`), whose panel is out of process too, so the take
builds from the layers.

The sheet (540 x 409 pt, the docs capture's 1080 x 818 px, a size from before the Order row;
well inside the 720 pt content) is Items (`contact-sheet.items`: All layers), Order
(`contact-sheet.order`: Panel order), Columns, Cell width, Cell height
(`contact-sheet.columns`, `.cell-width`, `.cell-height`), Gutter, Caption strip and Background
(`.gutter`, `.caption-height`, `.background`), "Caption each cell with its name" (on),
Output (`contact-sheet.output`: New document), Preset, a summary line and Cancel and Build Sheet
(`contact-sheet.run`, the default button: Return in a field presses it). Each field sends its
action when its edit ends (`sendsActionOnEndEditing`, added after take 1, whose summary kept the
defaults' 1104 x 904 px through the typing), so the summary follows each click into the next
field and the closing Tab to 964 x 736 px; Build Sheet reads the fields as they stand. Build
Sheet encodes each layer canvas-framed at 8-bit sRGB and at its cell size, then composes in the
core, all as one job (ContactSheet.build: one progress panel, shown only once the job has run
past `DocumentJobs.panelDelay`), opens the sheet as a new untitled document
(ContactSheet.deliver: `makeUntitled`, `showWindows`) and dismisses itself. Order defaults to
Panel order, top first, so the grid starts with west-pier, the top layer, and ends with
alpine-hikers (Stack order would start with alpine-hikers). Nothing in the source document
changes, so its history stays Initial State.

The photos are nine of the licensed ones, copied into photos/contact-demo/ by cropping each to
3:2 and resizing it to 1500 x 1000 (CREDITS.md's `contact-demo/*.jpg` row): alpine-hikers,
coffee-cup, fjord-cliff, hay-baler, jellyfish-blue, red-tram, red-umbrella, skatepark-sunset,
west-pier. One size for all, because layer cells are canvas-framed: a smaller file would sit at
the stack's top left with background round it. `photo` is west-pier.jpg, the top layer (its size
and its credit).

Checked over MCP in a background instance of a renamed copy of the Release app, 2026-12-06:
load_files_into_stack took 0.57 s (nine 1500 x 1000 layers, the last name on top), save_copy
0.20 s (20 MB), and contact_sheet 0.64 s. The defaults (4 columns of 256 x 256, gutter 16,
caption strip 24, white) give 1104 x 904 px, 4 + 4 + 1 cells; each landscape photo then sat
centred in its square with its caption 40 px below it, and since 2026-12-09 it stands on its
caption strip, its caption right under it. The story's layout, 3 columns of 300 x 200 (the
photos' own 3:2) on #202020, gives 964 x 736 px: three full rows, the captions white (dark
background by Rec.709 luma, ContactSheet.captionImage).

What the take needed beyond the driver it was written for (DV-22 added both): the new document's
window opens canvas-sized at the screen's centre (EditorWindowController; window memory is off
under DR_AUTOMATION_ALERTS), not over the recorded content, so the driver must open a document
window that a run's step creates with the prepared window's frame, as `placeModal` places a
card; and the attempt must close that extra document afterwards. After Build Sheet the run posts
nothing more (`wait {until: "idle"}` skips the front check), because a posting step would re-key
the source document's window over the result.

Captions: the default bar under the sheet in the first two beats (it covers only the photo's
foot); in the last beat the result fills the canvas from the options bar to the status bar, so
its caption sits in the new document's Layers column (one row, empty below), as Lens
Correction's SIDE_CAPTION does.
"""

from pathlib import Path

COLUMNS = 3
CELL = (300, 200)        # the photos' own 3:2, so each cell is filled
BACKGROUND = "#202020"   # dark: the captions turn white
TOP_ROWS = ["west-pier", "skatepark-sunset", "red-umbrella"]  # the Layers panel's first rows
# In the result window's Layers column (x 1464-1920 of the 1920 frame at 1280 x 720 pt, the
# panel's default 304 pt), below its one row: 1080-line units from the frame's centre.
SIDE_CAPTION = {"x": 750, "y": 120, "width": 380}


def make_document(client, photo, out):
    """Makes contact-demo.doctored from the photos beside `photo` (photos/contact-demo/) over
    MCP, as File > Load Files into Stack... does: every JPEG in name order, bottom first, each a
    layer named after its file (0.6 s), then saved as .doctored (0.2 s)."""
    paths = sorted(str(p) for p in Path(photo).parent.glob("*.jpg"))
    stack = client.call("load_files_into_stack", paths=paths)
    doc = stack["document"]["id"]
    client.call("save_copy", document_id=doc, path=str(out))
    client.call("close_document", document_id=doc, discard_changes=True)


def field(identifier, text, cue, lead=0.4, rate=8):
    """Click a sheet field, select its old value (a click leaves the caret after it) and type."""
    return [
        {"cue": cue, "lead": lead},
        {"action": "click", "target": {"id": f"contact-sheet.{identifier}"}, "glide": 0.6,
         "settle": 0.15},
        {"action": "key", "keys": "cmd+a", "settle": 0.1},
        {"action": "type", "text": text, "rate": rate, "settle": 0.3},
    ]


def beats(width, height):
    """The app beats (the photos are 1500 x 1000; no beat names a canvas point)."""
    return [
        {
            "name": "A folder as layers",
            "zoom": False,  # the photo and the Layers panel together
            "say": "File, Load Files into Stack made this document from a folder of nine "
                   "photos: one layer each, named after its file.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"cue": "one layer each", "lead": 0.3},
                {"action": "move", "target": {"row": TOP_ROWS[0]}, "glide": 1.0,
                 "settle": 0.3},
                {"cue": "named after its file", "lead": 0.2},
                {"action": "move", "target": {"row": TOP_ROWS[1]}, "glide": 0.6,
                 "settle": 0.3},
                {"action": "move", "target": {"row": TOP_ROWS[2]}, "glide": 0.6,
                 "settle": 0.3},
            ],
            "tail": 1.0,
        },
        {
            "name": "Lay out the grid",
            "zoom": False,  # in the sheet
            "say": f"Choose File, Contact Sheet. Set {COLUMNS} columns, cells of {CELL[0]} by "
                   f"{CELL[1]} pixels, the photos' own shape, and a dark background.",
            "steps": [
                {"cue": "File, Contact Sheet", "lead": 0.3},
                {"action": "menu", "path": ["File", "Contact Sheet…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "contact-sheet.columns"}, "timeout": 10,
                 "settle": 0.3},
                *field("columns", str(COLUMNS), f"{COLUMNS} columns", rate=6),
                *field("cell-width", str(CELL[0]), f"cells of {CELL[0]}"),
                *field("cell-height", str(CELL[1]), f"by {CELL[1]}", lead=0.2),
                *field("background", BACKGROUND, "a dark background", rate=12),
                # Tab ends the edit; Return would press Build Sheet, the default button.
                {"action": "key", "keys": "tab", "settle": 0.3,
                 "chip": {"text": "Tab  ·  next field"}},
            ],
            "tail": 1.2,
        },
        {
            "name": "Build Sheet",
            "zoom": False,  # the whole result
            "caption": SIDE_CAPTION,
            "say": "Build Sheet opens the grid as a new document: nine photos in three rows, "
                   "each captioned with its layer name.",
            "steps": [
                {"cue": "Build Sheet", "lead": 0.3},
                {"action": "click", "target": {"id": "contact-sheet.run"}, "glide": 0.8,
                 "settle": 0.3},
                # Posts nothing, so the new document's window stays key (a posting step would
                # re-key the source window over it) while the cells and the compose run.
                {"action": "wait", "until": "idle", "timeout": 20, "settle": 0.2},
            ],
            "tail": 2.6,  # hold the finished grid
            "min": 6.0,
        },
    ]


STORY = {
    "slug": "contact-sheet",
    "format": "short",
    "pages": ["contact-sheet"],                # the public-docs/screens page
    "photo": "contact-demo/west-pier.jpg",     # the top layer: its size and its credit
    "document": "contact-demo.doctored",       # what the take opens: the folder as layers
    "make_document": make_document,            # how the builder makes it when it is missing
    "captions": True,
    "title": {
        "kicker": "FILE",
        "title": "Contact Sheet",
        "subtitle": "A folder of photos, laid out in one captioned grid.",
    },
    "intro": "Contact Sheet lays out a document's layers as one captioned grid.",
    "explain": [],  # a quick tip: the grid explains itself
    "beats": beats,
    "outro": {"say": "That's Contact Sheet, in Doctored."},
    "youtube": {
        "title": "Make a contact sheet from a folder of photos in Doctored",
        "description": "A quick tip: File ▸ Load Files into Stack turns a folder of photos "
                       "into one document, a layer per photo named after its file, and File ▸ "
                       "Contact Sheet lays those layers out as a grid: columns, cell size, "
                       "gutter, a caption strip with each layer's name and a background colour. "
                       "Build Sheet opens the grid as a new document, and the layers are not "
                       "changed.\n\nPhotos: Samuel Zeller, Carli Jean, Alexey Topolyanskiy, "
                       "Vladimir Kudinov, Lance Anderson, Gabriel Garcia Marengo, Gabriel "
                       "Santiago, Matteo Paganelli and Victoria Alexander on Unsplash.",
        "tags": ["Doctored", "photo editing", "contact sheet", "grid", "thumbnails",
                 "load files into stack", "macOS"],
    },
}
