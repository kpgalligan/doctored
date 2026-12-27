#!/usr/bin/env python3
"""The MCP drive: what a running batch asks, answers and refuses.

Every expectation is fixed here before anything is measured. The instance is owned by this file
(a scratch socket, a dummy API key, a private folder for every library) and no other Doctored
process is ever signalled.

- **B1 no question per file.** A batch over a 16-bit PNG and TIFF, an OpenEXR and a Radiance file,
  a 10-bit HEIC and an 8-bit PNG logs no alert and writes every file, the high-depth ones at 16 bits.
- **B2 the pollers answer.** Over the length of a run whose steps and deliveries take noticeable
  time, `batch_status`, `job_status`, `cancel_job` and `resource_usage` are never refused because
  something is running, and the first `cancel_batch` sent inside a step stops the run at the next
  file boundary.
- **B3 every other tool is refused.** `new_layer` on a document outside the batch, sent all through
  a flat-copy run and an export-preset run, is refused every time a batch is running, and that
  document keeps its layers. After the run the same call succeeds.
A played action has no case here: `run_action` holds the serve thread, so no second client's call
lands inside one. The jobs probe's "outside call during a step" drives that inside the app.

`--only B1,B3` runs those cases. Each case owns its own app, so cases may run at the same time.
"""
import argparse
import json
import os
from pathlib import Path
import struct
import sys
import tempfile
import time
import zlib

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
sys.path.insert(0, str(ROOT / 'scripts/host-source-probe'))
os.environ.setdefault('DR_BACKGROUND', '1')

import app_under_test
from support import HostApp

BUSY = ('cannot run until', 'is running; wait')
NOISE = (4000, 3000)
FILES = 4
BLUR = [{'tool': 'apply_filter', 'arguments': {'filter': 'blur', 'sigma': 20}}]
FLIP = [{'tool': 'flip', 'arguments': {'axis': 'horizontal'}}]


def write_png(path, width, height, depth, noise=False):
    """An RGB PNG of `depth` bits: random samples, or a gradient that uses the low byte."""
    size = depth // 8
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        if noise:
            rows += os.urandom(width * 3 * size)
        else:
            for x in range(width):
                for value in (x * 401 + y, y * 397 + x, (x + y) * 211):
                    rows += (value % 65536).to_bytes(2, 'big')[:size]

    def chunk(kind, data):
        return (struct.pack('>I', len(data)) + kind + data
                + struct.pack('>I', zlib.crc32(kind + data)))
    path.write_bytes(b'\x89PNG\r\n\x1a\n'
                     + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, depth, 2, 0, 0, 0))
                     + chunk(b'IDAT', zlib.compress(bytes(rows), 1)) + chunk(b'IEND', b''))


def png_depth(path):
    return path.read_bytes()[24]


def attempt(client, tool, **arguments):
    """(refused, text) of one call that may be refused."""
    result = client.rpc('tools/call', {'name': tool, 'arguments': arguments})
    text = ' '.join(item.get('text', '') for item in result.get('content', []))
    return bool(result.get('isError')), text


def wait_done(app, seconds=120):
    deadline = time.monotonic() + seconds
    while True:
        refused, text = attempt(app.client, 'batch_status')
        if not refused:
            status = json.loads(text)
            if not status['running']:
                return status
        assert time.monotonic() < deadline, text
        time.sleep(0.02)


def noise_folder(folder):
    folder.mkdir(parents=True)
    write_png(folder / 'noise-0.png', *NOISE, 8, noise=True)
    for index in range(1, FILES):
        os.link(folder / 'noise-0.png', folder / f'noise-{index}.png')
    return folder


def b1(app, folder):
    inbox, outbox = folder / 'in', folder / 'out'
    inbox.mkdir()
    write_png(inbox / 'a16.png', 64, 48, 16)
    write_png(inbox / 'e8.png', 64, 48, 8)
    deep = app.open(inbox / 'a16.png')
    app.call('save_copy', document_id=deep, path=str(inbox / 'b16.tiff'), bit_depth=16)
    app.call('export_image', document_id=deep, path=str(inbox / 'f10.heic'),
             settings={'format': 'heic', 'bit_depth': 16})
    scene = app.open(ROOT / 'core/tests/fixtures/float_11f/scene.tiff')
    app.call('save_copy', document_id=scene, path=str(inbox / 'c32.exr'))
    app.call('save_copy', document_id=scene, path=str(inbox / 'd32.hdr'))
    names = sorted(path.name for path in inbox.iterdir())
    assert len(names) == 6, names
    app.call('save_action', name='Batch flip', steps=FLIP)
    log = folder / 'app/app.log'
    before = log.read_text(errors='replace').count('[AutomationAlerts]')
    app.call('run_batch', name='Batch flip', input=str(inbox), output=str(outbox))
    status = wait_done(app)
    asked = [line for line in log.read_text(errors='replace').splitlines()
             if '[AutomationAlerts]' in line][before:]
    problems = [f'{len(asked)} question(s): {line[:150]}' for line in asked]
    rows = {row['input']: row for row in status['report']['files']}
    problems += [f'{name}: {rows.get(name)}' for name in names
                 if rows.get(name, {}).get('outcome') != 'wrote']
    for name in ('a16', 'b16', 'c32', 'd32', 'f10'):
        path = outbox / f'{name}.png'
        if path.exists() and png_depth(path) != 16:
            problems.append(f'{path.name} is {png_depth(path)}-bit')
    assert not problems, problems
    return f'{len(names)} files, no question, high-depth files written at 16 bits'


