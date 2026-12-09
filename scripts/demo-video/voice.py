#!/usr/bin/env python3
"""Narration: one line of text in, one WAV and its length out.

Two engines, named by a spec string (build.py's --voice, $DR_DEMO_VOICE or the story's
`voice`):

- `say` or `say:<voice>`: macOS `say` (Samantha by default), free, on every Mac.
- `elevenlabs:<voice id>`: ElevenLabs text to speech, a paid account's API key, read from
  $ELEVENLABS_API_KEY or else the login Keychain (service `doctored-demo-video`, account
  `elevenlabs`). Its model is $DR_DEMO_VOICE_MODEL (eleven_v4 by default). The request
  asks for character timestamps, kept beside the WAV, so captions start each sentence
  where it is spoken (`sentences`).

Every line is cached by its engine, voice, model and text, so a story re-voices only the
lines that changed. Each line is then mastered (`master`): compressed gently and normalized to
-16 LUFS with a -1.5 dBTP ceiling, so every voice reaches the mix at one level. The key is sent to ElevenLabs and to nothing else; it is never logged.

    python3 scripts/demo-video/voice.py --list                 # the account's voices
    python3 scripts/demo-video/voice.py --audition ID [ID …]   # one sample line per voice
"""

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

SAY_VOICE = "Samantha"
SAY_RATE = 172  # words per minute
MODEL = os.environ.get("DR_DEMO_VOICE_MODEL", "eleven_v4")
API = "https://api.elevenlabs.io"
KEYCHAIN = ("doctored-demo-video", "elevenlabs")  # service, account
SAMPLE = ("Curves is the most precise tone control in Doctored. Here is what a curve does, "
          "and how to use one as an adjustment layer.")


def duration(path):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path],
        check=True, capture_output=True, text=True)
    return float(out.stdout.strip())


# A mastered line's file is <key>.<MASTER>.wav; a new chain takes a new name.
MASTER = "m1"
# Speech peaks sit far above its loudness: ElevenLabs' lines measured -22 LUFS with peaks near
# -3 dBTP (2026-12-05). Raised to the export's -14 LUFS as they came, the whole mix took ~11 dB
# of gain and the music bed's peaks between lines went 7 dB into the export's limiter. A 3:1
# compressor from -24 dBFS narrows that range, and loudnorm brings the line to -16 LUFS.
MASTER_CHAIN = ("highpass=f=70,acompressor=threshold=0.063:ratio=3:attack=5:release=120,"
                "loudnorm=I=-16:TP=-1.5:LRA=11")


def master(raw):
    """The mastered copy of a raw line (same length and timing), made once."""
    out = raw[:-len(".wav")] + f".{MASTER}.wav"
    if not os.path.exists(out):
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", raw, "-af", MASTER_CHAIN,
                        "-ar", "48000", "-ac", "1", out], check=True)
    return out


def _alignment(wav):
    """The character timestamps saved with a line, by its cache key, or None."""
    path = Path(wav).parent / (Path(wav).name.split(".")[0] + ".alignment.json")
    if not path.exists():
        return None
    with open(path) as f:
        return json.load(f)


def speak(text, folder, spec="say"):
    """Returns (mastered wav path, seconds). Cached by the spec, the model and the text."""
    os.makedirs(folder, exist_ok=True)
    engine, _, voice = spec.partition(":")
    model = MODEL if engine == "elevenlabs" else f"rate {SAY_RATE}"
    key = hashlib.sha256(f"{engine}|{voice}|{model}|{text}".encode()).hexdigest()[:16]
    wav = os.path.join(folder, key + ".wav")
    if not os.path.exists(wav):
        if engine == "say":
            source = os.path.join(folder, key + ".aiff")
            subprocess.run(["say", "-v", voice or SAY_VOICE, "-r", str(SAY_RATE), "-o", source,
                            text], check=True)
        elif engine == "elevenlabs":
            if not voice:
                raise SystemExit("elevenlabs needs a voice id: elevenlabs:<voice id> "
                                 "(voice.py --list names them)")
            source = os.path.join(folder, key + ".mp3")
            answer = _post(f"/v1/text-to-speech/{voice}/with-timestamps",
                           {"text": text, "model_id": MODEL},
                           {"output_format": "mp3_44100_128"})
            with open(source, "wb") as f:
                f.write(base64.b64decode(answer["audio_base64"]))
            with open(os.path.join(folder, key + ".alignment.json"), "w") as f:
                json.dump(answer.get("alignment"), f)
        else:
            raise SystemExit(f"{spec}: the voice is say[:<voice>] or elevenlabs:<voice id>")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", source, "-ar", "48000", "-ac", "1",
                        wav], check=True)
        os.remove(source)
    wav = master(wav)
    return wav, duration(wav)


