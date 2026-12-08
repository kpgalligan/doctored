#!/usr/bin/env python3
"""MCP drive for `straighten_layers`' `crop`, the Ruler tool's Crop option, against the Debug app.

The picture is 300 x 200: red rising across, green rising down, blue 90, and a red 40 x 40 square at
(40, 30). The line is (20, 40)-(280, 66), about 5.7 degrees downhill to the right.

- "rgb8 crop": `straighten_layers` with `crop: true` makes the canvas `fit_crop`'s box for the line,
  answers `rotation` equal to `fit_crop`'s angle (within 1e-9), renders exactly as a twin's `crop`
  at that box and angle, adds one history step named "Straighten Layer", and one `undo` gives back
  the 300 x 200 source render.
- "rgb8 no crop": `crop` left out and `crop: false` both keep 300 x 200, render alike and add one
  "Straighten Layer" step each.
- "refusals": `crop: true` with `layers`, and `crop: "maybe"`, refuse with their sentences and add
  no step.
- "rgb16 crop": "rgb8 crop" after `convert_precision mode=rgba16 flatten=true` on both copies.
- "bitmap": on a Bitmap document (`convert_mode gray`, then `convert_mode bitmap
  method=threshold`) `crop` left out and `crop: true` both crop to `fit_crop`'s size; `crop: false`
  refuses with the Bitmap sentence.

The app is this script's own child (`phase5_support.App`). Prints one PASS line per case and a FAIL
line for a case that raised; exits non-zero unless every case passes. `--cases` runs some.
"""
import argparse
import hashlib
import os
from pathlib import Path
import sys
import tempfile
import traceback

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
os.environ.setdefault('DR_BACKGROUND', '1')
from phase5_support import App  # noqa: E402
from verify_phase1 import png  # noqa: E402

WIDTH, HEIGHT = 300, 200
LINE = [20, 40, 280, 66]
LAYERS_REFUSAL = ("straighten_layers with crop turns every layer, as the Crop tool's straighten "
                  "does; leave out layers.")
BITMAP_REFUSAL = ("A Bitmap document's Straighten Layer always crops: its one layer cannot turn "
                  "inside the canvas without corners no bit describes.")
CROP_REFUSAL = "crop must be true or false."
RESULTS = []


