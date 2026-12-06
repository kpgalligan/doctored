#!/usr/bin/env python3
"""Runs a command while holding the feature videos' take lock (designs/demo-video-driver.md).

    python3 scripts/demo-video/screen_lock.py make app
    python3 scripts/demo-video/screen_lock.py make app-debug

A take records the screen for a minute or more while the demo driver works the app, and a
build beside it (`make app`, `make gate`, a probe compile) takes every core: the recorder
falls behind and drops frames, and the app answers the driver late, so the movie stutters
and the pointer drawn from the log no longer meets the paint. Every build that may run
while videos are being made therefore goes through this script. It takes the same lock
`take.take_lock` holds around a take (an fcntl lock on ~/devel/doctored-videos/.take.lock,
one per Mac whatever $DR_DEMO_VIDEOS says), waiting while a take holds it, runs the command,
and returns the command's exit code. A take started meanwhile waits for the build in turn.
Heavy work that is not a build, such as a `build.py --reuse` assembly and its export, may
go through it too.
"""

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import take  # noqa: E402


def main():
    command = sys.argv[1:]
    if not command or command[0] in ("-h", "--help"):
        print(__doc__)
        return 0 if command else 2
    with take.take_lock(waiting="screen_lock: a take holds the screen; waiting for it to end "
                                "before running " + " ".join(command)):
        return subprocess.run(command).returncode


if __name__ == "__main__":
    sys.exit(main())
