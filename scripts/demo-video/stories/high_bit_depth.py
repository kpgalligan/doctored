"""16 and 32 bits: why bit depth matters. Two Exposure layers, seven stops down and seven stops
back up, band an 8-bit sunset's sky; Image > Mode > 16 Bits/Channel converts the document with
both layers kept, and the same two layers leave the sky smooth. Swapped so the brightening runs
first, 16 bits cuts everything past white (View > Show Clipping paints it red with the darkening
layer hidden), and Image > Mode > 32 Bits/Channel... keeps those values, so the darkening layer
brings the sunset back whole (issue #90).

The explainer draws tone ramps (graphics/dr-bits.js): darken-then-brighten rounding to bands at
8 bits and staying smooth at 16, and brighten-then-darken cut flat at white in 16 bits and kept in
float, as the beats then show in the app. The take opens the photo and
adds the two layers over MCP before it records (`setup`: add_adjustment_layer exposure -7 and +7,
the MCP side of Layer > New Adjustment Layer > Exposure..., each named and hidden with
set_layer_properties), so the beats show the depths rather than two Exposure sheets, and the two
rows carry names that say what each does (left alone they are "Exposure" and "Exposure 2").

What the beats lean on:
- Image > Mode > 16 Bits/Channel... on an 8-bit RGB document opens the Convert Precision sheet on
  To 16-bit (EditorViewController+CmykProfile.swift `convertToBits`;
  ConvertPrecisionSheetController), and 32 Bits/Channel... opens it on To 32-bit float
  (PrecisionModeConversion.swift `convertToFloatPrecision`). Structure opens on Preserve Layers
  when the core's plan allows it, which keeps the adjustment layers (into float Preserve is
  forced). The plan text opens on this document's lines: Blocked: nothing, then Renders
  differently, both layers ("adjustment evaluates typed f32 math instead of the byte LUT" into
  16 bits; "applies its 32-bit float form in linear light" into float, with a document line on
  compositing in linear light). Apply Conversion is enabled from the start, and with nothing
  prepared it computes the conversion itself (`ConvertPrecisionSheetController.applyClicked`), so
  Prepare Preview is optional: the 16-bit beat clicks it so the Converted thumbnail and its
  measured difference show, and the 32-bit beat goes straight to Apply. Prepare runs `compute` +
  `previewDelta` (`PrecisionModeConversion.prepare`), Apply alone `compute`, each one action
  behind one modal "Converting to 16 Bits/Channel" (or 32) panel revealed past
  DocumentJobs.panelDelay (0.75 s). Over MCP (2026-12-12) convert_precision took 2.4 s into 16
  bits and 1.3 s into 32 for this 2400 x 1600 photo with its two layers (take 1's Prepare:
  1.1-2.1 s), so a `wait {until: "idle"}` follows each click.
- At 8 bits each adjustment layer's result is rounded to 256 levels before the next one runs:
  after -7 and +7 the histogram holds every ninth level only, and the pixels at 0 grow from
  1,227 / 4,394 / 13,187 (R, G, B) to 264,104 / 326,828 / 354,083. At 16 bits the same pair
  leaves 13,617 / 21,839 / 33,891 at 0 and the sky smooth (render, 2026-12-06).
- Layer > Arrange > Send Backward moves the active layer one step down among its siblings.
  Brighten 7 stops is active from the setup on (get_document: active_layer 2 after it; the eye
  clicks and the conversion keep it), so no row click is needed. Take 1's Layers panel
  highlighted Background after each conversion while Brighten stayed active (the publication's
  notification went out before `PrecisionModeConversion.publish` re-selected the row); publish
  now posts once more. Brightening first at 16 bits clips
  2.6 to 3.4 million of the 3.84 million pixels per channel to 65535, and darkening back leaves
  a dark grey (no channel at 65535). In 32-bit float the hidden-darkening composite holds values
  up to 128 (seven stops past white) and the visible pair matches the original (max 1).
- View > Show Clipping (EditorViewController+ClippingOverlay.swift) paints blue where a channel
  sits at 0 and red at 255 or 65535, over the canvas; on a 32-bit float document blue is at or
  below 0 and red at or above 1.0, so the red stays when the document becomes float with those
  values past white. The closing beat turns it off: the photo's own samples at 0 (the 1,227 /
  4,394 / 13,187 above) would show blue over the sunset.
- The status bar's mode segment (`status-mode`) reads RGB · 8-bit, 16-bit, then 32-bit float.

The photo is chicago-sunset.jpg (Kevin Young on Unsplash, picsum 1067), 2400 x 1600: Chicago from
a tower at sunset, the horizon at about y 790, the sun's glow at about (1100, 640) and the
sky's warm-to-teal gradient above it, where the 8-bit bands show as rings (strongest at about
x 600-1800, y 100-700), and the towers below. Checked over MCP in a background instance of a
renamed copy of the Release app, 2026-12-12: each add_adjustment_layer 0.4-0.5 s,
convert_precision 2.4 s (16) and 1.3 s (32), arrange_layer 0.7 s, a visibility change 0.4-0.7 s
(under the 0.75 s panel delay, so an eye click shows no panel), and the renders at each step
matched the beats (rings at 8 bits, a smooth sky at 16, dark grey, white, the float composite
whole at -7 EV view exposure, the original back). A 4522 x 3015 photo (rock-island.jpg) took
7.8 s to convert, and its JPEG grain dithered the bands into blotches; this sunset's bands are
clean rings. Every beat's runs parsed in that instance (each with a bogus last step, so none
started), and `wait {until}` resolved both eyes, both rows, `status-mode` and the canvas at 8,
16 and 32 bits; the menus, the sheet's buttons and the eye clicks need a take. Show Clipping's
menu step takes a `state` (DV-23: leave the item checked; when it already is, draw the step and
perform nothing). The sheet was 420 x 635 pt in take 1's dialog log, inside the default 720 pt
of content.

Canvas points are designed in the 2400 x 1600 photo's pixels and scaled to the photo given.
"""

