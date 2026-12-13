"""Indexed Color: a skatepark at sunset converted to an Adaptive palette of eight colours, first
with no dither (flat bands, a poster) and then, from the same palette, with Diffusion (the
sunset smooth again, dot by dot), and the Color Table turning two of its entries orange and blue.
A short quick tip (issue #90).

No explainer graphic: the Color Table beat's line says what an entry is, and the canvas shows it.

Image > Mode > Indexed Color... (EditorViewController.convertToIndexedMode) opens
IndexedModeSheetController (420 x 562 pt with its shortened note, measured in take 2; 579 pt
before; inside the 720 pt content; 590 pt with its Preview row, measured 2026-12-08). It opens
on the last Apply's settings this session (IndexedModeSheetController.lastSettings, so the
story relaunches for each attempt), and at first on Palette Uniform, Colors 256 (focused, its
text selected), Forced None, Transparency on, Matte None, Dither Diffusion at 75 % and Preserve
Exact Colors off; its Preview box `indexed-mode-preview` is on, drawing the conversion on the
canvas as the settings change (a typed Colors value included), so beat 2's reopened sheet puts
the poster back on the canvas at once. Its pop-ups are `indexed-mode-palette` (eight palettes,
"Adaptive (median cut)" and "Previous" among them) and `indexed-mode-dither` ("None",
"Diffusion"), the Colors field `indexed-mode-colors` (clamped 2-256) and Apply
`indexed-mode-apply`.
Apply converts the one-layer photo as one undo step (commitIndexed, CmykModeConversion's indexed
arm) and notes its palette as Previous (IndexedPalettes.notePrevious, process-wide, kept
through Undo). Previous sends that table as a Custom palette, shows its count in Colors and
disables Colors and Forced. Image > Mode > Color Table...
(EditorViewController.showColorTable, enabled only on an Indexed document) opens
ColorTableSheetController (about 420 x 340 pt with one row of swatches): the swatch grid
`color-table-swatches` (ColorTableSwatchView, 16 cells of 22 pt a row; a click selects an
entry and the well shows it), the Color well `color-table-color` (a PickerColorWell: its click
opens the Color Picker over the dialog, so the story uses a `pick` step that sets the well and
sends its action, DV-23) beside the entry's index and codes, Transparent (each item with its
swatch), Load... and Save..., and OK `color-table-ok`. Each edit previews on the canvas
(ColorTablePreview); OK commits the table as one undo step (IndexedColorTableEdit): every pixel
keeps its index and takes its entry's new colour.

The photo is skatepark-sunset-2000.jpg (Matteo Paganelli on Unsplash), skatepark-sunset.jpg
resized to 2000 x 1333 so the fitted canvas draws close to one image pixel per device pixel and
Diffusion's dots survive into the recording: a skater over a concrete bowl against the low sun
(about x 900, y 430), a warm glow band across the horizon (y about 370-530), a pale cloud bank
above it (y about 90-230), a grey sky at the top corners and dark bowls below (y 600-1333).
Checked over MCP in a background instance of a tagged renamed copy of the Release app,
2026-12-12, under Adaptive's current split order (the box of the largest count × widest range
first; convert_mode indexed, get_color_table, set_color_table, sample_pixel, undo, render):
- Adaptive, 8 colours, Dither None: a flat poster, every band of the sky and the bowls showing.
  The table is, in order, (13, 14, 20), (135, 94, 70) the lit concrete and the far hills,
  (177, 182, 184) the light grey sky, (208, 182, 139) the warm glow, (51, 54, 62),
  (235, 221, 200) the clouds and sun, (31, 29, 33), (132, 124, 122) the darker top corners and
  the bowls' midtones. GLOW samples entry 3 and SKY entry 2 (the top-right corner at
  (1850, 60), the former SKY, is entry 7). Adaptive 8 with Diffusion gives the same table. The
  swatch fractions below hold for this file and this split order only.
- Undo, then Previous with Diffusion: the same eight entries, and the sunset looks smooth (and
  paler: no entry is blue or orange) at the fitted size; at 1:1 the glow and the clouds show
  the scattered dots.
- Color Table entry 3 to #FA8C32 and entry 2 to #5096DC: an orange glow band (and orange on the
  cloud edges) under a blue sky, the top corners staying grey.
- The sheet's preview in beat 1, at the video's scale: Uniform 256 with Diffusion (the opening
  settings) is close to the photo; typing 8 gives Uniform's eight cube corners with Diffusion, a
  more saturated, faintly grainy photo; Adaptive turns it pale; Dither None makes the poster
  before Apply. Each shows on the canvas strips beside the sheet.
- Each conversion took 0.14-0.36 s and each table edit about 0.1 s, so every result is on the
  next frame or two; `wait {until: "idle"}` follows Apply and OK.
- On the 5000 x 3333 red-umbrella.jpg an 8-entry Adaptive palette had five near-identical dark
  teals and no red under the former split order; the split order now weighs each box's colour
  range, so a distinct colour covering a large area keeps an entry (not re-measured on that
  photo). The sunset keeps its warm and cool entries apart.

Layout: the default 1280 x 720 pt content, the photo fitted. Both sheets are centred over the
canvas, so the sheet beats take "zoom": False: each preview shows on the canvas beside and
above the sheet (dimmed behind it), and the whole result once it closes. In the old take the
Color Table sheet covered about x 790-1760 and y 190-1000 of the photo, so its two edits show as
they are picked on the glow band's left end and on the sky above and left of the sheet; SKY,
where the pointer ends after OK, is under the sheet's place. The swatch
grid is 352 pt wide when it keeps its intrinsic width; the fractions aim at the middle of a 22 pt
cell, and a grid stretched to the sheet's 372 pt content width still lands in the same cells.

Canvas points are designed in the 2000 x 1333 photo's pixels and scaled to the photo given.

Takes (2026-12-07, Release app). Take 1 chose Adaptive while Colors held its selected "256": a
blank glass panel (about 330 x 263 pt) stood at the field's bottom-right corner until "8" was
typed, so beat 1 now types Colors first. Take 1 also showed a progress panel for a frame after
Apply ("Preparing Converted Preview") and after OK ("Preparing Indexed Color Display"), and the
near-black entry 4 as a gap in the swatch grid; the app now edges every swatch, and each job
shows one panel ("Converting to Indexed Color", "Color Table"), revealed only past
DocumentJobs.panelDelay (0.75 s) from the job's start. Take 2 (its second attempt; input spoiled the
first) is the cut: 57.8 s at -14.0 LUFS, peaks -1.9 dBTP, no limiting, the history Initial State
-> Convert to Indexed Color -> Color Table, no dialog overflow.

Retake (prepared 2026-12-12). The 2026-12-07 cut said "Keep Diffusion", because each opening of
the sheet then went back to Diffusion; it showed no preview while either sheet was open, and its
swatch fractions aimed at the former split order's entries 5 and 3. Now beat 2's line says the
sheet keeps the last settings and chooses Diffusion, both sheets preview on the canvas, the
swatches aim at entries 3 and 2, and the story relaunches for each attempt. Its first take
(2026-12-12) ran clean in one attempt, 59.7 s at -14.0 LUFS, both sheets previewing and no
progress panel shown. Only Previous landed late in its line (0.8 s in, after the beat's middle
still), so its cue now leads by 1.0 s. Retake 2 (2026-12-12, two takes): with that lead Previous
shows about 0.1 s into its sentence; its first take's late still of beat 2 caught the frame
before the conversion landed (RGB, Background), so Choose Diffusion and Apply now lead by 0.5 s.
Its second take is the cut: 59.6 s at -14.0 LUFS, peaks -1.9 dBTP, no limiting, Diffusion on its
word, the converted document held about 0.6 s before beat 3.
"""

