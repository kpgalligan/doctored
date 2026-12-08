#!/usr/bin/env python3
"""One feature-video take: the demo driver's prototype (designs/demo-video-driver.md).

    python3 scripts/demo-video/take.py --photo <image> [--out <folder>] [--source display|window]

1. Starts a private Frame Job on a scratch socket (it records under this terminal's Screen
   Recording grant) and an owned Doctored with DR_DEMO_DRIVER=1 and the verification
   isolation folders, in the FOREGROUND: a take records an active window, so DR_BACKGROUND
   is left unset. The Doctored is a copy of the Release app (`make app` first;
   DR_VERIFY_APP names another) under its own bundle identifier, so the tool options the
   take changes are saved in a preferences domain of its own (`demo_copy`).
2. Waits until the Mac has had no keyboard or mouse input for --idle seconds, then opens
   the photo, sizes and fronts its window (demo_prepare) and fits the view.
3. Has Frame Job record the window's display (or the window alone with --source window)
   while demo_run picks the Brush from the rail, paints a stroke, chooses Filters > Blur >
   Gaussian Blur…, drags Radius, clicks Apply, then presses cmd+z and cmd+shift+z. Every
   reset of the HID idle clock during the take is reported with its time, never ignored.
4. Writes the run's log as a Frame Job cursor file beside the recording and attaches it,
   crops the clip to the window's content, plans zooms from the clicks, renders stills and
   exports an MP4.
5. Prints the three prototype checks and writes them to <out>/report.json: the run drove
   the UI (the history holds its edits), the recording shows the sheet (the stills, to be
   looked at), and Frame Job reads the made cursor file back (its clicks and shortcuts).

The window steals focus for about 20 seconds; nothing else on the Mac is touched. Like a
build.py take, it holds the take lock (`take_lock`) throughout.
"""

import argparse
import contextlib
import ctypes
import datetime
import fcntl
import json
import math
import os
import plistlib
import re
import subprocess
import sys
import shutil
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
sys.path.insert(0, str(HERE))

import app_under_test  # noqa: E402
import fjcursor  # noqa: E402
from framejob import FrameJob, ticks  # noqa: E402
from mcp_client import Client, remove_scratch, scratch_socket, wait_ready  # noqa: E402
from verification_isolation import preset_environment  # noqa: E402

CONTENT_W, CONTENT_H = 1280, 720  # the recorded content, 16:9, in points
CANVAS_W = 1920                   # Frame Job's default project canvas (1920 x 1080)


def export_settings(fps=30):
    """Frame Job export arguments for a 1080p movie: HEVC 10-bit, because 8-bit H.264 banded the
    backdrop's gradient (the owner's choice, 2026-12-05), at the export sheet's "Maximum" quality.
    Frame Job's sheet computes that tier as 0.193 bits per pixel per frame at 30 fps, times 1.5
    above 30.5 fps and 0.6 for HEVC, rounded to 100 kbps, with 320 kbps audio
    (ExportSheetOptions.QualityTier); the tool takes exact rates, so they are worked out here."""
    bits = 1920 * 1080 * 30 * 0.193 * (1.5 if fps > 30.5 else 1.0) * 0.6
    return {"preset": "hevc_10bit", "size": "1080p", "audio_bitrate": 320_000,
            "video_bitrate": max(100_000, round(bits / 100_000) * 100_000)}

_CG = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
_CG.CGEventSourceSecondsSinceLastEventType.restype = ctypes.c_double
_CG.CGEventSourceSecondsSinceLastEventType.argtypes = [ctypes.c_int32, ctypes.c_uint32]


def idle_seconds():
    """Seconds since the last HARDWARE input (the HID state, which the run's own events,
    posted inside Doctored, never reach)."""
    return _CG.CGEventSourceSecondsSinceLastEventType(1, 0xFFFFFFFF)


class _Point(ctypes.Structure):
    _fields_ = [("x", ctypes.c_double), ("y", ctypes.c_double)]


