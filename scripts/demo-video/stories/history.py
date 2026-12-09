"""History and Snapshots: edits listed as states, a step back, a snapshot kept through a new
edit, and the two compared. A short quick tip (issue #90).

No explainer graphic: the two panels are the explanation. The app beats follow Window >
History... (EditorViewController.showHistory -> ImageDocument.showHistoryPanel), which opens
HistoryWindowController's panel (a JobEscapePanel, 420 x 410 pt of content, 420 x 442 pt with
its title bar, titled "History — <document>") and makes it key. Its table lists
`document.history.entries`, one 28 pt row each: a "● " marks the current state, "✎ " the
History Brush's source and " · Saved" the saved state, so the first row reads
"✎ Initial State · Saved". One click on a row navigates to it (`restoreSelected` ->
`navigateHistory`, the document's own Undo and Redo); a new edit then replaces the states
after it. Window > Snapshots... (EditorViewController.showSnapshots) opens
SnapshotsWindowController's panel (500 x 420 pt of content, its own minimum width, 500 x 452 pt
with its title bar; take 1 found it built 470 wide, and Auto Layout opened it 479 wide, so it is
now built at its minimum), titled "Snapshots — <document>": a list of "<name>  ·  <w> × <h>" rows and New…,
Restore, Rename…, Remove, Save… and Load…. New… asks for the name in an NSAlert sheet on the
panel (a text field holding "Snapshot", OK and Cancel) and adds a session snapshot of the whole editing
state (NamedSnapshots.create); a click on a row only selects it, and Restore (or a double
click) restores it as one more undoable state, "Restore “<name>”"
(NamedSnapshots.restore -> restoreEditingState).

The edits are three menu commands with no dialog, each one history state named as its menu
item: Image > Auto Tone (EditorViewController.autoTone, "Auto Tone"; no selection, so no
analysis question), Image > Adjustments > Sepia (applySepia, "Sepia") and Image > Flip
Horizontal (flipH, "Flip Horizontal").

The photo is hazy-deer.jpg (3220 x 2147, rebecca johnston on Unsplash): a red deer stag
looking up at the left (x 0.15-0.42, y 0.2-0.82 of the photo) beside a fallen stump (middle,
y 0.55-0.8), in a hazy, low-contrast park with the sun behind the trees at the right. Checked
over MCP (auto_tone, apply_filter sepia, create_snapshot, restore_history, flip,
restore_snapshot, undo, render) in a background instance of a renamed copy of the Release app,
2026-12-06: Auto Tone clears the haze (darker trees, a blue cast in the shadows, the deer's red
flank stronger), Sepia turns it brown and grey, back at Auto Tone the colour returns, Flip
Horizontal turns the stag to face left from the right-hand side, Restore of the snapshot brings
the sepia, unflipped stag back as "Restore “Sepia”", and Undo returns to the flip. Every step
took 0.05-0.25 s over MCP, so no beat waits for work. (The MCP sepia names its state "Apply
sepia"; the menu's is "Sepia".) The history read Initial State, Auto Tone, Flip Horizontal,
Restore “…” with the cursor back on Flip Horizontal after the Undo.

Layout: the take records 1600 x 900 pt of content (`content`). The History panel (442 pt tall)
goes to the top right and the Snapshots panel (452 pt) under it, both against the window's right
edge, over the Layers panel: 894 pt together, so neither fits under the other at the default
720 pt. The panels first open against the window's right edge, at the top of the panels column
(or where a panel of each kind was last left), so each menu step is followed at once by a `place`
(settle 0), as Window > Styles is in layer_styles.py. Take 1 showed the History panel for one
frame over the window's bottom left, where it then opened (the run moved it on its next tick), so
a `place` straight after a menu step with settle 0 now runs in the menu action's own pass
(`DemoRun.placeAtOnce`). The view is
zoom 0.25 (`view`): the fitted photo would reach x 1258 pt and lose its right edge under the
panels, while at a quarter it spans about x 270-1085 and y 195-732 pt, clear of both (the
Snapshots panel starts at x 1100). Captions go
under the photo (CAPTION), clear of the Snapshots panel's foot. The photo is opaque, so the
quarter zoom shows no checkerboard (#92).

What the driver and the take do for it (DV-21): the History and Snapshots panels float, and a
run searches only the panels of its own document and accepts them as key as it does the Styles
panel (before, the next step re-keyed the document window, which ordered it over both panels
while they shared its level); a `{"row": name}` target is a table row by its text, with the
marks above dropped; and the snapshot's name alert shows (`"alerts": "show"`) rather than being
answered "Snapshot" by DR_AUTOMATION_ALERTS, as a sheet on the Snapshots panel, which the run
reaches through the panel's sheet chain. Two row clicks land on the panel that is not key (Auto Tone after the
Snapshots panel was key, the snapshot after History), so they rely on the table taking a first
click into a panel that is not key; take 1 showed that it does, and that the name alert shows
inside the content where AppKit puts it (no centring was needed).
"""

