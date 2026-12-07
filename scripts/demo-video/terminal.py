"""Claude Code in a terminal beside the take's Doctored, for a video of an MCP client (DV-25).

A story's `terminal` key (stories/ai_agents_mcp.py) makes build.py record Doctored's window
and a Ghostty window beside it, left of it in one 16:9 region, while Claude Code, the
`claude` CLI, runs interactively in the terminal and edits the take's own document through
the bundled doctored-mcp helper. Everything here is the builder's, outside the app:

- **A private tmux server** (`tmux -L dr-demo-video`, its own socket name, so the person's
  own tmux server is never touched) runs `claude` in a fresh empty folder under $TMPDIR with
  a scratch environment (`env -i`): `--restricted` (no shell tools, no user, project or local
  settings files), `--strict-mcp-config` with one server, "doctored", whose command is the
  TAKE's copy's `Contents/Helpers/doctored-mcp` and whose `DR_AGENT_SOCKET` is the take's
  scratch socket, so the helper reaches the take's instance and nothing else;
  `--permission-mode dontAsk` with `mcp__doctored` allowed, so no permission prompt holds a
  take; the file-writing tools disallowed. `IS_DEMO=1` keeps the account's email and
  organisation out of the start banner and `CLAUDE_CODE_HIDE_CWD=1` the folder.
- **A pre-roll before the recording.** The banner still names the plan, and the first
  request of a session shows a usage notice under the spinner. So each session sends one
  throwaway request ("Reply with the single word ready.") and then `/clear`, before anything
  is recorded: the screen then holds the banner and a `❯ /clear` line in its top rows, and
  the take records the terminal from the row below them (`hidden_rows`), so neither is in
  the movie. `start` checks the rows it shows for account text before it hands over.
- **A Ghostty of its own** (`open -na Ghostty.app` with `--config-default-files=false`: no
  person's config, theme or keys), sized in cells and placed by its own flags, its titlebar
  hidden, attached to the tmux session with `-e`. Ghostty sizes a new window as
  cols x cell + 4 x padding and fits floor((width - 2 x padding) / cell) columns into it
  (measured 2026-12-07 at 15 pt: cells 9 x 20 pt), so `layout` asks for the cells that give
  the wanted grid, and `show` checks the window and the tmux client against it. The window
  reaches past the recorded region on its left, top and bottom and under Doctored's left
  edge, so none of its rounded corners is recorded. The tmux session is made at the
  client's size, so attaching resizes nothing (a resize repaints the banner).
- **Typing and waiting.** `type` sends one character at a time (`send-keys -l`) at a human
  rate; nothing reaches the person's keyboard or pointer. `wait_turn` waits until Claude
  Code shows "esc to interrupt" (the turn started) and then until it has been gone 1.2 s.
- Everything ends in `stop`: the Ghostty this module launched (its own PID, found as the one
  new `ghostty` process) gets SIGTERM, the private tmux server is killed, and
  `claude purge` removes the scratch folder's transcript and its entry in Claude Code's
  config. The person's own terminals, tmux server and Claude Code settings are never touched.
"""

import ctypes
import getpass
import json
import os
import re
import shutil
import signal
import subprocess
import tempfile
import time
from pathlib import Path

TMUX = "/opt/homebrew/bin/tmux"
SERVER = "dr-demo-video"  # tmux -L: a server of its own, never the person's
SESSION = "claude"
GHOSTTY = Path("/Applications/Ghostty.app")
CLAUDE = Path("~/.local/bin/claude").expanduser()
BUSY = "esc to interrupt"  # Claude Code's status line while a turn runs
DONE = re.compile(r" for (?:\d+m )?\d+s · done ")  # the line a finished turn leaves ("✻ Brewed for 7s · done 3:09 PM")
PREROLL = "Reply with the single word ready."
# Text no recorded row may hold: account, plan and usage lines, an email, a home path.
PRIVATE = re.compile(r"weekly|limit|resets|Ultra|Claude Max|Claude Pro|organi[sz]ation|"
                     r"[\w.+-]+@[\w-]+\.\w|/Users/", re.IGNORECASE)


