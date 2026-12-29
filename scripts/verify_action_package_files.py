#!/usr/bin/env python3
"""MCP drive for the files an Action bundle carries (`package_action`, `ActionAssets.fileReferences`),
against the Debug app.

- **Every input file argument** of every tool a step may name (`READS`: nested keys and lists
  included): the bundle's `assets/` holds the file byte for byte, that argument and no other became
  `{"$asset": ...}`, and the library copy is unchanged. A missing file refuses, naming the path, and
  leaves no bundle.
- **What stays**: a profile path under a built-in profile, a built-in profile's name, Quick Export's
  destination folder, and a `$param` file argument with no default. A `$param` whose default is a
  path refuses.
- **Same names, links, blocked files**: two files with one basename in one list become two assets; a
  symbolic link travels as the file it names; a nested argument naming a blocked file is refused by
  its label.
- **Replay**: a Color Lookup layer, a colour table, a panorama's list and a snapshot folder (in the
  zipped form) are packaged, the originals are deleted, and the imported action still runs. The
  Color Lookup renders what the original action rendered.

The app is this script's own child (`phase5_support.App`). Prints one PASS line per check; exits
non-zero unless every line is PASS.
"""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
os.environ.setdefault('DR_BACKGROUND', '1')
from phase5_support import App  # noqa: E402
from verify_phase1 import png  # noqa: E402

RESULTS = []
FILE = object()  # where a case's arguments hold the file
EXPORT = {'format': 'png', 'profile': 'file', 'profile_path': FILE}
# (tool, arguments with FILE at each input file, the file's extension)
READS = [
    ('place_image', {'path': FILE}, 'png'),
    ('add_live_photo_layer', {'path': FILE}, 'mov'),
    ('open_document', {'path': FILE}, 'png'),
    ('inspect_psd', {'path': FILE}, 'psd'),
    ('describe_profile', {'path': FILE}, 'icc'),
    ('read_photoshop_adjustment_preset', {'path': FILE}, 'acv'),
    ('load_snapshot', {'path': FILE}, 'drsnapshot'),
    ('set_color_table', {'path': FILE}, 'act'),
    ('set_duotone', {'path': FILE}, 'ado'),
    ('import_style_presets', {'path': FILE}, 'asl'),
    ('import_brush_presets', {'path': FILE}, 'abr'),
    ('import_patterns', {'path': FILE}, 'pat'),
    ('import_gradients', {'path': FILE}, 'grd'),
    ('import_hdr_toning_preset', {'path': FILE}, 'hdt'),
    ('convert_profile', {'profile': 'file', 'path': FILE}, 'icc'),
    ('assign_profile', {'profile': 'file', 'path': FILE}, 'icc'),
    ('set_proof_setup', {'profile': 'file', 'path': FILE}, 'icc'),
    ('render_proof', {'profile': 'file', 'path': FILE}, 'icc'),
    ('convert_mode', {'mode': 'cmyk', 'profile': 'file', 'path': FILE}, 'icc'),
    ('new_document', {'width': 8, 'height': 8, 'profile': FILE}, 'icc'),
    ('sky_replacement', {'sky_path': FILE}, 'png'),
    ('paste', {'payload_path': FILE}, 'drcb'),
    ('apply_raw_settings', {'raw': {}, 'mask_paths': [FILE, FILE]}, 'drmask'),
    ('load_files_into_stack', {'paths': [FILE, FILE]}, 'png'),
    ('merge_to_hdr', {'paths': [FILE, FILE]}, 'tiff'),
    ('merge_panorama', {'paths': [FILE, FILE]}, 'jpg'),
    ('add_adjustment_layer', {'op': 'color_lookup', 'params': {'file': FILE}}, 'cube'),
    ('edit_adjustment_layer', {'index': 1, 'op': 'color_lookup', 'params': {'file': FILE}}, 'cube'),
    ('apply_filter', {'filter': 'color_lookup', 'params': {'file': FILE, 'strength': 50}}, 'cube'),
    ('save_adjustment_preset', {'name': 'Look', 'op': 'color_lookup', 'params': {'file': FILE}},
     'cube'),
    ('export_preview', {'settings': EXPORT}, 'icc'),
    ('quick_export', {'settings': EXPORT, 'destination': '/tmp', 'pattern': '{name}'}, 'icc'),
    ('export_layers', {'settings': EXPORT, 'destination': '/tmp'}, 'icc'),
    ('contact_sheet', {'output': {'settings': EXPORT, 'destination': '/tmp'}}, 'icc'),
]


def check(label, function):
    try:
        function()
        RESULTS.append(True)
        print(f'PASS: {label}', flush=True)
    except Exception as error:  # one failed check must not hide the others
        RESULTS.append(False)
        print(f'FAIL: {label} raised {type(error).__name__} — {str(error)[:700]}', flush=True)


