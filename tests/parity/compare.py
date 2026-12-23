"""Compare paired observation streams, preserving order, omissions, raw fields and simulated latency."""
import argparse
import difflib
import json
from pathlib import Path


def identity(event):
    return event['action'], event['kind'], event['channel']


def differences(native, fast):
    matches = difflib.SequenceMatcher(None, list(map(identity, native)), list(map(identity, fast)), autojunk=False)
    for op, i, end_i, j, end_j in matches.get_opcodes():
        if op != 'equal':
            yield dict(kind=op, native_index=i, fast_index=j, native=native[i:end_i], fast=fast[j:end_j])
            continue
        for offset in range(end_i - i):
            left, right = native[i + offset], fast[j + offset]
            if left == right:
                continue
            yield dict(kind='event', native_index=i + offset, fast_index=j + offset,
                       delay_us=right['time_us'] - left['time_us'], native=left, fast=right,
                       changed=sorted(k for k in left.keys() | right.keys()
                                      if k not in left or k not in right or left[k] != right[k]))


def read(path):
    events = [json.loads(line) for line in path.read_text().splitlines()]
    if not events or events[-1]['kind'] != 'complete':
        raise ValueError(f'{path}: incomplete observation stream')
    if any(b['time_us'] < a['time_us'] for a, b in zip(events, events[1:])):
        raise ValueError(f'{path}: simulated time moved backwards')
    return events


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('native', type=Path)
    parser.add_argument('fast', type=Path)
    args = parser.parse_args()
    changes = list(differences(read(args.native), read(args.fast)))
    print(json.dumps(dict(type='result', differences=changes)))
    raise SystemExit(int(bool(changes)))
