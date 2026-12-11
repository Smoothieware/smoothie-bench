#!/usr/bin/env python3
"""Direct selected firmware file consumers through the instance SD adapter."""
import argparse
import hashlib
import json
from pathlib import Path

GROUPS = {
    'zprobe': {'CartGridStrategy.cpp': 2, 'DeltaGridStrategy.cpp': 2},
    'wget': {'wget.cpp': 1},
    'libs': {'ymodem.cpp': 1, 'ecce.cpp': 0},
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = next((parent for parent in source.parents if parent.name == 'Firmware'), source)
    if output == protected or protected in output.parents or output.exists():
        raise ValueError('output must be a new directory outside the input tree')
    files = GROUPS.get(source.name)
    if not files:
        raise ValueError('unsupported firmware consumer group')
    inputs, staged = {}, {}
    for name, expected in files.items():
        raw = (source / name).read_bytes()
        text = raw.decode()
        if text.count('fopen(') != expected:
            raise ValueError(f'unsupported file-open layout: {name}')
        if name == 'ecce.cpp':
            for old, new in (('std::ifstream inFile;', 'V2SdFileStream inFile;'),
                             ('std::ofstream outFile;', 'V2SdFileStream outFile;')):
                if text.count(old) != 1:
                    raise ValueError('unsupported editor stream layout')
                text = text.replace(old, new)
            text = '#include "v2_sd_stream.h"\n' + text
        else:
            text = '#include "v2_sd_stdio.h"\n' + text.replace('fopen(', 'v2_sd_fopen(')
        inputs[name] = hashlib.sha256(raw).hexdigest()
        staged[name] = text
    output.mkdir(parents=True)
    for name, text in staged.items():
        (output / name).write_text(text)
    (output / 'inputs.json').write_text(json.dumps({
        'firmware': inputs, 'stager': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    }, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
