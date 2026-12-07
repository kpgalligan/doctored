#!/usr/bin/env python3
"""Publishes the feature videos to Bunny Stream (designs/demo-video-driver.md).

    python3 scripts/demo-video/publish.py [--only SLUG ...] [--dry-run] [--force] [--check]

For each video of the catalog ($DR_DEMO_VIDEOS/catalog.json, default
~/devel/doctored-videos; catalog.py writes it) whose `status` is "ready" and whose
`hosting.bunny` is null, it creates a video in the Stream library (titled from
out/<slug>/<slug>.youtube.json), uploads out/<slug>/<slug>.mp4, writes
{"library": "<id>", "video": "<guid>"} into that entry's `hosting.bunny` at once (so a re-run
skips it) and adds the English captions (<slug>.srt, labelled "English"). Once every upload is
in, it waits for Bunny to encode each video, then uploads its thumbnail (<slug>.thumbnail.png)
and sets its chapters from the sidecar's `chapters`, each ending where the next starts and the
last at the length Bunny reports. A video whose status is anything but "ready" is never
uploaded. A video already on Bunny that has no chapters or no English captions there (its run
ended before the encode did) is picked up again: the run adds what is missing once Bunny has
encoded it. Afterwards run catalog.py (it keeps `hosting`) and pages.py, whose pages then
embed Bunny's player.

    --only SLUG ...  only these videos
    --dry-run        list what a run would do, and check the Keychain entries; changes nothing
    --force          re-upload the --only videos that are already on Bunny: the old Bunny
                     video is deleted first
    --check          list the catalog's videos with their state on Bunny (status, length,
                     captions, chapters) and what a plain run would still do for each
    --wait MINUTES   how long the run waits for encodes after its last upload (default 120);
                     --wait 0 finishes only the videos Bunny has already encoded

A video is never uploaded twice without --force. One Bunny has not yet encoded keeps its
captions but has no thumbnail or chapters; --check says so, and a plain run once Bunny has
encoded it sets them (`publish.py --wait 0` when --check shows it finished).

Credentials. Two items in the login Keychain, service "doctored-demo-video", both from the
Stream library's API page in Bunny's dashboard (Stream, the library, API):

- account "bunny-library": the Video Library ID (a number; not secret);
- account "bunny-stream-key": the library's API Key (secret).

    security add-generic-password -s doctored-demo-video -a bunny-library -w <library id>
    security add-generic-password -s doctored-demo-video -a bunny-stream-key -w

The second command ends with -w and no value, so `security` prompts for the key and it never
appears on a command line or in the shell's history. This script reads both with `security
find-generic-password`, keeps the key in memory, sends it only in the AccessKey header of its
requests to video.bunnycdn.com, and never prints it, logs it or hands it to another process.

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

VIDEOS = Path(os.environ.get("DR_DEMO_VIDEOS", "~/devel/doctored-videos")).expanduser()
CATALOG = VIDEOS / "catalog.json"
API = "https://video.bunnycdn.com"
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
    """The Keychain item's value, read once. A missing item ends the run naming the item."""
    if account not in _secrets:
        found = subprocess.run(["security", "find-generic-password", "-s", KEYCHAIN_SERVICE,
                                "-a", account, "-w"], capture_output=True, text=True)
        if found.returncode != 0 or not found.stdout.strip():
            raise SystemExit(f"publish: no login Keychain item service {KEYCHAIN_SERVICE}, "
                             f"account {account} (this script's docstring says how to add it)")
        _secrets[account] = found.stdout.strip()
    return _secrets[account]


def library_id():
    library = keychain(LIBRARY_ACCOUNT)
    if not library.isdigit():
        raise SystemExit(f"publish: the Keychain's {LIBRARY_ACCOUNT} is not a library id "
                         "(digits)")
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


def record_hosting(slug, ids):
    """Sets `slug`'s hosting.bunny to `ids` in catalog.json: the file is read again and written
    back as catalog.py writes it, through a temporary file, so nothing else in it changes."""
    catalog = read_json(CATALOG)
    entry = next((v for v in catalog.get("videos", []) if v.get("slug") == slug), None)
    if entry is None:
        raise SystemExit(f"publish: {slug} is no longer in {CATALOG}")
    entry["hosting"] = dict(entry.get("hosting") or {"bunny": None, "youtube": None},
                            bunny=ids)
    handle, temporary = tempfile.mkstemp(dir=CATALOG.parent, prefix=".catalog.", suffix=".json")
    with os.fdopen(handle, "w", encoding="utf-8") as f:
        json.dump(catalog, f, indent=1, ensure_ascii=False)
    os.chmod(temporary, CATALOG.stat().st_mode & 0o777)
    os.replace(temporary, CATALOG)


