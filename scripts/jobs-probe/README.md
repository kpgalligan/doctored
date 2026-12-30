# Jobs and saved-revision AppKit probe

Run `make rust project`, then `python3 scripts/jobs-probe/verify.py --keep` on macOS.
The runner compiles current app sources with the release Rust library, Swift
`-Onone` and whole-module compilation. Real NSDocument saves need access to macOS
file-coordination services, so run outside the filesystem sandbox. The run is
bounded at 1337 s (`RUN_TIMEOUT_SECONDS`; the full list measured ~234 s, and the
opt-in slider run described below 891 s, measured with its since-removed 16-bit
4000 × 3000 row), and
`run.log` is printed with undecodable bytes replaced, on success and failure alike.
The probe registers the app's vendored fonts (`app/Resources/Fonts`) for its whole
process at start (`scripts/probe-support/app_fonts.swift`, compiled into the set as a
`ProbeSet.support` file, which finds the folder from its own compile-time path) and
stops before any case when a file does not register or a face `DS` names does not
resolve, so every layout case measures in the fonts the app draws with.

Two environment variables, inherited through the runner's environment, narrow a
run:
`DR_JOBS_PROBE_CASES` is a comma-separated list of exact case names (unset or
empty runs every case; an unknown name fails before any case runs), and
`DR_JOBS_PROBE_REPEAT` a positive integer, the number of times the selected list
runs (default 1). For example
`DR_JOBS_PROBE_CASES="agent serve-thread wait,agent release mid-call" DR_JOBS_PROBE_REPEAT=10 python3 scripts/jobs-probe/verify.py`.
The loop sets `DR_EDR_HEADROOM` before each case, replacing any inherited value: 4 for the five
`hdr …` cases, 1 for every other, so HDR Preview engages only where a case asserts it.

