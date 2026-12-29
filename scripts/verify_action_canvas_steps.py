#!/usr/bin/env python3
"""MCP drive for the canvas a relative or anchored Action step is measured from after a step that
changes the canvas (`ActionGeometry.canvasAfter`, a step's `canvas_after`), against the Debug app.

- **Recorded**: each command that changes the canvas (`COMMANDS`) is recorded with a rectangular
  selection after it. Played on a fresh copy of the document it was recorded on, that selection
  lands exactly where it was recorded, relative and anchored bottom-right. A step carries
  `canvas_after` exactly when its result depends on the picture. Trim and Reveal All, played on the
  same picture at twice the size, scale the selection by two.
- **Written by hand**: a step whose canvas follows from its arguments needs nothing more (the
  automatic size and numbers given as strings included). After a picture-dependent step with no
  `canvas_after` a relative step refuses, naming that step and the key, an absolute one still runs,
  and a later step that names the canvas size makes a relative step work again. A malformed
  `canvas_after` is refused by `save_action`.

The app is this script's own child (`phase5_support.App`). Prints one PASS line per check; exits
non-zero unless every line is PASS.
"""
import argparse
import os
from pathlib import Path
import random
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
os.environ.setdefault('DR_BACKGROUND', '1')
from phase5_support import App  # noqa: E402
from verify_phase1 import png  # noqa: E402

RESULTS = []
W, H = 1000, 800
QUAD = [[200, 200], [700, 200], [700, 600], [200, 600]]
LINE = {'x0': 0, 'y0': 0, 'x1': 1000, 'y1': 100}
ANCHOR = {'mode': 'anchor', 'anchor': 'bottom-right'}
RELATIVE = {'mode': 'relative'}
# name: (the document, the recorded call, whether the step must carry canvas_after)
COMMANDS = {
    'crop': ('framed', {'x': 0, 'y': 0, 'width': 500, 'height': 400}, False),
    'image_size': ('framed', {'width': 600, 'height': 300}, False),
    'canvas_size': ('framed', {'width': 1300, 'height': 700}, False),
    'rotate': ('framed', {'degrees': 90}, False),
    'rotate 10°': ('framed', {'degrees': 10}, False),
    'perspective_crop': ('framed', {'corners': QUAD, 'width': 510, 'height': 390}, False),
    'perspective_crop automatic': ('framed', {'corners': QUAD}, False),
    'straighten_layers': ('framed', {**LINE, 'crop': True}, False),
    'straighten_layers on a Bitmap document': ('bitmap', LINE, False),
    'trim': ('framed', {}, True),
    'reveal_canvas': ('hidden', {}, True),
    'auto_align_layers': ('pair', {'layers': [0, 1]}, True),
    'auto_blend_layers': ('pair', {'layers': [0, 1], 'method': 'panorama', 'align': True}, True),
}


def check(label, function):
    try:
        function()
        RESULTS.append(True)
        print(f'PASS: {label}', flush=True)
    except Exception as error:  # one failed check must not hide the others
        RESULTS.append(False)
        print(f'FAIL: {label} raised {type(error).__name__} — {str(error)[:700]}', flush=True)


