#!/usr/bin/env python3
"""Adapt the simulator ADC model to the V2 firmware startup hooks."""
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
    protected = next((parent for parent in source.parents if parent.name in ('smoothie-sim', 'lib-smoothie')), source)
    if output == protected or protected in output.parents or output.exists():
        raise ValueError('output must be a new directory outside simulator input')
    raw = (source / 'Adc.h').read_bytes()
    text = raw.decode()
    marker = 'class Adc {\npublic:\n'
    if text.count(marker) != 1 or 'post_config_setup' in text or 'allocated_count' in text:
        raise ValueError('unsupported simulator ADC layout')
    # The simulator acquires channels eagerly and reads synthetic values on
    # demand. Its startup hooks therefore need no hardware setup.
    hooks = ('    static std::size_t allocated_count() {\n'
             '        return std::count(allocated().begin(), allocated().end(), true);\n'
             '    }\n'
             '    static bool post_config_setup() { return allocated_count() != 0; }\n'
             '    static bool start() { return allocated_count() != 0; }\n')
    output.mkdir(parents=True)
    (output / 'Adc.h').write_text(text.replace(marker, marker + hooks))
    (output / 'inputs.json').write_text(json.dumps({
        'simulator': hashlib.sha256(raw).hexdigest(),
        'stager': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    }, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
