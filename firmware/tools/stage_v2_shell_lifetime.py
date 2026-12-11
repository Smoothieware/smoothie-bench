#!/usr/bin/env python3
"""Stage V2 shell connection teardown around retained output streams."""
import argparse
import hashlib
import json
from pathlib import Path
import re


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError('unsupported firmware shell lifetime layout')
    return text.replace(old, new)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source.parent.parent.parent.parent if (source.name, source.parent.name, source.parent.parent.name, source.parent.parent.parent.name) == ('network', 'utils', 'modules', 'src') else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    raw = (source / 'Shell.cpp').read_bytes()
    text = raw.decode()
    text = replace_once(text, '// Stores OutputStreams that need to be deleted when done\nusing gc_t = OutputStream*;\nstatic RingBuffer<gc_t, MAX_SERV * 2> gc;\n', '')
    start = text.index('    p_shell->magic = 0; // safety')
    end = text.index('    // Free shell state', start)
    old = text[start:end]
    if old.count('p_shell->os->set_closed();') != 1 or old.count('FreeRTOS_closesocket(p_shell->socket);') != 1:
        raise ValueError('unsupported shell close sequence')
    text = text[:start] + ('    // Wait for any active callback before releasing its socket and captured state.\n'
        '    p_shell->os->retire();\n'
        '    p_shell->magic = 0;\n'
        '    FreeRTOS_FD_CLR(p_shell->socket, p_shell->ss, eSELECT_ALL);\n'
        '    FreeRTOS_closesocket(p_shell->socket);\n\n') + text[end:]
    pattern = r'// This will delete any OutputStreams that are done\n.*?^static volatile bool abort_shell = false;'
    text, count = re.subn(pattern, 'static volatile bool abort_shell = false;', text, flags=re.M | re.S)
    if count != 1:
        raise ValueError('unsupported shell garbage collector layout')
    pattern = r'    // OutputStream garbage collector timer\n.*?^    }\n'
    text, count = re.subn(pattern, '', text, flags=re.M | re.S)
    if count != 1:
        raise ValueError('unsupported shell garbage collector timer layout')
    text = replace_once(text, '    xTimerDelete(timer_handle, 0);\n', '')
    output.mkdir(parents=True)
    (output / 'Shell.cpp').write_text(text)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw), 'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