def log(*parts):
    print(time.strftime("%H:%M:%S"), "terminal:", *parts, flush=True)


# ------------------------------------------------------------------ geometry

_CG = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
_CF = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")


class _Rect(ctypes.Structure):
    _fields_ = [("x", ctypes.c_double), ("y", ctypes.c_double),
                ("w", ctypes.c_double), ("h", ctypes.c_double)]


_CG.CGMainDisplayID.restype = ctypes.c_uint32
_CG.CGDisplayBounds.restype = _Rect
_CG.CGDisplayBounds.argtypes = [ctypes.c_uint32]
_CG.CGWindowListCopyWindowInfo.restype = ctypes.c_void_p
_CG.CGWindowListCopyWindowInfo.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
_CG.CGRectMakeWithDictionaryRepresentation.restype = ctypes.c_bool
_CG.CGRectMakeWithDictionaryRepresentation.argtypes = [ctypes.c_void_p, ctypes.POINTER(_Rect)]
_CF.CFArrayGetCount.restype = ctypes.c_long
_CF.CFArrayGetCount.argtypes = [ctypes.c_void_p]
_CF.CFArrayGetValueAtIndex.restype = ctypes.c_void_p
_CF.CFArrayGetValueAtIndex.argtypes = [ctypes.c_void_p, ctypes.c_long]
_CF.CFDictionaryGetValue.restype = ctypes.c_void_p
_CF.CFDictionaryGetValue.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
_CF.CFStringCreateWithCString.restype = ctypes.c_void_p
_CF.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
_CF.CFNumberGetValue.restype = ctypes.c_bool
_CF.CFNumberGetValue.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p]
_CF.CFRelease.argtypes = [ctypes.c_void_p]


def main_display():
    """The main display's bounds in global points: [x, y, width, height]."""
    rect = _CG.CGDisplayBounds(_CG.CGMainDisplayID())
    return [rect.x, rect.y, rect.w, rect.h]


_CF.CFStringGetCString.restype = ctypes.c_bool
_CF.CFStringGetCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_long, ctypes.c_uint32]


def screen_windows():
    """Every on-screen window, front to back: {pid, owner, layer, bounds} with bounds in global
    points (top-left origin, y down). Bounds, layers and owners need no Screen Recording
    grant; window titles would, and are not read."""
    names = ("kCGWindowOwnerPID", "kCGWindowLayer", "kCGWindowBounds", "kCGWindowOwnerName")
    keys = {name: _CF.CFStringCreateWithCString(None, name.encode(), 0x08000100) for name in names}
    found = []
    info = _CG.CGWindowListCopyWindowInfo(1, 0)  # kCGWindowListOptionOnScreenOnly
    try:
        for i in range(_CF.CFArrayGetCount(info)):
            entry = _CF.CFArrayGetValueAtIndex(info, i)
            numbers = {}
            for name in ("kCGWindowOwnerPID", "kCGWindowLayer"):
                value = ctypes.c_long(0)
                _CF.CFNumberGetValue(_CF.CFDictionaryGetValue(entry, keys[name]), 4,
                                     ctypes.byref(value))  # kCFNumberLongType
                numbers[name] = value.value
            rect = _Rect()
            if not _CG.CGRectMakeWithDictionaryRepresentation(
                    _CF.CFDictionaryGetValue(entry, keys["kCGWindowBounds"]), ctypes.byref(rect)):
                continue
            owner, text = _CF.CFDictionaryGetValue(entry, keys["kCGWindowOwnerName"]), ""
            buffer = ctypes.create_string_buffer(256)
            if owner and _CF.CFStringGetCString(owner, buffer, 256, 0x08000100):
                text = buffer.value.decode(errors="replace")
            found.append({"pid": numbers["kCGWindowOwnerPID"], "owner": text,
                          "layer": numbers["kCGWindowLayer"],
                          "bounds": [rect.x, rect.y, rect.w, rect.h]})
    finally:
        _CF.CFRelease(info)
        for key in keys.values():
            _CF.CFRelease(key)
    return found


