#!/usr/bin/env python3
"""scripts/demo-video/publish.py against a stand-in for Bunny Stream on this Mac: no key, no
network, no build.

    python3 scripts/test_publish_videos.py
"""
import contextlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest import mock

sys.dont_write_bytecode = True
_home = tempfile.TemporaryDirectory()
os.environ["DR_DEMO_VIDEOS"] = _home.name  # before themed.py reads it
sys.path.insert(0, str(Path(__file__).resolve().parent / "demo-video"))
import publish  # noqa: E402
import themed  # noqa: E402

VIDEOS = Path(_home.name)
OLD = "old-guid"


class Bunny(BaseHTTPRequestHandler):
    """Holds videos the way Bunny does, and serves the docs site's pages."""
    videos, pages, refuse, encode_as = {}, {}, None, 4

    def reply(self, body, status=200):
        raw = body.encode() if isinstance(body, str) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def handle_any(self):
        data = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.path.startswith("/videos/"):
            page = self.pages.get(self.path.split("/")[2])
            return self.reply(page or "", 200 if page else 404)
        if self.command == self.refuse:
            return self.reply("refused", 401)
        parts = self.path.strip("/").split("/")  # library, <id>, videos, <guid>, <what>, <lang>
        if len(parts) == 3:
            guid = f"new-{len(self.videos)}"
            self.videos[guid] = {"title": json.loads(data)["title"], "status": 0}
            return self.reply({"guid": guid})
        video = self.videos.get(parts[3])
        if video is None:
            return self.reply("not found", 404)
        if self.command == "DELETE":
            del self.videos[parts[3]]
        elif self.command == "PUT":
            video.update(status=self.encode_as, movie=data, length=60)
        elif self.command == "POST" and len(parts) > 4:
            video.update({"captions": [{"srclang": "en"}]} if parts[4] == "captions"
                         else {"thumbnailFileName": "t.jpg"})
        elif self.command == "POST":
            video.update(json.loads(data))
        self.reply({k: v for k, v in video.items() if k != "movie"})

    do_GET = do_POST = do_PUT = do_DELETE = handle_any

    def log_message(self, *_):
        pass


class PublishTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), Bunny)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.address = f"http://127.0.0.1:{cls.server.server_port}"

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        Bunny.videos = {OLD: {"status": 4, "captions": [{"srclang": "en"}], "chapters": [1]}}
        Bunny.pages = {"tip": f"embed/1/{OLD}"}
        Bunny.refuse, Bunny.encode_as = None, 4
        self.folder = VIDEOS / "videos/tip"
        (self.folder / "out").mkdir(parents=True, exist_ok=True)
        (self.folder / "story.py").write_text('BEATS = [{"say": "Hello."}]\n')
        for name in ("tip.mp4", "tip.srt", "tip.thumbnail.png"):
            (self.folder / "out" / name).write_text(name)
        self.write({"bunny": {"library": "1", "video": OLD}, "youtube": None})
        self.scripts = []
        for patch in (mock.patch.multiple(publish, API=self.address, SITE=self.address,
                                          POLL_SECONDS=0, script=self.ran),
                      mock.patch.dict(publish._secrets, {publish.KEY_ACCOUNT: "secret",
                                                         publish.LIBRARY_ACCOUNT: None}),
                      mock.patch.object(themed, "unvoiced", return_value=[]),
                      mock.patch.object(themed, "build", side_effect=self.build)):
            patch.start()
            self.addCleanup(patch.stop)
        self.builds = []

    def write(self, hosting):
        out = "videos/tip/out/tip"
        publish.CATALOG.write_text(json.dumps({"videos": [{
            "slug": "tip", "title": "A tip", "status": "ready", "seconds": 60,
            "chapters": [{"at": 0, "name": "Intro"}, {"at": 20, "name": "Rest"}],
            "movie": f"{out}.mp4", "captions": f"{out}.srt", "thumbnail": f"{out}.thumbnail.png",
            "hosting": hosting}]}))

    def ran(self, name, *_):
        self.scripts.append(name)

    def build(self, slug, _log):
        self.builds.append(slug)
        themed.movie(slug).write_text("built")

    def hosting(self):
        return json.loads(publish.CATALOG.read_text())["videos"][0]["hosting"]

    def run_it(self, *arguments):
        self.said = io.StringIO()
        with mock.patch.object(sys, "argv", ["publish.py", *arguments]), \
                contextlib.redirect_stdout(self.said):
            return publish.main()

    def test_a_changed_video_is_replaced_and_the_old_one_stays_until_clean_up(self):
        self.assertEqual(self.run_it("--changed"), 0)
        hosting = self.hosting()
        self.assertEqual(hosting["bunny"], {"library": "1", "video": "new-1",
                                            "source": themed.fingerprint("tip")})
        self.assertEqual(hosting["replaced"], [{"library": "1", "video": OLD}])
        self.assertNotIn("next", hosting)
        self.assertEqual(Bunny.videos["new-1"]["movie"], b"tip.mp4")
        self.assertEqual(len(Bunny.videos["new-1"]["chapters"]), 2)
        self.assertEqual(self.scripts, ["catalog.py", "catalog.py", "pages.py"])
        self.assertEqual(self.builds, [])

        self.assertEqual(self.run_it("--clean-up"), 1)  # the live page still embeds the old one
        self.assertIn(OLD, Bunny.videos)
        Bunny.pages["tip"] = "embed/1/new-1"
        self.assertEqual(self.run_it("--clean-up", "--dry-run"), 0)
        self.assertIn(OLD, Bunny.videos)
        self.assertEqual(self.run_it("--clean-up"), 0)
        self.assertEqual(list(Bunny.videos), ["new-1"])
        self.assertNotIn("replaced", self.hosting())

        self.assertEqual(self.run_it("--changed"), 0)  # nothing left to do
        self.assertEqual(list(Bunny.videos), ["new-1"])

    def test_a_plain_run_and_a_dry_run_replace_nothing(self):
        before = publish.CATALOG.read_text()
        self.run_it()
        self.run_it("--changed", "--dry-run")
        self.assertIn("would upload tip", self.said.getvalue())
        self.assertEqual(list(Bunny.videos), [OLD])
        self.assertEqual(publish.CATALOG.read_text(), before)

    def test_a_missing_movie_is_built_first(self):
        themed.movie("tip").unlink()
        self.assertEqual(self.run_it("--changed"), 0)
        self.assertEqual(self.builds, ["tip"])
        self.assertEqual(Bunny.videos["new-1"]["movie"], b"built")

    def test_a_failed_build_uploads_nothing(self):
        themed.movie("tip").unlink()
        with mock.patch.object(themed, "build", return_value="GRAPHIC WARNING"):
            self.assertEqual(self.run_it("--changed"), 1)
        self.assertEqual(list(Bunny.videos), [OLD])

    def test_unvoiced_lines_stop_the_run_before_anything_is_built(self):
        themed.movie("tip").unlink()
        with mock.patch.object(themed, "unvoiced", return_value=["New words."]), \
                self.assertRaisesRegex(SystemExit, "New words"):
            self.run_it("--changed")
        self.assertEqual((self.builds, list(Bunny.videos)), ([], [OLD]))

    def test_a_refused_upload_keeps_the_published_video(self):
        for method in ("POST", "PUT"):
            Bunny.refuse = method
            self.assertEqual(self.run_it("--changed"), 1)
            self.assertEqual(self.hosting()["bunny"]["video"], OLD)
            self.assertEqual(list(Bunny.videos), [OLD])
        self.assertNotIn("secret", self.said.getvalue())

    def test_a_failed_encode_keeps_the_published_video(self):
        Bunny.encode_as = 5
        self.assertEqual(self.run_it("--changed"), 1)
        self.assertEqual(self.hosting()["bunny"]["video"], OLD)
        self.assertEqual(self.hosting()["replaced"], [{"library": "1", "video": "new-1"}])

    def test_an_unfinished_encode_is_picked_up_without_a_second_upload(self):
        Bunny.encode_as = 3
        self.assertEqual(self.run_it("--changed", "--wait", "0"), 1)
        self.assertEqual(self.hosting()["bunny"]["video"], OLD)
        self.assertEqual(self.hosting()["next"]["video"], "new-1")
        Bunny.videos["new-1"]["status"] = 4
        self.assertEqual(self.run_it("--changed"), 0)
        self.assertEqual(self.hosting()["bunny"]["video"], "new-1")
        self.assertEqual(sorted(Bunny.videos), ["new-1", OLD])

    def test_the_fingerprint_ignores_drafts_and_follows_what_is_seen_and_heard(self):
        first = themed.fingerprint("tip")
        voice = self.folder / "work/voice"
        voice.mkdir(parents=True, exist_ok=True)
        (voice / "draft.wav").write_text("say")
        self.assertEqual(themed.fingerprint("tip"), first)
        (voice / "draft.json").write_text("{}")
        self.assertNotEqual(themed.fingerprint("tip"), first)
        for path in voice.iterdir():
            path.unlink()


if __name__ == "__main__":
    unittest.main()
