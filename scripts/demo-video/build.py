#!/usr/bin/env python3
"""Builds one Doctored feature video from a storyboard (designs/demo-video-driver.md).

    python3 scripts/demo-video/build.py curves            # record a take, assemble, export
    python3 scripts/demo-video/build.py curves --reuse    # assemble the last good take again
    python3 scripts/demo-video/build.py curves --plan     # voice the lines and time them; no take

A storyboard (scripts/demo-video/stories/<name>.py; how to write one: STYLE.md) is a title, an
explainer drawn as motion graphics (a "short" video may have none), the app beats (narration
plus demo-driver steps) and an outro. The build:

1. speaks every line first (`voice.py`: macOS `say`, or ElevenLabs with --voice
   elevenlabs:<voice id>), so each beat's length is known before recording;
2. records ONE take: a copy of the Release app under its own bundle identifier
   (`take.demo_copy`; `make app` first) comes to the FRONT with the photo, and a private
   Frame Job records its display while each app beat runs as one `demo_run`, the beat held
   until its narration has room. The take waits for --idle seconds without hardware input
   first, and any input during it spoils it: it is taken again, up to --attempts times.
   A story's `cloud` providers get copies of the person's key and consent for the take
   (`take.lend_cloud`), and a wait step's `cut` comes out of the recording (`wait_cuts`).
   A story's `document` opens instead of the photo, and its `setup` MCP calls run before the
   recording (DV-20);
3. assembles the cut in another private Frame Job: the title card, the explainer on its
   backdrop, the recording cropped to the window's content with the pointer, clicks and
   zooms drawn from the runs' log (`fjcursor.py`), a chip for every menu the take chose,
   narration ducking a music bed (`music.py`), captions and the outro; then exports 1080p
   H.264 normalized to -14 LUFS;
4. writes the sidecars a publisher needs: captions (.srt), chapters and a description
   (.youtube.json) and a thumbnail.

Photos and output live outside the repository, in $DR_DEMO_VIDEOS (default
~/devel/doctored-videos): photos/<story's photo> in, out/<slug>/ out.
"""

import argparse
import datetime
import importlib
import json
import math
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import fjcursor  # noqa: E402
import music  # noqa: E402
import take  # noqa: E402
import terminal  # noqa: E402
import voice  # noqa: E402
from framejob import FrameJob, ticks  # noqa: E402
from mcp_client import remove_scratch  # noqa: E402

VIDEOS = take.VIDEOS
GRAPHICS = HERE / "graphics"
OWNER_DOMAIN = "com.kgalligan.Doctored"

WARMUP = 2.0       # seconds of recording before the first beat
VOICE_LEAD = 0.35  # a beat's narration starts this long after the beat
CARD_OVERLAP = 0.5
CHIP = {"x": 96, "y": 190, "align": "left"}  # 1080-line units: over the canvas, top left
# The house narrator: ElevenLabs' premade "Matilda" (American, knowledgeable, professional),
# chosen by ear from six auditions, 2026-12-05. `--voice say` is the free fallback.
HOUSE_VOICE = "elevenlabs:XrExE9yKIg1WjnnlVkGX"
BUILDER_KEYS = ("chip", "cut", "expect")  # step keys the builder reads and the driver never sees
# A story's `format`: "long" (90-110 s: title, 2-3 explainer beats, app beats, outro) or
# "short" (30-60 s: title, at most one explainer beat, 2-4 app beats, outro;
# scripts/demo-video/STYLE.md). The least seconds of each format's title card, and the
# length each format aims at, which --plan checks its estimate against:
INTRO_FLOOR = {"long": 4.5, "short": 3.0}
FORMAT_SECONDS = {"long": (90, 110), "short": (30, 60)}


def log(*parts):
    print(time.strftime("%H:%M:%S"), *parts, flush=True)


# ---------------------------------------------------------------- planning

def photo_size(path):
    out = subprocess.run(["sips", "-g", "pixelWidth", "-g", "pixelHeight", str(path)],
                         check=True, capture_output=True, text=True).stdout
    numbers = dict(re.findall(r"(pixelWidth|pixelHeight): (\d+)", out))
    return int(numbers["pixelWidth"]), int(numbers["pixelHeight"])


def plan(story, beats, work, spec):
    """Speaks every line in the voice `spec` names and fixes the explainer's beats and each
    app beat's least length."""
    voices = str(work / "voice")
    story["_intro_wav"], spoken = voice.speak(story["intro"], voices, spec)
    # A short video's title card may be briefer: 3 s still clears the take's first beat,
    # about 1.8 s into the recording (the screen clip starts CARD_OVERLAP before the beat).
    floor = INTRO_FLOOR.get(story["format"], INTRO_FLOOR["long"])
    story["_intro_len"] = max(floor, spoken + VOICE_LEAD + 0.9)
    at = 0.0
    for beat in story["explain"]:
        beat["_wav"], beat["_vo"] = voice.speak(beat["say"], voices, spec)
        beat["_start"] = at
        beat["_len"] = max(VOICE_LEAD + beat["_vo"] + beat.get("tail", 0.8), beat.get("min", 0))
        at += beat["_len"]
    story["_explain_len"] = at
    for beat in beats:
        beat["_wav"], beat["_vo"] = voice.speak(beat["say"], voices, spec)
        beat["_floor"] = max(VOICE_LEAD + beat["_vo"] + beat.get("tail", 0.7), beat.get("min", 0))
        # The recording's length counts every wait in full; the cut's, a cut wait as its keep.
        beat["_estimate"] = max(beat["_floor"], sum(step_seconds(s) for s in beat["steps"]))
        beat["_cut_estimate"] = max(beat["_floor"],
                                    sum(step_seconds(s, cut=True) for s in beat["steps"]))
    story["_outro_wav"], spoken = voice.speak(story["outro"]["say"], voices, spec)
    story["_outro_len"] = max(4.0, spoken + VOICE_LEAD + 1.4)


def step_seconds(step, cut=False):
    """A generous guess at a step's length: its own seconds, its settle and a glide. A wait
    for work the take cannot time, such as a cloud provider's pictures, says how long it
    expects to wait (`expect`, the builder's own key), so the recording is long enough; a
    `type` step adds its text at its rate. With `cut`, a wait that carries `cut` counts only
    the seconds it keeps (`wait_cuts`), as the video will: --plan's length check counted
    Develop's eight cut waits in full and called a 105 s cut 177 s. A cut wait under the
    narration loses less, which the beat's narration floor already covers."""
    if "cue" in step:
        return 1.0
    extra = 0.0 if step["action"] in ("wait", "key", "menu") else 0.9
    typing = len(step.get("text", "")) / step.get("rate", 10) if step["action"] == "type" else 0
    if step["action"] == "terminal":  # the builder's own typing into the terminal (DV-25)
        typing = len(step.get("type", "")) / step.get("rate", 14)
    expect = step.get("expect", 0)
    if cut and "cut" in step:
        expect = min(expect, step["cut"].get("keep", 1.5))
    return step.get("seconds", 0) + expect + typing + step.get("settle", 0.3) + extra


def check_cues(story, beats):
    """Stops the build before any line is voiced when a cue is not in its line: each app beat's
    cues (those `segments` keeps, which `record_once` waits on), each found from where the last
    ended, and each explainer overlay's `mark_words`, in order from its line's start (as
    `mark_fractions` reads them), all through `voice.cue_index`, the take's own matcher. A cue
    missing from its line used to stop the take mid-recording. Every miss is listed, and one
    that a match ignoring case would find says where, since cues match case."""
    misses = []

    def miss(label, kind, word, text, after):
        line = f"{label}: {kind} {word!r} is not in its line after character {after}"
        found = text.lower().find(word.lower(), after)
        if found >= 0:
            line += (f"; {text[found:found + len(word)]!r} at character {found} differs only "
                     "in case (cues match case)")
        misses.append(line)

    for beat in beats:
        cursor = 0
        for cue, _, _ in segments(beat):
            if cue is None:
                continue
            index = voice.cue_index(beat["say"], cue, cursor)
            if index < 0:
                miss(f"beat {beat['name']!r}", "cue", cue, beat["say"], cursor)
            else:
                cursor = index + len(cue)
    for number, beat in enumerate(story.get("explain", [])):
        for overlay in beat.get("overlays", []):
            at = 0
            for word in overlay.get("mark_words") or []:
                index = voice.cue_index(beat["say"], word, at)
                if index < 0:
                    miss(f"explain[{number}]", "mark word", word, beat["say"], at)
                else:
                    at = index + len(word)
    if misses:
        raise SystemExit("cues not in their lines:\n  " + "\n  ".join(misses))


# --------------------------------------------------------------- recording

def owner_prefs():
    """The person's own Doctored preferences, to show the take changed none of them."""
    out = subprocess.run(["defaults", "export", OWNER_DOMAIN, "-"], capture_output=True)
    return plistlib.loads(out.stdout) if out.returncode == 0 and out.stdout else {}