def windows_of(pid):
    """The on-screen, layer-0 windows of process `pid`: their bounds."""
    return [w["bounds"] for w in screen_windows() if w["pid"] == pid and w["layer"] == 0]


def menu_bar_bottom(screen):
    """The menu bar's height on the main display: the main-menu-level window (24) across its
    top; 25 pt when there is none (a hidden menu bar shows none)."""
    bars = [w["bounds"] for w in screen_windows() if w["layer"] == 24
            and w["bounds"][1] == screen[1] and w["bounds"][2] >= screen[2] - 1]
    return max((b[1] + b[3] for b in bars), default=screen[1] + 25)


def overlaps(a, b):
    return a[0] < b[0] + b[2] and b[0] < a[0] + a[2] and a[1] < b[1] + b[3] and b[1] < a[1] + a[3]


def floating_over(rect, own_pids=()):
    """Other apps' windows that float over ordinary windows (layers 1…23: a picture-in-picture
    player, a floating utility; not the menu bar, the Dock or the system's overlays) and reach
    into `rect`. An app the take activates still sits under these, so one in the recorded
    rectangle is in the movie: the first MCP take showed a media player's floating window
    over the region's foot."""
    return [w for w in screen_windows() if 0 < w["layer"] < 24 and w["pid"] not in own_pids
            and w["owner"] != "Dock" and overlaps(w["bounds"], rect)]


