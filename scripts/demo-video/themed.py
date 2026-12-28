"""The videos made with the feature-video skill, $DR_DEMO_VIDEOS/videos/<slug>/, for catalog.py,
publish.py and pages.py. Where that folder has a story.py, it is the video that is published;
out/<slug>/ (build.py's original look) is published only for a slug without one.

The finished movie is not kept: it can be built again from what the folder holds, so a video is
known by a fingerprint of those inputs, never of the movie.
"""

import hashlib
import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path

VIDEOS = Path(os.environ.get("DR_DEMO_VIDEOS", "~/devel/doctored-videos")).expanduser()


def folder(slug):
    return VIDEOS / "videos" / slug


def exists(slug):
    return (folder(slug) / "story.py").exists()


def movie(slug):
    return folder(slug) / "out" / f"{slug}.mp4"


def inputs(slug):
    """The files that decide what the movie shows and says: the script, its scenes, its footage
    and the lines voiced for it. A draft's free voice has no .json beside it, and a .fjcursor is
    already drawn into the footage."""
    root = folder(slug)
    voiced = [p for wav in (root / "work/voice").glob("*.wav")
              if (times := wav.with_suffix(".json")).exists() for p in (wav, times)]
    media = [p for name in ("graphics", "assets") for p in (root / name).rglob("*")
             if p.is_file() and p.suffix != ".fjcursor" and not p.name.startswith(".")]
    return sorted([root / "story.py", *media, *voiced])


def fingerprint(slug):
    total = hashlib.sha256()
    for path in inputs(slug):
        with open(path, "rb") as f:
            content = hashlib.file_digest(f, "sha256").hexdigest()
        total.update(f"{path.relative_to(folder(slug))} {content}\n".encode())
    return total.hexdigest()[:16]


def built(slug):
    """Whether the movie on this Mac is newer than everything it is made from."""
    made = movie(slug)
    return made.exists() and made.stat().st_mtime >= max(p.stat().st_mtime for p in inputs(slug))


def skill():
    """The feature-video skill's folder: $FEATURE_VIDEO_SKILL, a clone beside the videos, or the
    installed one."""
    named = os.environ.get("FEATURE_VIDEO_SKILL")
    for path in [named] if named else [VIDEOS.parent / "feature-video-skill/feature-video",
                                       "~/.claude/skills/feature-video"]:
        if (Path(path).expanduser() / "scripts/video.py").is_file():
            return Path(path).expanduser()
    raise SystemExit("no feature-video skill: clone github.com/kpgalligan/feature-video-skill "
                     "beside the videos, or set $FEATURE_VIDEO_SKILL to its feature-video folder")


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    quiet, sys.dont_write_bytecode = sys.dont_write_bytecode, True
    try:
        spec.loader.exec_module(module)
    finally:
        sys.dont_write_bytecode = quiet
    return module


def unvoiced(slug):
    """The lines a build would pay to voice (the key is the skill's voice.Line's)."""
    voice = load("skill_voice", skill() / "scripts/lib/voice.py")
    story = load("skill_story", folder(slug) / "story.py")
    key = lambda text: hashlib.sha256(
        f"elevenlabs|{voice.HOUSE_VOICE}|{voice.MODEL}|{text}".encode()).hexdigest()[:16]
    return [beat["say"] for beat in story.BEATS
            if not (folder(slug) / "work/voice" / f"{key(beat['say'])}.wav").exists()]


def build(slug, log):
    """Builds the movie with the skill, its output going to `log`. Returns what is wrong with it,
    or None."""
    with open(log, "w") as f:
        done = subprocess.run([sys.executable, str(skill() / "scripts/video.py"), "build",
                               str(folder(slug))], stdout=f, stderr=subprocess.STDOUT)
    said = Path(log).read_text(errors="replace").splitlines()
    if done.returncode or not movie(slug).exists():
        return f"the build failed: {said[-1] if said else 'no output'} ({log})"
    warnings = [line for line in said if line.startswith("GRAPHIC WARNING")]
    return f"{warnings[0]} ({log})" if warnings else None


def probe(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                          "stream=codec_name,width,height,r_frame_rate:format=duration", "-of",
                          "json", str(path)], check=True, capture_output=True, text=True).stdout
    found = json.loads(out)
    stream = found["streams"][0]
    return {"seconds": round(float(found["format"]["duration"]), 2),
            "codec": stream["codec_name"], "size": [stream["width"], stream["height"]],
            "fps": [int(n) for n in stream["r_frame_rate"].split("/")]}


def details(slug):
    """What the catalog says of a built video, from the files the skill writes beside it."""
    out = folder(slug) / "out"
    title, _, rest = (out / f"{slug}.youtube.txt").read_text(encoding="utf-8").partition("\n")
    # The text file leaves out chapters under 10 s, YouTube's rule; the plan has every beat. One
    # starts at its first caption, which the skill puts 0.35 s in.
    beats = [b for b in json.loads((folder(slug) / "work/final/plan.json").read_text())["beats"]
             if b.get("name")]
    return {"title": title.strip(), "description": rest.strip(),
            "chapters": [{"at": round(b["start"] + 0.35) if i else 0, "name": b["name"]}
                         for i, b in enumerate(beats)],
            "movie": movie(slug), "captions": out / f"{slug}.srt",
            "thumbnail": out / f"{slug}.thumbnail.png", **probe(movie(slug))}
