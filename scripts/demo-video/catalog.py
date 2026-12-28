#!/usr/bin/env python3
"""Catalogs the built feature videos for publishing (designs/demo-video-driver.md).

    python3 scripts/demo-video/catalog.py

Reads every $DR_DEMO_VIDEOS/out/<slug>/ (default ~/devel/doctored-videos) that holds its
movie, <slug>.mp4: build.py's report.json, the <slug>.youtube.json sidecar, the captions,
the thumbnail and stills/contact.png when there is one. Joins each to its storyboard in
scripts/demo-video/stories (title card, format, docs pages, photo) and the photo's row in
photos/CREDITS.md, and writes catalog.json and CATALOG.md beside out/. Paths in both are
relative to that folder. A video made again with the feature-video skill (themed.py) is
described by that movie and the files beside it, not by the ones in out/.

Movies are not kept, so a video whose movie is not on this Mac keeps the entry it had.

Where a video is published is in each entry's `hosting` ({"bunny": null, "youtube": null}, which
publish.py and the owner fill in) and `status` ("ready" for a new entry). A re-run keeps
whatever those two hold in the catalog.json it replaces.
"""

import fnmatch
import importlib
import json
import os
import re
import sys
from pathlib import Path

import themed

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
VIDEOS = Path(os.environ.get("DR_DEMO_VIDEOS", "~/devel/doctored-videos")).expanduser()
SCREENS = REPO / "public-docs" / "screens"  # a page name is a file stem here
# A story that does not (yet) name its pages: the slugs whose storyboard is being redone.
PAGES_FALLBACK = {"develop-raw": ["develop", "raw-layer-editor"]}


def stories():
    """{slug: (module name, STORY)} for every storyboard that imports; one that does not is
    named on stderr and left out (another agent may be halfway through writing it)."""
    sys.path.insert(0, str(HERE / "stories"))
    found = {}
    for path in sorted((HERE / "stories").glob("*.py")):
        try:
            story = importlib.import_module(path.stem).STORY
        except Exception as error:  # noqa: BLE001 - any broken storyboard is only skipped
            print(f"catalog: stories/{path.name} does not import: {error}", file=sys.stderr)
            continue
        found[story["slug"]] = (path.stem, story)
    return found


def credits():
    """{photo file: credit} from photos/CREDITS.md: a table row's photographer, source and
    the row as written, or for a photo named in a paragraph instead (the owner's own RAWs),
    that paragraph as the note."""
    path = VIDEOS / "photos" / "CREDITS.md"
    if not path.exists():
        return {}
    rows = {}
    for line in path.read_text().splitlines():
        line = line.strip()
        row = re.match(r"\|\s*`([^`]+)`\s*\|\s*([^|]*?)\s*\|\s*([^|]*?)\s*\|$", line)
        if row:
            rows[row[1]] = {"photographer": row[2], "source": row[3], "row": line}
            continue
        for name in re.findall(r"`([^`/]+\.[A-Za-z0-9]+)`", line):
            rows.setdefault(name, {"photographer": None, "source": None, "note": line})
    return rows


def credit_for(photo, rows):
    """The credit row for `photo`: the row keyed by it exactly, else the first row whose key is
    a pattern it matches (`contact-demo/*.jpg` credits a folder of photos in one row)."""
    if photo in rows:
        return rows[photo]
    return next((row for key, row in rows.items()
                 if any(c in key for c in "*?[") and fnmatch.fnmatchcase(photo, key)), None)


def read_json(path):
    if not path.exists():
        return {}
    with open(path) as f:
        return json.load(f)


def relative(path):
    return str(path.relative_to(VIDEOS)) if path.exists() else None


def entry(folder, story, credit_rows, previous):
    slug = folder.name
    made = themed.details(slug) if themed.exists(slug) else None
    movie = made["movie"] if made else folder / f"{slug}.mp4"
    report = read_json(folder / "report.json")
    youtube = read_json(folder / f"{slug}.youtube.json")
    module, board = story if story else (None, {})
    export = report.get("export", {})
    loudness = export.get("loudness", {})
    pages = board.get("pages") or report.get("pages") or PAGES_FALLBACK.get(slug, [])
    unknown = [p for p in pages if not (SCREENS / f"{p}.md").exists()]
    if unknown:
        print(f"catalog: {slug}: no public-docs/screens page {unknown}", file=sys.stderr)
    # The photo the movie was built from (build.py's report), before the storyboard's, which a
    # retake in progress may have changed.
    photo = report.get("photo") or board.get("photo")
    card = board.get("title", {})
    old = previous.get(slug, {})
    entry = {
        "slug": slug,
        "title": youtube.get("title") or card.get("title") or slug,
        "feature": card.get("title"),
        "kicker": card.get("kicker"),
        "subtitle": card.get("subtitle"),
        "story": f"scripts/demo-video/stories/{module}.py" if module else None,
        "format": report.get("format") or youtube.get("format") or board.get("format", "long"),
        "seconds": youtube.get("seconds") or report.get("seconds"),
        "movie": relative(movie),
        "bytes": movie.stat().st_size,
        "captions": relative(folder / youtube.get("captions", f"{slug}.srt")),
        "thumbnail": relative(folder / youtube.get("thumbnail", f"{slug}.thumbnail.png")),
        "contact_sheet": relative(folder / "stills" / "contact.png"),
        "chapters": youtube.get("chapters", []),
        "description": youtube.get("description"),
        "tags": youtube.get("tags", []),
        "pages": pages,
        "photo": photo,
        "credit": credit_for(photo, credit_rows) if photo else None,
        "codec": export.get("codec") or export.get("preset"),
        "size": [export.get("width"), export.get("height")] if export.get("width") else None,
        "fps": export.get("fps"),
        "loudness": {"integrated_lufs": loudness.get("integrated_lufs"),
                     "true_peak_dbtp": loudness.get("true_peak_dbtp"),
                     "summary": loudness.get("summary")} if loudness else None,
        "built": report.get("built"),
        "owner_prefs_changed": report.get("take", {}).get("owner_prefs_changed"),
        # Whether the owner's own Doctored ran during the take (None for an older take).
        "owner_app_ran": report.get("take", {}).get("owner_app_ran"),
        "hosting": old.get("hosting") or {"bunny": None, "youtube": None},
        "status": old.get("status") or "ready",
    }
    if made:
        entry.update({key: made[key] for key in ("title", "description", "chapters", "seconds",
                                                 "codec", "size", "fps")},
                     captions=relative(made["captions"]), thumbnail=relative(made["thumbnail"]),
                     loudness=None)  # the report's is the original movie's
    return entry


