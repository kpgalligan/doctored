#!/usr/bin/env python3
"""Publishes the feature videos to Bunny Stream (designs/demo-video-driver.md).

    python3 scripts/demo-video/publish.py [--changed] [--only SLUG ...] [--dry-run]
    python3 scripts/demo-video/publish.py --check | --clean-up [--dry-run]

Works from the catalog ($DR_DEMO_VIDEOS/catalog.json, default ~/devel/doctored-videos) and
uploads only videos whose `status` is "ready". A plain run uploads those that are not on Bunny;
--changed also replaces those whose script, scenes, footage or voice is no longer what was
published (themed.py's fingerprint). Movies are not kept, so one that is missing or older than
its inputs is built first with the feature-video skill. A build never voices a line here: a
story with unvoiced lines stops the run, because voicing costs credits and new words want
looking at.

Bunny documents no way to put a new movie under an old id, so a replacement gets its own:

1. the new movie is uploaded, and its id kept in the entry's `hosting.next`;
2. once Bunny has encoded it, it gets its captions, thumbnail and chapters;
3. only then does it become `hosting.bunny`, and the one it replaces joins `hosting.replaced`;
4. catalog.py and pages.py run, so the docs pages embed it;
5. when the docs site is live with those pages, --clean-up deletes the replaced ones from Bunny.

So a page never embeds a video that is gone or still encoding, and a run that stops part-way is
picked up by the next one without uploading anything twice.

    --changed        also replace the videos that changed since they were published
    --only SLUG ...  only these videos
    --force          build and upload the --only videos again, changed or not
    --dry-run        say what the run would do; changes nothing
    --check          list the catalog's videos with their state on Bunny
    --clean-up       delete replaced videos from Bunny, each only after its live docs page is
                     seen to embed the new one
    --wait MINUTES   how long the run waits for encodes after its last upload (default 120);
                     --wait 0 finishes only the videos Bunny has already encoded

Credentials. The login Keychain, service "doctored-demo-video", account "bunny-stream-key": the
Stream library's API Key (not its read-only one), from Bunny's dashboard (Stream, the library,
API).

    security add-generic-password -s doctored-demo-video -a bunny-stream-key -w

The command ends with -w and no value, so `security` prompts for the key and it never appears on
a command line or in the shell's history. This script reads it with `security
find-generic-password`, keeps it in memory, sends it only in the AccessKey header of its
requests to video.bunnycdn.com, and never prints it, logs it or hands it to another process. The
library's id is not secret: it is the one the catalog's videos are in, unless account
"bunny-library" names another.

Only documented endpoints of Bunny Stream's API are used (https://docs.bunny.net/reference/
video_createvideo and its neighbours; the OpenAPI document is
https://video.bunnycdn.com/openapi/bunnynet-video-api.public.json).
"""

import argparse
import base64
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

import themed

HERE = Path(__file__).resolve().parent
VIDEOS = themed.VIDEOS
CATALOG = VIDEOS / "catalog.json"
API = "https://video.bunnycdn.com"
SITE = "https://doctored.boppallewyn.com"
KEYCHAIN_SERVICE = "doctored-demo-video"
LIBRARY_ACCOUNT = "bunny-library"
KEY_ACCOUNT = "bunny-stream-key"
# VideoModelStatus in the OpenAPI document.
STATUS = {0: "created", 1: "uploaded", 2: "processing", 3: "transcoding", 4: "finished",
          5: "error", 6: "upload failed", 7: "JIT segmenting", 8: "JIT playlists created"}
FINISHED = 4
FAILED = {5, 6}
POLL_SECONDS = 20
# How long the run waits, after its last upload, for the encodes still going (Bunny queues a
# library's encodes; a re-run finishes any it gave up on).
ENCODE_WAIT = 120 * 60
# The socket timeout of one request (each read or write, not the whole upload).
TIMEOUT = 600

_secrets = {}


class BunnyError(Exception):
    pass


