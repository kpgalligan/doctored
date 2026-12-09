"""The Command Palette: Command-F opens it, a few typed letters find Auto Color, the Down arrow
and Return run it, and a click on a row opens Black & White's dialog. A short quick tip
(issue #90).

No explainer graphic: the palette's own rows show the idea. Tools > Command Palette... (Command-F,
AppDelegate.showCommandPalette) shows CommandPaletteWindowController's card: a borderless
floating NSPanel, 540 pt wide, its top 18 % of the way down the window it was opened from
(Metrics.topFraction), with the query field ("Run a command...") over a list of up to eight
visible rows of 38 pt and the hint "Only commands that can run right now are listed." Each row is
the command's title over its menu path, with its shortcut at the right; a title two rows share
names its menu after a dash (CommandPalette.displayTitles: "Black & White… — Adjustments"). The
list is a fresh walk of the main menu on every open (CommandPalette.commands), validated as
opening each menu would, so a disabled item is never listed. An empty query lists the recently
run commands first (CommandPaletteRecents; none in a take, which is an owned launch and neither
reads nor records them), then every other command in menu order but the app menu's, so it starts
with New..., and no row is selected until a key or an arrow; a query is scored by
CommandPalette.score (its start of a title, then inside a title, then its letters in order in a
title, initials first, then in the full path), best first, and once a title starts or contains
the query the looser matches are not listed. The field keeps the keys: the arrows move the
selection, Return runs the selected row and Escape closes the card. The selection follows the
pointer as it moves over the rows (CommandPaletteTableView; a row that slides under a still
pointer is not selected), and one click on a row runs it. A run closes the card first, then sends
the menu item's own action through the responder chain (NSApp.sendAction with the item as
sender), so the command does exactly what the menu does: the same handler, the same undo step and
the same Action step when recording. The card is a floating panel, so the driver searches it and
accepts it as key (DemoDriverTargets.isPanel), its rows are `{"row": title}` targets (the first
label with text, the title as shown), its table takes the driver's moves (it owns its mouse-moved
tracking area), and typed keys reach its field as the key window's.

Queries, scored by hand from the menus on a one-layer RGB photo with no selection:
- "auto": Auto Tone (Shift-Command-L), Auto Color (Shift-Command-B) and Auto Contrast
  (Option-Shift-Command-L), all under Image, start with it and are the only rows: looser matches
  of its letters in order are not listed beside them. Auto-Align and Auto-Blend Layers... need two
  layers and are not listed.
- "black": Black & White... under Image > Adjustments (Option-Shift-Command-B), then Black &
  White... under Layer > New Adjustment Layer: the same score, so menu order puts Image first,
  and `{"row": "Black & White… — Adjustments"}` is that first row. Its click opens
  BlackAndWhiteSheet over the window (420 x 441 pt; Cancel, Apply), and Apply rewrites the
  layer's pixels as one undo step.

The photo is hazy-deer.jpg (rebecca johnston on Unsplash, picsum 790), 3220 x 2147: a stag in
a misty park at sunrise, his body at about x 0.16-0.42 and y 0.38-0.83 of the frame, a stump in
the middle and dry grass below. Checked over MCP in a background instance of a renamed copy of
the Release app, 2026-12-06 (auto_tone, auto_color, auto_contrast, add_adjustment_layer
black_and_white, render): Auto Color lifts the haze, deepens the trees and the stag's coat and
cools the yellow cast (Auto Tone looks much the same); Black & White's
defaults then leave a clean grey picture. Auto Color took 0.48 s and the Black & White layer
0.27 s over MCP. hazy-park.jpg (Central Park through haze, picsum 1029) was tried first and
dropped: it already runs from black to white, so Auto Color barely changed it.

Layout: the default 1280 x 720 pt content (the palette and the sheet fit inside it), the photo
fitted. The palette covers the photo's middle from about 106 pt down, so the pointer rests on
the grass at the photo's bottom left while it opens, just left of the card while the Down arrow
and Return pick Auto Color (off the rows, which it would otherwise select), and on the stag once
it closes. Every
beat takes "zoom": False (typed keys and bare keys are not in the cursor file, so auto zoom has
little to plan from, and the result each line names is the whole photo); the typing beat takes a
focus on the rows the pointer rests on, at 1.3, where the palette's 13 pt titles and 10 pt paths
read at 1080p and its whole 540 pt width stays in the picture.
"""


