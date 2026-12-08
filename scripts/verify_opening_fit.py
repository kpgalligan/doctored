#!/usr/bin/env python3
"""MCP drive: a document opens at the zoom a Fit gives at the same window frame, and a small
one opens at 100 % (EditorViewController+Zoom.swift, `openingZoom`).

The script owns its app instance (`phase5_support.App`: the Debug app or `DR_VERIFY_APP`, its
own scratch socket, `DR_BACKGROUND=1` unless the caller set it, a dummy `ANTHROPIC_API_KEY`, the
2 GiB pin, private `DR_*_DIR`s) and terminates only that process. It sets no preference.

Owned instances run without window memory (`EditorWindowMemory.isEnabled` is off under
`DR_AUTOMATION_ALERTS=record`) and without a take's placement, so a window opens at its default
frame; the jobs probe's "opening fit after frame change" sets a frame after the window
controller's init itself.

Cases, each a `PASS <case>` line:
- photo: a 2400 x 1600 PNG (one ramp row repeated) opens below 100 %, and `set_view fit`
  reads back the same zoom within 1e-4.
- merge: two 2400 x 1600 frames through `merge_to_hdr` (evs [-1, 1], align false); the same
  check on the merged document.
- small: a 600 x 360 PNG opens at 100 %.

Usage: python3 scripts/verify_opening_fit.py [--output DIR]
`--output` writes `opening-fit.json` with every zoom read. Exits 1 unless every case passes.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

os.environ.setdefault("DR_BACKGROUND", "1")
sys.dont_write_bytecode = True
from phase5_support import App  # noqa: E402
from verify_phase1 import png  # noqa: E402

TOLERANCE = 1e-4


def ramp(path, width, height, scale=1.0):
    """One ramp row (red up, green down, blue 128) repeated down the image."""
    row = bytearray()
    for x in range(width):
        value = min(255, round(x * 255 / (width - 1) * scale))
        row += bytes((value, 255 - value, 128, 255))
    png(path, width, height, bytes(row) * height)


def fitted(app, document, record, name):
    opening = app.call("get_view", document_id=document)["zoom"]
    fit = app.call("set_view", document_id=document, fit=True)["zoom"]
    record[name] = {"opening": opening, "fit": fit}
    assert opening < 1, f"{name}: opens at {opening}, not below 1"
    assert abs(opening - fit) <= TOLERANCE, f"{name}: opens at {opening}, Fit gives {fit}"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--output", type=Path)
    arguments = parser.parse_args()
    folder = Path(tempfile.mkdtemp(prefix="opening-fit-"))
    photo, small = folder / "photo.png", folder / "small.png"
    dark, bright = folder / "dark.png", folder / "bright.png"
    ramp(photo, 2400, 1600)
    ramp(small, 600, 360)
    ramp(dark, 2400, 1600, 0.5)
    ramp(bright, 2400, 1600, 2.0)
    record, failures, passed = {}, [], False

    try:
        with App(folder / "app", folder / "recovery") as app:
            def case(name, body):
                try:
                    body()
                    print(f"PASS {name}", flush=True)
                except AssertionError as error:
                    failures.append(name)
                    print(f"FAIL {name}: {error}", flush=True)

            def photo_case():
                fitted(app, app.open(photo), record, "photo")

            def merge_case():
                reply = app.call("merge_to_hdr", paths=[str(dark), str(bright)], evs=[-1, 1],
                                 align=False)
                fitted(app, reply["document"]["id"], record, "merge")

            def small_case():
                zoom = app.call("get_view", document_id=app.open(small))["zoom"]
                record["small"] = {"opening": zoom}
                assert abs(zoom - 1) <= TOLERANCE, f"small: opens at {zoom}, not 1"

            case("photo", photo_case)
            case("merge", merge_case)
            case("small", small_case)
        passed = not failures
    finally:
        # The frames and the owned app's log stay only for a run that did not pass.
        if passed:
            shutil.rmtree(folder, ignore_errors=True)
        else:
            print(f"kept {folder}", flush=True)

    if arguments.output:
        arguments.output.mkdir(parents=True, exist_ok=True)
        (arguments.output / "opening-fit.json").write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps(record))
    if failures:
        print(f"FAILED: {', '.join(failures)}")
        return 1
    print("ALL CASES PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
