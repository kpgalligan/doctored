"""Merge to HDR, Auto-Align and Auto-Blend: three handheld exposures of a night courtyard lined
up and merged into a 32-bit document, then two overlapping frames of a fjord blended into a
panorama (issue #90).

The explainer draws each of the three on dr-raw's card (graphics/dr-merge.js: align, hdr,
blend); the app beats then do each in Doctored through the demo driver, over three documents.

1. The brackets (the story's `document`, brackets-courtyard.doctored, made by `make_document`):
   File > Load Files into Stack's document of photos/brackets-courtyard/ (three 16-bit TIFFs,
   "courtyard -2 EV", "courtyard 0 EV" and "courtyard +2 EV", bottom first), each a development
   of the owner's holiday-courtyard.dng at -2, 0 and +2 EV (open_document's raw.exposure),
   downsized to 2400 x 1800 and cropped to 2300 x 1725 at (22, 58), (50, 38) and (84, 16), the
   last turned 0.6 degrees, as a hand shakes between frames. The upper two are at half opacity,
   so the stack shows the frames double.
   Edit > Auto-Align Layers... (EditorViewController+AutoAlign.swift, AutoAlignSheetController):
   a sheet with the hint, Projection's six radios (Auto chosen; ids auto-align-<name>), Lens
   Correction's Vignette Removal and Geometric Distortion (off), Cancel and Apply
   (auto-align-apply). Apply registers the selected layers to the bottom one and grows the
   canvas to hold them, one undo step ("Auto-Align Layers"). Layer > Merge Layers to HDR...
   (EditorViewController+MergeHDR.swift, MergeHDRSheetController) is a modal card, centred over
   the recorded window by the driver (DV-18): a row per frame with its EV field
   (merge-hdr-ev-<n>) and "EV, estimated from the pixels", then "Align the frames to the middle
   exposure" (merge-hdr-align, on) and "Remove ghosts ..." (merge-hdr-deghost, off), Cancel and
   Merge (merge-hdr-merge). The merge opens a NEW 32-bit float document (`openMergedHDR`) and
   leaves the source untouched: no history step there.
2. The merge (`"document": "new"`, DV-22): View > 32-bit Exposure...
   (ViewExposureSheetController, a modal card): an Exposure field (view-exposure-stops, -20...20
   stops), a slider (view-exposure-slider, -8...8 stops on 260 pt, 16.25 pt a stop), Reset,
   Cancel and Done (view-exposure-done). It previews live and changes only how the window draws
   the samples. During a take the card sits inside the window's content at its top-right corner
   (DV-18), and a canvas point under a modal card is refused (take 1), so each beat presses Done
   (which keeps the exposure) before it points at the picture, and the second reopens the card.
3. The panorama (`"document": "panorama-fjord.doctored"`, the story's `open`; made by
   `make_panorama`): Load Files into Stack of photos/panorama-fjord/ "Fjord left.jpg" and "Fjord
   right.jpg", 1860 x 1880 crops of fjord-cliff.jpg (resized to 3000 x 2000) at (0, 40) and
   (1140, 80), the right one 12 % brighter and 6 % less saturated (ImageMagick -modulate 112,94),
   so both sit at the canvas's top left and the right frame covers the left.
   Edit > Auto-Blend Layers... (EditorViewController+AutoBlend.swift, AutoBlendSheetController):
   Method (auto-blend-method, Panorama preselected), Seamless Tones and Colours
   (auto-blend-seamless, on), Align first (auto-blend-align, off), Content-Aware Fill Transparent
   Areas (auto-blend-fill, off), Cancel and Apply (auto-blend-apply). Apply aligns, grows the
   canvas, gives each layer a mask, matches their tones across the seam and adds the filled
   picture as a third layer, one undo step ("Auto-Blend Layers").

Checked over MCP in a background instance of a renamed copy of the Release app (2026-12-06):
each RAW development of the 48 MP DNG took 3.1-5.7 s (8 GiB limit); auto_align_layers on the
brackets 2.6 s (two homographies: the 0 EV frame (28, -20) px, the +2 EV frame (71, -54) px and
0.6 degrees), canvas 2300 x 1725 -> 2371 x 1779, the double image gone; merge_layers_to_hdr on the
aligned stack 1.1 s with Align off, EVs estimated 0, 2.00 and 4.00, a 2371 x 1779 rgba32_float
document titled "Image"; rendered at exposure -2 the floodlit bricks keep their texture. The
same merge of the UNALIGNED stack with Align on took 3.5 s and estimated 0, 1.59 and 3.24 (the
estimate runs before the alignment), which is why the story aligns first. auto_blend_layers
panorama with Align first: 1.8 s (seamless) and 4.5 s with the fill; the canvas 1860 x 1880 ->
3000 x 1921, the seam's brightness step gone (gains 1.09 left, 0.90 right), and the 40 px
transparent strips at the top right and bottom left filled.

Every beat's runs parse in a background demo-driver instance (each with a bogus last step), and
`wait until` resolved the Layers rows, the eye and, after the blend, the mask thumbnail. A
beat's `document` (DV-22): "new" runs it and the later beats on the document the previous beat
opened (the merge), and a name from the story's `open` on that prepared document, opened behind
the first before the recording (its `make` makes it when missing); each gets its view and
demo_prepare before its first run. The driver opens an editor window that appears during a
take on the recorded window's frame, so the merge's window never shows where AppKit centres it.

Canvas points are in each document's own pixels: the brackets' 2300 x 1725 before the align and
2371 x 1779 after it (the canvas grows 54 px upward, so a point moves 54 px down), and the
panorama's 1860 x 1880 before the blend and 3000 x 1921 after it.
"""