def owner_app_pids(bundle_id=OWNER_DOMAIN):
    """The pids of the apps LaunchServices lists under exactly this bundle identifier
    (`lsappinfo find bundleid=`, which matches it whole, case included): the person's own
    Doctored, never the take's copy, which runs under an identifier of its own
    (`take.demo_copy`). Never matched by process name, which the copy shares. A Debug build
    runs under the person's identifier, so an owned Debug instance counts as theirs."""
    found = subprocess.run(["lsappinfo", "find", f"bundleid={bundle_id}"],
                           capture_output=True, text=True).stdout
    pids = set()
    # `ASN:0x0-0x13013-"Finder":`: the number alone, since a name may hold spaces.
    for asn in re.findall(r"ASN:0x[0-9a-fA-F]+-0x[0-9a-fA-F]+", found):
        info = subprocess.run(["lsappinfo", "info", "-only", "pid", asn],
                              capture_output=True, text=True).stdout
        match = re.search(r'"pid"=(\d+)', info)
        if match:
            pids.add(int(match.group(1)))
    return pids


class OwnerWatch:
    """Whether the person's own Doctored (`owner_app_pids`) was running at any poll of a take:
    at the preference snapshots, the take's copy's launch and quit, and around each idle wait.
    take.json's `owner_app_ran` then tells a preference the person changed from one the take
    did (`owner_prefs_changed`)."""

    def __init__(self):
        self.ran = False

    def poll(self):
        self.ran = self.ran or bool(owner_app_pids())
        return self.ran


def segments(beat, folders=None):
    """A beat's steps split at its cues: [(cue or None, lead, steps)]. A cue step,
    `{"cue": "words", "lead": seconds}`, is the builder's own: the steps after it start when
    the narration reaches those words (less `lead`, 0.15 s by default). A panel step's
    `folder` and `file` are changed to the absolute paths `folders` maps them to
    (`panel_folders`); with no `folders` (the plan's cue check) they stay as written."""
    out = [(None, 0.0, [])]
    for step in beat["steps"]:
        if "cue" in step:
            out.append((step["cue"], step.get("lead", 0.15), []))
        else:  # a step's `chip`, `cut` and `expect` are the builder's own too (assemble)
            sent = {k: v for k, v in step.items() if k not in BUILDER_KEYS}
            for key in ("folder", "file"):
                if sent.get("action") == "panel" and key in sent and folders is not None:
                    sent[key] = str(folders[sent[key]])
            out[-1][2].append(sent)
    if not out[0][2]:  # a beat that opens on a cue still needs a run to mark its start
        out[0] = (None, 0.0, [{"action": "wait", "seconds": 0, "settle": 0}])
    return [seg for seg in out if seg[2]]


def is_terminal_step(step):
    """A step the builder runs itself, in the story's terminal (DV-25), never sent to the
    driver: `terminal {type, rate}` or `terminal {key}`, and `wait {until: "terminal"}` (one
    Claude Code turn)."""
    return step.get("action") == "terminal" or (step.get("action") == "wait"
                                                and step.get("until") == "terminal")


def chunks(steps):
    """A segment's steps as [(terminal?, steps)]: runs of driver steps between the builder's
    own terminal steps, in order."""
    out = []
    for step in steps:
        own = is_terminal_step(step)
        if not out or out[-1][0] != own:
            out.append((own, []))
        out[-1][1].append(step)
    return out


def screen_targets(step, term):
    """A driver step with a `{"terminal": [col, row]}` target (the builder's own: a cell of
    the terminal's grid) as the driver's `{"screen": [x, y]}` (DV-25)."""
    out = dict(step)
    for key in ("target", "from", "to"):
        target = out.get(key)
        if isinstance(target, dict) and "terminal" in target:
            if term is None:
                raise RuntimeError("a {\"terminal\"} target needs the story's terminal")
            out[key] = {"screen": term.point(*target["terminal"])}
    return out


def run_terminal_step(term, step, host_now):
    """Runs one of the builder's terminal steps and answers its log rows, in the run log's
    shape: a wait is a `kind: step` row with `waited` at the host time the turn ended, as the
    driver logs a `wait {until}`, so `wait_cuts` cuts it; each wait adds a `terminal_screen`
    row with the rows the take recorded and any that hold account text."""
    began = host_now()
    rows = []
    if step["action"] == "terminal" and "type" in step:
        term.type(step["type"], rate=step.get("rate", 14))
        rows.append({"kind": "step", "action": "terminal", "t": began, "type": step["type"],
                     "ended": host_now()})
    elif step["action"] == "terminal" and "key" in step:
        term.key(step["key"])
        rows.append({"kind": "step", "action": "terminal", "t": began, "key": step["key"]})
    elif step["action"] == "wait":
        clock = time.monotonic()
        waited, idle_at = term.wait_turn(timeout=step.get("timeout", 240))
        rows.append({"kind": "step", "action": "wait", "until": "terminal",
                     "t": began + (idle_at - clock), "waited": waited})
        rows.append({"kind": "terminal_screen", "t": host_now(), "rows": term.capture(),
                     "private": term.private_rows()})
        log(f"terminal: Claude Code's turn took {waited:.1f} s")
    else:
        raise RuntimeError(f"terminal step {step}: type, key or wait {{until: \"terminal\"}}")
    time.sleep(step.get("settle", 0.3))
    return rows


def wait_for_idle(seconds, watch=None):
    """Waits until the Mac has had `seconds` without hardware input, polling `watch` (an
    `OwnerWatch`) as it starts, every 2 s while it waits and as it ends: the person may use
    their own Doctored while the take waits for them."""
    if watch is not None:
        watch.poll()
    if take.idle_seconds() < seconds:
        log(f"waiting for {seconds:.0f} s without keyboard or mouse input")
    polled = time.monotonic()
    while take.idle_seconds() < seconds:
        time.sleep(0.25)
        if watch is not None and time.monotonic() - polled >= 2:
            watch.poll()
            polled = time.monotonic()
    if watch is not None:
        watch.poll()


def setup_arguments(entry):
    """A `setup` entry's MCP arguments, with a relative `path` resolved in the photos folder."""
    args = dict(entry.get("args", {}))
    if isinstance(args.get("path"), str) and not os.path.isabs(args["path"]):
        args["path"] = str(VIDEOS / "photos" / args["path"])
    return args


EXPORTS = "$EXPORTS"  # a panel step's folder: the take's own Exports folder


def panel_entries(beats):
    """Every `folder` (a choose's: a folder in the photos folder, or EXPORTS) and `file` (an
    open's: a file in the photos folder) a panel step names, as (key, name)."""
    return sorted({(key, s[key]) for b in beats for s in b["steps"]
                   if s.get("action") == "panel" for key in ("folder", "file") if key in s})


def panel_names(beats):
    return sorted({name for _, name in panel_entries(beats)})


def panel_folders(beats, folder, exports):
    """The absolute folders and files a take's panel steps choose or open, by the name a story
    gives (`panel {answer: "choose", folder}`, `panel {answer: "open", file, ahead: true}`, the
    builder's to resolve: the driver runs inside the app and knows neither): EXPORTS is the
    take's Exports folder (`take.exports_folder`, emptied before each attempt, so report.json's
    take.exports lists what the run wrote), and any other name a folder or file in the photos
    folder, copied afresh into the take's private folder at each attempt, so neither the open
    panel nor a readout (a window's title, the PSD notice) shows a path under the person's home,
    and every attempt opens the same untouched file."""
    out = {}
    for name in panel_names(beats):
        if name == EXPORTS:
            out[name] = Path(exports)
            continue
        source = VIDEOS / "photos" / name
        copy = Path(folder) / "panels" / Path(name).name
        if copy.is_dir():
            shutil.rmtree(copy, ignore_errors=True)
        elif copy.exists():
            copy.unlink()
        if source.is_dir():
            shutil.copytree(source, copy)  # makes "panels" the first time
        else:
            copy.parent.mkdir(exist_ok=True)
            shutil.copy2(source, copy)
        out[name] = copy
    return out


def stop_app(app, socket):
    """Ends a Doctored this script launched (SIGTERM, then SIGKILL after 15 s) and removes its
    scratch socket."""
    if app is not None:
        app.terminate()
        try:
            app.wait(timeout=15)
        except subprocess.TimeoutExpired:
            app.kill()
    remove_scratch(socket)


def open_ids(client):
    return {d["id"] for d in client.call("list_documents")["documents"]}


