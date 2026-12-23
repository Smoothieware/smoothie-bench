"""Audit paired six-fork mill recordings, including commands derived from probe replies."""
import argparse
import json
from pathlib import Path

from sections import read_grid

STAGES = """start selected probe clear contact return1 empty1 withdraw1 seat3 loaded3
setter3 cut3 return3 empty3 withdraw3 seat2 loaded2 setter2 cut2 return2 empty2 withdraw2""".split()


def lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def capture(folder, mode):
    if f'emulation = "{mode}"' not in (folder / 'settings.toml').read_text().splitlines():
        raise ValueError(f'{folder}: wrong board setting')
    trace = lines(folder / 'trace.jsonl')
    if [r['label'] for r in trace] != STAGES:
        raise ValueError(f'{folder}: incomplete or reordered exchange')
    snapshots = [r['snapshot'] for r in trace]
    stages = []
    for s in snapshots:
        board, = s['session']['boards']
        if board['dropped'] or board['uncertain']:
            raise ValueError(f'{folder}: unreliable board stream')
        tool = s['machine']['tool']
        stages.append(dict(tool=[tool[k] for k in ('selected_tool_number', 'active_tool', 'loaded_slot')],
                           axes={a['axis_id']: a['position'] for a in s['machine']['axes']},
                           used={c['id']: c['used'] for c in s['consumables'] if c['kind'] == 'cutter'}))
    edges = json.loads((folder / 'contacts.json').read_text())['items']
    return dict(stages=stages, commands=lines(folder / 'board.jsonl'),
                edges=[[e['source'], e['probe_id'], e['is_contact'], e['position_mm']] for e in edges],
                resolution=snapshots[-1]['workpiece']['mode'],
                elapsed_ms=snapshots[-1]['wall_time_ms'] - snapshots[0]['wall_time_ms'])


def section(paths, slot):
    (a, left), (b, right) = [read_grid(p / f'section{slot}.json') for p in paths]
    for key in ('piece_id', 'axis', 'coordinate_mm', 'first_center_mm', 'step_u_mm',
                'step_v_mm', 'width', 'height', 'spacing_mm', 'bounds_min_mm', 'bounds_max_mm'):
        if a[key] != b[key]:
            raise ValueError(f'unmatched section {slot} {key}')
    if not left or a['quality'] != 'settled' or b['quality'] != 'settled':
        raise ValueError('missing or unsettled data')
    return dict(slot=slot, samples=len(left), width=a['width'],
                changed=[[i % a['width'], i // a['width'], x, y]
                         for i, (x, y) in enumerate(zip(left, right)) if x != y])


def compare(root, pair, manifest):
    names = [pair + m for m in ('exact', 'fast')]
    paths = [root / n for n in names]
    native, fast = [capture(p, m) for p, m in zip(paths, ('exact', 'fast'))]
    if manifest[names[0]]['sha256'] != manifest[names[1]]['sha256']:
        raise ValueError('unmatched machine or firmware inputs')
    if native['resolution'] != fast['resolution']:
        raise ValueError('unmatched resolution')
    if any(len(r['commands']) != 129 or len(r['edges']) != 15 for r in (native, fast)):
        raise ValueError('incomplete command or contact history')
    return dict(type='result', pair=pair, resolution=native['resolution'],
                inputs=manifest[names[0]]['sha256'],
                wall_ms=[r['elapsed_ms'] for r in (native, fast)],
                stages=[dict(label=k, exact=a, fast=b)
                        for k, a, b in zip(STAGES, native['stages'], fast['stages'])],
                commands=[dict(number=i, exact=a, fast=b) for i, (a, b) in
                          enumerate(zip(native['commands'], fast['commands']), 1) if a != b],
                edges=[dict(number=i, exact=a, fast=b) for i, (a, b) in
                       enumerate(zip(native['edges'], fast['edges']), 1) if a != b],
                sections=[section(paths, slot) for slot in (3, 2)])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    root = parser.parse_args().root
    manifest = {r['run']: r for r in json.loads((root / 'runs.json').read_text())}
    for pair in ('measured', 'full', 'pad'):
        print(json.dumps(compare(root, pair, manifest)))
