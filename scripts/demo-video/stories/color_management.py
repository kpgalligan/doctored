"""Colour management: Color Settings' working spaces, Convert to Profile into Display P3, a soft
proof of a coated press through Proof Setup, Proof Colors on and off, and Gamut Warning
(issue #90).

The explainer draws three ideas (graphics/dr-color.js): a profile says what the numbers mean,
so Convert to Profile changes the numbers and keeps the colour (the petal's sRGB 3, 25, 150 is
Display P3 8, 25, 144); every medium has a gamut, and a coated press holds fewer blues and
greens than sRGB, so Relative Colorimetric clips them; and a proof is a view, with the
measured proof colours and the warning grey. The app beats then do each in Doctored through
the demo driver.

What the beats lean on:
- Edit > Color Settings... (AppDelegate.showColorSettings, ColorSettingsWindowController): an
  app-modal card (`ModalCardWindowController`, 480 x 603 pt), searched first while it is up
  (DV-18), with ids on every control: `color-settings-rgb` (sRGB), `color-settings-cmyk`
  ("Automatic — U.S. Web Coated (SWOP) v2" on this Mac, where Adobe's Recommended folder holds
  USWebCoatedSWOP.icc), `color-settings-intent`, `color-settings-cancel`. The card's hint: its
  changes "affect future opens and conversions, never an open document's pixels". The beats
  only point and Cancel: the take's copy has a preferences domain of its own (DV-10) and a
  private DR_COLOR_SETTINGS_DIR, but nothing here needs a change.
- Image > Mode > Convert to Profile... (ConvertProfileSheetController, about 420 x 428 pt with
  any note): it opens on the document's own profile, with Color Settings' intent and black point
  compensation and Apply disabled ("This document is already in sRGB IEC61966-2.1, so there is
  nothing to convert"). Choosing Display P3 in
  Destination previews the converted document drawn through Display P3 (it looks the same) and
  the note reads "Every layer's pixels move from “sRGB IEC61966-2.1” to “Display P3”. Each
  layer keeps its appearance. ..."; Apply commits one undo step, "Convert to Profile". The
  status bar's mode segment (`status-mode`) then reads "RGB · 8-bit · Display P3".
- View > Proof Setup > Custom... (ProofSetupSheetController, about 420 x 603 pt with any note):
  with no setup on the window and no default preset it opens on the working CMYK (U.S. Web Coated
  (SWOP) v2 here) at Color Settings' intent and compensation, Proof Colors off; Simulate is
  chosen, the Intent row reads Relative Colorimetric, and the Proof Colors checkbox is clicked
  on, which draws the canvas through the press behind the sheet (the canvas follows every
  control; Cancel puts the window's own proof back); Apply keeps it (view state: no undo step, no
  dirty flag). View > Proof Colors (cmd-Y) toggles the proof; View >
  Gamut Warning (shift-cmd-Y) covers what the press cannot hold in #808080 (a CIE76 delta E
  above 5 against the colour's round trip at Relative Colorimetric) and turns the proof on; the
  mode segment adds "· Proof: U.S. Web Coated (SWOP) v2" and "+ gamut".

Three ids this story names came with DV-23: `convert-profile-destination` and
`proof-setup-simulate`, the two sheets' profile pop-ups, for `choose` and for the waits that
see each sheet open; `proof-setup-intent` (the Proof Setup Intent pop-up) for a move. The Color
Settings ids and `status-mode` exist. Every run parsed in a background instance (each with a
bogus last step, so none started), and `status-mode` resolved; the card, the sheets, the
menus and the keys need a take.

The beats are timed so each result holds 2 s or more: the proof after Apply until cmd-Y's
"turns the proof off", the screen until "Press it again" (about 2.5 s of voice), the warning
through the last beat. The take ends with the proof and the warning on, under the outro card.

The photo is bluebonnets.jpg (Shannon Richards on Unsplash, picsum 701), 1858 x 1393: deep
blue bluebonnet spikes over bright green leaves under a white cloudy sky; the tallest spike in
front at about x 820-1210, y 380-1330, bright leaves at the lower right (about x 1400-1858,
y 900-1393). Checked over MCP in a background instance of a renamed copy of the Release app
(2026-12-06): open 0.3 s; render_proof through the working CMYK (U.S. Web Coated (SWOP) v2,
Relative Colorimetric, BPC on) 0.4 s, with 1,263,431 of its 2,588,194 pixels (49 %) out of
gamut: nearly every petal and leaf goes grey, the sky and the pale buds keep their colour;
Coated FOGRA39 flags 1,169,464, U.S. Web Uncoated v2 1,425,533. Measured patches (sRGB of the
1024 px renders, 9 px squares): a petal 3,25,150 proofs to 42,50,135 (duller, towards violet),
a leaf 86,144,22 to 88,145,64, the sky 212,225,242 to 214,224,241. convert_profile display_p3
took 0.09 s and renders the same picture (every patch within one level); the proof after it
counts 1,263,688. `wait {until: {"id": "status-mode"}}` resolved in a background demo run.
"""

