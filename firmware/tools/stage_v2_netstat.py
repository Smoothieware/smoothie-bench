#!/usr/bin/env python3
"""Adapt the firmware network diagnostic format to native integer widths."""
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
    protected = source.parent.parent.parent if source.name == 'src' and source.parent.name == 'network' and source.parent.parent.name == 'Hal' else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(output)
    raw = (source / 'netstat.cpp').read_bytes()
    text = raw.decode()
    old = '" %ld/%ld",\n                                                     ( int32_t ) pxSocket->u.xTCP.usChildCount,\n                                                     ( int32_t ) pxSocket->u.xTCP.usBacklog'
    new = '" %u/%u",\n                                                     ( unsigned int ) pxSocket->u.xTCP.usChildCount,\n                                                     ( unsigned int ) pxSocket->u.xTCP.usBacklog'
    if text.count(old) != 1:
        raise ValueError('unsupported firmware network diagnostic layout')
    digest = lambda data: hashlib.sha256(data).hexdigest()
    output.mkdir(parents=True)
    (output / 'netstat.cpp').write_text(text.replace(old, new))
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, sort_keys=True, indent=2) + '\n')


if __name__ == '__main__':
    main()
