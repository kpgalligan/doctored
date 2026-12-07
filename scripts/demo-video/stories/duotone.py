"""Duotone: a colour photo made Grayscale, then printed through two inks (Black and a blue),
with Black's curve lowered in the midtones so the blue comes through. A short quick tip
(issue #90).

No explainer graphic: the Duotone Options sheet previews every change on the canvas, and its
own hint says what an ink's curve does. The app beats follow Image > Mode:

- Grayscale (EditorViewController+GrayMode.swift, `convertToGrayscaleMode`) asks "Discard
  color information?" (Discard / Cancel) with NSAlert.runModal, then converts in the working
  Gray (Dot Gain 20%) as one undo step. The story shows the alert (`"alerts": "show"`, DV-21)
  and clicks Discard; the take's default (`record`) would answer it before a frame showed it.
- Duotone... (EditorViewController+DuotoneMode.swift, `convertToDuotoneMode`) admits only an 8-
  or 16-bit Grayscale document (`DuotoneDocument.sourceRefusal`) and opens
  DuotoneSheetController (520 x 300 pt with one ink, 336 with two; take 4) at the options last
  applied this session, Monotone with one ink, Black at L* 0, on first use (`.monotoneBlack`). Preview is on,
  so the canvas shows the document through the sheet's inks (DuotonePreview) after every Type,
  field and curve change. The Type pop-up is `duotone-type`; Duotone shows Ink 2, "Ink 2" at
  55, 45, 55 (an orange) with a straight curve (`defaultInks`). Each ink row's fields are
  `duotone-ink<n>-name` and `duotone-ink<n>-<l|a|b>`; a field sends its action when editing
  ends (a click into another field, or Tab: AppKit's NSTextField sends on end editing by
  default, checked 2026-12-06), which re-reads the fields, recolours the swatch and refreshes the
  preview (`fieldsChanged`). Return would press Apply (DV-15), so the last field is committed
  with Tab. Curve... (`duotone-ink<n>-curve`) opens DuotoneCurveSheetController as a sheet on
  the sheet (the driver searches the chain, deepest first): 13 fields, the ink's coverage in
  percent at the gray inputs 0, 5, 10, 20 ... 90, 95 and 100 (`duotone-curve-<input>`), blank
  fields unset, and its Apply (`duotone-curve-apply`) hands the curve back and refreshes the
  preview. The sheet's Apply (`duotone-apply`) is one undo step (DuotoneEdit, titled
  "Duotone"); the gray pixels stay as they were.

The photo is hamburg-canal.jpg (Nick Scheerbart on Unsplash), 4545 x 3000: a canal between two
brick warehouse fronts, the left one lit (about x 0-1500), the right one dark (about x
3000-4545), a misty glow and a bridge at the centre (the bridge about y 1450-1650), and a
tour boat on the water at about (2700, 2500). Checked over MCP in a background instance of a
renamed copy of the Release app, 2026-12-06 (convert_mode gray, then convert_mode duotone and
set_duotone with each candidate, render at 1400 px): Grayscale took 1.2 s; each Duotone
conversion, each set_duotone and each render 0.2-0.4 s, so a preview lands well inside each
beat's hold. Monotone Black renders the same as the Grayscale document (mean 121.7 of 255 both).
- Duotone with the default orange Ink 2 and straight curves: a dark copper (mean 107).
- Ink 2 at 55, 0, -45: a dark steel blue (mean 109). After the a* field alone (55, 0, 55) the
  preview is a dull olive for the second before b* lands.
- Then Black's curve at 50 % set to 30: the midtones open and the blue shows on both fronts and
  the water (mean 118). This is the result.

Two things the take needed that the pipeline lacked on 2026-12-06, both in DV-23. demo_prepare
and demo_run were refused on a Grayscale or Duotone document ("demo_run is unavailable in a
Grayscale document: Doctored offers it on RGB documents only", measured in that check), and
every run after the Grayscale beat is on one; every colour mode now answers them (`.everyMode`).
DuotoneSheetController.lastOptions is a static the sheet's Apply sets, so a retake in the same
launch would open the sheet on Duotone with the blue ink rather than on Monotone Black, and the
second beat's line would be wrong: the story's `"relaunch": True` gives each attempt a fresh
launch of Doctored.

Layout: the take records 1600 x 900 pt of content (`content`), as Quick Mask does: the sheet
(520 x 336 pt with two inks) is centred in the window, and at that size both warehouse
fronts show either side of it, the boat below it and the sky above it, so each preview change
is in the picture while the sheet is up. macOS dims the window behind a sheet, so the canvas
reads darker until Apply. No beat zooms: the alert and the sheets sit over the window's middle,
and the result is the whole canal.

Canvas points are designed in the 4545 x 3000 photo's pixels and scaled to the photo given.
"""

