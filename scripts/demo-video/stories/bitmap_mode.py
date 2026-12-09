"""Bitmap mode: a photo turned to Grayscale, then to black and white pixels, first with Diffusion
Dither and then, after Undo, with a coarse Halftone Screen. A short quick tip (issue #90).

The explainer draws one grey ramp three ways (graphics/dr-bitmap.js: the Grayscale ramp, the
same ramp in black and white as the method's own Sierra Lite diffusion scatters it, then as round
halftone dots on a 45-degree grid); the app beats then do it in Doctored through the demo driver.

Image > Mode > Bitmap... (EditorViewController.convertToBitmapMode) converts only an 8-bit
Grayscale document (BitmapDocument.sourceRefusal; validateCmykModeItem disables the item on an
RGB one), so the first beat is Image > Mode > Grayscale (convertToGrayscaleMode). On an RGB
document that asks "Discard color information?" with Discard and Cancel, an app-modal NSAlert
(runModal), so the story launches with `"alerts": "show"` and the run clicks Discard itself (the
default, record, would answer it unseen); Discard converts at once into the working Gray (Dot
Gain 20%), one undo step, Convert to Grayscale. Bitmap... opens BitmapModeSheetController (the
take's dialog log: 420 x 536 pt, under the 720 pt content and centred in the window; with
its Cell size row it is 534 pt, and 591 pt while the caution shows, measured 2026-12-08):
Input (the document's 72 Pixels/Inch, a label), Output (`bitmap-mode-output`, 72, with
`bitmap-mode-unit`, Pixels/Inch), Method (`bitmap-mode-method`, Diffusion Dither by default),
Frequency (`bitmap-mode-frequency`, 53, with `bitmap-mode-line-unit`, Lines/Inch), Cell size
(`bitmap-mode-cell`, a label: Output / Frequency in pixels, 1.4 px here), Angle
(`bitmap-mode-angle`, 45), Shape (`bitmap-mode-shape`, Round) and Pattern (`bitmap-mode-pattern`,
Checkerboard); the halftone rows are greyed until Method is Halftone Screen (methodChanged).
Output left at the document's own value sends no resolution, so every pixel is kept. Apply asks
the core's plan, then converts (commitBitmap, one undo step, Convert to Bitmap); the sheet is
made afresh each time, so the second opening starts on Diffusion Dither and 53 again. Cmd-Z
in a Bitmap document undoes the conversion back to Grayscale. The Zoom tool (Z) steps the
zoom ladder (0.5, 0.67, 1, 1.5) keeping the clicked point under the pointer
(EditorViewController.zoomStep), and Cmd-minus steps back down it about the view's centre.

Every run after the Grayscale beat is on a colour-mode document. `demo_run` and `demo_prepare`
were refused there ("demo_run is unavailable in a Grayscale document: Doctored offers it on RGB
documents only.", and the Bitmap form, measured in a background instance 2026-12-06); since
DV-23 every colour mode answers them before its own table (`.everyMode`: they mirror no UI path,
their events are the UI's own, and the UI's mode gates still apply to them).

The photo is coffee-cup-1500.jpg: Carli Jean's coffee cup (coffee-cup.jpg, Unsplash) resized to
1500 x 1000 at 72 ppi. At zoom 0.5 (`view`) the whole photo shows (750 x 500 pt, as Crop's
1500 x 1000 photo does at this content) and each image pixel is one device pixel, so the 1-bit
dots are drawn without resampling. The cup and saucer sit at the left (the cup's rim about x
266-690, y 206-436; the latte art's centre near (475, 322)), the brass bell at about (980, 340),
the white receipts on their spike at about x 880-1480, y 300-700, dark wood below, a dark blurred
background above. Checked over MCP in a background instance of a renamed copy of the Release
app, 2026-12-06 (convert_mode, undo, render at 1:1): Grayscale takes 0.15-0.3 s, Bitmap 0.06 s
(Diffusion) and 0.12 s (Halftone), Undo 0.03 s, so no progress panel shows and no wait is cut.
- Diffusion Dither in a half-size render reads as a fine grey grain, and at 1:1 as single black
  and white pixels; the Zoom tool's three clicks on the latte (to 1.5, three device pixels an
  image pixel, about 2.3 pixels of the 1080p cut) are there to show them.
- Halftone Screen at the sheet's 53 lines per inch on a 72 ppi photo draws no halftone (a cell
  of 1.4 px: the screen beats against the pixel grid into checkered blobs; the sheet shows Cell
  size 1.4 px and, once Halftone Screen is chosen, a caution under the rows until the cell is
  4 px or more), so the story sets
  Frequency 6: 12 px cells, 125 across the photo, bold round dots at 0.5 and 18 pt dots at 1.5.
  8 and 10 lines per inch kept more of the latte art, but 8 drew a fine moire in a half-size
  render.
- A different Output (300) resamples first and took 3.0 s; the story leaves Output alone.

Layout: the default 1280 x 720 pt content (the sheet is at most 591 pt tall), every beat with
"zoom": False (two beats are in the sheet, and the canvas's own zoom is the point of the others).
Captions sit lower and narrower than the preset, as Crop's do at this photo size and zoom.

Takes (2026-12-07): take 1 was spoiled by input; take 2 ran clean but showed the sheet's old
note, which named another editor and test provenance, so the note now describes each method by
its look and take 3 is the cut: 56.7 s at -14.0 LUFS, peaks -1.8 dBTP, no limiting, history
Initial State > Convert to Grayscale > Convert to Bitmap.
"""

