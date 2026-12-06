#!/usr/bin/env python3
"""Builds one Doctored feature video from a storyboard (designs/demo-video-driver.md).

    python3 scripts/demo-video/build.py curves            # record a take, assemble, export
    python3 scripts/demo-video/build.py curves --reuse    # assemble the last good take again
    python3 scripts/demo-video/build.py curves --plan     # voice the lines and time them; no take

A storyboard (scripts/demo-video/stories/<name>.py) is a title, an explainer drawn as motion
graphics, the app beats (narration plus demo-driver steps) and an outro. The build:

1. speaks every line first (`voice.py`: macOS `say`, or ElevenLabs with --voice
   elevenlabs:<voice id>), so each beat's length is known before recording;
2. records ONE take: a copy of the Release app under its own bundle identifier
   (`take.demo_copy`; `make app` first) comes to the FRONT with the photo, and a private
   Frame Job records its display while each app beat runs as one `demo_run`, the beat held
   until its narration has room. The take waits for --idle seconds without hardware input
   first, and any input during it spoils it: it is taken again, up to --attempts times.
   A story's `cloud` providers get copies of the person's key and consent for the take
   (`take.lend_cloud`), and a wait step's `cut` comes out of the recording (`wait_cuts`);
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
import voice  # noqa: E402
from framejob import FrameJob, ticks  # noqa: E402
from mcp_client import remove_scratch  # noqa: E402

VIDEOS = Path(os.environ.get("DR_DEMO_VIDEOS", "~/devel/doctored-videos")).expanduser()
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
    story["_intro_len"] = max(4.5, spoken + VOICE_LEAD + 0.9)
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
        beat["_estimate"] = max(beat["_floor"], sum(step_seconds(s) for s in beat["steps"]))
    story["_outro_wav"], spoken = voice.speak(story["outro"]["say"], voices, spec)
    story["_outro_len"] = max(4.0, spoken + VOICE_LEAD + 1.4)


def step_seconds(step):
    """A generous guess at a step's length: its own seconds, its settle and a glide. A wait
    for work the take cannot time, such as a cloud provider's pictures, says how long it
    expects to wait (`expect`, the builder's own key), so the recording is long enough; a
    `type` step adds its text at its rate."""
    if "cue" in step:
        return 1.0
    extra = 0.0 if step["action"] in ("wait", "key", "menu") else 0.9
    typing = len(step.get("text", "")) / step.get("rate", 10) if step["action"] == "type" else 0
    return step.get("seconds", 0) + step.get("expect", 0) + typing + step.get("settle", 0.3) + extra


# --------------------------------------------------------------- recording

def owner_prefs():
    """The person's own Doctored preferences, to show the take changed none of them."""
    out = subprocess.run(["defaults", "export", OWNER_DOMAIN, "-"], capture_output=True)
    return plistlib.loads(out.stdout) if out.returncode == 0 and out.stdout else {}


def segments(beat):
    """A beat's steps split at its cues: [(cue or None, lead, steps)]. A cue step,
    `{"cue": "words", "lead": seconds}`, is the builder's own: the steps after it start when
    the narration reaches those words (less `lead`, 0.15 s by default)."""
    out = [(None, 0.0, [])]
    for step in beat["steps"]:
        if "cue" in step:
            out.append((step["cue"], step.get("lead", 0.15), []))
        else:  # a step's `chip`, `cut` and `expect` are the builder's own too (assemble)
            out[-1][2].append({k: v for k, v in step.items() if k not in BUILDER_KEYS})
    if not out[0][2]:  # a beat that opens on a cue still needs a run to mark its start
        out[0] = (None, 0.0, [{"action": "wait", "seconds": 0, "settle": 0}])
    return [seg for seg in out if seg[2]]


def wait_for_idle(seconds):
    if take.idle_seconds() < seconds:
        log(f"waiting for {seconds:.0f} s without keyboard or mouse input")
    while take.idle_seconds() < seconds:
        time.sleep(0.25)


def record_once(fj, client, photo, beats, work, view, content):
    """One attempt: opens the photo, records, runs every beat. Answers the take, or raises.
    `view` is the story's set_view arguments (fit by default) and `content` the window's
    content size in points (the story's `content`, 1280 x 720 by default). A camera RAW opens
    with the camera's own settings, as an agent open does (no Develop card)."""
    opened = client.call("open_document", path=str(photo))
    document = opened["document"]["id"]
    try:
        window = take.prepare(client, document, content)
        client.call("set_view", document_id=document, **view)
        time.sleep(0.6)
        seconds = min(600, math.ceil(WARMUP + sum(b["_estimate"] for b in beats) * 1.25 + 6))
        where = {"display": 0 if window["screen"]["frame"][:2] == [0, 0] else 1}
        log(f"recording {seconds} s of display {where['display']}")
        resets, sampling = [], [True]

        def sample():  # hardware input (or a user-activity assertion) resets the idle clock
            start, previous = time.monotonic(), take.idle_seconds()
            while sampling[0]:
                time.sleep(0.1)
                now = take.idle_seconds()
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
                start, cursor = None, 0
                for cue, lead, steps in segments(beat):
                    if cue is not None:
                        at, cursor = voice.word_time(beat["_wav"], beat["say"], beat["_vo"], cue,
                                                     cursor)
                        delay = start + VOICE_LEAD + at - lead - host_now()
                        if delay > 0:
                            time.sleep(delay)
                    arguments = {"document_id": document, "steps": steps}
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
                        break
                if failure:
                    break
                rest = start + beat["_floor"] - host_now()
                if rest > 0:
                    time.sleep(rest)
                ended = client.call("demo_status", run=run)["host_now"]
                marks.append({"name": beat["name"], "start": start, "end": ended})
                log(f"beat {beat['name']!r}: {ended - start:.1f} s")
        finally:
            recording.join()
            sampling[0] = False
            sampler.join()
        if isinstance(recording.result, Exception):
            raise recording.result
        history = client.call("list_history", document_id=document)
        return {"window": window, "recording": recording.result, "marks": marks,
                "log": entries, "failure": failure, "resets": resets,
                "history": [s["name"] for s in history["states"]], "seconds": seconds}
    finally:
        client.call("close_document", document_id=document, discard_changes=True)


def record(story, beats, photo, work, idle, attempts):
    folder = Path(tempfile.mkdtemp(prefix="demo-video-"))
    fj = app = socket = copy = None
    before = owner_prefs()
    try:
        copy, exe = take.demo_copy(folder)
        fj = FrameJob(work / "framejob-take.log")
        fj.call("new_project", path=str(work / "takes.framejob"))
        # A story that runs a cloud feature names its provider: the take gets copies of that
        # key and consent, and only that provider leaves the dead port (DV-16).
        live = take.lend_cloud(folder, story.get("cloud", []))
        # A 48-megapixel RAW needs more than the 2 GiB test pin: a story names its limit.
        app, client, socket = take.launch_doctored(
            folder, exe, live, int(story.get("working_limit_gib", 2) * (1 << 30)))
        content = tuple(story.get("content", (take.CONTENT_W, take.CONTENT_H)))
        result = None
        for attempt in range(1, attempts + 1):
            wait_for_idle(idle)
            result = record_once(fj, client, photo, beats, work, story.get("view", {"fit": True}),
                                 content)
            result["attempt"] = attempt
            if not result["resets"]:
                break
            log(f"take {attempt}: input at {result['resets']} s into the take; taking it again")
        if result["resets"]:
            raise RuntimeError(f"every take had input during it; the last at {result['resets']} s")
        if result["failure"]:
            raise RuntimeError(f"the run failed: {result['failure']}")
        recording = result["recording"]
        if result["marks"][-1]["end"] * 1e6 > anchor_of(recording) + recording["duration"] / 600_000 * 1e6:
            raise RuntimeError("the recording ended before the last beat; its length is guessed "
                               "from the steps (step_seconds)")
    finally:
        if app is not None:
            app.terminate()
            try:
                app.wait(timeout=15)
            except subprocess.TimeoutExpired:
                app.kill()
        remove_scratch(socket)
        take.withdraw_cloud(folder)
        if fj is not None:
            fj.stop()
        take.forget_demo_copy(copy)
        if (folder / "doctored.log").exists():
            shutil.copy(folder / "doctored.log", work / "doctored.log")
        shutil.rmtree(folder, ignore_errors=True)
    after = owner_prefs()
    changed = sorted(k for k in set(before) | set(after) if before.get(k) != after.get(k))
    segment = result["recording"]["segments"][0]
    saved = {"movie": result["recording"]["path"], "cursor_base": segment.get("cursor_path"),
             "cursor_problem": segment.get("cursor_problem"), "window": result["window"],
             "marks": result["marks"], "history": result["history"], "attempt": result["attempt"],
             "recorded_seconds": result["seconds"], "owner_prefs_changed": changed}
    with open(work / "run-log.json", "w") as f:
        json.dump(result["log"], f)
    with open(work / "take.json", "w") as f:
        json.dump(saved, f, indent=1)
    return saved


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
    with open(path, "w") as f:
        for i, (a, b, text) in enumerate(cues, 1):
            f.write(f"{i}\n{stamp(a)} --> {stamp(b - 0.04)}\n{text}\n\n")
    return path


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
        cx, cy, cw, ch = window["content"]
        left, top = (cx - sx) * ppp, (cy - sy) * ppp
        right = geometry["movie_size"][0] - left - cw * ppp
        bottom = geometry["movie_size"][1] - top - ch * ppp
        scale = 1920 / (cw * ppp)
        fj.call("set_video", clips=[clip], patch={
            "scale": scale, "x": -(left - right) / 2 * scale, "y": -(top - bottom) / 2 * scale,
            "crop": {"l": round(left), "t": round(top), "r": round(right), "b": round(bottom)},
            "cursor": {"style": "arrow", "clicks": "ripple", "smoothing": 0.3}})
        # A cut wait comes out of the recording before anything else is placed, so nothing but
        # the screen clip moves; every later placement reads the cut timeline (on_timeline).
        if cuts:
            uncut = [[ticks(app_at + a - first), ticks(app_at + b - first)] for a, b, _, _ in cuts]
            fj.call("ripple_delete_ranges", ranges=uncut)
        pieces = [c["id"] for t in fj.call("get_project")["project"]["tracks"] if t["id"] == screen
                  for c in t.get("clips", [])] or [clip]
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
        clip_start = app_at - CARD_OVERLAP  # trim_start above: clip time 0
        middle = (left + cw * ppp / 2, top + ch * ppp / 2)  # the cropped rect's centre
        for index, (beat, mark) in enumerate(zip(beats, marks)):
            focus = beat.get("focus")
            if not focus:
                continue
            if cuts:  # its zoom actions are placed in the uncut clip's own time
                raise RuntimeError(f"beat {beat['name']!r}: focus and a cut wait in one story")
            end = marks[index + focus.get("beats", 1) - 1]["end"]
            # A stroke's pointer between its press and release; the glide to its start is
            # logged after the step too, from wherever the last step left the pointer.
            stroked, stroke, pressed = [], False, False
            for entry in run_log:
                if not mark["start"] <= entry["t"] <= end:
                    continue
                if entry["kind"] == "step":
                    stroke, pressed = entry.get("action") == "stroke", False
                elif entry["kind"] in ("down", "up"):
                    pressed = stroke and entry["kind"] == "down"
                elif pressed and entry["kind"] == "move":
                    stroked.append(((entry["x"] - sx) * ppp, (entry["y"] - sy) * ppp))
            if not stroked:
                raise RuntimeError(f"beat {beat['name']!r} has a focus but no stroke")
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
            zooms["focus"] += 1

        # Cards and the explainer.
        graphic(cards, "dr-title", 0, intro, story["title"])
        graphic(cards, "dr-outro", outro_at, story["_outro_len"],
                {"next": story["outro"].get("next", "")})
        graphic(backdrop, "dr-backdrop", intro - CARD_OVERLAP, explain + CARD_OVERLAP * 2, {},
                fade_out=CARD_OVERLAP)
        for beat in story["explain"]:
            for overlay in beat.get("overlays", []):
                start = overlay.get("at", 0)
                seconds = overlay.get("duration", beat["_len"] - start)
                graphic(overlays, overlay["name"], intro + beat["_start"] + start, seconds,
                        overlay["props"])

        # Chips: the beat's own, and one for every menu the take chose. A menu step's `chip`
        # (props over the default label and text) says what a toggle did, since the item's
        # title is the same both ways. Each chip ends before the next begins.
        planned_chips = []
        for beat, mark in zip(beats, marks):
            if beat.get("chip"):
                label, text = beat["chip"]
                planned_chips.append((on_timeline(mark["start"]) + 0.15,
                                      mark["end"] - mark["start"] - 0.4,
                                      dict(CHIP, label=label, text=text)))
            menu_steps = [s for s in beat["steps"] if s.get("action") == "menu"]
            entries = [e for e in run_log if e["kind"] == "menu"
                       and mark["start"] <= e["t"] <= mark["end"]]
            for entry, step in zip(entries, menu_steps):
                props = dict(CHIP, label="MENU", text=" ▸ ".join(entry["path"]))
                props.update(step.get("chip", {}))
                planned_chips.append((on_timeline(entry["t"]) - 0.1, 3.0, props))
            # A key step's `chip` goes up as the key is pressed: a bare key such as D or ] has
            # no keycap in the cursor file (DV-4), so the chip names it and what it did.
            key_steps = [s for s in beat["steps"] if s.get("action") == "key"]
            presses = [e for e in run_log if e["kind"] == "key"
                       and mark["start"] <= e["t"] <= mark["end"]]
            for entry, step in zip(presses, key_steps):
                if step.get("chip"):
                    props = dict(CHIP, label="KEY")
                    props.update(step["chip"])
                    planned_chips.append((on_timeline(entry["t"]) - 0.1, 2.6, props))
        # A cut wait's chip says what was cut: `{seconds}` in its text is the measured wait.
        for a, b, waited, step in cuts:
            label, text = step["cut"].get("chip", ("WAIT", "{seconds:.0f} s shortened"))
            planned_chips.append((on_timeline(a) - 0.8, 2.6,
                                  dict(CHIP, label=label, text=text.format(seconds=waited))))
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
        fj.call("save_project")

        stills = out / "stills"
        shutil.rmtree(stills, ignore_errors=True)
        stills.mkdir()
        checks = [("title", 2.5), ("outro", outro_at + 2.5)]
        for i, beat in enumerate(story["explain"], 1):
            checks.append((f"explain{i}", intro + beat["_start"] + beat["_len"] * 0.8))
        for i, mark in enumerate(marks, 1):
            for share, suffix in ((0.5, "a"), (0.95, "b")):
                at = mark["start"] + (mark["end"] - mark["start"]) * share
                checks.append((f"beat{i:02d}{suffix}", on_timeline(at)))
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
    photo = VIDEOS / "photos" / story["photo"]
    if not photo.exists():
        raise SystemExit(f"{photo} is missing: the photos live outside the repository "
                         f"($DR_DEMO_VIDEOS, default ~/devel/doctored-videos)")
    beats = story["beats"](*photo_size(photo))
    out = VIDEOS / "out" / story["slug"]
    work = out / "work"
    (work / "takes").mkdir(parents=True, exist_ok=True)

    spec = options.voice or story.get("voice") or HOUSE_VOICE
    plan(story, beats, work, spec)
    log(f"voice {spec}; planned: intro {story['_intro_len']:.1f} s, explainer {story['_explain_len']:.1f} s, "
        f"{len(beats)} app beats of at least {sum(b['_floor'] for b in beats):.1f} s "
        f"(about {sum(b['_estimate'] for b in beats):.1f} s), outro {story['_outro_len']:.1f} s")
    if options.plan:
        for beat in beats:
            print(f"  {beat['name']}: voice {beat['_vo']:.1f} s, at least {beat['_floor']:.1f} s, "
                  f"about {beat['_estimate']:.1f} s")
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
        saved = record(story, beats, photo, work, options.idle, options.attempts)
        log(f"take {saved['attempt']}: history {saved['history']}; owner prefs changed: "
            f"{saved['owner_prefs_changed'] or 'none'}")
    report = {"take": {k: saved[k] for k in ("movie", "history", "attempt", "owner_prefs_changed")},
              "built": datetime.datetime.now().isoformat(timespec="seconds")}
    report.update(assemble(story, beats, saved, work, out))
    with open(out / "report.json", "w") as f:
        json.dump(report, f, indent=1, default=str)
    print(json.dumps(report, indent=1, default=str))


if __name__ == "__main__":
    main()