PHOTO_SIZE = (2400, 1600)
STOPS = 7
DARKEN = "Darken 7 stops"
BRIGHTEN = "Brighten 7 stops"
SKY = (1150, 360)      # the rings above the glow
SKY_RIGHT = (1650, 470)  # the warm-to-teal gradient right of the glow
GLOW = (850, 560)      # the glow's left side
CITY = (1450, 1250)    # the towers
# The status bar's mode segment, the pointer at its bottom-right corner so the arrow hides none
# of its text.
STATUS = {"id": "status-mode", "at": [1.0, 1.0]}
# Beside the Convert Precision sheet (420 x 634 pt, centred over the window: about x 642-1278 and
# y 64-1015 of the 1920 x 1080 frame), whose button row sits where the Caption preset does
# (0, 410): a 500 px box centred at x 300, over the towers left of the sheet (440 broke
# "Image, Mode, 32 Bits/Channel." at its slash, 2026-12-12).
SHEET_CAPTION = {"x": -660, "y": 300, "width": 500}


def setup():
    """The two Exposure layers, made over MCP before the recording: each named and hidden. The
    last one added (Brighten, the top row) is the active layer when the take starts."""
    return [
        {"tool": "add_adjustment_layer", "args": {"op": "exposure",
                                                  "params": {"exposure": -STOPS}}},
        {"tool": "set_layer_properties", "args": {"index": 1, "name": DARKEN, "visible": False}},
        {"tool": "add_adjustment_layer", "args": {"op": "exposure",
                                                  "params": {"exposure": STOPS}}},
        {"tool": "set_layer_properties", "args": {"index": 2, "name": BRIGHTEN,
                                                  "visible": False}},
    ]