def record_once(fj, client, photo, beats, work, view, content, setup=(), exports=None,
                extra=(), folders=None, term=None, own_pids=()):
    """One attempt: opens the photo, records, runs every beat. Answers the take, or raises.
    `view` is the story's set_view arguments (fit by default) and `content` the window's
    content size in points (the story's `content`, 1280 x 720 by default). A camera RAW opens
    with the camera's own settings, as an agent open does (no Develop card). `photo` is what
    opens: the story's `document` when it names one. `setup` is the story's MCP calls made
    once it is open, before the recording (`{"tool", "args"}`: a title layer, a placed photo);
    a failing call fails the attempt, and each attempt reopens and sets up again. `exports` is
    the take's Exports folder (`take.exports_folder`), emptied first and listed after, so a
    retake's save panel meets no file to replace.

    `extra` is the story's `open` as [(name, path, view)]: documents opened after the setup and
    before the first window is prepared, so they wait behind it. A beat's `document` moves its
    runs and every later beat's to another document: an `open` entry's name, or "new", the
    document that appeared since the last switch (a merge's result, which the driver opened on
    the recorded window's frame). The builder sets that document's view and prepares its
    window, which then takes the recorded frame and the front, so the crop stays put.
    `folders` maps a panel step's folder names to absolute paths (`panel_folders`). Every
    document the attempt opened, a step's new ones included, is closed at its end.

    `term` is the story's terminal (`terminal.Terminal`, DV-25), already showing: the window's
    content goes where its layout puts it, beside the terminal, the recording is cropped to
    the region holding both (`region` in the answer), and its steps run here, between the
    driver's runs."""
    origin = None
    if term is not None:
        content = tuple(term.geometry["content_size"])
        origin = term.geometry["content_origin"]
    if exports is not None:
        for old in Path(exports).glob("*"):
            if old.is_file():
                old.unlink()
    known = open_ids(client)  # documents a failed close left open are no beat's "new"
    opened = client.call("open_document", path=str(photo))
    document = opened["document"]["id"]
    documents = {photo.name: document}  # every document a beat runs on, by its label
    try:
        for entry in setup:
            client.call(entry["tool"], document_id=document, **setup_arguments(entry))
        views = {}
        for name, path, extra_view in extra:
            documents[name] = client.call("open_document", path=str(path))["document"]["id"]
            views[name] = extra_view
            # Its window takes the recorded frame now, behind the first one prepared below:
            # a fit set at its switch in the canvas-sized window it opened with stayed at that
            # zoom once the switch's prepare resized it (the merge-hdr panorama at 54 %).
            take.prepare(client, documents[name], content, origin)
            client.call("set_view", document_id=documents[name], **extra_view)
        window = take.prepare(client, document, content, origin)
        wanted = list(origin) + list(content) if origin else None
        if wanted and any(abs(a - b) > 1 for a, b in zip(window["content"], wanted)):
            raise RuntimeError(f"the window's content is {window['content']}, not {wanted}: "
                               "the terminal's region would not line up with it")
        # Another app's floating window (a player kept on top) stays over the take's window
        # and would be recorded: the first MCP take showed one at the region's foot.
        recorded = term.geometry["region"] if term is not None else window["content"]
        mine = set(own_pids) | ({term.ghostty} if term is not None else set())
        covering = terminal.floating_over(recorded, mine)
        if covering:
            raise RuntimeError("another app's floating window is over the recorded content: "
                               + ", ".join(f"{w['owner']} {w['bounds']}" for w in covering))
        client.call("set_view", document_id=document, **view)
        time.sleep(0.6)
        seconds = min(600, math.ceil(WARMUP + sum(b["_estimate"] for b in beats) * 1.25 + 6))
        where = {"display": 0 if window["screen"]["frame"][:2] == [0, 0] else 1}
        log(f"recording {seconds} s of display {where['display']}")
        resets, sampling = [], [True]
        screen = window["screen"]["frame"]

        def sample():  # input that can reach the take; a pointer elsewhere does not count
            start, previous = time.monotonic(), take.take_input_seconds(screen)
            while sampling[0]:
                time.sleep(0.1)
                now = take.take_input_seconds(screen)
                if now < previous - 0.05:
                    resets.append(round(time.monotonic() - start, 1))
                previous = now

        sampler = threading.Thread(target=sample)
        sampler.start()
        recording = fj.call_async("record_screen", seconds=seconds, size="best", rate=60,
                                  system_audio=False, show_clicks=True,
                                  path=str(work / "takes"), **where)
        marks, entries, failure, pointer = [], [], None, None
        offset = None  # the app's host clock minus this process's CLOCK_UPTIME_RAW

        def host_now():
            return time.clock_gettime(time.CLOCK_UPTIME_RAW) + offset

        try:
            time.sleep(WARMUP)
            for beat in beats:
                if beat.get("document"):
                    label = beat["document"]
                    if label == "new":
                        fresh = sorted(open_ids(client) - known - set(documents.values()))
                        if not fresh:
                            failure = f"{beat['name']}: no new document to move to"
                            log(f"run failed: {failure}")
                            break
                        label = "new" if "new" not in documents else f"new {len(documents)}"
                        documents[label] = fresh[-1]
                    document = documents[label]
                    # The view first, while the window may still be behind; then the recorded
                    # frame and the front.
                    client.call("set_view", document_id=document, **views.get(label, view))
                    take.prepare(client, document, content, origin)
                    log(f"beat {beat['name']!r} runs on {label} (document {document})")
                start, cursor = None, 0
                for cue, lead, steps in segments(beat, folders):
                    if cue is not None:
                        at, cursor = voice.word_time(beat["_wav"], beat["say"], beat["_vo"], cue,
                                                     cursor)
                        delay = start + VOICE_LEAD + at - lead - host_now()
                        if delay > 0:
                            time.sleep(delay)
                    for own, chunk in chunks(steps):
                        if own:  # the builder's terminal steps (DV-25), between the runs
                            if offset is None:
                                raise RuntimeError("a terminal step needs a driver run before it")
                            if start is None:
                                start = host_now()
                            for step in chunk:
                                entries.extend(run_terminal_step(term, step, host_now))
                            continue
                        arguments = {"document_id": document,
                                     "steps": [screen_targets(s, term) for s in chunk]}
                        if pointer:
                            arguments["start"] = pointer
                        run = client.call("demo_run", **arguments)["run"]
                        while True:
                            status = client.call("demo_status", run=run)
                            if status["state"] != "running":
                                break
                            time.sleep(0.1)
                        if offset is None:
                            offset = status["host_now"] - time.clock_gettime(time.CLOCK_UPTIME_RAW)
                        if start is None:
                            start = status["started"]
                        entries.extend(status["log"])
                        pointer = status["pointer"]
                        if status["state"] != "done":
                            failure = f"{beat['name']}: {status.get('failure')}"
                            log(f"run failed: {failure}")
                            break
                    if failure:
                        break
                if failure:
                    break
                rest = start + beat["_floor"] - host_now()
                if rest > 0:
                    time.sleep(rest)
                ended = host_now()
                marks.append({"name": beat["name"], "start": start, "end": ended})
                log(f"beat {beat['name']!r}: {ended - start:.1f} s")
        finally:
            recording.join()
            sampling[0] = False
            sampler.join()
        if isinstance(recording.result, Exception):
            raise recording.result
        # Every document a beat ran on (a merge adds no step to its source, by design).
        histories = {label: [s["name"] for s in client.call(
            "list_history", document_id=doc)["states"]] for label, doc in documents.items()}
        written = sorted(p.name for p in Path(exports).glob("*")) if exports is not None else []
        return {"window": window, "recording": recording.result, "marks": marks,
                "log": entries, "failure": failure, "resets": resets,
                "history": histories[photo.name], "histories": histories, "seconds": seconds,
                "exports": written,
                # The story's terminal: the region holding it and the window, which the cut
                # crops to, and every recorded row that held account text (none, or a retake).
                "region": term.geometry["region"] if term is not None else None,
                "terminal": None if term is None else {
                    "geometry": term.geometry,
                    "private": [r for e in entries if e["kind"] == "terminal_screen"
                                for r in e["private"]]}}
    finally:
        # Every document this attempt opened, a step's too (Build Sheet's untitled sheet, a
        # merge's result), so a retake does not stack them up; a dirty one closes only with
        # discard_changes under recorded alerts. A failed run can leave a sheet up, which
        # refuses the close; that refusal must not hide the run's own failure (the first
        # Export take lost it so).
        try:
            leftover = open_ids(client) - known
        except Exception as error:  # the app may be gone; close what is known
            log(f"list_documents failed: {error}")
            leftover = set(documents.values())
        for doc in sorted(leftover, reverse=True):
            closed = client.rpc("tools/call", {"name": "close_document", "arguments": {
                "document_id": doc, "discard_changes": True}})
            if closed.get("isError"):
                log(f"close_document {doc} refused: {closed['content'][0]['text']}")


