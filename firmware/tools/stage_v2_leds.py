#!/usr/bin/env python3
"""Adapt firmware LED toggling to the native simulator Pin interface."""
import argparse
import hashlib
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = next((parent for parent in source.parents if parent.name == 'Firmware'), source)
    if output == protected or protected in output.parents or output.exists():
        raise ValueError('output must be a new directory outside the firmware tree')
    raw = (source / 'leds.cpp').read_bytes()
    text = raw.decode()
    old = '    leds[led]->toggle();'
    if text.count(old) != 1 or text.count('#include "Pin.h"') != 1:
        raise ValueError('unsupported firmware LED layout')
    text = text.replace(old, '    leds[led]->set(!leds[led]->get());')
    text = text.replace('#include "Pin.h"', '#include <Pin.h>')
    output.mkdir(parents=True)
    (output / 'leds.cpp').write_text(text)
    (output / 'inputs.json').write_text(json.dumps({
        'firmware': hashlib.sha256(raw).hexdigest(),
        'stager': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    }, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
