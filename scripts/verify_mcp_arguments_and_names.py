#!/usr/bin/env python3
"""MCP drive: arguments a tool would ignore are refused, an unknown tool is answered by name,
agent filter edits are named by their menu commands, and Play and Batch report a size
difference only for a step that carries canvas coordinates. Runs against the Debug app.

- **A, flat adjustment values**: `add_adjustment_layer {op: hue_saturation, hue: 180}` at 8 and
  16 bits is refused naming `"hue"` and `params`, with the layer count and History unchanged;
  `edit_adjustment_layer {layer, op, hue}` likewise; the `params` forms succeed. A bare
  `edit_adjustment_layer {layer}` says "nothing to change" on a Hue/Saturation layer and on an
  Exposure layer, whose `exposure` 1.2 and History survive it.
- **B, strict read tools**: `find_layers {query}`, `list_history {limit}` and
  `list_gradients {foo}` are refused naming the key; `list_gradients {document_id}` and
  `find_layers {name}` answer.
- **C, unknown tools**: `no_such_tool` and `get_history` answer exactly `Unknown tool: <name>`
  on an 8-bit, a 16-bit and a Grayscale document.
- **D, History names**: an agent `apply_filter` lands in History under its menu command's name
  (Sepia, Grayscale, Invert, Gaussian Blur, Unsharp Mask, Black & White) at 8 bits, on an
  8-bit and a 16-bit mask, at 16 bits and on a Grayscale document; each reply's `filter` is
  the id.
- **E, size-difference note**: actions recorded at 2000 x 1125 and played on 300 x 200 carry
  `canvas_mismatch` only when an enabled absolute step carries canvas coordinates; a batch
  over a 2000 x 1125 and a 300 x 200 file warns once, naming 300 x 200, for such an action
  and not at all for one without.
- **F, erase_selection and the Filters paths**: `tools/list` names `erase_selection` (its
  description leading with Edit ▸ Clear and `deselect`) and not `clear_selection`;
  `erase_selection` over `select_rect` 10, 10, 20 x 15 erases (15, 15) in one History step and
  leaves (45, 35) and the colour mode alone on RGB 8, RGB 16, Grayscale 16, Lab 8, Indexed and
  Bitmap; `clear_selection` and `photomerge` answer `Unknown tool` naming the new name, changing
  nothing; an Action file whose step says `clear_selection` lists as `erase_selection` and
  replays; no catalog entry says `Filter ▸` or `Filter >`, and the four neural filters say
  `Filters ▸ Neural Filters ▸`.

The app is this script's own child (`phase5_support.App`). Prints one PASS or FAIL line per
check; exits non-zero unless every line is PASS.
"""
import argparse
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
os.environ.setdefault('DR_BACKGROUND', '1')
from phase5_support import App  # noqa: E402

RESULTS = []


def check(label, function):
    try:
        function()
        RESULTS.append(True)
        print(f'PASS: {label}', flush=True)
    except Exception as error:  # one failed check must not hide the others
        RESULTS.append(False)
        print(f'FAIL: {label} — {type(error).__name__}: {str(error)[:900]}', flush=True)


def raw(app, tool, **arguments):
    """(isError, text) of one call, whatever it answered."""
    result = app.client.rpc('tools/call', {'name': tool, 'arguments': arguments})
    text = next((c['text'] for c in result.get('content', []) if c['type'] == 'text'), '')
    return bool(result.get('isError')), text


def picture(app, depth=8, background='#3366cc', width=120, height=90, **extra):
    """A small document with an edge to filter: a yellow stroke over the background."""
    doc = app.call('new_document', width=width, height=height, background=background,
                   depth=depth, **extra)['document']['id']
    if background != 'transparent' and not extra:
        app.call('brush_stroke', document_id=doc, points=[[10, 10], [110, 80]], size=9,
                 color='#ffcc00', hardness=100, opacity=1, flow=100)
    return doc


def layers(app, doc):
    return app.call('get_document', document_id=doc)['layers']


def history(app, doc):
    report = app.call('list_history', document_id=doc)
    return (report['cursor'], report.get('current_state_id'),
            tuple(state['id'] for state in report['states']))


