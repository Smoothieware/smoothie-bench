"""Measure the sampled pocket surface from measure_face_pocket_rays --nocapture."""
import argparse
import json
from pathlib import Path

import numpy as np
from scipy.spatial import cKDTree


def endpoints(axis, pitch, a, b, intervals):
    # Cell boundaries inside a continuous solid are not surfaces.
    ends = []
    for lo, hi in intervals:
        if ends and ends[-1] == lo:
            ends.pop()
        else:
            ends.append(lo)
        ends.append(hi)
    for position in ends:
        point = [a * pitch, b * pitch]
        point.insert('XYZ'.index(axis), position)
        yield point


def distances(source, target):
    values, nearest = cKDTree(target).query(source)
    i = values.argmax()
    return dict(count=len(source), median_mm=float(np.median(values)),
                p95_mm=float(np.percentile(values, 95)), max_mm=float(values[i]),
                worst_mm=source[i].tolist(), nearest_mm=target[nearest[i]].tolist())


def measure(rows):
    pitch = rows['Z']['pitch_mm']
    native, fast = [], []
    directions = {}
    for axis, r in rows.items():
        union = 0
        for a, b, common in r['unchanged']:
            points = list(endpoints(axis, pitch, a, b, common))
            native.extend(points)
            fast.extend(points)
            union += sum(hi - lo for lo, hi in common)
        for a, b, _, extra, left, right in r['changed']:
            native.extend(endpoints(axis, pitch, a, b, left))
            fast.extend(endpoints(axis, pitch, a, b, right))
            union += sum(hi - lo for lo, hi in left) + extra
        union *= pitch ** 2
        diff = r['missing_mm3'] + r['excess_mm3']
        w, h = r['size']
        # A lattice includes the upper boundary, where the box is empty.
        stock = 12 * 12 * 5
        removed_either = stock - union + diff
        directions[axis] = dict(changed=len(r['changed']), rays=w*h, missing_mm3=r['missing_mm3'],
                                excess_mm3=r['excess_mm3'], union_mm3=union,
                                fraction_union=diff / union if union else None,
                                fraction_removed=diff / removed_either if removed_either else None)
    e, f = (np.unique(x, axis=0) for x in (native, fast))
    return dict(directions=directions, native_to_fast=distances(e, f), fast_to_native=distances(f, e))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('log', type=Path)
    groups = {}
    with parser.parse_args().log.open() as stream:
        for line in stream:
            if '"unchanged":' not in line:
                continue
            row = json.loads(line[line.index('{'):])
            group = groups.setdefault((row['mode'], row['pitch_mm']), {})
            assert row['axis'] not in group
            group[row['axis']] = row
    assert set(groups) == {(m, p) for m in ['full', 'optimized'] for p in [0.1, 0.05]}
    for (mode, pitch), group in groups.items():
        assert set(group) == set('XYZ')
        print(json.dumps(dict(type='result', mode=mode, pitch_mm=pitch, **measure(group))))