def b2(app, folder):
    inbox = noise_folder(folder / 'in')
    app.call('save_action', name='Batch blur', steps=BLUR)
    calls = [('batch_status', {}), ('resource_usage', {}), ('job_status', {'job_id': 'none'}),
             ('cancel_job', {'job_id': 'none'})]
    app.call('run_batch', name='Batch blur', input=str(inbox), output=str(folder / 'out'))
    sent = {tool: [0, 0] for tool, _ in calls}
    running = True
    while running:
        for tool, arguments in calls:
            refused, text = attempt(app.client, tool, **arguments)
            sent[tool][0] += 1
            busy = refused and any(phrase in text for phrase in BUSY)
            sent[tool][1] += busy
            if tool == 'batch_status' and not refused:
                running = json.loads(text)['running']
    problems = [f'{tool}: {busy} of {count} refused' for tool, (count, busy) in sent.items() if busy]
    if sent['batch_status'][0] < 10:
        problems.append(f'only {sent["batch_status"][0]} polls: the run was too short to tell')

    app.call('run_batch', name='Batch blur', input=str(inbox), output=str(folder / 'out2'))
    time.sleep(0.25)
    tries = 1
    while attempt(app.client, 'cancel_batch')[0]:
        tries += 1
        assert tries < 5000
    status = wait_done(app)
    if tries != 1:
        problems.append(f'cancel_batch got through on try {tries}')
    if not status['report']['not_processed']:
        problems.append(f'the cancelled run processed every file: {status}')
    assert not problems, problems
    return (f'{sent["batch_status"][0]} polls of each tool answered; the first cancel_batch left '
            f'{status["report"]["not_processed"]} of {FILES} files')


def b3(app, folder):
    inbox = noise_folder(folder / 'in')
    write_png(folder / 'mine.png', 64, 48, 8)
    mine = app.open(folder / 'mine.png')
    app.call('save_action', name='Batch invert',
             steps=[{'tool': 'apply_filter', 'arguments': {'filter': 'invert'}}])
    presets = folder / 'preset-out'
    presets.mkdir()
    app.call('save_export_preset', name='Batch PNG', settings={'format': 'png'},
             destination=str(presets), pattern='{name}')
    problems, notes = [], []
    for kind, delivery in (('flat copy', {'output': str(folder / 'out')}),
                           ('preset', {'preset': 'Batch PNG'})):
        started = app.call('run_batch', name='Batch invert', input=str(inbox), **delivery)
        accepted = refused_count = 0
        while True:
            refused, text = attempt(app.client, 'new_layer', document_id=mine)
            status = app.client.rpc('tools/call', {'name': 'batch_status', 'arguments': {
                'batch_id': started['batch_id']}})
            answer = ' '.join(item.get('text', '') for item in status['content'])
            running = bool(status.get('isError')) or json.loads(answer)['running']
            if not running:
                break
            accepted += not refused
            refused_count += refused
            if refused and not any(phrase in text for phrase in BUSY):
                problems.append(f'{kind}: refused with another sentence: {text[:120]}')
        if accepted:
            problems.append(f'{kind}: {accepted} of {accepted + refused_count} edits accepted')
        if accepted + refused_count < 10:
            problems.append(f'{kind}: only {accepted + refused_count} edits tried')
        report = app.call('batch_status')['report']
        wrote = [row for row in report['files'] if row['outcome'] == 'wrote']
        if len(wrote) != FILES:
            problems.append(f'{kind}: {report}')
        notes.append(f'{kind} {refused_count}')
        while app.call('get_document', document_id=mine)['layer_count'] > 1:
            app.call('undo', document_id=mine)
        app.call('new_layer', document_id=mine)
        app.call('undo', document_id=mine)
    assert not problems, problems
    return 'refused edits: ' + ', '.join(notes) + '; accepted again after each run'


CASES = {'B1': b1, 'B2': b2, 'B3': b3}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--only', default=','.join(CASES), help='cases to run, comma-separated')
    chosen = [name.strip().upper() for name in parser.parse_args().only.split(',')]
    executable = app_under_test.default_app_executable()
    failed = []
    for name in chosen:
        with tempfile.TemporaryDirectory(prefix='doctored-batch-') as scratch:
            folder = Path(scratch).resolve()
            try:
                with HostApp(folder / 'app', folder / 'recovery', executable) as app:
                    print(f'PASS {name}: {CASES[name](app, folder)}', flush=True)
            except Exception as error:
                failed.append(name)
                print(f'FAIL {name}: {type(error).__name__}: {error}', flush=True)
    print('batch run: ' + (f'FAIL ({", ".join(failed)})' if failed else 'PASS'))
    return 1 if failed else 0


if __name__ == '__main__':
    raise SystemExit(main())
