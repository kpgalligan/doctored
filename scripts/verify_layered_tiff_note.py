#!/usr/bin/env python3
"""`open_document`'s layered-TIFF note: a TIFF that holds layers opens flat, as its composite,
when no `psd_mode` is passed, and the reply says so and names the way to its layers.

The gates are FIXED here BEFORE anything is measured; a failed gate IS the receipt. The
instance is owned by this file (`phase5_support.App` on its own scratch MCP socket, a dummy API
key and a private directory for every preference library) and is terminated by its own context
manager; no Doctored process this file did not start is signalled. Every file is written under a
fresh scratch folder (`--output`, else a temporary one): the layered TIFF by the app's own
`export_psd`, the flat CMYK TIFF by `verify_cmyk_mode.cmyk_tiff` (no layer block).

- **T1 the note.** A 64x48 8-bit RGB document with a second layer, written by `export_psd`
  format tiff mode layers, opens with `layered_tiff` true and a `layered_tiff_note` naming
  `NOTE_NAMES`, as one layer.
- **T2 already open.** `open_document` of the same path again answers `already_open` true with
  the same two keys.
- **T3 a flat TIFF.** An 8-bit CMYK TIFF with no layer block opens with neither key.
- **T4 the layers.** After the flat document is closed, `inspect_psd` and `open_document` with
  psd_mode layers and its source_fingerprint answer `psd_import` with no `layered_tiff`, as two
  layers.
"""

import argparse
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))

from phase5_support import App  # noqa: E402
from verify_cmyk_mode import GENERIC, cmyk_tiff  # noqa: E402

# ---- the expectations, fixed here BEFORE anything is measured -------------
NOTE_NAMES = ['inspect_psd', 'psd_mode layers', 'psd_fingerprint']
KEYS = ('layered_tiff', 'layered_tiff_note')


def layers(call, doc):
    return len(call('get_document', document_id=doc)['layers'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', default=None)
    args = parser.parse_args()
    output = Path(args.output or tempfile.mkdtemp(prefix='layered-tiff-note-')).expanduser()
    output.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix='work-', dir=output))

    with App(folder / 'app', folder / 'recovery', interval=600) as app:
        call = app.call
        source = call('new_document', width=64, height=48, unit='px', color_mode='rgb', depth=8,
                      background='white')['document']['id']
        call('new_layer', document_id=source, name='Top')
        call('select_rect', document_id=source, x=8, y=6, width=30, height=20)
        call('fill_selection', document_id=source, layer=1, color='#c03020')
        call('deselect', document_id=source)
        layered = folder / 'layered.tif'
        call('export_psd', document_id=source, path=str(layered), format='tiff', mode='layers')
        call('close_document', document_id=source, discard_changes=True)

        # ---- T1 ----------------------------------------------------------------------
        opened = call('open_document', path=str(layered))
        assert opened.get('layered_tiff') is True, opened
        note = opened.get('layered_tiff_note') or ''
        assert all(name in note for name in NOTE_NAMES), note
        assert 'psd_import' not in opened, opened
        flat = opened['document']['id']
        assert layers(call, flat) == 1, layers(call, flat)
        print(f'PASS t1: the layered TIFF opens flat and says so: {note}', flush=True)

        # ---- T2 ----------------------------------------------------------------------
        again = call('open_document', path=str(layered))
        assert again.get('already_open') is True, again
        assert all(again.get(key) == opened.get(key) for key in KEYS), again
        print('PASS t2: the already-open reply carries the same note', flush=True)

        # ---- T3 ----------------------------------------------------------------------
        plain = folder / 'flat-cmyk.tif'
        plain.write_bytes(cmyk_tiff(8, 4, 8, [200, 40, 10, 90] * 32, icc=GENERIC.read_bytes()))
        ordinary = call('open_document', path=str(plain))
        assert not any(key in ordinary for key in KEYS), ordinary
        call('close_document', document_id=ordinary['document']['id'], discard_changes=True)
        print('PASS t3: a TIFF with no layers opens with neither key', flush=True)

        # ---- T4 ----------------------------------------------------------------------
        call('close_document', document_id=flat, discard_changes=True)
        report = call('inspect_psd', path=str(layered))
        imported = call('open_document', path=str(layered), psd_mode='layers',
                        psd_fingerprint=report['source_fingerprint'])
        assert 'psd_import' in imported, imported
        assert not any(key in imported for key in KEYS), imported
        assert layers(call, imported['document']['id']) == 2, layers(call, imported['document']['id'])
        print('PASS t4: psd_mode layers imports both layers, with no note', flush=True)

    print('ALL GATES PASS', flush=True)


if __name__ == '__main__':
    main()
