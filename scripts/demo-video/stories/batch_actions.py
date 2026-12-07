"""Actions and Batch: three edits recorded as an action, played on a second photo, then run over
a folder of four (issue #90).

The explainer draws the three ideas (graphics/dr-actions.js: each edit landing as a step with
its settings, the steps played in order on another picture, and a folder played into another
folder); the app beats then do them in Doctored through the demo driver.

What the beats follow:
- File > Automate > Start Recording (AppDelegate.toggleActionRecording) starts the recorder
  and shows the Actions window (ActionsWindowController.show, 520 x 560 pt of content, 588 pt
  with its title bar, centred on the screen the first time in a launch). Its pop-up switches to
  the recording, "● Recording — 0 steps", over "No steps yet. Record some, or write them with
  Edit JSON."; every edit lands as a row (ActionStepCellView: the number, an enabled box, the
  step's name over a mono line naming its tool) and the list scrolls to it.
- The edits, in order: Image > Auto Tone (EditorViewController.autoTone, no dialog, recorded
  as auto_tone, "Auto Tone"); Filters > Sharpen > Sharpen (applySharpen, no dialog, amount
  1.5), "Apply Filter: sharpen"; Image > Adjustments > Black & White... (BlackAndWhiteSheet,
  Tint `{"button": "Tint"}` turns on the factory #998a66, Apply), recorded as apply_filter
  black_and_white with {tint, tint_color}, "Apply Filter: black and white". The rows name the
  tool, not the menu command (reported).
- The footer's icon buttons (GhostButton: no title, a tooltip) are Start/Stop Recording, Save
  Recording as an Action..., Play on the front document, New, Duplicate, Delete, Edit JSON,
  Parameters, Package and Import. Stop ends the session (the pop-up reads "Unsaved recording —
  3 steps"); Save asks for the name in an NSAlert sheet on the Actions window (a field holding
  "Recording", Save and Cancel; ActionsViewController.promptForName), and the saved action
  becomes the window's subject ("Saved “Sepia Look”" in the status line).
- Play (playSelectedAction) runs the subject on ActionPlayer.frontDocument(), the main
  window's document, one History state per step (`.perStep`); its report goes to the status
  line.
- File > Automate > Batch... (BatchWindowController.present) runs the Batch window app-modally
  (ModalCardWindowController, 480 pt wide). Action is the library's first action; each Choose...
  opens an NSOpenPanel run modally inside the card's session (chooseFolder) and the path
  readout beside it says "<path> — 4 images"; Format is the export accessory's pop-up (PNG by
  default, so the story picks JPEG); Run swaps in the run pane (status, progress bar) and, when
  the run ends, its report and Done (hidden until then).

Measured over the MCP mirror (start_recording, auto_tone, apply_filter, stop_recording,
run_action, run_batch, render) in a background instance of a renamed copy of the Release app,
2026-12-06: on blue-van.jpg (2000 x 1125) the three edits took 0.09 (Auto Tone), 0.15 (Black &
White) and 0.08 s (Sharpen), and the recording saved as three steps (auto_tone with
analysis_scope whole_target; apply_filter black_and_white {tint: true, tint_color: #998a66};
apply_filter sharpen amount 1.5; the story records Sharpen second, before the Black & White
sheet, which changes nothing visible at the fit zoom). Played on
red-tram.jpg (2048 x 1367) in 0.21 s, the red tram turns the same warm black and white. The
batch over photos/batch-demo (four 1500 x 1000 JPEGs) to JPEG wrote all four in 1.43 s,
"Finished — 4 written". Both the play and the batch warn "recorded at 2000 x 1125, played on
... — absolute coordinates were not remapped" although none of the three steps has a coordinate
(ActionPlayer.mismatchNote compares only the canvas sizes): the Actions window's status line and
the Batch report show it, and the narration does not mention it.

What the story uses that the driver and builder gained for it (DV-22):
- The Actions window as a window the run searches, accepts as key and keeps above the
  document: it was an ordinary NSWindow, so a run neither found its buttons nor passed its
  front check, and re-keying the document window ordered the document over it. It is now a
  floating utility panel like Window > Styles (which also keeps it in sight while a person
  records, and leaves the document the main window); its NSAlert name sheet is searched too.
- Identifiers on its footer buttons: `actions.stop`, `actions.saveRecording`, `actions.play`
  (and `actions.record`), as Paths has `paths.<...>`.
- A beat key `document` (red-tram.jpg, opened before the take by the story's `open`), which
  moves the runs to that document: the builder sets its view and runs demo_prepare on it, so its
  window takes the main window's frame and the recording does not move.
- The Batch window's Choose... buttons and readouts by id (`batch.input`, `batch.output`,
  `batch.inputPath`, `batch.outputPath`, `batch.report`) and the export accessory's Format pop-up
  (`export-options.format`).
- `panel {answer: "choose", folder, ahead: true}` before each Choose... click: the folder is the
  chooser's answer and no open panel shows. Take 1 showed the panel (`seconds`, then `ok:`):
  its sidebar named the person's home folder and Mac and listed recent files, and the `ok:`
  brought up "The open file operation failed to connect to the open and save panel service".
  A relative folder is in the photos folder (copied into the take's private folder first, so
  the readout shows no home path); "$EXPORTS" is the take's Exports folder
  (DR_DEMO_SAVE_FOLDER), emptied before each attempt, whose files report.json's take.exports
  lists.

Layout: the take records 1600 x 900 pt of content (`content`): the Batch card's setup pane is
about 809 pt tall with its title bar (the public-docs capture, 960 x 1618 px), past the default
720. The Actions window goes to the window's right edge, over the Layers panel (`ACTIONS_AT`, x
1080-1600, y 0-588 pt). The photos are zoomed so they end left of it: the canvas is centred at
about x 677 pt (history.py's quarter-zoom measurement), so blue-van at 0.375 spans about x
302-1052 and y 252-674 pt, and red-tram at 0.36 about x 308-1046. The photos are opaque, so a
fractional zoom shows no checkerboard (#92). Black & White's sheet (420 x 441 pt) is centred in
the window, over the photo's middle: its preview shows in the strip left of it, and the whole
photo after Apply. The Batch card is centred over the window (DemoDriver.placeModal), about x
560-1040 pt, so captions in its beats go left of it (`LEFT_CAPTION`) and the Actions window stays
in sight on the right.
"""

