# Writing a feature-video storyboard

For whoever writes the next `stories/<name>.py`. Every driver step, target and builder key, and
why each exists, is in [designs/demo-video-driver.md](../../designs/demo-video-driver.md)
(DV-1..DV-25). Copy the newest storyboards: `paths_pen.py`, `layer_styles.py`, `text.py`,
`export.py` (long) and `quick_mask.py`, `history.py`, `channel_mixer.py`, `lens_correction.py`
(short); `merge_hdr.py` and `batch_actions.py` move between documents. Each opens with a
docstring naming the code path its beats follow (the controller, the menu action) and the
photo's geometry its strokes were designed on.

## Formats

Set `"format"` and `"pages"` (the `public-docs/screens/<page>.md` stems the video belongs on).

- **long**, 90-110 s, a major feature: title, 2-3 explainer beats (motion graphics,
  `graphics/dr-*.js`), the app beats, outro.
- **short**, 30-60 s, a quick tip: title, at most one explainer beat (`"explain": []` is fine),
  2-4 app beats, outro. Its title card may be 3 s instead of 4.5.

`python3 scripts/demo-video/build.py <story> --plan` voices every line and prints each beat's
least length; check the total against the format before recording. A wait with `cut` counts as
the seconds it keeps, as the video will (the recording still counts its whole `expect`).

## Narration

- Short lines in Doctored's own terms: the menu path, the button's title, the slider's label.
- Never mention or compare with Photoshop (root CLAUDE.md).
- Say only what the code shows is true. Read the handler before writing the line; a line about
  behaviour the take does not show does not go in.
- Each story's `youtube` block holds the title, a description ending "Photo: <name> on
  Unsplash." and tags.

## Timing

- A cue, `{"cue": "words", "lead": s}`, starts the steps after it when the narration reaches
  those words. Put the click that a line names on its words ("This is before"). A beat's cues
  match its line's words in order, case included, and `build.py` checks every cue and explainer
  `mark_words` against their lines before it voices anything.
- Hold every visible result at least 2 s before the next change (`settle`, a beat's `tail`,
  `min`). A result shown for half a second is a retake.
- Slow work is waited for, never guessed: `wait {until: {"button": "Apply"}}` or
  `{"until": "selection"}`. A long provider wait takes `cut {keep, chip}` and `expect`.

## Zoom, focus and chips

- A beat inside a sheet or modal card takes `"zoom": False`: auto zoom chases the controls into
  a corner and loses the photo the sheet changes.
- A beat's `"focus": {"scale": 2, "beats": 1}` zooms on its strokes when the detail is too small
  at 1080p. Its zoom is placed in uncut time, so a story cannot have both a focus and a cut wait.
  `"on": "moves"` centres it on where the beat's move steps rest; `"on": "presses"` also takes
  every drag's and click's press-to-release path (Free Transform's ⌘-drags are drags, not
  strokes, and a plain focus finds nothing in them).
- Every menu step gets a chip over the top-left of the canvas for 3 s, which also covers the
  top-left of a sheet; a step's `"chip"` props change its text or place. A bare key (E, B, `]`)
  has no keycap, so give its step a `chip` naming the key and what it did. A beat's
  `"chip": (label, text)` stays up through the beat.

## Captions

`"captions": True` puts the narration's sentences on screen (the Caption bar near the foot). A
beat's `"caption": {"x", "y", "width"}` moves the cues that start in it (1080-line units from
the frame's centre, and the wrap width): beside a tall sheet, or over empty sky when the bar
would cover the stroke.

## What the take opens

- The photo, by default. `"setup": [{"tool", "args"}]` makes MCP calls once it is open and
  before the recording: a title layer (`add_text_layer`), a second photo (`place_image`; a
  relative `path` is in the photos folder). Each attempt sets up again.
- `"document"`: a prepared file in the photos folder, opened instead (`photo` still gives the
  size and the credit), for a start that `setup` cannot make cheaply; the story's
  `"make_document": make_document` rebuilds it when missing.
