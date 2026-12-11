#!/usr/bin/env python3
"""Adapt V2 FreeRTOS networking for TAP without changing the firmware checkout."""
import argparse
import hashlib
import json
from pathlib import Path
import re


HOST_OPTIONS = ('ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM', 'ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM',
                'ipconfigZERO_COPY_RX_DRIVER', 'ipconfigZERO_COPY_TX_DRIVER')


def adapt_config(config, extra_disabled=()):
    for name in (*HOST_OPTIONS, *extra_disabled):
        pattern = r'(^#define[ \t]+' + re.escape(name) + r'[ \t]+)\(?[ \t]*1[ \t]*\)?'
        config, count = re.subn(pattern, r'\g<1>0', config, flags=re.M)
        if count != 1:
            raise ValueError(f'incompatible network configuration: {name}')
    return config


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = next((p for p in source.parents if p.name == 'Firmware'), source.parent)
    if output.exists() or output == protected or protected in output.parents:
        raise ValueError('output must be a new directory outside firmware input')
    raw = source.read_bytes()
    staged = adapt_config(raw.decode()).encode()
    if source.read_bytes() != raw:
        raise ValueError('network configuration changed during staging')
    output.mkdir()
    (output / source.name).write_bytes(staged)
    (output / 'manifest.json').write_text(json.dumps({
        'input': hashlib.sha256(raw).hexdigest(),
        'output': hashlib.sha256(staged).hexdigest(),
        'stager': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    }, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
