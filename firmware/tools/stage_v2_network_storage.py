#!/usr/bin/env python3
"""Connect firmware network service file calls to the virtual SD adapter."""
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
    if output == source or source in output.parents:
        raise ValueError('output must be outside the input tree')
    raw = (source / 'ff_stdio.h').read_bytes()
    text = raw.decode()
    for old, new in (('#include "ff.h"', '#include "ff.h"\n#include "v2_sd_stdio.h"'),
                     ('#define ff_fopen fopen', '#define ff_fopen v2_sd_fopen'),
                     ('#define ff_remove(a) unlink(a)', '#define ff_remove(a) v2_sd_unlink(a)')):
        if text.count(old) != 1:
            raise ValueError('unsupported firmware network storage layout')
        text = text.replace(old, new)
    output.mkdir()
    (output / 'ff_stdio.h').write_text(text)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