import os
from pathlib import Path

VIDEOS = Path(os.environ.get("DR_DEMO_VIDEOS", "~/devel/doctored-videos")).expanduser()
PHOTOS = VIDEOS / "photos"
BRACKETS = ["courtyard -2 EV", "courtyard 0 EV", "courtyard +2 EV"]  # bottom first
FRAMES = ["Fjord left", "Fjord right"]

GHOST = (820, 690)        # the inflatable figure's face, doubled before the align
ALIGNED = (820, 744)      # the same face once the canvas has grown 54 px upward
WALL = (1250, 470)        # the floodlit bricks under the lamp, in the merged document
GARDEN = (400, 1260)      # the garden in the shadows, left, clear of the caption bar
SEAM = (1520, 640)        # the sky and the far shore across the panorama's overlap


def make_document(client, photo, out):
    """The brackets as layers, the upper two at half opacity (the story's `document`)."""
    folder = PHOTOS / "brackets-courtyard"
    made = client.call("load_files_into_stack", name="Courtyard brackets",
                       paths=[str(folder / f"{name}.tif") for name in BRACKETS])
    doc = made["document"]["id"]
    for index in (1, 2):
        client.call("set_layer_properties", document_id=doc, index=index, opacity=0.5)
    client.call("save_copy", document_id=doc, path=str(out))
    client.call("close_document", document_id=doc, discard_changes=True)


def make_panorama(client, out):
    """The two fjord frames as layers (the panorama beats' document)."""
    folder = PHOTOS / "panorama-fjord"
    made = client.call("load_files_into_stack", name="Fjord panorama",
                       paths=[str(folder / f"{name}.jpg") for name in FRAMES])
    doc = made["document"]["id"]
    client.call("save_copy", document_id=doc, path=str(out))
    client.call("close_document", document_id=doc, discard_changes=True)


