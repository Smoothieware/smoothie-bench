"""Simulated electrical pulses on an inverted Z limit while moving at 10 mm/s."""
import argparse
from collections import Counter
import time
import hashlib
import json
from pathlib import Path
import tempfile

from input_read import CONFIG, PIN, advance, isolated_board, record

LIMIT = CONFIG.split('[zprobe]')[0] + """[endstops]
maxz.enable = true
maxz.axis = Z
maxz.pin = PG2^!
maxz.homing_direction = home_to_max
maxz.limit_enable = true
common.debounce_ms = 20
"""


# Pulse windows in simulated microseconds. The two-sample case never reaches
# the third active poll required by Endstops::check_limits for 20 ms debounce.
WINDOWS = {
    'held': [(1_000_000, 1_501_000)],
    'pulse': [(1_501_000, 1_505_000)],
    'two_samples': [(1_501_000, 1_525_000)],
    'sustained': [(1_501_000, 1_540_000)],
    'interrupted': [(1_501_000, 1_515_000), (1_525_000, 1_545_000)],
}


def trial(binary, folder, case):
    log = folder / 'board.log'
    with log.open('wb') as output, isolated_board(binary, folder, LIMIT, output) as (host, console):
        held = case == 'held'
        reports = advance(host, 1_100_000, record(11, PIN, 1_000_000, bytes([int(not held)])))
        console.send('G1 Z10 F600\n')
        replies = [console.recv(timeout=5)]
        reports += advance(host, 1_501_000)
        end = 1_501_000
        for start, release in WINDOWS[case]:
            if start != end and not held:
                reports += advance(host, start, record(11, PIN, end, bytes([1])))
            if not held:
                reports += advance(host, release, record(11, PIN, start, bytes([0])))
            end = release
        reports += advance(host, 2_600_000, record(11, PIN, end, bytes([1])))
        console.send('M114\n')
        while 'C: X:' not in ''.join(replies) and len(replies) < 20:
            replies.append(console.recv(timeout=5))
    messages = [line for line in log.read_text().splitlines() if 'limit' in line.lower()]
    return dict(case=case, reports=reports, replies=replies, broadcasts=messages)


def travel(binary, folder):
    """Count Move records during 100 mm at 1 mm/s with a clear limit."""
    with isolated_board(binary, folder, LIMIT) as (host, console):
        advance(host, 1_100_000, record(11, PIN, 1_000_000, bytes([1])))
        console.send('G1 Z100 F60\n')
        assert 'ok' in console.recv(timeout=5)
        counts = Counter()
        start = time.perf_counter()
        advance(host, 103_100_000, counts=counts)
        elapsed = (time.perf_counter() - start) * 1000
        console.send('M114\n')
        answer = ''
        while 'C: X:' not in answer:
            answer += console.recv(timeout=5)
        assert 'Z:100.0000' in answer and counts[17] > 0, answer
        return dict(case='clear_travel', move_records=counts[17], wall_ms=elapsed, reply=answer)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('scratch', type=Path)
    parser.add_argument('--travel', action='store_true')
    args = parser.parse_args()
    if args.travel:
        with tempfile.TemporaryDirectory(dir=args.scratch) as root:
            result = travel(args.binary.resolve(), Path(root))
        print(json.dumps(dict(type='result', sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(), **result)))
        raise SystemExit(0)
    results = []
    for case in WINDOWS:
        with tempfile.TemporaryDirectory(dir=args.scratch) as root:
            result = trial(args.binary.resolve(), Path(root), case)
        print(json.dumps(dict(type='result', sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(), **result)))
        results.append(result)
    for result in results:
        text = ''.join(result['replies'] + result['broadcasts'])
        stop = result['case'] not in ('pulse', 'two_samples')
        assert ('ALARM: Hard limit -Z' in text) == stop, result
        assert ('hard limits are now enabled' in text) == stop, result
        assert 'C: X:' in text and ('Z:10.0000' in text) != stop, result
        observed = [r['observed'] for r in result['reports'] if r['read'] and r['level'] == 0]
        if result['case'] == 'held':
            assert len(observed) == 1 and observed[0] > 1_100_000, result
        else:
            assert observed == {'pulse': [], 'two_samples': [1510000], 'sustained': [1510000],
                                'interrupted': [1510000, 1530000]}[result['case']], result
