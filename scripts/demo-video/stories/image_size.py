"""Image Size and Canvas Size, as a quick tip: scale a photo to 25 % of each side, add an even
white border around it with Canvas Size's Extension color, then add room below it with the top
anchor (issue #90).

No explainer graphic: the two dialogs say what they do. Image > Image Size...
(EditorViewController.resizeImage, ImageSizeSheetController) opens on the document's pixels
with Dimensions Pixels, Lock aspect ratio and Resample on and the Lanczos3 filter; its controls
carry identifiers (`image-size-unit`, a pop-up; `image-size-width`, `image-size-height`,
`image-size-lock`, `image-size-apply`). Percent is against the pixels when the sheet opened, and
with the lock on a typed width carries the height (ImageSizeDimensions.resolve); the Result
size line follows every keystroke (`controlTextDidChange`). Apply is one Image Size step. A
change of canvas size refits the view (EditorViewController.imageDidChange, `zoomToFit`), so
the quarter-size photo fills the canvas as the full one did, and the status bar's dimensions
(`status-dims`) are what show the change.

Image > Canvas Size... (showCanvasSize, CanvasSizeSheetController.swift) has Width
(`canvas-size-width`), Height (`canvas-size-height`), the 3 x 3 Anchor grid and Apply
(`canvas-size-apply`). The grid's cells show glyphs that move with the anchor (AnchorGridView:
the anchor is "●", the cells around it arrows pointing away from it), so a step aims at a cell by
its identifier, `canvas-size-anchor-<name>` with the `canvas_size` tool's anchor names
(CanvasAnchorCell): the centre is `{"id": "canvas-size-anchor-center"}` and the top-middle cell
`{"id": "canvas-size-anchor-top"}`, whatever glyph each shows.
A new sheet opens on the centre anchor, with Extension color (`canvas-size-color`,
CanvasSizeColor.swift) on Transparent. Any other choice pads an opaque Background, which a photo
opened from a JPEG is, with that colour in the same Canvas Size step; every other layer's new area
stays transparent, as the note under the pop-up says ("Fills the Background layer only."). Each
sheet starts on Transparent again, so both Canvas Size beats choose White.

Until 2026-12-27 the story left the new room transparent and put a white Solid Color fill layer
behind the photo; Extension color (2417c4c1) makes the border in one step.

The photo is hay-baler.jpg (Vladimir Kudinov on Unsplash, picsum 729), 4500 x 3000: a hay field
under a pale overcast sky, a red baler drawn by two black horses at the middle right, a round
bale and two people at the left. Checked over MCP in a background instance of a renamed copy of
the Release app, 2026-12-06 (image_size, canvas_size, add_fill_layer, arrange_layer, render,
get_view): 25 % is 1125 x 750 (0.14 s with Lanczos3); 300 px more each way with the centre
anchor is 1425 x 1050 with a 150 px border (0.01 s); 300 px more height with the top anchor is
1425 x 1350, the photo still 150 px from the top and 450 px of white below it.

Every canvas change refits the view, so the story stays at the fit.

Canvas points are in the canvas's own pixels at each beat (the photo's quarter, then the
border), so the story derives them from the photo's size.
"""