def layout(spec, screen, top, own_pids=()):
    """Where everything goes, from the story's `terminal` spec, the main display's bounds and
    the visible area's top (the menu bar's height: where Ghostty puts a window at y 0):

    - `region`, the recorded rectangle [x, y, w, h] in global points (`spec["region"]`'s
      size, centred across the display), the terminal on its left `spec["width"]` points and
      Doctored's content on the rest (`content_origin`, `content_size`);
    - Ghostty's grid (`cols`, `rows`), the cells and padding asked for, and the window that
      should result (`frame`). The grid's first `hidden_rows` rows sit above the region (the
      banner and the pre-roll's `/clear`), its last row 4 pt above the region's foot. The
      grid's size does not depend on `top`, so the session can be made before Ghostty shows
      where the visible area starts."""
    cell_w, cell_h = spec.get("cell", (9.0, 20.0))
    pad_x, pad_y = spec.get("padding", (28, 8))
    margin = spec.get("margin", 16)  # how far the window reaches past the region's left edge
    width, height = spec["region"]
    hidden = spec.get("hidden_rows", 7)
    y = top + pad_y + hidden * cell_h + 4
    # Centred across the display, or else as far left or right as another app's floating
    # window (a player kept on top) allows: it would be recorded over the region.
    centred = round(screen[0] + (screen[2] - width) / 2)
    candidates = [centred, round(screen[0] + margin + 8),
                  round(screen[0] + screen[2] - width - 8)]
    x = next((c for c in candidates
              if not floating_over([c, y, width, height], own_pids)
              and not floating_over([c - margin, top, spec["width"] + 2 * margin,
                                     y + height + 24 - top], own_pids)), centred)
    region = [x, y, width, height]
    rows = int((y + height - 4 - top - pad_y) // cell_h)
    term_w = spec["width"]
    window_w_wanted = term_w + 2 * margin
    cols_asked = int((window_w_wanted - 4 * pad_x) // cell_w)
    rows_asked = rows - int((2 * pad_y) // cell_h)
    frame = [x - margin, top, cols_asked * cell_w + 4 * pad_x, rows_asked * cell_h + 4 * pad_y]
    cols = int((frame[2] - 2 * pad_x) // cell_w)
    grid_left = frame[0] + pad_x
    if grid_left + cols * cell_w > x + term_w - 4:
        raise RuntimeError(f"the terminal's grid ({cols} columns) reaches under Doctored")
    if frame[1] + frame[3] < y + height + 8:
        raise RuntimeError("the terminal window ends inside the recorded region")
    return {"region": region, "content_origin": [x + term_w, y],
            "content_size": [width - term_w, height], "cols": cols, "rows": rows,
            "cols_asked": cols_asked, "rows_asked": rows_asked, "frame": frame,
            "grid_origin": [grid_left, top + pad_y], "cell": [cell_w, cell_h],
            "padding": [pad_x, pad_y], "hidden_rows": hidden}


# ------------------------------------------------------------------ the session

class Terminal:
    """One Claude Code session in the private tmux server, and the Ghostty showing it."""

    def __init__(self, spec, helper, socket, work):
        self.spec, self.helper, self.socket, self.work = spec, Path(helper), str(socket), Path(work)
        self.cwd = None
        self.ghostty = None
        self.screen = main_display()
        # The grid and the window's size; `show` fixes the region's top once Ghostty has
        # shown where the visible area starts.
        self.geometry = layout(spec, self.screen, menu_bar_bottom(self.screen))

    def tmux(self, *args, capture=False, check=True):
        return subprocess.run([TMUX, "-L", SERVER, *args], capture_output=capture, text=True,
                              check=check)

    def capture(self):
        return self.tmux("capture-pane", "-p", "-t", SESSION, capture=True).stdout

    def rows(self):
        return self.capture().split("\n")

    def start(self):
        """A fresh session at the grid's size, pre-rolled: one throwaway request and /clear,
        so the usage notice of a session's first request is never recorded. Raises when the
        rows the take records show account text."""
        self.stop()  # a leftover server from a failed attempt
        geometry = self.geometry
        self.cwd = tempfile.mkdtemp(prefix="photos-")  # $TMPDIR: /var/folders/…, no user name
        config = self.work / "terminal-mcp.json"
        config.write_text(json.dumps({"mcpServers": {"doctored": {
            "command": str(self.helper), "args": [], "env": {"DR_AGENT_SOCKET": self.socket}}}}))
        env = {"HOME": str(Path.home()), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
               "LANG": "en_US.UTF-8", "TERM": "xterm-256color", "COLORTERM": "truecolor",
               "TMPDIR": os.environ.get("TMPDIR", "/tmp"), "USER": getpass.getuser(),
               "DR_AGENT_SOCKET": self.socket, "IS_DEMO": "1", "CLAUDE_CODE_HIDE_CWD": "1"}
        if os.environ.get("CLAUDE_CONFIG_DIR"):  # the account Claude Code signs in with
            env["CLAUDE_CONFIG_DIR"] = os.environ["CLAUDE_CONFIG_DIR"]
        # The story's own arguments are options (`--append-system-prompt …`), never a prompt.
        command = [str(CLAUDE), "--restricted", "--strict-mcp-config", "--mcp-config", str(config),
                   "--permission-mode", "dontAsk", "--allowedTools", "mcp__doctored",
                   "--disallowedTools", "Write,Edit,NotebookEdit",
                   *self.spec.get("claude_args", ())]
        subprocess.run(["/usr/bin/env", "-i", *[f"{k}={v}" for k, v in env.items()],
                        TMUX, "-L", SERVER, "-f", "/dev/null", "new-session", "-d", "-s", SESSION,
                        "-x", str(geometry["cols"]), "-y", str(geometry["rows"]), "-c", self.cwd,
                        *command], check=True)
        # No status line: tmux's would show the host name and the clock.
        self.tmux("set-option", "-g", "status", "off")
        self.tmux("set-option", "-g", "window-size", "manual")
        self.until(lambda text: "don't ask on" in text, 45, "Claude Code's prompt")
        self.type(PREROLL, rate=40)
        self.key("Enter")
        self.wait_turn(timeout=90)
        self.type("/clear", rate=40)
        time.sleep(0.4)
        self.key("Enter")
        self.until(lambda text: "❯ /clear" in text and BUSY not in text, 20, "/clear")
        # The usage notice can come up a few seconds after /clear and stays about ten.
        time.sleep(3)
        self.until_clean(45)
        log(f"session ready in {self.cwd}: {geometry['cols']} x {geometry['rows']}")

    def until_clean(self, timeout):
        """Waits until the banner and `/clear` sit above the recorded rows and no recorded row
        holds account text (the first request's usage notice fades after about ten seconds)."""
        hidden = self.geometry["hidden_rows"]

        def clean(_):
            rows = self.rows()
            return (len(rows) >= hidden and "❯ /clear" in rows[hidden - 1]
                    and not any(PRIVATE.search(row) for row in rows[hidden:]))
        self.until(clean, timeout, "a clear screen (the banner and /clear above the recorded "
                   "rows, no account text below)")

    def until(self, test, timeout, what):
        began = time.monotonic()
        while time.monotonic() - began < timeout:
            text = self.capture()
            if test(text):
                return text
            time.sleep(0.25)
        (self.work / "terminal-last-screen.txt").write_text(self.capture())
        raise RuntimeError(f"the terminal never showed {what} in {timeout} s "
                           f"(work/terminal-last-screen.txt)")

    def type(self, text, rate=14.0):
        """`text`, one character at a time at `rate` a second (no Return)."""
        for ch in text:
            self.tmux("send-keys", "-t", SESSION, "-l", ch)
            time.sleep(1.0 / rate)

    def key(self, name):
        if name == "Enter":  # a turn may start: count the turns that ended before it
            self.done_before = len(DONE.findall(self.capture()))
        self.tmux("send-keys", "-t", SESSION, name)

    def wait_turn(self, timeout=240):
        """Waits for the turn the last Enter started: until Claude Code has shown it busy
        ("esc to interrupt") or printed one more "✻ … for 7s · done" line, then until it has
        been idle 1.2 s. A short turn may have ended before this is called. Answers (seconds
        from the call to the turn's end, that end as time.monotonic())."""
        began = time.monotonic()
        before = getattr(self, "done_before", 0)
        self.until(lambda text: BUSY in text or len(DONE.findall(text)) > before, 30,
                   "a turn starting")
        idle_since, seen_busy = None, False
        while time.monotonic() - began < timeout:
            text = self.capture()
            seen_busy = seen_busy or BUSY in text
            if BUSY in text or not (seen_busy or len(DONE.findall(text)) > before):
                idle_since = None
            elif idle_since is None:
                idle_since = time.monotonic()
            elif time.monotonic() - idle_since > 1.2:
                return idle_since - began, idle_since
            time.sleep(0.15)
        raise RuntimeError(f"Claude Code's turn ran past {timeout} s")

    def private_rows(self):
        """The recorded rows holding account text, if any (the review's last guard)."""
        rows = self.rows()[self.geometry["hidden_rows"]:]
        return [row for row in rows if PRIVATE.search(row)]

    def point(self, col, row):
        """The global point at the middle of grid cell (col, row); a negative row counts from
        the foot (-3 is Claude Code's input line, above its border and status line)."""
        g = self.geometry
        row = g["rows"] + row if row < 0 else row
        return [g["grid_origin"][0] + (col + 0.5) * g["cell"][0],
                g["grid_origin"][1] + (row + 0.5) * g["cell"][1]]

    def show(self):
        """Opens the Ghostty attached to the session and checks it landed where `layout`
        put it, with the session's grid. Answers its window's frame."""
        spec = self.spec
        # Placed clear of any other app's floating window as the screen stands now.
        self.geometry = g = layout(spec, self.screen, menu_bar_bottom(self.screen))
        before = ghostty_pids()
        theme = spec.get("colors", {"background": "#1c1c1f", "foreground": "#e8e8e8"})
        args = ["--config-default-files=false", f"--font-size={spec.get('font_size', 15)}",
                f"--window-width={g['cols_asked']}", f"--window-height={g['rows_asked']}",
                f"--window-position-x={int(g['frame'][0])}", "--window-position-y=0",
                "--macos-titlebar-style=hidden", f"--window-padding-x={g['padding'][0]}",
                f"--window-padding-y={g['padding'][1]}", "--window-padding-balance=false",
                "--window-save-state=never", "--confirm-close-surface=false",
                "--auto-update=off", "--resize-overlay=never", "--shell-integration=none",
                f"--background={theme['background']}", f"--foreground={theme['foreground']}",
                "--cursor-style-blink=false", "--macos-window-shadow=false",
                "--title=Claude Code",
                "-e", TMUX, "-L", SERVER, "attach", "-t", SESSION]
        subprocess.run(["/usr/bin/open", "-na", str(GHOSTTY), "--args", *args], check=True)
        deadline = time.monotonic() + 15
        frame = None
        while time.monotonic() < deadline:
            fresh = ghostty_pids() - before
            if fresh and self.ghostty is None:
                self.ghostty = max(fresh)
            if self.ghostty and windows_of(self.ghostty):
                frame = windows_of(self.ghostty)[0]
                if self.client_size():
                    break
            time.sleep(0.2)
        if frame is None:
            raise RuntimeError("the terminal's Ghostty window never showed")
        time.sleep(0.5)
        frame = windows_of(self.ghostty)[0]
        client = self.client_size()
        log(f"Ghostty {self.ghostty}: window {frame}, client {client}")
        # A window at y 0 sits at the visible area's top: the region hangs from there.
        self.geometry = g = layout(spec, self.screen, frame[1], {self.ghostty})
        if any(abs(a - b) > 1 for a, b in zip(frame, g["frame"])):
            raise RuntimeError(f"the terminal window is {frame}, not {g['frame']}: Ghostty's "
                               "sizing changed (cell, padding)")
        if g["region"][1] + g["region"][3] > self.screen[1] + self.screen[3] - 4:
            raise RuntimeError(f"the recorded region {g['region']} runs off the display")
        if client != (g["cols"], g["rows"]):
            raise RuntimeError(f"the terminal's grid is {client}, not "
                               f"{(g['cols'], g['rows'])}")
        covering = floating_over(g["region"], {self.ghostty})
        if covering:
            raise RuntimeError("another app's floating window is over the recorded region: "
                               + ", ".join(f"{w['owner']} {w['bounds']}" for w in covering))
        self.until_clean(30)  # again, just before the recording
        return frame

    def client_size(self):
        out = self.tmux("list-clients", "-F", "#{client_width} #{client_height}",
                        capture=True, check=False).stdout.split()
        return (int(out[0]), int(out[1])) if len(out) >= 2 else None

    def stop(self):
        """Quits the Ghostty this session launched, kills the private tmux server (and the
        Claude Code in it, before the take's Doctored goes, so the helper never relaunches
        it) and purges the scratch folder's Claude Code data."""
        if self.ghostty:
            try:
                os.kill(self.ghostty, signal.SIGTERM)
            except ProcessLookupError:
                pass
            for _ in range(50):
                if not windows_of(self.ghostty):
                    break
                time.sleep(0.1)
            self.ghostty = None
        self.tmux("kill-server", check=False, capture=True)
        if self.cwd:
            time.sleep(1.5)  # a killed Claude Code can still finish writing its transcript
            subprocess.run([str(CLAUDE), "purge", "--yes", os.path.realpath(self.cwd)],
                           capture_output=True)
            shutil.rmtree(self.cwd, ignore_errors=True)
            self.cwd = None


def ghostty_pids():
    out = subprocess.run(["/usr/bin/pgrep", "-x", "ghostty"], capture_output=True, text=True)
    return {int(p) for p in out.stdout.split()}