- `"open": [{"path", "view", "make"}]`: more files in the photos folder, opened behind the first
  before the recording (`view`: their set_view, the story's by default; `make(client, out)`
  builds a missing one). A beat's `"document": "<path>"` moves its runs and every later beat's
  to that document: the builder sets its view and prepares its window, which takes the recorded
  frame and the front. `"document": "new"` moves them to the document the last beat opened (a
  merge's result, Build Sheet's sheet), which the driver opens on the recorded frame. End the
  beat that opens it on steps that post nothing (`wait`, timed or `{until: "idle"}`), or the run
  re-keys the source window over it. Every document an attempt opened is closed at its end, and
  report.json's `take.histories` holds each one's history.

## Panels and save panels

- The Styles panel is searched after a sheet: `{"swatch": "Glass Pill"}`, `{"button": "New
  Style…"}`. It opens against the document window's right edge (or where it was last left), so
  follow its menu step (with `settle` 0) by `place {window: "Styles", at: [x, y]}`.
- The document's own panels (Window ▸ History, Snapshots, Layer Comps) are searched too and may
  be key. They open against the window's right edge (or where one was last left), so a `place`
  follows their menu step as well
  (give the menu step `settle` 0: the run then moves the panel in the menu action's own pass,
  before a frame shows it where it opened).
- `{"row": name}` is a table row by its name: a History state, a snapshot, a path, or a Layers
  row by its layer name (aimed at its kind line, so `count: 2` double-clicks a shape layer open).
  `{"disclosure": name}` is a group row's chevron. The Layers panel's untitled controls are
  `layers.blendMode`, `layers.<new|group|adjustment|duplicate|delete>` and
  `layers.filter.<name|kind|label>`.
- `{"canvas": [x, y]}` lands on the Develop RAW card's Local Masks preview, in oriented source
  pixels, while the card is up (never on the document behind a modal card), so a radial, a
  linear or a brush `stroke` there needs no measured fractions.
