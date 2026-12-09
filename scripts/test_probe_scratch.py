#!/usr/bin/env python3
"""Tests of `scripts/probe_scratch.py`: each case makes its scratch directory in a fresh temporary parent
and leaves it passed, failed or kept.

Run: `python3 -B scripts/test_probe_scratch.py -v`. Needs no toolchain and builds nothing.
"""

import contextlib
import importlib.util
import io
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent

# Loaded by path with no `sys.modules` entry, the way the probe runners load it.
_spec = importlib.util.spec_from_file_location("probe_scratch", HERE / "probe_scratch.py")
probe_scratch = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(probe_scratch)

BULK = ("probe", "lib")
KEPT_LINE = re.compile(r"^Kept (\S+) for diagnosis: ([\d,]+) bytes; removed (.+) \(([\d,]+) bytes\)$",
                       re.MULTILINE)


class ScratchDirectoryTests(unittest.TestCase):
    def setUp(self):
        self.parent = Path(tempfile.mkdtemp(prefix="rz-probe-scratch-test-")).resolve()
        self.addCleanup(shutil.rmtree, self.parent, ignore_errors=True)
        patcher = mock.patch.object(tempfile, "tempdir", str(self.parent))
        patcher.start()
        self.addCleanup(patcher.stop)
        self.stdout, self.stderr = io.StringIO(), io.StringIO()

    def fill(self, path: Path) -> None:
        """A probe binary and a copied library beside a log and a case output."""
        (path / "probe").write_bytes(b"\xcf" * 3000)
        (path / "lib").mkdir()
        (path / "lib/libdoctored_core.a").write_bytes(b"a" * 5000)
        (path / "run.log").write_text("FAIL: a case\n" * 10)
        (path / "files").mkdir()
        (path / "files/out.txt").write_text("output\n")

    @contextlib.contextmanager
    def scratch(self, keep=False, bulk=BULK):
        with contextlib.redirect_stdout(self.stdout), contextlib.redirect_stderr(self.stderr):
            with probe_scratch.scratch_directory("rz-scratch-case-", keep=keep, bulk=bulk) as run:
                self.assertEqual(run.path.parent, self.parent)
                self.assertTrue(run.path.name.startswith("rz-scratch-case-"))
                self.assertIn(f"Probe scratch directory: {run.path}", self.stdout.getvalue())
                self.path = run.path
                yield run

    def assert_pruned(self, path: Path) -> None:
        self.assertTrue(path.is_dir())
        self.assertFalse(os.path.lexists(path / "probe"))
        self.assertFalse(os.path.lexists(path / "lib"))
        self.assertEqual((path / "run.log").read_text(), "FAIL: a case\n" * 10)
        self.assertEqual((path / "files/out.txt").read_text(), "output\n")

    def assert_whole(self, path: Path) -> None:
        self.assertEqual((path / "probe").stat().st_size, 3000)
        self.assertEqual((path / "lib/libdoctored_core.a").stat().st_size, 5000)
        self.assertTrue((path / "run.log").is_file())
        self.assertTrue((path / "files/out.txt").is_file())

    def test_a_pass_removes_the_directory_and_prints_nothing_more(self):
        with self.scratch() as run:
            self.fill(run.path)
            run.passed()
        self.assertFalse(self.path.exists())
        self.assertEqual(self.stdout.getvalue(), f"Probe scratch directory: {self.path}\n")
        self.assertEqual(self.stderr.getvalue(), "")

    def test_keep_leaves_a_pass_whole(self):
        with self.scratch(keep=True) as run:
            self.fill(run.path)
            run.passed()
        self.assert_whole(self.path)
        self.assertIn(f"Artifacts retained at {self.path}", self.stdout.getvalue())

    def test_keep_leaves_a_failure_whole(self):
        with self.assertRaises(RuntimeError):
            with self.scratch(keep=True) as run:
                self.fill(run.path)
                raise RuntimeError("a failed case")
        self.assert_whole(self.path)
        self.assertIn(f"Artifacts retained at {self.path}", self.stdout.getvalue())
        self.assertNotIn("Kept ", self.stderr.getvalue())

    def test_a_failure_return_keeps_the_logs_and_outputs_and_says_how_many_bytes(self):
        def failing():
            with self.scratch() as run:
                self.fill(run.path)
                self.before = probe_scratch.tree_bytes(run.path)
                return 1
        self.assertEqual(failing(), 1)
        self.assert_pruned(self.path)
        after = probe_scratch.tree_bytes(self.path)
        match = KEPT_LINE.search(self.stderr.getvalue())
        self.assertIsNotNone(match, self.stderr.getvalue())
        self.assertEqual(match.group(1), str(self.path))
        self.assertEqual(int(match.group(2).replace(",", "")), after)
        self.assertEqual(match.group(3), "probe, lib")
        self.assertEqual(int(match.group(4).replace(",", "")), self.before - after)
        self.assertEqual(self.before - after, 8000)
        self.assertIn(f"{after:,} bytes; removed probe, lib (8,000 bytes)", self.stderr.getvalue())

    def test_an_exception_is_pruned_and_raised_unchanged(self):
        raised = RuntimeError("a failed case")
        with self.assertRaises(RuntimeError) as caught:
            with self.scratch() as run:
                self.fill(run.path)
                raise raised
        self.assertIs(caught.exception, raised)
        self.assert_pruned(self.path)
        self.assertRegex(self.stderr.getvalue(), KEPT_LINE)

    def test_a_timeout_is_pruned_and_raised(self):
        with self.assertRaises(subprocess.TimeoutExpired):
            with self.scratch() as run:
                self.fill(run.path)
                subprocess.run([sys.executable, "-c", "import time; time.sleep(5)"], timeout=0.2)
        self.assert_pruned(self.path)
        self.assertRegex(self.stderr.getvalue(), KEPT_LINE)

    def test_ctrl_c_is_pruned_and_raised(self):
        with self.assertRaises(KeyboardInterrupt):
            with self.scratch() as run:
                self.fill(run.path)
                raise KeyboardInterrupt
        self.assert_pruned(self.path)
        self.assertRegex(self.stderr.getvalue(), KEPT_LINE)

    def test_sigterm_is_pruned_as_exit_status_143_and_the_handler_restored(self):
        before = signal.getsignal(signal.SIGTERM)
        with self.assertRaises(SystemExit) as caught:
            with self.scratch() as run:
                self.fill(run.path)
                self.assertIsNot(signal.getsignal(signal.SIGTERM), before)
                os.kill(os.getpid(), signal.SIGTERM)
                time.sleep(5)
                self.fail("SIGTERM did not end the run")
        self.assertEqual(caught.exception.code, 143)
        self.assertIs(signal.getsignal(signal.SIGTERM), before)
        self.assert_pruned(self.path)
        self.assertRegex(self.stderr.getvalue(), KEPT_LINE)

    def test_a_failure_with_nothing_to_remove_says_nothing(self):
        with self.assertRaises(RuntimeError):
            with self.scratch() as run:
                (run.path / "run.log").write_text("log\n")
                raise RuntimeError("before the build")
        self.assertIn("bytes; removed nothing (0 bytes)", self.stderr.getvalue())
        self.assertTrue((self.path / "run.log").is_file())

    def links(self, path: Path) -> tuple[Path, Path]:
        """A link to a file outside the directory and a nested link to a folder outside it (a look's
        Models link to the read-only store); returns the two targets."""
        outside = self.parent / "outside.bin"
        outside.write_bytes(b"x" * 10000)
        store = self.parent / "store"
        store.mkdir()
        (store / "model.bin").write_bytes(b"m" * 20000)
        (path / "outside-link").symlink_to(outside)
        (path / "look/home").mkdir(parents=True)
        (path / "look/home/Models").symlink_to(store, target_is_directory=True)
        return outside, store

    def test_a_pass_removes_links_and_never_their_targets(self):
        with self.scratch() as run:
            outside, store = self.links(run.path)
            run.passed()
        self.assertFalse(self.path.exists())
        self.assertEqual(outside.read_bytes(), b"x" * 10000)
        self.assertEqual((store / "model.bin").read_bytes(), b"m" * 20000)

    def test_a_failure_unlinks_links_and_never_their_targets(self):
        with self.assertRaises(RuntimeError):
            with self.scratch(bulk=("probe", "outside-link", "look")) as run:
                self.fill(run.path)
                outside, store = self.links(run.path)
                # A link counts as itself: neither target's bytes are under the directory.
                self.assertLess(probe_scratch.tree_bytes(run.path), 10000)
                raise RuntimeError("a failed case")
        self.assertFalse(os.path.lexists(self.path / "outside-link"))
        self.assertFalse(os.path.lexists(self.path / "look"))
        self.assertTrue((self.path / "lib/libdoctored_core.a").is_file())
        self.assertEqual(outside.read_bytes(), b"x" * 10000)
        self.assertEqual((store / "model.bin").read_bytes(), b"m" * 20000)
        self.assertIn("removed probe, outside-link, look (", self.stderr.getvalue())

    def test_prune_refuses_a_name_outside_the_directory(self):
        for name in ("..", "../outside", "lib/inner", ""):
            with self.assertRaises(ValueError):
                probe_scratch.prune(self.parent, (name,))


if __name__ == "__main__":
    unittest.main()
