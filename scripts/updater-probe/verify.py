#!/usr/bin/env python3
"""Compile and run the AppUpdater unit probe (Doctored ▸ Check for Updates…).

Run `make rust project` first. The linked probe is built by `scripts/probe_build.py`
and cached under `build/probe-cache`; the copy that runs and its logs live in a
temporary directory (`scripts/probe_scratch.py`): a pass removes it, on failure
its logs and outputs stay and the probe binary goes; `--keep` keeps everything. With
`DR_PROBE_BUILD_ONLY=1` the runner stops after the build, launching nothing,
and removes its scratch directory unless --keep. `make gate`'s `updater-probe`
step runs it this way and then again in full.

Like every probe, it compiles the app sources without `DR_UPDATER` and without a
Sparkle module. It calls `AppUpdater.availability` and `isPublicKey` on in-memory
values, builds the menus with `AppDelegate().buildMainMenu()`, checks that this
build's `startIfEligible` decides `.absent`, and drives `AppUpdater.begin` through each
decision against the stand-in `start()` this build counts (`main.swift`); no updater is
constructed, so nothing reaches the network or the owner's defaults domain.
"""

import argparse
import importlib.util
import os
from pathlib import Path
import platform
import plistlib
import shlex
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

# The one list of private preference directories, loaded by path so
# `scripts/` never shadows this probe's own modules on sys.path.
_isolation_spec = importlib.util.spec_from_file_location(
    "verification_isolation", ROOT / "scripts/verification_isolation.py")
_isolation = importlib.util.module_from_spec(_isolation_spec)
_isolation_spec.loader.exec_module(_isolation)
preset_environment = _isolation.preset_environment
# The shared cached probe build, loaded by path for the same reason.
_build_spec = importlib.util.spec_from_file_location("probe_build", ROOT / "scripts/probe_build.py")
probe_build = importlib.util.module_from_spec(_build_spec)
_build_spec.loader.exec_module(probe_build)
# The scratch directory and what a run leaves of it, loaded by path for the same reason.
_scratch_spec = importlib.util.spec_from_file_location("probe_scratch", ROOT / "scripts/probe_scratch.py")
probe_scratch = importlib.util.module_from_spec(_scratch_spec)
_scratch_spec.loader.exec_module(probe_scratch)


def verify(scratch):
    library = probe_build.core_library_dir()
    info = ROOT / "app/Info.plist"
    for required in [library / "libdoctored_core.a", info]:
        if not required.is_file():
            raise RuntimeError(f"Missing {required}; run `make rust project` first.")

    environment = dict(
        os.environ,
        CLANG_MODULE_CACHE_PATH=str(scratch / "clang-cache"),
        ANTHROPIC_API_KEY="dummy",
        DR_AUTOMATION_ALERTS="record",
        DR_WORKING_LIMIT_BYTES=os.environ.get("DR_WORKING_LIMIT_BYTES", "2147483648"),
        DR_ACTIONS_DIR=str(scratch / "actions"),
        DR_RECOVERY_DIR=str(scratch / "recovery"),
        **preset_environment(scratch),
    )
    with info.open("rb") as source:
        probe_info = plistlib.load(source)
    probe_info["CFBundleIdentifier"] = "com.kgalligan.doctored.updater-probe"
    info_copy = scratch / "Info.plist"
    with info_copy.open("wb") as destination:
        plistlib.dump(probe_info, destination)

    build_log = scratch / "build.log"
    binary = scratch / "probe"
    build_only = probe_build.take_build_only(environment)
    probe_build.build(
        app_sources=probe_build.app_sources(), sources=probe_build.probe_sources("updater-probe"),
        bridging_header=ROOT / "app/Bridging/Doctored-Bridging-Header.h",
        library=library / "libdoctored_core.a", info_plist=info_copy,
        output=binary, log=build_log, env=environment, timeout=600)
    if build_only:
        print(f"build only: {binary}", flush=True)
        return

    run_log = scratch / "run.log"
    command = [str(binary)]
    with run_log.open("w") as log:
        print("$ " + shlex.join(command), file=log, flush=True)
        completed = subprocess.run(command, cwd=ROOT, env=environment, stdout=log,
                                   stderr=subprocess.STDOUT, timeout=120)
    output = run_log.read_text(errors="replace")
    print(output, end="")
    if completed.returncode != 0 or "\nFAIL " in "\n" + output:
        raise RuntimeError(f"the probe failed (exit {completed.returncode})")
    if "\nPASS " not in "\n" + output:
        raise RuntimeError("the probe ran no case")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true", help="Keep scratch outputs after success too.")
    arguments = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("This probe requires macOS, AppKit and the Apple Silicon build toolchain.")

    with probe_scratch.scratch_directory("doctored-updater-probe-", keep=arguments.keep) as scratch:
        try:
            verify(scratch.path)
        except (OSError, RuntimeError, subprocess.SubprocessError) as error:
            print(f"Probe failed: {error}", file=sys.stderr)
            for name in ["build.log", "run.log"]:
                log = scratch.path / name
                if log.is_file():
                    print(f"\n{name} (last 40 lines):", file=sys.stderr)
                    print("\n".join(log.read_text(errors="replace").splitlines()[-40:]), file=sys.stderr)
            return 1
        scratch.passed()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
