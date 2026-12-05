"""A Frame Job cursor file made from a demo run's log (designs/demo-video-driver.md).

Frame Job writes `<movie>.fjcursor` beside every screen recording: the real pointer's path,
clicks and keys, plus the geometry that places them on the movie. Its format is specified in
the Frame Job repository's `core/src/cursor_file.rs` (format v1). A take keeps that file's
geometry, anchor and sizes and replaces its events with the run's: the pointer a viewer
sees is the one `DemoRun` moved, and the real pointer, wherever it was, is not in it.

The run logs times as host seconds and positions as global points (top-left origin, y
down); the file stores integer microseconds from the movie's first frame
(`anchor_host_us` is that frame's host time) and integer points × 100 in the same global
space.
"""

import json

# A shortcut the file accepts holds cmd or ctrl, or opt with one of these last keys
# (cursor_file.rs, OPTION_SHORTCUT_KEYS). Any other key press is left out: a typed key in
# the file would read as typing to Frame Job's zoom planner.
OPTION_KEYS = {"left", "right", "up", "down", "delete", "forwarddelete", "return", "enter",
               "tab", "esc"}


def is_shortcut(keys):
    tokens = keys.split("+")
    return "cmd" in tokens or "ctrl" in tokens or ("opt" in tokens and tokens[-1] in OPTION_KEYS)


def from_run(base_path, log, out_path):
    """Writes `out_path` from the recording's own cursor file and the run's log; answers
    a summary of what landed."""
    with open(base_path) as f:
        cursor = json.load(f)
    anchor = cursor["anchor_host_us"]

    def at(entry):
        return int(round(entry["t"] * 1_000_000)) - anchor

    def pt(value):
        return int(round(value * 100))

    moves = {"t": [], "x": [], "y": []}
    before = None  # the last position logged before the first frame starts the path
    for entry in log:
        if entry["kind"] != "move":
            continue
        t = at(entry)
        if t < 0:
            before = entry
            continue
        if before is not None and t > 0:
            moves["t"].append(0)
            moves["x"].append(pt(before["x"]))
            moves["y"].append(pt(before["y"]))
        before = None
        moves["t"].append(t)
        moves["x"].append(pt(entry["x"]))
        moves["y"].append(pt(entry["y"]))
    if before is not None:  # the run ended before the movie began
        moves = {"t": [0], "x": [pt(before["x"])], "y": [pt(before["y"])]}

    clicks = {"t": [], "button": [], "down": [], "x": [], "y": [], "count": []}
    shortcut = {"t": [], "keys": [], "code": []}
    left_out = []
    for entry in log:
        t = at(entry)
        if entry["kind"] in ("down", "up") and t >= 0:
            clicks["t"].append(t)
            clicks["button"].append(entry["button"])
            clicks["down"].append(1 if entry["kind"] == "down" else 0)
            clicks["x"].append(pt(entry["x"]))
            clicks["y"].append(pt(entry["y"]))
            clicks["count"].append(entry["count"])
        elif entry["kind"] == "key" and t >= 0:
            if is_shortcut(entry["keys"]):
                shortcut["t"].append(t)
                shortcut["keys"].append(entry["keys"])
                shortcut["code"].append(entry["code"])
            else:
                left_out.append(entry["keys"])

    cursor.update({
        "in_picture": False,
        "cursor_image": "none",
        "images": [],
        "image_changes": {"t": [], "id": []},
        "hidden": {"from": [], "to": []},
        "moves": moves,
        "clicks": clicks,
        "scrolls": {"t": [], "x": [], "y": [], "dx": [], "dy": []},
        "keys": {"shortcut": shortcut, "typed": {"t": []}},
    })
    with open(out_path, "w") as f:
        json.dump(cursor, f)
    return {"moves": len(moves["t"]), "clicks": len(clicks["t"]),
            "shortcuts": len(shortcut["t"]), "keys_left_out": left_out}