def record(story, beats, photo, work, idle, attempts):
    folder = Path(tempfile.mkdtemp(prefix="demo-video-"))
    fj = app = socket = copy = term = None
    # The person's preferences are read when the take's copy launches and when it quits, not
    # across the idle waits, and whether their own Doctored ran is polled at both and around
    # each wait (`OwnerWatch`), so a change of theirs is told from the take's.
    watch = OwnerWatch()
    store = take.models_store() if story.get("models") else None
    store_before = take.store_state(store) if store else {}
    # A story whose screen shows the app's own path (Settings ▸ MCP's helper line) puts the
    # take's copy in `app_folder`, an absolute folder outside the home folder, made fresh and
    # removed afterwards (DV-25).
    app_folder = Path(story["app_folder"]) if story.get("app_folder") else None
    try:
        if app_folder is not None:
            if app_folder.exists():
                if {p.name for p in app_folder.iterdir()} - {"Doctored.app"}:
                    raise RuntimeError(f"{app_folder} holds more than a take's Doctored.app")
                shutil.rmtree(app_folder)
            app_folder.mkdir(parents=True)
        copy, exe = take.demo_copy(app_folder or folder)
        fj = FrameJob(work / "framejob-take.log")
        fj.call("new_project", path=str(work / "takes.framejob"))
        # A story that runs a cloud feature names its provider: the take gets copies of that
        # key and consent, and only that provider leaves the dead port (DV-16).
        live = take.lend_cloud(folder, story.get("cloud", []))
        # A 48-megapixel RAW needs more than the 2 GiB test pin: a story names its limit.
        # A model-backed story (Remove, sky, depth, neural filters) runs on the read-only
        # store of every catalogue model and the sky library (`take.models_store`).
        # A story whose beat answers an alert itself (Snapshots' New… asks for a name) says
        # `"alerts": "show"`: the take then leaves DR_AUTOMATION_ALERTS out (DV-21).
        limit = int(story.get("working_limit_gib", 2) * (1 << 30))

        # A story that runs the Assistant (`"assistant": True`) launches without the dummy
        # ANTHROPIC_API_KEY, so the app reads the person's own saved key (DV-24).
        def launch():
            return take.launch_doctored(folder, exe, live, limit, models=story.get("models", False),
                                        alerts=story.get("alerts", "record"),
                                        assistant=story.get("assistant", False))

        before = owner_prefs()
        watch.poll()
        app, client, socket = launch()
        content = tuple(story.get("content", (take.CONTENT_W, take.CONTENT_H)))
        # A story that needs layers a photo lacks opens a prepared document (`document`, in
        # the photos folder), made by the story's `make_document(client, photo, out)` on the
        # take's own instance the first time it is missing.
        opens = photo
        if story.get("document"):
            opens = VIDEOS / "photos" / story["document"]
            if not opens.exists():
                log(f"making {opens.name} (the story's make_document)")
                story["make_document"](client, photo, opens)
        # An MCP client reads the document's path in tool results and may say it, so a story
        # with a terminal opens a copy in the take's private folder, never a path under the
        # person's home folder (DV-25).
        if story.get("terminal"):
            private = folder / "photos" / opens.name
            private.parent.mkdir(exist_ok=True)
            shutil.copy2(opens, private)
            opens = private
        # The story's `open`: more documents a beat's `document` moves the runs to, each
        # with its view (the story's by default), made by its `make(client, out)` when missing.
        extra = []
        for entry in story.get("open", ()):
            path = VIDEOS / "photos" / entry["path"]
            if not path.exists():
                log(f"making {entry['path']} (its open entry's make)")
                entry["make"](client, path)
            extra.append((entry["path"], path, entry.get("view", story.get("view", {"fit": True}))))
        # The story's `files`: prepared inputs a beat opens through the UI (a panel step's
        # `file`), made by their `make(client, out)` when missing; nothing is opened here.
        for entry in story.get("files", ()):
            path = VIDEOS / "photos" / entry["path"]
            if not path.exists():
                log(f"making {entry['path']} (its files entry's make)")
                entry["make"](client, path)
        session = story.get("unsaved_session")
        result = None
        for attempt in range(1, attempts + 1):
            # A story whose sheet remembers its last options in a session static (Duotone's
            # lastOptions) retakes on a fresh launch: `"relaunch": True`. The copy's preferences
            # domain is cleared too, as before the first attempt, so a tool option the last
            # attempt changed through the UI (Remove after each stroke) starts at its default.
            if attempt > 1 and story.get("relaunch"):
                if term is not None:
                    term.stop()
                stop_app(app, socket)
                app = None
                subprocess.run(["defaults", "delete", take.DEMO_BUNDLE_ID], capture_output=True)
                app, client, socket = launch()
            # A story's terminal (DV-25): Claude Code starts and is pre-rolled now, out of
            # sight, and its window shows once the Mac is idle, before the take's own window
            # is prepared beside it (which brings Doctored to the front).
            if story.get("terminal"):
                term = terminal.Terminal(story["terminal"],
                                         copy / "Contents" / "Helpers" / "doctored-mcp", socket, work)
                term.start()
            # A story that recovers unsaved work needs a copy an earlier launch left by quitting
            # without closing (`unsaved_session`): a second, background instance of the same
            # copy on the same private folders makes the edits, waits for its copy and is
            # killed. A failed attempt's copy is discarded first, so the window lists one.
            if session:
                client.call("discard_recovery", all=True)
                seeded = take.seed_recovery(
                    folder, exe, opens,
                    [(e["tool"], setup_arguments(e)) for e in session.get("setup", ())],
                    checkpoint=session.get("checkpoint", "auto"),
                    timeout=session.get("timeout", 75), live=live, working_limit=limit,
                    models=story.get("models", False))
                log(f"unsaved session left its recovery copy: {seeded.get('recovery_id', '?')}")
            wait_for_idle(idle, watch)
            exports = take.exports_folder(folder)
            # The driver's posted events do not count as input, so a take that ends 30 minutes
            # after the person's last touch had the display sleep (and the screen lock) under
            # it (the develop-local retake, 2026-12-12): keep the display awake while it records.
            awake = subprocess.Popen(["caffeinate", "-d", "-w", str(os.getpid())])
            try:
                if term is not None:
                    term.show()
                result = record_once(fj, client, opens, beats, work,
                                     story.get("view", {"fit": True}), content,
                                     setup=story.get("setup", ()), exports=exports, extra=extra,
                                     folders=panel_folders(beats, folder, exports), term=term,
                                     own_pids={app.pid})
            finally:
                awake.terminate()
                # Claude Code goes before the app can: a tool call to a quit instance would
                # make the helper open the copy again.
                if term is not None:
                    term.stop()
            result["attempt"] = attempt
            if not result["resets"]:
                break
            log(f"take {attempt}: input at {result['resets']} s into the take; taking it again")
        if result["resets"]:
            raise RuntimeError(f"every take had input during it; the last at {result['resets']} s")
        if result["failure"]:
            with open(work / "run-log-failed.json", "w") as f:  # what the failed run did
                json.dump(result["log"], f)
            raise RuntimeError(f"the run failed: {result['failure']}")
        recording = result["recording"]
        if result["marks"][-1]["end"] * 1e6 > anchor_of(recording) + recording["duration"] / 600_000 * 1e6:
            raise RuntimeError("the recording ended before the last beat; its length is guessed "
                               "from the steps (step_seconds)")
    finally:
        if term is not None:
            term.stop()
        stop_app(app, socket)
        after = owner_prefs()
        watch.poll()
        take.withdraw_cloud(folder)
        if fj is not None:
            fj.stop()
        take.forget_demo_copy(copy)
        if app_folder is not None:
            shutil.rmtree(app_folder, ignore_errors=True)
        if (folder / "doctored.log").exists():
            shutil.copy(folder / "doctored.log", work / "doctored.log")
            # Every attempt's Assistant requests, priced from the helper's usage lines, failed
            # attempts included: they were billed too.
            if story.get("assistant"):
                spent = take.assistant_usage(folder / "doctored.log")
                log(f"assistant: {spent['requests']} requests, about ${spent['usd']:.2f}")
                with open(work / "assistant-usage.json", "w") as f:
                    json.dump(spent, f, indent=1)
        shutil.rmtree(folder, ignore_errors=True)
    changed = sorted(k for k in set(before) | set(after) if before.get(k) != after.get(k))
    # The model store is read only to a take: any file it added or changed is named here.
    store_after = take.store_state(store) if store else {}
    store_changed = sorted(k for k in set(store_before) | set(store_after)
                           if store_before.get(k) != store_after.get(k))
    segment = result["recording"]["segments"][0]
    saved = {"movie": result["recording"]["path"], "cursor_base": segment.get("cursor_path"),
             "cursor_problem": segment.get("cursor_problem"), "window": result["window"],
             "marks": result["marks"], "history": result["history"],
             "histories": result["histories"], "attempt": result["attempt"],
             "recorded_seconds": result["seconds"], "owner_prefs_changed": changed,
             "owner_app_ran": watch.ran,
             "models_store_changed": store_changed, "exports": result["exports"],
             "region": result["region"], "terminal": result["terminal"]}
    with open(work / "run-log.json", "w") as f:
        json.dump(result["log"], f)
    with open(work / "take.json", "w") as f:
        json.dump(saved, f, indent=1)
    return saved


