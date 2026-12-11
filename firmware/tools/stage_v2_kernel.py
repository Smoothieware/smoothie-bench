#!/usr/bin/env python3
"""Stage the checked V2 FreeRTOS kernel and POSIX port with a supplied host configuration."""
import argparse
import json
from pathlib import Path
import shutil
import tempfile

from v2_freertos_compat import PORT_HASHES, FIRMWARE_HASHES, adapt, digest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rtos', type=Path, required=True)
    parser.add_argument('--port', type=Path, required=True)
    parser.add_argument('--config', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    rtos, port, config, output = (p.resolve() for p in (args.rtos, args.port, args.config, args.output))
    if output.exists() or any(output == p or p in output.parents for p in (rtos.parent, port, config.parent)):
        raise ValueError('output must be a new directory outside all input trees')
    if not output.parent.is_dir():
        raise FileNotFoundError(f'output parent does not exist: {output.parent}')
    paths = {f'kernel/include/{p.name}': p for p in sorted((rtos / 'include').glob('*.h'))}
    for name in ('tasks.c', 'queue.c', 'list.c', 'timers.c', 'event_groups.c'):
        paths[f'kernel/src/{name}'] = rtos / 'src' / name
    paths.update({f'port/{name}': port / name for name in PORT_HASHES})
    paths['config/FreeRTOSConfig.h'] = config
    paths['tools/stage_v2_kernel.py'] = Path(__file__).resolve()
    paths['tools/v2_freertos_compat.py'] = Path(__file__).with_name('v2_freertos_compat.py').resolve()
    data = {name: path.read_bytes() for name, path in paths.items()}
    for name, expected in PORT_HASHES.items():
        if digest(data[f'port/{name}']) != expected:
            raise ValueError(f'wrong upstream port file: {name}')
    for name, expected in FIRMWARE_HASHES.items():
        if digest(data[f'kernel/{name}']) != expected:
            raise ValueError(f'unsupported firmware kernel: {name}')
    with tempfile.TemporaryDirectory(prefix='.v2-kernel-stage-', dir=output.parent) as temp:
        root = Path(temp)
        for name, contents in data.items():
            target = root / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(contents)
        shutil.copyfile(root / 'port/portmacro.h', root / 'kernel/include/portmacro.h')
        shutil.copyfile(root / 'config/FreeRTOSConfig.h', root / 'kernel/include/FreeRTOSConfig.h')
        adapt(root)
        if any(path.read_bytes() != data[name] for name, path in paths.items()):
            raise ValueError('kernel input changed during staging')
        files = {p.relative_to(root).as_posix(): digest(p.read_bytes())
                 for directory in ('kernel', 'port') for p in sorted((root / directory).rglob('*')) if p.is_file()}
        output.mkdir()
        for name in ('kernel', 'port'):
            shutil.copytree(root / name, output / name)
        (output / 'manifest.json').write_text(json.dumps(
            {'inputs': {name: digest(value) for name, value in data.items()}, 'outputs': files},
            indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