_CG.CGEventCreate.restype = ctypes.c_void_p
_CG.CGEventCreate.argtypes = [ctypes.c_void_p]
_CG.CGEventGetLocation.restype = _Point
_CG.CGEventGetLocation.argtypes = [ctypes.c_void_p]
_CF = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
_CF.CFRelease.argtypes = [ctypes.c_void_p]

# CGEventType numbers that reach the front app wherever the pointer is: every button's press,
# release and drag, keys, modifier changes and scrolls. A bare move (5) is judged by place.
_REACHING = (1, 2, 3, 4, 6, 7, 10, 11, 12, 22, 25, 26, 27)
_MOVED = 5


def pointer():
    """The real pointer's global point: top-left origin, y down, as the run logs its own."""
    event = _CG.CGEventCreate(None)
    try:
        point = _CG.CGEventGetLocation(event)
    finally:
        _CF.CFRelease(event)
    return point.x, point.y


def take_input_seconds(screen):
    """Seconds since the last hardware input that can spoil a take recorded on `screen` (its
    global frame, [x, y, w, h], as demo_prepare's `screen.frame` gives it): any key, press,
    release, drag or scroll, and a bare pointer move while the pointer is on that screen. A move
    elsewhere is not in the movie (the take records `cursor: separate`) and reaches no Doctored
    window. The Tilt-Shift takes (2026-12-06) were spoiled three times by a resting mouse on
    another display drifting a third of a point at a time, about 8 pt in 40 s."""
    seconds = min(_CG.CGEventSourceSecondsSinceLastEventType(1, t) for t in _REACHING)
    x, y = pointer()
    left, top, width, height = screen
    if left <= x < left + width and top <= y < top + height:
        seconds = min(seconds, _CG.CGEventSourceSecondsSinceLastEventType(1, _MOVED))
    return seconds


def log(*parts):
    print(time.strftime("%H:%M:%S"), *parts, flush=True)


# Photos and takes live outside the repository (build.py's docstring). The take lock guards
# the SCREEN, one per Mac, so it stays in the default folder whatever $DR_DEMO_VIDEOS says.
VIDEOS = Path(os.environ.get("DR_DEMO_VIDEOS", "~/devel/doctored-videos")).expanduser()
TAKE_LOCK = Path("~/devel/doctored-videos/.take.lock").expanduser()


@contextlib.contextmanager
def take_lock(waiting="another take or a build holds the screen; waiting for it to end"):
    """One take at a time on this Mac, and no build during one. A take owns the screen, and
    batches of videos run several build.py at once, so a take holds an exclusive lock on a
    file beside the videos and a second take waits for it. A build (`screen_lock.py make
    app`) takes the same lock, because a compile beside a take starves the recorder and
    drops frames from the movie."""
    TAKE_LOCK.parent.mkdir(parents=True, exist_ok=True)
    with open(TAKE_LOCK, "w") as held:
        try:
            fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            log(waiting)
            fcntl.flock(held, fcntl.LOCK_EX)
        yield


def steps(width, height):
    """The prototype's script, in the document's pixels."""
    wave = [[round(width * (0.2 + 0.6 * i / 32)),
             round(height * (0.58 + 0.1 * math.sin(i / 32 * 3 * math.pi)))] for i in range(33)]
    grow = [{"action": "key", "keys": "]", "settle": 0.08} for _ in range(2)]
    return [
        {"action": "wait", "seconds": 0.8},
        {"action": "click", "target": {"tool": "brush"}, "settle": 0.4},
        *grow,
        {"action": "stroke", "points": wave, "seconds": 1.8, "settle": 0.6},
        {"action": "menu", "path": ["Filters", "Blur", "Gaussian Blur…"], "settle": 0.9},
        {"action": "slide", "target": {"slider": "Radius (sigma):"}, "value": 9, "seconds": 1.1,
         "settle": 0.9},
        {"action": "click", "target": {"button": "Apply"}, "settle": 1.2},
        {"action": "key", "keys": "cmd+z", "settle": 1.1},
        {"action": "key", "keys": "cmd+shift+z", "settle": 1.4},
    ]