def focus_points(run_log, start, end, on_moves=False, presses=False):
    """The global points a beat's `focus` centres on, from the run log between host times
    `start` and `end`: a stroke's pointer between its press and release (the glide to its
    start is logged after the step too, from wherever the last step left the pointer), or for
    `on_moves` where each `move` step's glide came to rest, its last position before the next
    step's row. `presses` (a focus's "on": "presses") also takes every drag's and click's
    pointer from its press to its release, the press included: Free Transform's ⌘-drags on
    the corners are drags, not strokes."""
    pressing = ("stroke", "drag", "click") if presses else ("stroke",)
    points, stroke, pressed, moving, rest = [], False, False, False, None
    for entry in run_log:
        if not start <= entry["t"] <= end:
            continue
        if entry["kind"] == "step":
            if rest:
                points.append(rest)
            rest = None
            moving = on_moves and entry.get("action") == "move"
            stroke, pressed = not on_moves and entry.get("action") in pressing, False
        elif entry["kind"] in ("down", "up"):
            pressed = stroke and entry["kind"] == "down"
            if pressed and presses:
                points.append((entry["x"], entry["y"]))
        elif entry["kind"] == "move" and moving:
            rest = (entry["x"], entry["y"])
        elif entry["kind"] == "move" and pressed:
            points.append((entry["x"], entry["y"]))
    if rest:
        points.append(rest)
    return points


def dialog_report(run_log):
    """The sheets and modal windows the take showed, from the run's `dialog` rows (one each
    time a dialog's frame holds still): one row per dialog and size, with its height and how
    far it reached past each edge of the recorded content (points, positive: past it). The
    second list keeps those taller or wider than the content or past an edge by more than a
    point, or taller than the default content (take.CONTENT_H, 720 pt) though the story recorded
    more: what a take agent reports as dialog-too-tall, since a default window loses that part."""
    rows = {}
    for entry in run_log:
        if entry["kind"] != "dialog":
            continue
        _, _, width, height = entry["frame"]
        _, _, content_w, content_h = entry["content"]
        past = {edge: round(value, 1) for edge, value in entry["past"].items()}
        # A floating panel (Styles: `panel`) is listed too, since one outside the recorded
        # content is off camera; it is no dialog, so only an edge it crosses counts.
        panel = entry.get("panel", False)
        row = {"title": entry["title"] or entry["controller"], "controller": entry["controller"],
               "modal": entry["modal"], "panel": panel,
               "width": round(width), "height": round(height),
               "content": [round(content_w), round(content_h)], "past": past,
               "too_tall": not panel and height > content_h + 1,
               "too_wide": not panel and width > content_w + 1,
               "taller_than_default": not panel and height > take.CONTENT_H + 1}
        key = (row["title"], row["controller"], row["width"], row["height"])
        if key not in rows or max(past.values()) > max(rows[key]["past"].values()):
            rows[key] = row
    dialogs = list(rows.values())
    overflows = [d for d in dialogs if d["too_tall"] or d["too_wide"] or d["taller_than_default"]
                 or any(value > 1 for value in d["past"].values())]
    return dialogs, overflows


def anchor_of(recording):
    with open(recording["segments"][0]["cursor_path"]) as f:
        return json.load(f)["anchor_host_us"]


# ---------------------------------------------------------------- assembly

def new_id(result, key):
    return result[key][0]


