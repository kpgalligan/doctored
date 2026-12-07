"""Opening a layered PSD: File > Open... reads the file first and puts up its compatibility
notice, whose report says what the file holds and how each layer comes over; Import Layers then
opens it with its adjustment layer and layer style still editable. A short quick tip (issue
#90).

No explainer graphic: the notice is the explanation, and the beats read it. The code path is
ImageDocument's read of a file whose first bytes are 8BPS (ImageDocument.isPSD, then
ImageDocument.openPSD in PSDImport.swift): RasterDocument.psdImportReport inspects the file, and
with PSDImportRequest.mode .ask (every UI open) PSDCompatibilityNotice.choose runs an NSAlert
with runModal BEFORE any document window exists. Its title is "Open Photoshop document
“<name>”", its informative text explains the two answers, and its accessory view is a 540 x 280
pt scrolling report: "<depth>-bit <mode> · <w> × <h> pixels", then "Verified losses in this
file", "Observed in this file" and "General importer limitations", each a bullet list ("None
detected by the current parser." when empty), then the stored-composite note. Its buttons are
Open Stored Composite (first, the default), Import Layers and Cancel. Import Layers opens
through ImageDocument.openWork (RasterDocument.openPSD with core mode 0) into a new editor
window, which the driver gives the recorded window's frame (DemoDriver.placeNewEditor, DV-22).

The take must SHOW the alert (`"alerts": "show"`): a recorded take answers it with its first
button at once, Open Stored Composite, and nothing would be seen. The open panel of File >
Open... cannot be driven and shows the person's own sidebar (STYLE.md, "Panels"), so the first
beat answers it ahead: `panel {answer: "open", file, ahead: true}` before the menu step, and
File > Open... then opens that file with no panel (DemoDriver.openAhead and openNow, DV-23,
like Batch's chosen folder); `file` is a file in the photos folder, copied into the take's
private folder at each attempt (build.panel_folders), so neither the notice nor the window
title shows a home path. The report's scroll view has the id `psd-report` (DV-23), so a move
can rest on its lines with
`{"id": "psd-report", "at": [x, y]}` (DV-19).

The file is west-pier-poster.psd in the photos folder, made by `make_psd` below through
export_psd (File > Export As > PSD...'s MCP twin) from west-pier.jpg (Victoria Alexander on
Unsplash): the photo at 2500 x 1660, a Curves adjustment layer (an S-curve, with the mask every
adjustment layer carries), the title "WEST PIER" (white Helvetica Neue Bold, 210 px, glyphs at
x 1230-2375, y 195-360 over the empty sky at the top right) with a drop shadow, and "BRIGHTON"
(white, 84 px) under it. Doctored writes the Curves layer as a curves adjustment record, the
style as layer effects, and the two text layers as pixels (export_psd's losses: "exported as
pixels only"). Checked over MCP in a background instance of a renamed copy of the Release app,
2026-12-06: the export took 0.1 s, inspect_psd 0.03 s and the layered open 0.3 s. The report
reads "8-bit RGB · 2500 × 1660 pixels", no verified losses, and four observations: Layer 1
(“WEST PIER”) carries its drop shadow as a Doctored layer style, Layer 2 (“Curves”) keeps its
mask (unlinked) and comes in as a Doctored curves adjustment layer, and the saved composite's
transparency note. (The report numbers layers from 0 at the top of the stack.) Import Layers
gives four rows, BRIGHTON, WEST PIER (fx), Curves and Background, the Curves layer as an
adjustment with its points intact, and the picture matches the source; hiding Curves flattens
the contrast across the sea and the pier. Open Stored Composite gives one Background layer.

Layout: the default 1280 x 720 pt content. The take opens west-pier.jpg itself (the source
photo, 5000 x 3320, fitted). The notice, laid out offscreen with this file's report (an NSAlert
built as choose builds it, `layout()`, never shown; macOS 26), is 572 x 598 pt with no title
bar: the report view starts 190 pt below its top, and the three buttons are stacked 228 pt wide
at its foot, Open Stored Composite on top. It fits the content, and the driver centres it over
the window if AppKit puts it past an edge (DemoRun.centreModal, DV-21); at 1080p it spans about
x 531-1389. The report's lines are 17 pt (12 pt Source Sans 3, DS.sans, 8 pt inset), so their
middles sit at these fractions of the 280 pt view: the size line 0.059, "Verified losses" 0.180,
"None detected" 0.241, "Observed in this file" 0.362, the WEST PIER note's three lines
0.423-0.545, the Curves mask note's 0.605-0.727, the Curves adjustment note's 0.787-0.909; the
saved-composite note starts at the view's foot and "General importer limitations" below the
fold (the whole report is 1360 pt tall). Captions go to the frame's left beside the notice
(SIDE_CAPTION) while it is up, and back to the foot once the layers open. `--plan`
(2026-12-07, Matilda): about 50 s. Take 3 (2026-12-07, 50.5 s) is the video: the notice measured
572 x 598 pt in report.json, and the PSD's window opened at the 35 % its first beat keeps, once
Fit stopped counting the scrollers a larger zoom had shown (takes 1-2 opened it at 34 % and the
builder's fit reframed it at the switch).
"""

