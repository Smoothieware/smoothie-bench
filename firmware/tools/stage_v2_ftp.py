#!/usr/bin/env python3
"""Correct target-width FTP format strings in staged native firmware."""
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
    raw = (source / 'FreeRTOS_FTP_server.c').read_bytes()
    text = raw.decode()
    changes = (
        ('sscanf( pcPtr, "%lu", &pxClient->ulRestartOffset )', 'sscanf( pcPtr, "%u", &pxClient->ulRestartOffset )'),
        ('350 Restarting at %lu.', '350 Restarting at %u.'),
        ('"213 %lu\\r\\n", pxClient->ulRecvBytes', '"213 %u\\r\\n", pxClient->ulRecvBytes'),
        ('data connection to %lxip:%u', 'data connection to %xip:%u'),
        ('226 Used %lu Total %lu KB (%lu %% free)', '226 Used %u Total %u KB (%u %% free)'),
    )
    for old, new in changes:
        if text.count(old) != 1:
            raise ValueError('unsupported firmware FTP diagnostic layout')
        text = text.replace(old, new)
    output.mkdir()
    (output / 'FreeRTOS_FTP_server.c').write_text(text)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