def fill(value, supply):
    """`value` with each FILE replaced by the next of `supply`."""
    if value is FILE:
        return next(supply)
    if isinstance(value, dict):
        return {key: fill(element, supply) for key, element in value.items()}
    if isinstance(value, list):
        return [fill(element, supply) for element in value]
    return copy.deepcopy(value)


def count(value):
    if value is FILE:
        return 1
    if isinstance(value, dict):
        return sum(map(count, value.values()))
    return sum(map(count, value)) if isinstance(value, list) else 0


def digest(app, doc):
    reply = app.client.rpc('tools/call', {'name': 'render', 'arguments': {'document_id': doc}})
    assert not reply.get('isError'), reply
    data = next(c['data'] for c in reply['content'] if c['type'] == 'image')
    return hashlib.sha256(data.encode()).hexdigest()


def run(app, folder):
    bundles = folder / 'bundles'
    bundles.mkdir()

    def save(name, steps, **extra):
        app.call('save_action', name=name, overwrite=True, steps=steps, **extra)

    def package(name, **extra):
        reply = app.call('package_action', name=name, destination=str(bundles), **extra)
        path = Path(reply['path'])
        return reply, path, (json.loads((path / 'action.json').read_text())
                             if path.is_dir() else None)

    def refused(name):
        before = sorted(p.name for p in bundles.iterdir())
        said = app.client.call('package_action', fail=True, name=name, destination=str(bundles))
        assert sorted(p.name for p in bundles.iterdir()) == before, 'a refusal left a bundle'
        return said

    def step(tool, arguments):
        return [{'tool': tool, 'arguments': arguments}]

    for tool, shape, extension in READS:
        def travels():
            source = folder / tool
            source.mkdir()
            files = [source / f'input{n}.{extension}' for n in range(count(shape))]
            for n, path in enumerate(files):
                path.write_bytes(f'{tool} {n}'.encode())
            name = f'Reads {tool}'
            literal = fill(shape, iter(map(str, files)))
            save(name, step(tool, literal))
            reply, bundle, action = package(name)
            assert reply['assets'] == [path.name for path in files], reply
            for path in files:
                assert (bundle / 'assets' / path.name).read_bytes() == path.read_bytes(), path
            want = fill(shape, iter({'$asset': path.name} for path in files))
            assert action['steps'][0]['arguments'] == want, action['steps'][0]
            kept = app.call('list_actions', name=name)
            assert str(files[-1]) in json.dumps(kept), 'the library copy changed'
            files[-1].unlink()
            shutil.rmtree(bundle)
            said = refused(name)
            assert str(files[-1]) in said and 'not there' in said, said
        check(f'{tool}: every input file travels, and a missing one refuses', travels)

    profile = folder / 'mine.icc'
    profile.write_bytes(b'profile')

    def stays():
        steps = (step('convert_profile', {'profile': 'srgb', 'path': '/nowhere/unused.icc'})
                 + step('new_document', {'width': 8, 'height': 8, 'profile': 'display_p3'})
                 + step('quick_export', {'settings': {'format': 'png', 'profile': 'srgb'},
                                         'destination': str(folder), 'pattern': '{name}'})
                 + step('place_image', {'path': {'$param': 'logo'}}))
        save('Stays', steps, parameters=[{'name': 'logo', 'type': 'string'}])
        reply, _, action = package('Stays')
        assert reply['assets'] == [], reply
        assert [s['arguments'] for s in action['steps']] == [s['arguments'] for s in steps], action
        save('Default Path', step('place_image', {'path': {'$param': 'logo'}}),
             parameters=[{'name': 'logo', 'type': 'string', 'default': str(profile)}])
        said = refused('Default Path')
        assert 'parameter "logo"' in said and str(profile) in said, said
    check('a built-in profile, an output folder and a parameter stay; a path default refuses', stays)

    def names():
        paths = []
        for n in (1, 2):
            (folder / f'set{n}').mkdir()
            paths.append(folder / f'set{n}' / 'frame.png')
            paths[-1].write_bytes(f'frame {n}'.encode())
        link = folder / 'link.png'
        link.symlink_to(paths[0])
        save('Names', step('load_files_into_stack', {'paths': [str(p) for p in (*paths, link)]}))
        _, bundle, action = package('Names')
        assert action['steps'][0]['arguments']['paths'] == [
            {'$asset': 'frame.png'}, {'$asset': 'frame-2.png'}, {'$asset': 'link.png'}], action
        got = [(bundle / 'assets' / n) for n in ('frame.png', 'frame-2.png', 'link.png')]
        assert [p.read_bytes() for p in got] == [b'frame 1', b'frame 2', b'frame 1'], got
        assert not got[2].is_symlink(), 'a link was copied as a link'
        save('Blocked', step('add_adjustment_layer', {
            'op': 'color_lookup', 'params': {'file': '~/.ssh/doctored-drive-nothing.cube'}}))
        said = refused('Blocked')
        assert 'steps[0].params.file' in said and 'SSH keys' in said, said
    check('one basename twice, a symbolic link and a blocked nested file', names)

    # ---- replay without the originals ----------------------------------
    originals = folder / 'originals'
    originals.mkdir()

    def travel(name, format='folder'):
        """Packages `name`, deletes it and every original, and imports the bundle."""
        _, bundle, _ = package(name, format=format)
        app.call('delete_action', name=name)
        shutil.rmtree(originals)
        originals.mkdir()
        imported = app.call('import_action', path=str(bundle))
        assert 'missing_assets' not in imported, imported

    def play(name, doc):
        ran = app.call('run_action', document_id=doc, name=name)
        assert ran.get('ok') is True, ran
        return ran

    def canvas(**extra):
        doc = app.call('new_document', width=32, height=24, background='white',
                       **extra)['document']['id']
        app.call('gradient', document_id=doc, layer=0, x0=0, y0=0, x1=32, y1=0,
                 start_color='#C03020', end_color='#2040D0')
        return doc

    def lookup():
        cube = originals / 'swap.cube'
        rows = [f'{b} {g} {r}' for b in (0, 1) for g in (0, 1) for r in (0, 1)]
        cube.write_text('LUT_3D_SIZE 2\n' + '\n'.join(rows) + '\n')
        save('Lookup', step('add_adjustment_layer', {
            'op': 'color_lookup', 'params': {'file': str(cube)}}))
        first, second = canvas(), canvas()
        plain = digest(app, first)
        play('Lookup', first)
        travel('Lookup')
        play('Lookup', second)
        assert digest(app, first) == digest(app, second) != plain, 'the replays differ'
    check('Replay: a Color Lookup layer renders the same without its original LUT', lookup)

    def table():
        act = originals / 'reds.act'
        act.write_bytes(bytes(v for n in range(256) for v in (n, 0, 0)))
        save('Table', step('set_color_table', {'path': str(act)}))
        travel('Table')
        doc = canvas()
        app.call('convert_mode', document_id=doc, mode='indexed')
        play('Table', doc)
        colors = app.call('get_color_table', document_id=doc)['colors']
        assert len(colors) == 256 and all(c[1:] == [0, 0] for c in colors), colors[:4]
    check('Replay: a colour table', table)

    def stack():
        paths = []
        for n in range(2):
            paths.append(originals / f'frame{n}.png')
            png(paths[-1], 16, 12, bytes(v for _ in range(192) for v in (90 * n, 40, 200, 255)))
        save('Stack', step('load_files_into_stack', {'paths': [str(p) for p in paths]}))
        travel('Stack')
        before = {d['id'] for d in app.call('list_documents')['documents']}
        play('Stack', canvas())
        opened = [d['id'] for d in app.call('list_documents')['documents'] if d['id'] not in before]
        counts = [len(app.call('get_document', document_id=d)['layers']) for d in opened]
        assert 2 in counts, counts
    check('Replay: a list of files', stack)

    def snapshot():
        doc = canvas()
        package_path = originals / 'state.drsnapshot'
        made = app.call('create_snapshot', document_id=doc, name='State')
        app.call('save_snapshot', document_id=doc, snapshot_id=made['snapshot_id'],
                 path=str(package_path))
        assert package_path.is_dir(), 'a snapshot is a folder'
        save('Snapshot', step('load_snapshot', {'path': str(package_path)}))
        travel('Snapshot', format='zip')
        other = canvas()
        play('Snapshot', other)
        listed = app.call('list_snapshots', document_id=other)['snapshots']
        assert [s['name'] for s in listed] == ['State'], listed
    check('Replay: a snapshot folder, zipped', snapshot)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=None,
                        help='where files are written; a fresh temporary folder by default')
    arguments = parser.parse_args()
    output = (arguments.output or Path(tempfile.mkdtemp(prefix='dr-package-files-'))).expanduser()
    output = output.resolve()
    if output.is_relative_to(ROOT):
        parser.error('output must be outside the repository')
    output.mkdir(parents=True, exist_ok=True)
    work = output / 'files'
    work.mkdir(exist_ok=True)
    with App(output / 'app', output / 'recovery', interval=600) as app:
        run(app, work)
    raise SystemExit(0 if RESULTS and all(RESULTS) else 1)


if __name__ == '__main__':
    main()
