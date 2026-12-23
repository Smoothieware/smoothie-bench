"""Reconstruct the archived three-axis pocket job from measure_motion_transitions output."""
import argparse
import json
import math
from pathlib import Path


def load(lines):
    steps, pieces, signals = [], [], []
    for line in lines:
        if 'STEP ' in line:
            t, axis, sign = map(int, line.split('STEP ')[-1].split())
            steps.append((t, axis, sign))
        elif 'PIECE ' in line:
            t, dt, shape, *delta = line.split('PIECE ')[-1].split()
            pieces.append((int(t), int(dt), float(shape), tuple(map(int, delta))))
        elif 'OUTPUT ' in line:
            signals.append(line.split('OUTPUT ')[-1].strip().split())
    if not steps or not pieces:
        raise ValueError('missing transitions')
    return sorted(steps), sorted(pieces), signals


def reconstruct(steps, pieces, origins, interval):
    start, offset = origins
    native = [(t-start, axis, sign) for t, axis, sign in steps]
    fast = [(t-offset, dt, shape, delta) for t, dt, shape, delta in pieces]
    end = max(native[-1][0], fast[-1][0]+fast[-1][1])
    times = set(range(0, end+1, interval))
    times.update(t for t, _, _ in native)
    for t, dt, _, _ in fast:
        times.update((t, t+dt))
    exact_pos = [0]*3
    fast_pos = [0]*3
    i, j = 0, 0
    for t in sorted(times):
        while i < len(native) and native[i][0] <= t:
            _, axis, sign = native[i]
            exact_pos[axis] += sign
            i += 1
        while j < len(fast) and sum(fast[j][:2]) <= t:
            fast_pos = [a+b for a, b in zip(fast_pos, fast[j][3])]
            j += 1
        current = fast_pos
        if j < len(fast) and fast[j][0] <= t:
            begin, dt, shape, delta = fast[j]
            tau = (t-begin)/dt
            fraction = shape*tau + (1-shape)*tau*tau
            current = [a+math.copysign(math.floor(abs(b)*fraction+0.5), b)
                       for a, b in zip(fast_pos, delta)]
        yield t, [v/400 for v in exact_pos], [v/400 for v in current]


def stats(steps, pieces, origins, interval):
    from scipy.spatial import cKDTree

    points = list(reconstruct(steps, pieces, origins, interval))
    errors = [math.dist(e, f) for t, e, f in points]
    if points[-1][1] != [0]*3 or points[-1][2] != [0]*3:
        raise ValueError('unexpected final pose')
    paths = [[p[k] for p in points] for k in (1, 2)]
    # Report nearest visited samples separately. A crossing can hide ordering
    # errors, so this statistic cannot replace the common clock comparison.
    path_gap = []
    for source, target in (paths, paths[::-1]):
        gap, nearest = cKDTree(target).query(source)
        i = int(gap.argmax())
        path_gap.append(dict(max_mm=float(gap[i]), worst=source[i], nearest=target[nearest[i]]))
    per_axis = [[abs(e[i]-f[i]) for _, e, f in points] for i in range(3)]
    regular = [i for i, p in enumerate(points) if p[0] % interval == 0]
    time_p95 = [sorted(a[i] for i in regular)[math.ceil(len(regular)*.95)-1]
                for a in [*per_axis, errors]]
    return dict(interval_us=interval, samples=len(points), max_mm=max(errors),
                regular_p95_xyz_tip_mm=time_p95,
                path_gap=path_gap, final_drift_mm=errors[-1],
                axis_p95_mm=[sorted(a)[math.ceil(len(a)*.95)-1] for a in per_axis],
                axis_first_us=[next((p[0] for p, d in zip(points, a) if d), None) for a in per_axis],
                p95_mm=sorted(errors)[math.ceil(len(errors)*.95)-1],
                worst=points[errors.index(max(errors))],
                first=next((x for x in points if x[1]!=x[2]), None),
                axis_max_mm=[max(abs(e[i]-f[i]) for t,e,f in points) for i in range(3)],
                trace=[x for x in points if x[0]%20000==0])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('log', type=Path)
    args = parser.parse_args()
    steps, pieces, signals = load(args.log.read_text().splitlines())
    origins = (steps[0][0], pieces[0][0])
    common = min(origins)
    print(json.dumps(dict(type='result', steps=len(steps), pieces=len(pieces), origins_us=origins,
                          signals=signals, end_us=[steps[-1][0], sum(pieces[-1][:2])],
                          raw_clock=stats(steps,pieces,(common,common),1000),
                          motion_clock=[stats(steps,pieces,origins,dt) for dt in (1000,500,250)])))
