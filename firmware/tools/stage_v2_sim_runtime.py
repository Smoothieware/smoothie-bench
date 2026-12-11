#!/usr/bin/env python3
"""Snapshot simulator runtime inputs and stage the server's V2 HAL adaptations.

This prepares build inputs only; it does not provide a runnable server.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile

LICENSE_FILES = ('LICENSE', 'overlay/COPYING', 'overlay/LICENSE-NOTE.md')


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(root):
    files = {}
    for name in LICENSE_FILES:
        path = root / name
        if any(parent.is_symlink() for parent in (path, *path.parents) if parent != root.parent):
            raise ValueError(f'symlink in license input: {name}')
        if not path.is_file():
            raise ValueError(f'missing simulator license input: {name}')
        files[name] = digest(path)
    for name in ('sim', 'shim'):
        directory = root / name
        if directory.is_symlink() or not directory.is_dir():
            raise ValueError(f'missing simulator directory: {name}')
        for path in sorted(directory.rglob('*')):
            mode = path.lstat().st_mode
            if stat.S_ISLNK(mode):
                raise ValueError(f'symlink in simulator input: {path.relative_to(root)}')
            if stat.S_ISREG(mode):
                files[path.relative_to(root).as_posix()] = digest(path)
            elif not stat.S_ISDIR(mode):
                raise ValueError(f'non-regular simulator input: {path.relative_to(root)}')
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--simulator', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.simulator.resolve(), args.output.resolve()
    if output == source or source in output.parents or output.exists():
        raise ValueError('output must be a new directory outside simulator input')
    if not output.parent.is_dir():
        raise FileNotFoundError(f'output parent does not exist: {output.parent}')

    tools = Path(__file__).resolve().parent
    adapters = {'Adc.h': tools / 'stage_v2_sim_adc.py', 'Pwm.h': tools / 'stage_v2_sim_pwm.py'}
    tool_digests = {path.name: digest(path) for path in adapters.values()}
    tool_digests[Path(__file__).name] = digest(Path(__file__).resolve())
    before = inventory(source)
    shared = source.parent / 'lib-smoothie'
    adapted_shared = {'Adc.h': 'include/smoothie/v2/hal/Adc.h',
                      'Pwm.h': 'include/smoothie/v2/hal/Pwm.h'}
    shared_files = {'sim/v2/hal/Spi.h': 'include/smoothie/v2/hal/Spi.h',
                    'sim/v2/hal/Pin.h': 'include/smoothie/v2/hal/Pin.h',
                    'sim/v2/v2_callback_context.h': 'include/smoothie/v2/v2_callback_context.h',
                    'sim/v2/v2_step_timer.h': 'include/smoothie/v2/v2_step_timer.h',
                    'sim/v2/v2_scheduler.h': 'include/smoothie/v2/v2_scheduler.h',
                    'sim/v2/step_feedback.h': 'include/smoothie/v2/step_feedback.h',
                    'sim/v2/v2_step_timer.cpp': 'src/v2/v2_step_timer.cpp',
                    'sim/v2/v2_scheduler.cpp': 'src/v2/v2_scheduler.cpp',
                    'sim/v2/tmr_setup.cpp': 'src/v2/tmr_setup.cpp'}
    shared_inputs = {name: digest(shared / name) for name in (*shared_files.values(), *adapted_shared.values(), 'LICENSE', 'NOTICE.md')}
    with tempfile.TemporaryDirectory(prefix='.v2-simulator-stage-', dir=output.parent) as temp:
        root = Path(temp)
        snapshot = root / 'snapshot'
        snapshot.mkdir()
        for name in ('sim', 'shim'):
            shutil.copytree(source / name, snapshot / name)
        for name in LICENSE_FILES:
            (snapshot / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / name, snapshot / name)
        if inventory(snapshot) != before or inventory(source) != before:
            raise ValueError('simulator input changed or snapshot is incomplete')
        hal = snapshot / 'sim/v2/hal'
        for name, adapter in adapters.items():
            shutil.copyfile(shared / adapted_shared[name], hal / name)
            adapted = root / name
            subprocess.run([sys.executable, str(adapter), '--source', str(hal),
                            '--output', str(adapted)], check=True)
            metadata = json.loads((adapted / 'inputs.json').read_text())
            if metadata['simulator'] != shared_inputs[adapted_shared[name]] or metadata['stager'] != tool_digests[adapter.name]:
                raise ValueError(f'adapter inputs changed while staging {name}')
            shutil.copyfile(adapted / name, hal / name)
        if inventory(source) != before or any(digest(path) != tool_digests[path.name]
                                              for path in (*adapters.values(), Path(__file__).resolve())):
            raise ValueError('simulator input or staging tool changed during staging')
        for destination, name in shared_files.items():
            shutil.copyfile(shared / name, snapshot / destination)
        if any(digest(shared / name) != value for name, value in shared_inputs.items()):
            raise ValueError('shared library input changed during staging')
        manifest = {'inputs': before, 'outputs': inventory(snapshot), 'tools': tool_digests,
                    'shared_inputs': shared_inputs}
        output.mkdir()
        for name in ('sim', 'shim'):
            shutil.copytree(snapshot / name, output / name)
        for name in LICENSE_FILES:
            (output / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(snapshot / name, output / name)
        for name in ('LICENSE', 'NOTICE.md'):
            shutil.copyfile(shared / name, output / ('shared-library-' + name))
        (output / 'manifest.json').write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
