#!/usr/bin/env python3
"""Compile and run the AppKit jobs and saved-revision regression probe against current app sources.

Run `make rust project` first. The linked probe is built by `scripts/probe_build.py`
and cached under `build/probe-cache`; the copy that runs, fixtures and logs
live in a temporary directory (`scripts/probe_scratch.py`): a pass removes it,
on failure its logs and outputs stay and the probe binary goes; `--keep` keeps
everything. With `DR_PROBE_BUILD_ONLY=1` the runner stops after the build,
launching nothing, and removes its scratch directory unless --keep.
"""

import argparse
import importlib.util
import os
from pathlib import Path
import platform
import plistlib
import shlex
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

# The probe run's wall-clock bound. The full case list measured ~234 s after
# batch 81 (geometry follow-ups), too close to the former 300 s; 480 s keeps
# a filtered DR_JOBS_PROBE_REPEAT run and a loaded machine inside it. The
# opt-in "slider preview latency" run measured 454 s with two 16-bit Applies
# per row, 670 s once the Reduce Noise and Dust & Scratches rows were added,
# and 891 s with the cancel, immediate and busy-slot stages, so the bound is
# 1.5 × 891 s.
RUN_TIMEOUT_SECONDS = 1337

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
# The model store cases' loopback file server, loaded by path for the same reason.
_server_spec = importlib.util.spec_from_file_location(
    "range_file_server", ROOT / "scripts/range_file_server.py")
range_file_server = importlib.util.module_from_spec(_server_spec)
_server_spec.loader.exec_module(range_file_server)


def synthetic_lut_profile() -> bytes:
    """The core tests' synthetic 16-235 RGB LUT profile, named "Synthetic 16-235 LUT": an RGB
    `mntr` profile with an XYZ PCS and grid-2 `mft2` A2B0/B2A0 tables, so it has no matrix/TRC
    model. A copy of `lut_profile()` in `scripts/verify_lut_document_colours.py`, the master copy;
    "color sheet heights" converts into it from the probe's printer folder."""
    d50 = (0.9642, 1.0, 0.8249)

    def s15(v):
        return struct.pack('>i', round(v * 65536.0))

    def desc(name):
        raw = name.encode('ascii')
        return b'desc\0\0\0\0' + struct.pack('>I', len(raw) + 1) + raw + b'\0'

    def mft2(input_curve, corner):
        out = b'mft2\0\0\0\0' + bytes([3, 3, 2, 0])
        out += b''.join(s15(v) for v in (1, 0, 0, 0, 1, 0, 0, 0, 1))
        out += struct.pack('>HH', len(input_curve), 2)
        out += b''.join(struct.pack('>H', v) for v in input_curve) * 3
        for index in range(8):
            coords = [(index >> (2 - axis)) & 1 for axis in range(3)]
            for value in corner(coords):
                out += struct.pack('>H', round(min(max(value, 0.0), 1.0) * 65535))
        out += struct.pack('>HH', 0, 65535) * 3
        return out

    inverse = [round(min(max((k - 16) / 219, 0.0), 1.0) * 65535) for k in range(256)]
    tags = [(b'desc', desc('Synthetic 16-235 LUT')),
            (b'wtpt', b'XYZ \0\0\0\0' + s15(d50[0]) + s15(d50[1]) + s15(d50[2])),
            (b'A2B0', mft2(inverse, lambda c: [float(v) for v in c])),
            (b'B2A0', mft2([0, 65535], lambda c: [16 / 255 + v * 219 / 255 for v in c]))]
    start = 132 + 12 * len(tags)
    table, payload = b'', b''
    for signature, data in tags:
        table += signature + struct.pack('>II', start + len(payload), len(data))
        payload += data + b'\0' * (-len(data) % 4)
    header = bytearray(128)
    struct.pack_into('>I', header, 0, start + len(payload))
    header[8:12] = bytes([0x02, 0x20, 0, 0])
    header[12:16], header[16:20], header[20:24] = b'mntr', b'RGB ', b'XYZ '
    header[36:40] = b'acsp'
    return bytes(header) + struct.pack('>I', len(tags)) + table + payload