def keychain(account):
    """The Keychain item's value, read once; None when there is none."""
    if account not in _secrets:
        found = subprocess.run(["security", "find-generic-password", "-s", KEYCHAIN_SERVICE,
                                "-a", account, "-w"], capture_output=True, text=True)
        _secrets[account] = found.stdout.strip() if found.returncode == 0 else None
    return _secrets[account] or None


def need_key():
    if not keychain(KEY_ACCOUNT):
        raise SystemExit(f"publish: no login Keychain item service {KEYCHAIN_SERVICE}, account "
                         f"{KEY_ACCOUNT}. In a terminal, `security add-generic-password -s "
                         f"{KEYCHAIN_SERVICE} -a {KEY_ACCOUNT} -w` asks for it")


def library_id(entries):
    used = {str(ids["library"]) for e in entries
            if (ids := (e.get("hosting") or {}).get("bunny"))}
    library = keychain(LIBRARY_ACCOUNT) or (used.pop() if len(used) == 1 else "")
    if not library.isdigit():
        raise SystemExit("publish: which Stream library? Put its id (digits) in the Keychain, "
                         f"service {KEYCHAIN_SERVICE}, account {LIBRARY_ACCOUNT}")
    return library


def redact(text):
    """`text` with the API key taken out, should a reply ever echo it."""
    key = _secrets.get(KEY_ACCOUNT)
    return text.replace(key, "<key>") if key else text