PHOTO_SIZE = (1858, 1393)
# Right of a centred 420-480 pt sheet or card (x 600-1320 of the 1920 frame), over the Layers
# panel: a 440 px box centred at x 1610.
SIDE_CAPTION = {"x": 650, "y": 250, "width": 440}
# The status bar sits at the window's foot, where the caption bar would be under a focus zoom:
# those beats put their captions at the top.
TOP_CAPTION = {"x": 0, "y": -390, "width": 1300}
# Left of the sheet, over the dimmed canvas: the chip's bottom-left corner in 1080-line units.
MENU_CHIP = {"x": 16, "y": 420}
# The status bar's mode segment, the pointer resting at the middle of its bottom edge: the
# arrow hangs below the text, and the focus, centred where the move rests, holds the whole
# segment (take 1 rested at its bottom-right corner and the zoom cut off "RGB · 8-").
STATUS = {"id": "status-mode", "at": [0.5, 1.0]}
SWOP = "U.S. Web Coated (SWOP) v2"


def card(stage, title, footer, words):
    """A dr-color overlay, centred across the 1920 x 1080 frame and in the 880 px above where a
    two-line caption starts. Its box is size + 52 wide and 0.62 size + 111 tall; each step of
    its stage starts on one of the narration's `words` (the builder's `mark_words`)."""
    size = 1000
    height = size * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": size,
             "x": (1920 - size - 52) / 2, "y": round((880 - height) / 2)}
    return {"name": "dr-color", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels; the design is bluebonnets.jpg's
    1858 x 1393."""
    def at(x, y):
        return [round(x * width / PHOTO_SIZE[0]), round(y * height / PHOTO_SIZE[1])]

    petals = at(1010, 1020)    # the tallest spike in front, its deepest blue
    leaves = at(1620, 1120)    # bright leaves at the lower right
    sky = at(520, 210)         # white cloud at the top left
    field = at(560, 700)       # spikes and leaves at the left of the field
    return [
        {
            "name": "Color Settings",
            "zoom": False,  # a modal card
            "caption": SIDE_CAPTION,
            "say": "Edit, Color Settings holds the working spaces: sRGB, and U.S. Web Coated "
                   "SWOP for CMYK.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"action": "move", "target": {"canvas": sky}, "glide": 0.9, "settle": 0.1},
                {"cue": "Edit, Color Settings", "lead": 0.3},
                {"action": "menu", "path": ["Edit", "Color Settings…"], "settle": 0.2,
                 "chip": MENU_CHIP},
                {"action": "wait", "until": {"id": "color-settings-ok"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.2},
                {"cue": "sRGB", "lead": 0.3},
                {"action": "move", "target": {"id": "color-settings-rgb"}, "glide": 0.7,
                 "settle": 0.2},
                {"cue": "U.S. Web Coated", "lead": 0.3},
                {"action": "move", "target": {"id": "color-settings-cmyk"}, "glide": 0.6,
                 "settle": 0.2},
                # Nothing to change: the card's changes reach future opens and conversions,
                # never an open document's pixels. Take 1 closed it on "for CMYK"; it now
                # stays up until the line has ended.
                {"cue": "for CMYK", "lead": 0},
                {"action": "wait", "seconds": 0.9},
                {"action": "click", "target": {"id": "color-settings-cancel"}, "glide": 0.7,
                 "settle": 0.3},
            ],
            "tail": 0.6,
        },
        {
            "name": "Convert to Profile",
            "zoom": False,  # the sheet opens at the end of the beat
            "caption": SIDE_CAPTION,
            "say": "This photo is in sRGB. Choose Image, Mode, Convert to Profile.",
            "steps": [
                {"action": "move", "target": {"canvas": field}, "glide": 0.9, "settle": 0.1},
                {"cue": "Choose Image", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Mode", "Convert to Profile…"],
                 "settle": 0.2, "chip": MENU_CHIP},
                # The sheet opens on sRGB with Apply disabled: wait for its Destination pop-up.
                {"action": "wait", "until": {"id": "convert-profile-destination"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.4},
            ],
            "tail": 0.8,
        },
        {
            "name": "Display P3",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            "say": "Pick Display P3, a wider space, and Apply: new numbers, the same look.",
            "steps": [
                {"cue": "Pick Display P3", "lead": 0.3},
                {"action": "choose", "target": {"id": "convert-profile-destination"},
                 "item": "Display P3", "glide": 0.8, "settle": 0.3},
                # The preflight enables Apply (convert_profile took 0.09 s over MCP).
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 10, "expect": 0.3,
                 "settle": 0.3},
                {"cue": "and Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.8, "settle": 0.3},
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 0.3, "settle": 0.2},
                {"cue": "the same look", "lead": 0.3},
                {"action": "move", "target": {"canvas": petals}, "glide": 1.0, "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Proof Setup",
            "zoom": False,  # the sheet opens at the end of the beat
            "caption": SIDE_CAPTION,
            "say": "To see it in print, choose View, Proof Setup, Custom.",
            "steps": [
                # Left of where the sheet opens: take 1's pointer, left on the petals, sat over
                # the sheet's note.
                {"action": "move", "target": {"canvas": field}, "glide": 0.9, "settle": 0.1},
                {"cue": "choose View", "lead": 0.3},
                {"action": "menu", "path": ["View", "Proof Setup", "Custom…"], "settle": 0.2,
                 "chip": MENU_CHIP},
                # With no setup on the window it opens on the working CMYK, Proof Colors off.
                {"action": "wait", "until": {"id": "proof-setup-simulate"}, "timeout": 10,
                 "expect": 0.5, "settle": 0.4},
            ],
            "tail": 0.8,
        },
        {
            "name": "Simulate the press",
            "zoom": False,  # in the sheet
            "caption": SIDE_CAPTION,
            "say": "Simulate U.S. Web Coated SWOP, check Proof Colors, and Apply. The blues "
                   "and greens dull to what the press can print.",
            "steps": [
                {"cue": "Simulate", "lead": 0.3},
                {"action": "choose", "target": {"id": "proof-setup-simulate"}, "item": SWOP,
                 "glide": 0.8, "settle": 0.3},
                {"cue": "check Proof Colors", "lead": 0.3},
                # "state": a toggle; the sheet opens with it off on a window with no proof.
                {"action": "click", "target": {"button": "Proof Colors"}, "state": True,
                 "glide": 0.7, "settle": 0.2},
                {"cue": "and Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.6, "settle": 0.3},
                {"cue": "dull to", "lead": 0.3},
                {"action": "move", "target": {"canvas": petals}, "glide": 1.0, "settle": 0.4},
            ],
            "tail": 1.6,
        },
        {
            "name": "Compare",
            "zoom": False,  # the whole photo changes
            # The screen's colours hold from "turns the proof off" to "Press it again", about
            # 2.5 s of voice, and the tail holds the press 2 s.
            "say": "Command-Y turns the proof off: this is your screen. Press it again for the "
                   "press.",
            "steps": [
                {"cue": "turns the proof off", "lead": 0.2},
                {"action": "key", "keys": "cmd+y", "settle": 0.3,
                 "chip": {"text": "⌘Y  ·  Proof Colors off"}},
                {"cue": "Press it again", "lead": 0.2},
                {"action": "key", "keys": "cmd+y", "settle": 0.3,
                 "chip": {"text": "⌘Y  ·  Proof Colors on"}},
            ],
            "tail": 2.0,
        },
        {
            "name": "Gamut Warning",
            "zoom": False,
            "say": "Shift-Command-Y greys out what the press can't hold: nearly every petal and "
                   "leaf. The sky prints fine.",
            "steps": [
                {"cue": "Shift-Command-Y", "lead": 0.2},
                {"action": "key", "keys": "cmd+shift+y", "settle": 0.2,
                 "chip": {"text": "⇧⌘Y  ·  Gamut Warning"}},
                {"cue": "nearly every petal", "lead": 0.3},
                {"action": "move", "target": {"canvas": petals}, "glide": 0.8, "settle": 0.1},
                {"action": "move", "target": {"canvas": leaves}, "glide": 0.7, "settle": 0.1},
                {"cue": "The sky", "lead": 0.3},
                {"action": "move", "target": {"canvas": sky}, "glide": 0.9, "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Only a view",
            "zoom": False,  # the focus below holds the status bar instead
            # The mode segment is 10 pt type at the window's foot: "RGB · 8-bit · Display P3 ·
            # Proof: U.S. Web Coated (SWOP) v2 + gamut".
            "focus": {"scale": 1.8, "beats": 1, "on": "moves"},
            "caption": TOP_CAPTION,
            "say": "The status bar names the profile and the proof. A proof is only a view: it "
                   "never changes the document.",
            "steps": [
                {"cue": "The status bar", "lead": 0.3},
                {"action": "move", "target": STATUS, "glide": 1.0, "settle": 0.5},
            ],
            "tail": 1.4,
        },
    ]


STORY = {
    "slug": "color-management",
    "format": "long",
    "pages": ["convert-to-profile", "proof-setup", "gamut-warning", "color-settings"],
    "photo": "bluebonnets.jpg",
    "captions": True,
    "title": {
        "kicker": "COLOR",
        "title": "Color Management",
        "subtitle": "Working spaces, Convert to Profile, and a soft proof of the press.",
    },
    "intro": "Here's how Doctored handles colour, from screen to press.",
    "explain": [
        {
            "name": "Numbers and profiles",
            "say": "A profile says what the numbers mean. Convert to Profile changes the "
                   "numbers, and keeps the colour.",
            "overlays": [card("numbers", "A PROFILE SAYS WHAT THE NUMBERS MEAN",
                              "IMAGE ▸ MODE ▸ CONVERT TO PROFILE",
                              ["numbers mean", "Convert to Profile", "keeps the colour"])],
        },
        {
            "name": "Gamuts",
            "say": "A press holds fewer colours than a screen. Deep blues and bright greens get "
                   "clipped.",
            "overlays": [card("gamut", "EVERY MEDIUM HAS A GAMUT",
                              "CIE xy  ·  THE PRESS OUTLINE IS A SKETCH",
                              ["A press", "Deep blues", "clipped"])],
        },
        {
            "name": "A soft proof",
            "say": "A soft proof shows the press on screen, and Gamut Warning greys out what "
                   "won't print.",
            "overlays": [card("proof", "A SOFT PROOF", "U.S. WEB COATED (SWOP) V2  ·  "
                              "MEASURED IN DOCTORED",
                              ["soft proof", "Gamut Warning", "won't print"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's color management, in Doctored."},
    "youtube": {
        "title": "Color management in Doctored: Convert to Profile, soft proofing and Gamut "
                 "Warning",
        "description": "Edit > Color Settings holds the working spaces: sRGB for RGB, and the "
                       "working CMYK a proof uses. Image > Mode > Convert to Profile moves a "
                       "photo into Display P3, changing its numbers and keeping its look, in "
                       "one undo step. View > Proof Setup > Custom simulates a coated press, "
                       "Proof Colors (Command-Y) shows what it can print, and Gamut Warning "
                       "(Shift-Command-Y) greys out the colours it can't. A proof is a view: the "
                       "document never changes.\n\n"
                       "Photo: Shannon Richards on Unsplash.",
        "tags": ["Doctored", "photo editing", "color management", "ICC profile",
                 "convert to profile", "soft proof", "gamut warning", "CMYK", "Display P3",
                 "macOS"],
    },
}
