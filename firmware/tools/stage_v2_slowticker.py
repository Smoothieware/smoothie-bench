#!/usr/bin/env python3
"""Adapt firmware FreeRTOS timer identifiers to native pointer width."""
import argparse
import hashlib
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source.parent.parent if source.name == 'libs' and source.parent.name == 'src' else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(output)
    raw = (source / 'SlowTicker.cpp').read_bytes()
    text = raw.decode()
    for old, new in (
        ('#include <cstdio>', '#include <cstdio>\n#include <cstdint>'),
        ('int idx= (int)pvTimerGetTimerID(xTimer);',
         'auto idx= reinterpret_cast<std::uintptr_t>(pvTimerGetTimerID(xTimer));'),
        ('(void *)n, timer_handler',
         'reinterpret_cast<void *>(static_cast<std::uintptr_t>(n)), timer_handler'),
        ('"SlowTicker%lu", n', '"SlowTicker%u", n'),
        ('"DEBUG: SlowTicker %lu added freq: %luHz, period: %lums\\n"',
         '"DEBUG: SlowTicker %u added freq: %uHz, period: %ums\\n"'),
    ):
        if text.count(old) != 1:
            raise ValueError('unsupported firmware SlowTicker layout')
        text = text.replace(old, new)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    output.mkdir(parents=True)
    (output / 'SlowTicker.cpp').write_text(text)
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, sort_keys=True, indent=2) + '\n')


if __name__ == '__main__':
    main()
