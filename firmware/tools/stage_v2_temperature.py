#!/usr/bin/env python3
"""Reject unsupported temperature sensors in a staged V2 firmware source."""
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
    protected = source
    for parent in source.parents:
        if parent.name == 'Firmware':
            protected = parent
            break
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(output)
    raw = (source / 'TemperatureControl.cpp').read_bytes()
    text = raw.decode()
    old = '        sensor = new TempSensor(); // A dummy implementation'
    new = ('        printf("ERROR: configure-temperature: %s sensor %s is unsupported on the host\\n",\n'
           '               name, sensor_type.c_str());\n'
           '        return false;')
    if text.count(old) != 1:
        raise ValueError('unsupported firmware temperature sensor layout')
    digest = lambda data: hashlib.sha256(data).hexdigest()
    output.mkdir(parents=True)
    (output / 'TemperatureControl.cpp').write_text(text.replace(old, new))
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, sort_keys=True, indent=2) + '\n')


if __name__ == '__main__':
    main()