def chapter_list(chapters, length):
    """Bunny's chapters (whole seconds) from the sidecar's [{at, name}]: each ends where the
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
        folder = VIDEOS / "out" / self.slug
        sidecar = read_json(folder / f"{self.slug}.youtube.json")
        self.title = sidecar.get("title") or entry.get("title") or self.slug
        self.seconds = sidecar.get("seconds") or entry.get("seconds") or 0
        self.chapters = sidecar.get("chapters") or entry.get("chapters") or []

        def file(key, default):
            return VIDEOS / entry[key] if entry.get(key) else folder / default

        self.movie = file("movie", f"{self.slug}.mp4")
        self.captions = file("captions", f"{self.slug}.srt")
        self.thumbnail = file("thumbnail", f"{self.slug}.thumbnail.png")
        self.old = (entry.get("hosting") or {}).get("bunny")
        self.library = self.guid = None
        self.uploaded_at = None
        self.encode_seconds = None
        self.notes, self.problems = [], []

    def missing(self):
        return [str(p) for p in (self.movie, self.captions) if not p.exists()]


def delete_old(item):
    """Deletes the Bunny video the catalog names for `item` (--force) and clears the entry."""
    try:
        call("DELETE", video_path(item.old["library"], item.old["video"]))
        print(f"publish: {item.slug}: deleted the old Bunny video {item.old['video']}")
    except BunnyError as error:
        if "HTTP 404" not in str(error):
            raise
        print(f"publish: {item.slug}: the old Bunny video {item.old['video']} was already gone")
    record_hosting(item.slug, None)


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
    """For a video already on Bunny: True when it lacks its chapters or English captions there
    (complete() adds them once it is encoded)."""
    item.library, item.guid = str(item.old["library"]), item.old["video"]
    video = call("GET", video_path(item.library, item.guid))
    has_captions = any(c.get("srclang") == "en" for c in video.get("captions") or [])
    return not has_captions or (bool(item.chapters) and not video.get("chapters"))


def upload(item, library):
    """Creates the video, uploads the movie, records the hosting and adds the captions."""
    item.library = library
    created = call("POST", f"/library/{library}/videos", body={"title": item.title})
    item.guid = created.get("guid")
    if not item.guid:
        raise BunnyError(f"create video returned no guid: {created}")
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
    record_hosting(item.slug, {"library": library, "video": item.guid})
    print(f"publish: {item.slug}: uploaded {size / 1e6:.1f} MB in "
          f"{item.uploaded_at - started:.0f} s as {item.guid}", flush=True)
    add_captions(item)


def complete(item, video):
    """After encoding: the captions if missing, the thumbnail, the chapters, then one read back
    to confirm them."""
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
                item.encode_seconds = time.monotonic() - item.uploaded_at
                print(f"publish: {slug}: encoded about {item.encode_seconds:.0f} s after its "
                      "upload", flush=True)
            print(f"publish: {slug}: completed"
                  + (f"; problems: {item.problems}" if item.problems else ""), flush=True)
        elif status in FAILED:
            messages = [m.get("message") for m in video.get("transcodingMessages") or []]
            item.problems.append(f"encoding {STATUS[status]}: {messages}")
            del pending[slug]
            print(f"publish: {slug}: encoding {STATUS[status]}: {messages}", flush=True)
        else:
            going[slug] = (STATUS.get(status, status), video.get("encodeProgress"))
    return going


def check(entries, only):
    for entry in entries:
        slug = entry["slug"]
        if only and slug not in only:
            continue
        bunny = (entry.get("hosting") or {}).get("bunny")
        if not bunny:
            print(f"{slug:24} not on Bunny ({entry.get('status')})")
            continue
        try:
            video = call("GET", video_path(bunny["library"], bunny["video"]))
        except BunnyError as error:
            print(f"{slug:24} {bunny['video']}: {error}")
            continue
        captions = [c.get("srclang") for c in video.get("captions") or []]
        left = []
        if "en" not in captions:
            left.append("captions")
        if Item(entry).chapters and not video.get("chapters"):
            left.append("thumbnail and chapters")
        if not left:
            todo = "done"
        elif video.get("status") == FINISHED:
            todo = f"a plain run adds its {' and '.join(left)}"
        elif video.get("status") in FAILED:
            todo = f"encoding failed: --force --only {slug} uploads it again"
        else:
            todo = f"once encoded, a plain run adds its {' and '.join(left)}"
        print(f"{slug:24} {bunny['video']} {STATUS.get(video.get('status'))} "
              f"{video.get('encodeProgress')}%, {video.get('length')} s, captions {captions}, "
              f"{len(video.get('chapters') or [])} chapters, thumbnail "
              f"{video.get('thumbnailFileName')}: {todo}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--only", nargs="+", metavar="SLUG", help="only these videos")
    parser.add_argument("--dry-run", action="store_true", help="list what a run would do")
    parser.add_argument("--force", action="store_true",
                        help="re-upload the --only videos already on Bunny")
    parser.add_argument("--check", action="store_true",
                        help="list the catalog's videos with their state on Bunny")
    parser.add_argument("--wait", type=float, default=ENCODE_WAIT / 60, metavar="MINUTES",
                        help="how long to wait for encodes after the last upload (default "
                             f"{ENCODE_WAIT // 60}; 0 finishes only what Bunny has encoded)")
    args = parser.parse_args()
    if not CATALOG.exists():
        raise SystemExit(f"publish: no catalog at {CATALOG} (python3 scripts/demo-video/"
                         "catalog.py)")
    entries = read_json(CATALOG).get("videos", [])
    only = set(args.only or [])
    unknown = only - {e["slug"] for e in entries}
    if unknown:
        raise SystemExit(f"publish: not in the catalog: {', '.join(sorted(unknown))}")
    if args.force and not only:
        raise SystemExit("publish: --force re-uploads only the videos --only names")
    if args.check:
        return check(entries, only)

    library = library_id()
    keychain(KEY_ACCOUNT)
    todo, resume = [], []
    for entry in entries:
        if only and entry["slug"] not in only:
            continue
        if entry.get("status") != "ready":
            print(f"publish: {entry['slug']}: not uploaded, status {entry.get('status')!r}")
        elif (entry.get("hosting") or {}).get("bunny") and not args.force:
            item = Item(entry)
            try:
                if unfinished(item):
                    resume.append(item)
            except BunnyError as error:
                print(f"publish: {item.slug}: on Bunny, but {error}")
        else:
            todo.append(Item(entry))
    broken = {item.slug: item.missing() for item in todo + resume if item.missing()}
    if broken:
        raise SystemExit(f"publish: files missing: {broken}")
    if args.dry_run:
        print(f"publish: library {library}; the API key is in the Keychain")
        for item in todo:
            print(f"publish: would {'delete ' + item.old['video'] + ', then ' if item.old else ''}"
                  f"upload {item.slug} ({item.movie.stat().st_size / 1e6:.1f} MB) as "
                  f"{item.title!r}, captions {item.captions.name}, thumbnail "
                  f"{item.thumbnail.name if item.thumbnail.exists() else '(none)'}, "
                  f"{len(item.chapters)} chapters")
        for item in resume:
            print(f"publish: would finish {item.slug} ({item.guid}) once Bunny has encoded "
                  "it: thumbnail, chapters, and captions if missing")
        print(f"publish: {len(todo)} to upload, {len(resume)} to finish")
        return

    pending, done = {item.slug: item for item in resume}, list(resume)
    for item in resume:
        print(f"publish: {item.slug}: on Bunny without its chapters or captions; finishing it")
    for item in todo:
        try:
            if item.old:
                delete_old(item)
            upload(item, library)
        except BunnyError as error:
            item.problems.append(f"upload: {error}")
            print(f"publish: {item.slug}: FAILED {error}", flush=True)
            done.append(item)
            continue
        pending[item.slug] = item
        done.append(item)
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
        item.problems.append(f"still encoding after {args.wait:g} min (a later plain run "
                             "finishes it)")

    failed = [item for item in done if item.problems]
    for item in done:
        state = "FAILED" if item.problems else "ok"
        print(f"publish: {state} {item.slug} {item.guid or '-'}: "
              + "; ".join(item.problems + item.notes))
    print(f"publish: {len(done) - len(failed)} published, {len(failed)} with problems"
          + (f" ({', '.join(i.slug for i in failed)}; --force --only SLUG uploads one again)"
             if failed else ""))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
