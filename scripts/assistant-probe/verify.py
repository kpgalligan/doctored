#!/usr/bin/env python3
"""Compile and run the Assistant panel probe (`main.swift`, `panel.swift`, `key_check.swift`).

Run `make rust project` first, and `make app-debug` (or pass --helper) for the key-check
suite. The linked probe is built by `scripts/probe_build.py` and cached under
`build/probe-cache`; the copy that runs and its logs live in a temporary directory
(`scripts/probe_scratch.py`): a pass removes it, on failure its logs and outputs stay and the
probe binary goes; `--keep` keeps everything. With `DR_PROBE_BUILD_ONLY=1` the runner stops after the build,
launching nothing, and removes its scratch directory unless --keep.

Two suites, each its own run of the probe with its own private folders
(`preset_environment`, so DR_ASSISTANT_DIR holds the API key file):

- `panel`: the helper is `fake-agent.sh`, copied to `<scratch>/panel/fake/doctored-agent`;
  the probe scripts its answers per case. The transcript's tool-call lines, the panel busy
  from Send, Stop before the turn starts, the growing message field, and the 401/403 states.
- `key-check`: the helper is the built doctored-agent (`--helper`, by default the Debug
  bundle's, refused when older than agent/), and DR_ASSISTANT_BASE_URL points at this
  runner's loopback stub, which answers `GET /v1/models` by the request's key: 200 for
  sk-ant-probe-accepted, 401 for -rejected, 403 for -forbidden, and a connection closed
  unanswered for -offline. Afterwards every request the stub saw must be
  `GET /v1/models?limit=1`, at least one per checked key and none with any other key (the
  remove case types none).

No instance of the app is launched, nothing leaves the machine, and the probe's windows stay
off screen without activating it. Exits 0 only when both suites print PASS lines and no FAIL.
"""

import argparse
import http.server
import importlib.util
import os
from pathlib import Path
import platform
import plistlib
import shlex
import shutil
import subprocess
import sys
import threading

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def _load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# Loaded by path so `scripts/` never shadows this probe's own modules on sys.path.
_isolation = _load("verification_isolation", ROOT / "scripts/verification_isolation.py")
preset_environment = _isolation.preset_environment
probe_build = _load("probe_build", ROOT / "scripts/probe_build.py")
# The scratch directory and what a run leaves of it.
probe_scratch = _load("probe_scratch", ROOT / "scripts/probe_scratch.py")
# verify_agent_helper imports app_under_test from scripts/.
sys.path.append(str(ROOT / "scripts"))
verify_agent_helper = _load("verify_agent_helper", ROOT / "scripts/verify_agent_helper.py")

# The stub's answer by key: (status, body), or None to close the connection unanswered.
MODELS_PAGE = (b'{"data":[{"type":"model","id":"claude-opus-5-5","display_name":"Claude Opus 5.5",'
               b'"created_at":"2026-01-01T00:00:00Z"}],"has_more":false,"first_id":"claude-opus-5-5",'
               b'"last_id":"claude-opus-5-5"}')
ANSWERS = {
    "sk-ant-probe-accepted": (200, MODELS_PAGE),
    "sk-ant-probe-rejected": (401, b'{"type":"error","error":{"type":"authentication_error",'
                                   b'"message":"invalid x-api-key"}}'),
    "sk-ant-probe-forbidden": (403, b'{"type":"error","error":{"type":"permission_error",'
                                    b'"message":"this key may not use the Models API"}}'),
    "sk-ant-probe-offline": None,
}


class Stub(http.server.ThreadingHTTPServer):
    """The Models API on 127.0.0.1, recording (method, path, key) for every request."""
    daemon_threads = True

    def __init__(self):
        self.requests = []
        self.lock = threading.Lock()
        super().__init__(("127.0.0.1", 0), StubHandler)

    @property
    def url(self):
        return f"http://127.0.0.1:{self.server_address[1]}"


class StubHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def _answer(self):
        authorization = self.headers.get("authorization", "")
        key = authorization[len("Bearer "):] if authorization.startswith("Bearer ") else \
            self.headers.get("x-api-key", "")
        with self.server.lock:
            self.server.requests.append((self.command, self.path, key))
        length = int(self.headers.get("content-length") or 0)
        if length:
            self.rfile.read(length)
        answer = ANSWERS.get(key, (404, b'{"type":"error","error":{"type":"not_found_error","message":"no"}}'))
        if answer is None:
            self.close_connection = True
            return
        status, body = answer
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.send_header("connection", "close")
        self.end_headers()
        self.wfile.write(body)

    do_GET = _answer
    do_POST = _answer


def environment(scratch, folder):
    folder.mkdir(parents=True, exist_ok=True)
    return dict(
        os.environ,
        CLANG_MODULE_CACHE_PATH=str(scratch / "clang-cache"),
        ANTHROPIC_API_KEY="dummy",
        DR_BACKGROUND="1",
        DR_AUTOMATION_ALERTS="record",
        DR_WORKING_LIMIT_BYTES=os.environ.get("DR_WORKING_LIMIT_BYTES", "2147483648"),
        DR_ACTIONS_DIR=str(folder / "actions"),
        DR_RECOVERY_DIR=str(folder / "recovery"),
        **preset_environment(folder),
    )