PERCENT = 25   # Image Size: a quarter of each side
BORDER = 300   # Canvas Size: pixels added to each dimension (half on each side, centred)
BELOW = 300    # the second Canvas Size: more height, all of it below with the top anchor
# The app beats' captions sit lower and narrower than the Caption preset (0, 410; 1536 wide),
# as Crop's do: the preset's bar covered the bottom border; x -40 keeps it clear of the
# status bar's dimensions at the left and of the Layers panel's buttons.
CAPTION = {"x": -40, "y": 462, "width": 1060}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (hay-baler.jpg is 4500 x 3000)."""
    small_w, small_h = round(width * PERCENT / 100), round(height * PERCENT / 100)
    framed_w, framed_h = small_w + BORDER, small_h + BORDER
    tall_h = framed_h + BELOW

    return [
        {
            "name": "Scale to 25 percent",
            "zoom": False,  # the sheet opens in the beat
            # The sheet's Current size reads the photo's 4500 x 3000 px as the line starts.
            "say": f"In Image Size, set Dimensions to Percent and type {PERCENT}. Lock aspect "
                   f"ratio keeps the height in step. Apply resamples to {small_w} by "
                   f"{small_h}.",
            "steps": [
                # Off the middle first: take 1's pointer rested where the sheet opened, over
                # its Height field and Result size line, and an empty glass panel stood over
                # the sheet's lower right until the first typed key.
                {"action": "move", "target": {"canvas": [round(width * 0.11),
                                                         round(height * 0.13)]},
                 "glide": 0.6, "settle": 0.1},
                {"action": "menu", "path": ["Image", "Image Size…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "image-size-unit"}, "timeout": 10,
                 "settle": 0.3},
                {"cue": "set Dimensions", "lead": 0.4},
                {"action": "choose", "target": {"id": "image-size-unit"}, "item": "Percent",
                 "glide": 1.0, "settle": 0.4},
                # The click leaves the caret after "100": select it, then type.
                {"cue": f"type {PERCENT}", "lead": 0.5},
                {"action": "click", "target": {"id": "image-size-width"}, "glide": 0.8,
                 "settle": 0.15},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": str(PERCENT), "rate": 6, "settle": 0.3},
                {"cue": "Lock aspect ratio", "lead": 0.3},
                {"action": "move", "target": {"id": "image-size-lock"}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "height in step", "lead": 0.3},
                {"action": "move", "target": {"id": "image-size-height"}, "glide": 0.7,
                 "settle": 0.3},
                {"cue": "Apply resamples", "lead": 0.3},
                {"action": "click", "target": {"id": "image-size-apply"}, "glide": 0.9,
                 "settle": 0.5},
                # The view refits, so the status bar is what shows the new size; the tip
                # rests under the numbers, the arrow below them.
                {"cue": f"to {small_w}", "lead": 0.4},
                {"action": "move", "target": {"id": "status-dims", "at": [0.3, 1.0]},
                 "glide": 1.1, "settle": 0.3},
            ],
            "tail": 2.0,
            "caption": CAPTION,
        },
        {
            "name": "A white border",
            "zoom": False,  # the sheet, then the whole canvas
            "say": f"In Canvas Size, add {BORDER} pixels each way. The middle anchor keeps the "
                   "photo centred. Set Extension color to White, and Apply: a white border in one "
                   "step.",
            "steps": [
                {"action": "wait", "seconds": 0.2},
                {"action": "menu", "path": ["Image", "Canvas Size…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "canvas-size-width"}, "timeout": 10,
                 "settle": 0.2},
                {"cue": f"add {BORDER}", "lead": 0.5},
                {"action": "click", "target": {"id": "canvas-size-width"}, "glide": 0.9,
                 "settle": 0.15},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": str(framed_w), "rate": 10, "settle": 0.15},
                {"action": "click", "target": {"id": "canvas-size-height"}, "glide": 0.4,
                 "settle": 0.15},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": str(framed_h), "rate": 10, "settle": 0.2},
                {"cue": "middle anchor", "lead": 0.3},
                {"action": "move", "target": {"id": "canvas-size-anchor-center"}, "glide": 0.7,
                 "settle": 0.3},
                {"cue": "Set Extension color", "lead": 0.4},
                {"action": "choose", "target": {"id": "canvas-size-color"}, "item": "White",
                 "glide": 0.8, "settle": 0.4},
                # The canvas refits on Apply (about 0.6), the border white all round.
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"id": "canvas-size-apply"}, "glide": 0.7,
                 "settle": 0.3},
            ],
            "tail": 2.0,
            "caption": CAPTION,
        },
        {
            "name": "Room below",
            "zoom": False,  # the sheet, then the whole canvas
            "say": f"Canvas Size again, with the top anchor: {BELOW} more pixels of height all "
                   "go below. White again, and there's room for a caption.",
            "steps": [
                {"action": "wait", "seconds": 0.2},
                {"action": "menu", "path": ["Image", "Canvas Size…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "canvas-size-height"}, "timeout": 10,
                 "settle": 0.2},
                # A new sheet opens on the centre anchor; the top-middle cell is the top anchor.
                {"cue": "the top anchor", "lead": 0.4},
                {"action": "click", "target": {"id": "canvas-size-anchor-top"}, "glide": 0.7,
                 "settle": 0.3},
                {"cue": f"{BELOW} more pixels", "lead": 0.4},
                {"action": "click", "target": {"id": "canvas-size-height"}, "glide": 0.5,
                 "settle": 0.15},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": str(tall_h), "rate": 10, "settle": 0.2},
                {"cue": "White again", "lead": 0.4},
                {"action": "choose", "target": {"id": "canvas-size-color"}, "item": "White",
                 "glide": 0.6, "settle": 0.3},
                {"action": "click", "target": {"id": "canvas-size-apply"}, "glide": 0.6,
                 "settle": 0.4},
                {"cue": "room for a caption", "lead": 0.2},
                {"action": "move", "target": {"canvas": [framed_w // 2, tall_h - BELOW // 2]},
                 "glide": 0.8, "settle": 0.2},
            ],
            "tail": 2.2,
            "caption": CAPTION,
        },
    ]


STORY = {
    "slug": "image-size",
    "format": "short",
    "pages": ["image-size", "canvas-size"],  # the public-docs/screens pages it belongs on
    "photo": "hay-baler.jpg",
    "captions": True,
    # Fit throughout: every canvas size change refits the view.
    "title": {
        "kicker": "IMAGE",
        "title": "Image Size and Canvas Size",
        "subtitle": "Scale the pixels, or add room around them.",
    },
    "intro": "Image Size scales the pixels. Canvas Size adds room around them.",
    "explain": [],  # a quick tip: the title goes straight to the app
    "beats": beats,
    "outro": {"say": "That's Image Size and Canvas Size, in Doctored."},
    "youtube": {
        "title": "Image Size and Canvas Size in Doctored",
        "description": "A quick tip: Image Size scales a photo's pixels and Canvas Size adds "
                       "room around them. Set Dimensions to Percent to scale by a share, with "
                       "Lock aspect ratio keeping the height in step. Canvas Size's anchor "
                       "says where the photo stays: the middle for an even border, the top for "
                       "room below it. The new room is transparent by default; Extension "
                       "color fills it on a Background layer, here with White."
                       "\n\nPhoto: Vladimir Kudinov on Unsplash.",
        "tags": ["Doctored", "photo editing", "image size", "canvas size", "resize",
                 "border", "macOS"],
    },
}
