"""Recover Unsaved Work: edits that were never saved come back after an unexpected quit. A short
quick tip (issue #90).

What the code does (RecoveryCoordinator.swift): while a document has unsaved changes (or session
snapshots), the coordinator's half-second tick starts a recovery checkpoint once the first
change it has not yet copied is `interval` old (DR_RECOVERY_INTERVAL_SECONDS, 30 s by default),
and writes it on the BackgroundWork worker into the recovery folder (DR_RECOVERY_DIR, the take's
private folder; Application Support/Doctored/Recovery otherwise), under a flock lease the open
document holds. A normal close or a clean save removes the copy; a quit that closes nothing
(a crash, a kill) leaves it, and the OS drops the lease. At launch, `start()` shows the Recover
Unsaved Work window by itself when the folder holds a copy no live instance leases; File >
Recover Unsaved Work... (showRecoveryWindow) shows it any time. The window
(RecoveryWindowController) is a 640 x 360 pt NSPanel with its title bar, centred on the screen:
a status line ("Recovery copies keep unsaved edits, layers and session snapshots; one is written
about every 30 seconds while a document has unsaved changes. Recover Copy opens the chosen copy as
a new, unsaved document and leaves the original file unchanged. Undo history is not kept, so the
recovered document's History starts at the recovered state."), a table with one wrapping label
per copy (its title, then the date and time it was written), and Refresh, Save Recovery Now,
Discard All..., Discard... and Recover Copy. The newest copy is selected when it opens; Recover
Copy is the default button and a double-click recovers. Recover Copy (`recover(id:show:)`) reads
the copy on the worker ("Opening Recovery"), installs its editing state in a new untitled native
document titled "<name> (Recovered)", unsaved, with every layer and session snapshot but not the
undo history (its History shows Initial State), and leases the copy, so the list empties and the
window closes.

How the take shows it honestly: the copy must come from an earlier launch that quit without
closing. The story's `unsaved_session` (DV-23, `take.seed_recovery`) runs, before each attempt, a background
launch of the take's own app copy on the take's private folders (the same recovery folder): it
opens the photo, makes the `setup` edits over MCP (add_adjustment_layer and add_text_layer, the
UI's own commits), waits until get_recovery_status reports the automatic copy written (state
"protected", not pending: 30.0 s after the edits, measured), and is ended with SIGKILL, an
unexpected quit that closes nothing. The take's instance, already running, then lists that copy
in File > Recover Unsaved Work... . Each attempt needs its own: closing the recovered document at
an attempt's end removes the copy, as a person's close would. A failed attempt that never
recovered leaves its copy, so the seeding first discards every copy the take's instance lists
(discard_recovery with all, Discard All...'s twin), or the window would list two.

The window is no sheet, modal or floating panel, so the driver searches it and accepts it as
key by its controller (DemoDriverTargets.isPanel, DV-23), and its rows are one two-line label,
so a `{"row"}` name is the label's first line, the copy's title (rowLabel, DV-23). The menu
step's settle is 0 and the `place` after it runs in the menu action's own pass
(DemoRun.placeAtOnce), so no frame shows the window at the screen's centre. The recovered
document's window opens on the recorded frame (DemoDriver.placeNewEditor), and the last beat
moves to it (`"document": "new"`), after the Recover Copy beat ends on a wait that posts
nothing.

The photo is orange-chair.jpg (Jeff Sheldon on Unsplash), 4000 x 3000: a light wooden desk
seen from above, running from the top left to the bottom right, with a leather notebook, two
black rulers and a white marker on it; an orange chair at the left, a pale wooden floor below.
The previous session's edits: a Black & White adjustment layer (the defaults) and the title
"MAKER'S DESK" (Helvetica Neue, weight 9, 280 px, #e8572a, the chair's orange) at (220, 2480),
on the floor at the bottom left (its bounds about x 220-2350, y 2550-2760, clear of the chair's
legs, which end near y 2300). Checked in background instances of a renamed copy of the Release
app, 2026-12-06: the edits took 1.2 s over MCP; the automatic copy was written 30.0 s later
(serial 7, 22.3 MB in 218 tiles); after SIGKILL a second launch on the same folder listed it as
"orange-chair.jpg"; recover_document took 1.4 s and opened "orange-chair (Recovered)", unsaved,
with Background, Black & White and MAKER'S DESK, its History at Initial State, and the list
empty; closing it with discard_changes removed the copy's folder. The renders: the original in
colour, the recovered copy black and white with the orange title.

Layout: the default 1280 x 720 pt content, the photo fitted (about x 87-940, y 53-692 pt). The
window goes over the canvas's middle, at x 192, y 180 pt (its title bar below the menu chip,
which ends at y 127 pt, and its foot at about y 572 pt, above the caption bar), with the Layers
panel's single Background row still in view at the right. The pointer rests beside the copy's
row, on the list's id (`recovery.list`), not on the row: a `{"row"}` aims at the middle of the
two-line label, and take 1's arrow there hid the date's year. The recovered title sits where
the caption bar would be, so the line about the result belongs to the last beat, whose
captions go over the top of the photo (take 1 spoke it in the Recover Copy beat, and its
caption covered the title). Recover Copy shows the "Opening Recovery" progress panel for about
1.5 s, at the top of the recorded frame.
The explainer is dr-recover.js (edits, a recovery copy, an unexpected quit, the next launch).
A background parse of every run (each with a bogus last step) passed, and `wait {until}`
resolved the Layers rows Background, Black & White and MAKER'S DESK; the window's row and
Recover Copy need the driver needs above and a take. `--plan` (2026-12-07): about 52 s.
Take 2 (2026-12-07) is the cut: 53.9 s at -14.0 LUFS, peaks -1.9 dBTP, no limiting; the
seeded copy was written about 34 s after the session launched.
"""

