#!/usr/bin/env python3
"""Assemble experimental V2 firmware build inputs from explicit source checkouts.

The result is a source snapshot, not an installed server or a network setup.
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


def inventory(root):
    files = {}
    for path in sorted(root.rglob('*')):
        mode = path.lstat().st_mode
        if stat.S_ISLNK(mode):
            raise ValueError(f'symlink in staged inputs: {path}')
        if stat.S_ISREG(mode):
            files[path.relative_to(root).as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
        elif not stat.S_ISDIR(mode):
            raise ValueError(f'non-regular staged input: {path}')
    return files


def revision(path):
    try:
        result = subprocess.run(['git', '-C', str(path), 'rev-parse', '--verify', 'HEAD'],
                                capture_output=True, text=True, check=False)
    except FileNotFoundError:
        return None
    return result.stdout.strip() if result.returncode == 0 else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('firmware', 'bench-root', 'port', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--config', type=Path, help='optional complete host FreeRTOS configuration')
    args = parser.parse_args()
    firmware, bench_root, port, output = (getattr(args, n.replace('-', '_')).resolve() for n in
                                          ('firmware', 'bench-root', 'port', 'output'))
    config = args.config.resolve() if args.config else None
    project = bench_root / 'firmware'
    for protected in (firmware, bench_root / 'firmware', port, *((config.parent,) if config else ())):
        if output == protected or protected in output.parents:
            raise ValueError(f'output must be outside input tree: {protected}')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    if not output.parent.is_dir():
        raise FileNotFoundError(f'output parent does not exist: {output.parent}')

    tools = project / 'tools'
    revisions = {'firmware': revision(firmware)}
    firmware_root = firmware / 'Firmware' if (firmware / 'Firmware').is_dir() else firmware
    with tempfile.TemporaryDirectory(prefix='.v2-build-stage-', dir=output.parent) as temporary:
        temp = Path(temporary)
        # bench adaptation (AB-02): present this repository's copied trees in the layout the original
        # staging logic expects (a smoothie-sim tree and a lib-smoothie tree next to each other).
        views = temp / 'views'
        simulator, shared = views / 'smoothie-sim', views / 'lib-smoothie'
        lic = project / 'shared/licenses'
        for name in ('sim', 'shim'):
            shutil.copytree(project / 'shared' / name, simulator / name)
        for dest, src in (('LICENSE', 'smoothie-sim-LICENSE'), ('overlay/COPYING', 'smoothie-sim-overlay_COPYING'),
                          ('overlay/LICENSE-NOTE.md', 'smoothie-sim-overlay_LICENSE-NOTE.md'),
                          ('documentation/acknowledgements.md', 'smoothie-sim-documentation_acknowledgements.md')):
            (simulator / dest).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(lic / src, simulator / dest)
        shutil.copytree(project / 'shared/include', shared / 'include')
        shutil.copytree(project / 'shared/src', shared / 'src')
        shutil.copytree(project / 'host', shared / 'host',
                        ignore=shutil.ignore_patterns('storage', 'network', '.keep'))
        shutil.copyfile(lic / 'lib-smoothie-LICENSE', shared / 'LICENSE')
        shutil.copyfile(lic / 'lib-smoothie-NOTICE.md', shared / 'NOTICE.md')
        licenses = {'simulator-LICENSE': simulator / 'LICENSE',
                    'simulator-acknowledgements.md': simulator / 'documentation/acknowledgements.md',
                    'simulator-overlay-license.md': simulator / 'overlay/LICENSE-NOTE.md',
                    'firmware-LICENSE': firmware_root.parent / 'LICENSE'}
        license_data = {name: path.read_bytes() for name, path in licenses.items()}
        project_inputs = {'network': inventory(project / 'host/network'), 'storage': inventory(project / 'host/storage')}
        project_inputs['firmware_host'] = inventory(shared / 'host')
        shared_inputs = {name: inventory(shared / name) for name in ('include', 'src')}
        tool_inputs = inventory(tools)
        result = temp / 'result'
        result.mkdir()
        if config is None:
            config_dir = temp / 'config'
            config_dir.mkdir()
            config = config_dir / 'FreeRTOSConfig.h'
            base = (shared / 'host/FreeRTOSConfig.base.h').read_text()
            config.write_text(base + '\n#define INCLUDE_vTaskDelayUntil 1\n#define INCLUDE_uxTaskPriorityGet 1\n'
                              '#define INCLUDE_vTaskPrioritySet 1\n#define INCLUDE_xTaskGetCurrentTaskHandle 1\n'
                              '#define INCLUDE_eTaskGetState 1\n#define configUSE_TASK_NOTIFICATIONS 1\n'
                              '#define configSTACK_DEPTH_TYPE uint32_t\n\n#define configUSE_TRACE_FACILITY 1\n')
        def run(name, *arguments):
            subprocess.run([sys.executable, '-B', str(tools / name), *map(str, arguments)], check=True)
        run('stage_v2_firmware.py', '--firmware', firmware,
            '--source-stager', tools / 'stage_v2.py',
            '--instrumentation-stager', tools / 'stage_v2_patch.py',
            '--output', result / 'firmware')
        run('stage_v2_sim_runtime.py', '--simulator', simulator, '--output', result / 'smoothie-sim')
        for name in ('include', 'src'):
            shutil.copytree(shared / name, result / 'smoothie-sim/shared' / name)
        if any(inventory(shared / name) != expected or
               inventory(result / 'smoothie-sim/shared' / name) != expected
               for name, expected in shared_inputs.items()):
            raise ValueError('canonical mechanical source changed during staging')
        run('stage_v2_kernel.py', '--rtos', result / 'firmware/RTOS', '--port', port,
            '--config', config, '--output', result / 'host-rtos')
        run('stage_v2_network_config.py', '--source', result / 'firmware/Hal/network/include/FreeRTOSIPConfig.h',
            '--output', temp / 'network-config')
        shutil.copytree(result / 'firmware/Hal/network', result / 'network')
        shutil.copyfile(temp / 'network-config/FreeRTOSIPConfig.h', result / 'network/include/FreeRTOSIPConfig.h')
        shutil.copytree(shared / 'host', result / 'firmware_host')
        shutil.copytree(project / 'host/storage', result / 'storage')
        shutil.copytree(project / 'host/network', result / 'network', dirs_exist_ok=True)
        (result / 'licenses').mkdir()
        for name, contents in license_data.items():
            (result / 'licenses' / name).write_bytes(contents)
        if any(path.read_bytes() != license_data[name] for name, path in licenses.items()):
            raise ValueError('license or attribution input changed during staging')
        (result / 'pool').mkdir()
        shutil.copyfile(result / 'firmware/src/libs/MemoryPool.h', result / 'pool/MemoryPool.h')
        shutil.copyfile(result / 'firmware_host/Makefile.v2', result / 'smoothie-sim/Makefile.v2')
        if any(inventory(project / 'host' / name) != value for name, value in project_inputs.items() if name != 'firmware_host') or \
                inventory(shared / 'host') != project_inputs['firmware_host'] or inventory(tools) != tool_inputs:
            raise ValueError('server sources or staging tools changed during assembly')
        if any(inventory(shared / name) != expected for name, expected in shared_inputs.items()):
            raise ValueError('canonical shared source changed during assembly')
        if revisions != {'firmware': revision(firmware)}:
            raise ValueError('source revision changed during assembly')
        manifest = {'files': inventory(result), 'server_inputs': project_inputs, 'tools': tool_inputs,
                    'revisions': revisions, 'shared_inputs': shared_inputs,
                    'network_config': json.loads((temp / 'network-config/manifest.json').read_text())}
        output.mkdir()
        for path in result.iterdir():
            if path.is_dir():
                shutil.copytree(path, output / path.name)
            else:
                shutil.copyfile(path, output / path.name)
        (output / 'manifest.json').write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