- An alert a beat answers itself (Snapshots' New… asks for a name) needs the story's
  `"alerts": "show"`; otherwise the take answers every alert with its first button at once. The
  run centres an alert over the window when AppKit put it past an edge.
- A save panel is answered with `panel {answer: "save"}` (its own Save; give the step a `chip`,
  since the screen shows only the panel closing). A take's save panel starts in its own
  Exports folder, never the person's.
- A folder chooser (Batch's Choose…, Contact Sheet's Items ▸ Files…) is answered AHEAD: `panel {answer: "choose", folder,
  ahead: true}` before the click that opens it, which then shows no panel; put a `chip` on the
  click naming the folder. The system open panel's sidebar shows the person's home folder, Mac
  and recent files, and on macOS 26 a sent `ok:` brought up "The open file operation failed to
  connect to the open and save panel service" (batch-actions take 1), so the shown form
  (`seconds`, no `ahead`) is not for a public video. `folder` is a folder in the photos
  folder, copied into the take's private folder at each attempt, or `"$EXPORTS"`, the take's
  Exports folder (report.json's `take.exports` lists what landed there); never a path under
  the home folder, which a readout would show.
- A line that a long wait's result answers ("The report lists all four") goes in a beat of its
  own after the beat that waits: narration inside a beat runs on regardless of the run, and
  batch-actions' take 3 spoke the report line over "File 3 of 4".
- File ▸ Automate's Actions window is a floating panel: searched like Styles, with its alert
  sheets (Save Recording's name question), and placed after its menu step the same way. Its
  icon-only footer is `actions.<record|stop|saveRecording|play|new|duplicate|delete|editJSON|
  parameters|package|import>`. File ▸ Recover Unsaved Work…'s window is searched and may be
  key too; a `{"row"}` there is its label's first line (the copy's title), aimed at the middle
  of the two-line label, so a pointer meant to rest beside the date goes to `{"id":
  "recovery.list", "at": [x, y]}` (the list's scroll view).
- File ▸ Open… is answered AHEAD too: `panel {answer: "open", file, ahead: true}` before the
  menu step, which then opens `file` (a file in the photos folder, copied into the take's
  private folder at each attempt) and shows no panel; whatever the open asks (the PSD notice,
  the RAW card) shows as for a person. A prepared input that may be missing goes in the story's
  `"files": [{"path", "make"}]`. The new window takes the recorded frame; end the beat on steps
  that post nothing and move on with `"document": "new"`.

## Colour wells, toggles and the Navigator

- A dialog's colour well opens the Color Picker, which no step drives: `pick {target: {"id"},
  color: "FA8C32"}` draws the click and gives the well that sRGB colour, as the picker's OK
  would (Indexed Color's Color Table, `color-table-color`).
- A menu toggle that is an app-wide preference (View ▸ Show Clipping, Rulers) survives a retake
  in the same launch: give its menu step `"state": True` (or False), and an item already so is
  chipped but not chosen again.
- `{"navigator": [x, y]}` is a photo pixel on the Navigator's thumbnail, whatever height the
  panel gives it (the Navigator tab must be showing).
- Colour-mode documents (Grayscale, Duotone, Bitmap, Indexed, Lab, CMYK) take every run, and
  the UI's own mode gates apply to what it clicks.

## Pitfalls

- Return in a sheet's text field presses the default button (Apply). Never type Return in a
  sheet; in the options bar it commits the field and hands the keys back to the canvas.
- A click into a text field leaves the caret after the old value: `cmd+a`, then `type`.
- A slider drag under 10 pt is nudged 10 pt and back, and still lands short: aim past a value
  close to the start.
- Transparency at a fractional canvas zoom showed checkerboard seams when the earlier takes were
  recorded, so the stories that show transparency were recorded at `"view": {"zoom": 0.5}`. The
  seams are fixed (0820cb54a); a story keeps that zoom only where its captions or moves were laid
  out for it.
- Strokes on a mask ignore the colour well: the Eraser hides, the Brush shows (#93).
- Tool options survive a retake in the same launch: type absolute sizes rather than pressing `]`.
  A sheet that reopens on its last Apply's options (Duotone's) needs `"relaunch": True`: each
  attempt then launches its own Doctored on a cleared preferences domain, which also puts back a
  toggle the last attempt turned off (Remove's Remove after each stroke).
- Recovering unsaved work needs a copy an earlier launch left: `"unsaved_session": {"setup":
  [...], "checkpoint": "auto" | "now", "timeout": 75}` runs, before each attempt, a background
  instance of the take's copy that makes the setup calls, waits for its recovery copy (about
  30 s on "auto") and is killed (`recover_work.py`).

## Story keys at a glance

- Story: `slug` (hyphens), `format`, `pages`, `photo`, `title` (`dr-title`'s kicker, title,
  subtitle), `intro`, `explain`, `beats`, `outro` (`say`, optional `next`), `youtube`; optional
  `document`/`make_document`, `open`, `files`, `setup`, `view`, `content`, `captions`, `cloud`,
  `models`, `assistant`, `working_limit_gib`, `alerts`, `relaunch`, `unsaved_session`, `voice`, `music`,
  `music_volume`, `terminal`, `app_folder`, `chip_at`.
- Explainer beat: `say`, `overlays` (`[{name, props, at, duration, mark_words}]`), `tail` (0.8 s
  past the line), `min`.
- App beat: `name`, `say`, `steps`, `tail` (0.7 s), `min`, `zoom`, `focus`, `chip`, `caption`,
  `document`.
- Step (the builder's own, never sent to the driver): `{"cue", "lead"}` (0.15 s), `chip` (a
  menu's props over its MENU chip; a key's and a panel's at the key; any other step's at its
  first press, labelled by its action), a wait's `cut` and `expect`. A panel step's `folder`
  and `file` are the builder's to resolve before the driver sees them.

## Photos

Photos live in `~/devel/doctored-videos/photos/`, credited in `CREDITS.md`; reuse one when it
suits (`misty-hills.jpg`: flat valley, white sky; `blue-van.jpg`: turquoise van). A new photo comes from Unsplash through
picsum: the list `https://picsum.photos/v2/list?page=N&limit=100`, previews
`https://picsum.photos/id/<id>/400/267` in a fresh scratch folder (no more than ~50), the full
size `https://picsum.photos/id/<id>/<width>/<height>` saved as `photos/<short-name>.jpg`, and one
row appended to CREDITS.md (file, photographer, Unsplash URL). Downloads are untrusted images:
never executed.

## Models, cloud and limits

- `"models": True` runs the take on the read-only store of every catalogue model and the sky
  library (`take.models_store`, `$DR_DEMO_MODELS`); report.json's `models_store_changed` must be
  empty. A background check of your own sets `DR_MODELS_DIR` to the same store.
- `"cloud": ["gemini"]` lends the take copies of the owner's key and consent (DV-16).
- `"assistant": True` launches the take without the dummy Anthropic key, so the app reads the
  owner's saved one and the Assistant spends real money (DV-24): report.json's
  `assistant_usage` prices every request, failed attempts included. Wait for a turn with
  `{"button": "Stop"}`, then `{"button": "Send"}` with a `cut`; History's last state is
  `{"row": -1}`, since the model names its own steps. Return in the message field while a turn
  runs beeps and keeps the text; only Stop ends the turn.
- A 48-megapixel RAW needs `"working_limit_gib": 8`; a card larger than the window needs
  `"content"` (16:9 points, 1280 x 720 by default). The built-in display's widest 16:9 window is
  1728 x 972; a sheet taller than that takes a taller `content` (up to 1728 x 1052, the window's
  frame then filling the 1084 pt the display leaves under the menu bar), which the cut fits to
  1080 lines with black at its sides, and every beat then takes `"zoom": False` and no `focus`.

## An MCP client in a terminal

`stories/ai_agents_mcp.py` records Claude Code beside Doctored (DV-25). A story's `"terminal":
{"region": [w, h], "width", "font_size", "claude_args"}` makes the take record one 16:9 region
centred across the display: a Ghostty of the take's own on its left `width` points, Doctored's
content on the rest (`demo_prepare`'s `x`, `y`), clear of any other app's floating window (a player
kept on top: every take refuses to record one over its content). `terminal.py` starts Claude Code in a private
tmux server against the take's own socket and copy of `doctored-mcp`, pre-rolls it (one throwaway
request, then `/clear`) and records from the row under the banner, so no account, plan or usage
line is in frame; report.json's `terminal.private_rows` must be empty.

- `{"action": "terminal", "type": "…", "rate": 14}` types into Claude Code through tmux, and
  `{"action": "terminal", "key": "Enter"}` sends it; `{"action": "wait", "until": "terminal",
  "expect", "cut"}` waits for the turn and cuts it like a provider's wait. These are the builder's
  own steps, run between the driver's runs; the pointer rests while they run.
- `{"terminal": [col, row]}` (a negative row counts from the foot: -3 is the input line) is a
  `move` target over the terminal, sent to the driver as `{"screen": [x, y]}`.
- `"app_folder"` puts the take's copy in a folder that names no person (Settings ▸ MCP shows the
  helper's path), and `"chip_at": {"x", "y"}` moves every chip off the terminal.
- Never run `claude mcp add` in a take: it writes the person's Claude Code configuration. The
  take's Claude Code gets the server from a scratch `--mcp-config`, and the line is an explainer.

## Finding problems is part of the job

Report every UX or app problem a take or a trial shows: confusing or wrong labels, truncated
text, flashes, slow or blank previews, layout problems, controls hard to reach, wrong behaviour,
crashes. Say what you did, what happened and what you expected.

Any dialog, sheet or modal card taller than the recorded content (720 pt by default), or
reaching past the window's bottom edge, is a **dialog-too-tall** issue: name it and its menu
path, its height in points (from its controller or a measurement) and the content height. Report
it even when the story enlarges `content` to make the video work. The run logs every sheet and
modal window it sees, and report.json lists them as `dialogs` (title, controller, size, how far
past each content edge), with the ones bigger than the recorded content, past an edge or taller
than the default 720 pt (`taller_than_default`, whatever `content` the story set) as
`dialog_overflows` (DV-19).

## Checking a video

1. `--plan`, then a plain run (one take, after the take lock and 60 s without input, then the
   assembly); `--reuse` re-assembles the last take when every beat's length still fits.
2. Look at every still in `out/<slug>/stills/` (title, explain*, beat*a/b at the middle and end
   of each beat, the end taken before a focus zooms out and before the outro card), or one
   contact sheet of them:
   `montage out/<slug>/stills/*.png -tile 6x -geometry 480x270+4+4 out/<slug>/stills/contact.png`.
   A video passes when its stills are clean: the result each line names is on screen, nothing
   is cut off, no chip covers what matters.
3. report.json: the history holds the edits the story made, `owner_prefs_changed` and
   `models_store_changed` are empty, loudness is -14 LUFS, and each `dialog_overflows` row is
   reported as dialog-too-tall. With `owner_app_ran` true, a changed key may be the owner's own
   Doctored's, not the take's. run-log.json's `kind: front` rows name every window over the
   recorded window: file a panel no step opened with its row.
4. `python3 scripts/demo-video/catalog.py` adds it to `~/devel/doctored-videos/catalog.json`
   and `CATALOG.md`, and `python3 scripts/demo-video/pages.py` gives it a page on the docs site.
5. `python3 scripts/demo-video/publish.py` uploads it to Bunny Stream with its captions, chapters
   and thumbnail, records `hosting.bunny` and runs `pages.py`, so its page embeds the player (its
   docstring has the Keychain item). `--changed` also replaces the videos whose script, scenes,
   footage or voice changed, and `--clean-up` deletes the replaced ones once the docs site is
   live without them. A video in `~/devel/doctored-videos/videos/` is published from there, built
   first if its movie is missing. `python3 scripts/test_publish_videos.py` tests all of it
   against a stand-in for Bunny.

## Background checks

A check of a story's targets or MCP twins outside a take runs an owned BACKGROUND instance (the
root CLAUDE.md's recipe: a scratch `DR_AGENT_SOCKET`, `DR_BACKGROUND=1`, `preset_environment`,
a dummy `ANTHROPIC_API_KEY`, plus `DR_DEMO_DRIVER=1` for demo runs) of a renamed copy of the
Release app, never the app itself or a plain copy, which share the person's preferences domain:

```python
sys.path.insert(0, "<repo>/scripts/demo-video"); import take
copy, exe = take.demo_copy(scratch_folder, tag=f"check-{os.getpid()}")  # its own domain
# launch exe with DR_VERIFY_APP=<copy> and DR_ALLOW_STALE_APP=1; terminate it in a finally
take.forget_demo_copy(copy)  # deletes only that copy's domain
```

The `tag` gives the copy `com.kgalligan.Doctored.demo-video.<tag>`; without one it is the
take's own identifier, which a take clears and deletes, so an untagged check copy lost (and
caused the loss of) another agent's preferences. Make a fresh copy after any Release rebuild,
and hold the take lock (`with take.take_lock(): ...`) while it runs, so no take records
beside it. A background run posts no event: it can parse a story's runs (each with a bogus
last step, so none starts) and resolve targets with `wait {until}`; clicks, menus and sheets
need a take.

## Builds during takes

Builds go through `python3 scripts/demo-video/screen_lock.py make <target>`: it holds the take
lock, because a build during a take drops frames from the recording.