DEER_FLIPPED = (0.73, 0.47)  # the stag's shoulder after Flip Horizontal (0.27 before)
STUMP = (0.50, 0.66)
SNAPSHOT = "Warm"            # the snapshot's name; no History row reads it
# The panels' top-left corners, as fractions of the 1600 x 900 pt content: History (420 x 442 pt
# with its title bar) against the top right, Snapshots (500 x 452 pt) under it, 4 pt apart, both
# flush with the window's right edge.
HISTORY_AT = [0.7375, 0.0]          # x 1180 pt
SNAPSHOTS_AT = [0.6875, 0.4956]     # x 1100, y 446 pt
# Under the photo (about x 320-1300 of the 1920 frame), clear of the Snapshots panel, which
# starts at x 1320 and reaches the frame's foot.
CAPTION = {"x": -150, "y": 410, "width": 980}


def beats(width, height):
    """The app beats, for a photo of this size in pixels (hazy-deer.jpg is 3220 x 2147)."""
    def at(point):
        return [round(width * point[0]), round(height * point[1])]

    return [
        {
            "name": "Edits become states",
            "zoom": False,  # the photo and the list change together: keep both in the picture
            "say": "Open Window, History. Every edit adds a state: Auto Tone clears the haze, "
                   "and Sepia tones it.",
            # "Window, History" is spoken 0.4 s in, so the beat opens on its cue.
            "steps": [
                {"cue": "Window, History", "lead": 0.3},
                # The panel opens against the window's right edge (or where one was last left)
                # and is set at the window's top right in the menu action's own pass, before it
                # shows there.
                {"action": "menu", "path": ["Window", "History…"], "settle": 0},
                {"action": "place", "window": "History — hazy-deer.jpg", "at": HISTORY_AT,
                 "settle": 0.5},
                {"action": "move", "target": {"row": "Initial State"}, "glide": 1.0,
                 "settle": 0.2},
                {"cue": "Auto Tone", "lead": 0.2},
                {"action": "menu", "path": ["Image", "Auto Tone"], "settle": 0.2},
                {"action": "move", "target": {"row": "Auto Tone"}, "glide": 0.6, "settle": 0.2},
                {"cue": "and Sepia", "lead": 0.1},
                {"action": "menu", "path": ["Image", "Adjustments", "Sepia"], "settle": 0.2},
                {"action": "move", "target": {"row": "Sepia"}, "glide": 0.6, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 2.0,  # hold the sepia photo and its row
        },
        {
            "name": "A snapshot",
            "zoom": False,
            # Session snapshots: "while you work", since only a saved .drsnapshot outlives
            # closing the document (the panel's own hint).
            "say": "Window, Snapshots keeps versions while you work. Click New, give it a name, "
                   "and it joins the list.",
            "steps": [
                {"cue": "Window, Snapshots", "lead": 0.3},
                {"action": "menu", "path": ["Window", "Snapshots…"], "settle": 0},
                {"action": "place", "window": "Snapshots — hazy-deer.jpg", "at": SNAPSHOTS_AT,
                 "settle": 0.4},
                {"cue": "Click New", "lead": 0.3},
                # New... asks its name question in a sheet on the panel; the field holds
                # "Snapshot", selected.
                {"action": "click", "target": {"button": "New…"}, "glide": 0.8, "settle": 0.3},
                {"cue": "give it a name", "lead": 0.2},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": SNAPSHOT, "rate": 8, "settle": 0.3},
                {"action": "click", "target": {"button": "OK"}, "glide": 0.6, "settle": 0.4},
                {"action": "move", "target": {"row": SNAPSHOT}, "glide": 0.8, "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 1.6,
        },
        {
            "name": "Step back, then a new edit",
            "zoom": False,
            "say": "Click Auto Tone to step back. A new edit, Flip Horizontal, replaces the "
                   "states after it.",
            "steps": [
                {"cue": "Click Auto Tone", "lead": 0.3},
                {"action": "click", "target": {"row": "Auto Tone"}, "glide": 1.0, "settle": 0.3},
                # Over the photo while the colour comes back.
                {"action": "move", "target": {"canvas": at(STUMP)}, "glide": 0.9, "settle": 0.2},
                {"cue": "Flip Horizontal", "lead": 0.2},
                {"action": "menu", "path": ["Image", "Flip Horizontal"], "settle": 0.3},
                # Sepia's row is gone: Flip Horizontal follows Auto Tone.
                {"action": "move", "target": {"row": "Flip Horizontal"}, "glide": 0.9,
                 "settle": 0.3},
            ],
            "caption": CAPTION,
            "tail": 2.0,
        },
        {
            "name": "Restore and compare",
            "zoom": False,
            # A whole sentence between Restore and Undo, so the restored sepia holds 2 s.
            "say": "The snapshot kept the sepia version. Select it, and click Restore: it comes "
                   "back as one more state. Undo returns to the flip.",
            "steps": [
                # To the snapshot's row while the first sentence is spoken: "Select it" and
                # "click Restore" are 0.9 s apart.
                {"action": "move", "target": {"row": SNAPSHOT}, "glide": 1.0, "settle": 0.2},
                {"cue": "Select it", "lead": 0.3},
                {"action": "click", "target": {"row": SNAPSHOT}, "glide": 0.2, "settle": 0.2},
                {"cue": "click Restore", "lead": 0.3},
                {"action": "click", "target": {"button": "Restore"}, "glide": 0.6,
                 "settle": 0.3},
                {"cue": "one more state", "lead": 0.2},
                {"action": "move", "target": {"row": f"Restore “{SNAPSHOT}”"}, "glide": 0.9,
                 "settle": 0.3},
                {"cue": "Undo", "lead": 0.1},
                {"action": "key", "keys": "cmd+z", "settle": 0.3},
                {"action": "move", "target": {"canvas": at(DEER_FLIPPED)}, "glide": 1.0,
                 "settle": 0.4},
            ],
            "caption": CAPTION,
            "tail": 2.2,  # hold the flipped colour photo after the Undo
        },
    ]


STORY = {
    "slug": "history",
    "format": "short",
    "pages": ["history-window", "snapshots-window"],  # the public-docs/screens pages
    "photo": "hazy-deer.jpg",
    "captions": True,
    # The two panels stack at the right: 442 + 452 pt need more than the default 720 pt.
    "content": [1600, 900],
    "view": {"zoom": 0.25},  # the photo clear of both panels
    "alerts": "show",        # New...'s name question shows, rather than answering "Snapshot"
    "title": {
        "kicker": "HISTORY",
        "title": "History and Snapshots",
        "subtitle": "Step back to any state, and keep the versions you like.",
    },
    "intro": "History lists every edit, and a snapshot keeps a version while you work.",
    "explain": [],  # the two panels explain themselves
    "beats": beats,
    "outro": {"say": "That's History and Snapshots, in Doctored."},
    "youtube": {
        "title": "History and Snapshots in Doctored",
        "description": "A quick tip: Window > History lists every edit as a state, and a click "
                       "on a state steps back to it; a new edit then replaces the states after "
                       "it. Window > Snapshots keeps a version of the whole image for the "
                       "session, so it survives that new edit, and Restore brings it back as "
                       "one more state.\n\nPhoto: rebecca johnston on Unsplash.",
        "tags": ["Doctored", "photo editing", "history", "undo", "snapshots", "macOS"],
    },
}