CUP = (475, 322)        # the latte art's centre: the Zoom tool's clicks keep it under the pointer
RIM = (475, 446)        # the front of the cup's rim, between the dark cup and the pale latte
RECEIPTS = (1180, 520)  # the receipts, right of the sheet, where the pointer waits
FREQUENCY = 6           # lines per inch: 12 px cells at 72 ppi
# As Crop's at the same photo size and zoom: under the photo, clear of the Layers panel's foot.
CAPTION = {"x": -40, "y": 462, "width": 1060}
SIZE = 1000


def card(title, footer, words):
    """A dr-bitmap overlay, centred across the 1920 x 1080 frame and in the 880 px above where
    a two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall. The dither
    row and the halftone row wipe in as the narration speaks `words` (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": "dots", "title": title, "footer": footer, "size": SIZE,
             "x": (1920 - SIZE - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-bitmap", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (coffee-cup-1500.jpg is 1500 x 1000);
    the points are designed in that photo's pixels and scaled to this one."""
    def at(point):
        return [round(point[0] * width / 1500), round(point[1] * height / 1000)]

    cup, rim, receipts = at(CUP), at(RIM), at(RECEIPTS)
    return [
        {
            "name": "Grayscale first",
            "zoom": False,  # keep the whole photo in the picture
            "say": "Bitmap starts from Grayscale. Choose Image, Mode, Grayscale, and discard the "
                   "colour.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": cup}, "glide": 1.0, "settle": 0.2},
                {"cue": "Image, Mode, Grayscale", "lead": 0.3},
                # The alert is app-modal (runModal); the run centres it over the window if
                # AppKit put it past an edge (DV-21).
                {"action": "menu", "path": ["Image", "Mode", "Grayscale"], "settle": 0.3},
                {"action": "wait", "until": {"button": "Discard"}, "timeout": 10, "expect": 0.3,
                 "settle": 0.2},
                {"action": "move", "target": {"button": "Discard"}, "glide": 0.8, "settle": 0.2},
                {"cue": "discard the colour", "lead": 0.2},
                {"action": "click", "target": {"button": "Discard"}, "settle": 0.4},
                {"action": "move", "target": {"canvas": receipts}, "glide": 0.9, "settle": 0.3},
            ],
            "caption": CAPTION,
            # The grey photo holds through this and the next line's first words, to its menu.
            "tail": 1.6,
        },
        {
            "name": "Diffusion Dither",
            "zoom": False,  # in the sheet, then the canvas's own zoom
            # Output (the photo's own 72 pixels per inch) is left alone and goes unspoken: the
            # short format has no room for it, and the same value keeps every pixel.
            "say": "Now Image, Mode, Bitmap. The method is Diffusion Dither. Apply, and zoom in: "
                   "every pixel is black or white.",
            "steps": [
                {"cue": "Image, Mode, Bitmap", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Mode", "Bitmap…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "bitmap-mode-method"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.2},
                {"cue": "Diffusion Dither", "lead": 0.4},
                {"action": "move", "target": {"id": "bitmap-mode-method"}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.7, "settle": 0.3},
                {"action": "move", "target": {"canvas": cup}, "glide": 0.8, "settle": 0.2},
                # Three steps of the ladder (0.5, 0.67, 1, 1.5), the latte held under the
                # pointer: three device pixels an image pixel.
                {"cue": "zoom in", "lead": 0.3},
                {"action": "key", "keys": "z", "settle": 0.2,
                 "chip": {"text": "Z  ·  Zoom tool: click to zoom in"}},
                {"action": "click", "target": {"canvas": cup}, "settle": 0.35},
                {"action": "click", "target": {"canvas": cup}, "settle": 0.35},
                {"action": "click", "target": {"canvas": cup}, "settle": 0.5},
            ],
            "caption": CAPTION,
            "tail": 2.2,  # hold the dither's black and white pixels
        },
        {
            "name": "Halftone Screen",
            "zoom": False,  # in the sheet
            "say": "Undo, and open Bitmap again. Choose Halftone Screen, set Frequency to 6, and "
                   "click Apply.",
            "steps": [
                {"cue": "Undo", "lead": 0.2},
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: back to Grayscale"}},
                {"cue": "open Bitmap again", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Mode", "Bitmap…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "bitmap-mode-method"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.2},
                {"cue": "Choose Halftone Screen", "lead": 0.3},
                {"action": "choose", "target": {"id": "bitmap-mode-method"},
                 "item": "Halftone Screen", "glide": 0.6, "settle": 0.3},
                # The sheet is made afresh: the field reads 53, its caret after it on a click.
                {"cue": "set Frequency", "lead": 0.3},
                {"action": "click", "target": {"id": "bitmap-mode-frequency"}, "glide": 0.5,
                 "settle": 0.15},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": str(FREQUENCY), "rate": 6, "settle": 0.2},
                # Never Return in the sheet's field (DV-15): Apply is clicked.
                {"cue": "click Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.6, "settle": 0.3},
                {"action": "move", "target": {"canvas": cup}, "glide": 0.6, "settle": 0.2},
            ],
            "caption": CAPTION,
            "tail": 2.2,  # hold the 18 pt dots over the latte
        },
        {
            "name": "The whole photo",
            "zoom": False,  # the canvas's own zoom
            "say": "Each dot grows with the darkness under it. Zoom out for the whole photo.",
            "steps": [
                # Down to the front of the cup's rim, where the dots shrink from the dark cup
                # into the pale latte.
                {"action": "move", "target": {"canvas": rim}, "glide": 0.9, "settle": 0.3},
                {"cue": "Zoom out", "lead": 0.3},
                # Down the ladder about the view's centre (1.5, 1, 0.67, 0.5): the whole photo,
                # one device pixel an image pixel, as it opened.
                {"action": "key", "keys": "cmd+-", "settle": 0.35,
                 "chip": {"text": "⌘−  ·  Zoom Out"}},
                {"action": "key", "keys": "cmd+-", "settle": 0.35},
                {"action": "key", "keys": "cmd+-", "settle": 0.4},
                {"action": "move", "target": {"canvas": receipts}, "glide": 0.9, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 2.3,  # the halftone photo holds before the outro card crosses it
        },
    ]


STORY = {
    "slug": "bitmap-mode",
    "format": "short",
    "pages": ["bitmap-mode"],  # the public-docs/screens pages it belongs on
    "photo": "coffee-cup-1500.jpg",
    "captions": True,
    "alerts": "show",       # Grayscale's "Discard color information?" waits for the run's click
    "view": {"zoom": 0.5},  # the whole photo, one device pixel an image pixel
    "title": {
        "kicker": "COLOUR MODES",
        "title": "Bitmap Mode",
        "subtitle": "Black and white pixels, dithered or screened.",
    },
    "intro": "Bitmap mode makes a photo pure black and white.",
    "explain": [
        {
            "name": "Black or white",
            "say": "Every pixel is black or white. Diffusion Dither scatters them; Halftone "
                   "Screen makes dots.",
            "overlays": [card("BITMAP: ONE BIT A PIXEL",
                              "IMAGE  ▸  MODE  ▸  GRAYSCALE, THEN BITMAP…",
                              ["Diffusion Dither", "Halftone Screen"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Bitmap mode, in Doctored."},
    "youtube": {
        "title": "Bitmap mode: dither and halftone a photo in Doctored",
        "description": "A quick tip: Bitmap mode turns a photo into pure black and white "
                       "pixels. Convert to Grayscale first (Image > Mode > Grayscale), then "
                       "choose Image > Mode > Bitmap... Diffusion Dither scatters the pixels; "
                       "Halftone Screen gathers them into round dots, and a low Frequency makes "
                       "them big.\n\nPhoto: Carli Jean on Unsplash.",
        "tags": ["Doctored", "photo editing", "bitmap", "halftone", "dither",
                 "black and white", "macOS"],
    },
}
