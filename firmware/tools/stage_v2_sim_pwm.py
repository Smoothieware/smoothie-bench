#!/usr/bin/env python3
"""Adapt the simulator PWM model to the firmware's post-configuration hook."""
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
    raw = (source / 'Pwm.h').read_bytes()
    text = raw.decode()
    marker = 'class Pwm {\npublic:\n'
    if text.count(marker) != 1 or 'post_config_setup' in text:
        raise ValueError('unsupported simulator PWM layout')
    # The simulator allocates and configures channels eagerly in setup and the
    # constructor; unlike STM32 hardware it has no deferred timer setup.
    text = text.replace(marker, marker + '    static bool post_config_setup() { return true; }\n')
    output.mkdir(parents=True)
    (output / 'Pwm.h').write_text(text)
    (output / 'inputs.json').write_text(json.dumps({
        'simulator': hashlib.sha256(raw).hexdigest(),
        'stager': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    }, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