def captions(lines, path):
    """Writes the narration as an .srt, one cue per sentence, timed by `voice.sentences`.
    `lines` holds (start, text, wav, spoken seconds)."""

    def stamp(seconds):
        millis = int(round(seconds * 1000))
        return "%02d:%02d:%02d,%03d" % (millis // 3600000, millis // 60000 % 60,
                                        millis // 1000 % 60, millis % 1000)

    cues = []
    for at, text, wav, spoken in lines:
        for start, end, sentence in voice.sentences(wav, text, spoken):
            cues.append((at + VOICE_LEAD + start, at + VOICE_LEAD + end, sentence))
    # A cue holds until the next begins (within a line's pause), so captions do not flicker.
    cues = [(a, max(b, min(next_a, b + 0.6)) if i + 1 < len(cues) else b, text)
            for i, ((a, b, text), (next_a, _, _)) in enumerate(zip(cues, cues[1:] + [cues[-1]]))]
    # A held cue ends exactly where the next begins: the 40 ms gap this once left blanked
    # the burned-in caption bar for a frame at every change (brushes-dodge-burn, 2026-12-07).
    with open(path, "w") as f:
        for i, (a, b, text) in enumerate(cues, 1):
            f.write(f"{i}\n{stamp(a)} --> {stamp(b)}\n{text}\n\n")
    return path


def place_captions(fj, beats, marks, on_timeline):
    """Moves the caption cues that start inside a beat with a `caption` key (the builder's
    own): set_video's `x` and `y` (1080-line units from the frame's centre; the Caption
    preset sits at 0, 410) and set_text's `width` (the wrap width, 1536 by default). A tall
    sheet reaches down to where the captions sit, so its beats put them beside it: Sky
    Replacement's Cancel and OK were under the bar as the line said "Click OK"."""
    placed = [(on_timeline(m["start"]), on_timeline(m["end"]), b["caption"])
              for b, m in zip(beats, marks) if b.get("caption")]
    if not placed:
        return
    project = fj.call("get_project")["project"]
    named = {t["id"] for t in project["tracks"] if t.get("name") == "Captions"}
    cues = [c for c in project.get("clips", []) if c.get("track") in named]
    for start, end, where in placed:
        inside = [c["id"] for c in cues if ticks(start) <= c.get("start", -1) < ticks(end)]
        if not inside:
            log(f"caption placement: no cue starts between {start:.1f} and {end:.1f} s")
            continue
        video = {k: where[k] for k in ("x", "y") if k in where}
        if video:
            fj.call("set_video", clips=inside, patch=video)
        if "width" in where:
            fj.call("set_text", clips=inside, patch={"width": where["width"]})
        log(f"caption placement: {len(inside)} cue(s) at {start:.1f}-{end:.1f} s moved to {where}")


def mark_fractions(beat, words, start, seconds):
    """An explainer overlay's `mark_words` (the builder's own key) as its graphic's `marks`
    prop: for each of the words, in order, the fraction of the overlay's clip (`start` seconds
    into the beat, `seconds` long) where the narration begins to speak it, read from the voice's
    character timestamps. A share-of-characters estimate lit Editor Tour's last label after its
    line had ended."""
    at, out = 0, []
    for word in words:
        spoken, at = voice.word_time(beat["_wav"], beat["say"], beat["_vo"], word, at)
        out.append(round(min(max((VOICE_LEAD + spoken - start) / seconds, 0.0), 1.0), 3))
    return ",".join(str(m) for m in out)


def wait_cuts(beats, marks, run_log):
    """The stretches of the recording to cut, [(host from, host to, waited, step)]: one per
    `wait {until}` step that carries `cut {keep, chip}` (the builder's own key), such as a cloud
    provider's minute of pictures. The run logs such a step when its condition holds, with how
    long it `waited`. The cut keeps the wait's first two thirds of `keep` seconds (1.5 by
    default) and its last third, and never starts before the beat's narration has ended, so
    the line is not cut short and does not run into the next beat."""
    cuts = []
    for beat, mark in zip(beats, marks):
        waits = [s for s in beat["steps"] if s.get("action") == "wait" and "until" in s]
        if not any("cut" in s for s in waits):
            continue
        held = [e for e in run_log if e["kind"] == "step" and e.get("action") == "wait"
                and "waited" in e and mark["start"] <= e["t"] <= mark["end"]]
        for step, entry in zip(waits, held):
            if "cut" not in step:
                continue
            keep = step["cut"].get("keep", 1.5)
            spoken = mark["start"] + VOICE_LEAD + beat["_vo"] + 0.4
            a = max(entry["t"] - entry["waited"] + keep * 2 / 3, spoken)
            b = entry["t"] - keep / 3
            if b - a > 0.5:
                cuts.append((a, b, entry["waited"], step))
    return cuts


def assemble(story, beats, saved, work, out):
    slug = story["slug"]
    # Chips sit over the canvas's top left; a story with something else there (the terminal)
    # moves them (`chip_at`: x, y in 1080-line units).
    chip_base = dict(CHIP, **story.get("chip_at", {}))
    intro, explain = story["_intro_len"], story["_explain_len"]
    marks = saved["marks"]
    with open(work / "run-log.json") as f:
        run_log = json.load(f)
    with open(saved["cursor_base"]) as f:
        geometry = json.load(f)
    anchor = geometry["anchor_host_us"] / 1e6
    first = marks[0]["start"]
    app_at = intro + explain  # where the first app beat lands on the timeline
    cuts = wait_cuts(beats, marks, run_log)

    def on_timeline(host):
        """A host time's place in the cut: everything after a cut wait slides left by it, and
        a time inside one lands on its cut point."""
        removed = sum(max(0.0, min(host, b) - a) for a, b, _, _ in cuts)
        return app_at + host - first - removed

    app_end = on_timeline(marks[-1]["end"])
    outro_at = app_end - CARD_OVERLAP
    total = outro_at + story["_outro_len"]

    fj = FrameJob(work / "framejob-assemble.log")
    try:
        package = work / f"{slug}.framejob"
        shutil.rmtree(package, ignore_errors=True)
        fj.call("new_project", path=str(package))
        for source in sorted(GRAPHICS.glob("*.js")):
            written = fj.call("write_graphic", name=source.stem, source=source.read_text())
            if not written.get("ok"):
                raise RuntimeError(f"{source.name}: {written.get('diagnostics')}")

        screen = fj.call("get_project")["project"]["tracks"][0]["id"]
        fj.call("set_track", track=screen, name="Screen")

        def track(name, index=None):
            arguments = {"name": name} if index is None else {"name": name, "index": index}
            return new_id(fj.call("add_track", **arguments), "new_tracks")

        backdrop, overlays, chips, cards = (track("Backdrop"), track("Overlays"), track("Chips"),
                                            track("Cards"))
        voices, bed = track("Voice", 0), track("Music", 0)

        def graphic(on, name, at, seconds, props, fade_out=None):
            clip = new_id(fj.call("add_graphic_clip", track=on, name=name, at=ticks(at),
                                  duration=ticks(seconds), props=props), "new_clips")
            if fade_out:
                fj.call("set_video", clips=[clip], patch={
                    "motion": {"out": {"kind": "fade", "duration": ticks(fade_out)}}})
            return clip

        def sound(on, path, at):
            media = fj.call("import_media", path=path)["media"]
            return new_id(fj.call("add_clip", track=on, media=media, at=ticks(at)), "new_clips")

        # The recording, with the pointer drawn from the runs' log instead of the real one.
        made = str(Path(saved["cursor_base"]).with_suffix(".demo.fjcursor"))
        landed = fjcursor.from_run(saved["cursor_base"], run_log, made)
        media = fj.call("import_media", path=saved["movie"])["media"]
        fj.call("set_media_cursor", media=media, cursor={"path": made, "in_picture": False})
        clip_at = app_at - (first - anchor)
        if clip_at < 0:
            raise RuntimeError(f"the first beat is {first - anchor:.1f} s into the recording, "
                               f"later than the {app_at:.1f} s of cards before it")
        clip = new_id(fj.call("add_clip", track=screen, media=media, at=ticks(clip_at)),
                      "new_clips")
        removed = sum(b - a for a, b, _, _ in cuts)
        fj.call("trim_start", clip=clip, to=ticks(app_at - CARD_OVERLAP))
        fj.call("trim_end", clip=clip, to=ticks(outro_at + removed + CARD_OVERLAP + 0.3))
        window = saved["window"]
        sx, sy, sw, _ = (v / 100 for v in geometry["source_frame"])
        ppp = geometry["movie_size"][0] / sw
        # The window's content, or a story's terminal region holding it and the terminal.
        cx, cy, cw, ch = saved.get("region") or window["content"]
        left, top = (cx - sx) * ppp, (cy - sy) * ppp
        right = geometry["movie_size"][0] - left - cw * ppp
        bottom = geometry["movie_size"][1] - top - ch * ppp
        # A content taller than 16:9 (a sheet taller than the widest 16:9 window holds, HDR
        # Toning's) is fitted to the 1080 lines, black at its sides; a 16:9 one fills the frame.
        scale = min(1920 / (cw * ppp), 1080 / (ch * ppp))
        fj.call("set_video", clips=[clip], patch={
            "scale": scale, "x": -(left - right) / 2 * scale, "y": -(top - bottom) / 2 * scale,
            "crop": {"l": round(left), "t": round(top), "r": round(right), "b": round(bottom)},
            "cursor": {"style": "arrow", "clicks": "ripple", "smoothing": 0.3}})
        # A cut wait comes out of the recording before anything else is placed, so nothing but
        # the screen clip moves; every later placement reads the cut timeline (on_timeline).
        if cuts:
            uncut = [[ticks(app_at + a - first), ticks(app_at + b - first)] for a, b, _, _ in cuts]
            fj.call("ripple_delete_ranges", ranges=uncut)
        # get_project lists clips at the top level, each naming its track (tracks hold no
        # clips), so a cut's later pieces are found there.
        pieces = [c["id"] for c in fj.call("get_project")["project"].get("clips", [])
                  if c.get("track") == screen] or [clip]
        # Zooms planned from the clicks, only over the beats that want them: a beat in a sheet
        # keeps the whole window, so the photo the sheet changes stays in the picture.
        ranges = []
        for beat, mark in zip(beats, marks):
            if beat.get("zoom", True):
                start, end = on_timeline(mark["start"]), on_timeline(mark["end"])
                if ranges and start - ranges[-1][1] < 0.05:
                    ranges[-1][1] = end
                else:
                    ranges.append([start, end])
        zooms = {"visits": 0, "added": 0, "focus": 0}
        for start, end in ranges:
            planned = fj.call("auto_zoom", clips=pieces, stay=1.2,
                              **{"from": ticks(start), "to": ticks(end)})
            for key in ("visits", "added"):
                zooms[key] += planned.get(key) or 0
        # A beat's `focus`, {"scale", "beats"}, zooms in on the strokes its runs drew over
        # that many beats from its start, holds and zooms back: Select and Mask's preview is
        # too small at 1080p to show a refined edge, and auto_zoom chases controls (DV-14).
        # With "on": "moves" it centres on where each `move` step's glide came to rest
        # instead: the status bar's 10 pt type is a tour's detail, and nothing strokes there.
        # With "on": "presses" it takes every drag's and click's press-to-release path too.
        clip_start = app_at - CARD_OVERLAP  # trim_start above: clip time 0
        middle = (left + cw * ppp / 2, top + ch * ppp / 2)  # the cropped rect's centre
        focus_out = {}  # beat index -> timeline time its focus starts to zoom back out
        for index, (beat, mark) in enumerate(zip(beats, marks)):
            focus = beat.get("focus")
            if not focus:
                continue
            if cuts:  # its zoom actions are placed in the uncut clip's own time
                raise RuntimeError(f"beat {beat['name']!r}: focus and a cut wait in one story")
            end = marks[index + focus.get("beats", 1) - 1]["end"]
            on_moves, presses = focus.get("on") == "moves", focus.get("on") == "presses"
            stroked = [((x - sx) * ppp, (y - sy) * ppp)
                       for x, y in focus_points(run_log, mark["start"], end, on_moves, presses)]
            if not stroked:
                raise RuntimeError(f"beat {beat['name']!r} has a focus but no "
                                   + ("move step" if on_moves
                                      else "press" if presses else "stroke"))
            xs, ys = [p[0] for p in stroked], [p[1] for p in stroked]
            width, height = cw * ppp / focus["scale"], ch * ppp / focus["scale"]
            # Kept inside the window's content: a stroke near its edge (Layer Masks' fix, at
            # the canvas's left) otherwise zoomed on the black outside the crop.
            reach_x, reach_y = (cw * ppp - width) / 2, (ch * ppp - height) / 2
            region = {"x": max(-reach_x, min(reach_x, (min(xs) + max(xs)) / 2 - middle[0])),
                      "y": max(-reach_y, min(reach_y, (min(ys) + max(ys)) / 2 - middle[1])),
                      "width": width, "height": height}
            ease = 0.7
            fj.call("add_zoom_action", clip=clip, region=region, duration=ticks(ease),
                    at=ticks(on_timeline(mark["start"]) + 0.2 - clip_start))
            fj.call("add_zoom_action", clip=clip, region=None, duration=ticks(ease),
                    at=ticks(on_timeline(end) - ease - clip_start))
            focus_out[index + focus.get("beats", 1) - 1] = on_timeline(end) - ease
            zooms["focus"] += 1

        # Cards and the explainer.
        graphic(cards, "dr-title", 0, intro, story["title"])
        graphic(cards, "dr-outro", outro_at, story["_outro_len"],
                {"next": story["outro"].get("next", "")})
        if story["explain"]:  # a short video with no explainer goes from title to the app
            graphic(backdrop, "dr-backdrop", intro - CARD_OVERLAP, explain + CARD_OVERLAP * 2,
                    {}, fade_out=CARD_OVERLAP)
        for beat in story["explain"]:
            for overlay in beat.get("overlays", []):
                start = overlay.get("at", 0)
                seconds = overlay.get("duration", beat["_len"] - start)
                props = dict(overlay["props"])
                if overlay.get("mark_words"):
                    props["marks"] = mark_fractions(beat, overlay["mark_words"], start, seconds)
                graphic(overlays, overlay["name"], intro + beat["_start"] + start, seconds, props)

        # Chips: the beat's own, and one for every menu the take chose. A menu step's `chip`
        # (props over the default label and text) says what a toggle did, since the item's
        # title is the same both ways. Each chip ends before the next begins.
        planned_chips = []
        for beat, mark in zip(beats, marks):
            if beat.get("chip"):
                label, text = beat["chip"]
                planned_chips.append((on_timeline(mark["start"]) + 0.15,
                                      mark["end"] - mark["start"] - 0.4,
                                      dict(chip_base, label=label, text=text)))
            menu_steps = [s for s in beat["steps"] if s.get("action") == "menu"]
            entries = [e for e in run_log if e["kind"] == "menu"
                       and mark["start"] <= e["t"] <= mark["end"]]
            for entry, step in zip(entries, menu_steps):
                props = dict(chip_base, label="MENU", text=" ▸ ".join(entry["path"]))
                props.update(step.get("chip", {}))
                planned_chips.append((on_timeline(entry["t"]) - 0.1, 3.0, props))
            # A key step's `chip` goes up as the key is pressed: a bare key such as D or ] has
            # no keycap in the cursor file (DV-4), so the chip names it and what it did.
            key_steps = [s for s in beat["steps"] if s.get("action") == "key"]
            presses = [e for e in run_log if e["kind"] == "key"
                       and mark["start"] <= e["t"] <= mark["end"]]
            for entry, step in zip(presses, key_steps):
                if step.get("chip"):
                    props = dict(chip_base, label="KEY")
                    props.update(step["chip"])
                    planned_chips.append((on_timeline(entry["t"]) - 0.1, 2.6, props))
            # So does a panel step's, as the save panel is answered (its `kind: panel` row): the
            # panel closing is all the screen shows of Save, and the cursor file draws nothing.
            panel_steps = [s for s in beat["steps"] if s.get("action") == "panel"]
            answers = [e for e in run_log if e["kind"] == "panel"
                       and mark["start"] <= e["t"] <= mark["end"]]
            for entry, step in zip(answers, panel_steps):
                if step.get("chip"):
                    props = dict(chip_base, label="KEY")
                    props.update(step["chip"])
                    planned_chips.append((on_timeline(entry["t"]) - 0.1, 2.6, props))
            # Any other step's `chip` (a wait's aside: a beat that opens on a cue starts with a
            # wait of the builder's own) goes up at the step's first press, or as it begins when
            # it presses nothing: Paths' click below the list shows only an outline going away.
            # The step is matched in order among the beat's steps of its action (`kind: step`).
            for action in sorted({s.get("action") for s in beat["steps"] if s.get("chip")}
                                 - {"menu", "key", "panel", "wait", None}):
                chosen = [s for s in beat["steps"] if s.get("action") == action]
                begun = [e for e in run_log if e["kind"] == "step" and e.get("action") == action
                         and mark["start"] <= e["t"] <= mark["end"]]
                for entry, step in zip(begun, chosen):
                    if not step.get("chip"):
                        continue
                    press = next((e["t"] for e in run_log if e["kind"] == "down"
                                  and entry["t"] <= e["t"] <= mark["end"]), entry["t"])
                    props = dict(chip_base, label=action.upper())
                    props.update(step["chip"])
                    planned_chips.append((on_timeline(press) - 0.1, 2.6, props))
        # A cut wait's chip says what was cut: `{seconds}` in its text is the measured wait.
        for a, b, waited, step in cuts:
            label, text = step["cut"].get("chip", ("WAIT", "{seconds:.0f} s shortened"))
            planned_chips.append((on_timeline(a) - 0.8, 2.6,
                                  dict(chip_base, label=label, text=text.format(seconds=waited))))
        planned_chips.sort(key=lambda chip: chip[0])
        for i, (at, seconds, props) in enumerate(planned_chips):
            if i + 1 < len(planned_chips):
                seconds = max(0.5, min(seconds, planned_chips[i + 1][0] - at - 0.15))
            graphic(chips, "dr-chip", at, seconds, props)
        chip_count = len(planned_chips)

        # Sound: narration ducks the bed.
        lines = [(0.0, story["intro"], story["_intro_wav"], voice.duration(story["_intro_wav"]))]
        spoken = [sound(voices, story["_intro_wav"], VOICE_LEAD)]
        for beat in story["explain"]:
            spoken.append(sound(voices, beat["_wav"], intro + beat["_start"] + VOICE_LEAD))
            lines.append((intro + beat["_start"], beat["say"], beat["_wav"], beat["_vo"]))
        for beat, mark in zip(beats, marks):
            spoken.append(sound(voices, beat["_wav"], on_timeline(mark["start"]) + VOICE_LEAD))
            lines.append((on_timeline(mark["start"]), beat["say"], beat["_wav"], beat["_vo"]))
        outro_voice = outro_at + CARD_OVERLAP
        spoken.append(sound(voices, story["_outro_wav"], outro_voice + VOICE_LEAD))
        lines.append((outro_voice, story["outro"]["say"], story["_outro_wav"],
                      voice.duration(story["_outro_wav"])))
        fj.call("set_audio", clips=spoken,
                patch={"duck": {"level": 0.35, "attack": ticks(0.25), "release": ticks(0.6)}})
        bed_path = story.get("music") or music.bed(str(work / "bed.wav"), total + 1)
        bed_clip = sound(bed, bed_path, 0)
        fj.call("trim_end", clip=bed_clip, to=ticks(total))
        # 1.5: the owner's level, set by ear in Frame Job over Matilda's mastered narration
        # (2026-12-05); 0.6, the pilot's, was barely audible.
        fj.call("set_audio", clips=[bed_clip], patch={
            "volume": story.get("music_volume", 1.5), "fade_in": ticks(1.0),
            "fade_out": ticks(2.5)})
        srt = captions(lines, out / f"{slug}.srt")
        if story.get("captions"):
            fj.call("import_captions", path=str(srt))
            place_captions(fj, beats, marks, on_timeline)
        fj.call("save_project")

        stills = out / "stills"
        shutil.rmtree(stills, ignore_errors=True)
        stills.mkdir()
        checks = [("title", 2.5), ("outro", outro_at + 2.5)]
        for i, beat in enumerate(story["explain"], 1):
            checks.append((f"explain{i}", intro + beat["_start"] + beat["_len"] * 0.8))
        # A still is a review frame. One inside a zoom's move shows only motion blur, so a
        # middle still goes to just after the move (where it was heading) and a late one to
        # just before it (what the beat showed); none reaches the outro card's fade-in.
        with open(package / "project.json") as f:
            clips = json.load(f).get("clips", [])
        unit = ticks(1)  # the project's times are ticks
        moves = sorted((clip_start + a["start"] / unit,
                        clip_start + (a["start"] + a["duration"]) / unit)
                       for c in clips if c.get("id") == clip for a in c.get("actions") or [])

        def settled(at, late):
            for a, b in (reversed(moves) if late else moves):
                if a - 0.05 <= at <= b + 0.05:
                    at = a - 0.1 if late else b + 0.1
            return min(at, outro_at - 0.1)

        # A late still is what the beat ended on: on a focus beat, before its zoom back out
        # starts, and on the last beat, before the outro card overlaps the screen. At 95 % of
        # the beat it landed in the focus's zoom-out and in the outro's crossfade.
        for i, mark in enumerate(marks, 1):
            # Shares of the beat as the video shows it: a share of the recorded beat put the
            # late still of a beat with a cut wait 5 % of its uncut length before its end, on
            # Auto-Blend's progress panel (merge-hdr, 2026-12-06).
            begun, ended = on_timeline(mark["start"]), on_timeline(mark["end"])
            for share, suffix in ((0.5, "a"), (0.95, "b")):
                at = begun + (ended - begun) * share
                if suffix == "b":
                    if i - 1 in focus_out:
                        at = min(at, focus_out[i - 1] - 0.15)
                    if i == len(marks):
                        at = min(at, outro_at - 0.15)
                checks.append((f"beat{i:02d}{suffix}", settled(at, suffix == "b")))
        for name, at in checks:
            fj.call("render_frame", t=ticks(at), path=str(stills / f"{name}.png"), max_width=1920)
        shutil.copy(stills / "title.png", out / f"{slug}.thumbnail.png")

        movie = out / f"{slug}.mp4"
        job = fj.call("export", path=str(movie), loudness_lufs=-14, **take.export_settings())
        while True:
            state = fj.call("export_status", export_id=job["export_id"])
            if state.get("status") in ("done", "failed", "cancelled"):
                break
            time.sleep(0.5)
        fj.call("save_project")
    finally:
        fj.stop()

    chapters = [{"at": 0, "name": "Intro"}]
    chapters += [{"at": round(intro + b["_start"]), "name": b["name"]} for b in story["explain"]]
    chapters += [{"at": round(on_timeline(m["start"])), "name": m["name"]} for m in marks]
    with open(out / f"{slug}.youtube.json", "w") as f:
        json.dump({
            "title": story["youtube"]["title"],
            "description": story["youtube"]["description"] + "\n\n" + "\n".join(
                "%d:%02d %s" % (c["at"] // 60, c["at"] % 60, c["name"]) for c in chapters),
            "tags": story["youtube"]["tags"], "chapters": chapters, "seconds": round(total, 2),
            "captions": srt.name, "thumbnail": f"{slug}.thumbnail.png",
            "format": story["format"],
        }, f, indent=1)
    return {"movie": str(movie), "export": state, "seconds": round(total, 2),
            "cursor": landed, "zooms": zooms, "chips": chip_count,
            "cuts": [{"waited": round(w, 2), "removed": round(b - a, 2)} for a, b, w, _ in cuts],
            "stills": sorted(str(p) for p in stills.glob("*.png"))}


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("story", help="a module in scripts/demo-video/stories, e.g. curves")
    parser.add_argument("--reuse", action="store_true",
                        help="assemble the last take again instead of recording")
    parser.add_argument("--plan", action="store_true",
                        help="voice the lines and print the timing; no take, no assembly")
    parser.add_argument("--voice", default=os.environ.get("DR_DEMO_VOICE"),
                        help="say[:<voice>] or elevenlabs:<voice id> (default $DR_DEMO_VOICE, "
                             "else the story's voice, else the house voice, Matilda)")
    parser.add_argument("--idle", type=float, default=60.0,
                        help="seconds without keyboard or mouse input before a take (60)")
    parser.add_argument("--attempts", type=int, default=3,
                        help="takes to try when input spoils one (3)")
    options = parser.parse_args()

    sys.path.insert(0, str(HERE / "stories"))
    story = importlib.import_module(options.story).STORY
    story.setdefault("format", "long")
    story.setdefault("explain", [])  # a short video may have no explainer beats
    if story["format"] not in INTRO_FLOOR:
        raise SystemExit(f"format {story['format']!r}: a story is \"long\" or \"short\"")
    if story.get("alerts", "record") not in ("record", "show"):
        raise SystemExit(f"alerts {story['alerts']!r}: a story's alerts are \"record\" (the "
                         "default: answered with the first button) or \"show\"")
    if story.get("models"):
        take.models_store()  # fails now, not after the voicing, when the store is missing
    if story.get("assistant"):
        take.require_assistant_key()  # likewise, for the person's saved Assistant key
    photo = VIDEOS / "photos" / story["photo"]
    if not photo.exists():
        raise SystemExit(f"{photo} is missing: the photos live outside the repository "
                         f"($DR_DEMO_VIDEOS, default ~/devel/doctored-videos)")
    # The photo gives the size and the credit; a `document` is what the take opens, and a
    # missing one needs the story's recipe. A `setup` call's relative path is a photo too.
    if story.get("document") and not (VIDEOS / "photos" / story["document"]).exists() \
            and not callable(story.get("make_document")):
        raise SystemExit(f"{story['document']} is missing from the photos folder and the story "
                         "has no make_document to make it")
    for entry in list(story.get("setup", ())) + list(story.get("unsaved_session", {}).get("setup", ())):
        path = setup_arguments(entry).get("path")
        if path and not Path(path).exists():
            raise SystemExit(f"setup {entry['tool']}: {path} is missing")
    for entry in story.get("files", ()):
        if not (VIDEOS / "photos" / entry["path"]).exists() and not callable(entry.get("make")):
            raise SystemExit(f"files {entry['path']} is missing from the photos folder and has no "
                             "make to make it")
    for entry in story.get("open", ()):
        if not (VIDEOS / "photos" / entry["path"]).exists() and not callable(entry.get("make")):
            raise SystemExit(f"open {entry['path']} is missing from the photos folder and has no "
                             "make to make it")
    beats = story["beats"](*photo_size(photo))
    # A content taller than 16:9 is pillarboxed (assemble's set_video); auto_zoom and a focus
    # plan regions on a frame the clip fills, so such a story keeps every beat unzoomed.
    content_w, content_h = story.get("content", (take.CONTENT_W, take.CONTENT_H))
    if abs(content_w * 9 - content_h * 16) > 16:
        if content_w * 9 > content_h * 16:
            raise SystemExit(f"content {content_w} x {content_h}: wider than 16:9")
        zoomed = [b["name"] for b in beats if b.get("zoom", True) or b.get("focus")]
        if zoomed:
            raise SystemExit(f"content {content_w} x {content_h} is taller than 16:9, so every "
                             f"beat takes zoom False and no focus: {zoomed}")
    named = {"new"} | {entry["path"] for entry in story.get("open", ())}
    for beat in beats:
        if beat.get("document") and beat["document"] not in named:
            raise SystemExit(f"beat {beat['name']!r}: document {beat['document']!r} is \"new\" or "
                             "a path the story's open names")
    made = {entry["path"] for entry in story.get("files", ()) if callable(entry.get("make"))}
    for key, name in panel_entries(beats):
        if key == "folder" and name != EXPORTS and (
                os.path.isabs(name) or not (VIDEOS / "photos" / name).is_dir()):
            raise SystemExit(f"panel folder {name!r}: a folder in the photos folder or "
                             f"{EXPORTS!r}")
        if key == "file" and (os.path.isabs(name) or not (
                (VIDEOS / "photos" / name).is_file() or name in made)):
            raise SystemExit(f"panel file {name!r}: a file in the photos folder, or one the "
                             "story's files entry makes")
    check_cues(story, beats)  # before any line is voiced, so a missing cue costs no take
    out = VIDEOS / "out" / story["slug"]
    work = out / "work"
    (work / "takes").mkdir(parents=True, exist_ok=True)

    spec = options.voice or story.get("voice") or HOUSE_VOICE
    plan(story, beats, work, spec)
    recorded = sum(b["_estimate"] for b in beats)
    after_cuts = sum(b["_cut_estimate"] for b in beats)
    log(f"voice {spec}; planned: intro {story['_intro_len']:.1f} s, explainer {story['_explain_len']:.1f} s, "
        f"{len(beats)} app beats of at least {sum(b['_floor'] for b in beats):.1f} s "
        f"(about {after_cuts:.1f} s"
        + (f" cut, {recorded:.1f} s recorded" if recorded - after_cuts > 0.05 else "")
        + f"), outro {story['_outro_len']:.1f} s")
    # The video's length: a cut wait counts as what it keeps (step_seconds).
    estimate = (story["_intro_len"] + story["_explain_len"] + after_cuts
                + story["_outro_len"] - CARD_OVERLAP)
    low, high = FORMAT_SECONDS[story["format"]]
    log(f"format {story['format']}: about {estimate:.0f} s"
        + ("" if low <= estimate <= high else f", outside its {low}-{high} s"))
    if options.plan:
        for beat in beats:
            cut = beat["_estimate"] - beat["_cut_estimate"]
            print(f"  {beat['name']}: voice {beat['_vo']:.1f} s, at least {beat['_floor']:.1f} s, "
                  f"about {beat['_cut_estimate']:.1f} s"
                  + (f" ({cut:.1f} s of waits cut)" if cut > 0.05 else ""))
        return
    if options.reuse:
        with open(work / "take.json") as f:
            saved = json.load(f)
        # The take held each beat for the narration voiced then; a longer line now would run
        # into the next beat.
        short = [b["name"] for b, m in zip(beats, saved["marks"])
                 if m["end"] - m["start"] < b["_floor"] - 0.05]
        if short:
            raise SystemExit(f"the narration now outruns the take's beats {short}: record a "
                             "new take (no --reuse)")
    else:
        with take.take_lock():
            saved = record(story, beats, photo, work, options.idle, options.attempts)
        log(f"take {saved['attempt']}: history {saved['history']}; owner prefs changed: "
            f"{saved['owner_prefs_changed'] or 'none'}"
            + ("; the owner's Doctored ran during the take" if saved["owner_app_ran"] else ""))
    report = {"take": {k: saved.get(k) for k in ("movie", "history", "histories", "attempt",
                                                  "owner_prefs_changed", "owner_app_ran",
                                                  "models_store_changed", "exports")},
              "built": datetime.datetime.now().isoformat(timespec="seconds"),
              "format": story["format"], "pages": story.get("pages", []),
              "photo": story["photo"],  # catalog.py reads these three
              "document": story.get("document")}
    if saved.get("terminal"):  # the region recorded, and any recorded row with account text
        report["terminal"] = {"region": saved["region"],
                              "window": saved["terminal"]["geometry"]["frame"],
                              "grid": [saved["terminal"]["geometry"]["cols"],
                                       saved["terminal"]["geometry"]["rows"]],
                              "private_rows": saved["terminal"]["private"]}
    if story.get("assistant") and (work / "assistant-usage.json").exists():
        with open(work / "assistant-usage.json") as f:
            report["assistant_usage"] = json.load(f)  # the take's own requests, failed attempts too
    report.update(assemble(story, beats, saved, work, out))
    # Every dialog the take showed, and those reaching past the recorded content: the owner
    # files each of the latter as an issue (scripts/demo-video/STYLE.md).
    with open(work / "run-log.json") as f:
        report["dialogs"], report["dialog_overflows"] = dialog_report(json.load(f))
    for row in report["dialog_overflows"]:
        log(f"dialog past the recorded content: {row['title']!r} ({row['controller']}) "
            f"{row['width']} x "
            f"{row['height']} pt in {row['content'][0]} x {row['content'][1]}, past {row['past']}")
    with open(out / "report.json", "w") as f:
        json.dump(report, f, indent=1, default=str)
    print(json.dumps(report, indent=1, default=str))


if __name__ == "__main__":
    main()
