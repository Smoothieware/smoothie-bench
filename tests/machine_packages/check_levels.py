"""Verify every cached level against the saved pose and its assembly digest."""
import argparse
import json
from pathlib import Path
import struct
import sys

from discovery import ROOT, digest, reconcile
from scene_parity import check_scene
sys.path.insert(0, str(ROOT / 'tools/cad-worker'))
from build_templates import verify
from detail import LEVELS
from worker import resolve

PILOTS = {'mill_3axis_300', 'delta_printer_r120', 'hybrid_mill_extruder', 'makera_carvera'}


def check_levels(pose, output):
    record = json.loads(pose.read_bytes())
    key = record['machine']
    if pose.name != f'templates-{key}.resolved.json' or not key.isidentifier():
        raise ValueError(f'unexpected identity: {pose}')
    dest = output / key
    dest.mkdir(exist_ok=True)
    links = record['links']
    report = resolve(links, record['frames'], dest)
    folder = Path(report['path'])
    for name, fingerprint in report['files'].items():
        if digest(folder / name) != fingerprint:
            raise ValueError(f'changed artifact: {key}/{name}')
    reference = None
    levels = {}
    for name in LEVELS:
        path = folder / 'cache' / name
        stats = verify(path, links)
        with path.open('rb') as stream:
            length = struct.unpack_from('<I', stream.read(20), 12)[0]
            scene = json.loads(stream.read(length))
        stats.update(check_scene(scene, record))
        layout = scene['nodes'], scene.get('materials')
        if reference is not None and layout != reference:
            raise ValueError(f'changed placement or material: {key}/{name}')
        reference = layout
        primitives = [p for mesh in scene['meshes'] for p in mesh['primitives']]
        if any('NORMAL' not in p['attributes'] for p in primitives):
            raise ValueError(f'missing normals: {key}/{name}')
        stats['unique_triangles'] = sum(scene['accessors'][p['indices']]['count'] // 3 for p in primitives)
        levels[name] = stats
    if resolve(links, record['frames'], dest)['action'] != 'reuse':
        raise ValueError(f'failed warm reload: {key}')
    return dict(report, machine=key, levels=levels, pose_sha256=digest(pose))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('baseline', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('group', choices=['pilots', 'remaining'])
    args = parser.parse_args()
    args.output.mkdir(exist_ok=True)
    snapshot = json.loads((args.baseline / 'inventory.json').read_bytes())
    keys = [row['id'] for row in snapshot['templates']]
    reconcile(keys, [path.name for path in (ROOT / 'crates/bench_config/templates').iterdir() if path.is_dir()])
    if not PILOTS <= set(keys):
        raise ValueError('incomplete pilots')
    failed = False
    for key in sorted(keys):
        if (key in PILOTS) != (args.group == 'pilots'):
            continue
        try:
            result = check_levels(args.baseline / f'templates-{key}.resolved.json', args.output)
        except (ValueError, OSError, KeyError) as error:
            failed = True
            result = dict(type='error', machine=key, message=str(error))
        print(json.dumps(result), flush=True)
    return int(failed)


if __name__ == '__main__':
    raise SystemExit(main())
