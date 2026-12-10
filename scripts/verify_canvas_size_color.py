#!/usr/bin/env python3
"""The MCP drive: `canvas_size`'s `background_color` (Image ▸ Canvas Size…'s Extension color) on
the Debug app, and the catalog text of `canvas_size` and `inspect_psd`.

The instance is owned here (`phase5_support.App`: a scratch MCP socket, a dummy API key, a private
folder for every preference library, the cloud providers pointed at a dead loopback port,
DR_BACKGROUND=1); no case reaches the network. The document is a 160 × 120 noise picture (record 0,
the Background) plus a small opaque patch on an upper layer, opened at 8 bits and converted where a
case says so. Each case compares `canvas_size` 200 × 140 centred with `crop` (-20, -10, 200 × 140)
on a twin opened from the same file. Whole pictures are read back through `save_copy`, or an 8-bit
sRGB PNG `export_image` for CMYK, Lab and Indexed, and the independent PNG reader
(`scripts/raw-probe/native.py`).

The gates are FIXED here BEFORE anything is measured; a failed gate IS the receipt.

- **CAT** `tools/list`: canvas_size's schema has `background_color`; inspect_psd's description
  contains "record_codes", "duotone is absent" and "stored_composite_refusal names why".
- **C8 / C16 / CF / CC / CL** (8 bits, 16 bits, 32-bit float, 8-bit CMYK through the Generic CMYK
  Profile, 8-bit Lab) `background_color` "#C83228": `background_filled` true and a picture
  identical to the twin's crop with `delete_cropped` true and the same `background_color`; C8's
  pixel (0, 0) is (200, 50, 40, 255).
- **CT** no colour: no `background_filled` key, the picture equals the twin's crop with
  `delete_cropped` false, and (0, 0) has alpha 0.
- **CN** one pixel of layer 0 erased: `background_filled` false and (0, 0) has alpha 0.
- **CI** Indexed Color (uniform palette, no transparent index, one layer): "#000000" equals the
  twin's crop with "#000000"; no colour equals the twin's crop with "#FFFFFF".
- **CA** `start_recording`, the C8 call, `stop_recording`: the step carries `background_color`
  "#C83228" and `run_action` on a twin gives the same picture, its pixel (0, 0) (200, 50, 40,
  255); a recorded call without a colour records no `background_color`.

Usage: python3 scripts/verify_canvas_size_color.py [--receipts DIR]. Prints PASS/FAIL per gate and
exits 0 only when every gate passes.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import random
import sys
import tempfile
import traceback

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))

from phase5_support import App  # noqa: E402
from verify_phase1 import png  # noqa: E402

# ---- the expectations, fixed here BEFORE anything is measured -------------
WIDTH, HEIGHT = 160, 120
GROWN = (200, 140)
WINDOW = (-20, -10, 200, 140)
PATCH = (60, 40, 30, 20)
RED = '#C83228'
RED_PIXEL = [200, 50, 40, 255]
GENERIC = Path('/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc')
CATALOG_PHRASES = ('record_codes', 'duotone is absent', 'stored_composite_refusal names why')
EXPORTED = ('cmyk', 'lab', 'indexed')


def _load(name, relative):
    spec = importlib.util.spec_from_file_location(name, ROOT / relative)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


png_samples = _load('canvas_size_color_png_reader', 'scripts/raw-probe/native.py').png_samples


OPENED = []


def noise(folder, seed=218):
    """A new file holding the same noise picture: an open of a path already open answers that
    document, so every twin needs its own path."""
    path = folder / f'noise-{len(OPENED)}.png'
    OPENED.append(path)
    rng = random.Random(seed)
    pixels = bytes(v for _ in range(WIDTH * HEIGHT)
                   for v in (rng.randint(0, 255), rng.randint(0, 255), rng.randint(0, 255), 255))
    png(path, WIDTH, HEIGHT, pixels)
    return path


def opened(app, folder, mode, upper=True):
    """The noise picture at `mode` (8, 16, 32, 'cmyk', 'lab' or 'indexed'), with the patch layer
    above it unless `upper` is false."""
    doc = app.call('open_document', path=str(noise(folder)), precision='rgba8')['document']['id']
    if mode == 'cmyk':
        app.call('convert_mode', document_id=doc, mode='cmyk', profile='file', path=str(GENERIC))
    elif mode == 'lab':
        app.call('convert_mode', document_id=doc, mode='lab')
    elif mode == 'indexed':
        app.call('convert_mode', document_id=doc, mode='indexed', palette='uniform', dither='none')
    elif mode != 8:
        app.call('convert_precision', document_id=doc, mode=f'rgba{mode}', structure='preserve')
    if upper:
        app.call('new_layer', document_id=doc, name='Top')
        app.call('select_rect', document_id=doc, x=PATCH[0], y=PATCH[1], width=PATCH[2],
                 height=PATCH[3])
        app.call('fill_selection', document_id=doc, layer=1, color='#20C040')
        app.call('deselect', document_id=doc)
    return doc


def shot(app, doc, folder, name, mode):
    """The composite as (width, height, depth, samples): `save_copy` at the document's depth, or an
    8-bit sRGB PNG export for the modes that save no PNG of their own."""
    path = folder / f'{name}.png'
    if mode in EXPORTED:
        app.call('export_image', document_id=doc, path=str(path),
                 settings={'format': 'png', 'profile': 'srgb'})
    else:
        app.call('save_copy', document_id=doc, path=str(path))
    decoded = png_samples(path.read_bytes())
    return decoded['width'], decoded['height'], decoded['depth'], list(decoded['samples'])


def pixel(picture, x, y):
    width, _, _, samples = picture
    i = (y * width + x) * 4
    return samples[i:i + 4]


def grow(app, doc, **arguments):
    return app.call('canvas_size', document_id=doc, width=GROWN[0], height=GROWN[1],
                    anchor='center', **arguments)


def crop(app, doc, **arguments):
    x, y, w, h = WINDOW
    return app.call('crop', document_id=doc, x=x, y=y, width=w, height=h, **arguments)


def catalog_case(app, receipts, gates):
    tools = {tool['name']: tool for tool in app.client.rpc('tools/list', {})['tools']}
    properties = tools['canvas_size']['inputSchema'].get('properties', {})
    described = tools['inspect_psd'].get('description', '')
    missing = [phrase for phrase in CATALOG_PHRASES if phrase not in described]
    receipts['CAT'] = dict(canvas_size=sorted(properties), missing=missing)
    gates['CAT'] = 'background_color' in properties and not missing


def colour_case(app, folder, mode, tag, receipts, gates):
    doc, twin = opened(app, folder, mode), opened(app, folder, mode)
    reply = grow(app, doc, background_color=RED)
    crop(app, twin, delete_cropped=True, background_color=RED)
    picture = shot(app, doc, folder, f'{tag}-grown', mode)
    cropped = shot(app, twin, folder, f'{tag}-cropped', mode)
    corner = pixel(picture, 0, 0)
    receipts[tag] = dict(reply=reply, size=picture[:2], corner=corner, same=picture == cropped)
    gates[tag] = (reply.get('background_filled') is True and picture == cropped
                  and picture[:2] == GROWN and (tag != 'C8' or corner == RED_PIXEL))


def transparent_case(app, folder, receipts, gates):
    doc, twin = opened(app, folder, 8), opened(app, folder, 8)
    reply = grow(app, doc)
    crop(app, twin, delete_cropped=False)
    picture = shot(app, doc, folder, 'CT-grown', 8)
    same = picture == shot(app, twin, folder, 'CT-cropped', 8)
    corner = pixel(picture, 0, 0)
    receipts['CT'] = dict(reply=reply, corner=corner, same=same)
    gates['CT'] = 'background_filled' not in reply and same and corner[3] == 0


def no_background_case(app, folder, receipts, gates):
    doc = opened(app, folder, 8)
    app.call('select_rect', document_id=doc, x=70, y=50, width=1, height=1)
    app.call('erase_selection', document_id=doc, layer=0)
    app.call('deselect', document_id=doc)
    reply = grow(app, doc, background_color=RED)
    corner = pixel(shot(app, doc, folder, 'CN-grown', 8), 0, 0)
    receipts['CN'] = dict(reply=reply, corner=corner)
    gates['CN'] = reply.get('background_filled') is False and corner[3] == 0


def indexed_case(app, folder, receipts, gates):
    table = app.call('get_color_table', document_id=opened(app, folder, 'indexed', upper=False))
    same = []
    for colour, crop_colour, name in (('#000000', '#000000', 'black'), (None, '#FFFFFF', 'none')):
        doc = opened(app, folder, 'indexed', upper=False)
        twin = opened(app, folder, 'indexed', upper=False)
        if colour is None:
            grow(app, doc)
        else:
            grow(app, doc, background_color=colour)
        crop(app, twin, delete_cropped=True, background_color=crop_colour)
        same.append(shot(app, doc, folder, f'CI-{name}-grown', 'indexed')
                    == shot(app, twin, folder, f'CI-{name}-cropped', 'indexed'))
    receipts['CI'] = dict(transparent_index=table.get('transparent_index'), same=same)
    gates['CI'] = table.get('transparent_index') is None and all(same)


def recorded_case(app, folder, receipts, gates):
    doc = opened(app, folder, 8)
    app.call('start_recording', discard=True)
    grow(app, doc, background_color=RED)
    stopped = app.call('stop_recording', name='canvas-size-color-ca')
    twin = opened(app, folder, 8)
    replay = app.call('run_action', document_id=twin, name='canvas-size-color-ca')
    replayed = shot(app, twin, folder, 'CA-replayed', 8)
    same = shot(app, doc, folder, 'CA-recorded', 8) == replayed
    corner = pixel(replayed, 0, 0)
    plain = opened(app, folder, 8)
    app.call('start_recording', discard=True)
    grow(app, plain)
    plain_steps = app.call('stop_recording').get('steps') or []
    steps = stopped.get('steps') or []
    coloured = [s for s in steps if s.get('tool') == 'canvas_size']
    uncoloured = [s for s in plain_steps if s.get('tool') == 'canvas_size']
    receipts['CA'] = dict(steps=steps, plain_steps=plain_steps, replay=replay, same=same,
                          corner=corner)
    gates['CA'] = (same and corner == RED_PIXEL and len(coloured) == 1
                   and coloured[0].get('arguments', {}).get('background_color') == RED
                   and len(uncoloured) == 1
                   and 'background_color' not in uncoloured[0].get('arguments', {}))


def guarded(tag, gates, receipts, body):
    """Runs one case; an exception fails its gate and is kept in the receipt."""
    try:
        body()
    except Exception:  # noqa: BLE001 - a case's failure is its receipt
        receipts[f'{tag}-error'] = traceback.format_exc()
        gates[tag] = False


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--receipts', default=None)
    args = parser.parse_args()
    output = Path(args.receipts or tempfile.mkdtemp(prefix='canvas-size-color-')).expanduser()
    output.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix='work-', dir=output))
    receipts = {'expectations': 'fixed in scripts/verify_canvas_size_color.py before any measurement'}
    gates = {}
    saved = os.environ.get('DR_BACKGROUND')
    try:
        os.environ['DR_BACKGROUND'] = '1'
        with App(folder / 'app', folder / 'recovery', interval=600) as app:
            guarded('CAT', gates, receipts, lambda: catalog_case(app, receipts, gates))
            for mode, tag in ((8, 'C8'), (16, 'C16'), (32, 'CF'), ('cmyk', 'CC'), ('lab', 'CL')):
                guarded(tag, gates, receipts,
                        lambda mode=mode, tag=tag: colour_case(app, folder, mode, tag, receipts,
                                                               gates))
            guarded('CT', gates, receipts, lambda: transparent_case(app, folder, receipts, gates))
            guarded('CN', gates, receipts, lambda: no_background_case(app, folder, receipts, gates))
            guarded('CI', gates, receipts, lambda: indexed_case(app, folder, receipts, gates))
            guarded('CA', gates, receipts, lambda: recorded_case(app, folder, receipts, gates))
    finally:
        if saved is None:
            os.environ.pop('DR_BACKGROUND', None)
        else:
            os.environ['DR_BACKGROUND'] = saved
    receipts['gates'] = gates
    (output / 'receipt.json').write_text(json.dumps(receipts, indent=2, default=str))
    for name, ok in gates.items():
        print(f'{"PASS" if ok else "FAIL"} {name}')
    print(f'receipt: {output / "receipt.json"}')
    return 0 if gates and all(gates.values()) else 1


if __name__ == '__main__':
    raise SystemExit(main())