def call(method, path, body=None, data=None, length=None, query=None):
    """One request to the Stream API: `body` goes as JSON, `data` (bytes or an open file of
    `length` bytes, streamed) as application/octet-stream. Returns the JSON reply ({} when
    empty); an HTTP error, a network error or a StatusModel whose `success` is false raises
    BunnyError."""
    url = API + path + ("?" + urllib.parse.urlencode(query) if query else "")
    headers = {"AccessKey": keychain(KEY_ACCOUNT), "Accept": "application/json",
               "User-Agent": "doctored-publish"}
    if body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    elif data is not None:
        headers["Content-Type"] = "application/octet-stream"
        headers["Content-Length"] = str(length if length is not None else len(data))
    request = urllib.request.Request(url, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
            raw = response.read()
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace").strip()[:400]
        raise BunnyError(redact(f"{method} {path}: HTTP {error.code}: {detail}")) from None
    except (urllib.error.URLError, OSError) as error:
        raise BunnyError(redact(f"{method} {path}: {error}")) from None
    reply = json.loads(raw) if raw.strip() else {}
    if isinstance(reply, dict) and reply.get("success") is False:
        raise BunnyError(redact(f"{method} {path}: {reply.get('message') or reply}"))
    return reply


def video_path(library, guid):
    return f"/library/{library}/videos/{urllib.parse.quote(guid)}"


def read_json(path):
    if not path.exists():
        return {}
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def record_hosting(slug, change):
    """Applies `change` to `slug`'s hosting in catalog.json: the file is read again and written
    back as catalog.py writes it, through a temporary file, so nothing else in it changes."""
    catalog = read_json(CATALOG)
    entry = next((v for v in catalog.get("videos", []) if v.get("slug") == slug), None)
    if entry is None:
        raise SystemExit(f"publish: {slug} is no longer in {CATALOG}")
    entry["hosting"] = dict(entry.get("hosting") or {"bunny": None, "youtube": None})
    change(entry["hosting"])
    handle, temporary = tempfile.mkstemp(dir=CATALOG.parent, prefix=".catalog.", suffix=".json")
    with os.fdopen(handle, "w", encoding="utf-8") as f:
        json.dump(catalog, f, indent=1, ensure_ascii=False)
    os.chmod(temporary, CATALOG.stat().st_mode & 0o777)
    os.replace(temporary, CATALOG)


def retire(hosting, key):
    """Moves the video under `key` to `replaced`, for --clean-up to delete."""
    old = hosting.pop(key, None)
    if old:
        hosting["replaced"] = hosting.get("replaced", []) + [
            {"library": old["library"], "video": old["video"]}]


def start_next(ids):
    def change(hosting):
        retire(hosting, "next")  # an upload whose inputs changed before it was finished
        hosting["next"] = ids
    return change


def publish_next(hosting):
    ids = hosting.pop("next")
    retire(hosting, "bunny")
    hosting["bunny"] = ids


def chapter_list(chapters, length):
    """Bunny's chapters (whole seconds) from the catalog's [{at, name}]: each ends where the
    next starts and the last at `length`; one that would end at or before its start goes."""
    marks = sorted((int(c["at"]), str(c["name"])) for c in chapters)
    result = []
    for i, (start, name) in enumerate(marks):
        end = min(marks[i + 1][0] if i + 1 < len(marks) else length, length)
        if end > start:
            result.append({"title": name[:255], "start": start, "end": end})
    return result


class Item:
    """One catalog video and what this run did with it."""

    def __init__(self, entry):
        self.slug = entry["slug"]
        self.themed = themed.exists(self.slug)
        self.source = themed.fingerprint(self.slug) if self.themed else None
        self.hosting = entry.get("hosting") or {}
        self.live, self.next = self.hosting.get("bunny"), self.hosting.get("next")
        self.library = self.guid = None
        self.replacing = False  # whether finishing it makes hosting.next the published one
        self.uploaded_at = None
        self.notes, self.problems = [], []
        self.describe(entry)

    def describe(self, entry):
        self.title = entry.get("title") or self.slug
        self.seconds = entry.get("seconds") or 0
        self.chapters = entry.get("chapters") or []
        self.movie, self.captions, self.thumbnail = (
            VIDEOS / (entry.get(key) or f"out/{self.slug}/{self.slug}{suffix}") for key, suffix in
            (("movie", ".mp4"), ("captions", ".srt"), ("thumbnail", ".thumbnail.png")))

    def changed(self):
        """Whether what is published was made from something else than what is here. A video in
        the original look has no fingerprint, so only --force replaces it."""
        return self.themed and (self.live or {}).get("source") != self.source

    def use(self, ids):
        self.library, self.guid = str(ids["library"]), ids["video"]
        return self


def add_captions(item):
    try:
        reply = call("POST", f"{video_path(item.library, item.guid)}/captions/en", body={
            "label": "English",
            "captionsFile": base64.b64encode(item.captions.read_bytes()).decode("ascii")})
        warnings = (reply.get("data") or {}).get("warningList")
        if warnings:
            item.notes.append(f"caption warnings: {warnings}")
    except BunnyError as error:
        item.problems.append(f"captions: {error}")


def unfinished(item):
    """For a published video: True when it lacks its chapters or English captions on Bunny."""
    video = call("GET", video_path(item.library, item.guid))
    has_captions = any(c.get("srclang") == "en" for c in video.get("captions") or [])
    return not has_captions or (bool(item.chapters) and not video.get("chapters"))


def upload(item, library):
    """Creates the video, uploads the movie, records it as the next one and adds the captions."""
    created = call("POST", f"/library/{library}/videos", body={"title": item.title})
    if not created.get("guid"):
        raise BunnyError(f"create video returned no guid: {created}")
    item.use({"library": library, "video": created["guid"]})
    size = item.movie.stat().st_size
    started = time.monotonic()
    try:
        with open(item.movie, "rb") as movie:
            call("PUT", video_path(library, item.guid), data=movie, length=size)
    except BunnyError:
        try:  # leave no empty video behind
            call("DELETE", video_path(library, item.guid))
        except BunnyError:
            pass
        raise
    item.uploaded_at = time.monotonic()
    item.replacing = True
    ids = {"library": library, "video": item.guid}
    if item.source:
        ids["source"] = item.source
    record_hosting(item.slug, start_next(ids))
    print(f"publish: {item.slug}: uploaded {size / 1e6:.1f} MB in "
          f"{item.uploaded_at - started:.0f} s as {item.guid}", flush=True)
    add_captions(item)


def complete(item, video):
    """After encoding: the captions if missing, the thumbnail, the chapters, then one read back
    to confirm them. A new video with all of them becomes the published one."""
    path = video_path(item.library, item.guid)
    if not any(c.get("srclang") == "en" for c in video.get("captions") or []):
        item.problems = [p for p in item.problems if not p.startswith("captions:")]
        add_captions(item)
    if item.thumbnail.exists():
        try:
            call("POST", f"{path}/thumbnail", data=item.thumbnail.read_bytes())
        except BunnyError as error:
            item.problems.append(f"thumbnail: {error}")
    else:
        item.notes.append("no thumbnail file; Bunny's own frame stays")
    length = int(video.get("length") or 0) or int(item.seconds)
    chapters = chapter_list(item.chapters, length)
    if chapters:
        try:
            call("POST", path, body={"chapters": chapters})
        except BunnyError as error:
            item.problems.append(f"chapters: {error}")
    try:
        final = call("GET", path)
    except BunnyError as error:
        item.problems.append(f"read back: {error}")
        return
    captions = [c.get("srclang") for c in final.get("captions") or []]
    if "en" not in captions:
        item.problems.append(f"captions not listed (Bunny lists {captions})")
    if len(final.get("chapters") or []) != len(chapters):
        item.problems.append(f"{len(final.get('chapters') or [])} chapters on Bunny, "
                             f"{len(chapters)} sent")
    item.notes.append(f"{final.get('length')} s, {final.get('width')}x{final.get('height')}, "
                      f"captions {captions}, {len(final.get('chapters') or [])} chapters, "
                      f"thumbnail {final.get('thumbnailFileName')}")
    if item.replacing and not item.problems:
        record_hosting(item.slug, publish_next)


def sweep(pending):
    """One pass over the videos still encoding: completes each that finished and drops each
    that failed. Returns {slug: (status, encodeProgress)} of those still going."""
    going = {}
    for slug, item in list(pending.items()):
        try:
            video = call("GET", video_path(item.library, item.guid))
        except BunnyError as error:
            print(f"publish: {slug}: {error} (asking again)", flush=True)
            continue
        status = video.get("status")
        if status == FINISHED:
            complete(item, video)
            del pending[slug]
            if item.uploaded_at is not None:
                print(f"publish: {slug}: encoded about "
                      f"{time.monotonic() - item.uploaded_at:.0f} s after its upload", flush=True)
            print(f"publish: {slug}: completed"
                  + (f"; problems: {item.problems}" if item.problems else ""), flush=True)
        elif status in FAILED:
            messages = [m.get("message") for m in video.get("transcodingMessages") or []]
            item.problems.append(f"encoding {STATUS[status]}: {messages}")
            if item.replacing:  # the next run uploads it again; the published one stays
                record_hosting(slug, lambda hosting: retire(hosting, "next"))
            del pending[slug]
            print(f"publish: {slug}: encoding {STATUS[status]}: {messages}", flush=True)
        else:
            going[slug] = (STATUS.get(status, status), video.get("encodeProgress"))
    return going


def check(entries):
    for entry in entries:
        item, states = Item(entry), []
        for name, ids in [("published", item.live), ("next", item.next),
                          *(("replaced", ids) for ids in item.hosting.get("replaced", []))]:
            if not ids:
                continue
            try:
                video = call("GET", video_path(ids["library"], ids["video"]))
            except BunnyError as error:
                states.append(f"{name} {ids['video']}: {error}")
                continue
            captions = [c.get("srclang") for c in video.get("captions") or []]
            states.append(f"{name} {ids['video']} {STATUS.get(video.get('status'))} "
                          f"{video.get('encodeProgress')}%, {video.get('length')} s, captions "
                          f"{captions}, {len(video.get('chapters') or [])} chapters")
        if item.changed():
            states.append("not what is here now: --changed publishes it")
        print(f"{item.slug:24} "
              + ("; ".join(states) or f"not on Bunny ({entry.get('status')})"))


def live_page(slug):
    """The docs site's page for a video as it is served now; "" when there is none."""
    url = f"{SITE}/videos/{slug}/"
    request = urllib.request.Request(url, headers={"User-Agent": "doctored-publish"})
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return response.read().decode(errors="replace")
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return ""
        raise BunnyError(f"{url}: HTTP {error.code}") from None
    except (urllib.error.URLError, OSError) as error:
        raise BunnyError(f"{url}: {error}") from None


def clean_up(entries, dry_run):
    """Deletes each replaced video, once the live page embeds the published one and not it."""
    kept = deleted = 0
    for item in map(Item, entries):
        replaced = item.hosting.get("replaced", [])
        if not replaced:
            continue
        in_use = [ids["video"] for ids in (item.live, item.next) if ids]
        try:
            page = live_page(item.slug)
        except BunnyError as error:
            print(f"publish: {item.slug}: kept, its page could not be read: {error}")
            kept += len(replaced)
            continue
        for old in replaced:
            guid = old["video"]
            if guid in in_use:
                raise SystemExit(f"publish: {item.slug}: {guid} is listed both as replaced and "
                                 f"in use; correct {CATALOG}")
            if guid in page or (item.live and item.live["video"] not in page):
                print(f"publish: {item.slug}: kept {guid}: the live page does not embed the new "
                      "video yet, so deploy the docs site first")
                kept += 1
                continue
            if dry_run:
                print(f"publish: {item.slug}: would delete {guid}")
                continue
            try:
                call("DELETE", video_path(old["library"], guid))
            except BunnyError as error:
                if "HTTP 404" not in str(error):
                    print(f"publish: {item.slug}: kept {guid}: {error}")
                    kept += 1
                    continue

            def forget(hosting, guid=guid):
                left = [ids for ids in hosting.pop("replaced", []) if ids["video"] != guid]
                if left:
                    hosting["replaced"] = left
            record_hosting(item.slug, forget)
            print(f"publish: {item.slug}: deleted {guid}")
            deleted += 1
    print(f"publish: {deleted} replaced videos deleted, {kept} kept")
    return 1 if kept else 0


def choose(entries, changed, force):
    """(to upload, to finish) of the catalog's videos."""
    todo, resume = [], []
    for entry in entries:
        if entry.get("status") != "ready":
            print(f"publish: {entry['slug']}: not uploaded, status {entry.get('status')!r}")
            continue
        item = Item(entry)
        if force:
            todo.append(item)
        elif item.next and item.next.get("source") == item.source:
            item.replacing = True
            resume.append(item.use(item.next))
        elif not item.live or (changed and item.changed()):
            todo.append(item)
        elif keychain(KEY_ACCOUNT) and not item.changed():
            try:
                if unfinished(item.use(item.live)):
                    resume.append(item)
            except BunnyError as error:
                print(f"publish: {item.slug}: on Bunny, but {error}")
    return todo, resume


def needs_build(item, force):
    return item.themed and (force or not themed.built(item.slug))


def build(items, force):
    """Builds the movies that are missing or out of date; answers the items that can go up."""
    good = []
    for item in items:
        if needs_build(item, force):
            print(f"publish: {item.slug}: building", flush=True)
            log = Path(tempfile.gettempdir()) / f"publish-{item.slug}.log"
            wrong = themed.build(item.slug, log)
            if wrong:
                item.problems.append(wrong)
                print(f"publish: {item.slug}: FAILED {wrong}", flush=True)
                continue
        good.append(item)
    return good


def script(name, *arguments):
    subprocess.run([sys.executable, str(HERE / name), *arguments], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--changed", action="store_true",
                        help="also replace the videos that changed since they were published")
    parser.add_argument("--only", nargs="+", metavar="SLUG", help="only these videos")
    parser.add_argument("--dry-run", action="store_true", help="say what the run would do")
    parser.add_argument("--force", action="store_true",
                        help="build and upload the --only videos again")
    parser.add_argument("--check", action="store_true",
                        help="list the catalog's videos with their state on Bunny")
    parser.add_argument("--clean-up", action="store_true",
                        help="delete replaced videos the live docs site no longer embeds")
    parser.add_argument("--wait", type=float, default=ENCODE_WAIT / 60, metavar="MINUTES",
                        help="how long to wait for encodes after the last upload (default "
                             f"{ENCODE_WAIT // 60}; 0 finishes only what Bunny has encoded)")
    args = parser.parse_args()
    if not CATALOG.exists():
        raise SystemExit(f"publish: no catalog at {CATALOG} (python3 scripts/demo-video/"
                         "catalog.py)")
    only = set(args.only or [])

    def chosen():
        return [e for e in read_json(CATALOG).get("videos", []) if not only or e["slug"] in only]

    entries = chosen()
    unknown = only - {e["slug"] for e in entries}
    if unknown:
        raise SystemExit(f"publish: not in the catalog: {', '.join(sorted(unknown))}")
    if args.force and not only:
        raise SystemExit("publish: --force uploads only the videos --only names")
    if args.check or not args.dry_run:
        need_key()
    if args.check:
        return check(entries)
    if args.clean_up:
        return clean_up(entries, args.dry_run)

    library = library_id(read_json(CATALOG).get("videos", []))
    todo, resume = choose(entries, args.changed, args.force)
    silent = {i.slug: lines for i in todo if needs_build(i, args.force)
              and (lines := themed.unvoiced(i.slug))}
    if silent:
        raise SystemExit("publish: these stories have lines nobody has voiced. Build each with "
                         "the feature-video skill, which pays for them, and look at its frames:\n"
                         + "\n".join(f"  {slug}: {len(lines)}, first {lines[0]!r}"
                                     for slug, lines in silent.items()))
    broken = {i.slug: gone for i in todo if not i.themed
              and (gone := [str(p) for p in (i.movie, i.captions) if not p.exists()])}
    if broken:
        raise SystemExit(f"publish: files missing: {broken}")
    if args.dry_run:
        print(f"publish: library {library}; the API key is "
              + ("in the Keychain" if keychain(KEY_ACCOUNT) else
                 "NOT in the Keychain, so videos already on Bunny were not looked at"))
        for item in todo:
            print(f"publish: would {'build and ' if needs_build(item, args.force) else ''}upload "
                  f"{item.slug} as {item.title!r}"
                  + (f", to replace {item.live['video']}" if item.live else ""))
        for item in resume:
            print(f"publish: would finish {item.slug} ({item.guid}) once Bunny has encoded it")
        print(f"publish: {len(todo)} to upload, {len(resume)} to finish")
        return 0

    done = resume + todo
    todo = build(todo, args.force)
    if any(item.themed for item in todo):
        script("catalog.py")  # what is uploaded is described from the movie just built
        fresh = {e["slug"]: e for e in chosen()}
        for item in todo:
            item.describe(fresh[item.slug])
    pending = {item.slug: item for item in resume}
    for item in resume:
        print(f"publish: {item.slug}: on Bunny but not finished; finishing it")
    for item in todo:
        try:
            upload(item, library)
        except BunnyError as error:
            item.problems.append(f"upload: {error}")
            print(f"publish: {item.slug}: FAILED {error}", flush=True)
            continue
        pending[item.slug] = item
        sweep(pending)
    sweep(pending)
    deadline = time.monotonic() + args.wait * 60
    rounds = 0
    while pending and time.monotonic() < deadline:
        time.sleep(POLL_SECONDS)
        going = sweep(pending)
        rounds += 1
        if going and rounds % 3 == 0:
            states = {}
            for state, progress in going.values():
                states.setdefault(state, []).append(progress or 0)
            print("publish: waiting on " + ", ".join(
                f"{len(p)} {state} (mean {sum(p) / len(p):.0f}%)" for state, p in states.items()),
                flush=True)
    for item in pending.values():
        item.problems.append(f"still encoding after {args.wait:g} min (the next run finishes it)")

    failed = [item for item in done if item.problems]
    for item in done:
        state = "FAILED" if item.problems else "ok"
        print(f"publish: {state} {item.slug} {item.guid or '-'}: "
              + "; ".join(item.problems + item.notes))
    if len(failed) < len(done):
        script("catalog.py")
        script("pages.py", "--catalog", str(CATALOG))
        print("publish: commit the catalog and the docs pages. Once the docs site is live with "
              "them, --clean-up deletes the replaced videos")
    print(f"publish: {len(done) - len(failed)} published, {len(failed)} with problems"
          + (f" ({', '.join(i.slug for i in failed)}; run it again)" if failed else ""))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