import json
from pathlib import Path

PSD_NAME = "west-pier-poster.psd"
SOURCE = "west-pier.jpg"
SIZE = (2500, 1660)            # the PSD's canvas
CURVE = [[0, 0], [64, 40], [192, 220], [255, 255]]  # an S-curve: more contrast
TITLE = {"text": "WEST PIER", "font": "Helvetica Neue", "weight": 9, "size": 210,
         "color": "#ffffff", "x": 1230, "y": 150}
SUBTITLE = {"text": "BRIGHTON", "font": "Helvetica Neue", "weight": 5, "size": 84,
            "color": "#ffffff", "x": 1240, "y": 410}
SHADOW = {"type": "drop_shadow", "distance": 10, "size": 22, "opacity": 0.8, "angle": 120}

REPORT = "psd-report"  # the notice's report scroll view (PSDCompatibilityNotice.reportView)
# Left of the notice (about x 510-1410 of the 1920 frame), low, while it is up.
# Take 1's 400 wide wrapped the report line to seven lines over the tool rail; 450 keeps the
# box (about x 10-485) clear of the notice.
SIDE_CAPTION = {"x": -712, "y": 260, "width": 450}


def make_psd(client, out):
    """Builds west-pier-poster.psd in the photos folder (`out` is its path) from west-pier.jpg:
    the layered file the take opens. Answers the path."""
    out = Path(out)
    photos = out.parent
    doc = client.open(photos / SOURCE)
    try:
        client.call("image_size", document_id=doc, width=SIZE[0], height=SIZE[1])
        client.call("add_adjustment_layer", document_id=doc, op="curves",
                    params={"rgb": CURVE})
        client.call("add_text_layer", document_id=doc, **TITLE)
        client.call("add_text_layer", document_id=doc, **SUBTITLE)
        layers = client.call("get_document", document_id=doc)["layers"]
        title = next(layer["index"] for layer in layers if layer["name"] == TITLE["text"])
        client.call("set_layer_style", document_id=doc, layer=title,
                    style={"effects": [SHADOW]})
        result = client.call("export_psd", document_id=doc, path=str(out))
        print("export_psd losses:", json.dumps(result.get("losses")))
    finally:
        client.call("close_document", document_id=doc, discard_changes=True)
    return out