SIZE = 1000
TRAM = "red-tram.jpg"       # the photo it is played on (2048 x 1367)
TRAM_SIZE = (2048, 1367)
ACTION = "Sepia Look"
# The Actions window's top-left corner as fractions of the 1600 x 900 pt content: flush with
# the window's right edge (520 pt wide) and its top.
ACTIONS_AT = [0.675, 0.0]
# Left of the Batch card (x 672-1248 of the 1920 frame): a 520 px box centred at x 310.
LEFT_CAPTION = {"x": -650, "y": 250, "width": 520}
# The recording beats' rows: `{"row": "1"}` is the step's number label, the first label with
# text in an ActionStepCellView (DemoDriverTargets.rowLabel).
STEP = [{"row": "1"}, {"row": "2"}, {"row": "3"}]


def card(stage, title, footer, words, **extra):
    """A dr-actions overlay centred across the 1920 x 1080 frame, 50 px above its middle so a
    two-line caption clears the card's footer. Its box is size + 52 wide and 0.62 size + 111
    tall; `words` light its parts as the narration speaks them (`mark_words`)."""
    height = SIZE * 0.62 + 111
    props = {"stage": stage, "title": title, "footer": footer, "size": SIZE, "action": ACTION,
             "x": (1920 - SIZE - 52) / 2, "y": (1080 - height) / 2 - 50, **extra}
    return {"name": "dr-actions", "props": props, "mark_words": words}


