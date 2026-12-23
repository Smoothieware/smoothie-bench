"""Compare complete settled Machine View section grids, including their world-space transforms."""
import argparse
import base64
import json
from pathlib import Path
import zlib


def read_grid(path):
    data = json.loads(path.read_text())
    cells = base64.b64decode(data.pop('material_ids_b64'), validate=True)
    if not data['exact'] or len(cells) != data['width'] * data['height']:
        raise ValueError(f'{path}: incomplete or approximate section')
    return data, cells


def compare(native, fast):
    for resolution in ('full', 'optimized'):
        names = {p.name for root in (native, fast) for p in root.glob(f'{resolution}-*-*.json')}
        names.update(f'{resolution}-z-{depth}.json' for depth in (1, 3))
        for name in sorted(names):
            left, a = read_grid(native / name)
            right, b = read_grid(fast / name)
            keys = ('axis', 'coordinate_mm', 'first_center_mm', 'step_u_mm', 'step_v_mm',
                    'width', 'height', 'spacing_mm', 'bounds_min_mm', 'bounds_max_mm')
            if any(left[k] != right[k] for k in keys):
                raise ValueError(f'{name}: mismatched coordinate systems')
            diff = [[i % left['width'], i // left['width'], x, y]
                    for i, (x, y) in enumerate(zip(a, b)) if x != y]
            yield dict(type='result', name=name, samples=len(a), grid={k: left[k] for k in keys},
                       native_zlib=base64.b64encode(zlib.compress(a)).decode(),
                       fast_zlib=base64.b64encode(zlib.compress(b)).decode(), changed=diff)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('native', type=Path)
    parser.add_argument('fast', type=Path)
    args = parser.parse_args()
    for result in compare(args.native, args.fast):
        print(json.dumps(result))