# The Release app by default: a Debug canvas draws about 0.2 s behind the events it has
# handled, so the pointer drawn from the log leads the paint; on Release they meet
# (designs/demo-video-driver.md, "Prototype take").
RELEASE_APP = REPO / "build" / "Build" / "Products" / "Release" / "Doctored.app"
DEMO_BUNDLE_ID = "com.kgalligan.Doctored.demo-video"
LSREGISTER = ("/System/Library/Frameworks/CoreServices.framework/Frameworks/"
              "LaunchServices.framework/Support/lsregister")


def demo_copy(folder, tag=None):
    """The app under test, copied (an APFS clone) under its own bundle identifier and
    signed ad hoc. A take changes tool options through the UI, as a person does (the `]`
    key saves a bigger brush), and the app writes them to its preferences domain, which no
    environment variable redirects (`CFFIXED_USER_HOME` moves the home folder but not
    cfprefsd's file, measured 2026-12-05). The copy's domain is the take's own: cleared
    before each take and deleted after it, so nothing reaches com.kgalligan.Doctored.

    A take's copy (no `tag`) is com.kgalligan.Doctored.demo-video. A background check passes
    a `tag` (letters, digits and hyphens: its own name and pid, say), and its copy gets
    com.kgalligan.Doctored.demo-video.<tag>, a domain of its own: with one identifier for every
    copy, an agent making or forgetting one deleted the preferences of another agent's live
    instance (batch 4, 2026-12-06)."""
    exe = Path(app_under_test.default_app_executable()) if os.environ.get("DR_VERIFY_APP") \
        else RELEASE_APP / "Contents" / "MacOS" / "Doctored"
    app_under_test.require_fresh_app(exe)
    if tag is not None and not re.fullmatch(r"[A-Za-z0-9-]{1,40}", str(tag)):
        raise ValueError(f"demo_copy tag {tag!r}: letters, digits and hyphens")
    identifier = DEMO_BUNDLE_ID if tag is None else f"{DEMO_BUNDLE_ID}.{tag}"
    bundle = exe.parents[2]
    copy = folder / bundle.name
    if subprocess.run(["cp", "-c", "-R", str(bundle), str(copy)]).returncode != 0:
        subprocess.run(["cp", "-R", str(bundle), str(copy)], check=True)
    subprocess.run(["plutil", "-replace", "CFBundleIdentifier", "-string", identifier,
                    str(copy / "Contents" / "Info.plist")], check=True)
    subprocess.run(["codesign", "--force", "--deep", "--sign", "-", str(copy)], check=True,
                   capture_output=True)
    subprocess.run(["defaults", "delete", identifier], capture_output=True)
    return copy, copy / "Contents" / "MacOS" / exe.name


def forget_demo_copy(copy):
    """Deletes the copy's own preferences domain (the identifier its Info.plist names; the
    take's, com.kgalligan.Doctored.demo-video, when `copy` is None or unreadable) and
    unregisters the copy from Launch Services. Never another copy's domain."""
    identifier = DEMO_BUNDLE_ID
    if copy is not None:
        try:
            with open(Path(copy) / "Contents" / "Info.plist", "rb") as f:
                named = plistlib.load(f).get("CFBundleIdentifier", "")
            if named == DEMO_BUNDLE_ID or named.startswith(DEMO_BUNDLE_ID + "."):
                identifier = named
        except (OSError, plistlib.InvalidFileException):
            pass
    subprocess.run(["defaults", "delete", identifier], capture_output=True)
    if copy is not None:
        subprocess.run([LSREGISTER, "-u", str(copy)], capture_output=True)


# The person's own Settings ▸ Cloud folder (CloudStore.swift), read only to lend a take a COPY
# of one provider's key file and consent; nothing is ever written there.
OWNER_CLOUD = Path("~/Library/Application Support/Doctored/Cloud").expanduser()
PROVIDER_BASE_URL = {"openai": "DR_OPENAI_BASE_URL", "gemini": "DR_GEMINI_BASE_URL",
                     "fal": "DR_FAL_BASE_URL"}


