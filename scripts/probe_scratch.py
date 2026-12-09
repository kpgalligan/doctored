#!/usr/bin/env python3
"""The scratch directory a probe runner makes, and what the run leaves of it.

A runner makes its directory with `scratch_directory(prefix, keep=…, bulk=…)`, which calls
`tempfile.mkdtemp(prefix=prefix)` and prints `Probe scratch directory: <path>`, and calls `passed()` on
the run it yields once the run has passed. Leaving the `with`:

- passed, without `keep`: the directory is removed and nothing is printed;
- `keep` (the runners' `--keep`), on any outcome: everything stays and `Artifacts retained at <path>` is
  printed;
- anything else (a failure `return`, any exception, a timeout, Ctrl-C, SIGTERM): the names in `bulk` go
  (the probe binary by default, plus a runner's copied inputs), the logs, reports and case outputs stay,
  and one stderr line says `Kept <path> for diagnosis: <n> bytes; removed <names> (<n> bytes)`; the
  exception goes on unchanged.

The linked probe is cached in `build/probe-cache`, so the copy in a failed run's directory diagnoses
nothing; kept whole, each failed run left about 100 MB behind. While the `with` runs on the main thread,
SIGTERM raises `SystemExit(143)` so the cleanup runs; the previous handler is restored on the way out. A
SIGKILL cannot be caught and leaves the directory whole. Only the directory this process made is touched,
and a symbolic link in it is removed as a link, never followed.

Standard library only; imports nothing from `scripts/`.
"""

from __future__ import annotations

import contextlib
import os
import shutil
import signal
import stat
import sys
import tempfile
import threading
from pathlib import Path
from typing import Iterator, Sequence

# The name every runner gives the copy of the linked probe it runs.
PROBE_BINARY = "probe"
# The status a process ended by SIGTERM reports (128 + 15), raised as SystemExit so `finally` blocks run.
SIGTERM_STATUS = 128 + signal.SIGTERM


class ScratchRun:
    """One run's scratch directory; `passed()` marks the run passed, so leaving the `with` removes it."""

    def __init__(self, path: Path) -> None:
        self.path = path
        self._passed = False

    def passed(self) -> None:
        """Marks the run passed."""
        self._passed = True

    @property
    def is_passed(self) -> bool:
        return self._passed


def tree_bytes(path: Path) -> int:
    """The bytes under `path`: the `lstat` size of every file and link (a directory itself counts 0, so
    removing an entry lowers the total by exactly the entry's own count). Links are never followed; an entry
    that cannot be read counts 0."""
    try:
        info = os.lstat(path)
    except OSError:
        return 0
    if not stat.S_ISDIR(info.st_mode):
        return info.st_size
    total = 0
    pending = [os.fspath(path)]
    while pending:
        current = pending.pop()
        try:
            with os.scandir(current) as entries:
                for entry in entries:
                    try:
                        if entry.is_dir(follow_symlinks=False):
                            pending.append(entry.path)
                        else:
                            total += entry.stat(follow_symlinks=False).st_size
                    except OSError:
                        continue
        except OSError:
            continue
    return total


def prune(path: Path, bulk: Sequence[str]) -> tuple[list[str], int]:
    """Removes each `path / name` of `bulk` that exists: a file or link is unlinked (a link's target is never
    touched), a directory removed with its contents. Returns the names removed and their bytes (`tree_bytes`).
    Each name is one component of `path`, so nothing outside it is touched; an entry that cannot be removed
    whole is left out of both."""
    removed: list[str] = []
    removed_bytes = 0
    for name in bulk:
        if name in ("", ".", "..") or Path(name).name != name:
            raise ValueError(f"{name!r} is not a name in the scratch directory")
        target = Path(path) / name
        if not os.path.lexists(target):
            continue
        size = tree_bytes(target)
        try:
            if stat.S_ISDIR(os.lstat(target).st_mode):
                shutil.rmtree(target)
            else:
                target.unlink()
        except OSError:
            continue
        removed.append(name)
        removed_bytes += size
    return removed, removed_bytes


def _raise_exit(signum, frame) -> None:
    raise SystemExit(SIGTERM_STATUS)


def _leave(run: ScratchRun, keep: bool, bulk: Sequence[str]) -> None:
    if keep:
        print(f"Artifacts retained at {run.path}", flush=True)
        return
    if run.is_passed:
        shutil.rmtree(run.path, ignore_errors=True)
        return
    removed, removed_bytes = prune(run.path, bulk)
    kept = tree_bytes(run.path)
    names = ", ".join(removed) if removed else "nothing"
    sys.stdout.flush()
    print(f"Kept {run.path} for diagnosis: {kept:,} bytes; removed {names} ({removed_bytes:,} bytes)",
          file=sys.stderr, flush=True)


@contextlib.contextmanager
def scratch_directory(prefix: str, *, keep: bool,
                      bulk: Sequence[str] = (PROBE_BINARY,)) -> Iterator[ScratchRun]:
    """A new scratch directory (`tempfile.mkdtemp(prefix=prefix)`), left as the module doc says."""
    run = ScratchRun(Path(tempfile.mkdtemp(prefix=prefix)))
    print(f"Probe scratch directory: {run.path}", flush=True)
    on_main = threading.current_thread() is threading.main_thread()
    previous = signal.signal(signal.SIGTERM, _raise_exit) if on_main else None
    try:
        yield run
    finally:
        try:
            _leave(run, keep, bulk)
        finally:
            if on_main:
                # A handler installed outside Python reads as None and cannot be set again; the default ends
                # the process the same way.
                signal.signal(signal.SIGTERM, signal.SIG_DFL if previous is None else previous)