def clock(seconds):
    if seconds is None:
        return "?"
    seconds = round(seconds)
    return "%d:%02d" % (seconds // 60, seconds % 60)


def markdown(videos, unbuilt):
    lines = ["# Doctored feature videos", "",
             "Written by `scripts/demo-video/catalog.py` from out/ and the storyboards; "
             "catalog.json holds the same entries. Paths are relative to this folder. "
             "Hosting and status live in catalog.json, and a re-run keeps them.", "",
             "| Video | Format | Length | Docs pages | Movie | Status |",
             "|---|---|---|---|---|---|"]
    for v in videos:
        lines.append(f"| {v['title']} (`{v['slug']}`) | {v['format']} | {clock(v['seconds'])} | "
                     f"{', '.join(v['pages']) or '-'} | {v['bytes'] / 1e6:.1f} MB | "
                     f"{v['status']} |")
    for v in videos:
        lines += ["", f"## {v['title']}", "",
                  f"- Slug `{v['slug']}`, {v['format']}, {clock(v['seconds'])}, "
                  f"{v['codec'] or '?'}"
                  + (f", {v['loudness']['summary']}" if v["loudness"] else ""),
                  f"- Movie `{v['movie']}`; captions `{v['captions']}`; thumbnail "
                  f"`{v['thumbnail']}`"
                  + (f"; contact sheet `{v['contact_sheet']}`" if v["contact_sheet"] else ""),
                  f"- Storyboard `{v['story']}`; docs pages: "
                  + (", ".join(f"`public-docs/screens/{p}.md`" for p in v["pages"]) or "none"),
                  f"- Photo `{v['photo']}`: " + credit_text(v["credit"]),
                  f"- Tags: {', '.join(v['tags'])}",
                  f"- Hosting: Bunny {v['hosting'].get('bunny') or '-'}, YouTube "
                  f"{v['hosting'].get('youtube') or '-'}",
                  "", "Description:", "", "```", v["description"] or "", "```"]
    if unbuilt:
        lines += ["", "## Storyboards without a movie", "",
                  ", ".join(f"`{s}`" for s in unbuilt)]
    return "\n".join(lines) + "\n"


def credit_text(credit):
    if not credit:
        return "no row in photos/CREDITS.md"
    if credit.get("photographer"):
        return f"{credit['photographer']} on Unsplash, {credit['source']}"
    return credit["note"]


def main():
    boards = stories()
    credit_rows = credits()
    catalog_path = VIDEOS / "catalog.json"
    previous = {v["slug"]: v for v in read_json(catalog_path).get("videos", [])}
    videos, fresh = [], []
    for folder in sorted(p for p in (VIDEOS / "out").glob("*") if p.is_dir()):
        slug = folder.name
        movie = themed.movie(slug) if themed.exists(slug) else folder / f"{slug}.mp4"
        if movie.exists():
            videos.append(entry(folder, boards.get(slug), credit_rows, previous))
            fresh.append(slug)
        elif slug in previous:
            videos.append(previous[slug])
        # Otherwise a video still being made, or one whose take failed.
    unbuilt = sorted(set(boards) - {v["slug"] for v in videos})
    with open(catalog_path, "w") as f:
        json.dump({"videos": videos, "storyboards_without_a_movie": unbuilt}, f, indent=1,
                  ensure_ascii=False)
    (VIDEOS / "CATALOG.md").write_text(markdown(videos, unbuilt))
    print(f"catalog: {len(videos)} videos in {catalog_path} and CATALOG.md; {len(fresh)} refreshed "
          f"({', '.join(fresh) or 'none'}), {len(videos) - len(fresh)} kept, their movies not on "
          "this Mac")


if __name__ == "__main__":
    main()
