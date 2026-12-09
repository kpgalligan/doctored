#!/usr/bin/env python3
"""Crash recovery stays on for a layered document at the 2 GiB working-limit pin.

Builds, over MCP on an owned Debug instance, a 3264×2448 px white document with
three 440 px ellipse shape layers in a group (Pass Through, as group_layers
makes it) and one 240 px text layer, then asks for a recovery copy:
write_recovery (wait true) must succeed and get_recovery_status must report the
document protected with nothing pending. Its reopen check reads the core's
8-bit projection estimate, which charged a group of three small shapes and a
text layer as if every level were a styled canvas and refused this set
("Crash recovery is off for this document: … when reopened …").

Run `make app-debug` first. Launch with DR_BACKGROUND=1 so the owned instance
stays behind other windows. The instance has its own scratch socket, recovery
folder and private directories (`phase5_support.App`), and only its own process
is signalled. The working limit is the 2 GiB pin unless DR_WORKING_LIMIT_BYTES
names another, which this drive refuses.
"""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True
from phase5_support import App

PIN = "2147483648"
ELLIPSES = ((300, 400, "#cc3333"), (1200, 900, "#33cc33"), (2200, 1500, "#3333cc"))


def text_of(reply):
    return next((c["text"] for c in reply.get("content", []) if c["type"] == "text"), "")


def main():
    if os.environ.get("DR_WORKING_LIMIT_BYTES", PIN) != PIN:
        raise SystemExit("FAIL: this drive runs at the 2 GiB working-limit pin")
    folder = Path(tempfile.mkdtemp(prefix="recovery-estimate-"))
    passed = False
    try:
        # interval None: the 30-second default, so the only checkpoint is the one asked for.
        with App(folder / "app", folder / "recovery", interval=None) as app:
            created = app.call("new_document", width=3264, height=2448, unit="px", background="white")
            document = created["document"]["id"]
            shapes = [app.call("add_shape_layer", document_id=document, kind="ellipse",
                               x=x, y=y, w=440, h=440, fill=fill)["layer"]
                      for x, y, fill in ELLIPSES]
            app.call("add_text_layer", document_id=document, text="Recovery", x=800, y=200, size=240)
            app.call("group_layers", document_id=document, layers=shapes)
            reply = app.client.rpc("tools/call", {"name": "write_recovery",
                                                  "arguments": {"document_id": document, "wait": True}})
            if reply.get("isError"):
                raise SystemExit(f"FAIL: write_recovery refused: {text_of(reply)}")
            status = app.call("get_recovery_status", document_id=document)["document"]
            if status.get("state") != "protected" or status.get("pending"):
                raise SystemExit(f"FAIL: recovery is not protected: {json.dumps(status, sort_keys=True)}")
            print("PASS: a 3264x2448 document with three grouped 440 px ellipses and a 240 px text layer "
                  "keeps crash recovery on at the 2 GiB pin and writes its recovery copy")
            passed = True
    finally:
        if passed:
            shutil.rmtree(folder, ignore_errors=True)
        else:
            print(f"Scratch kept: {folder}", file=sys.stderr)


if __name__ == "__main__":
    main()
