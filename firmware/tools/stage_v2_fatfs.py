#!/usr/bin/env python3
"""Preserve FatFs integer widths in a staged native firmware tree."""
import argparse
import hashlib
import json
from pathlib import Path


def adapt(raw):
    text = raw.decode()
    changes = (('typedef long\t\t\tLONG;', 'typedef int32_t\t\t\tLONG;'),
               ('typedef unsigned long\tDWORD;', 'typedef uint32_t\tDWORD;'),
               ('#define FF_INTEGER', '#define FF_INTEGER\n#include <stdint.h>'))
    for old, new in changes:
        if text.count(old) != 1:
            raise ValueError('unsupported FatFs integer layout')
        text = text.replace(old, new)
    return text.encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    if output == source or source in output.parents:
        raise ValueError('output must be outside the input tree')
    raw = (source / 'integer.h').read_bytes()
    staged = adapt(raw)
    output.mkdir()
    (output / 'integer.h').write_bytes(staged)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