def beats(width, height):
    """The app beats. The take opens west-pier.jpg (width x height); the notice's points are
    fractions of its report view and the last beat's are rows of the opened PSD, so nothing
    here scales with the photo."""
    def line(y, x=0.3):
        return {"id": REPORT, "at": [x, y]}

    return [
        {
            "name": "File, Open",
            "zoom": False,  # the notice comes up over the whole window
            "say": "Choose File, Open, and pick a layered PSD.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                # Posts nothing: the next File > Open... opens this file and shows no panel.
                {"action": "panel", "answer": "open", "file": PSD_NAME, "ahead": True},
                {"cue": "File, Open", "lead": 0.3},
                {"action": "menu", "path": ["File", "Open…"], "settle": 0.2,
                 "chip": {"text": f"File ▸ Open…  ·  {PSD_NAME}"}},
                # The inspection takes a few hundredths of a second; the notice then waits.
                {"action": "wait", "until": {"button": "Import Layers"}, "timeout": 15,
                 "expect": 0.5, "settle": 0.4},
            ],
            "caption": SIDE_CAPTION,
            "tail": 0.6,
        },
        {
            "name": "The report",
            "zoom": False,  # a modal alert over the window
            # Only the layers with something to say get a note (here WEST PIER and Curves), so
            # the line names the report's own heading rather than "each layer".
            "say": "First, a report: the file's depth and size, the losses it has verified, and "
                   "what it observed: the title's drop shadow, and the Curves adjustment.",
            "steps": [
                {"cue": "depth", "lead": 0.3},
                {"action": "move", "target": line(0.059), "glide": 0.9, "settle": 0.2},
                {"cue": "the losses", "lead": 0.3},
                {"action": "move", "target": line(0.241), "glide": 0.6, "settle": 0.2},
                {"cue": "what it observed", "lead": 0.3},
                {"action": "move", "target": line(0.362), "glide": 0.6, "settle": 0.2},
                {"cue": "drop shadow", "lead": 0.3},
                {"action": "move", "target": line(0.484, 0.45), "glide": 0.6, "settle": 0.2},
                {"cue": "Curves adjustment", "lead": 0.3},
                {"action": "move", "target": line(0.848, 0.45), "glide": 0.7, "settle": 0.3},
            ],
            "caption": SIDE_CAPTION,
            "tail": 1.0,
        },
        {
            "name": "Two ways to open",
            "zoom": False,
            "say": "Open Stored Composite keeps the saved look, as one layer. Import Layers "
                   "keeps the layers it supports, editable. Choose Import Layers.",
            "steps": [
                {"cue": "Open Stored Composite", "lead": 0.3},
                {"action": "move", "target": {"button": "Open Stored Composite"}, "glide": 0.9,
                 "settle": 0.2},
                {"cue": "Import Layers keeps", "lead": 0.3},
                {"action": "move", "target": {"button": "Import Layers"}, "glide": 0.6,
                 "settle": 0.2},
                {"cue": "Choose Import Layers", "lead": 0.2},
                {"action": "click", "target": {"button": "Import Layers"}, "glide": 0.2,
                 "settle": 0.2},
                # Posts nothing: the PSD's own window is key once it opens (0.3 s over MCP),
                # and a step that posts would bring the photo's window back over it (DV-22).
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 0.6,
                 "settle": 0.1},
            ],
            "caption": SIDE_CAPTION,
            "tail": 1.0,  # the opened poster, before the next beat's first move
        },
        {
            "name": "The layers",
            "document": "new",  # the PSD's own window (DV-22)
            "zoom": False,  # the change is the whole photo; the rows are at the right
            # The Curves layer stays hidden from "hide it" to just after "The title keeps",
            # over 2 s, and is shown again there, unnarrated, so the poster ends as it opened.
            "say": "Every layer comes in. The Curves layer is still an adjustment: hide it, and "
                   "the contrast drops. The title keeps its drop shadow, as a layer style.",
            "steps": [
                {"cue": "Every layer", "lead": 0.3},
                {"action": "move", "target": {"row": "BRIGHTON"}, "glide": 1.0, "settle": 0.2},
                {"cue": "Curves layer", "lead": 0.3},
                {"action": "move", "target": {"row": "Curves"}, "glide": 0.7, "settle": 0.2},
                {"cue": "hide it", "lead": 0.2},
                {"action": "click", "target": {"eye": "Curves"}, "glide": 0.5, "settle": 0.3},
                # "and the contrast drops." runs about 1.5 s: the wait holds the flat picture
                # past 2 s before the eye shows Curves again.
                {"cue": "The title keeps", "lead": 0.0},
                {"action": "wait", "seconds": 0.5},
                {"action": "click", "target": {"eye": "Curves"}, "glide": 0.2, "settle": 0.2},
                # The row's "· fx" and its thumbnail's fx chip mark the style.
                {"action": "move", "target": {"row": "WEST PIER"}, "glide": 0.8, "settle": 0.3},
            ],
            "tail": 2.0,  # the fx row and the poster, before the outro
        },
    ]


STORY = {
    "slug": "psd-open",
    "format": "short",
    "pages": ["psd-open-report"],  # the public-docs/screens pages it belongs on
    "photo": SOURCE,
    "captions": True,
    # The notice must wait for the run's own click: a recorded take answers it with Open
    # Stored Composite at once (DV-21).
    "alerts": "show",
    # The layered file the first beat opens (a panel step's `file`, made by `make` when
    # missing from the photos folder, as an `open` entry's is; DV-23).
    "files": [{"path": PSD_NAME, "make": make_psd}],
    "title": {
        "kicker": "FILES",
        "title": "Opening PSD Files",
        "subtitle": "See what a layered file keeps before it opens.",
    },
    "intro": "Doctored reads a PSD before it opens it.",
    "explain": [],  # the notice is the explanation
    "beats": beats,
    "outro": {"say": "That's opening PSD files, in Doctored."},
    "youtube": {
        "title": "Opening PSD files in Doctored",
        "description": "A quick tip: File > Open reads a layered PSD before it opens it. Its "
                       "notice reports the file's depth and size, the losses it verified and "
                       "what it observed in the file. Open Stored Composite keeps the "
                       "file's saved look as one layer; Import Layers keeps the supported "
                       "layers editable, here a Curves adjustment layer and a title with its "
                       "drop shadow as a layer style.\n\nPhoto: Victoria Alexander on Unsplash.",
        "tags": ["Doctored", "photo editing", "PSD", "layers", "file import", "layer style",
                 "adjustment layer", "macOS"],
    },
}