def pair(folder):
    """Two 640 × 480 windows of one blocky picture, 60 px right and 24 px down of each other."""
    noise = random.Random(7)
    width, height, cell = 720, 520, 8
    tiles = [[bytes([noise.randrange(256) for _ in range(3)] + [255]) * cell
              for _ in range(width // cell)] for _ in range(height // cell)]
    rows = [b''.join(tiles[y // cell]) for y in range(height)]
    paths = []
    for n, (left, top) in enumerate([(0, 0), (60, 24)]):
        paths.append(folder / f'pair{n}.png')
        png(paths[-1], 640, 480,
            b''.join(row[left * 4:(left + 640) * 4] for row in rows[top:top + 480]))
    return [str(path) for path in paths]


def run(app, folder):
    files = pair(folder)

    def size(doc):
        shown = app.call('get_document', document_id=doc)
        shown = shown.get('document', shown)
        return shown['width'], shown['height']

    def make(kind, scale=1):
        if kind == 'pair':
            return app.call('load_files_into_stack', paths=files)['document']['id']
        if kind == 'hidden':  # a layer that reaches past the canvas on every side
            doc = app.call('new_document', width=1500 * scale, height=1200 * scale,
                           background='white')['document']['id']
            app.call('canvas_size', document_id=doc, width=W * scale, height=H * scale)
            return doc
        doc = app.call('new_document', width=W * scale, height=H * scale,
                       background='transparent' if kind == 'framed' else 'white')['document']['id']
        app.call('select_rect', document_id=doc, x=300 * scale, y=100 * scale,
                 width=500 * scale, height=400 * scale)
        app.call('fill_selection', document_id=doc, color='#C03020')
        app.call('deselect', document_id=doc)
        if kind == 'bitmap':
            app.call('convert_mode', document_id=doc, mode='gray', flatten=True)
            app.call('convert_mode', document_id=doc, mode='bitmap')
        return doc

    def selection(doc):
        box = app.call('get_selection', document_id=doc)['bounds']
        return tuple(box[key] for key in ('x', 'y', 'width', 'height'))

    def save(steps, canvas=(W, H)):
        app.call('save_action', name='Canvas', overwrite=True, steps=steps,
                 recorded_canvas={'width': canvas[0], 'height': canvas[1]})

    def play(doc):
        app.call('deselect', document_id=doc)
        return app.call('run_action', document_id=doc, name='Canvas')

    def lands(steps, kind, want, *, canvas=(W, H), scale=1):
        """`steps`, the last one in each mode, leaves the selection `want` on a new document."""
        problems = []
        for mode in (RELATIVE, ANCHOR):
            if scale != 1 and mode is ANCHOR:
                continue
            save([*steps[:-1], {**steps[-1], 'geometry': mode}], canvas)
            doc = make(kind, scale)
            ran = play(doc)
            if ran.get('ok') is not True:
                problems.append(f'{mode["mode"]}: {ran.get("failures", ran)}')
            elif selection(doc) != want:
                problems.append(f'{mode["mode"]}: {selection(doc)}, want {want}')
        assert not problems, '; '.join(problems)

    for name, (kind, arguments, depends) in COMMANDS.items():
        tool = name.split()[0]

        def recorded():
            doc = make(kind)
            canvas = size(doc)
            app.call('start_recording', discard=True)
            app.call(tool, document_id=doc, **arguments)
            width, height = size(doc)
            assert (width, height) != canvas, f'{tool} left the canvas at {canvas}'
            box = (width // 5, height // 4, width // 3, height // 3)
            app.call('select_rect', document_id=doc,
                     **dict(zip(('x', 'y', 'width', 'height'), box)))
            steps = app.call('stop_recording')['steps']
            assert [s['tool'] for s in steps] == [tool, 'select_rect'], steps
            lands(steps, kind, box, canvas=canvas)
            after = steps[0].get('canvas_after')
            assert after == ({'width': width, 'height': height} if depends else None), after
            if kind != 'pair' and depends:
                lands(steps, kind, tuple(2 * v for v in box), canvas=canvas, scale=2)
        check(f'Recorded: a selection after {name} lands where it was recorded', recorded)

    def select(x=100, y=100, width=200, height=200):
        return {'tool': 'select_rect',
                'arguments': {'x': x, 'y': y, 'width': width, 'height': height}}

    def written():
        box = (100, 100, 200, 200)
        for tool, arguments in [
                ('crop', {'x': 0, 'y': 0, 'width': '500', 'height': '400'}),
                ('perspective_crop', {'corners': QUAD}),
                ('perspective_crop', {'corners': QUAD, 'width': '450'}),
                ('straighten_layers', {**LINE, 'crop': 'true'})]:
            lands([{'tool': tool, 'arguments': arguments}, select()], 'framed', box)
        lands([{'tool': 'straighten_layers', 'arguments': LINE}, select()], 'bitmap', box)
    check('Written: a canvas the arguments give, automatic and as strings', written)

    def unknown():
        for tool, kind, arguments in [
                ('trim', 'framed', {}), ('reveal_canvas', 'hidden', {}),
                ('auto_align_layers', 'pair', {'layers': [0, 1]})]:
            first = {'tool': tool, 'arguments': arguments}
            save([first, {**select(), 'geometry': RELATIVE}])
            doc = make(kind)
            ran = play(doc)
            assert ran['ok'] is False and ran['stopped_at'] == 2, ran
            reason = ran['failures'][0]['reason']
            assert f'step 1 (\"{tool}\")' in reason and 'canvas_after' in reason, reason
            save([first, select()])
            doc = make(kind)
            ran = play(doc)
            assert ran['ok'] is True and selection(doc) == (100, 100, 200, 200), ran
        crop = {'tool': 'crop', 'arguments': {'x': 0, 'y': 0, 'width': 400, 'height': 300}}
        lands([{'tool': 'trim', 'arguments': {}}, crop, select()], 'framed', (100, 100, 200, 200))
    check('Written: a relative step after an unknown canvas refuses until a step names its size',
          unknown)

    def malformed():
        for value in [5, {'width': 10}, {'width': 0, 'height': 5}, {'width': 1.5, 'height': 5},
                      {'width': True, 'height': 5}]:
            said = app.client.call(
                'save_action', fail=True, name='Bad', overwrite=True,
                steps=[{'tool': 'trim', 'arguments': {}, 'canvas_after': value}])
            assert 'step 1' in said and 'canvas_after' in said, said
    check('Written: a malformed canvas_after is refused', malformed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=None,
                        help='where files are written; a fresh temporary folder by default')
    arguments = parser.parse_args()
    output = (arguments.output or Path(tempfile.mkdtemp(prefix='dr-canvas-steps-'))).expanduser()
    output = output.resolve()
    if output.is_relative_to(ROOT):
        parser.error('output must be outside the repository')
    output.mkdir(parents=True, exist_ok=True)
    with App(output / 'app', output / 'recovery', interval=600) as app:
        run(app, output)
    raise SystemExit(0 if RESULTS and all(RESULTS) else 1)


if __name__ == '__main__':
    main()