def state_name(app, doc):
    report = app.call('list_history', document_id=doc)
    return next(state['name'] for state in report['states'] if state['current'])


def close(app, doc):
    app.call('close_document', document_id=doc, discard_changes=True)


def run(app, folder):
    # A: flat adjustment values are refused, naming params.
    def flat_adjustment_values():
        for depth in (8, 16):
            doc = picture(app, depth)
            count, before = len(layers(app, doc)), history(app, doc)
            refused, text = raw(app, 'add_adjustment_layer', document_id=doc,
                                op='hue_saturation', hue=180)
            assert refused, (depth, 'add with a flat hue answered', text)
            assert '"hue"' in text and 'params' in text, (depth, text)
            assert len(layers(app, doc)) == count, (depth, 'a refused add changed the layers')
            assert history(app, doc) == before, (depth, 'a refused add changed History')
            added = app.call('add_adjustment_layer', document_id=doc, op='hue_saturation',
                             params={'hue': 180})
            index = added.get('layer', len(layers(app, doc)) - 1)
            before = history(app, doc)
            refused, text = raw(app, 'edit_adjustment_layer', document_id=doc, layer=index,
                                op='hue_saturation', hue=-150)
            assert refused, (depth, 'edit with a flat hue answered', text)
            assert '"hue"' in text and 'params' in text, (depth, text)
            assert history(app, doc) == before, (depth, 'a refused edit changed History')
            app.call('edit_adjustment_layer', document_id=doc, layer=index,
                     params={'hue': -150})
            refused, text = raw(app, 'edit_adjustment_layer', document_id=doc, layer=index)
            assert refused and 'nothing to change' in text, (depth, text)
            close(app, doc)
    check('A: a flat adjustment value is refused naming params at 8 and 16 bits; the params '
          'forms apply', flat_adjustment_values)

    def bare_edit_keeps_exposure():
        doc = picture(app, 8)
        added = app.call('add_adjustment_layer', document_id=doc, op='exposure',
                         params={'exposure': 1.2})
        index = added['layer']
        before = history(app, doc)
        refused, text = raw(app, 'edit_adjustment_layer', document_id=doc, layer=index)
        params = layers(app, doc)[index]['adjustment']['params']
        assert refused and 'nothing to change' in text, (text, params)
        assert params.get('exposure') == 1.2, params
        assert history(app, doc) == before, 'a bare edit added a History state'
        close(app, doc)
    check('A: a bare edit_adjustment_layer on an Exposure layer changes nothing',
          bare_edit_keeps_exposure)

    # B: the list_*/find_* tools refuse a key they do not declare.
    def strict_read_tools():
        doc = picture(app, 8)
        refused, text = raw(app, 'find_layers', document_id=doc, query='red')
        assert refused and '"query"' in text and 'name' in text, text
        refused, text = raw(app, 'list_history', document_id=doc, limit=1)
        assert refused and '"limit"' in text, text
        refused, text = raw(app, 'list_gradients', foo=1)
        assert refused and '"foo"' in text and 'takes no arguments' in text, text
        refused, text = raw(app, 'list_gradients', document_id=doc)
        assert not refused, text
        found = app.call('find_layers', document_id=doc, name='Background')
        assert isinstance(found, dict), found
        close(app, doc)
    check('B: find_layers, list_history and list_gradients refuse an undeclared key',
          strict_read_tools)

    # C: an unknown tool is answered by name before any depth or mode gate.
    def unknown_tools():
        docs = {'8-bit': picture(app, 8), '16-bit': picture(app, 16),
                'gray': picture(app, 8, background='#808080', color_mode='gray')}
        for label, doc in docs.items():
            for name in ('no_such_tool', 'get_history'):
                refused, text = raw(app, name, document_id=doc)
                assert refused and text == f'Unknown tool: {name}', (label, name, text)
        for doc in docs.values():
            close(app, doc)
    check('C: an unknown tool answers "Unknown tool" on 8-bit, 16-bit and Grayscale documents',
          unknown_tools)

    # D: History names an agent filter edit by its menu command.
    def history_names():
        cases = [
            (8, 'sepia', {}, 'Sepia'),
            (8, 'grayscale', {}, 'Grayscale'),
            (8, 'invert', {}, 'Invert'),
            (8, 'blur', {'sigma': 3}, 'Gaussian Blur'),
            (8, 'unsharp_mask', {'amount': 1.5, 'radius': 2}, 'Unsharp Mask'),
            (8, 'black_and_white', {'params': {}}, 'Black & White'),
            (16, 'sepia', {}, 'Sepia'),
        ]
        problems = []
        for depth, name, extra, want in cases:
            doc = picture(app, depth)
            reply = app.call('apply_filter', document_id=doc, filter=name, **extra)
            got = state_name(app, doc)
            if got != want or reply.get('filter') != name:
                problems.append((depth, name, got, reply.get('filter')))
            close(app, doc)
        for depth in (8, 16):
            doc = picture(app, depth, background='transparent')
            app.call('brush_stroke', document_id=doc, points=[[10, 10], [110, 80]], size=9,
                     color='#ffcc00', hardness=100, opacity=1, flow=100)
            app.call('add_layer_mask', document_id=doc, layer=0, kind='reveal_all')
            reply = app.call('apply_filter', document_id=doc, filter='invert', layer=0,
                             target='mask')
            got = state_name(app, doc)
            if got != 'Invert' or reply.get('filter') != 'invert':
                problems.append((depth, 'mask invert', got, reply.get('filter')))
            close(app, doc)
        doc = picture(app, 8, background='#808080', color_mode='gray')
        reply = app.call('apply_filter', document_id=doc, filter='invert')
        got = state_name(app, doc)
        if got != 'Invert' or reply.get('filter') != 'invert':
            problems.append(('gray', 'invert', got, reply.get('filter')))
        close(app, doc)
        assert not problems, problems
    check('D: History names agent filter edits by their menu commands; replies keep the id',
          history_names)

    # E: the size-difference note only for a step that carries canvas coordinates.
    tone = [
        {'tool': 'auto_tone', 'arguments': {}},
        {'tool': 'apply_filter', 'arguments': {'filter': 'sharpen', 'amount': 1.5}},
        {'tool': 'apply_filter',
         'arguments': {'filter': 'black_and_white', 'params': {'tint': True}}},
    ]
    rect = {'tool': 'select_rect', 'arguments': {'x': 10, 'y': 10, 'width': 50, 'height': 40}}
    subpath = [{'closed': False, 'anchors': [[20, 20], [180, 120]]}]
    actions = [
        ('Coordinates 1', tone, False),
        ('Coordinates 2', tone + [rect], True),
        ('Coordinates 3', tone + [dict(rect, geometry={'mode': 'relative'})], False),
        ('Coordinates 4', tone + [dict(rect, enabled=False)], False),
        ('Coordinates 5', [{'tool': 'set_layer_properties', 'arguments': {'opacity': 0.5}}],
         False),
        ('Coordinates 6', [{'tool': 'apply_filter',
                            'arguments': {'filter': 'levels', 'y': {'black': 0.1}}}], False),
        ('Coordinates 7', [{'tool': 'sky_replacement', 'arguments': {'offset_x': 0.1}}],
         False),
        ('Coordinates 8', [{'tool': 'depth_blur',
                            'arguments': {'focal_x': 500, 'focal_y': 300}}], True),
        ('Coordinates 9', [{'tool': 'edit_text_layer',
                            'arguments': {'layer': 0, 'on_path': {'subpaths': subpath}}}], True),
    ]
    canvas = {'width': 2000, 'height': 1125}

    def size_note_on_play():
        problems = []
        for name, steps, expected in actions:
            app.call('save_action', name=name, overwrite=True, steps=steps,
                     recorded_canvas=canvas)
            doc = app.call('new_document', width=300, height=200,
                           background='white')['document']['id']
            refused, text = raw(app, 'run_action', document_id=doc, name=name)
            try:
                report = json.loads(text)
            except json.JSONDecodeError:
                report = None
            if report is None:
                problems.append((name, 'no report', refused, text[:200]))
            elif ('canvas_mismatch' in report) != expected:
                problems.append((name, 'canvas_mismatch', report.get('canvas_mismatch')))
            close(app, doc)
        assert not problems, problems
    check('E: run_action reports canvas_mismatch only for an enabled absolute step that '
          'carries canvas coordinates', size_note_on_play)

    def size_note_in_batch():
        inputs = folder / 'batch-input'
        inputs.mkdir(parents=True, exist_ok=True)
        for label, (width, height) in (('a', (2000, 1125)), ('b', (300, 200))):
            doc = app.call('new_document', width=width, height=height,
                           background='white')['document']['id']
            app.call('save_copy', document_id=doc, path=str(inputs / f'{label}.png'))
            close(app, doc)
        warnings = {}
        for name in ('Coordinates 1', 'Coordinates 2'):
            output = folder / f'batch-output-{name[-1]}'
            output.mkdir(parents=True, exist_ok=True)
            started = app.call('run_batch', name=name, input=str(inputs), output=str(output),
                               format='png')
            assert started.get('ok') and started.get('batch_id'), started
            deadline = time.monotonic() + 240
            while True:
                refused, text = raw(app, 'batch_status', batch_id=started['batch_id'])
                status = {} if refused else json.loads(text)
                if status.get('running') is False:
                    break
                assert time.monotonic() < deadline, f'{name}: the batch never finished'
                time.sleep(0.1)
            warnings[name] = status['report'].get('warnings', [])
        assert warnings['Coordinates 1'] == [], warnings
        second = warnings['Coordinates 2']
        assert len(second) == 1 and '300 × 200' in second[0], warnings
    check('E: Batch warns once, naming 300 x 200, only for the action that carries '
          'coordinates', size_note_in_batch)

    # F: erase_selection erases the selected pixels in every mode, the old name is refused
    # naming the new one, a recorded clear_selection step replays, and the catalog says Filters.
    erase_lead = 'Edit ▸ Clear: erases the selected pixels (to drop the selection, call deselect).'

    def catalog():
        return app.client.rpc('tools/list', {})['tools']

    def sample(doc, x, y):
        """The pixel as 16-bit codes (an 8-bit document's bytes ×257)."""
        found = app.call('sample_color', document_id=doc, x=x, y=y)
        if 'center_rgba16' in found:
            return found['center_rgba16']
        return [found[k] * 257 for k in ('r', 'g', 'b', 'a')]

    def color_mode(doc):
        return next(d for d in app.call('list_documents')['documents']
                    if d['id'] == doc)['color_mode']

    def cursor(doc):
        return app.call('list_history', document_id=doc)['cursor']

    def erase_listed():
        tools = catalog()
        names = {tool['name'] for tool in tools}
        assert 'erase_selection' in names, 'erase_selection is not listed'
        assert 'clear_selection' not in names, 'clear_selection is still listed'
        description = next(t['description'] for t in tools if t['name'] == 'erase_selection')
        assert description.startswith(erase_lead), description[:200]
    check('F: tools/list names erase_selection, not clear_selection, and its description '
          'leads with Edit ▸ Clear and deselect', erase_listed)

    def erase_in_modes():
        def plain(depth, mode=None, background='#808080'):
            extra = {'color_mode': mode} if mode else {}
            return app.call('new_document', width=60, height=40, background=background,
                            depth=depth, **extra)['document']['id']
        indexed = plain(8, background='#000000')
        app.call('select_rect', document_id=indexed, x=30, y=0, width=30, height=40)
        app.call('fill_selection', document_id=indexed, layer=0, color='#ffffff')
        app.call('deselect', document_id=indexed)
        app.call('convert_mode', document_id=indexed, mode='indexed', palette='exact',
                 dither='none')
        bitmap = plain(8, 'gray', '#000000')
        app.call('convert_mode', document_id=bitmap, mode='bitmap', method='threshold')
        docs = {'RGB 8': (picture(app, 8), True), 'RGB 16': (picture(app, 16), True),
                'Grayscale 16': (plain(16, 'gray'), True), 'Lab 8': (plain(8, 'lab'), True),
                'Indexed': (indexed, False), 'Bitmap': (bitmap, False)}
        problems = []
        for label, (doc, clears) in docs.items():
            mode = color_mode(doc)
            app.call('select_rect', document_id=doc, x=10, y=10, width=20, height=15)
            inside, outside, steps = sample(doc, 15, 15), sample(doc, 45, 35), cursor(doc)
            refused, text = raw(app, 'erase_selection', document_id=doc, layer=0)
            erased = sample(doc, 15, 15)
            if refused:
                problems.append((label, 'refused', text[:300]))
            elif cursor(doc) != steps + 1:
                problems.append((label, 'history moved', cursor(doc) - steps))
            elif erased == inside or (clears and erased[3] != 0):
                problems.append((label, '(15, 15)', inside, erased))
            elif sample(doc, 45, 35) != outside or color_mode(doc) != mode:
                problems.append((label, 'outside', outside, sample(doc, 45, 35), mode,
                                 color_mode(doc)))
            close(app, doc)
        assert not problems, problems
    check('F: erase_selection erases the selection in one step on RGB 8, RGB 16, Grayscale 16, '
          'Lab 8, Indexed and Bitmap', erase_in_modes)

    def old_names_refused():
        doc = picture(app, 8)
        app.call('select_rect', document_id=doc, x=10, y=10, width=20, height=15)
        before, inside = history(app, doc), sample(doc, 15, 15)
        refused, text = raw(app, 'clear_selection', document_id=doc, layer=0)
        want = ('Unknown tool: clear_selection — its name is now erase_selection, which erases '
                'the selected pixels; to drop the selection, call deselect.')
        assert refused and text == want, text
        assert history(app, doc) == before, 'clear_selection changed History'
        assert sample(doc, 15, 15) == inside, 'clear_selection changed the pixels'
        refused, text = raw(app, 'photomerge', document_id=doc)
        assert refused and text == 'Unknown tool: photomerge — its name is now merge_panorama.', \
            text
        close(app, doc)
    check('F: clear_selection and photomerge answer Unknown tool naming their new names and '
          'change nothing', old_names_refused)

    def legacy_step_replays():
        actions = app.folder / 'actions'
        actions.mkdir(parents=True, exist_ok=True)
        (actions / 'legacy-clear.json').write_text(json.dumps({
            'doctored_action': 1, 'name': 'Legacy Clear',
            'steps': [{'tool': 'select_rect',
                       'arguments': {'x': 10, 'y': 10, 'width': 20, 'height': 15}},
                      {'tool': 'clear_selection', 'arguments': {'layer': 0}}]}))
        listed = app.call('list_actions', name='Legacy Clear')
        tools = [step['tool'] for step in listed['action']['steps']]
        assert tools == ['select_rect', 'erase_selection'], tools
        doc = picture(app, 8)
        outside = sample(doc, 45, 35)
        refused, text = raw(app, 'run_action', document_id=doc, name='Legacy Clear')
        assert not refused, text
        assert sample(doc, 15, 15)[3] == 0, ('(15, 15) kept its alpha', text[:300])
        assert sample(doc, 45, 35) == outside, '(45, 35) changed'
        close(app, doc)
    check('F: an Action step saved as clear_selection lists as erase_selection and replays',
          legacy_step_replays)

    def filters_paths():
        tools = catalog()
        singular = [t['name'] for t in tools
                    if re.search(r'Filter (▸|>)', json.dumps(t, ensure_ascii=False))]
        assert not singular, singular
        problems = []
        for name in ('depth_blur', 'super_zoom', 'jpeg_artifacts_removal', 'neural_colorize'):
            description = next(t['description'] for t in tools if t['name'] == name)
            if 'Filters ▸ Neural Filters ▸' not in description:
                problems.append((name, description[:160]))
        assert not problems, problems
    check('F: no catalog entry says Filter ▸ or Filter >; the neural filters say '
          'Filters ▸ Neural Filters ▸', filters_paths)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=None,
                        help='where files are written; a fresh temporary folder by default')
    arguments = parser.parse_args()
    output = (arguments.output or Path(tempfile.mkdtemp(prefix='dr-arguments-names-')))
    output = output.expanduser().resolve()
    if output.is_relative_to(ROOT):
        parser.error('output must be outside the repository')
    output.mkdir(parents=True, exist_ok=True)
    with App(output / 'app', output / 'recovery', interval=600) as app:
        run(app, output)
    raise SystemExit(0 if RESULTS and all(RESULTS) else 1)


if __name__ == '__main__':
    main()