def card(stage, title, footer, words, size=1000):
    """A dr-merge overlay centred across the 1920 x 1080 frame, in the 880 px above where a
    two-line caption starts; each step of its stage starts on one of the `words`."""
    height = size * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": size,
             "x": (1920 - size - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-merge", "props": props, "mark_words": words}


def select_layers(top, bottom):
    """A click on the top layer's row, then a Shift-click on the bottom one's: the range."""
    return [
        {"action": "click", "target": {"row": top}, "glide": 0.9, "settle": 0.2},
        {"action": "click", "target": {"row": bottom}, "modifiers": ["shift"], "glide": 0.5,
         "settle": 0.4, "chip": {"text": "⇧-click  ·  select the range"}},
    ]


def beats(width, height):
    """The app beats. The photo (the 0 EV bracket, 2300 x 1725) is the brackets document's size
    before the align; every point is that document's, the merge's or the panorama's own."""
    return [
        {
            "name": "Three exposures",
            "zoom": False,  # the whole courtyard, doubled
            "say": "Three handheld exposures, two stops apart. At half opacity, they don't line "
                   "up.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "don't line up", "lead": 0.4},
                {"action": "move", "target": {"canvas": list(GHOST)}, "glide": 1.1,
                 "settle": 0.3},
            ],
            "tail": 0.7,
        },
        {
            "name": "Auto-Align Layers",
            "zoom": False,  # the Layers panel at the right, then the sheet
            "say": "Select all three, and choose Edit, Auto-Align Layers.",
            "steps": [
                {"cue": "Select all three", "lead": 0.3},
                *select_layers(BRACKETS[2], BRACKETS[0]),
                {"cue": "Auto-Align Layers", "lead": 0.3},
                {"action": "menu", "path": ["Edit", "Auto-Align Layers…"], "settle": 0.2},
                {"action": "wait", "until": {"id": "auto-align-apply"}, "timeout": 10,
                 "expect": 0.4, "settle": 0.3},
            ],
            "tail": 0.3,
        },
        {
            "name": "Projection",
            "zoom": False,  # the sheet, then the whole courtyard
            "say": "Auto is chosen, and the bottom layer stays put. Apply, and they line up.",
            "steps": [
                {"cue": "Auto is chosen", "lead": 0.3},
                {"action": "move", "target": {"id": "auto-align-auto"}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"id": "auto-align-apply"}, "glide": 0.7,
                 "settle": 0.2},
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 2.8, "settle": 0.2},
                {"action": "move", "target": {"canvas": list(ALIGNED)}, "glide": 0.9,
                 "settle": 0.3},
            ],
            "tail": 1.3,
        },
        {
            "name": "Merge Layers to HDR",
            "zoom": False,  # the card opens over the window
            "say": "Then choose Layer, Merge Layers to HDR.",
            "steps": [
                {"cue": "Merge Layers to HDR", "lead": 0.3},
                {"action": "menu", "path": ["Layer", "Merge Layers to HDR…"], "settle": 0.2},
                {"action": "wait", "until": {"id": "merge-hdr-merge"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.4},
            ],
            "tail": 0.3,
        },
        {
            "name": "The exposures",
            "zoom": False,  # inside the card
            "say": "Each EV is estimated from the pixels. They're aligned, so turn Align off, "
                   "and merge.",
            "steps": [
                {"cue": "Each EV", "lead": 0.3},
                {"action": "move", "target": {"id": "merge-hdr-ev-2"}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "turn Align off", "lead": 0.3},
                {"action": "click", "target": {"id": "merge-hdr-align"}, "state": False,
                 "glide": 0.7, "settle": 0.3},
                {"cue": "and merge", "lead": 0.2},
                {"action": "click", "target": {"id": "merge-hdr-merge"}, "glide": 0.6,
                 "settle": 0.1},
                # Posts nothing: the merged document's window is key once it opens, and any
                # step that posts would bring this one back to the front.
                {"action": "wait", "until": "idle", "timeout": 30, "expect": 1.2, "settle": 0.1},
            ],
            # "Preparing 16-bit Display" stayed up for a moment after the job, and the beat's
            # late still landed on it (take 3); it now waits DocumentJobs.panelDelay (0.75 s)
            # before it shows. The hold is the tail, not a `wait {seconds}`:
            # a timed wait runs the front check and re-keyed the source window over the new
            # one for 1.2 s (take 4).
            "tail": 2.0,
        },
        {
            "name": "Exposure down",
            "document": "new",  # the merge's own window (DV-22)
            "zoom": False,  # the card over the window
            "say": "A new 32-bit document. In View, 32-bit Exposure, two stops down, the wall "
                   "keeps its bricks.",
            "steps": [
                {"action": "wait", "seconds": 0.2},
                {"cue": "32-bit Exposure", "lead": 0.3},
                {"action": "menu", "path": ["View", "32-bit Exposure…"], "settle": 0.2},
                {"action": "wait", "until": {"id": "view-exposure-slider"}, "timeout": 10,
                 "expect": 0.4, "settle": 0.2},
                {"cue": "two stops", "lead": 0.3},
                # -2.5 from 0 is about 41 pt of knob travel at 16.25 pt a stop.
                # The preview lands only once the drag ends (take 3: about 0.4 s after), so the
                # settle shows it around the card before Done.
                {"action": "slide", "target": {"id": "view-exposure-slider"}, "value": -2.5,
                 "seconds": 1.0, "glide": 0.7, "settle": 0.8},
                # The card sits in the window's top-right corner, and a canvas point under a
                # modal card is refused (DV-22): Done keeps the exposure and shows the whole
                # picture.
                {"action": "click", "target": {"id": "view-exposure-done"}, "glide": 0.6,
                 "settle": 0.3},
                {"cue": "the wall", "lead": 0.2},
                {"action": "move", "target": {"canvas": list(WALL)}, "glide": 0.8,
                 "settle": 0.3},
            ],
            "tail": 1.2,
        },
        {
            "name": "Exposure up",
            "zoom": False,
            "say": "Open it again: two stops up, the garden comes out of the dark.",
            "steps": [
                {"cue": "Open it again", "lead": 0.3},
                {"action": "menu", "path": ["View", "32-bit Exposure…"], "settle": 0.2},
                {"action": "wait", "until": {"id": "view-exposure-slider"}, "timeout": 10,
                 "expect": 0.4, "settle": 0.2},
                {"cue": "two stops up", "lead": 0.3},
                # From -2.5 to +2: about 73 pt. The garden is left of the card.
                {"action": "slide", "target": {"id": "view-exposure-slider"}, "value": 2.0,
                 "seconds": 1.0, "glide": 0.7, "settle": 0.8},
                {"action": "click", "target": {"id": "view-exposure-done"}, "glide": 0.6,
                 "settle": 0.3},
                {"cue": "the garden", "lead": 0.2},
                {"action": "move", "target": {"canvas": list(GARDEN)}, "glide": 0.8,
                 "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Auto-Blend Layers",
            "document": "panorama-fjord.doctored",  # the story's open, behind the first
            "zoom": False,
            "say": "Two frames of a fjord: select both, and choose Edit, Auto-Blend Layers.",
            "steps": [
                {"action": "wait", "seconds": 0.2},
                {"cue": "select both", "lead": 0.3},
                *select_layers(FRAMES[1], FRAMES[0]),
                {"cue": "Auto-Blend Layers", "lead": 0.3},
                {"action": "menu", "path": ["Edit", "Auto-Blend Layers…"], "settle": 0.2},
                {"action": "wait", "until": {"id": "auto-blend-apply"}, "timeout": 10,
                 "expect": 0.4, "settle": 0.3},
            ],
            "tail": 0.5,
        },
        {
            "name": "Panorama options",
            "zoom": False,  # inside the sheet
            "say": "Panorama, Align first, and Content-Aware Fill for the empty corners. Apply.",
            "steps": [
                {"cue": "Panorama", "lead": 0.3},
                {"action": "move", "target": {"id": "auto-blend-method"}, "glide": 0.7,
                 "settle": 0.1},
                {"cue": "Align first", "lead": 0.3},
                {"action": "click", "target": {"id": "auto-blend-align"}, "state": True,
                 "glide": 0.6, "settle": 0.2},
                {"cue": "Content-Aware Fill", "lead": 0.3},
                {"action": "click", "target": {"id": "auto-blend-fill"}, "state": True,
                 "glide": 0.5, "settle": 0.2},
                {"cue": "Apply", "lead": 0.2},
                {"action": "click", "target": {"id": "auto-blend-apply"}, "glide": 0.6,
                 "settle": 0.2},
                # About 4.5 s for the align, the seams and the fill (MCP, 3000 x 1921).
                {"action": "wait", "until": "idle", "timeout": 60, "expect": 5.0, "settle": 0.2,
                 "cut": {"keep": 1.5, "chip": ["SHORTENED", "Blending took {seconds:.0f} s"]}},
                # The canvas grew from 1860 x 1880 to 3000 x 1921: fit it to the window.
                # The beat is longer than its line, so its end is this settle's: hold the
                # blended panorama past the late still (take 4's landed on the progress panel).
                {"action": "key", "keys": "cmd+0", "settle": 0.8},
            ],
            "tail": 0.3,
        },
        {
            "name": "One picture",
            "zoom": False,  # keep the whole panorama in the picture
            "say": "One panorama: each frame has a mask, and the seam is gone.",
            "steps": [
                {"cue": "each frame has a mask", "lead": 0.3},
                {"action": "move", "target": {"mask": FRAMES[1]}, "glide": 0.9, "settle": 0.3},
                {"cue": "the seam", "lead": 0.3},
                {"action": "move", "target": {"canvas": list(SEAM)}, "glide": 0.9,
                 "settle": 0.3},
            ],
            "tail": 1.2,
        },
    ]


STORY = {
    "slug": "merge-hdr",
    "format": "long",
    "pages": ["auto-align-sheet"],  # public-docs/screens pages
    "photo": "brackets-courtyard/courtyard 0 EV.tif",  # the size; the owner's own RAW
    "document": "brackets-courtyard.doctored",  # what the take opens: the three brackets
    "make_document": make_document,
    # The other prepared document a beat moves to, opened behind the first before the take,
    # and how to make it when it is missing (DV-22).
    "open": [{"path": "panorama-fjord.doctored", "make": make_panorama}],
    "captions": True,
    "title": {
        "kicker": "COMBINE PHOTOS",
        "title": "Merge to HDR, Auto-Align and Auto-Blend",
        "subtitle": "Line up handheld frames, merge exposures, and blend a panorama.",
    },
    "intro": "Three ways to combine photos of one scene.",
    "explain": [
        {
            "name": "Auto-Align",
            "say": "Auto-Align matches the details of handheld frames and moves them onto the "
                   "bottom layer.",
            "overlays": [card("align", "EDIT  ▸  AUTO-ALIGN LAYERS",
                              "AUTO  ·  THE CANVAS GROWS TO HOLD THEM",
                              ["matches the details", "bottom layer"])],
            "tail": 1.6,  # the aligned frames come in on the line's last words: hold them
        },
        {
            "name": "Merge to HDR",
            "say": "Merge to HDR keeps the dark frame's highlights and the bright frame's "
                   "shadows in one 32-bit document.",
            "overlays": [card("hdr", "LAYER  ▸  MERGE LAYERS TO HDR",
                              "EV ESTIMATED FROM THE PIXELS  ·  32-BIT FLOAT",
                              ["highlights", "32-bit"])],
            "tail": 1.2,
        },
        {
            "name": "Auto-Blend",
            "say": "Auto-Blend masks each layer to hide the seam where frames overlap.",
            "overlays": [card("blend", "EDIT  ▸  AUTO-BLEND LAYERS",
                              "PANORAMA  ·  SEAMLESS TONES AND COLOURS",
                              ["masks each layer", "hide the seam"])],
            "tail": 0.8,
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Merge to HDR, Auto-Align and Auto-Blend, in Doctored."},
    "youtube": {
        "title": "Merge to HDR, Auto-Align and Auto-Blend in Doctored",
        "description": "Three handheld exposures of a night courtyard, two stops apart, line up "
                       "with Edit > Auto-Align Layers, then merge with Layer > Merge Layers to "
                       "HDR into a new 32-bit document whose view exposure brings back the "
                       "floodlit wall and the shadowed garden. Two overlapping frames of a fjord "
                       "become one panorama with Edit > Auto-Blend Layers: aligned, masked, "
                       "tone-matched and their empty corners filled.\n\nCourtyard: the "
                       "author's own photo. Fjord photo: Alexey Topolyanskiy on Unsplash.",
        "tags": ["Doctored", "photo editing", "HDR", "merge to HDR", "auto-align", "auto-blend",
                 "panorama", "exposure bracketing", "macOS"],
    },
}