def run_suite(binary, suite, env, scratch):
    log_path = scratch / f"{suite}.log"
    command = [str(binary), "--suite", suite]
    with log_path.open("w") as log:
        print("$ " + shlex.join(command), file=log, flush=True)
        completed = subprocess.run(command, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT,
                                   timeout=300)
    output = log_path.read_text(errors="replace")
    print(f"--- {suite}")
    print("\n".join(line for line in output.splitlines() if line.startswith(("PASS ", "FAIL "))))
    if completed.returncode != 0 or "\nFAIL " in "\n" + output:
        raise RuntimeError(f"the {suite} suite failed (exit {completed.returncode}); log {log_path}")
    if "\nPASS " not in "\n" + output:
        raise RuntimeError(f"the {suite} suite ran no case; log {log_path}")


def verify(scratch, suites, helper):
    library = ROOT / "core/target/release"
    info = ROOT / "app/Info.plist"
    for required in [library / "libdoctored_core.a", info]:
        if not required.is_file():
            raise RuntimeError(f"Missing {required}; run `make rust project` first.")
    if "key-check" in suites:
        if not (helper.is_file() and os.access(helper, os.X_OK)):
            raise RuntimeError(f"no helper at {helper}; run `make app-debug` or pass --helper")
        verify_agent_helper.require_fresh(helper)

    build_env = environment(scratch, scratch / "build-env")
    with info.open("rb") as source:
        probe_info = plistlib.load(source)
    probe_info["CFBundleIdentifier"] = "com.kgalligan.doctored.assistant-probe"
    info_copy = scratch / "Info.plist"
    with info_copy.open("wb") as destination:
        plistlib.dump(probe_info, destination)
    binary = scratch / "probe"
    build_only = probe_build.take_build_only(build_env)
    probe_build.build(
        app_sources=probe_build.app_sources(), sources=probe_build.probe_sources("assistant-probe"),
        bridging_header=ROOT / "app/Bridging/Doctored-Bridging-Header.h",
        library=library / "libdoctored_core.a", info_plist=info_copy,
        output=binary, log=scratch / "build.log", env=build_env, timeout=600)
    if build_only:
        print(f"build only: {binary}", flush=True)
        return

    failures = []
    if "panel" in suites:
        folder = scratch / "panel"
        env = environment(scratch, folder)
        fake = folder / "fake"
        fake.mkdir()
        shutil.copyfile(HERE / "fake-agent.sh", fake / "doctored-agent")
        (fake / "doctored-agent").chmod(0o755)
        env["DR_ASSISTANT_HELPER"] = str(fake / "doctored-agent")
        try:
            run_suite(binary, "panel", env, scratch)
        except (RuntimeError, subprocess.SubprocessError) as error:
            failures.append(str(error))
    if "key-check" in suites:
        stub = Stub()
        thread = threading.Thread(target=stub.serve_forever, daemon=True)
        thread.start()
        env = environment(scratch, scratch / "key-check")
        env["DR_ASSISTANT_HELPER"] = str(helper)
        env["DR_ASSISTANT_BASE_URL"] = stub.url
        try:
            run_suite(binary, "key-check", env, scratch)
        except (RuntimeError, subprocess.SubprocessError) as error:
            failures.append(str(error))
        finally:
            stub.shutdown()
            stub.server_close()
        with stub.lock:
            requests = list(stub.requests)
        print("stub requests: " + ", ".join(f"{method} {path} {key}" for method, path, key in requests))
        wrong = [request for request in requests
                 if request[:2] != ("GET", "/v1/models?limit=1") or request[2] not in ANSWERS]
        unchecked = [key for key in ANSWERS if not any(request[2] == key for request in requests)]
        if wrong or unchecked:
            failures.append(f"the stub's requests: unexpected {wrong}, no request for {unchecked}")
        else:
            print("PASS stub: one GET /v1/models?limit=1 or more per checked key, none for the remove case")
    if failures:
        raise RuntimeError("; ".join(failures))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--suite", choices=["panel", "key-check", "both"], default="both")
    parser.add_argument("--helper", type=Path, default=None,
                        help="the doctored-agent for the key-check suite (default: the Debug bundle's)")
    parser.add_argument("--keep", action="store_true", help="Keep scratch outputs after success too.")
    arguments = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("This probe requires macOS, AppKit and the Apple Silicon build toolchain.")
    suites = ["panel", "key-check"] if arguments.suite == "both" else [arguments.suite]
    helper = (arguments.helper or verify_agent_helper.default_helper()).resolve()

    with probe_scratch.scratch_directory("doctored-assistant-probe-", keep=arguments.keep) as scratch:
        try:
            verify(scratch.path, suites, helper)
        except (OSError, RuntimeError, subprocess.SubprocessError) as error:
            print(f"Probe failed: {error}", file=sys.stderr)
            log = scratch.path / "build.log"
            if log.is_file() and not any((scratch.path / f"{suite}.log").is_file() for suite in suites):
                print("\nbuild.log (last 40 lines):", file=sys.stderr)
                print("\n".join(log.read_text(errors="replace").splitlines()[-40:]), file=sys.stderr)
            return 1
        scratch.passed()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
