"""A private Frame Job for a take: launched from this shell on a scratch socket, so it
records under the terminal's Screen Recording grant and never binds the person's own
socket (Frame Job's CLAUDE.md, "RC_AGENT_SOCKET"). Its MCP endpoint is HTTP over that
socket, like Doctored's, plus an `initialize` handshake and a session header.
"""

import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from mcp_client import _UnixHTTPConnection, remove_scratch, scratch_socket  # noqa: E402

APP = "/Applications/Frame Job.app/Contents/MacOS/Frame Job"
TICKS = 600_000  # Frame Job's time unit: ticks per second


def ticks(seconds):
    return int(round(seconds * TICKS))


class ToolError(Exception):
    pass


class FrameJob:
    def __init__(self, log_path, binary=APP):
        self.socket = scratch_socket(prefix="fj-")
        self.log = open(log_path, "w")
        self.process = subprocess.Popen(
            [binary, "-ApplePersistenceIgnoreState", "YES"], stdin=subprocess.DEVNULL,
            stdout=self.log, stderr=subprocess.STDOUT, start_new_session=True,
            env=dict(os.environ, RC_AGENT_SOCKET=str(self.socket)))
        self.session = None
        self.serial = 0
        self.lock = threading.Lock()
        deadline = time.monotonic() + 60
        while True:
            if self.process.poll() is not None:
                raise RuntimeError(f"Frame Job exited; see {log_path}")
            try:
                self._request("initialize", {
                    "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": {"name": "doctored-demo-video", "version": "1"}})
                break
            except OSError:
                if time.monotonic() > deadline:
                    raise
                time.sleep(0.2)
        self._post({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

    def _post(self, body, timeout=900):
        headers = {"Content-Type": "application/json",
                   "Accept": "application/json, text/event-stream"}
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        connection = _UnixHTTPConnection(str(self.socket), timeout)
        try:
            connection.request("POST", "/mcp", body=json.dumps(body).encode(), headers=headers)
            response = connection.getresponse()
            self.session = response.getheader("Mcp-Session-Id") or self.session
            raw = response.read().decode()
            status = response.status
        finally:
            connection.close()
        if status >= 400:
            raise RuntimeError(f"Frame Job HTTP {status}: {raw[:300]}")
        for line in raw.splitlines():
            if line.startswith("data:"):
                return json.loads(line[5:].strip())
        return json.loads(raw) if raw.strip() else None

    def _request(self, method, params):
        with self.lock:
            self.serial += 1
            serial = self.serial
        answer = self._post({"jsonrpc": "2.0", "id": serial, "method": method, "params": params})
        if answer is None or "error" in answer:
            raise RuntimeError(f"{method}: {answer}")
        return answer["result"]

    def call(self, tool, **arguments):
        result = self._request("tools/call", {"name": tool, "arguments": arguments})
        text = "".join(c.get("text", "") for c in result.get("content", []) if c.get("type") == "text")
        if result.get("isError"):
            raise ToolError(f"{tool}: {text}")
        try:
            return json.loads(text)
        except json.JSONDecodeError:
            return text

    def call_async(self, tool, **arguments):
        """Runs a blocking tool (record_screen) on a thread; join it, then read `.result`."""
        holder = threading.Thread()

        def run():
            try:
                holder.result = self.call(tool, **arguments)
            except Exception as error:  # surfaced by the caller after join()
                holder.result = error

        holder.run = run
        holder.start()
        return holder

    def stop(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                self.process.kill()
        self.log.close()
        remove_scratch(self.socket)