PHOTO_TITLE = "orange-chair.jpg"   # the copy's title in the window's list (displayName)
TEXT = "MAKER'S DESK"
ADJUSTMENT = "Black & White"
PANEL = "Recover Unsaved Work"
PANEL_AT = [0.15, 0.25]            # x 192, y 180 pt of the 1280 x 720 content
# The window's list (its scroll view, 604 x 252 pt): a point in its first, 44 pt row, right of
# the two-line label's text (the date ends about 0.21 of the way across).
LIST_BESIDE_ROW = {"id": "recovery.list", "at": [0.27, 0.09]}
# The caption bar over the canvas (centre x about 770 of the 1920 frame), clear of the Layers
# panel's column; in the last beat, over the top of the photo, clear of the title at its foot.
CAPTION = {"x": -190, "y": 410, "width": 1100}
CAPTION_TOP = {"x": -190, "y": -392, "width": 1100}
# The previous session's edits, made over MCP in the launch that is then killed.
EDITS = [
    {"tool": "add_adjustment_layer", "args": {"op": "black_and_white"}},
    {"tool": "add_text_layer", "args": {"text": TEXT, "font": "Helvetica Neue", "weight": 9,
                                        "size": 280, "color": "#e8572a", "x": 220, "y": 2480}},
]


def card(words):
    """The dr-recover overlay, centred across the 1920 frame and above the caption bar."""
    props = {"title": "RECOVER UNSAVED WORK", "footer": "FILE  ▸  RECOVER UNSAVED WORK…",
             "width": 1500, "x": 210, "y": 190}
    return {"name": "dr-recover", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (orange-chair.jpg is 4000 x 3000)."""
    def at(x, y):
        return [round(x * width / 4000), round(y * height / 3000)]

    notebook = at(2560, 1000)   # the leather notebook on the desk
    title_end = at(2480, 2700)  # just right of the title's last letter (bounds end near x 2350)
    return [
        {
            "name": "The saved photo",
            "zoom": False,  # the whole photo and its one layer
            "say": "Doctored quit before this photo's edits were saved. The file is just as it "
                   "was.",
            "steps": [
                {"action": "move", "target": {"canvas": notebook}, "glide": 0.8, "settle": 0.3},
                {"cue": "just as it was", "lead": 0.3},
                # The Layers panel's one row: no Black & White, no title.
                {"action": "move", "target": {"row": "Background"}, "glide": 0.8, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 1.0,
        },
        {
            "name": "Open the window",
            "zoom": False,  # the window over the photo
            "say": "Choose File, Recover Unsaved Work. It lists each copy left behind, and "
                   "when it was written.",
            "steps": [
                {"cue": "File, Recover", "lead": 0.3},
                # Over the canvas's middle in the menu action's own pass (DemoRun.placeAtOnce).
                {"action": "menu", "path": ["File", "Recover Unsaved Work…"], "settle": 0},
                {"action": "place", "window": PANEL, "at": PANEL_AT, "settle": 0.3},
                {"cue": "each copy left behind", "lead": 0.2},
                # Beside the row's text rather than on it: a `{"row"}` aims at the middle of the
                # two-line label, and take 1's arrow there hid the year of its date.
                {"action": "move", "target": LIST_BESIDE_ROW, "glide": 0.8, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 1.0,
        },
        {
            "name": "Recover Copy",
            "zoom": False,  # the window, then the recovered copy on the whole frame
            # The result's line is the next beat's, whose captions go over the top of the
            # photo: at the foot, take 1's caption sat over the recovered title.
            "say": "Select it, and click Recover Copy.",
            "steps": [
                {"cue": "Select it", "lead": 0.2},
                # The newest copy is already selected; the click shows the choice.
                {"action": "click", "target": {"row": PHOTO_TITLE}, "glide": 0.4, "settle": 0.3},
                {"cue": "click Recover Copy", "lead": 0.3},
                {"action": "click", "target": {"button": "Recover Copy"}, "glide": 0.7,
                 "settle": 0.2},
                # The copy is read on the worker ("Opening Recovery", about 1 s), then its
                # window opens on the recorded frame. A wait posts nothing, so the run does not
                # re-key the original's window over it; the tail holds it.
                {"action": "wait", "until": "idle", "timeout": 20, "expect": 1.5, "settle": 0.2},
            ],
            "caption": CAPTION,
            "tail": 1.6,
        },
        {
            "name": "Every layer is back",
            "document": "new",  # orange-chair (Recovered), on the recorded frame
            "zoom": False,  # the photo and the Layers panel together
            "say": "The edits open in a new, unsaved copy; the original stays unchanged. Every "
                   "layer is back, the Black & White and the title.",
            "steps": [
                {"cue": "the Black & White", "lead": 0.4},
                {"action": "move", "target": {"row": ADJUSTMENT}, "glide": 0.8, "settle": 0.3},
                {"cue": "and the title", "lead": 0.3},
                {"action": "move", "target": {"row": TEXT}, "glide": 0.6, "settle": 0.6},
                # Then the title itself, the pointer resting just past its last letter.
                {"action": "move", "target": {"canvas": title_end}, "glide": 0.9, "settle": 0.3},
                {"action": "wait", "seconds": 1.6},
            ],
            "caption": CAPTION_TOP,
        },
    ]


STORY = {
    "slug": "recover-work",
    "format": "short",
    "pages": ["recover-unsaved-work"],  # the public-docs/screens pages it belongs on
    "photo": "orange-chair.jpg",
    "captions": True,
    # The earlier launch that leaves the copy (DV-23): before each attempt, once the
    # take's instance has discarded any copy a failed attempt left, a background launch of the
    # take's app copy on the take's private folders opens the photo, makes these MCP calls,
    # waits for the automatic recovery copy ("auto"; "now" would call write_recovery, Save
    # Recovery Now's twin) for at most `timeout` s, and is killed with SIGKILL.
    "unsaved_session": {"setup": EDITS, "checkpoint": "auto", "timeout": 75},
    "title": {
        "kicker": "FILE",
        "title": "Recover Unsaved Work",
        "subtitle": "Unsaved edits come back after an unexpected quit.",
    },
    "intro": "Here's how Doctored brings back edits you never saved.",
    "explain": [
        {
            "name": "A copy every thirty seconds",
            "say": "With unsaved changes, Doctored writes a recovery copy about every thirty "
                   "seconds. After an unexpected quit, the next launch offers it back.",
            "overlays": [card(["unsaved changes", "a recovery copy", "an unexpected quit",
                               "the next launch"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Recover Unsaved Work, in Doctored."},
    "youtube": {
        "title": "Recover unsaved work after a crash in Doctored",
        "description": "A quick tip: while a document has unsaved changes, Doctored writes a "
                       "recovery copy about every thirty seconds. If the app quits "
                       "unexpectedly, the next launch opens Recover Unsaved Work, and File > "
                       "Recover Unsaved Work lists the copies any time. Select one and click "
                       "Recover Copy: the edits open as a new, unsaved copy with every layer, "
                       "and the original file stays unchanged.\n\nPhoto: Jeff Sheldon on "
                       "Unsplash.",
        "tags": ["Doctored", "photo editing", "recovery", "crash recovery", "autosave",
                 "macOS"],
    },
}