def card(stage, title, footer, words):
    """A dr-bits overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall; each step of
    its stage starts on one of the narration's `words` (the builder's `mark_words`)."""
    size = 1000
    height = size * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": size,
             "x": (1920 - size - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-bits", "props": props, "mark_words": words}


# Recovery autosave holds the app's one worker slot for a moment while it writes (about every
# 30 s once the document needs it), and a high-depth edit started meanwhile refused with "Wait for
# the current background operation before preparing a high-depth edit." (take 2's last eye click).
# The app's eye and other layer edits now wait for the slot themselves
# (`ImageDocument.awaitWorkerSlotForEdit`); each press still waits for it first, which posts nothing.
SLOT = {"action": "wait", "until": "idle", "timeout": 15, "settle": 0}


def convert(path, inside=(), preview=True):
    """Image > Mode > <path>: the Convert Precision sheet (`inside`: steps once it is up),
    then, with `preview`, Prepare Preview (compute and the measured difference, about 2 s
    here, behind one "Converting to N Bits/Channel" panel past 0.75 s), and Apply Conversion
    once Prepare's work is idle. Without `preview` Apply Conversion computes the conversion
    itself, behind the same one panel, so its idle wait expects the compute. The cues are the
    beat's words for the menu and buttons."""
    looked = [
        {"cue": "Prepare Preview", "lead": 0.3},
        SLOT,
        {"action": "click", "target": {"button": "Prepare Preview"}, "glide": 0.9,
         "settle": 0.2},
        {"action": "wait", "until": "idle", "timeout": 30, "expect": 2.5, "settle": 0.3},
    ] if preview else []
    return [
        {"cue": "Image, Mode", "lead": 0.3},
        # The chip 40 px left of its default: take 1's "Image ▸ Mode ▸ 32 Bits/Channel…" chip
        # reached the sheet's left edge and hid the first letter of its second line.
        {"action": "menu", "path": ["Image", "Mode", path], "settle": 0.3, "chip": {"x": 56}},
        {"action": "wait", "until": {"button": "Apply Conversion"}, "timeout": 10,
         "expect": 0.5, "settle": 0.3},
        *inside,
        *looked,
        {"cue": "Apply Conversion", "lead": 0.3},
        SLOT,
        {"action": "click", "target": {"button": "Apply Conversion"}, "glide": 0.8,
         "settle": 0.2},
        {"action": "wait", "until": "idle", "timeout": 30, "expect": 1.0 if preview else 2.5,
         "settle": 0.3},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (chicago-sunset.jpg is 2400 x 1600)."""
    def at(point):
        return [round(point[0] * width / PHOTO_SIZE[0]), round(point[1] * height / PHOTO_SIZE[1])]

    return [
        {
            "name": "Darken",
            "zoom": False,  # the status bar, the panel and the sky at three sides of the window
            # The dark sunset holds from "Show one" to "then the other", about 2.3 s.
            "say": "This sunset is 8 bits per channel. Show one Exposure layer, seven stops "
                   "down, then the other, seven up.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"cue": "8 bits per channel", "lead": 0.5},
                {"action": "move", "target": STATUS, "glide": 0.9, "settle": 0.1},
                # Each eye's glide starts before its words, so the click lands on them.
                {"cue": "Show one", "lead": 0.9},
                {"action": "move", "target": {"eye": DARKEN}, "glide": 0.8, "settle": 0},
                {"action": "click", "target": {"eye": DARKEN}, "settle": 0.2},
                {"cue": "then the other", "lead": 0.6},
                {"action": "move", "target": {"eye": BRIGHTEN}, "glide": 0.5, "settle": 0},
                {"action": "click", "target": {"eye": BRIGHTEN}, "settle": 0.3},
            ],
            "tail": 0.4,  # the next beat holds the result
        },
        {
            "name": "Bands",
            "zoom": False,  # the focus below holds the sky instead
            # The rings are wide, but at the fit zoom the canvas is about 940 pt wide. Only
            # moves in the sky, so the focus's centre stays there ("on": "moves"); take 1's 1.6
            # showed the rings, but faintly at 1080p.
            "focus": {"scale": 2, "beats": 1, "on": "moves"},
            "say": "At 8 bits, the sky comes back in bands.",
            "steps": [
                {"cue": "the sky comes back", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 1.2, "settle": 0.4},
                {"cue": "bands", "lead": 0.1},
                {"action": "move", "target": {"canvas": at(SKY_RIGHT)}, "glide": 1.4,
                 "settle": 0.4},
            ],
            "tail": 2.0,
        },
        {
            "name": "16 Bits/Channel",
            "zoom": False,  # the sheet opens in this beat
            "caption": SHEET_CAPTION,
            # Apply Conversion works without a preview; Prepare Preview fills the Converted
            # thumbnail first. Its compute takes about 2 s, which the words between the two
            # buttons cover.
            "say": "Image, Mode, 16 Bits/Channel. Preserve Layers keeps both. Prepare Preview is "
                   "optional: it shows the result first. Then Apply Conversion.",
            "steps": convert("16 Bits/Channel…", inside=[
                {"cue": "Preserve Layers", "lead": 0.3},
                {"action": "move", "target": {"button": "Preserve Layers"}, "glide": 0.9,
                 "settle": 0.2},
            ]) + [
                {"action": "move", "target": STATUS, "glide": 1.1, "settle": 0.3},
            ],
            "tail": 1.2,  # the status bar reads 16-bit
        },
        {
            "name": "Smooth",
            "zoom": False,
            "focus": {"scale": 2, "beats": 1, "on": "moves"},  # the Bands beat's framing
            "say": "The same two layers at 16 bits: the sky is smooth.",
            "steps": [
                {"cue": "The same two layers", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 1.2, "settle": 0.4},
                {"cue": "the sky is smooth", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(SKY_RIGHT)}, "glide": 1.4,
                 "settle": 0.4},
            ],
            "tail": 2.0,
        },
        {
            "name": "Brighten first",
            "zoom": False,  # the panel and the photo at opposite sides
            # Brighten 7 stops is the active layer from the setup on (add_adjustment_layer makes
            # the new layer active; an eye click and the conversion keep it), so Send Backward
            # moves it under Darken 7 stops.
            "say": "Now brighten first: Layer, Arrange, Send Backward. At 16 bits that clips, "
                   "and darkening leaves grey.",
            "steps": [
                {"cue": "brighten first", "lead": 0.3},
                {"action": "move", "target": {"row": BRIGHTEN}, "glide": 1.1, "settle": 0.1},
                {"cue": "Layer, Arrange", "lead": 0.3},
                SLOT,
                {"action": "menu", "path": ["Layer", "Arrange", "Send Backward"],
                 "settle": 0.4},
                {"cue": "that clips", "lead": 0.3},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 1.2, "settle": 0.3},
                {"cue": "leaves grey", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(CITY)}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 1.6,
        },
        {
            "name": "Show Clipping",
            "zoom": False,
            "say": "View, Show Clipping. Hide the darkening layer: red marks what clipped.",
            "steps": [
                {"cue": "View, Show Clipping", "lead": 0.3},
                # `state` leaves the item checked: Show Clipping is an app-wide view preference
                # that survives a retake in the same launch, so a second attempt would turn it
                # off (a menu step's state, DV-23, as a click's state does for a box).
                {"action": "menu", "path": ["View", "Show Clipping"], "state": True,
                 "settle": 0.4},
                {"cue": "Hide the darkening", "lead": 0.3},
                {"action": "move", "target": {"eye": DARKEN}, "glide": 1.1, "settle": 0.1},
                SLOT,
                {"action": "click", "target": {"eye": DARKEN}, "settle": 0.3},
                {"cue": "red marks", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(GLOW)}, "glide": 1.2, "settle": 0.3},
            ],
            # Hold the red. Each edit of a 16-bit document put up "Preparing 16-bit Display" for
            # about 0.4 s, and with a 2.0 s tail take 1's middle still landed on the hide's panel;
            # that panel now waits DocumentJobs.panelDelay (0.75 s), so a short one shows none.
            "tail": 3.0,
        },
        {
            "name": "32 Bits/Channel",
            "zoom": False,  # the sheet opens in this beat
            "caption": SHEET_CAPTION,
            # No Prepare Preview this time: Apply Conversion computes the conversion itself.
            # The line after the sheet closes is the next beat's, so its caption sits in the
            # usual bar rather than in this beat's box beside the sheet (2026-12-12 retake).
            "say": "Image, Mode, 32 Bits/Channel. This time, straight to Apply Conversion.",
            "steps": convert("32 Bits/Channel…", preview=False),
            "tail": 0.3,  # the next beat holds the result
        },
        {
            "name": "Past white",
            "zoom": False,
            # The canvas shows the float composite past white as white (the display's limit) and
            # Show Clipping's red stays, marking what is at or past 1.0, until the next beat turns
            # it off, so the line says what that beat proves rather than "nothing clips" (take 3).
            # "Float" lands on the status bar, which now reads 32-bit float.
            "say": "Float keeps everything past white.",
            "steps": [
                {"action": "move", "target": STATUS, "glide": 1.0, "settle": 0.2},
                {"cue": "everything past white", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(GLOW)}, "glide": 1.2, "settle": 0.3},
            ],
            "tail": 1.6,
        },
        {
            "name": "Whole again",
            "zoom": False,
            "say": "Turn Show Clipping off, show the darkening layer, and the sunset comes back "
                   "whole.",
            "steps": [
                {"cue": "Turn Show Clipping off", "lead": 0.3},
                {"action": "menu", "path": ["View", "Show Clipping"], "state": False,
                 "settle": 0.4},
                {"cue": "show the darkening", "lead": 0.3},
                {"action": "move", "target": {"eye": DARKEN}, "glide": 1.1, "settle": 0.1},
                SLOT,
                {"action": "click", "target": {"eye": DARKEN}, "settle": 0.3},
                {"cue": "comes back whole", "lead": 0.2},
                {"action": "move", "target": {"canvas": at(SKY)}, "glide": 1.2, "settle": 0.3},
            ],
            "tail": 2.4,  # hold the sunset before the outro
        },
    ]


STORY = {
    "slug": "high-bit-depth",
    "format": "long",
    "pages": ["convert-precision", "editor-32", "show-clipping"],
    "photo": "chicago-sunset.jpg",
    "captions": True,
    "setup": setup(),
    "title": {
        "kicker": "IMAGE ▸ MODE",
        "title": "16 and 32 Bits",
        "subtitle": "Why bit depth matters: smooth gradients, and room past white.",
    },
    "intro": "Bit depth decides what survives a strong edit.",
    "explain": [
        {
            "name": "Bands",
            "say": "An 8-bit channel has 256 levels; 16 bits have 65,536. Darken hard and "
                   "brighten back, and 8 bits returns in bands.",
            "overlays": [card("round", "DARKEN, THEN BRIGHTEN BACK",
                              "8 BITS: 256 LEVELS PER CHANNEL. 16 BITS: 65,536.",
                              ["Darken hard", "brighten back", "in bands"])],
        },
        {
            "name": "Past white",
            "say": "Brighten first, and 16 bits clips at white. 32-bit float keeps those "
                   "values, so darkening brings them back.",
            "overlays": [card("white", "BRIGHTEN, THEN DARKEN BACK",
                              "16 BITS STOPS AT WHITE. FLOAT DOES NOT.",
                              ["Brighten first", "clips at white", "float keeps"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's 16 and 32 bits, in Doctored."},
    "youtube": {
        "title": "16 and 32 bits in Doctored: banding, clipping and float",
        "description": "Why bit depth matters. Two Exposure layers, seven stops down and seven "
                       "stops back up, turn an 8-bit sunset's sky into bands; Image > Mode > 16 "
                       "Bits/Channel converts the document with its layers kept, and the same "
                       "two layers leave the sky smooth. Brightening first clips everything past "
                       "white at 16 bits, which View > Show Clipping marks in red, while Image > "
                       "Mode > 32 Bits/Channel keeps those values, so darkening brings the "
                       "sunset back whole.\n\nPhoto: Kevin Young on Unsplash.",
        "tags": ["Doctored", "photo editing", "bit depth", "16-bit", "32-bit float", "banding",
                 "show clipping", "convert precision", "HDR", "macOS"],
    },
}