def sentences(wav, text, spoken):
    """The line's sentences as (start, end, sentence) in seconds from the line's start: where
    each is spoken when the engine gave character timestamps, else a share of the line's
    length by character count."""
    # A dotted initialism ("U.S. Web Coated") ends no sentence: colour-management's captions
    # split "Simulate U.S." from the rest of its line.
    parts = re.split(r"(?<=[.!?])(?<![A-Z]\.[A-Z]\.)\s+", text.strip())
    alignment = _alignment(wav)
    if alignment and "".join(alignment["characters"]) == text:
        starts, ends = alignment["character_start_times_seconds"], alignment["character_end_times_seconds"]
        out, at = [], 0
        for part in parts:
            begin = text.index(part, at)
            at = begin + len(part)
            out.append((starts[begin], ends[at - 1], part))
        return out
    total = sum(len(p) for p in parts)
    out, cursor = [], 0.0
    for part in parts:
        share = spoken * len(part) / total
        out.append((cursor, cursor + share, part))
        cursor += share
    return out


def cue_index(text, words, after=0):
    """Where `words` first occur at or after index `after` in the line, -1 when they do not: the
    one matcher of a cue and a `mark_words` word, for the take (`word_time`) and for the plan's
    check (`build.check_cues`). Case counts: ignoring it would move two recorded cues to an
    earlier word (batch_actions' "recording", puppet_warp's "Undo")."""
    return text.find(words, after)


def word_time(wav, text, spoken, words, after=0):
    """When `words`, their first occurrence at or after index `after` in the line, begin to be
    spoken, in seconds from the line's start, and the index just past them. Read from the
    character timestamps when the engine gave them, else estimated by character share."""
    index = cue_index(text, words, after)
    if index < 0:
        raise SystemExit(f"cue {words!r} is not in the line {text!r} (after character {after})")
    alignment = _alignment(wav)
    if alignment and "".join(alignment["characters"]) == text:
        return alignment["character_start_times_seconds"][index], index + len(words)
    return spoken * index / max(len(text), 1), index + len(words)


def _key():
    if os.environ.get("ELEVENLABS_API_KEY"):
        return os.environ["ELEVENLABS_API_KEY"]
    found = subprocess.run(["security", "find-generic-password", "-s", KEYCHAIN[0], "-a",
                            KEYCHAIN[1], "-w"], capture_output=True, text=True)
    if found.returncode != 0 or not found.stdout.strip():
        raise SystemExit("No ElevenLabs key: set ELEVENLABS_API_KEY, or add it to the login "
                         f"Keychain as service {KEYCHAIN[0]}, account {KEYCHAIN[1]}")
    return found.stdout.strip()


def _request(method, path, body=None, query=None):
    url = API + path + ("?" + urllib.parse.urlencode(query, doseq=True) if query else "")
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(url, data=data, method=method, headers={
        "xi-api-key": _key(), "Content-Type": "application/json", "Accept": "application/json"})
    try:
        with urllib.request.urlopen(request, timeout=120) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        raise SystemExit(f"ElevenLabs {method} {path}: HTTP {error.code}: "
                         f"{error.read().decode(errors='replace')[:400]}") from None


def _post(path, body, query=None):
    return _request("POST", path, body, query)


def voices():
    """The voices the account can use: the premade ones and its own."""
    found, token = [], None
    while True:
        query = {"page_size": 100}
        if token:
            query["next_page_token"] = token
        page = _request("GET", "/v2/voices", query=query)
        found += page.get("voices", [])
        token = page.get("next_page_token")
        if not page.get("has_more") or not token:
            return found


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--list", action="store_true", help="list the account's voices")
    parser.add_argument("--audition", nargs="+", metavar="VOICE_ID",
                        help="voice SAMPLE in each of these ElevenLabs voices")
    parser.add_argument("--text", default=SAMPLE, help="the audition line")
    options = parser.parse_args()
    if options.list:
        for v in sorted(voices(), key=lambda v: (v.get("category") or "", v.get("name") or "")):
            labels = ", ".join(f"{k} {w}" for k, w in sorted((v.get("labels") or {}).items()))
            print(f"{v['voice_id']}  {v.get('name')!s:<28} {v.get('category')!s:<12} {labels}")
    if options.audition:
        folder = Path(os.environ.get("DR_DEMO_VIDEOS", "~/devel/doctored-videos")).expanduser()
        folder = folder / "voices"
        for voice_id in options.audition:
            wav, seconds = speak(options.text, str(folder), f"elevenlabs:{voice_id}")
            named = folder / f"audition-{voice_id}.wav"
            if named.exists() or named.is_symlink():
                named.unlink()
            named.symlink_to(Path(wav).name)
            print(f"{named}  {seconds:.1f} s")


if __name__ == "__main__":
    sys.exit(main())