def beats(width, height):
    """The app beats, for blue-van.jpg's size in pixels (2000 x 1125)."""
    van = [round(width * 0.5), round(height * 0.5)]                    # the van's side
    tram = [round(TRAM_SIZE[0] * 0.5), round(TRAM_SIZE[1] * 0.42)]     # the tram's front
    return [
        {
            "name": "Start Recording",
            "zoom": False,  # the photo and the Actions window both matter
            "say": "Choose File, Automate, Start Recording. The Actions window opens, recording.",
            "steps": [
                {"action": "wait", "seconds": 0.2},
                {"action": "move", "target": {"canvas": van}, "glide": 0.6, "settle": 0.1},
                {"cue": "Choose File", "lead": 0.3},
                # The window opens centred on the screen and is set at the right edge in the
                # menu action's own pass (a place straight after a settle-0 menu step).
                {"action": "menu", "path": ["File", "Automate", "Start Recording"],
                 "settle": 0},
                {"action": "place", "window": "Actions", "at": ACTIONS_AT, "settle": 0.6},
                {"cue": "recording", "lead": 0.2},
                {"action": "move", "target": {"button": "● Recording — 0 steps"}, "glide": 0.9,
                 "settle": 0.4},
            ],
            "tail": 1.4,
        },
        {
            "name": "Auto Tone and Sharpen",
            "zoom": False,
            "say": "Now edit as usual: Image, Auto Tone, then Filters, Sharpen. Each lands as a "
                   "step.",
            "steps": [
                {"cue": "Image, Auto Tone", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Auto Tone"], "settle": 0.3},
                {"action": "move", "target": STEP[0], "glide": 0.8, "settle": 0.1},
                {"cue": "Filters, Sharpen", "lead": 0.3},
                {"action": "menu", "path": ["Filters", "Sharpen", "Sharpen"], "settle": 0.3},
                {"cue": "Each lands", "lead": 0.2},
                {"action": "move", "target": STEP[1], "glide": 0.6, "settle": 0.4},
            ],
            "tail": 1.2,
        },
        {
            "name": "Black & White",
            "zoom": False,  # in the sheet
            "say": "Then Image, Adjustments, Black & White. Turn on Tint for a warm tone, and "
                   "Apply.",
            "steps": [
                {"cue": "Image, Adjustments", "lead": 0.3},
                {"action": "menu", "path": ["Image", "Adjustments", "Black & White…"],
                 "settle": 0.2},
                {"action": "wait", "until": {"button": "Apply"}, "timeout": 20, "settle": 0.4},
                {"cue": "Turn on Tint", "lead": 0.3},
                # "state": the box is a toggle, so the click only ever turns it on.
                {"action": "click", "target": {"button": "Tint"}, "state": True, "glide": 0.8,
                 "settle": 1.2},
                {"cue": "and Apply", "lead": 0.2},
                {"action": "click", "target": {"button": "Apply"}, "glide": 0.7, "settle": 0.4},
                {"action": "move", "target": STEP[2], "glide": 0.8, "settle": 0.4},
            ],
            "tail": 1.6,  # hold the warm black and white van and its row
        },
        {
            "name": "Stop and save",
            "zoom": False,
            "say": "Click Stop, then Save, and name it Sepia Look.",
            "steps": [
                {"cue": "Click Stop", "lead": 0.3},
                {"action": "click", "target": {"id": "actions.stop"}, "glide": 0.9,
                 "settle": 0.4, "chip": {"text": "Stop Recording"}},
                {"cue": "then Save", "lead": 0.2},
                {"action": "click", "target": {"id": "actions.saveRecording"}, "glide": 0.6,
                 "settle": 0.3, "chip": {"text": "Save Recording as an Action…"}},
                # The name question, a sheet on the Actions window (`"alerts": "show"`); its
                # field holds "Recording".
                {"action": "wait", "until": {"button": "Save"}, "timeout": 10, "settle": 0.2},
                {"cue": "name it", "lead": 0.2},
                {"action": "key", "keys": "cmd+a", "settle": 0.1},
                {"action": "type", "text": ACTION, "rate": 9, "settle": 0.3},
                # The pop-up then names the saved action; the pointer rests by it.
                {"action": "click", "target": {"button": "Save"}, "glide": 0.6, "settle": 0.4},
            ],
            "tail": 1.8,
        },
        {
            "name": "Play on another photo",
            "zoom": False,
            # The builder's own: the runs move to the tram's window, which takes the van's
            # window's frame before the beat starts.
            "document": TRAM,
            "say": "Here's another photo. Click Play, and the same three steps run on it.",
            "steps": [
                {"action": "wait", "seconds": 0.3},
                {"action": "move", "target": {"canvas": tram}, "glide": 1.0, "settle": 0.2},
                {"cue": "Click Play", "lead": 0.3},
                {"action": "click", "target": {"id": "actions.play"}, "glide": 0.9,
                 "settle": 0.5, "chip": {"text": "Play"}},
                {"cue": "the same three steps", "lead": 0.2},
                {"action": "move", "target": {"canvas": tram}, "glide": 1.0, "settle": 0.4},
            ],
            "tail": 2.0,  # hold the toned tram
        },
        {
            "name": "Batch",
            "zoom": False,  # the card opens at the beat's start
            "caption": LEFT_CAPTION,
            "say": "For a whole folder, choose File, Automate, Batch. The action is chosen.",
            "steps": [
                {"cue": "choose File", "lead": 0.3},
                {"action": "menu", "path": ["File", "Automate", "Batch…"], "settle": 0.2},
                {"action": "wait", "until": {"button": "Run"}, "timeout": 10, "settle": 0.2},
                {"cue": "The action", "lead": 0.2},
                # The card's Action pop-up, titled with its item (searched before the Actions
                # window's pop-up of the same title: the modal card comes first).
                {"action": "move", "target": {"button": ACTION}, "glide": 0.8, "settle": 0.3},
            ],
            "tail": 1.2,
        },
        {
            "name": "Folders",
            "zoom": False,  # in the card
            "caption": LEFT_CAPTION,
            "say": "Choose the input folder, with four photos, and an output folder for the "
                   "copies.",
            "steps": [
                # Each folder is chosen ahead (`ahead`), so Choose… shows no open panel: take 1's
                # panel showed the person's sidebar (home folder, Mac, recent files), and its
                # `ok:` brought up "The open file operation failed to connect to the open and
                # save panel service". The chip on the click says what was chosen.
                {"action": "panel", "answer": "choose", "folder": "batch-demo", "ahead": True,
                 "settle": 0},
                {"cue": "Choose the input folder", "lead": 0.3},
                {"action": "click", "target": {"id": "batch.input"}, "glide": 0.8,
                 "settle": 0.5, "chip": {"label": "INPUT FOLDER", "text": "batch-demo"}},
                {"cue": "four photos", "lead": 0.2},
                {"action": "move", "target": {"id": "batch.inputPath"}, "glide": 0.5,
                 "settle": 0.3},
                {"action": "panel", "answer": "choose", "folder": "$EXPORTS", "ahead": True,
                 "settle": 0},
                {"cue": "an output folder", "lead": 0.3},
                {"action": "click", "target": {"id": "batch.output"}, "glide": 0.6,
                 "settle": 0.5, "chip": {"label": "OUTPUT FOLDER", "text": "Exports"}},
                {"action": "move", "target": {"id": "batch.outputPath"}, "glide": 0.5,
                 "settle": 0.3},
            ],
            "tail": 1.6,  # hold both readouts
        },
        {
            "name": "Run",
            "zoom": False,  # in the card
            "caption": LEFT_CAPTION,
            "say": "Set Format to JPEG, and click Run.",
            "steps": [
                {"cue": "Set Format", "lead": 0.3},
                {"action": "choose", "target": {"id": "export-options.format"}, "item": "JPEG",
                 "glide": 0.7, "settle": 0.3},
                {"cue": "click Run", "lead": 0.2},
                {"action": "click", "target": {"button": "Run"}, "glide": 0.7, "settle": 0.1},
                # Four 1500 x 1000 files took 1.43 s over MCP and about 1.4 s in take 3; Done
                # shows when the run ends. The report's line is its own beat, so it is spoken
                # once the report is up: take 3 said "The report lists all four" over "File 3
                # of 4".
                {"action": "wait", "until": {"button": "Done"}, "timeout": 60, "expect": 1.5,
                 "settle": 0.2},
            ],
            "tail": 0.3,
        },
        {
            "name": "Report",
            "zoom": False,  # in the card
            "caption": LEFT_CAPTION,
            "say": "The report lists all four. Click Done.",
            "steps": [
                {"action": "move", "target": {"id": "batch.report", "at": [0.35, 0.6]},
                 "glide": 0.7, "settle": 0.4},
                {"cue": "Click Done", "lead": 0.2},
                # Closed, so the take can close its documents.
                {"action": "click", "target": {"button": "Done"}, "glide": 0.6, "settle": 0.6},
            ],
            "tail": 1.0,
        },
    ]


STORY = {
    "slug": "batch-actions",
    "format": "long",
    "pages": ["batch"],
    "photo": "blue-van.jpg",
    # The builder's own (see the docstring): the second photo, opened behind the first before
    # the take, with its own view; the "Play on another photo" beat moves the runs to it.
    "open": [{"path": TRAM, "view": {"zoom": 0.36}}],
    "captions": True,
    # The Batch card is about 809 pt tall with its title bar, past the default 720 pt.
    "content": [1600, 900],
    "view": {"zoom": 0.375},  # the van clear of the Actions window at the right
    "alerts": "show",         # Save Recording's name question shows, rather than "Recording"
    "title": {
        "kicker": "FILE ▸ AUTOMATE",
        "title": "Actions and Batch",
        "subtitle": "Record your edits once, then play them on any photo, or a whole folder.",
    },
    "intro": "Make your edits once, then play them on any photo, or a whole folder.",
    "explain": [
        {
            "name": "Record",
            "say": "An action is a list of steps. Start Recording, edit once, and each edit "
                   "lands in the list with its settings.",
            "overlays": [card("record", "RECORD AN ACTION", "FILE ▸ AUTOMATE ▸ START RECORDING",
                              ["Start Recording", "edit once", "with its settings"])],
        },
        {
            "name": "Play",
            "say": "Play runs those steps on whichever picture is in front, one after another.",
            "overlays": [card("play", "PLAY IT ON ANOTHER PICTURE", "ACTIONS WINDOW ▸ PLAY",
                              ["Play runs", "whichever picture", "one after another"])],
        },
        {
            "name": "Batch",
            "say": "Batch plays it on every image in a folder, and writes each result to "
                   "another. The originals stay as they were.",
            "overlays": [card("batch", "BATCH A FOLDER", "FILE ▸ AUTOMATE ▸ BATCH",
                              ["every image", "writes each result", "The originals"])],
        },
    ],
    "beats": beats,
    "outro": {"say": "That's Actions and Batch, in Doctored."},
    "youtube": {
        "title": "Actions and Batch in Doctored: record edits once, apply them to a folder",
        "description": "File > Automate > Start Recording opens the Actions window, and every "
                       "edit you make lands in it as a step with its settings: here Auto Tone, "
                       "Sharpen and a tinted Black & White. Stop, save it as an action, and "
                       "Play runs the same steps on any open photo. File > Automate > Batch "
                       "plays the action on every image in a folder and writes a copy of each "
                       "into another folder, leaving the originals as they were.\n\n"
                       "Photos: Kyle Szegedi, Gabriel Garcia Marengo, Christian Joudrey, "
                       "Vladimir Kudinov, Joshua Earle and Andrea Boldizsar on Unsplash.",
        "tags": ["Doctored", "photo editing", "actions", "batch processing", "automation",
                 "macro", "black and white", "macOS"],
    },
}