def beats(width, height):
    """The app beats, for a photo of this size in pixels (hazy-deer.jpg is 3220 x 2147)."""
    def at(x, y):
        return [round(x * width / 3220), round(y * height / 2147)]

    # The grass at the bottom left, clear of the palette and above the caption bar (take 1's
    # y 2000 sat under the bar).
    corner = at(400, 1750)
    stag = at(900, 1080)     # the stag's shoulder, left of the palette's 370 pt edge
    # Points over the "auto" list, as photo pixels under the palette: at the take's fit (27 %,
    # the photo at x 136-1426 and y 131-991 of the 1080-line frame, 0.4006 lines a pixel) the
    # rows' titles sit at y 252, 308 and 365 with their paths 25 lines below, starting at x 585.
    # Measured on take 2's stills; the canvas target ignores the palette above it. The
    # highlight follows the pointer over the rows, so every point here is on Auto Tone's row
    # or off the card: the Down arrow must start from Auto Tone to pick Auto Color.
    beside_tone = at(1538, 302)            # x 752: right of "Image ▸ Auto Tone", title height
    beside_tone_path = at(1538, 365)       # x 752, y 277: right of "Image ▸ Auto Tone"
    # Left of the card's edge (x 555), level with Auto Tone's path: the glide off the rows
    # crosses Auto Tone's row only.
    left_of_rows = at(784, 365)            # x 450, y 277

    return [
        {
            "name": "Open the palette",
            "zoom": False,
            "say": "Press Command F, and the Command Palette opens. It lists only the commands "
                   "that can run right now.",
            "steps": [
                # Off the window's centre, where the palette opens; short, so the key still
                # lands on "Command F" (take 1's 1.6 s of wait and glide put it 1.6 s late).
                {"action": "move", "target": {"canvas": corner}, "glide": 0.45, "settle": 0.05},
                {"cue": "Command F", "lead": 0.3},
                # The chip sits higher than the default (bottom at 154 of 1080 lines, not 190),
                # so its right end clears the palette's field, whose top is at 156.
                {"action": "key", "keys": "cmd+f", "settle": 0.2,
                 "chip": {"text": "⌘F  ·  Tools ▸ Command Palette…", "y": 154}},
                # The empty query lists the menus' commands without the app menu's, New… first
                # (a take has no recent commands).
                {"action": "wait", "until": {"row": "New…"}, "timeout": 5,
                 "expect": 0.1, "settle": 0.2},
            ],
            "tail": 1.0,  # the open palette and its hint, through "right now"
        },
        {
            "name": "Type to find",
            "zoom": False,
            # Zoomed on the rows: at the window's fit the paths are 10 pt type.
            "focus": {"scale": 1.3, "beats": 1, "on": "moves"},
            "say": "Type a few letters. Auto brings Auto Tone, Auto Color and Auto Contrast to "
                   "the top, each with its menu and its shortcut.",
            "steps": [
                {"cue": "Type a few", "lead": 0.2},
                {"action": "type", "text": "auto", "rate": 6, "settle": 0.3},
                {"action": "wait", "until": {"row": "Auto Contrast"}, "timeout": 5,
                 "expect": 0.1, "settle": 0.2},
                # The pointer rests just right of the text it names, not on it: take 2's
                # `{"row"}` moves put the arrow over "Auto Tone" and "Auto Contrast" (a row
                # target aims at the middle of its text and takes no offset). Both points are
                # on Auto Tone's row, so the highlight stays on it.
                {"cue": "Auto Tone", "lead": 0.3},
                {"action": "move", "target": {"canvas": beside_tone}, "glide": 0.8,
                 "settle": 0.2},
                {"cue": "its menu", "lead": 0.3},
                {"action": "move", "target": {"canvas": beside_tone_path}, "glide": 0.6,
                 "settle": 0.3},
            ],
            "tail": 1.2,  # the three rows, their paths and shortcuts
        },
        {
            "name": "Run it",
            "zoom": False,
            # The highlight holds on Auto Color from "Down arrow" to "Return runs it", about 2 s.
            "say": "The Down arrow picks the second row, Auto Color. Return runs it, just as the "
                   "Image menu does. The haze lifts.",
            "steps": [
                # Off the rows, so the arrow and the highlight are what moves: straight left out
                # of the card along Auto Tone's row, which keeps it selected.
                {"action": "move", "target": {"canvas": left_of_rows}, "glide": 0.45,
                 "settle": 0.05},
                {"cue": "Down arrow", "lead": 0.2},
                {"action": "key", "keys": "down", "settle": 0.3,
                 "chip": {"text": "↓  ·  the next match"}},
                {"cue": "Return runs it", "lead": 0.2},
                {"action": "key", "keys": "return", "settle": 0.2,
                 "chip": {"text": "Return  ·  runs Auto Color"}},
                {"action": "wait", "until": "idle", "timeout": 10, "expect": 0.5,
                 "settle": 0.2},
                {"cue": "haze lifts", "lead": 0.3},
                {"action": "move", "target": {"canvas": stag}, "glide": 0.9, "settle": 0.3},
            ],
            "tail": 1.8,  # the clearer stag and trees
        },
        {
            "name": "Click a row",
            "zoom": False,  # the sheet opens over the window
            # The two Black & White rows show from "type black" until the click, about 2 s.
            "say": "Press Command F again and type black. A click on a row runs it too: Black "
                   "and White opens its dialog. Apply, and the photo is black and white.",
            "steps": [
                # The pointer rests on the stag from the last beat, left of the palette, so no
                # move comes before the key (take 1's 0.9 s move made it late).
                {"cue": "Command F again", "lead": 0.3},
                {"action": "key", "keys": "cmd+f", "settle": 0.2,
                 "chip": {"text": "⌘F  ·  Command Palette"}},
                {"action": "wait", "until": {"row": "New…"}, "timeout": 5,
                 "expect": 0.1, "settle": 0.1},
                {"cue": "type black", "lead": 0.4},
                {"action": "type", "text": "black", "rate": 6, "settle": 0.3},
                {"action": "wait", "until": {"row": "Black & White… — Adjustments"}, "timeout": 5,
                 "expect": 0.1, "settle": 0.2},
                # The glide starts on "runs it" and the click lands as the line goes on; the
                # highlight follows the pointer onto the row it clicks.
                {"cue": "runs it too", "lead": 0.6},
                # The first row, Image > Adjustments > Black & White... (Option-Shift-Command-B).
                {"action": "click", "target": {"row": "Black & White… — Adjustments"},
                 "glide": 0.8, "settle": 0.3},
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 10, "expect": 0.5,
                 "settle": 0.8},
                {"cue": "Apply", "lead": 0.3},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.8, "settle": 0.2},
                {"action": "wait", "until": "idle", "timeout": 10, "expect": 0.5,
                 "settle": 0.2},
                {"action": "move", "target": {"canvas": stag}, "glide": 0.9, "settle": 0.3},
                # The steps may outlast the line: hold the grey photo before the outro card.
                {"action": "wait", "seconds": 2.2},
            ],
        },
    ]


STORY = {
    "slug": "command-palette",
    "format": "short",
    "pages": ["command-palette"],  # the public-docs/screens pages it belongs on
    "photo": "hazy-deer.jpg",
    "captions": True,
    "title": {
        "kicker": "WORKFLOW",
        "title": "The Command Palette",
        "subtitle": "Run any menu command by typing its name.",
    },
    "intro": "Every command in Doctored's menus is a few keystrokes away.",
    "explain": [],  # the palette's own rows show the idea
    "beats": beats,
    "outro": {"say": "That's the Command Palette, in Doctored."},
    "youtube": {
        "title": "The Command Palette in Doctored",
        "description": "A quick tip: Tools > Command Palette (Command-F) finds any menu command "
                       "by name. It lists only the commands that can run right now, each with "
                       "its menu path and shortcut; the arrow keys pick a row, Return runs it, "
                       "and a click runs it too. Here Auto Color lifts the morning haze around "
                       "a stag, and Black & White opens its dialog straight from the palette."
                       "\n\nPhoto: rebecca johnston on Unsplash.",
        "tags": ["Doctored", "photo editing", "command palette", "keyboard shortcuts",
                 "Auto Color", "Black & White", "macOS"],
    },
}
