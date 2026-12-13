"""Contact Sheet, as a quick tip: a folder of nine photos, chosen straight from the dialog's
Items ▸ Files…, laid out as a captioned 3 x 3 grid on a dark background (issue #90).

No explainer graphic: the sheet's result is the explanation. File > Contact Sheet...
(EditorViewController.showContactSheet, ContactSheetSheetController) needs a document window to
open from, so the take opens `photo` (west-pier.jpg, one of the nine) and builds from the
folder: Items offers the three layer choices (Selected, Visible, All layers), then Open
documents and Files…. Files… opens an open panel for files and folders; the choices are sorted
by name and each folder becomes its image files in Finder's name order
(ContactSheet.expandingFolders over BatchRun.imageURLs: hidden files skipped, other image kinds
counted as left out), and Build Sheet runs ContactSheet.fromSources, the same path as MCP
`contact_sheet_from_sources`. The first take (2026-12-06) loaded the folder as layers with File
> Load Files into Stack first, because Items had no file source then; its sheet read
west-pier first, in panel order.

The system open panel shows the person's sidebar and, sent an `ok:` on macOS 26, failed to
reach the panel service (batch-actions take 1), so the folder is chosen AHEAD:
`panel {answer: "choose", folder: "contact-demo", ahead: true}` (the builder copies the folder
into the take's private folder) before the `choose` step on Items ▸ Files…, which then shows no
panel and takes the folder as the panel's Choose would. That needs Files… to read the choice
ahead (`DemoDriver.takeChoiceAhead`, as Batch's Choose… does) before it runs its NSOpenPanel;
without it the step would open the real panel. The chip on that step names the folder.

The sheet (540 pt wide, as tall as its content: 409 pt in take 1, so about 440 pt with the
Order row, well inside the 720 pt content; a background run cannot open it to measure) is Items (`contact-sheet.items`), Order (`contact-sheet.order`: Panel order or
Stack order, enabled for layer items only, so it greys out once Files… is chosen), Columns, Cell
width, Cell height (`contact-sheet.columns`, `.cell-width`, `.cell-height`), Gutter, Caption
strip and Background (`.gutter`, `.caption-height`, `.background`), "Caption each cell with its
name" (on), Output (`contact-sheet.output`: New document; "Export through a preset" is disabled
with no saved preset), Preset (`contact-sheet.preset`: one disabled "No export presets saved
yet." item), a summary line and Cancel and Build Sheet (`contact-sheet.run`, the default button:
Return in a field presses it). Choosing the folder makes the summary "9 cells · 3 rows ·
1104×904 px" (the defaults: 4 columns of 256 x 256, gutter 16, caption strip 24). Each field
sends its action when its edit ends (`sendsActionOnEndEditing`; take 1's summary kept the
defaults through the typing), so the summary follows each click into the next field and
the closing Tab to "9 cells · 3 rows · 964×736 px". Build Sheet opens and reduces each file to
its cell, then composes in the core, all as one job (ContactSheet.build: one "Contact Sheet"
progress panel, "Building cell k of 9…", shown only once the job has run past
`DocumentJobs.panelDelay`, 0.75 s; take 1 flashed a compose panel), opens the sheet as a
new document titled "Contact Sheet" (ContactSheet.deliver: `makeUntitled`, `showWindows`; take
1's read "Image") and dismisses itself. The cells follow the folder's name order, so the
grid starts with alpine-hikers and ends with west-pier, each captioned with its file name less
the extension. Nothing in the source document changes, so its history stays Initial State.

The photos are nine of the licensed ones, copied into photos/contact-demo/ by cropping each to
3:2 and resizing it to 1500 x 1000 (CREDITS.md's `contact-demo/*.jpg` row): alpine-hikers,
coffee-cup, fjord-cliff, hay-baler, jellyfish-blue, red-tram, red-umbrella, skatepark-sunset,
west-pier. `photo` is west-pier.jpg (its size and its credit). The folder holds only the nine
JPEGs, so the summary counts nothing left out.

The story's layout, 3 columns of 300 x 200 (the photos' own 3:2) on #202020, gives 964 x 736 px:
three full rows, the captions white (dark background by Rec.709 luma,
ContactSheet.captionImage), each picture standing on its caption line (with the defaults' square
cells a landscape photo now sits on its caption too, not centred above it).

Checked in a background instance of a tagged copy of the Release app, 2026-12-12:
`contact_sheet_from_sources` over the copied folder took 0.58 s with the defaults (1104 x 904,
4 + 4 + 1 cells) and 0.53 s with the story's layout (964 x 736, three full rows in name order),
each document titled "Contact Sheet" and the source's history still Initial State. Both are
under the 0.75 s panel delay, so the take should show no progress panel. Every run of the story
parses (each sent with a bogus last step).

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

COLUMNS = 3
CELL = (300, 200)        # the photos' own 3:2, so each cell is filled
BACKGROUND = "#202020"   # dark: the captions turn white
FOLDER = "contact-demo"  # in the photos folder: the nine JPEGs, copied afresh for each attempt
# In the result window's Layers column (x 1464-1920 of the 1920 frame at 1280 x 720 pt, the
# panel's default 304 pt), below its one row: 1080-line units from the frame's centre.
SIDE_CAPTION = {"x": 750, "y": 120, "width": 380}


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
    """The app beats (the photo is 1500 x 1000; no beat names a canvas point)."""
    return [
        {
            "name": "Choose a folder",
            "zoom": False,  # in the sheet
            "say": "Choose File, Contact Sheet. Items takes this document's layers, the open "
                   "documents, or files: choose Files, and a folder of nine photos.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"cue": "File, Contact Sheet", "lead": 0.3},
                {"action": "menu", "path": ["File", "Contact Sheet…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "contact-sheet.items"}, "timeout": 10,
                 "settle": 0.3},
                {"cue": "Items takes", "lead": 0.3},
                {"action": "move", "target": {"id": "contact-sheet.items"}, "glide": 0.8,
                 "settle": 0.2},
                # Answered ahead, so Files… shows no open panel: the system panel shows the
                # person's sidebar, and a sent `ok:` failed on macOS 26 (batch-actions take 1).
                # The chip on the choice says what was chosen.
                {"action": "panel", "answer": "choose", "folder": FOLDER, "ahead": True,
                 "settle": 0},
                {"cue": "choose Files", "lead": 0.2},
                {"action": "choose", "target": {"id": "contact-sheet.items"}, "item": "Files…",
                 "glide": 0.3, "settle": 0.6,
                 "chip": {"label": "FILES…", "text": f"Folder  ·  {FOLDER}"}},
            ],
            "tail": 1.4,  # hold Items ▸ Files… and the summary's 9 cells
        },
        {
            "name": "Lay out the grid",
            "zoom": False,  # in the sheet
            "say": f"Set {COLUMNS} columns, cells of {CELL[0]} by {CELL[1]} pixels, the photos' "
                   f"own shape, and a dark background.",
            "steps": [
                *field("columns", str(COLUMNS), f"{COLUMNS} columns", rate=6),
                *field("cell-width", str(CELL[0]), f"cells of {CELL[0]}"),
                *field("cell-height", str(CELL[1]), f"by {CELL[1]}", lead=0.2),
                *field("background", BACKGROUND, "a dark background", rate=12),
                # Tab ends the edit; Return would press Build Sheet, the default button.
                {"action": "key", "keys": "tab", "settle": 0.3,
                 "chip": {"text": "Tab  ·  next field"}},
            ],
            "tail": 1.6,  # hold the summary's 964×736 px
        },
        {
            "name": "Build Sheet",
            "zoom": False,  # the whole result
            "caption": SIDE_CAPTION,
            "say": "Build Sheet opens the grid as a new document: nine photos in name order, "
                   "each captioned with its file name.",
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
    "photo": "contact-demo/west-pier.jpg",     # what the take opens: its size and its credit
    "captions": True,
    "title": {
        "kicker": "FILE",
        "title": "Contact Sheet",
        "subtitle": "A folder of photos, laid out in one captioned grid.",
    },
    "intro": "Contact Sheet lays out a folder of photos as one captioned grid.",
    "explain": [],  # a quick tip: the grid explains itself
    "beats": beats,
    "outro": {"say": "That's Contact Sheet, in Doctored."},
    "youtube": {
        "title": "Make a contact sheet from a folder of photos in Doctored",
        "description": "A quick tip: File ▸ Contact Sheet lays photos out as one grid. Its "
                       "Items choice takes a document's layers, the open documents, or files "
                       "and folders (Files…; a folder adds its images in name order). Set the "
                       "columns, the cell size, the gutter, a caption strip with each file's "
                       "name and a background colour, and Build Sheet opens the grid as a new "
                       "document. The files are not changed.\n\nPhotos: Samuel Zeller, Carli "
                       "Jean, Alexey Topolyanskiy, Vladimir Kudinov, Lance Anderson, Gabriel "
                       "Garcia Marengo, Gabriel Santiago, Matteo Paganelli and Victoria "
                       "Alexander on Unsplash.",
        "tags": ["Doctored", "photo editing", "contact sheet", "grid", "thumbnails",
                 "folder of photos", "macOS"],
    },
}