def picture():
    out = bytearray()
    for y in range(HEIGHT):
        for x in range(WIDTH):
            if 40 <= x < 80 and 30 <= y < 70:
                out += bytes((255, 0, 0, 255))
            else:
                out += bytes((x * 255 // (WIDTH - 1), y * 255 // (HEIGHT - 1), 90, 255))
    return bytes(out)


class Drive:
    def __init__(self, app, folder):
        self.app = app
        self.folder = folder
        self.pixels = picture()
        self.opened = 0

    def call(self, tool, **arguments):
        return self.app.call(tool, **arguments)

    def refused(self, tool, **arguments):
        return self.app.client.call(tool, fail=True, **arguments)

    def open(self, depth=8):
        # A file of its own each time: opening a path already open answers that document.
        self.opened += 1
        path = self.folder / f'ramps-{self.opened}.png'
        png(path, WIDTH, HEIGHT, self.pixels)
        doc = self.call('open_document', path=str(path))['document']['id']
        if depth == 16:
            self.call('convert_precision', document_id=doc, mode='rgba16', flatten=True)
        return doc

    def close(self, *docs):
        for doc in docs:
            self.call('close_document', document_id=doc, discard_changes=True)

    def size(self, doc):
        summary = next(d for d in self.call('list_documents')['documents'] if d['id'] == doc)
        return summary['width'], summary['height']

    def digest(self, doc):
        reply = self.app.client.rpc('tools/call', {'name': 'render', 'arguments': {
            'document_id': doc, 'max_side': 4096}})
        assert not reply.get('isError'), reply
        data = next(c['data'] for c in reply['content'] if c['type'] == 'image')
        return hashlib.sha256(data.encode()).hexdigest()

    def history(self, doc):
        report = self.call('list_history', document_id=doc)
        current = next(s['name'] for s in report['states'] if s['current'])
        return report['undo_count'], current

    def straighten(self, doc, **extra):
        x0, y0, x1, y1 = LINE
        return self.call('straighten_layers', document_id=doc, x0=x0, y0=y0, x1=x1, y1=y1,
                         **extra)

    def fit(self, doc):
        return self.call('fit_crop', document_id=doc, line=LINE)


def crop_case(drive, depth):
    doc, twin = drive.open(depth), drive.open(depth)
    source = drive.digest(doc)
    fit = drive.fit(twin)
    drive.call('crop', document_id=twin, x=fit['x'], y=fit['y'], width=fit['width'],
               height=fit['height'], angle=fit['angle'])
    steps, _ = drive.history(doc)
    reply = drive.straighten(doc, crop=True)
    assert drive.size(doc) == (fit['width'], fit['height']), (drive.size(doc), fit)
    assert abs(reply['rotation'] - fit['angle']) < 1e-9, (reply, fit)
    assert drive.digest(doc) == drive.digest(twin), 'the straightened crop renders as the twin'
    after, name = drive.history(doc)
    assert (after, name) == (steps + 1, 'Straighten Layer'), (steps, after, name)
    drive.call('undo', document_id=doc)
    assert drive.size(doc) == (WIDTH, HEIGHT) and drive.digest(doc) == source, 'undo'
    drive.close(doc, twin)
    return fit


def run(drive, wanted):
    def case(name, body):
        if wanted and name not in wanted:
            return
        try:
            detail = body()
            RESULTS.append(True)
            print(f'PASS {name}: {detail}', flush=True)
        except Exception:
            RESULTS.append(False)
            print(f'FAIL {name}: {traceback.format_exc()}', flush=True)

    def rgb_crop(depth):
        fit = crop_case(drive, depth)
        return (f'{depth}-bit crop: true is fit_crop\'s {fit["width"]} x {fit["height"]} at '
                f'({fit["x"]}, {fit["y"]}), {fit["angle"]:.6f} degrees, the twin\'s crop, one '
                f'"Straighten Layer" step, undone whole')

    def no_crop():
        plain, off = drive.open(), drive.open()
        for doc, extra in ((plain, {}), (off, {'crop': False})):
            steps, _ = drive.history(doc)
            drive.straighten(doc, **extra)
            assert drive.size(doc) == (WIDTH, HEIGHT), (extra, drive.size(doc))
            after, name = drive.history(doc)
            assert (after, name) == (steps + 1, 'Straighten Layer'), (extra, steps, after, name)
        assert drive.digest(plain) == drive.digest(off), 'crop false is crop left out'
        drive.close(plain, off)
        return 'crop left out and crop: false keep 300 x 200 alike, one "Straighten Layer" step'

    def refusals():
        doc = drive.open()
        steps = drive.history(doc)
        x0, y0, x1, y1 = LINE
        line = dict(document_id=doc, x0=x0, y0=y0, x1=x1, y1=y1)
        layers = drive.refused('straighten_layers', crop=True, layers=[0], **line)
        assert layers == LAYERS_REFUSAL, layers
        maybe = drive.refused('straighten_layers', crop='maybe', **line)
        assert maybe == CROP_REFUSAL, maybe
        assert drive.history(doc) == steps and drive.size(doc) == (WIDTH, HEIGHT), 'no step'
        drive.close(doc)
        return 'layers with crop and crop "maybe" refuse by name, no step'

    def bitmap():
        rgb = drive.open()
        fit = drive.fit(rgb)
        drive.close(rgb)
        doc = drive.open()
        drive.call('convert_mode', document_id=doc, mode='gray')
        drive.call('convert_mode', document_id=doc, mode='bitmap', method='threshold')
        for extra in ({}, {'crop': True}):
            drive.straighten(doc, **extra)
            assert drive.size(doc) == (fit['width'], fit['height']), (extra, drive.size(doc), fit)
            drive.call('undo', document_id=doc)
            assert drive.size(doc) == (WIDTH, HEIGHT), (extra, 'undo')
        steps = drive.history(doc)
        x0, y0, x1, y1 = LINE
        off = drive.refused('straighten_layers', document_id=doc, x0=x0, y0=y0, x1=x1, y1=y1,
                            crop=False)
        assert off == BITMAP_REFUSAL, off
        assert drive.history(doc) == steps and drive.size(doc) == (WIDTH, HEIGHT), 'no step'
        drive.close(doc)
        return (f'Bitmap crops to {fit["width"]} x {fit["height"]} with crop left out or true; '
                'crop: false refuses')

    case('rgb8 crop', lambda: rgb_crop(8))
    case('rgb8 no crop', no_crop)
    case('refusals', refusals)
    case('rgb16 crop', lambda: rgb_crop(16))
    case('bitmap', bitmap)


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--output', type=Path, default=None,
                        help='where files are written; a fresh temporary folder by default')
    parser.add_argument('--cases', default='',
                        help='comma-separated case names; default all')
    arguments = parser.parse_args()
    output = (arguments.output or Path(tempfile.mkdtemp(prefix='rz-straighten-crop-')))
    output = output.expanduser().resolve()
    if output.is_relative_to(ROOT):
        parser.error('output must be outside the repository')
    output.mkdir(parents=True, exist_ok=True)
    wanted = {name.strip() for name in arguments.cases.split(',') if name.strip()}
    with App(output / 'app', output / 'recovery', interval=600) as app:
        run(Drive(app, output), wanted)
    raise SystemExit(0 if RESULTS and all(RESULTS) else 1)


if __name__ == '__main__':
    main()