LEFT = (650, 1250)    # the lit left warehouse front, mid-height
RIGHT = (4000, 1100)  # the dark right front
BOAT = (2700, 2490)   # the tour boat, below the sheet
INK_NAME = "Blue"
INK_A = 0             # Ink 2's a*: from the orange's 45
INK_B = -45           # Ink 2's b*: from 55, a blue at L* 55
BLACK_AT_50 = 30      # Black's coverage at the 50 % gray input (straight: 50)


def field(identifier, text, rate=8):
    """Click a sheet field, select its text (a click leaves the caret after the old value) and
    type `text`. The field's action runs when its editing ends: at the next field's click, or a
    Tab, never a Return, which would press Apply."""
    return [
        {"action": "click", "target": {"id": identifier}, "glide": 0.6, "settle": 0.15},
        {"action": "key", "keys": "cmd+a", "settle": 0.1},
        {"action": "type", "text": text, "rate": rate, "settle": 0.25},
    ]


def beats(width, height):
    """The app beats, for a photo of this size in pixels (hamburg-canal.jpg is 4545 x 3000)."""
    def at(point):
        return [round(point[0] * width / 4545), round(point[1] * height / 3000)]

    return [
        {
            "name": "Grayscale first",
            "zoom": False,  # the alert comes up over the window
            "say": "Duotone starts from a Grayscale photo. Choose Image, Mode, Grayscale, and "
                   "Discard.",
            "steps": [
                {"action": "wait", "seconds": 0.4},
                {"action": "move", "target": {"canvas": at(LEFT)}, "glide": 1.0, "settle": 0.2},
                {"cue": "Choose Image", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Mode", "Grayscale"], "settle": 0.3},
                # The alert runs modally; the run finds its buttons in NSApp.modalWindow.
                {"action": "wait", "until": {"button": "Discard"}, "timeout": 10,
                 "expect": 0.3, "settle": 0.3},
                {"cue": "and Discard", "lead": 0.2},
                {"action": "click", "target": {"button": "Discard"}, "glide": 0.8,
                 "settle": 0.3},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 1.5,
                 "settle": 0.3},
                {"action": "move", "target": {"canvas": at(BOAT)}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 1.6,  # the gray canal holds before the next menu
        },
        {
            "name": "Two inks",
            "zoom": False,  # the sheet opens in this beat
            # The copper preview holds from "joins Black" until the click into b* lands a*,
            # about 3.5 s; the a* preview (an olive) shows for about a second before b*'s.
            "say": "Then choose Image, Mode, Duotone, and set Type to Duotone: a second ink "
                   "joins Black. Name it Blue, and type its color.",
            "steps": [
                {"cue": "Image, Mode, Duotone", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Mode", "Duotone…"], "settle": 0.3},
                {"action": "wait", "until": {"id": "duotone-type"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.2},
                {"cue": "set Type", "lead": 0.3},
                {"action": "choose", "target": {"id": "duotone-type"}, "item": "Duotone",
                 "settle": 0.3},
                # Off the sheet to the lit front while the copper preview lands.
                {"cue": "joins Black", "lead": 0.1},
                {"action": "move", "target": {"canvas": at(LEFT)}, "glide": 0.9, "settle": 0.2},
                {"cue": "Name it Blue", "lead": 0.3},
                *field("duotone-ink2-name", INK_NAME),
                {"cue": "type its color", "lead": 0.2},
                # The click into a* ends the name's editing; the click into b* lands a*.
                *field("duotone-ink2-a", str(INK_A)),
                *field("duotone-ink2-b", str(INK_B)),
                # Tab ends b*'s editing: the swatch turns blue and the preview follows.
                {"action": "key", "keys": "tab", "settle": 0.3,
                 "chip": {"text": "Tab  ·  the preview follows"}},
                {"action": "move", "target": {"canvas": at(RIGHT)}, "glide": 1.0,
                 "settle": 0.3},
            ],
            "tail": 1.0,  # the next beat's first sentence holds the blue preview
        },
        {
            "name": "Black's curve",
            "zoom": False,  # sheets
            "say": "The canvas previews each change. Each ink has a curve: gray in, coverage "
                   "out. Set Black's fifty percent to thirty, and the blue comes through.",
            "steps": [
                {"cue": "Each ink has a curve", "lead": 0.3},
                {"action": "click", "target": {"id": "duotone-ink1-curve"}, "glide": 0.9,
                 "settle": 0.3},
                {"action": "wait", "until": {"id": "duotone-curve-50"}, "timeout": 10,
                 "expect": 0.4, "settle": 0.2},
                {"cue": "Set Black's", "lead": 0.3},
                *field("duotone-curve-50", str(BLACK_AT_50)),
                {"action": "click", "target": {"id": "duotone-curve-apply"}, "glide": 0.7,
                 "settle": 0.3},
                {"cue": "comes through", "lead": 0.1},
                {"action": "move", "target": {"canvas": at(LEFT)}, "glide": 1.0, "settle": 0.3},
            ],
            "tail": 2.2,  # the lighter blue preview holds before Apply
        },
        {
            "name": "Apply",
            "zoom": False,  # the sheet closes: keep the whole canal in the picture
            "say": "Click Apply: a Duotone document, in one undo step.",
            "steps": [
                {"cue": "Click Apply", "lead": 0.3},
                {"action": "click", "target": {"id": "duotone-apply"}, "glide": 0.9,
                 "settle": 0.3},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.5,
                 "settle": 0.3},
                {"action": "move", "target": {"canvas": at(BOAT)}, "glide": 1.0, "settle": 0.3},
                # Hold the undimmed blue canal before the outro card starts to cross it.
                {"action": "wait", "seconds": 2.0},
            ],
            "tail": 1.0,
        },
    ]


STORY = {
    "slug": "duotone",
    "format": "short",
    "pages": ["duotone"],  # the public-docs/screens pages it belongs on
    "photo": "hamburg-canal.jpg",
    "captions": True,
    # The sheet (520 x 336 pt) is centred in the window: at 1600 x 900 both warehouse fronts,
    # the boat and the sky show around it.
    "content": [1600, 900],
    # Grayscale's "Discard color information?" alert shows and the run clicks Discard.
    "alerts": "show",
    # A retake launches afresh: the sheet opens on the last Apply's options
    # (DuotoneSheetController.lastOptions, a session static), and Monotone Black must open it.
    "relaunch": True,
    "title": {
        "kicker": "IMAGE ▸ MODE",
        "title": "Duotone",
        "subtitle": "Print a grayscale photo through two inks.",
    },
    "intro": "Here's how to print a photo through two inks with Duotone.",
    "explain": [],  # the sheet's preview shows each change
    "beats": beats,
    "outro": {"say": "That's Duotone, in Doctored."},
    "youtube": {
        "title": "Duotone in Doctored",
        "description": "A quick tip: Image > Mode > Duotone prints a Grayscale photo through one "
                       "to four inks. Convert to Grayscale first, then set Type to Duotone, "
                       "name the second ink and type its colour as L*, a*, b* values, and "
                       "lower Black's curve in the midtones so the colour ink comes through. "
                       "The canvas previews every change, the gray pixels stay as they were, "
                       "and Apply is one undo step.\n\nPhoto: Nick Scheerbart on Unsplash.",
        "tags": ["Doctored", "photo editing", "duotone", "color modes", "grayscale",
                 "printing", "macOS"],
    },
}