After every case the loop checks the preview registry (`registry_drain.swift`): it reads
`SelectionWorkBudget.scratchBytes` when the case begins, pumps the main run loop
after it ends until the registry is back at that value, and prints
`INFO: preview registry after [<case>]: <now> B (<entry> B at entry), drained in <t> s`.
The ceiling is 120 s and only catches reservations that are never released: how fast
a registry drains depends on the machine's load, so the time is reported, never
asserted (`core/CLAUDE.md`'s load-robustness rule). A case that
leaves preview reservations registered fails with `FAIL [<case>]: left <n> B of
preview reservations registered in SelectionWorkBudget`, then prints
`INFO: still registered after [<case>]: <site> (<bytes> B)` for every reservation still
registered, largest first (`SelectionWorkBudget.registeredSites`). The site is the
`<fileID>:<line>` of the `reservePreview` call that made it; a preview `ScopedAnalysisRead`
passes its own caller's, so the Info histogram, the Info cursor read and the adjustment
sheet's histogram each name their own line. The check is
relative to the case's entry, so only the retaining case fails and later cases do
not cascade. It stays as the regression guard; a passing run reads `0 B (0 B at
entry)` for every case. Every case runs inside its own autoreleasepool, because
top-level `main.swift` has none.

"transforms" checks that the Free Transform commit's modal wait services the main
run loop with a gated heartbeat: a 2 ms timer in the common and modal-panel
modes counts a tick only while `BackgroundWork.isWaiting`, and its first counted
tick opens a `ProbeGate`. Before the commit the probe queues a block on the serial
`BackgroundWork.queue` that spins on that gate (capped at 10 s), so the commit's
worker cannot finish before main has serviced a tick inside the wait, however fast
the transform runs. Before this a transform that finished inside the wait's first
5 ms poll sleep could score 0 ticks. A wait that never services the run loop
still fails, after the cap, and the failure says the heartbeat gate timed out.

Checks cover actual fill-sheet Prepare/Cancel, heartbeat responsiveness, stale
revision refusal, spot-heal gesture callbacks, one-step undo/redo, saved-revision
and window dirty state, failed atomic writes, real Free Transform and MCP
perspective/group paths, Actions replay, rasterization reports, pending-job
Stop Recording responses/saved Actions, Esc cancelling a cancellable modal
wait (and no other key doing so), the Convert sheet's baking preflight
running on the worker with the sheet up (inline when the worker is occupied;
Esc cancels it with the sheet up and Apply disabled) and the same at 16
bits ("convert preflight 16", where Apply then lands with three "(baked)"
layers under the Convert's own plan), and the
transform panel's Cancel on the UI Free Transform commit, MCP
`transform_layer` and the 16-bit ⌘T and Crop gestures: nothing is edited,
dirtied, recorded or alerted, and each session stays open and re-arms.
"agent worker wait" checks that an MCP call waits, bounded, for a
transient worker instead of refusing (an observer, or an edit during a job,
answers well inside the wait limit). `panel_waits.swift`'s five cases count
panels (`JobProgressController.checkoutCount` and `recentCheckouts`) and read
flags, titles and the bar, never a time: "high depth edit waits for worker"
requires the eye and a lock on a 16-bit document, made at rest in a click's
grouping state while a `WorkerHolder` holds the slot, and a group's disclosure
(`setGroupExpanded`), to wait for the holder and land with no alert, and the
same eye inside an open undo group to be refused at once with the busy sentence
and no slot request; "display waits reveal late" that the eye, an arrangement
and an Undo on two-layer 16-bit and 32-bit documents check out only delayed
panels, the three display preparations reading "Preparing 16-bit Display" and
"Preparing 32-bit Display", with no title naming a captured revision; "one
panel per action" that Grayscale, Convert Precision's preserve to 16 bits, a
swapped Color Table, Duotone, a Grayscale 16 Bits/Channel and HDR Toning each
check out one delayed panel titled for the action (computed, never published);
"warp panel forward" that Layer ▸ Warp's job checks out one delayed "Warp
Layer" panel whose last frame is the whole bar reading `finishingLine`; and
"panel bar forward" that a 0…0.2 control after a 0…0.75 one, then a frame with
no control, keep the bar at 0.75, the last reading `finishingLine`. "commit during preview" checks that
a Free Transform or 16-bit ⌘T commit releases its own in-flight preview
reservation before admission. "agent serve-thread wait" checks that an
MCP call waits for that worker on the serve thread while main keeps
returning to its event loop: the probe's own main-thread pump releases the
worker while the call is still pending, and sees a still-held call pending
mid-wait, so a main thread parked in the call fails deterministically (the
longest pump gap is reported, not asserted), and "agent release mid-call" that
releasing the agent socket while a call runs returns at once (under 3 s, behind a 10 s
watchdog) instead of joining a serve thread blocked on main: the socket file is gone, the call
in flight still answers and its save finishes, and a rebind at a fresh path answers
`list_documents`. Every agent case binds the app's own listener on a scratch socket
(`withLiveAgentServer`: `DR_AGENT_SOCKET` pointed at a fresh `0700` folder under
`NSTemporaryDirectory()`, then `AgentServer.bindSocket()`), never the person's, and posts with
`/usr/bin/curl --unix-socket` in a `Process` whose termination handler finishes the reply, so
main never blocks on a call. Every main-thread pump names its step in a timeout, (c)
waits for the worker to settle before it starts, saves to a per-call destination, and a reply
that arrives before the release could run fails at once naming the reply: (c)'s only release
trigger is a 1 ms timer that sees the save's modal worker wait. The 30 s bound stays, since
every step's own bound is far below it. "mcp settings pane" drives Settings ▸ MCP's
Copy MCP Command on a private `NSPasteboard(name:)` and a scratch helper file: an executable
helper enables it and the click puts `AgentServer.mcpCommand` on that pasteboard with the
copied status; a helper that is not executable disables it with the missing status; the
helper's path is selectable monospace text, which breaks a line only after a "/" ("settings
card tabs" lays one out). "heal gesture", "patch commit", "heal leak", "gesture guard" and
"lazy panel" check that the 8-bit Healing Brush (layer and new
layer) and Patch commit as nonmodal jobs equal to the direct `healJob` /
`healToNewLayerJob` heal / MCP `patch_region` replay with one undo, a display pin (none over a channel display),
cancel and stale endings; that a stroke whose target moved mid-gesture leaks no
live edit; that the gesture guard refuses and settles as designed and a refused
Patch commit keeps its region; and that a job's panel appears only after
`DocumentJobs.panelDelay` (0.75 s).
"agent heal jobs" checks that MCP `heal_stroke` (8-bit) and
`patch_region` wait by default and with `background: true` return a running job
that `cancel_job` stops, with equal pixels, one undo, one recorded step naming
the resolved layer, a no-op answering `changed: false`, a persisted-warp
refusal in-band (waiting and background, with no alert, while a
UI-started job's refusal still presents one), and a 16-bit background
`heal_stroke` completing with one recorded step naming the layer, undoing to the
base, and ending `cancelled` under `cancel_job`.
"precision stroke jobs" (`precision_stroke_jobs.swift`) drives a 16-bit
Brush stroke through the canvas's own `beginStroke` / `continueStroke` /
`endStroke`, with the serial worker queue held until the first checks are done:
the stroke must leave one running "Brush Stroke" job with nothing published, the
ghost pinned (`strokeGhostPin`), no panel yet, its worker-held footprint and
samples as its `scratch`, and a second stroke refused; then
completed pixels, the pin cleared and exactly one undo and redo; a stroke
cancelled before the first poll ends `cancelled` with no undo step, and one
followed by a selection change ends `stale` with its "document changed" alert
(not a rename: at 16 bits `applyEdit` prepares its display on the worker, so a
rename is refused while the job holds it), each with the pin cleared; a Spot Healing stroke reaches `completed` the same way.
"stroke stops at cap" (`stroke_caps.swift`) stands for a Brush drag that
reaches a stroke cap: a canvas session (`NativeBrushStrokeSession` with
`.stopInk`) stops laying ink there and the stroke commits what was laid. Session
only, on a 12500 × 8000 extent: 5,000 px dabs at the centre until the session is
full lay 71 soft and 64 hard dabs (the charge `(⌈d⌉ + 2)²`, plus `64·⌈4πaρ +
πρ²⌉` for a hard tip, against the 2 billion work cap less `2·canvas`), one more
stamp adds nothing, and the laid dabs resolve and plan in the core; on 64 × 64
the 50,001st 23 px dab is dropped while the default session still refuses by
name. Canvas, at 16 and at 8 bits: `beginStroke`, the session swapped for one
filled to 50,000 dabs, a `continueStroke` that adds nothing and refuses nothing,
then `endStroke` — one history entry, changed pixels, no alert, and one undo
back to the base. A SMUDGE session (`smudging: true`) also stops ink at
Smudge's own 256 million bound (`NativeBrushStroke.maximumSmudgeWork`, the
core's `MAX_SMUDGE_WORK`): soft 200 px dabs 50 px apart charge each move
`50 · ((200 + 2)² + 1)`, so 125 moves are laid and the next stamp is dropped
while the same dabs leave a Brush session far from full; the laid dabs plan in
the core (`dr_precision_doc_smudge_plan`), and a stroke there and back over the
same 6,250 px is refused by the core with "smudge stroke exceeds 256 million work
units; use a shorter stroke or a smaller brush".
"preview fallback" (`preview_fallback.swift`) pins that an interactive
preview is never refused for work, at the 2 GiB test pin (the case fails at any
other limit). (a) A 32-bit float document (the committed 11F fixture resized to
3900 × 2600 by `image_size`) under ⌘T at 17° Lanczos3: the session's own
request is refused as a preview (`interactive`, "typed geometry exceeds the
bounded pixel-work limit") and plans as a commit at more than 2 billion work
units; a float document has no reduced proxy, so the gesture runs the commit
request as its cancellable preview job and the status must read "Preview
current" at full size. (b) The same session at 200 %: the commit plan is
refused for memory, and the status must start "Preview unavailable:" and must
not contain "pixel-work limit" (the fallback's own error is the one reported).
(c) A 16-bit ⌘T of the selected pixels, a 3400 px square on 4800 × 3400 turned
30° at Lanczos3 (a landing over the 2 billion units the core once refused
at): the preview lands "Preview current". It runs third, before the cases
that leave documents and caches behind.
"precision patch commit" (`heal_jobs.swift`) drags a 16-bit Destination
Patch 150 px: the region's placement now runs inside the Patch job, so the job
must start running with its worker-held coverage (the placed copy; the region is
already in the retained payload, and the core reserves its own plan scratch) as its
`scratch`, nothing published and no panel, then
complete with changed pixels and one undo, and a second drag cancelled before
the first poll must end `cancelled` with the base kept.
"byte render-neutral carry" checks that an 8-bit rename, its Undo and
Redo, and MCP `set_layer_properties` with only `name` keep the projection and
preview objects and that the carried projection's pixels equal a fresh render,
while an opacity change (alone or with a name) renders anew; a pixel edit
falsely declared render-neutral is the negative control the pixel comparison
must catch.
"closed view panels" checks that while view 2 is open a rename reaches
its Layers panel, marks its hidden Channels panel for a reload and starts a new
Info histogram (the positive control), and that after `close_second_view` the
closed view's Layers, Channels and Info panels ignore the document's edits while
view 1's Layers panel follows them.
"byte proof retained" checks that the 8-bit proof of the retained
projection equals the proof of a fresh render (pixels, space and out-of-gamut
count), that a pixel edit moves the retained projection, and, after a pixel
edit falsely declared render-neutral makes the retained projection differ from
a fresh render, that the canvas proof equals the proof of the retained
projection and not of the fresh render.
"group expansion keeps proof" checks that opening or closing a group changes its
disclosure and keeps the retained projection at 8 and 16 bits, so a proof stays on
and is not re-rendered.
"layer thumbnail costs" (`thumbnail_costs.swift`) resizes an 8-bit
`fixture(600, 400)` and a 16-bit `precisionFixture(600, 400)` to 6000 × 4000
over MCP `image_size` and times layer 0's 34-pixel thumbnail: `before_ms` is the
median of three runs of the path it replaced (8 bits `layerImage(0)` +
`resized(BILINEAR)`, 16 bits `PrecisionWorkContext(image:)` + `previewRGBA8` +
`RasterDocument.fitted`), `miss_ms` the median of three fresh
`LayerThumbnailCache` misses and `hit_ms` the following hit. It requires equal
dimensions, at most 2 codes on alpha and every premultiplied channel (reported,
never widened), `miss_ms < before_ms` and the second lookup a hit. Mask
thumbnails (`add_layer_mask reveal_all`) miss then hit, a rename hits, and
`remove_layer_mask` + `add_layer_mask hide_all` misses once — on the 8- and
16-bit 6000 × 4000 documents and a 16-bit 600 × 400 one. The 16-bit
mask miss is fitted in the core, and on the 600 × 400 document it is measured
against the path it replaced (`nativePlaneDisplay(target: "mask", canvas:
false)` + `RasterDocument.fitted`, median of three) under the same three
requirements. The 8-bit mask miss is fitted in the core too
(`fittedLayerMaskImage`), and on the 6000 × 4000 document it is measured
against the Swift path it replaced (`layerMaskImage(0)` + the former fit: scale
`min(28 / longest, 1)`, rounded, at least 1, `resized(BILINEAR)` when it
shrinks) under the same requirements. The 16-bit Channels panel's
mask and alpha rows fit in the core: after the 600 × 400 mask check the probe
selects a 200-pixel square, saves it over MCP `save_selection`, and times
`planeImage(for: .layerMask / .alpha(0), composite: nil, activeLayer: 0,
maxSide: 34)` (median of three) against the whole-plane Swift path it replaced
(`nativePlaneDisplay(target:index:maxSide: 34)`, median of three), under the
same three requirements. Float thumbnails (`floatFixture()`) miss then hit, a
rename hits and `set_tone_map reinhard` misses; a 2400 × 1600 float
layer (an uncompressed float TIFF the probe writes: r = 2x/w, g = y/h, a hard
blue edge at 37%) is compared with `displayRGBA8` + `RasterDocument.fitted`
for drift (≤ 2 codes); its timing is reported, not required, since both paths
tone-map every sample through the same encoder and differ only by the
whole-layer copy the miss saves.
One `INFO:` line per measurement.
"composite readers" checks that Apply Image / Calculations from Merged, their
sheet previews, the Evaluation readout and Remove Red Eye read the retained 8-bit
projection only for its own handle, and that a render failure answers the core's
sentence (one alert in the UI, `isError` over MCP, nothing edited) while a stale
stored error does not refuse a render that now succeeds.
"job escape", "job undo keys", "agent undo during job" and "refused job no step"
check that Esc on the canvas and ⌘Z/⇧⌘Z cancel the running
UI-started job (a held job and a real Healing Brush stroke) instead of
deselecting or moving history, while a crop session keeps Esc and an MCP job
leaves both keys as before; that MCP `undo`/`redo` refuse by `job_id` while a
job runs; and that a job result `applyEdit`'s depth guard refuses ends `refused`
with no empty undo step.
"history during job", "window escape", "no empty undo step" and "truthful agent
undo" check that choosing another History state cancels a
running UI job (the current row does nothing) and navigates over an MCP job,
that MCP `restore_history` refuses by `job_id` while any job runs, that Esc
reaching `EditorWindow` cancels the UI job while a text view keeps its Esc and an
MCP job is left alone, that a depth refusal in `performGroupedEdit` and
`applyPrepared` leaves no empty undo step or alert, and that MCP `undo` answers
an error, not ok, for an empty undo step. "window escape" (b) drives Esc from a
throwaway table, because the window itself as first responder now hands keys to
the canvas.
"session commit no empty step", "window keys to canvas", "floating window
escape", "silent refusal beeps", "group open no undo" and "guides refused
mid-gesture" (`key_polish.swift`) check that
`withUndoGroupDiscardingEmpty` adds no step for an empty body, keeps Redo and
leaves a nested group to its outer one, and that an untouched Free Transform
committed by MCP `save_copy` leaves no undo step; that with the editor window
itself first responder a tool key and Esc reach the canvas while an open text
session keeps them off it; that Esc from History, Snapshots, Layer Comps,
Actions and the editor window — the window itself, or a table or the Actions
controller through the real responder chain — cancels the running UI job and
swallows a second press, while a text view keeps its Esc and an MCP job is left
alone; that a `SilentEditRefusal` presented through its document beeps with no
alert while any other error alerts once; that MCP `set_layer_properties open`
adds no history entry, dirties the document and keeps the retained projection
at 8 and 16 bits, answers `changed:false` when repeated, and with `name` is one
undo step that undoes both; and that an agent guide edit under a live gesture
answers an error with no undo step while one with no gesture is one step.
"panel table keys", "text session window keys", "floating panel undo" and
"progress panel escape" (`key_polish.swift`) run after them. The Layers
and Channels tables are `CanvasKeyTableView`s: a bare V sent to the table
selects Move and puts the canvas in focus, and, with the table itself first
responder (the app's tables refuse it, so the probe lifts
`refusesFirstResponder` for the check and restores it), V reaches the canvas,
Esc deselects or cancels the running UI job and keeps the selection, and Down,
Space and ⌘V stay in the table. With a text session open, a key that reaches
the editor window or the Layers table goes to the session's text view, which
takes focus again and receives the character, and no tool changes. `undo:` and
`redo:` sent up the responder chain from the History, Snapshots and Layer Comps
tables undo and redo the document, validate as the editor's do, read "Cancel
Held Probe" and cancel a running UI job, and leave the document alone while a
text view in the panel has focus. A nonmodal job's progress panel has Esc as
its Cancel button's key equivalent and `performKeyEquivalent` with Esc cancels
the job; a modal wait with no Cancel has no key equivalent, and the next
cancellable wait on the pooled panel has Esc again.
"session refusal sentences" (`session_refusals.swift`) checks that
a refused canvas-session commit names its reason to the agent inside
`SessionCommitRefusal.capturing`: `beep(_:)` notes its sentence; `applyEdit`'s
nil transform, a document changed under the transform and the live-edit entry
guard each give their own sentence and leave no undo step; at 8 bits
`admitsPublication` of a 16-bit handle gives the depth guard's sentence, and a
presented `SilentEditRefusal` gives its message with no alert; a rasterize
prompt answered Cancel names the layer; and a Free Transform whose job is
cancelled from the panel while MCP `save_copy` commits it answers an in-band
error carrying "could not be committed" and `JobCancelled.message`, keeps the
session open, adds no undo step and writes no file.
"more composite readers" (`more_composite_readers.swift`) checks that
the Info readout (`PixelReadout.at`), `sample_pixel`, Copy Merged
(`mergedCopySource()` and `copy_merged`), the eyedropper
(`eyedropperComposite()` and `sample_color`), Print and `SelectionCapture`
(`select_color_range`) read the retained projection; that under a render
budget each answers the core's sentence — `isError` over MCP with no alert, one
alert for UI Copy Merged with the pasteboard untouched, "—" and a footnote
naming the failure in the Info panel, a silent eyedropper — and that switching
the Info source to a layer clears that footnote; that with the budget lifted
but the stored error still set each reader renders; that the typed Evaluation
readout reads the projection it is handed; and that Apply Image from Merged
onto a text layer under the budget answers the sentence before any rasterize
prompt, keeping the description.
"precision readers" (`precision_readers.swift`) checks
at 16 bits that `PrecisionReadout.at` reads the retained projection and is nil
off the canvas (a reach-1 block touching the corner still reads); that with the
worker held, so the projection cannot refresh, `PrecisionReadout.at` throws the
stored sentence while off-canvas stays nil, the Info readout shows "—" with the
sentence after the fixed 16-bit footnote, the eyedropper samples nothing and
presents nothing, the Info histogram reads "Histogram unavailable" and names
its failure in the footnote, the scoped cursor (a layer source) names its
failure, and an off-canvas scoped cursor freezes; that once the worker is
released the next readout, scan and eyedropper press clear each failure; that
`HistogramLoader` delivers a thrown read to `onFailure` (or `onBins(nil)` with
none set), a `JobCancelled` and a mid-run cancel under a cancelled control as
nil, a throwing `requestReport` to `onFailure`, and nothing at all for requests
it has superseded; and that the typed Evaluation sheet holds the retained typed
projection and measures its readout against it.
"info analysis" (`info_analysis.swift`) checks at 16 bits
that a composite `ScopedAnalysisRead` handed the retained projection keeps it,
plans less scratch than the render and answers exactly what the render answers —
histograms at stride 1 and 3 and a reach-1 sample, with and without a 20×20
coverage — while a layer scope drops it; (a8) the same at 8 bits for a
`fixture(64, 48)` read handed `byteProjection: retainedByteProjection` (seven
answers and one shared refusal, a layer scope dropping it); and that the panel's histogram still
reads "Clipped" under the 16-bit footnote; and at 32-bit float (the
`float_11f/scene.tiff` fixture) that the composite histogram reads "Below
zero:" with non-zero below-zero and above-white markers under the float
footnote and the readout reads; (d) Active layer's histogram arrives
without a failure and its scoped cursor reads; (e) Below active layer with the
active layer at 0 reads "No pixels to count" without a failure; (f) an 8×8
weighted selection requires the scoped cursor, its centre reads and (1, 1)
names "no positively weighted pixels"; and (g) a composite `ScopedAnalysisRead`
handed the retained float projection answers exactly what the render answers —
a histogram and a reach-1 sample, with and without a 20×20 coverage. (s) a New Adjustment Layer sheet over the whole stack
plans `.composite` (a destructive sheet still plans `.layer(0)`), and its
`Histogram.loadForSheet` bins are those of the retained projection — at 8 bits
the stale carried projection a pixel edit falsely declared render-neutral leaves
behind, not a fresh render; at 16 bits those of `retainedPrecisionProjection`.
"info pointer rows dim" (`info_panel_rows.swift`) requires the rows that follow the pointer to be
Position, RGB, HSB, Lab, K, Index, CMYK and Total ink; at 8 bits and 16 bits (`fixture(64, 48)`,
`precisionFixture(64, 48)`, Info tab shown) `cursorMoved(to:)` (10.5, 10.5) to read Position
10, 10 with Position, RGB, HSB, Lab, CMYK and Total ink in `DS.textStrong`, nil to keep 10, 10 with
those rows in `DS.textFaint` and Size strong, the same pixel to restore them, and (100, 10), past
the right edge, to dim them again with the values kept; and with Active layer chosen at 8 bits, the
scoped reading of (20, 12) to land strong, nil to dim it for at least 0.3 s, and the same point to
restore it. "info footnotes plain" requires the 8-bit footnote to name the source chosen above,
Weight by selection and the Clipped line counting every pixel; the selection sentence with an 8×8
selection only while Weight by selection is on; the footnote to follow the readout grid in the
column; Weight by selection's tooltip to name a partly selected pixel and the source pop-up's to
say no "gates"; the clipping line, given synthetic sampled bins at stride 7, to end " · plot from
1 in 7 pixels" or " · counts from 1 in 7 pixels" with no "endpoints" or "sampled"; the 16-bit and
8-bit Grayscale footnotes to name the number after the slash (Grayscale's no "16-bit"), the 32-bit
one "32-bit float", linear values and −12 to +6 stops, and Lab's L* from 0 to 100; and no footnote
to say "chosen source", "selection coverage", "complete scope", "endpoints", "authoritative" or
"colour argument".
"alt nudge duplicate", "alt drag duplicates layers", "free transform copy" and
"selected pixels polish" (`move_duplicate.swift`) check the Move
tool's ⌥ duplicate family and the selected-pixels polish: a synthesized ⌥→
through `canvas.keyDown(with:)` over a selection keeps the original, lands the
copy, moves the selection and is one "Duplicate" step (at 16 bits equal to MCP
`move_selected_pixels duplicate`), while a plain → leaves the hole; with no
selection ⌥→ duplicates the layer and moves the copy, one "Duplicate Layer"
step with the copy selected, at 8 and 16 bits; an ⌥-drag with no selection
commits the copy at exactly the dragged offset at each depth, selects it, is
one "Duplicate Layer" step undone to one layer, a click changes nothing, a drag
out and back leaves one in-place copy, a cancel clears the session, and MCP
`move_layers duplicate` answers `copies` with the same state while a zero delta
still duplicates; ⌥⌘T validates only with a selection, keeps the original, is
one "Transform Copy" step and equals MCP `transform_selected_pixels duplicate`
for a translation and a 30° rotation at 8 and 16 bits; the Move tool shows the
copy cursor with ⌥ held and during an ⌥ drag; a selected-pixels drag re-snaps
to the float's opaque bounds once the float query answers; and a
`BackgroundWork.wait` with `revealAfter` keeps its panel hidden until the delay,
shows it at once with 0, and never shows it for a wait shorter than the delay.

"move float" (`move_float.swift`) checks the persistent Move float on a
64×32 fixture with F over a path through W: two ⌃ drags of +20 restore W
exactly with F at 44 and the hole at 4, the marquee offset and the 8-bit
preview (W shown covered, then restored) mid-drag, Esc leaves the handle and
the float, → continues it, one "Move" undo per step restores each handle and
undo past the lift then redo continues the float; Deselect with a new
selection, a layer switch, Save As and a blur each commit it (the next drag
empties W); an ⌥-drag copy floats and ⌥ over a live float stamps; and 16-bit,
32-bit float and CMYK fixtures restore W exactly and equal MCP
`move_selected_pixels` dx 20 twice.

"floating commit refusal" and "discard empty group cost" (`commit_hygiene.swift`)
check commit and undo hygiene. The selected-pixels Free Transform
publishes one "Transform Selected Pixels" step from the UI and from an MCP
writer; `ImageDocument.publishPrepared` called with a live edit open answers
`.refused` with `applyEdit`'s sentence, clears the prepared edit and leaves no
step (the refusal is a backstop no commit reaches end to end, so the case
drives the helper directly), at 8 and 16 bits; and a 16-bit commit refused with
a live edit open keeps its session and commits once the edit is gone. The cost
case builds 50, 500 and 2000 history entries, times 21 empty
`withUndoGroupDiscardingEmpty` bodies with no redo tail and with half the
history as redo, and prints one `INFO` line per size (information, not a gate);
it asserts that the empty bodies keep the history, Undo and the redo tail, that
a body of two renames or of a refused edit and a rename is one entry, and that
a deferred group closed mid-body is reopened at the next registration.

"history bookkeeping cost" (`commit_hygiene.swift`) and "undo while
recording" (`history_safety.swift`) check history bookkeeping. The cost
case builds 50, 500 and 2000 renames under a bookkeeping cap of the same size
and prints one `INFO` line per size (the mean of the last 10 edits, the median
of 21 direct `enforceBudget` calls, the mean of 10 undos and 10 redos and of 10
renames at the cap, each evicting one entry; information, not a gate). One
more field splits an eviction's cost, timed after a capped rename and
outside its interval: `cap_drop_ms` is `dropHistoryUndo` for a target that
owns no registration — the same whole-stack `removeAllActions(withTarget:)`
walk, removing nothing. The history evicts by advancing a head
offset instead of `removeFirst()` (the probe's old `cap_shift_ms` timed a
shift that no longer exists). Medians of three runs, 50 → 2000 entries:
`cap_edit_ms` 0.163 → 0.392 before and 0.151 → 0.307 after, `cap_drop_ms`
0.003 → 0.113 before and 0.003 → 0.115 after, so the growth the walk does
not explain fell from 0.119 ms to 0.044 ms (per run 0.025 / 0.198 / 0.137
before, 0.027 / 0.049 / 0.043 after: every after run is under 0.05 ms, one
before run was too, so runs vary). The NSUndoManager walk is the
residual AppKit leaves (`levelsOfUndo` stays 0). It
asserts that each undo and redo moves the cursor by one, each capped rename
evicts exactly one entry, the running `retainedBytes` is never below a full
`measure()`, and at 50 that every step undoes and redoes, five mask selections
keep the bound, and a 1-byte budget leaves two entries with no Redo and one
reversible step; a windowed document's renames then match the exact measure.
The recording case runs last, on the live agent server: inside an open
`withUndoGroup` held across a modal worker wait it enqueues Assistant-shaped
`undo` and `restore_history` calls and posts an HTTP `redo`, and inside a
deferred `withUndoGroupDiscardingEmpty` it posts an HTTP `undo`; every reply
must refuse with "Another edit is still being recorded on this document. Wait
for it to finish, then <verb>." and change nothing, with no alert and no group
left open, and an `undo` after the recording ends is ok. Before the guard, the
first serviced `undo` raised `NSInternalInconsistencyException` and aborted
the run.

"free transform copy layers", "duplicate snaps to source" and "geometry commit
reveal" (`transform_followups.swift`) check the transform
follow-ups. With no selection ⌥⌘T validates, opens a session over the
duplicate (layers [1], the document untouched, the status "Free Transform ·
copy") and commits one "Transform Copy" step with one recorded
`transform_layers` `duplicate` step: the copy at (7,0), the original in place,
the copy selected, one undo back to the base; MCP `transform_layers duplicate`
answers `copies` [1] with the same state and equals a 30° commit given the
session's matrix, Esc and an identity Return (and an identity MCP call) change
nothing, a Position lock refuses with one alert and over MCP by name, and two
selected layers open nothing at 16 bits; at 8 bits, with two layers selected
and layer 0 active, the ⌥⌘T and MCP `transform_layers duplicate` both keep the
active layer's copy (index 1) as the primary. A text layer's copy stays
editable: at 8 bits ⌥⌘T (7,0) commits with no alert and the copy still
describes its source, ⌥⇧⌘T then adds a second described copy with no alert, a
recorded 15° ⌥⌘T replayed over MCP (`ActionPlayer.runSingle`) keeps the
description and lands the UI's pixels, MCP `transform_layers duplicate` with a
matrix answers `rasterized_layers` [] with the copy described, and a
true-perspective trapezoid refuses with `AgentServer.truePerspectiveRefusal`
until `rasterize_artwork`, which answers `rasterized_layers` [text + 1]; at 16
bits a lone text layer's ⌥⌘T at 15° keeps `hasArtworkDescription` on the
copy. `get_document` reports
row 0's content box (20,20,10,10), and an ⌥-drag with no selection and the
⌥⌘T box keep the source as their only snap target (the live copy is
excluded), a 2 px drag snaps back and the drag lands the copy on the source's
right edge, at 8 and 16 bits alike (the typed content box). The 16-bit Move, ⌘T and Crop and the 8-bit ⌘T and ⌥⌘T commit waits,
each behind a 0.1 s synthetic hold of the worker queue, keep their panel
present and hidden: every reading must be exactly 0 (never seen fails).

"transform again layers", "transform again selected pixels", "transform
again memory" and "transform again perspective" (`transform_again.swift`)
check Transform Again. The memory is the application's,
so the layers case clears it (`TransformAgainMemory.last = nil`) at each
depth; with no memory the item does not validate, adds no step and MCP `transform_again`
answers the empty refusal; a 15° ⌘T stores its matrix (the pivot fixed, kept
by undo and redo); ⇧⌘T opens no session, is one "Transform Again" step and
equals MCP `transform_layers` given that matrix and MCP `transform_again`;
⌥⇧⌘T adds the copy, selects it and equals MCP `duplicate`; both UI items
record `transform_again {}` and `{duplicate: true}` — at 8 and 16 bits (six
`sample_pixel` points at 16). Over a 16 px selection a 15° ⌘T stores a matrix
fixing the box centre, ⇧⌘T moves the selection and equals MCP, at 8 bits it
leaves a new hole and ⌥⇧⌘T none, ⌥⇧⌘T equals MCP `duplicate`, and a Pixels
lock refuses with one alert and over MCP by name. The memory case checks that
Esc and an untouched ⌘T keep it, a 5° ⌥⌘T and a parallelogram set it (the
affine), a true perspective stores its corners (validating, kept by undo),
`transform_layer`, `transform_layers`, a parallelogram `distort_layer` and
`transform_selected_pixels` set it, a perspective `distort_layer` stores its
corners and `transform_again` then repeats it (`corners` in the reply, one
undo), `set_layer_properties` keeps it, and at 16 bits two selected layers
do not validate while one does. As the `transform_again_after_edits.py` takes 1–3 measured it,
a same-size second document validates and repeats it, a 64×48 document
neither validates nor repeats a 64×64 memory (MCP names both sizes), a
transform there replaces it in every document, and closing the document it
was committed in keeps it; on a 64×48 document undo, redo, both undone and
redone, and History jumps before both transforms and back never change it;
`canvas_size` 80×48, `image_size`, `crop` and Rotate 90° make it unavailable
and their undo restores it (as does sizing back to 64×48, after which
`transform_again` repeats it); `flip`, `rotate` 180 and a quarter turn of a
64×64 canvas keep it. The perspective case,
at 8 and 16 bits: a ⌘T with its bottom-right corner dragged (6,4) stores
`Perspective(S, Q)`; ⇧⌘T is one step recorded as `transform_again
{rasterize_artwork: true}` and equals MCP `transform_layers {source_rect: S,
corners: Q}` and MCP `transform_again` (whose reply carries `corners`);
⌥⇧⌘T equals MCP `duplicate`; over a 16 px selection ⇧⌘T equals MCP; at 8 bits
a text-layer target refuses `AgentServer.truePerspectiveRefusal` over MCP
without `rasterize_artwork`, rasterizes with it, and prompts once in the UI; a
trapezoid remembered by `transform_selected_pixels` over (20,20,10,10) and
replayed over a selection above its horizon refuses in band and with one
alert (the core's sentence), and over the layer with
`RepeatableTransform.perspectiveRefusal`, leaving the document, selection and
memory unchanged. Then, at 8 bits, a two-layer ⌘T corner drag over layers with
transparent margins has the content union as its box, commits exactly MCP
`transform_layers` over that box, and the memory replays the same result.

"precision artwork transform" and "perspective
artwork set prompt" (`cmdt_fixes.swift`) check ⌘T over
editable artwork. On a 16-bit text layer a 15° ⌘T is one
"Transform Layer" step with no alert that keeps the artwork and equals MCP
`transform_layers` given the session's matrix (description, rect and six
`sample_pixel` points); a (7,0) translation and a shear keep it too; a true
perspective asks one "Rasterize text layer?" alert, rasterizes and records
`distort_layer {rasterize_artwork: true}`, and replaying that step through
`ActionPlayer` succeeds with the UI's result, at 8 and 16 bits; MCP
`transform_layer {rotate: 15}` and a sheared `distort_layer` (`rasterized:
false`) keep the artwork, and a trapezoid without `rasterize_artwork` refuses,
changing nothing. A 16-bit true-perspective ⌘T over two text layers asks exactly one
"Rasterize 2 editable artwork layers?" prompt and rasterizes both, and a 15°
⌘T over the pair asks nothing and keeps both.

"transform admission" (`transform_admission.swift`),
registered first so no later case's documents count against it, proves per-stage
admission — the largest sequential stage, `max(core, artwork)`, instead of the
old core + artwork + W·H·24 sum (at 16 bits, + the projection) — on five fresh
fixtures, each measured against the free working budget and each printing its
residency once open (`printResidency`: retained and transient bytes, B/px and
every category of at least 1 MB): a 37 MP 4:3 (7040×5280) 8-bit Rotate Canvas
17° (`CanvasGeometryJob`) whose core plan fits while the sum would not, then
publishes the rotated canvas; a 22 MP 3:2 (5760×3840) background plus text
layer turned 17° about (2880,1920) through MCP `transform_layers`
(`TransformWork.wait`), whose largest stage fits while the sum would not, then
answers `changed:true` with no rasterized layer, a background wider than
5760 px and the text layer still editable; a 30 MP 4:3 (6336×4752) 16-bit
Crop of a 5% inset straightened 7° with the default Catmull-Rom sampler
(`PrecisionGeometryGesture.finishOutcome`; the typed filtered turn's work
is bounded by the one-shot limit), whose largest stage fits while the sum would
not, then publishes the window with no alert; a 48 MP 4:3 (8064×6048) 8-bit
select-all `move_selected_pixels` by 16 px whose core plan fits while
core + W·H·24 would not, then publishes with no alert; and a 28 MP 4:3
(6208×4656) select-all `transform_selected_pixels` 15° bilinear whose
`max(core, σ)` fits while core + W·H·24 + σ would not (σ the transformed
selection), then publishes over the canvas box with no alert. Between the
16-bit Crop and the Move, a 24 MP (6000×4000) 16-bit Crop tool session at
Catmull-Rom takes two successive angle changes through
`refreshPrecisionCropPreview` (box (300,200,5400,3600), 6° then 7°): the
true preview sends `interactive` and keeps the interactive work limit, which
refuses it, so it lands at reduced resolution: status "Preview current
(reduced resolution; the commit renders at full size)"
(`GeometryProxyPreview.status`), `imageIsReduced`, and a 2700×1800
preview drawn into the 5400×3600 window (factor 2, from the commit plan's
work units, which the PASS line prints); the commit publishes 5400×3600 with
no alert. Then three 24 MP 16-bit
halves, each printing its wall time. H1: a ⌘T 17° at Catmull-Rom whose
preview lands reduced the same way, 3000 px wide; its commit, cancelled 0.4 s in
through the panel's Cancel, must return within 1 s of the click with nothing
published or recorded (the job's control reaches the kernel; 1.77 s before
that fix), and the uncancelled commit publishes a layer wider than 6000 px
with no alert; then, on a fresh fixture, a Crop straighten 7° commit cancelled
the same way, its session kept. H2: a bilinear Crop session takes
6° then 7° and BOTH previews must land at 5400×3600 (each was refused when a
preview worker counted its own reservation twice), the commit publishes the
window and the preview registry drains; it prints one handle snapshot
(`RasterResources.liveHandleSummary()`, the report's byte figures and host
counts). Between halves the
document closes and the free budget must climb back to its pre-half figure: the
load-independent fact that its memory is released, polled under a 120 s ceiling
only a leak reaches, with the drain time printed (`drained in <t> s`) and never
asserted, because how fast a 37 MP document drains depends on the machine's load
(a 10 s bound failed the Rotate half twice while other lanes built). The sizes balance both margins from the measured
residency (8 bits 12.00 B/px, 16 bits 20.04 B/px), and each PASS line prints
both.

"canvas geometry cancel" (`canvas_geometry_cancel.swift`) checks that the
Crop straighten and the filtered Rotate Canvas are one cancellable job. Each
Cancel leaves the document, revision, undo, dirty state, Actions, worker slot
and alert log untouched: the 8-bit UI Crop (a 3000×2000 fixture, box
(150,100,2400,1600), 7°) keeps its session's rect and angle, and a retry
publishes 2400×1600 as one undo step; the 8-bit UI Rotate Canvas 17° (a
3000×2000 fixture); MCP `crop` 7° and `rotate` 17°, each an in-band
`JobCancelled`. Each on its own fresh fixture with a text layer — the Crop at
13 MP 4:3 (4160×3120, box (208,156,3744,2808); its own check, "canvas
geometry 13 MP crop", registered second, right after "transform admission",
so the documents later cases leave alive in the process do not count against
its admission), the Rotate Canvas at 4000×3000 (its plan, ≈ 404 MB of
scratch, fits the 2 GiB reference working limit the runner sets) — a Crop and a Rotate
Canvas cancelled once the progress bar reads
≥ 0.6 (past the core step, on a 5 ms timer) keep the text description. Before
the Crop, the probe checks that the job's largest stage fits the free working
budget (the summed core + artwork + W·H·24 estimate fits too, so
"transform admission" carries the discriminating case); an uncancelled 13 MP Crop is then admitted, keeps the description and shows only
the "Crop" panel. A 16-bit 3000×2000 Rotate Canvas 17° cancels, then runs showing only the
"Rotate Canvas" panel (no display-preparation panel). Finally a whole-canvas
`crop` at angle 1e-10, a whole-canvas zero-angle `crop` and a same-size
`canvas_size` answer `changed:false` and record no step, and a straighten
window over 100 MP refuses with "The canvas cannot exceed 100 megapixels" (a
window past the canvas extends it). Last, the Crop tool's own whole-canvas straighten
at angle 1e-10, at 8 and at 16 bits (64×48), beeps
`CropSession.unchangedStraightenSentence` ("Nothing changed: straightening the
whole 64 × 48 canvas by 1e-10° changes no pixel.") with no edit, undo step or
Action, and at 16 bits a later box edit renders a new crop preview.

"auto-align cancel" and "stack mode cancel" (`stack_cancel.swift`) run
after it. Each builds a two-layer 4000×3000 document (the fixture and its
duplicate), calls MCP `auto_align_layers` or `stack_mode` (median) under a
`PanelCanceller` on the job's own panel ("Auto-Align Layers", "Stack Mode"),
and requires an in-band `JobCancelled` with the document, its revision, undo,
dirty state, Actions, worker slot and alert log untouched (`requireCancelled`,
shared from `transform_cancel.swift`). The same call, uncancelled, then answers
ok: the identical layers register with nothing `unregistered`, and the stack
adds its "Median" layer at index 2.

"merge panorama cancel" (`stack_cancel.swift`) runs after them. It
writes two identical 4000×3000 PNGs into the probe's folder and calls MCP
`merge_panorama` (Blend on) under a `PanelCanceller` on the job's own panel
("Merge Panorama"), requiring an in-band `JobCancelled`, no new document, no Action
step, a free worker slot and an unchanged alert log. The same call, uncancelled,
answers ok with nothing in `align.unregistered` and opens one document, which
the case closes.

"hdr toning cancel" (`stack_cancel.swift`) runs after it: MCP
`hdr_toning` (Equalize Histogram) on the same two-layer 4000×3000 8-bit
document under a `PanelCanceller` on the job's own panel ("HDR Toning"),
requiring an in-band `JobCancelled` with the document, its revision, undo,
dirty state, Actions, worker slot and alert log untouched. The same call,
uncancelled, answers ok, `flattened` and `bit_depth` 8, with one layer.

"save and open cancel" and "snapshot fingerprint cancel" (`save_open_cancel.swift`) run after
it. Each row clicks its job panel's Cancel (`PanelCanceller`) while a `QueueHold` keeps
`BackgroundWork.queue` blocked until the click lands, so the worker starts with its control
already cancelled however fast it would run. Save rows (8-bit native and JPEG, 16-bit native,
TIFF and JPEG, the last a downconvert-then-encode compound): save, edit, save again and cancel;
the save completes with `NSUserCancelledError`, the file keeps the first save's bytes, no staged
name is left, the document stays edited, no alert is recorded and the worker is free; a native
row also cancels the close-time `save(withDelegate:…)`, which answers `didSave` false; then an
uncancelled save succeeds. Open rows (an 8-bit PNG, a `.doctored`, a 16-bit TIFF) throw
`JobCancelled` and open nothing, then open. MCP `save_copy` answers `JobCancelled` in-band and
writes nothing. The second case cancels `ImageSourceFile.fingerprint` and
`RawSourceSnapshot.capture` (an uncancelled fingerprint is the file's SHA-256), then the
"Capturing Camera RAW", "Reading Image" and "Checking Linked Image" waits from MCP
(`place_image`, `get_image_source` over a linked `develop.dng`), each answering `JobCancelled`
rather than a link status, and each running uncancelled after.

"float quick mask fill" and "target default layer" (`depth_targets.swift`) run
after "info analysis". The first opens the committed 32-bit float fixture
(`core/tests/fixtures/float_11f/scene.tiff`) without activating the app, sets
u16 coverage 129 and enters Quick Mask: the six fill items validate, Fill with
Foreground white fills the coverage to 65535 as one file-clean "Fill" entry
recorded as one `fill_selection` step with `target: "quick_mask"`, Undo/Redo
walk it, MCP `fill_selection` black empties it, `stroke_selection` still
refuses, and outside Quick Mask Fill… and Fill with Foreground validate and
`fill_selection` fills the float layer (`changed: true`, `storage:
"rgba32_float"`), while a pinned `target: "quick_mask"` fill refuses
("is not in Quick Mask") and paints nothing. The second puts the panel
on a 16-bit mask: an untargeted Multiply `eraser_stroke`
gets "16-bit retouch supports Normal blending only." from `DocumentPrecision`
and `target: "mask"` is admitted (the case used `gradient` until the
16-bit gradient gained a blend mode).

"float paint strokes" (`float_paint.swift`) runs after "float quick mask
fill", on the same float fixture. `DocumentPrecision.allows` admits the Brush,
Eraser and Gradient, and since 4dbba7db the bucket and Dodge too. A
canvas Brush stroke (`beginStroke` / `continueStroke` / `endStroke`) with a
(4, 0.5, 0.25) foreground is one "Brush Stroke" job whose centre pixel reads
those numbers, is one undo, and records one `brush_stroke` step carrying
`rgba32` and no `color`, `rgba` or `color_space`. An Eraser stroke at opacity
0.5 halves alpha and keeps RGB; a stroke cancelled before the first poll ends
`cancelled` with nothing applied. With a fresh reveal-all mask targeted, an
Eraser stroke zeroes the u16 mask in its core as one undo step, and
`gradientPrecisionColor` black to white writes the coverage ramp (0 at the
left edge, 65535 at the right) as one step recorded with `target: "mask"` and
no `start_rgba32`, with the layer's pixels unchanged (read with the mask
disabled). On the layer, `gradientPrecisionColor` with that foreground records
`start_rgba32` / `end_rgba32` alone and lands both endpoint values. Last, a
Brush whose stored mode is Screen starts no stroke and records one alert
naming the mode.

"float retouch strokes" (`float_retouch.swift`) runs after it. The float
fixture is enlarged to 160 × 120 with `canvas_size`, ramped with `gradient`
(red 0 to 8 across the width, so most of it is above white) and given one
dark `brush_stroke` blob. `DocumentPrecision.allows` admits the Clone Stamp,
Healing Brush, Spot Healing, Patch, Remove and Content-Aware Move, Red Eye
and the Blur, Sharpen, Smudge and History brushes, and since
4dbba7db the bucket, Dodge, the Sponge and the Magic Wand. With the Clone Stamp selected and `canvas.cloneSource`
set, `retouchSourceOverlayImage()` and, mid-stroke, `strokeSourceImage` each
return an image with no alert (a float plate is displayed through the
document's tone map); the stroke is one job whose centre pixel reads the
source's above-white values, and one undo; a clone cancelled before the first
poll ends `cancelled` with nothing applied. A Healing Brush stroke from 40
rows up and a Spot Healing stroke over the blob each complete as one job and
one undo and read the scene there (2 % and 5 %). A Patch drag of a square
around the blob (`patchSession`, `onPatchCommit`), a Remove stroke
(`removeStrokeCommitted`) and a Content-Aware Move of that square
(`contentAwareMoveCommitted`, the blob landing 35 rows up) each complete as one
job and exactly one undo. With the work path current and a (4, 0.5, 0.25)
foreground, Stroke Path validates enabled and `strokeCurrentPath` is one
"Stroke Path" undo step whose recorded `stroke_path` carries `rgba32` and no
`color` or `color_space`, the line reading those numbers. Last, a Clone Stamp
whose stored mode is Screen starts no stroke and records one alert naming the
mode.

"float retouch brushes" (`float_retouch_brushes.swift`) runs after it,
on the same 160 × 120 ramp with one `brush_stroke rgba32: [5000, 5000, 5000,
1]` blob. `DocumentPrecision.allows` admits the Blur, Sharpen, Smudge and
History brushes, and since 4dbba7db the Sponge. Each canvas stroke (`beginStroke` /
`continueStroke` / `endStroke`) is one job, and one undo returns the document
handle and the history's current state to what they were. A Blur stroke
across the blob raises no alert, lifts a pixel beside the blob to a green
above 1 and lowers the blob's centre, which stays above 1. A Smudge stroke
from the blob 30 px left leaves the stroke's end, scene before, reading a
green above 1000. With `history.brushSourceID` set to the picture's state and
a bright `brush_stroke` painted over the ramp, a History Brush stroke at full
opacity makes the line's middle pixel read exactly what it read before the
paint.

"float filters" (`float_filters.swift`) runs after it, on the
same float fixture. All twenty-four Filter menu items a float layer runs
validate on the layer (the eleven linear ones, Add Noise and Pixelate, and the
eleven run on the display encoding, Presence and the Develop Filter among
them), and so does Remove Red Eye; with the mask targeted all but Liquify and the
Develop Filter validate (the plane filters); in Quick Mask (entered with a selection, so there is coverage) only
`showBlur:` validates, as the Quick Mask blur. A Gaussian Blur request through
`PrecisionAdjustmentSession` lands a preview in `canvas.previewImage` with the
document untouched; its commit changes the float layer as one undo step and
one recorded `apply_filter` `blur` step, with a red above 1 still in the 8.0
block's row; `repeatLastFilter:` then validates and adds one more step.
`showLiquify(nil)` presents the workspace with `canvasView.image` at the
proxy's size (the layer's own 48 × 32) and Apply disabled; a full-strength
size-16 push from (20, 16) to (26, 16) through `strokeBegan` / `strokeMoved` /
`strokeEnded` changes that image and enables Apply; the Apply button moves the
layer's linear sample from (20, 16) to (26, 16) in one undo step.

"float style preview" (`float_style_preview.swift`) runs after "typed style preview",
its float twin: on the committed float fixture and on a copy resized to 2600 × 1700 by
`image_size`, the Layer Style sheet opened on Color Overlay lands a preview at the
expected size (520 × 340 with `PrecisionStylePreview.reducedStatus` on the large
one); on the small one the preview differs from the unstyled display and is the
display of the document Apply publishes within 1 code (`PreparedDocumentEdit` of
each); Cancel leaves no preview, the preview registry at its entry value and no
edit; Apply publishes one step holding the authored Color Overlay at full size and
one undo restores the document. The look on screen is the owner's hand check.

"float plane edits" (`float_plane_edits.swift`) runs after it, on the same float
fixture with a mask and an alpha channel made from a rect selection. On the layer
Levels validates and Auto, Invert and Shadows/Highlights do not; on the mask and on
the channel Invert, the three Auto items, Levels, Curves, Threshold and
Shadows/Highlights validate (a mask or channel is u16 coverage, edited as at 16
bits), and Invert Channel on the channel; on Red Levels and Curves validate and
Invert, Auto and Shadows/Highlights do not; on the layer's Alpha Invert, Levels and
Shadows/Highlights validate and Auto does not; `applyInvert(nil)` on the mask writes
65535 − v as one undo step; in Quick Mask none of them validates. A 32-bit
Grayscale document (the "Grayscale 32" colour-mode row) answers the same items on
its mask and channel as at 16 bits, and keeps Auto Tone off on the layer.

"byte set perspective prompt", "set prompt decline and truncation",
"parallelogram copy replay" and "copy preview tick cost"
(`transform_prompts.swift`) run after them. An 8-bit
true-perspective ⌘T, ⇧⌘T and ⌥⌘T over two text layers each ask exactly one
"Rasterize 2 editable artwork layers?" prompt and rasterize both (⌥⌘T the
copies, the originals stay described); the background plus one text layer asks
one "Rasterize text layer?" carrying `setRasterizeReason`. A declined set prompt (a probe-local `NSAlert.runModal`
swap, restored in a `defer`) at 8 and 16 bits publishes nothing, keeps the
session and names the decline note; six text layers list five names and
" and 1 more". An 8-bit ⌥⌘T parallelogram over a text layer asks nothing, keeps
the copy described, and its recorded `transform_layers` step and a direct call
land the same copy. The last case times the 24 MP 16-bit text ⌥⌘T preview's
duplicate, per-tick work and whole ticks against ⌘T's (information, not
assertions); the recorded run printed `24 MP 16-bit text ⌥⌘T preview tick
on main (Swift -Onone, release core): duplicate median 3.88 ms, max 5.05 ms;
⌥⌘T work median 26.62 ms, max 28.31 ms; ⌘T work median 22.02 ms, max 23.84 ms;
⌥⌘T tick median 30.90 ms, max 32.96 ms; ⌘T tick median 27.15 ms, max 32.41 ms;
frame budget 16.7 ms; verdict ok`.

"preview own lease" (`preview_admission.swift`)
runs after them. It opens a 3000 × 2000 16-bit document, takes P =
`projectionScratchEstimate()`, evicts, holds a `PrecisionEditPayload` ballast
leaving F = 1.5P + 64 KiB free (it requires P + 64 KiB ≤ F < 2P + 64 KiB and
prints both), and requires the typed opacity drag's preview to land: its worker
admits P beside its own P + 64 KiB reservation unless it runs that reservation
as its own lease, so with the drag on `run` the case fails. The ballast is then
released, the drag cancelled, and the registry must drain. Then a 16-bit and a
masked 8-bit text-layer ⌘T 17° must each hold, while the preview is in flight,
at least 132 MiB of payload bytes (the artwork stage's lease, which every
admission counts on every thread) beside a nonzero core reservation, land, and
release both once the session ends.

"stroke layer edge" (`stroke_layer_edge.swift`) runs after them: Edit ▸
Stroke… with nothing selected, through `applyStroke` / `strokeSelection(nil)`
and MCP `stroke_selection`. A text layer added at least 30 px inside a 200 × 140
document, stroked Outside 10 px (its buffer keeps 4–8 px of transparent padding
round the glyphs, which a 4 px band never leaves), must raise exactly one
"Rasterize text layer?" alert and one "Stroke" step, drop the description and
grow to a rect that
strictly contains the old one inside the canvas; after undo MCP must answer
`outline: "layer_edge"`, `changed: true` and land the same rect and pixels. A
background moved 20 px left, stroked Inside 6 px, must keep canvas (0, H/2),
paint layer-local (0, H/2) the stroke colour, keep its rect and equal MCP.
It then prints an INFO line (no bound): the median of three Outside 4 px
strokes, scratch query plus job, of a sparse 6000 × 4000 layer holding one
200 × 200 square, whose rect must stay unchanged.

"crop delete cropped", "fill grows trimmed layer", "convert precision default",
"new entries into group", "window memory" and "long text line"
(`v1_fixes.swift`) run after them. On a 64 × 48
document at 8 bits (with a 10 × 10 layer straddling the window's corner) and at
16 bits, a Crop tool commit over (10, 8, 30, 20) with Delete Cropped Pixels and
MCP `crop delete_cropped:true` must leave each plain raster as its intersection
with the new canvas holding the source's own samples, as one "Crop" undo step
whose recorded step carries `delete_cropped`; without the option the layer keeps
its whole rect and the step has no such key. A 5° straighten over the same
window must leave each plain raster as the plain straighten's raster clipped to
the canvas with its samples, from the Crop tool's commit and from its recorded
step replayed over MCP. (The Live Photo claim row went with 35befd6b, which
removed Live Photo layers and the straighten's `rasterized_layers`: every
description a straighten meets now re-renders.) Fill… (`applyFill`) and
`fill_selection` with nothing selected must grow a 10 × 10 layer at (20, 15) to
the 64 × 48 canvas, every pixel the fill colour, as one "Fill" step, and keep
its rect under Preserve transparency and for a selection inside it.
`ConvertPrecisionSheetController.initialStructure` must answer Preserve Layers
for a two-layer 8-bit, a 16-bit and a 1,024-layer document (the most the host
can build: the core refuses the 1,025th layer, so the record cap's blocked plan
stays with the core's tests), and Flatten with the core's sentence for a layer
carrying a Live Photo claim; the sheet's radios and status line must agree. With
a group active, New Layer and a parameterless New Adjustment Layer must land as
the group's top child, select it, leave the disclosure as it was and record
`position: "into_group"`, and the recorded `new_layer` step must land the same
place over MCP; with a plain layer active both land above it and record no
position, at 8 and 16 bits. `EditorWindowMemory.placement` must keep a frame
with no window at its origin, step it (22, −22) once per open window at the
stepped origin, and fit a frame off or larger than the display onto it; a memory
must round-trip through a private `UserDefaults` suite and load nil when empty
or unreadable; `EditorWindowMemory.isEnabled` must be false under the runner, a
moved and closed editor window must write nothing, and `applyPanelLayout` must
set the panel's visibility and tab. A 1,000-character single line of prose,
added at 24 px with `wrap_width: 0`, must render as one line with opaque ink
and ink in its last tenth, and one undo must remove it; 2,000 characters must
refuse with "artwork outline exceeds the flattened edge limit" and change
nothing (the bound is 524,288 edges, and the pangram is about 450 a character
at 24 px). `ArtworkGeometryWork.scratchBytes` over two text layers must be the
118 MiB coverage bookkeeping once plus each layer's own planes, and an MCP 3°
straighten of that document must re-render both.

"late busy reopen", "typed style preview" and "layer via typed"
(`v1_16bit.swift`) run last. The first, at 8 and at 16 bits
(320 × 240), presents the real Gaussian Blur sheet on a text layer, moves its
slider to sigma 7 and presses Apply under a probe-local `NSAlert.runModal` swap
(restored in a `defer`) that answers "Rasterize" and, on the first prompt only,
takes the worker slot with a `WorkerHolder`: the slot is taken after the sheet's
own slot wait, behind the prompt. Apply must return with exactly one prompt
asked, no alert recorded and the document, history and undo stack unchanged,
and a second `SliderSheetController` must be up with its slider at 7 and
`BackgroundWork.busyMessage` on `tone.preview.status`. After
`holder.releaseNow()` a second Apply on that sheet must ask again, commit as one
history entry that rasterizes the layer and undo back to the source; at 8 bits
the "Gaussian Blur" job panel's bar (every panel's bar zeroed before the press)
must read at least 0.999 when Apply returns. Each depth waits out
`BackgroundWork.anonymousWaitLimit` (5 s) once. The second opens the Layer
Style sheet on Color Overlay (`editLayerStyle(0, initial: .colorOverlay)`) on a
16-bit 512 × 512 and a 3000 × 2000 document: the canvas preview must land at
512 × 512, and at `ProxyScale`'s 600 × 400 with
`PrecisionStylePreview.reducedStatus` on `layer-style.status`, and its mean
colour must be the overlay's red (an opaque layer under a 100% Normal overlay);
Cancel must leave no preview, `SelectionWorkBudget.scratchBytes` at its value
before the sheet and no edit, with nothing landing in the next 0.3 s; Apply on a
fresh sheet must publish one step whose layer carries the authored overlay on
the full-size document, leave the registry at the same value, record no alert
and undo back. A Color Overlay has no lengths, so one more 3000 × 2000 document
carries a 100 px inside #00ff00 Stroke and opens the sheet on Stroke: on the
600 × 400 preview's middle row column 10 must be the stroke's green and column
30 must not be, which is the 20 px band `scale: 1 / factor` gives (an unscaled
style draws 100 px, one scaled the wrong way 250 px). The third sets a (10, 8, 30, 20) selection on a 16-bit 64 × 48
document: `layerViaCopy:` and `layerViaCut:` must validate, and each action must
add "<name> copy" above the source, active, holding the source's samples inside
the selection and alpha 0 outside (the cut leaving alpha 0 inside the source
and its samples outside), as one "Layer Via Copy" / "Layer Via Cut" step that
one undo removes, with no alert.

The v1 UI coverage cases drive the sheets and menu actions of the 32-bit float,
stack and Develop batches through their own controls, as a user would, and come last in
`checks` (the Develop cases at the very end). `ui_support.swift` holds their
shared helpers: `ModalSteps` drives one `ModalCardWindowController` card (the
modal window with the given title) from a timer in `.common` and `.modalPanel`,
one step per tick, and aborts the modal on a throw or a 90 s stall;
`uiControl` finds a control by its accessibility identifier; `uiValidates`
asks `validateUserInterfaceItem`; `uiRecorded` brackets a body with
`ActionRecorder`. Each case closes every document it opened (including the
ones Load Files into Stack and Merge to HDR create), stops the recorder in a
`defer`, and asserts the handle, the history, the undo stack, the recorded
steps and `AutomationAlerts.recorded`. File panels are never run: Load Files
into Stack and Merge to HDR are entered past their open panel
(`AppDelegate.loadFilesIntoStack(urls:)`, `AppDelegate.mergeToHDR(urls:)`).

"view exposure sheet" (`ui_float_view.swift`): 32-bit Exposure…
validates on a float document only and Reset only at non-zero stops; the
card's field at −2 previews in the canvas's proof slot and Cancel puts 0 back;
the slider at −3 and Done keep "Exposure -3.00 EV" with no step, undo, dirty
flag, Action or alert; across an MCP `canvas_size` no exposed image of the old
size is up at any pump tick; a render refused for memory (a held
`PrecisionEditPayload` ballast) clears the slot. "tone map sheet preview": a
chosen operator is a candidate drawn in the proof slot with the document
untouched; Cancel clears it with no step; Apply is one "Tone Map" step and one
recorded `set_tone_map` step that one undo restores. "float export rows": File
▸ Export As ▸ Other… lists exactly BMP and JPEG XL on an 8-bit document and four
formats on a float one, starting at OpenEXR with the depth row hidden and the
float-samples row shown; half samples encode smaller in OpenEXR and TIFF, and
Radiance hides the samples row; TIFF… has no format row and offers 8-bit,
16-bit and 32-bit float, starting at 32; at 16 bits with Output sharpening
ticked, 32 hides the sharpening box, its method and the profile, and 16 again
shows all three with the box still on; on a 32-bit Grayscale document (no
sheet) Other… lists BMP and JPEG XL, HEIC offers 8 and 16 bits and TIFF 8, 16
and 32; Cancel leaves no step, dirty flag, Action or alert. The write itself
sits behind `NSSavePanel.beginSheetModal` and is NOT reached. "export again"
(`export_again.swift`): with no `LastExport` record File ▸ Export Again is built
visible directly after Export As, titled "Export Again" with ⌥⇧⌘W (Other… has
no default chord), and the refresh hides it while `ShortcutMenu` still lists it
with ⌥⇧⌘W as its default and no fixed chord; a recorded 8-bit JPEG at quality 70 loads back equal, titles
it "Export Again (JPEG)" and adds no preset or broken row; Export Again opens a
sheet with no format row, quality 70, Export… as the primary button and no
destination line or Choose Location…, and Export… opens a save panel starting
in the recorded folder and proposing `<name>-export.jpg` (the case answers it
through the sheet's `askDestination` hook, since a probe cannot create a save
panel) with no alert, history entry or dirty flag; 77 typed into the quality field with no
Return or Tab and then Export… writes at 77 (the record and the document's JPEG
quality say 77) and Export Again on a second document opens at 77; a deleted
folder keeps the record with no folder to start in; PDF and PSD records
round-trip with their titles; 300 bytes of junk load as no record; a BMP record
opens the Other… sheet at BMP and a JPEG XL preset switches it to JPEG XL.
Three cases in `export_feedback.swift` read what an export says. "export notice"
(a 64 x 48 fixture, a scratch folder, `LastExport` removed before and after)
requires the status bar's `status-export` segment empty and hidden before any
export and after Save As to a `.rz`; then Export As ▸ JPEG…, Export Again and
Quick Export (a default PNG preset with the pattern `{name}-quick-notice`, the
old default restored) each to show exactly "Exported <file> · <its size on
disk>" with the path as the tooltip, then empty and hide within 20 s, with no
alert; the PDF and PSD panels cannot run headless, so it requires their callers
in the source (`showExportNotice(wrote: ` twice in `EditorViewController+Export.swift`,
once in `ImageDocument+PSDExport.swift` and in `ExportWorkspaceSheetController.swift`).
"export preview spinner" (1200 x 1000) requires, at once after
`presentExport`, an empty `export.preview` and a shown `export.previewSpinner`
centred within 1 pt on it; once Export… enables, the picture set and the spinner
hidden; and quality 50 to read "Encoding preview…" with the picture kept and no
spinner (AppKit reports no animating state; the turning is a hand check).
"export proposed names" requires Export… on JPEG, PNG, WebP, GIF and TIFF to ask
for `<name>-export.<fileExtension>` (`.jpg` for JPEG) in the format's own type.
The seven "export sheet" cases (`export_sheet.swift`) present File ▸ Export As's
sheet on a 64 x 48 fixture. "export sheet fit": JPEG through Long edge, Output
sharpening, Smart Sharpen and Display P3, a 16-bit TIFF at 8 bits (Dither shown)
through the same four, and a CMYK TIFF with its note keep one `view.fittingSize`
height and one window frame per sheet, at most 668 pt (the heights are printed).
"export sheet grid": at JPEG with Long edge and sharpening, the alignment rects of
thirteen controls start within 1 pt of one x. "export sheet value": Long edge 0
or empty, Scale 0 % or 1601 % and Quality 0 read the sheet's own sentence with
Export… disabled and the last preview kept at alpha < 1; 1600 % encodes; Width
70000 is the core's refusal starting with a capital. "export sheet size line":
`export.fileSize` is the result's bytes as `ByteCountFormatter` writes them, at
13 pt or more and larger than `export.status`, which reads "64×48 px · 8-bit".
"export sheet units": the Metadata policy and Preset pop-ups start at None; Value's
label and unit read Width, Height, Long edge (px) and Scale (%); the Quality slider
runs 1…100 from 90 and writes the field; a record carrying a policy shows Custom
until item 0 is chosen; a policy and a preset named None are rows of their own.
"export sheet unreadable value" (Long edge "inf", "1e30") and "export sheet
unreadable radius" (Unsharp Mask's Radius "inf", "nan") end in a refusal or an
encode, not a crash.
The two "preset policy" cases (`export_policies.swift`) open a 64 x 48 JPEG with a camera
model, a GPS position and an IPTC byline, and read the exported files back with ImageIO.
"export sheet preset policy": a preset naming a drop-all policy, chosen in the Preset
pop-up or loaded through Manage…, writes none of the three, and so does the Metadata
policy pop-up alone; after a preset the pop-up reads the policy in force (the named row,
the row equal to an embedded policy, None or Custom); a preset naming a deleted policy
leaves the settings alone and is named in the status line, which a landing encode keeps.
"layer export preset policy": the same named policy through File ▸ Export Layers…, a policy
row chosen before a preset staying in force, "Preset / custom" restoring the preset's
policy, and the deleted policy refused.
The five "caf" cases (`caf_sheet.swift`) open Edit ▸ Content-Aware Fill…'s sheet on a
1200 x 1000 ramp whose selection is a 100 x 100 red square at (1050, 50), with the sheet's
options at Ring 48 and Seed 0. "caf sheet fit": `view.fittingSize`'s height at open, when
the candidate is ready and with `caf.status` holding the core's 95-of-80-megapixel refusal is
one height of at most 668 pt with an unmoved window (the heights are printed); that refusal
fits the status line's height and the hint is one line. "caf sheet focus": with Current
Layer the preview is the first responder after 0.2 s and Ignore adjustment layers is
disabled; with All Layers it is enabled until Current Layer is chosen. "caf preview centre":
Before at 100% shows the red square at the preview's centre, for the rect and for a byte-100
mask over the same box, which has no outline. "caf preview pan", Before from a ready
candidate: a Space-drag of 200 pt at 100% and a 200 px scroll move the centre colour with no
source operation and the same candidate; a Space-drag at Fit paints nothing; a plain drag at
100% paints one exclusion and drops the candidate; after Radius 24 is entered and keeps the
keyboard, a Space-drag pans, Radius stays 24 and nothing is painted. Key events go through
`NSApp.sendEvent`, so the preview's local Space monitor sees them; mouse and scroll events go
to the preview's own methods. "caf sheet new layer active": Output New Layer, Prepare and
Apply leave layer 1 the active, only selected layer; Undo gives back layer 0 and Redo layer 1.
"auto-blend added layer" (`ui_stacks.swift`): Auto-Blend's Apply, Stack Images with Seamless
over two 200 x 150 frames, makes the merged layer 2 the only selected layer; Undo gives back
layers 0 and 1 (primary 1) and Redo layer 2.
The six crop cases (`crop_tool.swift`) run on 300 x 200 byte documents with the window at
2600 x 700 where the bar is read. "crop commit closes box": a Free crop to (30, 20, 200, 120),
its Undo and Redo, and a straighten-only commit at 3° leave no session and no overlay with the
Crop tool still chosen and a drag from the pasteboard still admitted; a press and ⌃-drag then draw (20, 20, 100, 60), the Straighten field opens
a box at 2°, and a 16-bit 64 x 48 crop to 40 x 30 and its Undo leave no box. "crop ratio centre":
16 : 9 on the fitted box at 4° keeps its centre (0.5 px) and width (1 px), wedge-free; 1 : 1 on
the whole canvas is (50, 0, 200, 200); (-50, -20, 400, 240) becomes 400 x 225 about (150, 100);
(0, 0, 120, 60) becomes (0, 0, 120, 120). "crop orientation swap": `crop.orientation` turns 3 : 2
into 2 : 3 about the centre (kept by a new box) and back to 200 x 133.3; a Free (20, 40, 100, 50)
becomes (45, 15, 50, 100); a Free box at 10° swapped is tall, centred and wedge-free at 10° and
at 11°; 1 : 1 ignores the click. "crop straighten preview clip": a green picture at 10° drawn
into an sRGB context 60 px larger leaves no green outside the canvas; with the box at (-40, -40,
380, 280) none outside the canvas and the box, dimmed green in the box past the canvas, and
`cropExtentLayer` showing the box. "ruler straighten crop": with `ruler.crop` on, Straighten
Layer along (20, 40)-(280, 66) gives `CropFit`'s box and the `straightenedCrop` bytes at it as
one step recorded with `crop` true; off, the canvas keeps 300 x 200 and the step has no `crop`.
"options bar title ink": the tool name of Gradient, Rectangle Select, Ruler and Color Sampler,
drawn 24 pt wider, inks inside its laid-out label and matches it column for column.
"hdr export rows" (`ui_hdr.swift`): HEIC… on a float document starts at 32-bit float with the
HDR encoding row at Gain map; a gain-map and a PQ HEIC each enable Export…;
choosing 16-bit hides the HDR row; AVIF… offers exactly 8-bit and 16-bit, shows
no HDR row and enables Export….

"presence sheet" (`ui_presence.swift`): at 8 and 16 bits Filters ▸
Presence… opens three sliders; Apply at 0/0/0 is no step and records nothing;
30/20/10 previews with the document untouched, and Apply is one step, one
recorded `apply_filter` `presence` step carrying the three integers, and one
undo; it validates on a float document too (see "presence float").

"smart sharpen sheet" (`ui_smart_sharpen.swift`): at 8 and 16 bits Filter
▸ Sharpen ▸ Smart Sharpen… opens ten sliders and the Remove popup at their
defaults; amount 150, radius 2, noise 20, shadows fade 30 and Gaussian Blur
preview with the document untouched, and Apply is one step and one recorded
`apply_filter` `smart_sharpen` step carrying the settings; ⌃F repeats it as one
more step and two undos restore the document; the item validates on a float
document.

"develop filter sheet" (`ui_develop_filter.swift`): Filters ▸
Develop Filter… sits directly above Lens Correction…; the sheet opens with
its preset popup on Default, Contrast 40 reads Custom, and Reset puts Contrast
back to 0 with the popup reading Default; Cancel changes and records nothing.

"load files into stack", "auto-align action", "stack mode items" and "reduce
noise stack sheet" (`ui_stacks.swift`) work on value-noise PNGs the case
writes. Load Files into Stack sorts "frame 10", "frame 2", "frame 1" into
natural order bottom-first; a file of another size grows the canvas and shows
exactly the notice the load returns (none for these files); a file that is no
image shows one "Could Not Load the Files into a Stack" alert and opens no
document. Auto-Align Layers validates with two
selected raster layers and not one, aligns a layer drawn (24, −16) off within
8 codes at five interior points as one entry and one recorded step, and on two
identical layers changes and records nothing (this found the defect below);
a (3, −2) shift on a 4096 × 3072 frame registers within 1 px at every corner
and aligns as one entry.
Each Stack Mode item, by its tag, adds a layer named after the mode on top,
active, with its sources hidden, as one entry and one recorded `stack_mode`
step; a tag out of range changes nothing. Reduce Noise from Stack opens on
Median; Cancel changes nothing; Mean and Apply add "Noise Reduced" as one
recorded `reduce_noise_from_stack` step. Found: on two identical 800 × 600
layers Vision's two-pass homography moved the corners 0.12 to 0.39 px, past
`AutoAlign.unchangedThreshold`, so Auto-Align resampled an already-aligned
layer and left an undo step; `AutoAlign.register` now gives way to the
identity when the answer agrees no better than it and moves no corner more
than half an analysis frame pixel (`AutoAlign.identityRadius`).

"merge to hdr sheet" and "merge layers to hdr sheet" (`ui_merge_hdr.swift`),
on three exposures of one scene (gains ¼, 1 and 4): the card shows one
EV field per file, estimated EVs reading about -2, 0 and +2 around the middle
exposure (the middle exactly "0.00"); an empty or non-numeric one disables
Merge; an edited EV, Align off and Remove Ghosts on merge into one new 32-bit
float document titled "bracket 1 HDR" with the files' bytes unchanged; Cancel
opens nothing. Merge Layers to HDR… validates on three selected layers of an
8-bit document and not in a float document whose two selected raster layers
pass Auto-Align's test (so only the float rule disables it); its card shows the
note that the EVs are estimated again on the aligned frames, and its Merge
opens a new float document titled "<the stack's base name> HDR" and leaves the
source's handle, history, dirty flag and recorder alone.

"merge hdr card scale" runs the card alone on hand-made frames: estimated EVs
0, 1.996 and 4 read "-2.00", "0.00" and "+2.00" with the estimate note shown,
and an untouched Merge returns them exactly, not entered; "-1.00" typed into the
first field hides the note and returns 0.996, entered; 1.997 beside 2.0 reads
"0.00", never "-0.00"; three unknown frames open empty with no note and return
the typed -2, 0 and 2. "merge layers to hdr refined" stacks the same exposures
with the outer two shifted (16, −10) and (−12, 8): the card's estimate is more
than 0.1 EV off somewhere (the fixture discriminates), and with Align on and
the fields untouched the merge shows exactly one alert, saying the EVs were
estimated again on the aligned frames, with three values within 0.1 of -2, 0
and +2. "auto-align and auto-blend hints" (`stack_sheet_hints.swift`) loads
both dialogs' views: each hint is one sentence (Auto-Align's says the bottom
layer stays put and the canvas grows), and every projection radio, both lens
boxes, every Method item, the Method pop-up (following its chosen item) and the
three Auto-Blend boxes carry a tooltip, together holding every fact the old
hints gave. "contact sheet titles" (`contact_sheet_titles.swift`): File ▸
Contact Sheet…'s document output is titled "<base name> Contact Sheet", a sheet
of that sheet "<its base name> Contact Sheet", and `contact_sheet_from_sources`
"Contact Sheet".

The contact sheet's cells, Cancel, Order, sources and Preset list
(`contact_sheet_sources.swift`). "contact sheet cells": the default layout's
`encodeSize` is `.width(256)` for 1200×800, `.height(256)` for 800×1200 and
`.none` for 200×100, `ContactSheet.build` makes those documents' layer cells
256×171 (all three layers), 171×256 and 200×100, and the 1200×800
`contactSheet` checks out exactly one panel, "Contact Sheet", not shown at
once. "contact sheet cancel cells": a 3000×2000 document of six layers; a
canceller clicks the panel's Cancel once its line reads "Building cell k of
6…", and `contactSheet` throws `JobCancelled` with no document opened, no step
recorded, the document as it was, the worker free and no alert. "contact sheet
order": a2, a10 and b (red, green, blue) loaded with `ImageDocument.openStack`
in name order; MCP `contact_sheet` with `order: stack` runs red, green, blue,
the default blue, green, red, each recorded step carries its order, an unknown
order is refused, and `ActionPlayer.run` replays the stack step red, green,
blue. "contact sheet sources": Items ▸ Open documents (the Items action is sent
only with that item chosen) builds, pixel for pixel, the sheet
`contact_sheet_from_sources` builds from the same documents; `useFiles` with a
folder of a2, a10, b and c.svg (the Files… panel's completion; the panel
itself is a hand check) shows Files… and "3 cells … · 1 left out", an empty
folder changes nothing, and Build Sheet, `files` naming the three PNGs and
`files` naming the folder (`skipped`: c.svg) all give the same red, green,
blue sheet, with no step recorded. "contact sheet presets": with the probe's
empty library the Preset pop-up holds one disabled "No export presets saved
yet." item and Output's "Export through a preset" is disabled with its
tooltip; once a preset is saved (and deleted after) a new dialog lists it and
enables that output.

"contact sheet host files" (`contact_sheet_host_files.swift`): a folder of
`core/tests/fixtures/host_stills_opaque`'s source8.png, heic8, jxl8, avif8,
jp2-8, gainmap and heic10, the Develop cases' `develop.dng` and a one-byte
i.svg expands to the eight files a…h in name order with i.svg left out;
`ContactSheet.build` makes eight cells under exactly one "Contact Sheet" panel,
not shown at once, with the worker free after: a…g 64×48 and the camera file
192×256 (upright, reduced to its cell), each 8-bit, one layer, no retained source; the lossless
HEIC, JPEG XL, AVIF and JPEG 2000 cells match the PNG's within 1 per RGB sample
with equal alpha, and the 10-bit HEIC's matches source16.png's core cell within
2 (each measured maximum is printed). The dialog's `useFiles` shows "8 cells …
· 1 left out" for that folder, "1 cells …" with nothing left out for a folder
of one HEIC, and for a folder of only an SVG returns false with
`ContactSheet.noFilesRefusal` as its message, the same sentence
`contact_sheet_from_sources` refuses with; Build Sheet equals, pixel for pixel,
`files` naming the folder (`cells` 8, `skipped` i.svg). A one-byte bad.heic is
refused with "“bad.heic” could not be opened as a contact sheet cell: …",
nothing opened and the worker free. No step is recorded.

"contact sheet file cells" (`contact_sheet_file_cells.swift`): each file cell
is reduced to its cell as it opens (`ContactSheetFileCell`). Three sub-checks,
each collecting its own failure: (1) under the runner's 2 GiB working limit,
`contact_sheet_from_sources` over five white 8000×6000 PNGs (one written, four
copies) builds 5 cells on a 1104×608 sheet whose `working_memory_plan_bytes`
is `ContactSheetAdmission.composeScratch` over a 256×192 largest cell, and no
8000×6000 document is alive afterwards (before the reduction the fourth open
was refused "on its own"); (2) `ContactSheet.build` over a 600×400 sRGB PNG, a
400×700 PNG tagged Display P3, a 300×300 PNG with an alpha ramp and a 100×80
PNG, captions off, makes 256×171, 146×256, 256×256 and 100×80 cells, each
8-bit with one layer, whose sheet equals byte for byte
`RasterExport.contactSheetCompose` over the four full-size opens, with the
worker free and no step recorded; (3) `core/tests/fixtures/host_stills_opaque`'s
heic8.heic, routed as a host still, in a 32×32 cell is one 32×24 cell (its own
64×48 before the reduction), 8-bit, one layer, no retained source.

"float lens correction sheet", "float liquify sheet" and "paths panel stroke
float" (`ui_float_sheets.swift`) on a float layer: Lens Correction's
first slider previews with the document untouched, Cancel leaves nothing, and
a second sheet's Apply is one step and one recorded `apply_filter` step that
keeps a red above white; Liquify's push then Cancel leaves the handle and the
undo stack, and a second workspace's push and Apply record exactly one
`liquify` step; the Paths panel's Stroke Path button, sent up the responder
chain, and its row menu's Stroke Path… item, sent the same way and its sheet
applied with the Brush, are each one "Stroke Path" step recorded with `rgba32`
alone and the line above white. The case also sends MCP
`gradient` with three `stops` to the float layer and prints whether it answers
ok (it does).

"new document float" (`ui_new_document_float.swift`, 698b2d10) runs File
▸ New… (`AppDelegate().newDocument(nil)`) under `ModalSteps`: Pixels, 64 × 48,
sRGB, the Depth popup's "32 bits/channel (float)", then Create. White reads
[1, 1, 1, 1] at every pixel on a layer named "Background", Black [0, 0, 0, 1],
Transparent [0, 0, 0, 0] on "Layer 1", and Custom #336699 (the item chosen
with its action, which presents the Color Picker as a sheet on the card; a
Colors panel opened instead is closed at once and fails the run; 336699 typed
there and OK, the popup's retitled item showing it landed) the linear sRGB
decode of its codes within 1e-5 absolute, the
core's own bound for the built-in TRC (`core/tests/float_promote.rs`: a
1024-entry 16-bit `curv`). Each is a float document with no undo step, nothing
recorded and no alert. `NewDocumentProfile(name:)` refuses the Generic Gray
profile with a sentence naming its path and ending "Grayscale documents are
not supported.", and `new_document` at depth 32 refuses in band with it and
opens nothing.

"convert precision float" (`ui_convert_precision.swift`, 698b2d10):
Image ▸ Mode ▸ 32 Bits/Channel… opens the Convert Precision sheet on "To
32-bit float"; Prepare Preview and Apply Conversion turn a 64 × 48 8-bit
document into one "Convert to 32-bit Float (Preserve Layers)" step recorded
`convert_precision {mode: rgba32, structure: preserve}` whose pixels are the
linear sRGB decode (within 1e-5), and Convert Precision… "To 8-bit" (Preserve,
no dither) returns the original bytes exactly, recorded with `dither: none`; a
16-bit document returns every sample through "To 16-bit". With a Screen layer
the open-at-32 status reads `Preserve Layers cannot convert this document:
layer 1 "Layer 2": the screen blend mode is unavailable …`, Prepare keeps it
with Apply disabled, "To 16-bit" clears it with Preserve on and Flatten
enabled, and back to float restores it exactly with Flatten disabled; Convert
Precision… opens on "To 16-bit" with no status and choosing "To 32-bit float"
shows the same sentence with Apply disabled. Nothing blocked changes, records
or alerts. Found: `choiceChanged(_:)` re-derived the status line only when
leaving 32-bit, so entering 32 through the Mode popup showed an empty (or the
previous mode's) status while 32 Bits/Channel… showed the float plan's refusal;
every mode change now re-derives the status, and the radios still change only
on leaving 32-bit.

"convert precision apply" (`ui_convert_precision.swift`): on a 64 × 48 8-bit
document with an Exposure layer, Convert Precision… opens with Apply Conversion
enabled and its plan text running Blocked, Renders differently (one `  • layer`
row), Preserved, Not carried, a blank line and `preserveLosses` last, the text
through the Renders-differently row inside the scroll's visible height; Apply
with no Prepare Preview makes one "Convert to 16-bit (Preserve Layers)" step
recorded `{mode: rgba16, structure: preserve}`, two 16-bit layers, no alert,
undone in one step. On a fresh fixture Apply's "Converting to 16 Bits/Channel"
panel is cancelled under a `QueueHold` (`save_open_cancel.swift`): the sheet
stays up saying `JobCancelled.message` with Apply enabled, and nothing changes,
records or keeps the worker slot. A Screen layer opens 32 Bits/Channel… with
Apply disabled and To 16-bit enables it; a Live Photo claim opens on Flatten
with its sentence and Apply enabled, Preserve Layers disables Apply showing the
sentence, Flatten enables it, Prepare Preview on Flatten clears the status, and
Preserve again disables Apply with the sentence back. Each sheet is cancelled in
a `defer` when a check fails.

"select people" (`ui_people.swift`, 0af0e921) reads
`multiple-people/IMG_9639.jpg` and `phase6/photos/fur.png` in place from
`DR_JOBS_PROBE_FIXTURES` (`verify.py` passes it, defaulting to
`~/devel/doctored-fixtures`); PRIVACY: nothing derived from the photos is
written and the case prints numbers only. On the 8-bit photo Select ▸ Select
People… lists "Person 1" and "Person 2"; row 1 alone and Apply select exactly
`analysis.mask(subjects: [1])`, the other face's pin outside, as one step
recorded `select_subjects {model: people, instances: [1]}`; the preview's
click at a face pin toggles person 1 off and on, and adds them to [2]; All
People and Select ▸ All People select `analysis.aggregateMask` as one "Select
All People" step each, recorded `select_people`. After `convert_precision`
to 32-bit float the same flow finds the same two people at the same pins, each
x centroid within 1% of the width. On fur.png each command records exactly one
"No people were found in this image." and presents, selects and records
nothing.

"lens correction profile" (`ui_lens_correction.swift`, 58f5cc9c): a
quarter-size JPEG of Z6.NEF with its EXIF (`verify_v1_lensfun.py`'s camera and
lens). That drive develops the NEF in the app, which plans 2.46 GB, over this
process's 2 GiB pin, so ImageIO writes the JPEG from the camera file's own
embedded preview and metadata into `DR_JOBS_PROBE_DIR`; it opens as
`open_document` opens it. The Lens Profile popup opens on "Auto — NIKKOR Z
24-70mm f/4 S" with the status naming the Nikon Z 6, the lens and "Lensfun
v0.3.4"; Apply is one "Lens Correction" step recorded `profile: "auto"` that
keeps the centre within 1 code and moves a 16 × 16 corner patch, with the same
bytes as `apply_filter lens_correction profile: "auto"`; the lens picked by
name records its id with Auto's pixels; None adds no step. On a picture with
no EXIF the popup reads "Auto — no match" with None selected ("No lens
profile."), Auto's status starts "No Lensfun profile:", and its Apply adds no
step.

"float paint bucket", "float dodge", "float sponge", "float magic wand",
"float quick selection" and "float color range sheet" (`ui_float_tools.swift`,
4dbba7db) run the canvas's own entry points on 160 × 120 bands 0.25 |
1.0 | 2.0 | 8.0 (the R1 display copy reads the last three as white). A
tolerance-0 Paint Bucket click (`onFillClick`) on the 2.0 band fills the three
white-reading bands with (4, 0.5, 0.25) exactly, recorded `rgba32` with
`fill_mode: color_match`. A hard Dodge stroke's gain at 2.0 and 8.0 is its gain
at white within 1e-5 (R4) and it changes the 0.25 band, as one job; on a mask
seeded to 32896 (`fill target: mask #808080`, F46 (b)) the stroke raises the
coverage under it, leaves every sample 25 px from its centre line at 32896 and
no layer pixel, recorded `dodge_burn` with `target: mask` (R4m). A Saturate
Sponge stroke over (4, 0.5, 0.25) moves each channel away from its Rec. 709
luma by one multiple, red past 4. A tolerance-0 Magic Wand click
(`onWandClick`), a Quick Selection drag (`beginSelectionStroke` …
`endSelectionStroke`) and Select ▸ Color Range…'s preview click and Apply each
select the white-reading bands and not the 0.25 band. Each is one step, one
recorded step and one undo, with no alert.

"select and mask float" and "magnetic lasso float"
(`ui_select_mask_float.swift`, 8d1f952b), on a 0.1 background with an
80 × 60 square above white: Select and Mask opens with Decontaminate colors and
its Amount disabled; Edge Radius 4 and Smart radius with each output is one
step recorded `refine_selection` with that output, `edge_radius` 4 and
`smart_radius`: the selection and the layer mask cover the square's inside and
not the background, New Layer keeps [8, 4, 2, 1] above a clear outside, and New
Layer with Layer Mask keeps [8, 4, 2] under a revealing mask. Four Magnetic
Lasso clicks (`magneticLassoMouseDown`) with hovers (`moveMagneticLasso`) along
the square's edges, closed by a double-click, are one "Magnetic Lasso" step
recorded `select_freehand` selecting at least 95% of the square and nothing
farther than the Width from it.

"magnetic lasso input" (`magnetic_lasso_input.swift`; the phase-6 ADR's
"Magnetic Lasso input") hands mouse, key and flags events to the canvas of an
8-bit picture with a black rectangle, at 100 %, and runs every row before it
fails, naming each failed row. A ⌥-press and ⌥-drag ticks 6 px above the top
side join the path as given, the last an anchor, a hover traces on from it, and
one ⌫ removes the segment; ⌥ pressed mid-drag fixes the wire traced so far; the
drag of a ⌥ (Subtract) starting press traces; ⌫ after a freehand segment too
long to re-trace (Width 256, 2400 px) removes it and rests the wire on the
anchor; `.` `.` `,` step the stored Contrast 10 → 11 → 12 → 11 and 100 stays,
while with the Brush `,` leaves it; Caps Lock under a still pointer shows a ring
2 × Width across and asks the canvas to redraw its square (NSView's
`setNeedsDisplayInRect:` swapped for a forwarding recorder while the flags event
runs), `]` grows it and Caps Lock off draws it away; a tablet-subtype drag tick
(a CGEvent copy, as `native-paint-probe` makes them) at pressure 0.9 keeps the
wire on the trail, while pressure 0, a mouse tick or Pen pressure off snap it to
the side; and an outline with a freehand segment closed by Return is one
"Magnetic Lasso" step recorded `select_freehand`, undone in one. The case saves
and restores the tool's stored options.

"presence float" and "develop filter float" (`ui_presence_float.swift`,
3cf8a8aa, 8d1f952b), on P = (4, 0.5, 0.25) with Q = P / 4 at one pixel, a
block H = (8, 1, 0.5) and an in-range ramp: Presence's three sliders are
enabled and Dehaze 40 keeps P's red at exactly 4 (rule D) while changing the
ramp. The Develop Filter's Highlights, Shadows, Vibrance and Saturation rows
and sliders are enabled; Highlights −50 with Shadows +50 keeps H exactly (rule
H holds a pixel whose luma on the display-encoded copy is at least 1; P's is
about 0.95, so P is not held) and changes the ramp; Saturation +40, and
Vibrance +40 from a fresh base, keep out(P) = 4·out(Q) within 1e-4 (rule V).
Each Apply is one step recorded `apply_filter` with its values, one undo; the
Develop Filter's step is named "Develop Filter", as at 8 bits (the 16- and
32-bit commit takes the sheet's action name).

"develop range rows", "develop generated masks" and "develop output space"
(`ui_develop.swift`) open camera files `raw_fixtures.py` builds into
`DR_JOBS_PROBE_RAW_DIR` (`verify.py` runs it as a child process and prints its
log; a missing file fails only the case that needs it, naming the file):
`develop.dng` and `proxy.dng` (`phase3_fixtures.synthetic_dng`), `flat.dng` and `portrait.dng`
(`verify_v1_raw_subject`). In Redevelop RAW a New Range local's Low, High and
Low falloff reach the last operation and the local, the overlay changes with
them, Colour with no colour asks for one click with Sample Colour and the click
resolves an L a b readout into the local, and Cancel publishes nothing. On the
portrait New Subject and New People make generated locals with coverage,
Recompute is enabled only for a generated one, and Apply is one undo step; on
the flat picture each button leaves no local and names its sentence on the
status line, with no alert. In the import dialog the output popup lists the
four spaces, Adobe RGB (1998) and ProPhoto RGB land previews carrying their
profiles, the depth note follows `RawOutputSpace.depthNote(eightBit:)` at both
depth rows, and Open returns ProPhoto RGB.

Eight more cases on `develop.dng` (`ui_develop_card.swift`, with the helpers of
`ui_develop.swift`): "develop card fit" (over a 1280 x 720 editor window the
redevelop card stands at most 720 pt with a preview of at least 480; over
800 x 600 it keeps its width, a 400 pt preview and a toolbar that fits the
panel and 520 pt; with no window the import card fits the screen; it fails,
saying why, on a screen 740 pt tall or less), "develop temperature scale" (the
import card's and the Local Masks node's Temperature sliders sit at the mired
fraction (500 − 10⁶/K)/480, the track's middle develops 10⁶/260 K, and 2000,
5000 and 50000 K set and sent unmoved come back exactly), "batch raw
temperature scale" (Batch's RAW Temperature row at its seeded 5500 K, on a
saved empty action it removes), "develop control order" (Exposure above Camera
EV and in view at open), "develop preview keeps frame" (on both cards a slide
keeps the last frame up, dimmed, with Apply off, until the next lands
undimmed; a not-ready status with nothing developing clears it), "develop
local labels" (the switch reads Global | Local Masks, no shown row label is
clipped, no text names canonical coordinates, explicit optics, exact endpoints
or native pixels), "develop local tool after gradient" (Mask tool is Replace
Radial or Replace Linear after a drag and Brush Add after New Empty; a click
after a radial is refused on the status line with the frame, Apply and the
canvas kept) and "develop overlay toggle" (Mask overlay sits in the preview
toolbar, shown on Local Masks only, and removes and restores the overlay).

Six more on `develop.dng` (`ui_develop_brush.swift` and `ui_develop_view.swift`,
with the helpers of `ui_develop.swift`; each sends its pointer events straight
to the view and posts nothing): "develop brush footprint" (New Empty's Radius px
and the canvas brush start at a fiftieth of the source's long side, the Hardness
note follows the Hardness row, and a pointer move over the picture draws a ring
of the brush's radius at the preview's scale, seen in a `cacheDisplay` render,
gone when the pointer leaves and absent on Before), "develop new local stays
selected" (right after a radial drag the list and the name field show "Local 1"
with Apply off, and the evaluated local is the same selection), "develop split
divider" (Split's divider starts in the middle with a 10 pt grab zone, drags on
the same frame with nothing developing, stops at the edge; at 100% a drag away
from it pans and a drag from it moves it; over a brush the divider's zone
reaches the canvas), "develop detail canvas" (on the import card the canvas
fills its pane at Fit and at 100% is the region it shows, centred, while the
region follows the pane), "develop view keeps frame" (100%, a pan and Clipping
keep the frame dimmed under the view-update status with Apply off on both
cards, and the overlay with the same local and Mask overlay; Mask overlay off,
the Global tab and No local selected clear it at once) and "develop comparison
keeps frame" (the decoder comparison's 100% keeps its frame dimmed until the
detail frame lands).

Two on `proxy.dng` (`ui_develop_proxy.swift`: the same synthetic DNG at 2048 x
1536, so its Fit divisor is 2; the controller's `motionOverride` stands in for a
held mouse and each step waits on a shown frame): "develop proxy presence"
(Clarity and Grain moving land pick-size proxy frames, undimmed, Apply off, with
the preview-sample strings and no exact develop; each release develops exactly
once; Texture, Exposure and a move at 100% stay exact; Apply publishes what
`RawLocalWork.prepare` makes) and "develop proxy local" (a radial's tone Exposure
moving is a proxy within a code of the release's exact frame, Feather moving is
one; Camera EV, Feather over it and Sharpness −40 stay exact; a Subject with no
memo throws `RawDevelopProxy.Unavailable` and is never a proxy).

Three on the card's working memory (`ui_develop_memory.swift`): "develop charges
each local once" (`RawLocalWork.chargeShape` over the operations the card sends:
two new locals with their updates are two, six creates the cap of four; over two
saved tone locals a tone update adds none, a Camera EV or White balance change one
per local), "develop brush at the limit" on `proxy.dng` (accounted ballast leaves
room for one more development and half an image: a stroke over a shown development
lands, which a frame holding that development's master would refuse; a second
local is refused and taken back, the card ready on the first local and its stroke
with the refusal on the status line, and the next stroke lands) and "develop
stroke limit keeps the card" (a stroke past the session's payload or dab limit is
refused on the status line while the frame, Apply and the canvas stand).

Two on File ▸ Open's Develop card (`ui_develop_import_proxy.swift`, through
`RawDevelopWindowController.runImport` and its `RawDevelopPreviewSession`, with
private copies of the proxy helpers): "develop import proxy" on `proxy.dng` (an
Edge exposure drag lands a pick-size proxy within a code of the release's exact
frame; Clarity, Grain and Clarity after Exposure moving land proxies, undimmed,
Open off, with the preview-sample strings and no exact develop; each release
develops exactly once; Texture, Exposure and a move at 100% stay exact; Open
returns the card's settings, and its last after side equals their direct
`RetainedRawDecoder.develop`) and "develop checkbox text" on `develop.dng` (the
lens checkbox reads "Enable profile corrections", "Visualize HDR" keeps its
acronym, and every titled checkbox in the card is sentence style, by a private
copy of `sheet_text_case.swift`'s rule).

Three cases on File ▸ Automate ▸ Batch… (`batch_card.swift`), each on a saved
empty action, with `.last-batch` (the window's last run, in `DR_ACTIONS_DIR`)
seeded as raw JSON and removed before and after: "batch card fit" (with no
memory and no presets the window stands at most 720 pt, the Metadata policy
row is hidden, every shown control lies within x 22–458 of the 480 pt card,
"Format:" ends where "Action:" does and the Format pop-up and Quality slider
start where the Action pop-up does, Deliver with fits its pop-up, and Deliver
with, Name as and On error carry tooltips; it prints the height), "batch
remembers settings" (a seeded run reopens with its folders, JPEG 70, embed off,
strip on, "{name}-copy" and Flat copy; TIFF, Run and Done record it and write
`tile1-copy.tiff`; a remembered preset is chosen with its policy row shown
inside 720 pt; with the preset and the input folder deleted it reopens at Flat
copy and "None chosen") and "batch hides job panels" (with the worker queue
held, a `run_batch` over one PNG whose first announcing turn runs the probe's
own wait: no batch file's wait shows its panel, an Esc during "Exporting Copy"
cancels nothing, the probe's own wait shows its panel, and the report has 1
written, 0 failed).
"outside call during a step" plays a two-blur action without a batch and calls the
agent from a timer inside each step's worker wait: `new_layer` on another document is
refused every time, `resource_usage` and `batch_status` answer, both steps land, and
`new_layer` runs once the action has ended. A running batch's own answers and refusals
are `scripts/verify_batch_run.py`.

Four cases on the modal cards (`modal_cards.swift`), each collecting every
failed check, every card closed with its own Cancel: "modal card titles" (a
`ModalCardWindowController` over a card with a heading hides its window's title
text and keeps the title; one over a heading-less card or a plain view shows it;
Settings, built and not run, and New Document, Color Settings and 32-bit Exposure,
each run, show their name once, as one 15 pt bold heading), "new document card"
(the hint is one sentence, the Depth and Color Mode pop-ups carry the other two as
tooltips, no Save/Delete Preset button sits in the card, the Preset pop-up ends
with a separator, Save Preset… and Delete Preset, Delete disabled on No Preset, the
message row is hidden until a refused Create shows it and grows the card from its
top edge, and a seeded preset chosen and deleted through the pop-up's menu leaves
the library with the pop-up on No Preset), "settings card tabs" (built, not run:
on each tab the card is its fitting height, at most 700 pt, with its top edge
kept, MCP shorter than Shortcuts; the MCP pane has no heading and writes
"doctored‑mcp" with U+2011; a pane over a long helper path of spaced and
hyphenated components lays out in more than two lines, each after the first
starting just after a "/") and "convert dialogs fit" (in the app's fonts:
`DS.sans`, `DS.mono` and `DS.display` resolve to Source Sans 3, IBM Plex Mono and
Darker Grotesque, and the fonts folder is an absolute path holding `SourceSans3.ttf`;
Convert to Profile's column-0 labels fit the 106 pt column; the CMYK Mode sheet, New
Document in CMYK and Convert to Profile's Gray and CMYK Profile sheets, on fixtures
converted with `convert_mode` and with Image ▸ Mode's CMYK commit, show the working
profile as "<name> (working)" whole, with it as the pop-up's tooltip; each Profile
sheet's pop-up is the grid's second column wide, 274 pt, and its tooltip follows a
chosen profile, another one first and then the longest title). "view exposure
card" (`view_exposure_card.swift`) checks `ModalCardPlacement.firstOrigin` on
synthetic rects (right of the anchor, left of it, inside its content's top-right
corner), then, with `ModalCardPlacement.defaults` a private suite and the float
fixture's window on the main screen, that the card opens right of the window with
the tops level, a Done without moving it stores nothing, it follows the window to
a new frame, and once moved it reopens at the same top-left; the hint says "this
window", the slider spans ±8 stops, a typed 12 reads "+12.00" with the knob at 8,
and MCP `set_view` takes 20.

"develop lens line" (`ui_develop_lens.swift`, 58f5cc9c, b7114688) runs last,
on `camera/camera.NEF` from `DR_JOBS_PROBE_FIXTURES` (no decoder lens profile,
a Lensfun match), with its own copies of the Develop helpers. In Redevelop RAW
the line under Enable profile corrections reads "corrected by the Lensfun
profile <lens> (Lensfun database v0.3.4)" with the checkbox enabled and on;
unticking it changes the preview and ticking it changes it back. A radial over
the centre (radius 12% of the frame) with Exposure +1 and Apply is one recorded
`edit_raw_development` step whose top and bottom 8% strips keep the
development's 16-bit samples within 1 code while the centre is brighter, one
undo.

"default shortcuts" (`shortcut_defaults.swift`) walks
`AppDelegate().buildMainMenu()` whole — the app menu, the system selectors and
the hidden twins included, with `NSApp.windowsMenu` and `helpMenu` put back —
and requires every chorded item to equal the probe's complete identity → chord
table (the audit in `designs/v1-shortcuts-fade.md`), no chord held by two items,
and `EditorTool.defaultKeyCharacter` to equal its expected letter map (Paint Bucket on
G). It then runs the withhold rule through `ShortcutMenu.apply` alone, writing no
file: an override putting ⌃⌘M on Rotate 90° Clockwise leaves Window ▸ Minimize
with no chord, and empty bindings give it back. Last, a set decoded through
`ShortcutBindings.decode` with overrides under the earlier identities
`showCameraRawFilter:` and `photomerge:` (`LegacyNames`) puts each chord on
Develop Filter… and Merge Panorama…, and a set binding both
`showCameraRawFilter:` and `showDevelopFilter:` keeps the current identity's
chord.

"tool keys" (`tool_keys.swift`, #20) remaps the bare tool keys through
`ToolKeys` on the runner's private `DR_SHORTCUTS_DIR`: every tool starts on its
default; Brush on K makes `EditorTool(keyCharacter: "k")` the Brush and leaves B
to the Pencil alone, while E and A still cycle their peers; an open rail's Brush
tooltip reads "Brush (K)" after the remap and "Brush (B)" after Reset and Reset
All, through the library's change notification alone; a removed key reads
"" and selects nothing; Q, X, `,` and "kk" are refused by sentence; a fresh read
of the library gives the same keys beside a menu override saved first, and the
menu's Reset All keeps them; a set without `tool_keys` re-encodes to the same
bytes, an unknown tool's key is kept, a malformed map refuses. `ToolKeys.shared`
and the library are put back on every exit.

"shortcut sets" (`shortcut_sets.swift`, #20) drives `ShortcutSets` on the
runner's private `DR_SHORTCUTS_DIR` over a menu from `AppDelegate().buildMainMenu()`.
First, with no default file on disk, New Set "Mine", switching to the default
set and back, and deleting the active Mine all succeed and leave no default
file. Then the default set lists first and is active, its json carries the name
"Shortcuts" and re-encodes to its file's bytes; a new set takes ⌥⇧⌘K on Rulers
and K on the Brush while the default file's bytes stay; switching to the default
set and back swaps Rulers, the Brush key and an open rail's Brush tooltip; a new
menu through `installStored` and a fresh `ToolKeys` read Mine (the relaunch);
Reset All keeps Mine's name and file; Duplicate, Rename and a case-only rename
land, and a rename onto Mine, renaming or deleting the default set and a set
named "shortcuts" are refused by sentence; deleting the active set, or its file
with `delete(file:)`, falls back to the default set; sixteen files list, a
seventeenth set is refused with the library's sentence, the active set renames
at sixteen (the count stays 16) and a rename onto an existing name there changes
neither file. Red under the cap at 4, a Reset All that drops the name, the
pointer written before `ToolKeys.load`, the default set read through
`ShortcutLibrary.named`, and a rename at the bound that saves first. Every file
but the default set's, the pointer, the default set and `ToolKeys.shared` are
put back on every exit.

"kys import" (`kys_import.swift`, #20) runs `KysImport` over a hand-written
`.kys` text (`modified="1"`): a static id under a foreign name, a dynamic name,
an unknown id and name, a removed binding, ⌘Q, two shortcuts on Zoom In, ⌘,, a
chord taken twice, a bare letter, an unreadable key, F9, Rulers at ⌥⌘J (Show
Clipping's default), a Group/Ungroup swap, a tool under a foreign name, a
removed tool key, Q, Burn, a type-2 tool and a `<taskspace>`. The overrides, tool
keys, applied and not-mapped names (file order) and refusal sentences are exact;
after `apply`, Show Clipping keeps ⌥⌘J and the swap holds. `importKys` writes a
new active set named from the file, then " 2", changing no other set's bytes; a
file of which nothing maps, not XML, a wrong root, version 3 and over 1 MiB are
refused by sentence; and every table value is a customizable command or a real
tool, none twice. Red under statics mapped by name, letters left in capitals,
removals ignored, the fixed chords unchecked and the default-holder pass
omitted.

"shortcut reset column" (`shortcut_reset_column.swift`) builds the Settings card
as "settings card tabs" does, without running it, gives the Shortcuts table's
scroll view a legacy and then an overlay scroller, and requires the table to fit
its clip view, the Reset column and every visible Reset button (the top rows,
then the tool rows at the end) inside the visible rect and each button at least
its fitting width, the scroll view 420 × 290 and the card within 700 pt; across
the two styles the Shortcut and Reset widths hold, the Command column's change
equals the clip's, and Command is at least 150 pt beside the legacy scroller.
It prints the measured effective style, intercell spacing, column widths,
overhead and clip width of each style. Red under the default last-column-only
autoresizing style, which shrank Reset to 10 pt beside a legacy scroller and
22 pt beside an overlay one.

"action parameter rows" (`action_parameter_rows.swift`, #20) reads Parameters…
sheet rows through `ActionParametersEditorSheetController.edits(for:)`, the
rule Save runs: a row left as the sheet filled it asks for nothing, a string
default of " a" included; a string default keeps its spaces while an integer
typed " 5 " is 5; a changed or cleared default, a retype with a rename, a
removed row and a named add row each ask for exactly their edits, and "5.5" as
an integer is refused by sentence.

"action undeclared keys" (`action_undeclared_keys.swift`) checks an Action step
key its tool does not declare in the Actions window. A fresh Edit JSON sheet
(`ActionJSONSheetController`) per subcase, presented over a fixture's editor
window, opens on a baseline whose step 1 is `add_layer_mask {layer: 0, kind:
"hide_all", mode: "reveal_all"}` and has its text replaced and Apply clicked:
the baseline unchanged is applied; a new step 2 `brush_stroke {colr}` is
refused showing `step 2: brush_stroke has no argument "colr"`; step 1 with
`kind: "reveal_all"` is refused showing `step 1: add_layer_mask has no argument
"mode"`; new `migrate_raw_decoder {migration}` and `add_layer_mask {index}`
steps are applied; and a Repair, opened on the baseline plus a step 2 `no_such_tool`
that `Action.decode` refuses and edited to the baseline, is applied. Import…
(`ActionsViewController.importActionBundle(at:)`) of a bundle holding that
step 1 shows `Imported “Stray Keys Probe” — step 1: add_layer_mask has no
argument "mode" (kept as written; a run ignores it)` and the library copy keeps
`mode`; a clean bundle shows exactly `Imported “Clean Keys Probe”`. Both
imported actions are deleted. Red without the check: the two refusals and the
import notice were absent; the other subcases pass either way.

"duplicate action" (`action_duplicate.swift`) imports a bundle holding a
parameterised step and a `$asset` step, runs the window's Duplicate Action and
reads the copy's file back from disk: it declares the parameter, keeps the
recorded canvas, holds the asset file and plays after the original is deleted.
A copy over a taken name replaces that action's files; one over its own name
keeps them. Red before the fix: the copy's file did not decode.

"lock steps" (`action_lock_steps.swift`) records each Layer ▸ Lock command over
one layer and over two whose locks differ, at 8 and 16 bits and in CMYK, and
plays the step on those layers and on two holding other locks: each keeps every
lock the command did not name. Red before the fix, over one layer as over two.

"adjustment layer items" (`adjustment_masks.swift`) validates every item of Layer ▸ New
Adjustment Layer and of the Layers panel's adjustment menu in every kind of document: each is
enabled exactly when `add_adjustment_layer` takes its operation, and an enabled item with no
dialog adds the layer.

"raster masks reach a grown canvas", "group masks reach a grown canvas" and "adjustment masks
reach a grown canvas" (`mask_growth.swift`) make a mask, grow the canvas and fill it, in every
kind of document. A Reveal All mask
from the menu or `add_layer_mask` hides nothing in the new area, and an edit there gives the
picture of the same edit on a mask made after the canvas grew: a stroke and Fill, and on a raster
layer a canvas stroke, the Paint Bucket and Gradient too. Red before the fix: Reveal All hid the new area, and no edit reached it.

"canvas steps" (`action_canvas_steps.swift`) records Crop, Perspective Crop,
Straighten Layer with Crop, Trim and Reveal All as the app commits them, each
with a selection after it, at 8 and 16 bits; the selection made relative and
played on the picture as it was lands where it was recorded, and only Trim and
Reveal All record the canvas they left. In the Actions window, Geometry on a
step after a Trim without `canvas_after` refuses and names the Trim.

"fade sheet" (`ui_fade.swift`, v1) runs Image ▸ Adjustments ▸ Invert at 8 and 16
bits; Edit ▸ Fade… then validates titled "Fade Invert…"; at 16 bits a sheet
cancelled with its Opacity field still editing, still held, keeps no preview
reservation and leaves the Invert step; its sheet at 30 %
previews with the document untouched, 50 typed into the focused Opacity field
without Return is what Apply fades at, and Apply is one "Fade Invert" step in
place of "Invert" (the history keeps its entry count) recorded as `fade`
{opacity 0.5, mode Normal}, the closed sheet, still held, keeps no preview
reservation, at 8 bits mid-grey within one code; one undo restores
the original, and a selection change after a second Invert disables the item. At
32 bits (`floatFixture`) the sheet's Mode popup lists exactly
`NativeLayerBlending.floatModes`, Screen omitted.

"curves sheet" (`ui_curves.swift`) requires Curves… to carry ⌘M, then at 8
and 16 bits lifts the midtone on the sheet's own curve and presses Apply: one
"Curves" step recording `apply_filter` with filter "curves", undone by one undo.

"curves pencil" (`ui_curves_pencil.swift`) draws on the Curves dialog's plot with its
Pencil, presses Smooth and Apply (destructive at 8, 16 and 32 bits on RGB and at 8 and 16 bits on
a CMYK document's ink, and an adjustment layer's create and edit arms), checking each map against
the file's own stroke and Smooth and points → map against the core's byte table.

"cmyk type tool" (`ui_cmyk_artwork.swift`, the CMYK artwork batch) admits the Type and shape tools
and the New Fill Layer items on a CMYK document, picks K 100 as the foreground ink, types "Ink" in
a canvas session and requires the committed text layer's stored ink to be exactly `[0, 0, 0, 1, 1]`;
an unchanged reopen adds no step and an edit of the string keeps the ink. "cmyk fill layer sheet"
reopens a gradient fill layer with a K-only stop from the Layers panel, changes only the angle on
its sheet and requires one "Edit Fill Layer" step with `stop_inks` unchanged.

Not reached by these cases: the file panels themselves (`NSOpenPanel` before
Load Files into Stack and Merge to HDR, the Export window's `NSSavePanel` and
the write behind it, and New Document's Profile File… `NSOpenPanel`), which no
case may run. Every
float tool case's canvas path runs in-process, so no tool is left undriven. With the thirty-one UI
cases the two passing full runs took 548 and about 463 s (2026-10-13; an earlier 488 s run failed
"info analysis", fixed since; 378 to 417 s with the first sixteen),
well inside `verify.py`'s 1337 s bound.

"large filter jobs" (`large_filter_jobs.swift`) is an OPT-IN case in the
`measurements` list, run with the 16 GB Mac's limit:
`DR_WORKING_LIMIT_BYTES=8589934592 DR_JOBS_PROBE_CASES="large filter jobs" python3 scripts/jobs-probe/verify.py`
(it fails at a smaller limit). At 8 and at 16 bits it builds an 8192 × 5504
(45 MP) document in the core, fills it with Clouds through `apply_filter`, and
then for Dust & Scratches r2, Surface Blur r5 T15 and Radial Blur (Spin, Good,
Amount 10), each through `apply_filter` (the job the sheets' Apply, replayed
Actions and ⌃F run): first cancels the job at its progress panel's Cancel
(`PanelCanceller`) and requires an in-band `JobCancelled` with the document, its
revision, its history position, its undo state and its dirty state unchanged,
the worker slot free and no alert; then lets it complete and requires one
history step, a changed sample among a 12 × 8 grid of `sample_pixel` readings,
and one undo back to the base. Twelve PASS lines, one per row; the seconds they
print are information, not a verdict.

"develop large brush" (`ui_develop_memory.swift`) is an OPT-IN case in the same
list: the Develop Local video's steps (a radial, a linear, two dragged tone sliders
on each, a Brush Add stroke, Mask overlay off) on a camera RAW over 40 MP at the 16
GB Mac's limit, about a minute after the build:
`DR_WORKING_LIMIT_BYTES=8589934592 DR_JOBS_PROBE_LARGE_RAW=<file> DR_JOBS_PROBE_CASES="develop large brush" python3 scripts/jobs-probe/verify.py`
(it fails at another limit or with no file).

"slider preview latency" (`slider_preview_latency.swift`) is an OPT-IN
measurement: it sits in `main.swift`'s separate `measurements` list, so a run
with `DR_JOBS_PROBE_CASES` unset never runs it, and only naming it does
(`DR_JOBS_PROBE_CASES="slider preview latency"`; the unknown-name check covers
both lists). It drives the real Surface Blur (r5 T15 → r10) and Gaussian Blur
(σ2 → σ12) sheets through their own slider actions and Esc Cancel button, one
fresh document per sheet inside its own autorelease pool, on a 6000 × 4000
layer at 8 and 16 bits. The Reduce Noise (r1 → r2; four changes 1.25, 1.5,
1.75, 2) and Dust & Scratches (r2 → r3; four changes 2.25, 2.5, 2.75, 3)
sheets run on the two 6000 × 4000 rows as well, from one list of sheets.
After each document closes it pumps
(at most 30 s) until the retained set is back within 1 MiB of its value before
the document was made, because AppKit frees the closed window and its document
on a later run loop turn; without that wait the next row was charged for the
previous one (about 290 MB of a closed 8-bit 24 MP document when the 16-bit
rows started). A wrapped
`canvas.onPreviewImageChange` (chaining the editor's own closure) timestamps
every delivery; a delivery whose width is the canvas's is EXACT, a narrower one
a proxy. Per sheet it prints three INFO lines — the opening preview, one change
(made only after the opening exact landed), and four changes 100 ms apart —
each with the first-visible ms (and its width) and the exact ms; the burst's
final exact is the last full-size delivery once none has arrived for
max(5 s, 1.5 × the single change's exact), and must come after the last change.
A 16-bit refusal ends a stage once a proxy has had 3 s to land and is reported
as `exact refused: <the sheet's status line>`. On the 16-bit rows it then
measures Apply twice, each on a fresh sheet of the same kind on the same
document with its Apply button (key equivalent Return) pressed at the opening
value (σ2; r5 T15; Reduce Noise r1; Dust & Scratches r2): `immediate` (as soon as the sheet is visible), then, after
`undoManager.removeAllActions()` and a pump (at most 30 s) until the retained
set is within 1 MiB of its value before the first Apply, `3 s` (3 s after the
sheet is visible, so the sheet's own preview work is running). Each waits up to
600 s for the document's precision handle to change, an alert to be recorded,
or the worker to be idle at least 3 s after the press, and prints
`apply (<delay>): committed in N ms` or `apply (<delay>) refused: <the recorded
[AutomationAlerts] line, or the status line>`; a refused Apply dismisses its
sheet if it is still presented and joins the missing list. A retained set that
does not settle is reported as an INFO line, not a failure: in this probe every
dismissed sheet stays in the editor's `presentedViewControllers` (the probe
process runs with the prohibited activation policy, and an explicit dismiss
raises), so the first Apply's sheet keeps its capture of the pre-Apply source
and the second Apply is measured with that source (192 MB at 24 MP) still
retained. It asserts only that every exact preview and every Apply lands (the
whole list is named in one FAIL line at the end). The 24 MP 16-bit Surface
Blur and Gaussian σ2 previews and both Applies land, the σ12 stages too, and
the 24 MP Reduce Noise and Dust & Scratches rows at both depths, so the run
prints no FAIL. The 8-bit Apply of the sheets with a job panel title (Surface
Blur, Reduce Noise, Dust & Scratches and Gaussian Blur;
`MeasuredSheet.title`, which no measured sheet leaves nil now) runs as a job,
watched by an `ApplyWatch` (a 10 ms timer in
`.common` and `.modalPanel`). Each titled 8-bit sheet first runs a cancel stage:
a fresh sheet's Apply with the watch clicking the job panel's Cancel at the
first occupied tick whose bar reads above 0, FAILing unless the click happened
and the document handle and revision, the undo stack, the dirty flag, the
alert count, the worker slot (free, no scratch) and the preview registry are
unchanged; it prints `apply (cancel): cancel→return N ms`. Its immediate Apply
then FAILs unless the job occupied the worker with the preview registry at its
pre-sheet value, no gap above 250 ms between two occupied ticks (the job gap)
and a progress bar above 0, and prints `apply (immediate): committed in N ms,
job gap G ms, Apply gap A ms (before the job B ms, after the job C ms),
progress max P`. Apply gap is the largest stall among the press, the ticks and
the action's return. B is the main thread's unticked stretch from the press to
the first tick inside the job's modal wait, and C the one from the last tick
to the action's return. B is about 270 ms at every filter and is the sheet's
own dismissal: `dismiss(self)` runs AppKit's closing animation synchronously
(`-[NSSheetMoveHelper closeSheet]`, sampled), as every sheet's Cancel does. C
is the publication: the job also writes the result and prepares
its first projection on the worker, so C fell from about 240 ms to about
12 ms, while the Apply gap, which was B before and after, did not move. B and
C are printed and deliberately not bounded: the probe asserts no duration for
either stretch. The 8-bit 6000 × 4000 and 16-bit 6000 × 4000 Surface Blur rows end
with the busy-slot stage, after `removeAllActions()` and the retained-set
settle: (i) a `WorkerHolder` released 0.5 s after Apply is pressed must be
waited for (committed, the holder taken, no alert, ≥ 400 ms), printing
`apply (slot held 0.5 s): committed in N ms`; (ii) a holder kept past
`BackgroundWork.anonymousWaitLimit` must keep the sheet open (its window still
visible: a dismissed sheet stays in `presentedViewControllers` here) with
`BackgroundWork.busyMessage` on `tone.preview.status`, the document, history,
alerts and first slider unchanged, and a second Apply after
`holder.releaseNow()` must commit and dismiss it, printing `apply (slot held
past limit): kept open after N ms; re-Apply committed in M ms`. The 16-bit row
adds case (i) on the Levels sheet (Black 0.1), which commits through
`PrecisionAdjustmentSession.commit(op:)`. Latency
bounds are judged in `designs/phase-9f-selected-tone-status.md`, so the same
file measures the code before and after a change. A run takes about 15 minutes
(454 s measured with the Surface Blur and Gaussian Blur sheets alone, 670 s
once Reduce Noise and Dust & Scratches joined them, 891 s with the 8-bit job
stages), which is why `verify.py`'s run bound is
1337 s (1.5 × 891 s).

"sky replacement sheet" (`ui_sky_replacement.swift`) opens Edit ▸ Sky
Replacement… on the phase-6 `sky.jpg` at 8 and 16 bits with the sky model and the
sky library from the fixture store (`$DR_JOBS_PROBE_FIXTURES/models`, filled by
`scripts/fill_model_fixtures.py --release-dir ~/devel/doctored-fixtures/models-release`;
SKIP when either is not ready there). It asserts the ≤1024 px preview document, that
the preview's sky is no larger than f = min(1, 4·max(proxyW/sw, proxyH/sh)) allows,
that the canvas previews the thumbnail's picture, that every library sky is titled by
its name at indentation 1, that Lighting Adjustment and a second library sky re-render
with the document untouched, that Decontaminate edge is on by default, and that OK is
one "Sky Replacement" step adding one active layer with the canvas preview cleared, one
recorded `sky_replacement` step naming the sky with `decontaminate` true and a note
naming the model, and one undo; at 8 bits it keeps Output To's default New Layers (the
active Sky Replacement Group, five new entries, "Foreground Edge" first), at 16 bits it
picks Duplicate Layer in the popup.

"sky replacement sheet synthetic" (`ui_sky_replacement.swift`) needs no model: it
writes a 600×300 gradient PNG, adds it as a user sky (`SkyLibrary.addUserSky`, in the
runner's isolated `DR_SKIES_DIR`) and builds the sheet directly over a 320×240
document at 8 and 16 bits with a coverage of its own (the top 120 rows sky). It
collects every check, so one run names each that fails: the content's fitting height
at most 668 pt (a 720 pt window), each slider's readout left-aligned one column gap
from it on one shared edge in an unambiguous grid, the user sky titled by its name at
indentation 1 under the level-0 "Your Skies" header, the canvas preview the
thumbnail's 320×240 picture and replaced by a slider and by Output To, the drag
stopping at the canvas top and at the placement rule's travel (0.25 at Scale 100, 1 at
200, back to 0.25), and the document untouched. The 8-bit pass ends with Cancel and
the 16-bit pass first picks Remove User Sky, which leaves no sky row: both previews
clear and OK disables; each ends with the canvas preview cleared and no alert.
"model selection entries" lists the catalogue's ten entries in order, each Not downloaded
with its licence link, tier and training-data note.

"settings card height" (`model_store.swift`) builds the Settings card over the real
catalogue in a scratch store, without running it modally, and prints its frame and each
tab's content height: at most 700 pt tall and within the main screen's visible frame, still
at most 700 pt with the Models tab selected, the model rows scrolling inside `models-list` (its
document taller than its viewport) and every model's Download button still in the pane.
"models pane ready size" (`model_store.swift`) lays out a ready Core ML model (package, compiled
`.mlmodelc` and `verified.json`) and a `.partial` download by hand in a scratch store: the ready
row's size line is the bytes the case wrote followed by " on disk", the partial row's stays
"<partial> of <download>".

"raw float alpha rule" (`raw_float_alpha.swift`) calls `RetainedRawDecoder.normalizeOpaqueAlpha`
on one-pixel buffers: alphas within half a 16-bit code of 1 become exactly 1 with RGB unchanged,
and code 65534, 0.9999, 0.5, 0, 1.5, NaN and infinity refuse.

"indexed background key" (`indexed_background_key.swift`) converts an 8 × 4 PNG of four
colour columns to an Exact Indexed Color document with no transparent index and runs
`PrecisionGeometryWork.compute` on `.move`, `.transform` and `.crop` past the canvas with a red
background swatch: every uncovered pixel holds the entry nearest the swatch (the case's own
least-squares oracle), and the twin with no swatch holds white's nearest, which differs; no event
and no window.

"status mode segment" (`status_mode.swift`) converts a 64 × 48 fixture through the MCP
tools into RGB at 8, 16 and 32 bits, Grayscale at 8, 16 and 32, Duotone, Lab and CMYK at 8
and 16, Indexed and Bitmap, confirms each landed through the descriptor, and requires the
status bar's `status-mode` segment to start with the row's literal mode and sample format
("Lab · 16-bit · ", "Bitmap · 1-bit · ") followed by a profile name, and Image ▸ Mode's
checked Bits/Channel item to be the row's literal depth (none on float RGB, Indexed and
Bitmap). Every row is checked before the case fails.

"mode refusals cmyk", "mode refusals duotone", "mode refusals bitmap" and "channels footer"
(`mode_refusals.swift`) open `status_mode.swift`'s rows and ask the MCP gate
(`DocumentPrecision.refusal`) for every registered tool under a few argument variants, every
expected sentence or fragment a literal in the file. On CMYK 8 each refusal is under 400
characters and never carries the capability list, a tool the mode does not offer still says it "is
unavailable in a CMYK document", the narrowed refusals end in "get_precision lists what a CMYK
document supports.", the color-table and tone-map tools name Indexed Color at 8 Bits/Channel and
32 Bits/Channel (an Indexed and an RGB 32 document answer them), the eight window tools are
admitted and Window ▸ Workspaces, New View and Match Zoom validate as on RGB 8. On Duotone 8 no
refusal says "Grayscale document" or "Grayscale layer" and eight name Duotone. On Bitmap every
conversion remedy names a mode whose own row's gate admits the same call, with seven pinned. The
footer case reads the Channels panel's `channelCountLabel` by `Mirror`: hidden with no extra
channel, "1 alpha channel", "2 alpha channels", "3 extra channels" with a spot channel among them,
"1 extra channel" for a spot channel alone, and hidden on CMYK. No event and no window on screen.

"selection history names" (`agent_history_names.swift`) reads each step's History name
(`undoActionName`, from an emptied undo stack) on 96 × 72 fixtures at 8 and 16 bits:
`select_rect` "Selection"; `modify_selection` invert "Invert Selection", feather "Feather
Selection", and grow, shrink, smooth and border "Modify Selection", each from a fresh rectangle;
`load_selection` from layer 0's transparency "Load Selection"; at 8 bits `calculations` with
`result: "selection"` "Calculations Selection"; at 16 bits Select ▸ Modify ▸ Expand…'s and
Feather…'s native sheets (radius 4 typed into `nativeSelection.radius`, Apply) "Modify Selection"
and "Feather Selection". Every expected name is a literal in the file.

"adjustment history names" (`agent_history_names.swift`) requires `add_adjustment_layer` levels,
`edit_adjustment_layer` on it and `apply_filter` levels on layer 0 to record "New Levels Layer",
"Edit Levels Layer" and "Levels" at 8 and 16 bits alike, and at 16 bits Layer ▸ New Adjustment Layer
▸ Invert to record "New Invert Layer" and a `PrecisionAdjustmentSession`'s Levels commit "Edit
Levels Layer" in edit mode, "New Levels Layer" in create mode and "Levels" destructively.

"duotone handler wording" (`duotone_wording.swift`) opens the Duotone 8 and Grayscale 8 rows of
`status_mode.swift` and runs calls the gate admits into their handlers and the core:
`convert_precision` mode rgba8, `apply_image` `source_plane` red and `set_layer_style` with a Blend
If range on the red channel, then Edit ▸ Paste Layer Style of that style (its presented error read
from `AutomationAlerts.recorded`). On Duotone each error names Duotone and not "Grayscale
document"; on Grayscale each names "Grayscale document". The copied style is restored.

"agent result numbers" (`result_numbers.swift`) requires `add_adjustment_layer` bcs with contrast
0.15 to echo `"contrast":0.15` and `crop` at 3.875° `"angle":3.88`; `jsonResult` of a fixed object
(Bools, integers up to `Int64.max` and `UInt64.max`, 2.0, −3.0, 1e-7, 1e20, an `NSDecimalNumber`
0.15, `NSNull`, a nil Optional, nested arrays and objects, a string with a quote, a backslash, a
newline, U+0001, `/` and é) to parse back equal to JSONSerialization's own round trip, its Bools
`CFBoolean` and its keys in sorted order, writing `2`, `0.15` and `"/"`; a `Float` 0.15 to write
`{"float":0.15}`; and `AgentJSON.string` to throw for NaN, +∞ and −∞.

"status tool key" (`status_mode.swift`) selects Dodge / Burn and then the Brush on a 64 × 48
fixture and requires the status bar's `status-tool` segment to read the literal "Dodge / Burn
(O)" and "Brush (B)", the name with its key in parentheses, so O never reads as a zero; it
first requires Dodge / Burn's key to be the default O. No event and no window on screen.

"float spot view" and "hdr spot view" (`ui_float_spot.swift`, #1) add a spot channel (black,
Solidity 100, the left half) to a uniform float window with its Channels panel loaded. The first,
on 0.25, reads the canvas's overprint base: the ink half 0, the other half the sRGB code of 0.25
within 1, then of 0.5 at +1 stop and of Reinhard's (white 4) 0.5 under that candidate map, the
exposure reporting displayed and `viewState.viewImage` being the base. The second, on 4.0 at
headroom 4, sees HDR Preview displayed without the channel, standing down with it (an RGBA8 layer,
the base 255 beside the ink), engaging again when the spot row's eye is off and standing down when
it is on, and engaging after one undo of the add.

"shape stacked preview" and "shape edit chrome" (`shape_stack_preview.swift`) check a shape in
flight in its place in the stack (ArtworkStackPreview.swift) and its re-edit box. The first, at 8 and
16 bits, at 32-bit float and in CMYK 8, adds two rect shapes (the upper Multiply) with the
Background active, drags a Rectangle by canvas mouse events until the drag's preview is stacked,
and requires the canvas's picture then to equal the committed document's preview byte for byte
(both drawn into one RGBA8 sRGB context), the new layer at index 1; at opacity 0.5 that layer
reopens with no picture of its own and the overlay stacked, and its R handle, pressed where it is
drawn and dragged 30 px with ⌃, adds 30 to the width and lands a stacked picture equal to the
commit's. At 8 and 16 bits and in CMYK 8 (the flat, display-code and ink proof sources), with
Proof Colors on (Generic CMYK) and, at 8 bits only (`set_color_samplers` is no CMYK tool), one
sampler placed inside the drag's box and Show Color Samplers on: a drag's stacked picture must
equal `canvas.proofImage` once the commit's own proof lands (a picture other than the one held
before the release); the new layer reopened shows no picture, stacked; its R-handle re-box lands a
stacked picture, and at 8 bits, with a blank view controller presented as a sheet,
`colorSamplerPreviewChanged` must leave every marker's `after` nil; the re-box's picture must
equal its commit's proof, and the samplers are cleared. At 32 bits, at +1.5 stops (reset after), a
drag's stacked picture must equal the commit's exposed `proofImage`; then at 0 stops with Proof
Colors on, `canvasDisplayView` must be `.plain` and a drag's stacked picture the committed
composite. The second, at 100 %, reopens 14 px stroked rects (radius 40) inside, centred and
outside, one rotated 30°, a 120 × 80 one sheared [1, 3, 0, 1] and a mitered triangle path shape,
and requires the box line (3 pt) and the eight handle squares (8 pt and their 1-pt edge),
rasterized antialiased, to touch none of the layer's painted pixels, each drawn handle to press to
itself, and R dragged 20 px along the box's own x to add exactly 20 to the width; a 14 px line's
box and handles are its own, TL and BR on its endpoints. Both restore the shape options they set.
No window on screen.

"text stacked preview" (`text_stack_preview.swift`) checks a reopened text layer previewed in its
slot of the stack (EditorViewController+TextStack.swift), at 8 and 16 bits, at 32-bit float (the
fixture resized to 160 × 120 so the editor fits) and in CMYK 8, each row collecting its failure.
Point text "Wo" (size 40) at opacity 0.5, Multiply, masked from a selection on its right part and
stroked 2 px outside sits under an opaque rect over its lower half. "Ink" is the session's own glyph
ink: its layout manager's `drawGlyphs` into an RGBA8 bitmap, the pixels with alpha above 0; "the
layer-hidden picture" is the probe's own render of the document with the layer hidden. Reopened
(a), the canvas shows no picture and ink 0; a typed "s" (b) shows the layer-hidden picture with ink
at once and, within 30 s, a landed render with ink 0 that a posted settled note for the same
document (b2) puts back. That render differs from the layer-hidden picture (c) only inside the
editor's glyph bounds outset 4 px and (d) nowhere inside the rect inset 2 px; a typed "t" (e) does
as "s" did, and the commit (f) equals its picture, the layer "Wost" at 0.5 and Multiply. At 8 bits
only: (g) under Proof Colors a reopen shows no picture and ink 0, a typed "x" lands a render with
ink 0 that equals the commit's proof once it lands, and the commit is undone; (h) an overhanging
point layer, whose editor the clamp moved, keeps the layer-hidden picture and ink with no
reservation; (i) the probe's own opacity edit under the session draws the ink at once and lands
again, equal to the commit; (j) `fillBackgroundRectArray` with an opaque colour fills at alpha 102
or less while the glyphs are hidden and 255 when not; (k) two `updateLiveEdit` opacity ticks draw
the ink over no picture with no reservation, and `endLiveEdit` lands a render equal to the commit
at 0.65; (l) marked text keeps the ink and the layer-hidden picture with no reservation for 2 s and
lands once unmarked; (m) the layer inside a hidden group keeps the ink with no reservation for
2 s. It restores the text options and shared colours. No window on screen.

"text stacked preview new session" (`text_stack_new_session.swift`) checks a new text session
previewed in its slot above the active layer (EditorViewController+TextStack.swift), in the same
four rows, each collecting its failure. On the Text tool at size 40 in opaque red, with an opaque
rect over the canvas below y 40 and the Background active ("ink" as above; "the document's
picture" is the probe's own render of the current document): (a) a click at (16.4, 8.6) opens a
session at (16, 9) with a stack `.insert(above: 0)`, no picture and ink 0; (b) a typed "Wo" shows
ink over no picture at once and, within 30 s, a landed render with ink 0 that differs from the
document's picture (c) only inside the editor's glyph bounds outset 4 px and (d) nowhere inside
the rect inset 2 px; (e) the commit is the new layer 1 under the rect, "Wo" at (16, 9), with no
stack, equal to the landed picture. (f) A box drag at (16.4, 8.6), 120.5 px wide, opens at
(16, 9), and "Wo Wo" does as (b)–(e) did, committing a 120.5 px box. Each commit is undone. At
8 bits only: (g) `commitTextLayer` called with the open session's payload and origin adds one
layer and leaves no stack; (h) a landed session whose rect is then activated lands, after a typed
"r", a render above the rect equal to the commit at 2; (i) under Proof Colors a new session shows
no picture and ink 0, and its typed render equals the commit's proof once it lands; (j) two
`updateLiveEdit` rect-opacity ticks draw ink over no picture with no reservation, and
`endLiveEdit` lands a render equal to the commit; (k) marked text keeps ink over no picture with no
reservation for 2 s and lands once unmarked; (l) a new raster layer grouped alone, the group at
0.5 and Multiply, the child active: a new session lands a render equal to the commit inside the
group, and with the group hidden keeps ink with no reservation for 2 s; (m) a cancel leaves no
stack and no picture. It restores the text options and shared colours. No window on screen.

"text box width at a fractional zoom" (`text_box_width.swift`) checks that a box text session keeps
its declared width (`TextSessionHostView.boxWidth`) at 8 bits and at 32-bit float (the fixture
resized to 160 × 120), each row collecting its failure. At a magnification of 43/30, where 120.5
image px times the zoom and the backing scale is not whole (else the row fails as proving
nothing), the Text tool's box press at (16.4, 8.6), 120.5 wide, typed "Wo Wo": (a) after 2 s of
run loop the session payload's box is `.width(120.5)` and the text container is 120.5 wide, the
text view's frame width named in the message; (b) the commit's new layer stores a 120.5 box;
(c) with the file marked clean and no undo, the layer reopened (`openTextSession`) keeps (a)'s box
after 2 s, and committed unchanged leaves the same document handle, nothing to undo and a clean
file. Red without the fix: (a) read 120.698 at 8 bits and 121.0465 at 32 bits, the frame AppKit
widened to whole device pixels. It restores the text options and shared colours. No window on
screen.

"fill layer preview" (`fill_layer_preview.swift`) checks the fill-layer dialog's canvas preview
(FillLayerPreview.swift) at 8 and 16 bits, at 32-bit float and in CMYK 8, each row collecting its
failure. Layer ▸ New Fill Layer ▸ Gradient… must land a `canvas.previewImage` unlike the
document's own picture while the document handle and the History entries are unchanged; Style →
Radial (popup and action) must land a different one, and Apply must leave one "New Gradient Fill
Layer" step whose composite is the last picture (both drawn into one RGBA8 sRGB context, the shape
case's method). The new layer reopened must show no picture while unchanged, Reverse must land one
and Cancel clear it with the document and History as they were; reopened again, Scale 50 (field
and action) and Apply must leave one "Edit Fill Layer" step equal to the last picture. At 8 bits,
as the new dialog opens and before its first picture, the Gradient Fill hint must be one to 3.5
default line heights of its font, Align with layer's tooltip must state the re-render rule, and the
dialog's fitting height, printed, at most 668 pt; the three failures are collected together.

"fill layer preview masks" (`fill_layer_preview.swift`), at 8 and 16 bits with a 70 × 50
rectangle selected, opens a new Gradient (Align with layer turned on, its picture landing again),
a new Solid Color and, at 8 bits, a new Pattern; each picture must equal Apply's composite, with
one History entry added and the new layer masked.

"fill preview" (`fill_preview.swift`) checks Edit ▸ Fill…'s canvas preview (FillPreview.swift)
opened on Contents 50% Gray (the saved Fill options are restored after): on an 8-bit layer under
an ellipse, an 8-bit trimmed layer with nothing selected, an 8-bit layer mask, an 8-bit alpha
channel saved from a rectangle and shown alone, a 16-bit layer and mask, a 32-bit float layer and
a CMYK 8 layer, a picture must land with the document and History unchanged, Contents → Black
(popup and action) must land a different one, and Apply must leave one "Fill" step equal to the
last picture (the channel's own `channelImage` for the channel). On the 8-bit layer Cancel first
must clear the picture and leave the document and History as they were, and no picture may land
in the second after it (the dismissal ends the Opacity field's editing, which asks once more).
Each row collects its failure.

"quick mask fill preview" (`quick_mask_fill_preview.swift`) checks Edit ▸ Fill…'s rubylith preview
in Quick Mask (QuickMaskFillPreview.swift), on a 160 × 120 8-bit fixture (byte coverage) and a
16-bit `precisionFixture` (native coverage), each with an ellipse selected before Quick Mask goes on
and Fill… opened on 50% Gray, Normal, 50 % (the saved Fill options are restored after). At 8 bits
first, the canvas seam: with the window drawn up to date (`displayIfNeeded` twice) its
`viewsNeedDisplay` must be false, and once a coverage of all 128 is assigned true
(`NSView.needsDisplay` does not read back off screen); then Cancel after a landing must clear
`quickMaskPreviewCoverage` with the selection history and History untouched, and a Cancel sent
right after Contents → White must leave no coverage once `SelectionWorkBudget.scratchBytes` is back
to its figure before the sheet opened and 0.2 s more have run. On both rows a landed coverage must
equal the probe's own `QuickMaskFill` result on the opened coverage (`applying`, or
`applyingNative` through the canvas's byte adapter), with the selection history and History
unchanged and a `cacheDisplay` bitmap of the canvas unlike the one taken before the sheet opened;
Contents → Black must land Black's result, and Apply must leave one "Fill" step, one recorded
`fill_selection` with `target: "quick_mask"`, no preview coverage, and a Quick Mask whose
`maskBytes()` is the last preview. Each row collects its failure.

"selection stroke twin" (`fill_preview.swift`) guards the 8-bit selection-paint commit that Fill…
and Stroke… share (SelectionPaintWork.swift) against the untouched MCP twin: over a rectangle on a
160 × 120 fixture, `applyStroke` (6 px, centre, blue) at Normal 100 % and at Multiply 60 % must each
move the History cursor one "Stroke" step and, undone, give back the same handle;
`stroke_selection` with the same arguments must report `changed` and land the same layer rect and
pixels. On a layer mask (black, inside, 4 px) Stroke…'s mask coverage must equal
`stroke_selection`'s with `target: "mask"`, and no alert may be recorded.

"shape reopen entries", "shape bar labels", "path menu entries" and "quick mask key hint"
(`shape_path_entries.swift`) check every door back into a shape layer (`LayerSourceEditor`) and the
menu entries beside it. The file reaches the reopen rule only through its doors and names each new
selector by string, so it compiles on the code before them with only `LayerCellView`'s
`thumbnailWell` and `kindBadge` added. The first, at RGB 8, RGB 16 and Grayscale 8 (160 × 120 at
100 %), adds shape A, a text layer, a solid fill, a plain layer and shape B, then: a clickCount-2
press on each thumbnail opens A's or B's session, a text session and the fill's sheet, and nothing
on the plain layer, the shape thumbnails badged □ and the fill ■ with "double-click" in their
tooltips; the row menu (`clickedRow` swapped as `history-probe/recovery_window.swift` does, then
`menuNeedsUpdate`) holds Edit Shape on the two shape rows only, and with A and B selected and B
primary, or A and the plain layer with the plain layer primary, a right-click on A keeps the
selection and its Edit Shape validates and opens A; the Layer menu's Edit Shape validates with B
active and not with the plain layer, opens B, and that session widened 12 px from its R handle
commits a wider payload; with Rectangle current and B active, a double-click (two presses, the
second clickCount 2) at B's box centre opens B with the layer count unchanged, one at (20, 100)
opens nothing, and a ⌃ click-drag inside B adds one layer. Then, in every colour-mode row
(`colourModeRows`), Edit Shape validates exactly where `add_shape_layer` succeeds. The second
requires the Rectangle bar's micro labels CORNERS, DASH and ALIGN, `shape.dash` reading Solid at
the default options with `ShapeStrokeDash.none`'s raw value still "none", and the Fill and Stroke
swatches' tooltip still "Color". The third requires Make Selection from Path… directly after Make
Work Path… in the built Select menu and Hide Path in View; in every colour-mode row, with
`select_rect` + `selection_to_path`'s work path current and the Paths tab shown, both validate and
a row is selected, Hide Path leaves no current path, no selected row and no Pen target, and then
neither validates. The fourth requires the built Quick Mask Mode item titled as before with no key
equivalent, badge Q and the hint sentence (a literal in the file) as its tooltip, the selection
bar's `select.quickmask` control carrying it as tooltip and accessibility help, and
`ToolKeys.validated("q")` to throw. The cases restore the shape and text options they change and
close every document. No window on screen.

"text ink rect" (`text_ink_rect.swift`, designs/text-ink-rect.md) checks that a straight text
layer's raster covers its glyphs' ink, each section reporting its own failure. (a) Zapfino's
"Zapfino" at 48 pt leaves the raster's outermost ring clear for left, center and right, baseline
shift ±20, leading 30, two lines, tracking 5 and a 30° map. (a-cmyk) The same layer in a CMYK 8
document is marked, its stored ink CMYK, and its ring (read through the layer's full-size CMYK
thumbnail) is clear. (b) Hand-written payloads at versions 1 to 6 decode and re-encode byte for
byte, a version 7 round-trips, and eight malformed `ink_outset` forms are refused. (c) A version
7's rect is its unmarked rect grown by its four numbers, and Helvetica Neue "Hello" is never
marked. (d) The Zapfino layer cut back to what a build before the marker saved keeps its anchor
and is not stale; `edit_text_layer` marks it equal to the direct render, 30° and back about its
anchor marks it in place, and Replace Missing Fonts back to Zapfino keeps a leading-30 twin's
anchor. (d-marked) The marked leading-30 twin, its family made missing and replaced by Helvetica
Neue, keeps its raster's y-centre within 1 px. (d-lock) Under a transparency lock a colour-only
edit keeps that layer unmarked with its rect, a resize is refused, and once unlocked a colour edit
marks it; a marked layer keeps its rect and outset under the lock. (e) Reopening the marked layer
in the text session and committing unchanged adds no undo step.

"warp text" (`warp_text.swift`, designs/warp-text.md) drives Layer ▸ Warp Text… through the
editor's own action and the sheet's own controls, each section reporting its own failure. (a)
`showWarpText:` validates on a text layer in every `colourModeRows()` row but Indexed and Bitmap,
and not once the layer is on a path. (b) RGB 8: a slider commit sets `canvas.previewImage`; Cancel
clears it, keeps `document.doc` and adds no step; OK records one `edit_text_layer` whose `warp` is
the chosen four keys as one "Warp Text" step that one undo reverts and whose replay gives the same
layer; an unchanged OK records nothing; None records `warp: null`; a text-session commit keeps the
warp. (c) The codec: hand-written payloads at versions 1 to 7 decode and re-encode byte for byte,
an 8 (and an 8 with `ink_outset`) round-trips, ten malformed 8s are refused (a 7 or a 3 carrying
`warp` among them), and a version 6 whose subpath has one anchor is refused while two decode.

"text size range", "text caret at click", "text one outline", "text click and drag", "option field
widths" and "options bar color picker" (`text_tool_bar.swift`) send synthesized mouse events
straight to the canvas and call the swatch picker directly, each sub-check reporting its own
failure. An 800 px layer reopens at Size 800 shown "800 px" and keeps 800 through a Tracking edit;
a size-2 layer keeps its size, and a family not installed here stays in the session (its commit
refused, as for any missing font); closing a layer unchanged leaves the tool on the bar's style;
Leading reads px; (g) a 1200 px layer shows "1000 px", focusing Size and leaving it keeps 1200,
and typing 1000 into the field editor commits 1000 (Tracking 150 and 100 the same), while a field
with no `retyped` never writes the value it shows, typed or picked from its quick menu. A click on
the left of the "n" of "Into the mist" puts the caret at 1, upright, turned 30° at 1.5× and in a
clamped 120 px box. An open session hides the layer's bounds guide.
A click makes point text, a 3-point slip or a drag under one em stays a click, a drag makes a box
of its width at the press's whole-pixel placement, a double-click on empty canvas keeps its
session, reopened point text never wraps and a legacy layer reopens at `legacyBoxWidth`. Numeric
option fields show their widest value with its unit (INFO: each tool's hidden option ids at
1280 pt). At 8 and 16 bits the options bar's swatch opens the Color Picker sheet, keeps a swatch's
alpha (0 commits opaque) and hands System Colors… to the swatch's panel.

"options bar accessibility", "options bar keyboard", "popup titles fit", "selection bar commands"
and "options bar at 1280" (`option_access.swift`) build standalone controls over local values,
read the live bars, and stand a recorder in for `PopUpMenu.show`, so no menu pops; a sub-check
prints its own INFO line when it passes. Every control kind has its role (pop-up, checkbox, a
one-cell segment as a checkbox, a segmented group as radio buttons with one child per cell,
colour well, button, static text, image), the label the bar sets, its value ("#FF0000, 50%
opacity" for a half-clear red swatch) and its press; a disabled one stays an element that reads
disabled and refuses a press; the live Crop and Gradient bars label each control with its
overflow label. With Keyboard navigation on, Tab from Crop's W field visits every showing enabled
control once in bar order, then More, and comes back; with it off, only the fields. Space,
Return, Enter, Down, Left, Right and Esc press, step or hand the keyboard to the window on each
kind; a click on a checkbox gives the keyboard back to the canvas, so the editor's menu commands
validate and the next tool key selects its tool, and a click on Font during a text session leaves
it with the session. A long pop-up title is cut with "…" before the chevron, Crop's Fill shows
"Background (Default)" whole, and no showing pop-up on any tool's bar at 1280 pt overruns. The
selection bar reads Save Selection…, labels its amounts MODIFY, and its Expand, Border and Smooth
buttons are disabled with no selection; a typed amount only stores, and Expand applies the next
typed amount once, in one undo step, and the keyboard goes back to the canvas though the press
rebuilt the bar. At a 1280 pt window each tool hides no more than it did at
the batch's base, and each `.apply` button hides exactly with its field.

"tool rail group menu" and "tool glyphs" (`tool_rail_glyphs.swift`) send synthesized mouse events
straight to the rail with the same recorder in place. A right-click and a Control-click on the
selection slot show its group's menu at once, a held press shows it within 10 s, a press 12 pt in
from the slot's corner shows it at once, and a press and release, a hold on Move and a held press
on the triangle add none of their own. Every tool's symbol resolves, none is shared, no two rail
slots show one shape mirrored or filled, and the Gradient bar's Linear segment is the tool's
glyph.

"preview renderer throttle" (`preview_drags.swift`) sends a bare `PreviewRenderer` 30 requests
16 ms apart, each render sleeping 30 ms, and requires a delivery before the last request, the
deliveries in request order and the last request's full render last; the same stream with
interims shows an interim before the last request and still ends on the last full render, a
lone request runs no interim, `cancel()` lets nothing deliver or run that was waiting, and
`dropPending()` lets only the render in flight deliver.
"adjustment preview drag" opens, each on a fresh 8-bit 2400 × 1800 document, New Adjustment
Layer ▸ Hue/Saturation, Image ▸ Adjustments ▸ Hue/Saturation, Levels, a New Levels layer, Curves
(the middle point), a New Curves layer and a New Threshold layer, and requires one full-width
opening preview (a destructive row first waits for its `reducedCapture`'s source), a narrower
preview before a drag's last value and no nil one (values 16 ms apart until a narrower one lands,
then three more, or 400), and a full-width preview at rest equal byte for byte to what Apply
publishes.
"staged preview drag" (`precision_preview_drags.swift`) drives a bare `StagedPreview` with
requests 16 ms apart (`supersede()`, then `request(proxy:makeExact:)`, a 30 ms exact, and in
the second stream a 30 ms proxy) and requires a picture through `onProxy` before the last request,
the deliveries in increasing request order and the last request's exact through `onRender` last;
an exact blocked until its own `cancelCompute` runs is cancelled once one newer request rests and
the newer exact is delivered last; once a request's `makeExact` refuses, an older proxy still in
flight is not delivered; and a newer plain request's proxy is delivered only after the exact in
flight was cancelled.
"precision adjustment drag" drags the Hue of a 16-bit New Hue/Saturation layer (1200 × 1000),
32-bit Levels' Black (`floatFixture`) and a 16-bit layer mask's Levels Output white (the scalar
session) and requires a preview before the drag's last value and no nil one, the 32-bit After plot
changed before the last value, and once the session is idle the canvas preview equal byte for byte
to the document's display after Apply.
"view exposure drag" sets 40 exposures from −4 to +2 stops 16 ms apart on the float fixture and
requires an earlier exposure landed before the last change, the landed stops increasing, +2 not
displayed right after the last change and, once displayed, equal to a direct render of +2; a
request followed at once by 0 stops leaves the slot empty; with +1 displayed, a +1.5 render still
in flight when +1 is asked for again leaves +1 shown after every landing.
"preview kept through apply" (`preview_through_apply.swift`) presses Apply with a preview up on
Levels, Curves, a new Posterize layer, a 16-bit new Hue/Saturation layer, 16-bit Gaussian Blur,
Apply Image, Calculations, Convert to Profile, Evaluation and Layer Style, and requires no nil
preview while the document still holds its pre-Apply handle, a publication and no preview left
up; an unchanged Levels layer edit clears the preview and publishes nothing, and a 16-bit mask
Levels changed and cancelled at once delivers no preview after Cancel.
"adjustment layer row at dismiss" applies a new Channel Mixer, Levels, Curves and Posterize layer
at 8 bits and a new Hue/Saturation layer at 16 bits (160 × 120) and requires the sheet's window to
be the editor window's attached sheet at the publication's non-live image notification, the
Layers panel's rows to list the new layer 1 selected at `NSWindow.didEndSheetNotification`, and
the "preview kept through apply" lines.
"sheet window titles" (`sheet_chrome.swift`) requires the window of Levels, a new Hue/Saturation
layer, Gaussian Blur, a new Solid Color fill layer and Liquify to carry the card's heading.
"sheet hugs content" requires the Solid Color fill layer sheet (under 240 pt), Feather and Levels
(at most 668 pt) to be their content's fitting height.
"liquify options layout" (`liquify_options_layout.swift`) opens Liquify on a 1200 × 1000 fixture over
a 1280 × 720 and then a 1280 × 800 pt window and requires the Tool, Size, Pressure and Density rows
at most two row spacings apart, the grid and the options column at their fitting heights with the
column's top on the preview's, no ambiguous view in the column, the sheet within `sheetRoom(in:)`,
the preview at least `previewMinimum` tall and taller in the taller window, and every `liquify.*`
identifier to resolve; each sheet is cancelled. Red with the column unpinned: the row stretched it
to the preview's height and the grid gave the slack to the Tool row (146.5 pt above Size at 720).
"layer style sheet fit" (`layer_style_fit.swift`) opens the Layer Style sheet on Bevel & Emboss
over a 1280 × 720 pt window and requires its fitting height, at most 668 pt, an unscrolled pane
and the Contour and Texture rows hidden; Contour on shows Range within 668 pt, Texture on shows
its rows with the pane scrolling, both off give back the opening height, and over a 1280 × 1000
pt window both on fit within 948 pt. "layer style sheet refit" requires a sheet opened on Bevel & Emboss
to take the height of one opened directly on Drop Shadow, then Blending Options, then its own as
the checklist switches, its centre unmoved and no history entry after Cancel, and a Stroke's and
an Outer Glow's Gradient fill to grow the sheet unscrolled and Color to give the height back.
"layer style contour fit" (`layer_style_contour_fit.swift`) opens Bevel & Emboss over a 1280 × 720
pt window under a legacy and then an overlay scroller (set on the `layer-style.pane` scroll view,
since the system's style follows its scroll-bar setting and the pointing devices attached), turns
Contour and Texture on and requires the pane to scroll, a legacy scroller to take room beside the
clip view, exactly two visible "Anti-aliased" boxes, every visible checkbox in the pane at least its
fitting width and every visible control to end inside the clip view; Drop Shadow under a legacy
scroller must show its "Anti-aliased" the same way. Every sheet is cancelled.
"styles panel first show" (`panel_layout.swift`) requires the Styles panel, with no saved frame,
to hold its button bar and both margins and to open with its right edge on the document
content's and its top on the content's top less the options bar, to keep a frame it was moved
to and save it, and `PanelPlacement.firstFrame` to stay inside the visible frame; a repeat checks
only that the frame is kept. "styles panel captions" requires a swatch to name its preset in one truncated
line under the 52 pt square, the full name as the tooltip. "style swatch scale" requires a style
reaching 89 px to be drawn within a mean 3 levels of the probe's own render at 24/89 and over 3
from its own sizes, and Hairline Frame at its own sizes. "panel minimum widths" requires
Snapshots and Layer Comps to be built at least their minimum width with every button whole.

`document_panels.swift`'s six cases show a document's panels (and Layer Comps' sheets) transparent,
blind to the mouse and not hiding, over hosts put back off screen at the end, and the placement and
Layer Comps cases remove the three saved frames ("NSWindow Frame DoctoredHistoryPanel",
"…SnapshotsPanel", "…LayerCompsPanel") before and after.
"document panels placement" requires History, Snapshots and Layer Comps to float and hide on
deactivation as built; History to open with its right edge on the document content's and its top
on the content's top less the options bar, saving no frame, and Snapshots and Layer Comps 22 and
44 pt left of and below it; `DemoDriverTargets.isPanel` to accept a document's History for its
own window and refuse it for another document's; a frame History is moved to to be saved and
reopened by the next document's History, and one saved past every screen to reopen inside a
visible frame; over a short window at the visible frame's foot the three to stay inside it with
no two tops under 21.5 pt apart over overlapping x ranges; and a probe floating panel at Styles'
anchor to step History 22 pt left and below it. "history undone rows" requires, after two renames
and an Undo, the undone row muted and the done rows not, the ✎ row's tooltip to name the History
Brush and the hint to explain ✎. "snapshots new selects" answers the name sheet through a
temporary IMP and requires Restore, Rename…, Remove and Save… disabled with no selection and
New… and Load… enabled; New… to ask New Snapshot in a sheet on the Snapshots panel with its field
first, with no modal alert, and to select Warm with the four enabled; Rename… to keep Warmer
selected; and the four disabled once the selection is cleared and after Remove of the last
snapshot. "layer comps new selects" requires Apply, Update, Options… and Delete disabled with no
selection and New…, ◀ and ▶ enabled, New… First (the New Layer Comp sheet on the shown panel,
saved through `layer-comp-apply`) to select First with the four enabled, the four disabled once
the selection is cleared, and New… Second to select Second. "memory lines binary units" requires
`MemoryText.binary` to write 0, 1, 512, 3072, 10,199, 1,048,524, 9,961,472 and 2,147,483,648
bytes as 0 KiB, 0.1 KiB, 0.5 KiB, 3 KiB, 10 KiB, 1 MiB, 9.5 MiB and 2 GiB; a fresh 64 × 48
document's History line to read "0 KiB additional / 512 MiB · 0 older states removed" with 512 MiB
chosen in its budget pop-up, and its Snapshots line after one snapshot "0 KiB additional / 512 MiB
budget", neither with "Zero", KB, MB or GB (the runner's 2 GiB working limit). "layer comps sheet"
records and aborts any app-modal window from a timer, so an app-modal dialog fails it rather than
hangs it, and requires New… to attach a sheet to the Layer Comps panel with no modal window, one
label reading New Layer Comp, one saying the list is saved in the .doctored file and none saying
"both depths"; Save Layer Comp to close it and select First; Options… to attach a sheet titled
Layer Comp Options whose Cancel (a whole `performClick`) closes it with First unchanged; no
app-modal window at all; the panel's hint to be at most two lines tall; and the status line's
tooltip to explain V P A, Stale and Locked.

`view_framing.swift`'s five cases start with the rulers off and restore the view preference.
"opening fit after frame change" sets a 2400 x 1600 window's frame after its controller's init,
inside the primary screen, and requires the opening zoom under 1 and equal to a later Fit, with
the window ordered in before its `viewDidAppear` and with the opening run before it is ordered in.
"fit clears zoom pill" fits 1600 x 1000 in an 800 x 500 well 8 pt above the pill at the below-pill
scale, 1000 x 1600 at the plain 16 pt fit, and opens 600 x 360 at 100 % clear of the pill.
"zoom ladder steps" requires the ladder to run from 2 % to 3200 % with neighbours at most 1.52x
apart, and Zoom Out, Zoom In and the Zoom tool's Option-click from 18 % to land on 16.67 %, 20 %
and 16.67 %. "rulers toggle keeps canvas" toggles View ▸ Rulers: in two windows at 50 % the canvas
point under a fixed spot stays; a centred canvas at Fit, and at 30 % with a 10 pt top margin,
moves only as far as staying inside the well needs, and back not at all; Fit then centres it; two
synced views of one document each anchor themselves. "ruler label ink" requires both strips and
the corner box to clip to their bounds, and no strip to draw ink past either end over 150
one-point scroll steps.

`field_commits.swift`'s six cases type into a field's own field editor and end an edit with the
window's `makeFirstResponder(nil)`, as Tab or a click away does. "color range end editing"
(one colour sampled first), "transform selection end editing" and "select and mask end editing"
require Tolerance 40 and a horizontal move of 10 to reach the preview and Smooth 4 to move its
slider when the edit ends, then a second value typed and left unended to do the same when Cancel,
Apply and Cancel are pressed, the renderer holding no request right after the press (Select and
Mask: no `onRender` either). "color picker hex live" requires 2e1a47 to set R/G/B 46/26/71 while
it is typed, the text left as typed with the caret at its end, 2E1A4 and abc to change nothing
until the edit ends and abc then to read AABBCC. "navigator percent return" requires Return on
50 to zoom to 50 % and give the window the keyboard, the field to follow a later Zoom In, a zoom
made while the field has focus untouched to survive the end of the edit, Escape on 75 to restore,
the end of an edit of 200 to zoom to 200 %, and at 16.67 % Return or the end of an edit on an
untouched field to change nothing. "contact sheet end editing" requires a cell width of 300 to
change the summary when the edit ends.

`step_titles.swift`'s "step titles" requires an Actions row to name a step by its command:
`apply_filter` by the filter's menu title (Sharpen, Black & White, Gaussian Blur,
Brightness/Contrast/Saturation for `adjust`, Dust & Scratches), an adjustment-layer step by its
History name (New Hue/Saturation Layer, Edit Levels Layer), and an unmapped filter, an edit with
no op and Auto Tone as before (Apply Filter: nonesuch, Edit Adjustment Layer, Auto Tone); Repeat
Last over Black & White must read `Repeat “Black & White”`. No window or document is opened.

`layer_default_names.swift`'s "layer default names" requires, on a five-leaf byte document, UI
New Group to name the first group Group 1, MCP `group_layers` with no name Group 2, and New Group
after Group 1 is renamed Group 1 again; UI New Invert Layer and the Hue/Saturation, Curves, Levels
and Posterize sheets' Apply, each twice, to name the second layer "<name> 2"; MCP
`add_adjustment_layer` beside two Hue/Saturation layers to reply Hue/Saturation 3, an explicit
name to be kept verbatim, and New Invert Layer after Invert is renamed to take Invert; MCP
`add_fill_layer` solid twice to give Color Fill and Color Fill 2 and New Fill Layer ▸ Solid Color's
Apply Color Fill 3. On a 16-bit document and a byte document converted to Grayscale, the groups
(16-bit), MCP Levels twice (the reply's `name` too) and UI New Invert Layer twice must give the base
name, then "<name> 2". Recorded on a byte document already holding Hue/Saturation, Group 1 and
Gradient Fill with a selection, the Hue/Saturation sheet's Apply, a click on another row and on the
new layer's row, New Group and an aligned New Gradient Fill Layer must record
`add_adjustment_layer` named Hue/Saturation 2, `set_active_layer` naming it, `group_layers` named
Group 2, `add_fill_layer` named Gradient Fill 2 and `edit_fill_layer` on the active layer, and
`ActionPlayer.run` of those steps on a fresh document with the same selection must fail no step
and leave Hue/Saturation 2, Group 2 and Gradient Fill 2 in it.

`layers_panel_filter.swift` reads the Layers panel's private count label by reflection and its
controls by accessibility identifier. "layers panel count" requires, on a byte document with three
grouped ellipse shape layers and a text layer MATCH DAY on top and active, the count "5 layers"
with no tooltip; the Shape kind "Filtered 3 of 5" over "editing MATCH DAY", its tooltip naming
MATCH DAY as the layer the blend mode, Opacity and the Layer menu act on; after a click on a shape
row "Filtered 3 of 5" alone; the Group kind "Filtered 0 of 5" over "1 group · editing <that
shape>"; and All Kinds "5 layers" with no tooltip. "layers panel fill kind" requires
`find_layers` kind fill to list exactly a solid and a gradient fill layer, each `"kind": "fill"`,
and kind raster neither; the kind pop-up to read All Kinds, Raster, Adjustment, Text, Shape, Fill,
Group, Embedded; its Fill to list exactly those two rows, whose meta lines read color fill and
gradient fill; and `find_layers` kind fill on a 16-bit document to list its one fill layer.
"layers panel filter row" requires, of a standalone panel as the content of a never-shown
borderless window at content widths 304 and 240 with the Shape kind on, the name field's text
rect to be at least as wide as Filter by name in its font, both pop-ups at their fitting width,
the field and pop-ups inside the panel without overlapping, every footer button at least 29.5 pt
wide, and at 304 the count's first line to fit its label, which stands at most 36 pt tall.

`layers_panel_header.swift` reads the Layers panel's private header views by reflection and its
Fill row by the identifiers `layers.fill` and `layers.fillValue`. "layers panel header rows"
requires, of a standalone panel as the content of a never-shown borderless window at 304 and 240
pt in the app's fonts, with a group active, the BLEND, OPACITY and FILL labels to lead at 12 (within 0.5 pt), the blend container and
both sliders to lead within 0.5 pt of each other, the rows to run blend, opacity, fill, filter bar
top to bottom without overlapping or leaving the panel, `layers.blendMode` to resolve, and every
title of the group's blend menu, Pass Through first, to fit the pop-up's title rect when
selected. "layers panel fill row" requires, on every `colourModeRows` document, the editor's Fill
slider enabled and reading 100% except on Indexed and Bitmap (disabled, "—"), and on RGB 8 the row
to read 40% after `set_layer_style` with `fill_opacity` 0.4. "layers panel fill scrub 8" requires,
on RGB 8 with a drop shadow, a non-ended `scrubFill(0.6)` to leave a live edit at fill 0.6 with
no undo step, the ended `scrubFill(0.4)` to leave fill 0.4 and the shadow, one step "Layer Fill
Opacity" and one recorded `set_layer_style` with `fill_opacity` 0.4 naming the layer, undo to
restore fill 1 with the shadow, a scrub on an unstyled layer to be undone to no style, a no-move
click to make no step, and a two-layer scrub to set both in one step recorded as the placeholder.
"layers panel fill scrub typed" requires, at 16 bits, a non-ended tick to leave the document, open
a `.fill` session and land a preview within 20 s, the ended tick to set fill 0.5 as one "Layer Fill
Opacity" step recorded as `set_layer_style`, release the session and the preview, and undo to
restore it; one ended tick to set the fill on RGB 32, Grayscale 8, Lab 8 and CMYK 8; the 16-bit
Opacity drag to stay one "Layer Opacity" step that leaves the fill; and no alert. Steps are
counted by `history.cursor`, which an undo moves back.

`layers_panel_scrub_cache.swift`'s "layers panel opacity scrub cache" requires, on a 160 × 120
RGB 8 document with a Classic gradient map (`add_adjustment_layer`) above the photo, three
non-ended `scrubOpacity` ticks on the map to render through `ImageDocument.liveScrub` with counts
(1, 1, 2) (the plane below and the map's targets built once, reused twice), the ended tick to
release the cache and the live edit with one "Layer Opacity" step, a one-tick `scrubOpacity`
commit from rest to open no cache (`liveScrubsOpened` unchanged) in one step, a one-tick
`scrubFill` on a drop-shadowed layer above the map to open none in one "Layer Fill Opacity" step,
and three non-ended `scrubFill` ticks on it to count (1, 0, 2); after every tick the retained
byte projection equals the bytes of a fresh `render()`.

`layers_panel_typed_scrub_cache.swift`'s "layers panel typed scrub cache" requires, on the 64 × 48
RGB 16 and RGB 32 documents (`colourModeRows`) with a Classic gradient map
(`add_adjustment_layer`) above the photo, three non-ended `scrubOpacity` ticks on the map to
render through the drag session's `RasterPrecisionScrubCache` with counts (1, 1, n) after tick n
(the plane below and the map's targets built once, then reused), each tick's fresh
`canvas.previewImage` bytes to equal the preview of a `PreparedDocumentEdit` of the document the
drag builds (no cache), the ended tick to release the session and its preview with one "Layer
Opacity" step and `PrecisionOpacityDrag.scrubCachesOpened` up by one, a one-tick `scrubOpacity`
commit to open no cache in one step, and at 16 bits three non-ended `scrubFill` ticks on a
drop-shadowed layer above the map to count (1, 0, 2); no alert is presented.

`layers_panel_locks.swift`'s "layers panel lock badge" requires `LayerBadgeView.lockGlyph` to
draw `lock` for an own Position lock and an inherited Transparency lock, `lock.fill` for an own and
an inherited Lock All, and nothing for none; a standalone position-locked, linked badge to answer
`hitTest` at its lock glyph only while `onLockClick` is set, and never at its link glyph; and, on
RGB 8 with a position-locked Top over the bottom layer, (a) Top's real cell to hit-test its lock
glyph to its `statusBadge`; (b) with the bottom layer active, `lockBadgeMenu(forLayer:)` on Top to
make Top the whole selection recording `set_active_layer`, its items to match
`AppDelegate.lockMenu()`'s titles, actions and key equivalents, Position to validate on and to
unlock only Top in one step; (c) with both selected and the bottom layer primary, the call on Top
to keep both rows selected, make Top the primary recording `set_selected_layers` with Top primary,
and Position to validate on, and a second call to change and record nothing; (d) after the call on
the (transparency-locked) bottom layer and a `reload()`, Top's old badge to have no window and
`lockBadgeAnchor(forLayer:)` to answer the bottom row's current badge, in a window. The case never
calls `showLockBadgeMenu`, whose pop-up tracks modally.

`erase_selection.swift`'s "erase selection record" requires Edit ▸ Clear (`clearSelection(nil)`)
over an agent `select_rect` (10, 10, 12 × 8), recorded on a 40 × 30 RGB 8 fixture and on a 16-bit
one (`clearPrecisionSelection`'s layer branch), to record exactly one step, tool `erase_selection`
noted `Edit ▸ Clear`, and to add one History entry; the Depth Blur step's note to be
`Filters ▸ Neural Filters ▸ Depth Blur`; and `SuperZoomRun.menu`, `JpegArtifactsRemovalRun.menu`
and `ColorizeRun.menu` to start `Filters ▸ Neural Filters ▸`.

`color_range_sheet.swift` opens Select ▸ Color Range… on owned documents, resets the dialog's
stored values first and puts them back after. "color range layout" sizes the editor window's
content layout rect to 1280 × 720 and requires two builds of the
sheet to place every visible grid control in the same frame; no visible view of the grid to have
an ambiguous layout; Combine, Softness, Upper L*, Range % and Clear Samples to end at the coverage
preview's right edge (within 0.5 pt) for every range; Clear Samples not to move when the readout
changes, and the readout to say "1 color; …", then "2 colors; …"; the hint under the title to be
one line; the two wells to be the same size and larger than 250 × 188, in a sheet no wider than
`LiquifySheetController.sheetRoom(in:)`'s room; and, for each of the 13 ranges, exactly the rows
its table names to be shown (Select, Combine and Invert always; Tolerance and Localized/Range % for
Sampled Colors; Softness for Sampled Colors, Highlights, Midtones, Shadows and Custom Lightness;
Lower/Upper L* for Custom Lightness; Fuzziness for Skin Tones), in a sheet no taller than that
room. It then asks for 1920 × 1200 (AppKit holds a window to its screen, so it takes what it gets
when that is larger than 1280 × 720 each way) and requires a fresh sheet's wells to be larger, or
at 500 × 376, and every range to fit that room again.

"color range preview" runs on an 8-bit and a 16-bit 1200 × 900 document (red left of 300 and
right of 899, green between) in a 1280 × 720 window. It requires the coverage well to be black
with a line of text before a sample, to say "Computing coverage…" right after the first, and the
coverage to land within 2 px of twice the well's width (wider than 500) covering both reds and
not the green; a Tolerance change to keep that image, with the well's spinner showing, until the
new one lands, and the spinner then to hide; and Localized color clusters at a Range of 10 % to
cover the sampled red only, at the same width. On the 8-bit run Apply's selection must
equal the core's full-size coverage of the sheet's values; on the 16-bit run, after a rename, a
Tolerance change's render must leave the well empty, its spinner hidden, saying "Coverage preview
unavailable". "color range remove sample" requires,
at 8 and 16 bits, an Option-click on the second of three sampled pixels to remove that sample and
its point, the readout then to say "2 colors" and a plain click still to add one.

`canvas_checkerboard.swift`'s "canvas checkerboard seams" draws a transparent 1000 × 700
document's canvas (its own `draw(_:)`) into a bitmap context of 2 × magnification device pixels
per image pixel, at 0.6, the fit zoom, 1.0 and 1/3, from image origins (0, 0) and (0.3, 0.7). It
requires every pixel inside the outer ring to be within 2 codes of one of the two commonest
colours, and every interior run of one colour, along rows and columns, to be 20 × magnification
device pixels long, rounded down or up.

`indexed_bitmap_sheets.swift` opens Image ▸ Mode ▸ Indexed Color… and Bitmap… on owned documents
and works their sheets' own controls. "indexed sheet palettes" requires the Palette pop-up to
list exactly the eight palettes that can be chosen, each item's represented object its wire
name, and Adaptive at 8 colours with no dither to record one `convert_mode`. "indexed sheet
preview" requires the Preview box off to clear the canvas at once, and on to draw a picture the
canvas's size of at most 8 colours with the document and its history untouched, a two-layer
document's too; Cancel, Apply and an Apply the conversion refuses (Exact on more than 256 colours)
to clear it and release its lease; and, on a 2400 × 1800 document, `stop()` called while a render
runs (the sheet's preview and its renderer are read by reflection) to return only once that
render's lease has left `SelectionWorkBudget`. On a 4000 × 3000 document, where one preview lease
fits the probe's 2 GiB limit and two do not, Colors changed while a render runs, and while one still
waits on the debounce, must each end in a preview of the new count, and Cancel with a changed
setting held behind a running render must start nothing. "indexed sheet remembers settings" requires the
sheet on a second document to reopen on the last Apply's settings, control by control, and a
cancelled sheet's Colors not to be kept. "bitmap sheet cell size" requires, on a 72 ppi Grayscale
document, the plain hint, "Halftone Screen" with no ellipsis, and Cell size to follow Output,
Frequency and their units as they change (1.4, 12, 4.7, 1.3 and 4.8 px, — for no number), its
caution showing inside the sheet exactly while Halftone Screen's cell is under 4 pixels and the
sheet back at its own height once the caution hides.

"warp sheet preflight", "warp sheet nodes and wording" and "mesh warp chrome"
(`warp_sheet_chrome.swift`) require Layer ▸ Warp…'s sheet to stay open with every value, on the node
at fault with its range, when the core refuses Apply (and `warp_layer` to refuse with the same node),
to mark moved nodes, open on the first and draw its lattice until it closes, and to be applied at once
on an Indexed document; and Puppet and Perspective Warp to keep Cancel and Commit in the bar, name
themselves in the status bar and leave the rail with no current tool until they close.

"remove running strokes" (`remove_accumulation.swift`) reads the mark `RemoveSession.draw` leaves in
a clear bitmap, in nine sections with a document each, all but the last Content-Aware. One stroke
and two held ones must stay marked below a held stroke's alpha while their job runs and be unmarked,
as one undo step, once it completes. A rename under the job makes it stale: the strokes must be held
again, before one held meanwhile, with one alert, and ✓ or the next stroke must then fill them. After
a tool change, and back, the mark must last until the job ends and nothing be held; a canvas size
change must unmark them at once; a cancel must drop them; a Model job on a store whose compiled
folder is empty must fail and give its stroke back; and no stroke may be held beside 64 running ones.
"remove kept model" copies the fixture store's MI-GAN (SKIP without it) and requires two canvas jobs
and one `remove_stroke` to load the model once in all, and deleting it in the store to drop it.

"remove given back" (`remove_given_back.swift`) warps layer 0 with `warp_layer` (`heal_jobs.swift`'s
arguments), so every Content-Aware fill into it ends `refused`, holds strokes with Remove after each
stroke off and applies them, waits for the job's compute with `BackgroundWork.queue.sync {}` (no
run-loop pump, so nothing settles it), turns the option on and commits one more stroke. With 64
held, right then the first job must have ended `refused`, no job may run and exactly the 64 must be
held, in order; with two held, one job must run on the two and the new stroke with nothing held, and
end `refused` giving all three back.

"output option labels", "clone source hint" and "source overlay opacity" (`retouch_feedback.swift`)
require the output pop-up of Remove, the Clone Stamp and the healing brushes to read OUTPUT in the
bar and Output in More, with Remove's ✓ and ✕ in the bar at 1280 pt; the status bar to read "Clone
Stamp (S) · Option-click to set the source", and the Healing Brush's twin, until an Option-click sent
to the canvas and again after a canvas resize, never under Spot Healing or in Quick Mask, with a
plain press starting no stroke; and, with the source on one flat colour and the brush on another, the
drawn brush centre to be midway between them with Overlay opacity unset and the source's colour at
100 %, within 3 levels, for both tools.

`color_sheets.swift` covers Show Clipping at 32 bits, the two colour sheets and the Bits/Channel
items. "float clipping overlay" requires View ▸ Show Clipping to be enabled and checked on a float
document and its marks to equal those the case computes from its own samples, on the document and
under a New Exposure Layer sheet at +1, and a `previewImage` with no precision source to clear them
until it ends. "proof setup opening profile" requires the sheet to open on the working CMYK at Color
Settings' intent and compensation, Proof Colors off, on a setup a preset can save, and Preserve CMYK
numbers on for a CMYK document. "proof setup preview" requires an intent change, Proof Colors and a
preloaded default preset to draw the bytes the same setup draws when applied; Cancel and a plain
dismiss to put the window's proof fields and image back, also after a proof that failed (its reason in
the note, the box and Apply left alone); a late action from the colour well to change nothing; and no
undo step or dirty flag. "convert profile color settings" requires the sheet to open on Color Settings'
values (Relative with none at 32 bits and on `develop.dng`), Apply off for the document's own profile at
every option and for the system's sRGB where the core changes nothing, at 8 and 16 bits and Indexed,
and a Display P3 Apply that is one step recorded with the values and keeps a Generative Layer's tag.
"color sheet heights" walks both sheets' controls in the app's fonts and requires one
window height of at most 720 pt and Apply in one place. Its Convert to Profile kinds include an 8-bit and
a 16-bit document with a calibrated (`document_v2`) Exposure layer under a long name; for those the walk
also takes "Synthetic 16-235 LUT", the core tests' RGB LUT profile that `verify.py` writes into the
probe's `DR_PRINTERS_DIR` (`synthetic_lut_profile`, a copy of `scripts/verify_lut_document_colours.py`'s
`lut_profile`), and requires some step's note to equal `ConvertProfileSheetController.calibratedNote`
for that layer with the bake offered, the core's refusal. "depth item titles" requires "…" on 8, 16 and 32
Bits/Channel exactly as its literal table says for every document kind, and each enabled item's action
to present a sheet exactly when its title ends in "…".

`adjustment_readouts.swift` covers the adjustment sheets' readouts, footnotes, notes and marks.
"readout number" requires `readoutNumber` to give its literal table's text for values around zero
at 0–4 places in each sign mode, no `app/Sources` file to format a signed printf readout (Merge
to HDR's EVs go through `readoutNumber` too), and each routed file outside the sheets the next
case opens to call `readoutNumber(` on its code lines at least as often as its table says. "signed readout zero" sets every visible
enabled slider that crosses zero to -1e-7 in the 13 tagged adjustment sheets and a
Brightness/Contrast layer's and requires no visible label to start with a negative zero, and
Vibrance's Saturation at -0.5 to read "-1%" and store -0.01. "adjustment footnotes fit" requires each
of those sheets' footnotes to be no wider than its button row gives it, Color Balance's to read "one
undo step". "color balance note and ends" requires a new Color Balance layer's note to name Preserve
luminosity and the pushes that cancel, whole inside the card, the sheet inside 668 pt and the same
height with the box off and on, each axis slider's two colours under its ends (within 3 pt, clear of
every other control) with its label and readout on its row, and the Tone pop-up to retune a
Highlights push. "channel mixer note" requires the RGB note to name the orange Total, white, black and
the Constant, not "warning means", in at most three lines; "cmyk channel mixer sheet" requires the
CMYK note to name full ink and no ink. "selective color marks" requires no mark on a new layer, the
edited range alone marked and none at zero, an applied layer and an MCP layer to reopen on their
first changed range (a range spelled out at zero unmarked), and a loaded payload's range marked.
"black and white footnote" requires Black & White's footnote to read "lower weight darkens · 1
undo" with Tint off and on, its note to be the short one in at most two lines, and no visible label
to say "colour".

`gradient_map_sheet.swift` covers the Gradient Map dialog's rows, midpoint hint, stop picker and
gradient library. "gradient map rows" requires one visible "Preset:" label, "Gradient:" on
`gradient-map-preset`'s row with Custom, Black → White, White → Black and Foreground → Background
first, the rows top to bottom Gradient, Method, Smoothness, Reverse, Dither, Selected stop,
Position, Opacity, Color, Selected diamond, Midpoint, the footnote "document-space colors · 1
undo", Foreground → Background to give the pair's stops, and on CMYK no Method row and Smoothness
directly under Gradient. "gradient map midpoint hint" requires the Midpoint field disabled and empty
with "select a diamond" in place of its "%" until a diamond is selected, then enabled at 50.
"gradient map stop picker" requires the stop's well and a double-click on a stop to present the
Color Picker over the dialog, a #2E1A47 pick on a Display P3 document to store P3's numbers
(within a code), the well's own action to still recolour the stop, and on CMYK the picker to open
on K 100 and store C37 M12 Y80 K5 exactly. "gradient map library" saves "Probe Map" and "Custom"
and requires the fixed items first and both after a separator, item 3 still the pair, Probe Map's
stops in P3's numbers with its positions, opacity, midpoint and Smoothness, a Smoothness edit and
a typed Midpoint each to show Custom, MCP's `{"name": "Probe Map"}` stops to store the same colours with smoothness 0.25 and
method classic (ink and no color on CMYK, within 0.005), `edit_adjustment_layer` with no op to keep
a given smoothness 0.5, `apply_filter` to take the name, and an unknown name to refuse.

`command_palette.swift` opens Tools ▸ Command Palette… over a probe main menu (an application
menu, File, Image with Adjustments, Layer with New Adjustment Layer, Layer Style and Align, Select
and View) whose every item answers one recorder; the panel is shown at the normal level,
transparent and off screen, and the main menu and the panel's level, alpha and hiding are put
back. "palette empty query" requires the empty list to start with New… and hold no
application-menu command, no row to be selected, Return to run nothing and keep the palette up,
and Down to select the first row. "palette ranking" requires "auto" and "aut" to list exactly
Auto Tone, Auto Color and Auto Contrast, "levels" exactly the two Levels… (Image's first), and
"is" Image Size… then Inverse first. "palette duplicate titles" requires the two Levels… rows to
read "Levels… — Adjustments" and "Levels… — New Adjustment Layer", the Auto rows to stay
unqualified, and `displayTitles` to name the whole menu path where two shared titles also share
their menu. "palette repeated command" requires File ▸ Open Recent holding two Clear Menu
items, as AppKit can leave it, to list one that Return runs, and two recent files of one name to
stay two rows. "palette pointer" requires the table to own a mouse-moved tracking area (checked
before any press, since a plain table's press runs its own tracking loop), synthesized moves to
select rows 2 and 1, a typed reload and a move to the same point to keep row 0, a press and release
on row 2 to run Auto Contrast, and a press on row 0 released on row 1 to run nothing.
"palette recents" requires recents to be off in an automated run, the store (a scratch
`UserDefaults` suite, removed after) to keep eight paths, the latest first, with no copy, the
seeded empty list to start Auto Color, Settings…, New… without a second Auto Color or About,
Down and Return to run Auto Color, and a run from "levels" to record its path first.

`navigator_layout.swift`'s "navigator aspect layout" opens 1200 × 800, 800 × 1200,
1000 × 1000 and 200 × 1600 documents in transparent off-screen 1280 × 720 pt windows with the
Navigator shown, and requires the thumbnail view to be the canvas's aspect at the panel's width
within 1 pt (the 200 × 1600 one shorter, its size label at least 11.5 pt above the panel's foot
and its thumbnail inside the view), the controls 10 pt under it, the window's content still
1280 × 720 after every layout, and a 1000 × 1000 `update` to square the view and
`refreshNavigator` to restore it. "navigator view box" draws a windowless 300 × 200 Navigator
over a white thumbnail with the view at (100, 50, 100, 80) and requires (20, 20) and (98, 90) to
be dimmed and grey, (150, 90) white, (101, 90) the marquee's coral, and nothing dimmed with the
whole canvas in view.

`canvas_size_sheet.swift` covers Image ▸ Canvas Size…'s anchor cells, footnote and Relative mode.
"canvas size sheet" requires nine buttons identified `canvas-size-anchor-<name>` (the `canvas_size`
tool's names), each a radio button labelled "Anchor top left" and so on with the tag row × 3 + col,
under one radio group labelled "Anchor"; centre alone selected at open and top alone after a click
on it; the footnote to read "max 100 MP" and no label "⌥⌘C". On a 160 × 120 fixture it requires
the New size line to follow typing in both modes, Relative to convert the fields ("+40" and "0",
"310" and "100", "+150" and "-20") without moving the size, "150" to read as "+150", a height of
"-120" to say "New height must be 1 to 20,000 px" whole in its column with the same tooltip, and a
relative +150 / -20 Apply anchored bottom-right to make 310 × 100 with the layer at (150, -20) and
the ruler origin still at 0, 0, undone in one step; 20000 × 5001 and, with ten channels, 20000 ×
5000 to record their refusals and change nothing. On a 20100 × 10 fixture the line is valid at
open, Relative reads "0" and "+5", "+1" names the 20,100 bound, and Apply makes 20100 × 15.

`canvas_size_color.swift`: "canvas size color" covers Canvas Size's Extension color row on a 160 ×
120 fixture. It requires the pop-up `canvas-size-color` to list Transparent, Foreground Color,
Background Color, White, Black and Other…, enabled at Transparent with the note
`canvas-size-color-note` reading "Fills the Background layer only.", the well
`canvas-size-color-well` shown only for Other…, and the sheet within the fit height. A Black,
Relative +20 / +10 Apply must make 180 × 130 with layer 0 at (0, 0) and 180 × 130, `sample_pixel`
(0, 0) black and opaque, and one recorded `canvas_size` step with `background_color` "#000000"; a
Transparent Apply must leave layer 0 160 × 120 at (10, 5) and record no colour. With one pixel of
layer 0 erased the pop-up is disabled at Transparent reading "Only an opaque Background can be
filled."; on Indexed Color (uniform palette, no transparent index) Transparent is disabled,
Background Color chosen and the note reads "The new area cannot be transparent here."

`duotone_sheet.swift`: "duotone ink columns" presents a Monotone `DuotoneSheetController` with no
preview on a 64 × 48 fixture's editor and requires the headings `duotone-header-name`, `-l`, `-a`
and `-b` to match ink 1's fields' alignment rects in x and width within 0.5 pt, below Type and above
the ink fields, and at Monotone, Duotone and Quadtone each ink's grid row to be hidden exactly when it
is past the count, the heading row never.

`image_size_sheet.swift`: "image size message fits" opens Image Size… on a 64 × 48 fixture and types
as an edit does. With the aspect lock on, a width of 30000 reads "New width must be 1 to 20,000 px",
64 "Result size: 64 × 48 px" (muted, Apply enabled), 12000 "New size must be at most 100 MP", 64
valid again; with it off a height of 25000 reads "New height must be 1 to 20,000 px". Each refusal
needs its tooltip equal to its text, `DS.warningText`, Apply disabled, `intrinsicContentSize.width`
within the laid-out frame and the line's right edge at most `sheetInset` from the card's.

`demo_driver.swift` covers the demo driver's timed wait, step messages and front-window rows, and
the text assistance styled fields turn off. Its three run cases require `DR_BACKGROUND=1` and an
inactive app, run a `DemoRun` over a 64 × 48 fixture window and post no event. "demo timed wait"
requires a timed wait's `postsNothing` and a run of `wait {seconds: 0.2}` to end done with no
`kind: activate` row. "demo step messages" requires an unknown action, a one-number canvas point
and the key name `escap` to be refused naming `steps[N]` (the last listing every key name), `escape`
to parse as `esc` (code 53) and `cmd+Enter` as `cmd+return` (code 36, Command), and a wait for a
missing view to fail as `steps[0] (wait): … did not appear within 0.3 s.`. "demo front windows"
first requires a poll over a deferred window never shown (window number 0 or less, as a closed
run window's can be) to list nothing rather than trap, then
orders a borderless window inside the run's window and one beside it, moves the first 10 pt 0.4 s
into a 1 s run, and requires two `kind: front` rows for it (own, its class, the probe's pid, the
window server's frames before and after the move, which on an unlocked screen are AppKit's) and
none for the other or the run's window; it falls back to transparent on-screen windows when the
window server lists none off screen. "field text assistance" requires a `DSField.style` field and
the first field of Image Size, Contact Sheet, Duotone and Indexed Color, loaded unpresented, to
have `isAutomaticTextCompletionEnabled` (the Touch Bar's candidate list) and, on macOS 15.2 and
later, `allowsWritingTools` off.

"display sized proxy" (`tilt_shift_sheet.swift`) sets the editor window's content to 1600 × 1000 pt
over a 4000 × 2500 layer and, at zooms 0.1 and 0.2, first requires the canvas's displayed size in
backing pixels (`canvas.bounds` in window points × the backing scale) to fit inside the clip
view's, then presents Tilt-Shift and Lens Blur and requires each sheet's `previewProxyScale` to be
that displayed size within a pixel on each side, and Gaussian Blur's to stay `ProxyScale`'s
571 × 357; on a 16-bit 4000 × 2500 document at zoom 0.1 Tilt-Shift's is the displayed size too.
Its pure checks: `ProxyDisplay(0.8, 1e12)` on 4000 × 2500 (a factor of 1.25, below √2) and
`(0.1, 1e12)` on 2000 × 2000 (at 4 MP) make no proxy, and `(2, 1,000,000)` on 4000 × 2500 makes
one of at most 1,000,000 + w + h pixels. Each sheet is closed with its Cancel button.

"proxy stage cancel" requires a `ProxyStageCancel` cancelled inside a run to cancel that run's
control and return nil, and a later run to return nil without calling its body; then presents
Tilt-Shift on an 8-bit 1200 × 1000 layer and on a 16-bit one, requires `previewProxyStage` live
while each is up and cancelled once its Cancel button has closed it.

"tilt-shift band well" presents Tilt-Shift over a 480 × 320 layer (a 180 × 120 pt well), prints
the sheet's fitting size (`INFO: tilt-shift sheet <w> × <h> pt`, the feature video's Layout
height), and requires the note reading `TiltShiftBand.heightNote(for: .layer)`. It renders the
`blur-center` well into an sRGB rep at twice its points and counts a pixel as overlay when every
channel is at least 230 (the fixture stays at or below 209). Outside a 2 pt margin and a 10 pt disc
around the cross, each of the kernel's five lines (`(x − cx)·sin θ + (y − cy)·cos θ = k·H`, k = 0,
±Focus, ±(Focus + Transition)) with at least 10 pt in the well must have overlay within 1.5 pt
along a third of it, sampled every 0.5 pt, and no overlay pixel may lie over 2 pt from all five:
at the defaults (0°, 15 %, 25 %), at Angle 30 through its slider, and at Focus 10 and Transition 20
with a mouse-down at (0.5, 0.35) handed to the well. Radial Blur's well on the same layer must have
no overlay outside the cross.

`lens_correction_sheet.swift`: Filters ▸ Lens Correction…'s rows, every control driven through its
own action or the field editor (`makeFirstResponder(field)`, then the editor's `insertText` or
`doCommand(by:)`, and `makeFirstResponder(nil)` to end an edit). "lens auto scale" sets Vertical
−50 on a 400 × 300 layer at 8 and at 16 bits, ticks `lens-correction.auto-scale` and requires the
Scale slider at 115 (⌈100 + 0.4 · 50 · 299 / 400⌉, the core test's closed form) and disabled, with
its `slider-value.Scale:` field disabled and reading "115%"; unticked, Scale is enabled at 115;
ticked again, Apply must be one "Lens Correction" step recording `apply_filter` `lens_correction`
with `auto_scale` true and no `scale`, every border pixel of the layer opaque and no alert.
"lens typed values" on an 8-bit 320 × 240 layer types "0.5" into Angle (0.5, "0.5°"), steps it
with `moveUp:` (0.6) and `moveUpAndModifySelection:` (1.6); types "−50" (U+2212), "abc" (no
change) and "500" (100, "+100") into Vertical; makes Distortion's field first responder with
nothing typed, moves its slider to 40 by its action and requires the editor to read "+40" and the
slider to keep 40 when editing ends; then types "2.5" into Angle, moves Distortion by its action
and requires Angle's editor to keep "2.5", and Apply, with that edit still open, to record angle
2.5, distortion 40 and vertical_perspective 100. Then on a fresh sheet it sets Vertical −50,
steps Scale's field with `moveUpAndModifySelection:` and five `moveUp:` to 115 (the editor
reading "115%") and ticks Auto scale, whose own 115 (⌈100 + 0.4 · 50 · 239 / 320⌉) must end the
edit and leave the disabled field reading "115%". "lens sheet groups" opens the sheet on an 8-bit
and a 16-bit 320 × 240 picture with no EXIF and requires the five headings (DISTORTION, CHROMATIC
ABERRATION, VIGNETTE, PERSPECTIVE, TRANSFORM) in order, each above its group's first label; the
ten end words under their sliders' ends; every row's label and readout within 3 pt of its
slider's centre line; `view.fittingSize.height` at most 668 pt (printed as `INFO: lens correction
sheet <depth> <w> × <h> pt`); and `DemoDriverTargets.slide(.slider(label), …)` resolving all nine
labels with Auto scale off.

"lens channel frame" (`lens_channel_frame.swift`) writes a 600 × 400 JPEG with ImageIO whose TIFF
and Exif name the core test's Z 6 and NIKKOR Z 24-70mm f/4 S at 30 mm f/4 (no fixture needed),
adds a 200 × 200 layer at (50, 50), saves a rect selection as the channel "Edge", deselects, and
makes the channel the paint target with the square active. At 8 bits and, after
`convert_precision` rgba16 with structure preserved, at 16, the Lens Profile popup must open on
"Auto — NIKKOR Z 24-70mm f/4 S", Apply must be one "Lens Correction" step recording `profile`
"auto" and `target` "channel:Edge" that changes the channel, and after undo `apply_filter` with
those arguments must give the same channel samples, with no alert: the canvas is the frame the
Auto match compares with the EXIF, not the square's.

"sheet text case" (`sheet_text_case.swift`) holds the text style `makeSheetView`'s doc comment
writes. Each of 64 rows opens one sheet on its own fixture, through the editor action where it
needs no model or switch (a selection, a work path, saved and clipping paths, a CMYK, Gray, 16-bit
or 32-bit document, an adjustment layer for the four adjustment title sites' edit mode) and by
direct construction for Assisted Edge Annotation, Depth Blur, Sky Replacement and Super Zoom. The
rows include the Layer Style sheet on Blending Options and each of the ten effects (on
`styleFitDocument`'s square, heading "Layer Style"), a new Gradient fill layer, Select and Mask and
Select ▸ Modify's four sheets (Expand, Contract, Border and Smooth Selection). It
requires the card's 15 pt bold heading to be the expected one where the row names one and to be
title case; every expected checkbox label to be among the sheet's checkboxes (hidden ones
included; a checkbox is a button whose cell's role is checkbox); and every expected label and
every visible checkbox to be sentence style (an acronym, two or more capitals in a word, a single
letter and "Proof Colors", "Gamut Warning", "Ask When Pasting", "Quick Export", "Drop Shadow",
"Content-Aware Fill", "Quick Mask" and "Object Finder" excepted). Color Settings and Merge
Panorama are read under `ModalSteps`, Auto-Align's and Auto-Blend's dialogs from their
controllers' views (no window), and Person Parts from `PersonPart.allCases`' titles. The options
bar: every checkbox descriptor of `optionClusters(for:)` over every tool and of
`puppetWarpClusters()` must have a sentence-style label and More label; `backgroundEraser.protect`,
`pen.rubberBand`, `magnetic.penPressure`, `quick.enhance`, `puppet.mesh`, `paint.sampleAllLayers`,
`paint.protectTones`, `object.finder` and `select.quickmask` must read "Protect foreground",
"Rubber band", "Pen pressure", "Enhance edge", "Show mesh", "Sample all layers", "Protect tones",
"Object Finder" and "Quick Mask" in both, and the `select.save` button's More label "Save
Selection"; an id not found fails. Every failure is collected; each sheet is cancelled and its
document closed.

"channel options typed values" (`channel_options_commit.swift`) adds a channel to a 48 × 40
fixture and opens Channel Options on it as the Channels panel does. It types "Typed" into
`channel-options-name`, then "30" into `channel-options-opacity-field` in their field editors and
presses Apply with `uiSend`, Opacity still editing; then, reopened, "40" into Opacity and "Last"
into Name, Name still editing. Each Apply must add one History entry and leave the typed name and
the opacity 0.30, then 0.40, within 1e-6 (the core stores it as a 32-bit float; the default is 0.5).

"histogram loader releases reads" (`reservation_lifetime.swift`) checks that a `HistogramLoader`
read's preview reservation leaves the registry once the read has returned, while the loader
itself is still alive. (a) A bare loader's one `requestReport`, whose closure alone owns a
4097 B reservation: once the report is delivered, `SelectionWorkBudget.contains` must turn false.
(b) The Info panel's Active Layer cursor read on `fixture()`, chosen through the source pop-up as
a click does: it must register a reservation, and with the window closed and the panel held by a
strong reference (as a closing window holds its editor), the registry must come back to the
case's entry value. Each wait pumps the main run loop with a 20 s bound that only ends a wait for
a release that never comes; the times are printed, never asserted.

`picker_wells.swift`: "picker wells" runs thirteen parts, each on its own fixture, and names every
part that fails. Each part first requires its well (by identifier) to be a `PickerColorWell`, or a
Layer Style swatch's `picker` (read by reflection) to be set, and fails without clicking otherwise,
so no part opens the shared Colors panel; then `performClick` must present a
`ColorPickerSheetController` over the well's own sheet within 5 s, and #2E1A47 typed there and OK
must reach the sheet once: Fill (alpha 0.5 kept), Stroke, Solid Color (alpha 0.5 kept), the stop
editor in Gradient Fill, the Gradient tool's stops sheet and Layer Style ▸ Gradient Overlay, Layer
Style ▸ Drop Shadow's swatch, Channel Options, Proof Setup's warning colour, Photo Filter (sRGB,
Display P3's numbers within a code, and on Generic CMYK the picker opening on the stored ink and
C37 M12 Y80 K5 stored exactly), Black & White's Tint and the Color Table (entry 0, one step). In
the Gradient tool's sheet a stop's double-click (`onEditColor`) must present the picker too, and a
Colors panel it opens instead is closed at once and fails the part. The Color Table part then
requires `DemoDriverTargets.colorWell` to find the same well and its action to recolour an entry
with no picker presented. The New Document part runs `NewDocumentSheetController.run()` under
`ModalSteps` (20 s) with a seeded 64 x 48 preset whose background is #336699: the preset leaves
`new-document-background` on item 3 titled "#336699"; Custom Colour… with its action must open no
Colors panel and present the picker as a sheet on the card with no "System Colors…" button;
#2E1A47 and OK leave item 3 selected and titled "#2e1a47", and Create answers a request whose
background is that colour, opening no document. "color table preview" edits one entry of a Uniform Indexed fixture
through the well's action and requires the canvas preview to show that entry's pixel in the new
codes and another entry's unchanged (±1), the document and History untouched, Cancel to clear it
and release its lease, and OK to publish one step and leave no preview. "color table entries"
requires the Transparent pop-up's "None" with no image and every entry's item image centred on its
codes, and `color-table-entry-index` / `-codes` to read "Entry N" and "r, g, b · #RRGGBB" at
opening, after a selection, after a pick (item 6's image following it) and with that entry
transparent ("· transparent"), unclipped inside the sheet. "picker gamut label" opens the
foreground picker beside an RGB document with the working CMYK installed and requires the ⚠ and
`picker-cmyk-gamut-label` ("Out of CMYK gamut", on the ⚠'s row, unclipped) shown exactly when the
working CMYK's separation flags #000000 (required) and #808080, in the 560 pt sheet.

All fixtures, settings, Actions, logs and the copy of the probe binary that runs
are confined to a private temporary directory (`scripts/probe_scratch.py`): a pass
removes it, a failure keeps its logs and outputs and removes the probe binary, and
`--keep` keeps everything. With `DR_PROBE_BUILD_ONLY=1` the runner stops after the
build, launching nothing.
The linked probe is built through `scripts/probe_build.py` and cached under
`build/probe-cache`, with the module cache in `build/probe-module-cache`, so a
second run on unchanged sources compiles nothing. The probe also uses a private
named pasteboard (`DR_PASTEBOARD_NAME`, which the probe refuses to run without and
releases at exit). Agent server
startup is disabled and credentials are replaced with `ANTHROPIC_API_KEY=dummy`.
Use `scripts/verify_phase4.py` for the separate built-app HTTP MCP/resource corpus.