def lend_cloud(folder, providers):
    """Gives a take the cloud providers its story names (`"cloud": ["gemini"]`): each one's key
    file is copied, 0600, into the take's own cloud folder (`preset_environment`'s
    DR_CLOUD_DIR, inside the take's private folder), with a cloud.json holding only the
    person's consent for those providers and the MCP agent switch off. The key is copied file
    to file, never read into a log, an argument or the environment; `withdraw_cloud` deletes
    the copies. Answers the base-URL variables the take must NOT point at the dead port."""
    if not providers:
        return []
    with open(OWNER_CLOUD / "cloud.json") as f:
        consents = json.load(f).get("consents", {})
    cloud = Path(preset_environment(folder)["DR_CLOUD_DIR"])
    cloud.mkdir(mode=0o700, parents=True, exist_ok=True)
    lent = {}
    for provider in providers:
        source = OWNER_CLOUD / f"{provider}_api_key"
        if provider not in PROVIDER_BASE_URL or not source.exists() or provider not in consents:
            raise SystemExit(f"the story needs {provider}: save its key and accept its terms in "
                             "Doctored's Settings ▸ Cloud first")
        target = cloud / source.name
        descriptor = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with open(source, "rb") as reading, os.fdopen(descriptor, "wb") as writing:
            shutil.copyfileobj(reading, writing)
        lent[provider] = consents[provider]
    descriptor = os.open(cloud / "cloud.json", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w") as f:
        json.dump({"consents": lent, "agent_cloud_tools": False}, f)
    return [PROVIDER_BASE_URL[p] for p in providers]


def withdraw_cloud(folder):
    """Deletes every key file and the cloud.json `lend_cloud` put in the take's folder."""
    cloud = Path(preset_environment(folder)["DR_CLOUD_DIR"])
    for path in list(cloud.glob("*_api_key")) + [cloud / "cloud.json"]:
        path.unlink(missing_ok=True)


# The person's own Assistant key file (APIKeyStore in app/Sources/Assistant.swift). A story with
# `"assistant": True` launches its take WITHOUT the dummy ANTHROPIC_API_KEY, so the app resolves
# this file itself; this script only checks that it exists and never opens, copies or moves it.
OWNER_ASSISTANT_KEY = Path("~/Library/Application Support/Doctored/anthropic_api_key").expanduser()
# Claude Opus 5.5's rates in USD per million tokens (the Assistant's default model), for
# `assistant_usage`: input, a 5-minute cache write, a cache read and output.
ASSISTANT_RATES = {"input": 4.0, "cache_write": 5.0, "cache_read": 0.20, "output": 20.0}
USAGE_LINE = re.compile(r"doctored-agent: usage input=(\d+) cache_read=(\d+) cache_write=(\d+) "
                        r"output=(\d+)(?: iterations=\d+ input=(\d+) cache_read=(\d+) "
                        r"cache_write=(\d+) output=(\d+))?")


def require_assistant_key():
    """Fails before the voicing when the person has saved no Assistant key: without the file the
    app would fall back to its legacy keychain read, whose prompt would hold the take."""
    if not OWNER_ASSISTANT_KEY.exists():
        raise SystemExit("the story needs the Assistant: save an Anthropic key in Doctored's "
                         "Assistant ▸ Chat Settings first")


def assistant_usage(log_path):
    """What the Assistant's requests in a Doctored log cost: the helper writes one
    `doctored-agent: usage …` line per response (`ContextUsage.usageLine`), each priced at
    ASSISTANT_RATES, as the larger of its top-level counts and its iterations' sums (the
    top level covers only the attempt that produced the reply). Answers {requests, input,
    cache_write, cache_read, output, usd}."""
    total = {"requests": 0, "input": 0, "cache_write": 0, "cache_read": 0, "output": 0, "usd": 0.0}
    if not Path(log_path).exists():
        return total
    for line in Path(log_path).read_text(errors="replace").splitlines():
        match = USAGE_LINE.search(line)
        if not match:
            continue
        numbers = [int(n) if n is not None else None for n in match.groups()]
        top = dict(zip(("input", "cache_read", "cache_write", "output"), numbers[:4]))
        counts = top
        if numbers[4] is not None:
            summed = dict(zip(("input", "cache_read", "cache_write", "output"), numbers[4:]))
            counts = summed if _price(summed) > _price(top) else top
        total["requests"] += 1
        for key, value in counts.items():
            total[key] += value
        total["usd"] += _price(counts)
    total["usd"] = round(total["usd"], 4)
    return total


def _price(counts):
    """USD for one response's token counts at ASSISTANT_RATES."""
    return sum(counts[k] * ASSISTANT_RATES[k] for k in counts) / 1e6


def models_store():
    """The read-only model store a story with `"models": True` runs on: every catalogue model,
    downloaded, verified and accepted (acceptances.json), and the sky library, which is the
    store's `doctored--sky-library` asset entry (SkyLibrary.swift reads it through
    ModelStore), so DR_MODELS_DIR alone reaches both. DR_SKIES_DIR is the person's OWN skies,
    a preference library the app writes, so it stays in the take's private folder. The app
    writes to the store only to accept a licence, download or delete a model, which no take
    does. $DR_DEMO_MODELS names another store (default $DR_DEMO_VIDEOS/models)."""
    store = Path(os.environ.get("DR_DEMO_MODELS", VIDEOS / "models")).expanduser()
    if not (store / "acceptances.json").exists():
        raise SystemExit(f"{store} holds no model store (acceptances.json): the story needs "
                         "the catalogue's models")
    return store


def store_state(store):
    """Every file under the model store with its size and modification time, so a take can
    show it changed nothing there (build.py's `models_store_changed`)."""
    return {str(p.relative_to(store)): (s.st_size, s.st_mtime_ns)
            for p in sorted(store.rglob("*")) if (s := p.lstat()) and not p.is_dir()}


def exports_folder(folder):
    """The take's own folder for what its save panels write (DR_DEMO_SAVE_FOLDER): inside the
    take's private folder, so it goes when the take does."""
    return Path(folder) / "Exports"


def launch_doctored(folder, exe, live=(), working_limit=2 << 30, models=False, alerts="record",
                    background=False, log_name="doctored.log", assistant=False):
    """Launches the take's Doctored. `live` names the base-URL variables `lend_cloud`
    answered: those providers are reached for real, every other one stays on the dead port.
    `working_limit` is the pinned working limit in bytes: the 2 GiB test reference by default,
    which refuses a 48-megapixel RAW develop, so a story may name another (`working_limit_gib`;
    RAW Develop's is 8, the automatic limit of a 16 GB Mac). `models` (a story's `"models":
    True`) points the app's model store, sky library included, at `models_store()` instead of
    the empty one in the take's folder. `alerts` "show" (a story's `"alerts": "show"`) leaves
    DR_AUTOMATION_ALERTS out, so an NSAlert shows and waits for the run's own click, as
    Snapshots' New… name question does for a person; DR_BACKGROUND is popped either way, so
    nothing answers it. The take closes its document with `discard_changes` and ends the app
    with SIGTERM, so no close review can hold the teardown. `background` (the earlier session
    `seed_recovery` runs beside the take's instance) sets DR_BACKGROUND=1 and keeps recorded
    alerts, and `log_name` is its log in the take's folder. `assistant` (a story's
    `"assistant": True`) leaves ANTHROPIC_API_KEY out, and any Assistant helper, base-URL or
    key-folder override (`preset_environment`'s DR_ASSISTANT_BASE_URL and DR_ASSISTANT_DIR
    among them), so the app resolves the person's own saved key (OWNER_ASSISTANT_KEY) and its
    bundled helper calls the Anthropic API directly: the key never passes through this script.
    The helper's per-response usage lines land in the log (`assistant_usage`)."""
    socket = scratch_socket()
    # A save panel the app opens with no folder of its own (Export…) starts in the take's
    # Exports folder (`DemoDriver.saveDirectory`), never in the person's Documents.
    exports_folder(folder).mkdir(exist_ok=True)
    env = dict(os.environ, DR_DEMO_DRIVER="1", DR_AGENT_SOCKET=str(socket),
               ANTHROPIC_API_KEY="dummy", DR_WORKING_LIMIT_BYTES=str(working_limit),
               DR_AUTOMATION_ALERTS="record", DR_EDR_HEADROOM="1",
               DR_ACTIONS_DIR=str(folder / "actions"), DR_RECOVERY_DIR=str(folder / "recovery"),
               DR_PASTEBOARD_NAME="doctored-demo-video",
               DR_DEMO_SAVE_FOLDER=str(exports_folder(folder)), **preset_environment(folder))
    if models:
        env["DR_MODELS_DIR"] = str(models_store())
    env.pop("DR_BACKGROUND", None)
    if background:
        env["DR_BACKGROUND"] = "1"
    elif alerts == "show":
        env.pop("DR_AUTOMATION_ALERTS", None)
    for name in live:
        env.pop(name, None)
    if assistant:
        for name in ("ANTHROPIC_API_KEY", "DR_ASSISTANT_BASE_URL", "DR_ASSISTANT_HELPER",
                     "DR_ASSISTANT_DIR"):
            env.pop(name, None)
    out = open(folder / log_name, "w")
    app = subprocess.Popen([str(exe), "-ApplePersistenceIgnoreState", "YES"], env=env,
                           stdout=out, stderr=subprocess.STDOUT)
    client = Client(socket, timeout=120)
    wait_ready(client, app, 60, str(folder / log_name))
    return app, client, socket


def seed_recovery(folder, exe, opens, calls, checkpoint="auto", timeout=75, live=(),
                  working_limit=2 << 30, models=False):
    """An earlier session that quits unexpectedly and leaves a real recovery copy (a story's
    `unsaved_session`, DV-23). A second Doctored of the take's own copy, in the BACKGROUND and on
    the take's private folders (so the same recovery folder), opens `opens`, makes `calls`
    ([(tool, arguments)], each with its document_id), waits until its automatic copy is written
    (`checkpoint` "auto": the interval, about 30 s) or writes one at once ("now", Save Recovery
    Now's twin, `write_recovery`), and is then killed with SIGKILL, which closes nothing: a
    normal close or a clean save removes the copy, and a live instance's lease keeps it off the
    list. The take's own instance lists it (`RecoveryStore.discover` reads the folder at each
    call and skips leased copies). Answers the copy's status (its recovery id when listed)."""
    app, client, socket = launch_doctored(folder, exe, live, working_limit, models=models,
                                          background=True, log_name="doctored-unsaved.log")
    try:
        document = client.call("open_document", path=str(opens))["document"]["id"]
        for tool, arguments in calls:
            client.call(tool, document_id=document, **arguments)
        if checkpoint == "now":
            client.call("write_recovery", document_id=document)
        elif checkpoint != "auto":
            raise ValueError(f"unsaved_session checkpoint {checkpoint!r}: \"auto\" or \"now\"")
        deadline = time.monotonic() + timeout
        while True:
            status = client.call("get_recovery_status", document_id=document)["document"]
            if status.get("state") == "protected" and not status.get("pending"):
                return status
            if time.monotonic() > deadline:
                raise RuntimeError(f"the unsaved session's recovery copy was not written within "
                                   f"{timeout} s: {status}")
            time.sleep(0.5)
    finally:
        app.kill()  # SIGKILL: the unexpected quit, which leaves the copy behind
        try:
            app.wait(timeout=15)
        finally:
            remove_scratch(socket)


def prepare(client, document, size=(CONTENT_W, CONTENT_H), origin=None):
    """Sizes and fronts the window, then waits until the app is active and the window key.
    `size` is the content in points, 16:9 (DV-6): 1280 x 720 unless a story names a larger
    one for a card that does not fit (`content`; RAW Develop's is 1600 x 900), or a taller one
    for a sheet the widest 16:9 window cannot hold, which the cut pillarboxes (HDR Toning's).
    `origin` puts the content's top-left corner at that global point instead of centring the
    window (a story's terminal beside it, DV-25)."""
    placed = {} if origin is None else {"x": origin[0], "y": origin[1]}
    for _ in range(25):
        window = client.call("demo_prepare", document_id=document, width=size[0],
                             height=size[1], **placed)
        if window["active"] and window["key"]:
            return window
        time.sleep(0.2)
    raise RuntimeError(f"the window did not become key in an active app: {window}")


def record_take(fj, client, document, window, script, source, work):
    estimate = 3.0 + sum(s.get("seconds", 0) + s.get("settle", 0.3) + 0.8 for s in script)
    seconds = math.ceil(estimate + 2.5)
    where = {"window": window["window_number"]} if source == "window" else {
        "display": 0 if window["screen"]["frame"][:2] == [0, 0] else 1}
    log(f"recording {seconds} s of the {source} {where}")
    resets, sampling = [], [True]

    def sample():  # when hardware input (or a user-activity assertion) reset the idle clock
        start, previous = time.monotonic(), idle_seconds()
        while sampling[0]:
            time.sleep(0.1)
            now = idle_seconds()
            if now < previous - 0.05:
                resets.append(round(time.monotonic() - start, 1))
            previous = now

    sampler = threading.Thread(target=sample)
    sampler.start()
    recording = fj.call_async("record_screen", seconds=seconds, size="best", rate=60,
                              system_audio=False, show_clicks=True, path=str(work / "takes"),
                              **where)
    time.sleep(2.0)
    run = client.call("demo_run", document_id=document, steps=script)
    while True:
        status = client.call("demo_status", run=run["run"])
        if status["state"] != "running":
            break
        time.sleep(0.2)
    log(f"run {status['state']}: {len(status['log'])} log entries"
        + (f" — {status['failure']}" if status.get("failure") else ""))
    recording.join()
    sampling[0] = False
    sampler.join()
    if isinstance(recording.result, Exception):
        raise recording.result
    return status, recording.result, resets


def assemble(fj, take, status, window, prepared_screen, out):
    segment = take["segments"][0]
    base_cursor = segment.get("cursor_path")
    if not base_cursor:
        raise RuntimeError(f"Frame Job wrote no cursor file: {segment.get('cursor_problem')}")
    with open(base_cursor) as f:
        geometry = json.load(f)
    if geometry.get("display_id") not in (None, prepared_screen.get("display_id")) \
            and geometry.get("source") == "display":
        raise RuntimeError(f"recorded display {geometry['display_id']}, but the window is on "
                           f"display {prepared_screen.get('display_id')}")
    made = str(Path(base_cursor).with_suffix(".demo.fjcursor"))
    landed = fjcursor.from_run(base_cursor, status["log"], made)
    fj.call("set_media_cursor", media=take["media"], cursor={"path": made, "in_picture": False})

    # Crop the clip to the window's content: global points to the movie's pixels.
    sx, sy, sw, _ = (v / 100 for v in geometry["source_frame"])
    ppp = geometry["movie_size"][0] / sw
    cx, cy, cw, ch = window["content"]
    left, top = (cx - sx) * ppp, (cy - sy) * ppp
    right = geometry["movie_size"][0] - left - cw * ppp
    bottom = geometry["movie_size"][1] - top - ch * ppp
    scale = CANVAS_W / (cw * ppp)
    clip = take["clip"]
    fj.call("set_video", clips=[clip], patch={
        "scale": scale, "x": -(left - right) / 2 * scale, "y": -(top - bottom) / 2 * scale,
        "crop": {"l": round(left), "t": round(top), "r": round(right), "b": round(bottom)},
        "cursor": {"style": "arrow", "clicks": "ripple", "smoothing": 0.3}})
    zooms = fj.call("auto_zoom", clip=clip)
    events = fj.call("get_cursor_events", clip=clip)

    # Stills at the moments the prototype has to show, in timeline time (the clip sits at 0).
    anchor = geometry["anchor_host_us"] / 1e6
    marks = {}
    for entry in status["log"]:
        if entry["kind"] == "step":
            marks.setdefault(entry["action"] + str(entry["index"]), entry["t"] - anchor)
    stills = out / "stills"
    stills.mkdir(exist_ok=True)
    wanted = []
    for name, at in marks.items():
        offset = {"stroke": 1.4, "menu": 0.9, "slide": 1.6, "click": 0.9, "key": 0.8}.get(
            name.rstrip("0123456789"), None)
        if offset is not None:
            wanted.append((name, at + offset))
    for name, at in wanted:
        fj.call("render_frame", t=ticks(max(at, 0)), path=str(stills / f"{name}.png"),
                max_width=1920)
    fj.call("save_project")
    movie = out / "take.mp4"
    job = fj.call("export", path=str(movie), **export_settings())
    while True:
        state = fj.call("export_status", export_id=job["export_id"])
        if state.get("status") in ("done", "failed", "cancelled"):
            break
        time.sleep(0.5)
    return {"cursor_file": made, "landed": landed, "zooms": zooms, "export": state,
            "frame_job_clicks": sum(1 for c in events.get("clicks", []) if c["down"] == 1),
            "frame_job_shortcuts": [s["keys"] for s in events.get("shortcuts", [])],
            "stills": sorted(str(p) for p in stills.glob("*.png"))}


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--photo", required=True, help="the image the take opens")
    parser.add_argument("--out", help="output folder (default build/demo-video/<time>)")
    parser.add_argument("--source", choices=("display", "window"), default="display")
    parser.add_argument("--idle", type=float, default=5.0,
                        help="seconds without input to wait for before the take")
    options = parser.parse_args()
    with take_lock():  # a standalone take owns the screen too
        run(options)


def run(options):
    """The prototype take (the module docstring), run under the take lock."""
    stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
    out = Path(options.out or REPO / "build" / "demo-video" / stamp).resolve()
    work = out / "work"
    (work / "takes").mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="demo-video-"))

    fj = app = socket = copy = None
    try:
        copy, exe = demo_copy(folder)
        fj = FrameJob(work / "framejob.log")
        fj.call("new_project", path=str(work / "take.framejob"))
        app, client, socket = launch_doctored(folder, exe)
        log(f"waiting for {options.idle:.0f} s without input")
        while idle_seconds() < options.idle:
            time.sleep(0.25)
        opened = client.call("open_document", path=str(Path(options.photo).resolve()))
        document = opened["document"]["id"]
        size = (opened["document"]["width"], opened["document"]["height"])
        window = prepare(client, document)
        client.call("set_view", document_id=document, fit=True)
        time.sleep(0.6)
        log("window", json.dumps(window))
        status, take, resets = record_take(fj, client, document, window, steps(*size),
                                           options.source, work)
        history = client.call("list_history", document_id=document)
        names = [s["name"] for s in history["states"]]
        lags = sorted(e["t"] - e["posted"] for e in status["log"] if "posted" in e)
        report = {"run": {k: v for k, v in status.items() if k != "log"},
                  "dispatch_lag_seconds": {
                      "events": len(lags), "median": round(lags[len(lags) // 2], 3) if lags else None,
                      "max": round(lags[-1], 3) if lags else None},
                  "history": names, "history_cursor": history["cursor"],
                  "idle_resets_seconds_into_take": resets, "recording": take["path"],
                  "source": options.source}
        if status["state"] == "done":
            report.update(assemble(fj, take, status, window, window.get("screen", {}), out))
        with open(out / "run-log.json", "w") as f:
            json.dump(status["log"], f)
        with open(out / "report.json", "w") as f:
            json.dump(report, f, indent=1, default=str)
        print(json.dumps(report, indent=1, default=str))
    finally:
        if app is not None:
            app.terminate()
            try:
                app.wait(timeout=15)
            except subprocess.TimeoutExpired:
                app.kill()
        remove_scratch(socket)
        if fj is not None:
            fj.stop()
        forget_demo_copy(copy)
        if (folder / "doctored.log").exists():
            shutil.copy(folder / "doctored.log", work / "doctored.log")
        shutil.rmtree(folder, ignore_errors=True)


if __name__ == "__main__":
    main()