def run_logged(command, log_path, environment, timeout):
    with log_path.open("a") as log:
        print("$ " + shlex.join(map(str, command)), file=log, flush=True)
        subprocess.run(
            list(map(str, command)), cwd=ROOT, env=environment,
            stdout=log, stderr=subprocess.STDOUT, timeout=timeout, check=True,
        )


def verify(scratch):
    library = ROOT / "core/target/release"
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
        DR_JOBS_PROBE_DIR=str(scratch / "files"),
        DR_JOBS_PROBE_RAW_DIR=str(scratch / "raw"),
        # The round-2 UI cases' photos, read in place (never copied).
        DR_JOBS_PROBE_FIXTURES=os.environ.get(
            "DR_JOBS_PROBE_FIXTURES", str(Path.home() / "devel/doctored-fixtures")),
        DR_PASTEBOARD_NAME=f"com.kgalligan.doctored.jobs-probe.{os.getpid()}",
        **preset_environment(scratch),
    )
    # Keep the real document type registrations, with a private preferences
    # domain. The copy is embedded in the probe, never written into the app.
    with info.open("rb") as source:
        probe_info = plistlib.load(source)
    probe_info["CFBundleIdentifier"] = "com.kgalligan.doctored.jobs-probe"
    info_copy = scratch / "Info.plist"
    with info_copy.open("wb") as destination:
        plistlib.dump(probe_info, destination)

    (scratch / "files").mkdir()
    (scratch / "printers").mkdir()
    # The installed-profile scan walks DR_PRINTERS_DIR, so this LUT is a listed destination.
    (scratch / "printers" / "synthetic-16-235.icc").write_bytes(synthetic_lut_profile())
    # The model store cases download through the app's own downloader from this server:
    # it serves what the probe writes under files/model-server and logs every request.
    model_log = scratch / "model-server.log"
    model_server, model_url = range_file_server.start(scratch / "files/model-server", model_log)
    try:
        environment["DR_JOBS_PROBE_MODEL_SERVER"] = model_url
        environment["DR_JOBS_PROBE_MODEL_LOG"] = str(model_log)

        # The Develop cases' camera fixtures, built by a child process so that
        # `scripts/` stays off this process's sys.path. A failure here never ends
        # the run: the child logs `SKIP <file>` and only the Develop case whose
        # file is absent fails.
        fixtures_log = scratch / "raw-fixtures.log"
        try:
            with fixtures_log.open("w") as log:
                subprocess.run(
                    [sys.executable, str(HERE / "raw_fixtures.py"), str(scratch / "raw")],
                    cwd=ROOT, env=environment, stdout=log, stderr=subprocess.STDOUT,
                    timeout=120, check=False)
        except (OSError, subprocess.SubprocessError) as error:
            print(f"RAW fixtures were not built: {error}", flush=True)
        if fixtures_log.is_file():
            print(fixtures_log.read_text(errors="replace"), end="", flush=True)

        build_log = scratch / "build.log"
        binary = scratch / "probe"
        build_only = probe_build.take_build_only(environment)
        probe_build.build(
            app_sources=probe_build.app_sources(), sources=probe_build.probe_sources("jobs-probe"),
            bridging_header=ROOT / "app/Bridging/Doctored-Bridging-Header.h",
            library=library / "libdoctored_core.a", info_plist=info_copy,
            output=binary, log=build_log, env=environment, timeout=600)
        if build_only:
            print(f"build only: {binary}", flush=True)
            return

        run_log = scratch / "run.log"
        run_logged([
            binary, "-ApplePersistenceIgnoreState", "YES",
            "-ColorWorkingSpace", "srgb",
        ], run_log, environment, RUN_TIMEOUT_SECONDS)
    finally:
        model_server.shutdown()
    print(run_log.read_text(errors="replace"), end="")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true", help="Keep scratch outputs after success too.")
    arguments = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("This probe requires macOS, AppKit and the Apple Silicon build toolchain.")

    with probe_scratch.scratch_directory("rasterize-jobs-probe-", keep=arguments.keep) as scratch:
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
