#!/usr/bin/env python3
"""A `DR_BACKGROUND=1` instance's modal progress panel stays behind the front app's windows.

`BackgroundWork.wait` runs a modal session over its progress panel, and a modal session orders
its window front; a background test instance must not put that panel over the person's own
windows. This drive owns one instance of the Debug app (`scripts/app_under_test.py`;
`DR_VERIFY_APP` selects another), launched as the root CLAUDE.md's recipe says with
`verification_isolation.owned_environment`, so `DR_BACKGROUND=1` and a scratch socket. It:

1. makes a white 6000 x 4000 px document (`new_document`), adds noise (`apply_filter` `add_noise`
   `amount` 0.5) so the PNG takes a while to encode, and records the instance's on-screen
   windows as the baseline;
2. calls `save_copy` to a PNG in its scratch folder from a thread (the handler waits in
   `BackgroundWork.wait(task, title: "Exporting Copy", control:)`, a visible panel) while this
   process samples `screen_windows()` from `scripts/demo-video/terminal.py` (loaded by path:
   every on-screen window, front to back, with owner pid and layer; no Screen Recording grant),
   saving again, up to `SAVES` times, until `SIGHTINGS` samples have seen the panel, so one
   short save that falls between two samples cannot decide the verdict;
3. takes the panel to be the instance's window that was not in the baseline.

PASS only if the panel was seen, in every sample that saw it a layer-0 window of another
process came before it, and every save answered ok. It fails when no other app has an
on-screen layer-0 window, since nothing could then be in front of the panel. It prints the
sample count and, on FAIL, the panel's index and layer. It takes no focus and posts no event;
its one child is terminated in a `finally`.

Usage: python3 scripts/verify_background_panel_order.py
"""
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import threading
import time

sys.dont_write_bytecode = True
import app_under_test  # noqa: E402
from mcp_client import Client, remove_scratch, scratch_socket, wait_ready  # noqa: E402
from verification_isolation import owned_environment  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]

# The window list reader, loaded by path so `scripts/demo-video` stays off sys.path.
_terminal_spec = importlib.util.spec_from_file_location(
    "demo_video_terminal", ROOT / "scripts/demo-video/terminal.py")
terminal = importlib.util.module_from_spec(_terminal_spec)
_terminal_spec.loader.exec_module(terminal)


# At most this many saves, stopping once this many samples have seen the panel.
SAVES = 8
SIGHTINGS = 3


class SaveClient(Client):
    """A 45 MP noisy PNG in a Debug build takes longer than the default 30 s ceiling."""

    timeout = 300


def window_key(window):
    """A window's identity across samples: the list carries no window number."""
    return (window["layer"], tuple(round(value, 1) for value in window["bounds"]))


def sample_until_saved(pid, baseline, thread):
    """Samples the window list while `thread` runs: (samples, sightings, failures)."""
    samples, sightings, failures = 0, 0, []
    while thread.is_alive():
        windows = terminal.screen_windows()
        samples += 1
        for index, window in enumerate(windows):
            if window["pid"] != pid or window_key(window) in baseline:
                continue
            sightings += 1
            covered = any(other["layer"] == 0 and other["pid"] != pid
                          for other in windows[:index])
            if not covered:
                failures.append((index, window["layer"], window["bounds"]))
        time.sleep(0.005)
    return samples, sightings, failures


def main():
    executable = app_under_test.default_app_executable()
    app_under_test.require_fresh_app(executable)
    folder = Path(tempfile.mkdtemp(prefix="dr-panel-order-"))
    socket = scratch_socket()
    log_path = folder / "app.log"
    app = None
    passed = False
    try:
        with log_path.open("w") as log:
            app = subprocess.Popen(
                [str(executable), "-ApplePersistenceIgnoreState", "YES"],
                env=dict(os.environ, DR_EDR_HEADROOM="1", **owned_environment(folder, socket)),
                stdout=log, stderr=subprocess.STDOUT)
        client = SaveClient(socket)
        wait_ready(client, app, 60, str(log_path))
        # White, not the default transparent: noise on clear pixels encodes in a moment.
        document = client.call("new_document", width=6000, height=4000, unit="px",
                               background="white")["document"]["id"]
        client.call("apply_filter", document_id=document, filter="add_noise", amount=0.5)
        time.sleep(0.5)
        windows = terminal.screen_windows()
        baseline = {window_key(w) for w in windows if w["pid"] == app.pid}
        if not any(w["layer"] == 0 and w["pid"] != app.pid for w in windows):
            print("FAIL: no other app has an on-screen layer-0 window, so nothing could be in "
                  "front of the panel")
            return 1

        samples, sightings, failures, saves = 0, 0, [], 0
        started = time.monotonic()
        while saves < SAVES and sightings < SIGHTINGS:
            saves += 1
            outcome = {}

            def save(path=folder / f"copy-{saves}.png", outcome=outcome):
                try:
                    outcome["reply"] = client.call("save_copy", document_id=document,
                                                   path=str(path))
                except BaseException as error:  # reported below, never lost in the thread
                    outcome["error"] = error

            thread = threading.Thread(target=save, daemon=True)
            thread.start()
            counts = sample_until_saved(app.pid, baseline, thread)
            thread.join()
            samples, sightings = samples + counts[0], sightings + counts[1]
            failures += counts[2]
            if "error" in outcome:
                print(f"FAIL: save_copy {saves} did not answer ok: {outcome['error']!r}")
                return 1
        print(f"samples: {samples} over {saves} saves in {time.monotonic() - started:.1f} s; "
              f"samples that saw the panel: {sightings}")
        if sightings == 0:
            print("FAIL: no sample saw the instance's progress panel")
            return 1
        if failures:
            index, layer, bounds = failures[0]
            print(f"FAIL: {len(failures)} of {sightings} sightings put the panel in front of "
                  f"every other app's layer-0 window; first at index {index}, layer {layer}, "
                  f"bounds {bounds}")
            return 1
        print(f"PASS: background panel order — in all {sightings} sightings of the Exporting "
              "Copy panel a layer-0 window of another app came before it, and every save "
              "answered ok")
        passed = True
        return 0
    finally:
        if app is not None:
            app.terminate()
            try:
                app.wait(timeout=10)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait()
        remove_scratch(socket)
        if passed:
            shutil.rmtree(folder, ignore_errors=True)
        else:
            print(f"Scratch folder kept: {folder}")


if __name__ == "__main__":
    raise SystemExit(main())