GLOW = (290, 460)      # the warm glow band left of the sun (entry 3)
SKY = (1600, 300)      # the light grey sky right of the sun, under the clouds (entry 2)
DOTS_A = (720, 470)    # the glow left of the sun: Diffusion's dots, where the focus centres
DOTS_B = (1120, 470)   # the glow right of the sun
ORANGE = "FA8C32"      # entry 3, the glow
BLUE = "5096DC"        # entry 2, the light grey sky
# The Color Table's swatches, fractions of the grid's 352 x 22 pt from its top left: the middle
# of cell 3 (the glow, x 66-88) and of cell 2 (the light grey sky, x 44-66).
GLOW_SWATCH = {"id": "color-table-swatches", "at": [0.219, 0.5]}
SKY_SWATCH = {"id": "color-table-swatches", "at": [0.156, 0.5]}
# The caption over the Layers panel, right of the Indexed Color sheet (1080-line units from the
# frame's centre; the sheet's right edge is about +313, the panel's left about +505).
CAPTION_BESIDE_SHEET = {"x": 680, "y": 150, "width": 520}
PALETTE = {"id": "indexed-mode-palette"}
DITHER = {"id": "indexed-mode-dither"}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (skatepark-sunset-2000.jpg is 2000 x
    1333)."""
    def at(point):
        return [round(point[0] * width / 2000), round(point[1] * height / 1333)]

    def menu(item):
        return {"action": "menu", "path": ["Image", "Mode", item], "settle": 0.3}

    def apply():
        return [
            {"action": "click", "target": {"id": "indexed-mode-apply"}, "glide": 0.6,
             "settle": 0.2},
            {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.5, "settle": 0.2},
        ]

    return [
        {
            "name": "Eight flat colours",
            "zoom": False,  # the sheet opens in this beat, and the result is the whole photo
            # Right of the sheet, over the Layers panel: the 590 pt sheet's button row reaches
            # the caption bar's place (the 562 pt sheet's border already touched it).
            "caption": CAPTION_BESIDE_SHEET,
            "say": "Choose Image, Mode, Indexed Color. Set Colors to 8. Adaptive picks those "
                   "eight from the photo. Dither None, and Apply. Eight flat colours: a poster.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"cue": "Indexed Color", "lead": 0.2},
                menu("Indexed Color…"),
                {"action": "wait", "until": PALETTE, "timeout": 10, "expect": 0.5,
                 "settle": 0.3},
                # Colors before Palette: the sheet opens with Colors focused and "256" selected,
                # and take 1's Adaptive choose there brought up a blank system panel beside the
                # field until a key was typed. Typed first, the field holds a caret, not a
                # selection, when the palette changes.
                {"cue": "Colors to 8", "lead": 0.4},
                {"action": "click", "target": {"id": "indexed-mode-colors"}, "glide": 0.6,
                 "settle": 0.15},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": "8", "rate": 6, "settle": 0.3},
                {"cue": "Adaptive picks", "lead": 0.3},
                {"action": "choose", "target": PALETTE, "item": "Adaptive (median cut)",
                 "glide": 0.8, "settle": 0.3,
                 "chip": {"label": "PALETTE", "text": "Adaptive (median cut)"}},
                {"cue": "Dither None", "lead": 0.3},
                {"action": "choose", "target": DITHER, "item": "None", "glide": 0.6,
                 "settle": 0.3, "chip": {"label": "DITHER", "text": "None"}},
                {"cue": "and Apply", "lead": 0.3},
                *apply(),
                # Off the sheet's place to the glow's flat bands as the line names them.
                {"cue": "Eight flat colours", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(GLOW)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 1.6,  # the poster, held before Undo
        },
        {
            "name": "Previous, with Diffusion",
            "zoom": False,  # in the sheet again
            "caption": CAPTION_BESIDE_SHEET,
            "say": "Undo, and open it again: it keeps the last settings. Previous reuses those "
                   "eight colours. Choose Diffusion, and Apply.",
            "steps": [
                # The beat's first word: no cue, so the key goes with the line's start.
                {"action": "key", "keys": "cmd+z", "settle": 0.3,
                 "chip": {"text": "⌘Z  ·  Undo: the photo again"}},
                {"cue": "open it again", "lead": 0.2},
                menu("Indexed Color…"),
                {"action": "wait", "until": PALETTE, "timeout": 10, "expect": 0.5,
                 "settle": 0.3},
                # A choose lands about 1.1 s after it starts (the glide, then the item): with
                # lead 0.3 Previous showed 0.8 s into its sentence, after the beat's middle
                # still (retake 1). The sheet has been up about 2.7 s by then, so start sooner.
                {"cue": "Previous", "lead": 1.0},
                {"action": "choose", "target": PALETTE, "item": "Previous", "glide": 0.8,
                 "settle": 0.3, "chip": {"label": "PALETTE", "text": "Previous  ·  8 colours"}},
                # The sheet reopens on beat 1's settings, Dither None among them. Both leads are
                # 0.5: with 0.3 the Apply step began only as the Diffusion choose ended, and the
                # conversion landed 0.45 s before the beat's end, a frame after its late still
                # (retake 2 showed RGB and Background there). Starting both 0.2 s sooner puts
                # Diffusion on its word and the converted document before that still.
                {"cue": "Choose Diffusion", "lead": 0.5},
                {"action": "choose", "target": DITHER, "item": "Diffusion", "glide": 0.6,
                 "settle": 0.3, "chip": {"label": "DITHER", "text": "Diffusion"}},
                {"cue": "and Apply", "lead": 0.5},
                *apply(),
            ],
            "tail": 0.6,
        },
        {
            "name": "Dot by dot",
            "zoom": False,
            # Diffusion's dots are a pixel or two at the fitted size: zoom on the glow by the sun.
            "focus": {"scale": 2.5, "beats": 1, "on": "moves"},
            "say": "Diffusion scatters them dot by dot, so the sunset looks smooth again.",
            "steps": [
                {"action": "move", "target": {"canvas": at(DOTS_A)}, "glide": 0.8,
                 "settle": 0.3},
                {"cue": "dot by dot", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(DOTS_B)}, "glide": 1.4,
                 "settle": 0.3},
            ],
            "tail": 1.4,  # the dots held inside the focus before it zooms back out
        },
        {
            "name": "Color Table",
            "zoom": False,  # the Color Table sheet covers the middle of the photo
            "say": "Image, Mode, Color Table shows the palette. Each pixel keeps its entry, so "
                   "changing one recolours them all. Make the glow orange, the sky blue, then "
                   "click OK.",
            "steps": [
                {"cue": "Color Table", "lead": 0.2},
                menu("Color Table…"),
                {"action": "wait", "until": {"id": "color-table-swatches"}, "timeout": 10,
                 "expect": 0.4, "settle": 0.3},
                {"cue": "shows the palette", "lead": 0.2},
                {"action": "move", "target": {"id": "color-table-swatches", "at": [0.25, 0.5]},
                 "glide": 0.8, "settle": 0.3},
                # Each entry is a swatch click and a pick, about 1.2 s, and the two cues are
                # about 0.9 s apart in the line: the first starts on "Make the".
                {"cue": "glow orange", "lead": 0.7},
                {"action": "click", "target": GLOW_SWATCH, "glide": 0.4, "settle": 0.15},
                {"action": "pick", "target": {"id": "color-table-color"}, "color": ORANGE,
                 "glide": 0.35, "settle": 0.25,
                 "chip": {"label": "COLOR", "text": f"#{ORANGE}  ·  orange"}},
                {"cue": "sky blue", "lead": 0.4},
                {"action": "click", "target": SKY_SWATCH, "glide": 0.4, "settle": 0.15},
                {"action": "pick", "target": {"id": "color-table-color"}, "color": BLUE,
                 "glide": 0.35, "settle": 0.25,
                 "chip": {"label": "COLOR", "text": f"#{BLUE}  ·  blue"}},
                {"cue": "click OK", "lead": 0.3},
                {"action": "click", "target": {"id": "color-table-ok"}, "glide": 0.5,
                 "settle": 0.2},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.4,
                 "settle": 0.3},
                {"action": "move", "target": {"canvas": at(GLOW)}, "glide": 0.9,
                 "settle": 0.3},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 0.9,
                 "settle": 0.3},
            ],
            "tail": 2.4,  # the orange and blue sunset, before the outro
        },
    ]


STORY = {
    "slug": "indexed-color",
    "format": "short",
    "pages": ["indexed-color", "color-table"],  # the public-docs/screens pages it belongs on
    "photo": "skatepark-sunset-2000.jpg",
    # The Indexed Color sheet reopens on the last Apply's settings and Previous keeps the last
    # palette, both for the app session: a retake in the same launch would open on beat 2's
    # Previous with Colors disabled, so each attempt launches its own Doctored.
    "relaunch": True,
    "captions": True,
    "title": {
        "kicker": "COLOR MODES",
        "title": "Indexed Color",
        "subtitle": "A palette of a few colours, and a table to recolour it.",
    },
    "intro": "Indexed Color keeps a picture to one palette of at most 256 colours.",
    "explain": [],  # the Color Table beat shows what an entry is
    "beats": beats,
    "outro": {"say": "That's Indexed Color, in Doctored."},
    "youtube": {
        "title": "Indexed Color and the Color Table in Doctored",
        "description": "A quick tip: Image > Mode > Indexed Color keeps a picture to one "
                       "palette of at most 256 colours, and previews each setting on the "
                       "canvas. An Adaptive palette of eight colours with Dither None turns a "
                       "skatepark sunset into a flat poster; the dialog reopens on its last "
                       "settings, Previous reuses the same eight colours, and Diffusion scatters "
                       "them dot by dot so the sunset looks smooth again. Image > Mode > Color "
                       "Table shows the palette: every pixel keeps its entry, so a new colour "
                       "for the glow and the sky recolours every pixel that uses them, previewed "
                       "on the canvas and applied in one undo step."
                       "\n\nPhoto: Matteo Paganelli on Unsplash.",
        "tags": ["Doctored", "photo editing", "indexed color", "color table", "palette",
                 "dithering", "posterize", "macOS"],
    },
}
