#!/usr/bin/env python3
"""Stage a bounded compatibility test, never modify firmware or port inputs.

Upstream port: FreeRTOS/FreeRTOS-Kernel commit 9c048e0c71ee43630394981a86f5265bc57131e4,
portable/ThirdParty/GCC/Posix. The original MIT copyright notices remain in its files.
This is experimental test scaffolding, not a supported firmware build pipeline.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'tools'))
from v2_freertos_compat import PORT_HASHES, FIRMWARE_HASHES, digest, adapt
from stage_v2_network_config import adapt_config

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rtos', required=True, type=Path)
    parser.add_argument('--port', required=True, type=Path)
    parser.add_argument('--network', type=Path, help='firmware Hal/network directory for the optional TCP/IP test')
    parser.add_argument('--volume', action='store_true', help='stage the V2 SD volume test')
    parser.add_argument('--static-fallback', action='store_true', help='test the stack static-address fallback')
    parser.add_argument('--output', required=True, type=Path, help='new directory beneath marked task scratch')
    args = parser.parse_args()
    if args.static_fallback and args.network is None:
        parser.error('--static-fallback requires --network')
    test_dir = Path(__file__).resolve().parent
    output = args.output.resolve()
    protected_roots = [args.rtos.resolve().parent, args.port.resolve(), test_dir]
    if args.network is not None:
        protected_roots.append(args.network.resolve().parent.parent)
    for protected in protected_roots:
        if output == protected or protected in output.parents:
            raise ValueError(f'output must be outside input tree: {protected}')
    inputs = {}
    inputs['test_inputs/v2_freertos_compat.py'] = (test_dir.parent.parent / 'tools/v2_freertos_compat.py').read_bytes()
    inputs['test_inputs/stage_v2_network_config.py'] = (test_dir.parent.parent / 'tools/stage_v2_network_config.py').read_bytes()
    inputs['test_inputs/static_fallback'] = str(args.static_fallback).encode()
    inputs['test_inputs/FreeRTOSConfig.h'] = (test_dir.parent.parent / 'host/FreeRTOSConfig.base.h').read_bytes()
    test_names = ['kernel_test.c', 'Makefile', 'stage_test.py']
    if args.volume:
        test_names += ['sd_volume_test.c', 'sd_stream_test.cpp', 'Makefile.volume']
    if args.network is not None:
        test_names += ['network_test.c', 'network_start_test.cpp', 'Makefile.network']
    for name in test_names:
        inputs['test_inputs/' + name] = (test_dir / name).read_bytes()
    for rel in sorted(args.rtos.joinpath('include').glob('*.h')):
        inputs['kernel/include/' + rel.name] = rel.read_bytes()
    kernel_sources = ['tasks.c', 'queue.c', 'list.c', 'timers.c']
    if args.network is not None:
        kernel_sources.append('event_groups.c')
    for name in kernel_sources:
        inputs['kernel/src/' + name] = (args.rtos / 'src' / name).read_bytes()
    for name, expected in PORT_HASHES.items():
        data = (args.port / name).read_bytes()
        if digest(data) != expected:
            raise ValueError(f'wrong upstream port file: {name}')
        inputs['port/' + name] = data
    for name, expected in FIRMWARE_HASHES.items():
        if digest(inputs['kernel/' + name]) != expected:
            raise ValueError(f'unsupported firmware kernel: {name}')
    if args.network is not None:
        firmware_network = args.network.parent.parent / 'src/modules/utils/network/Network.cpp'
        inputs['firmware_network/Network.cpp'] = firmware_network.read_bytes()
        inputs['stage_v2_network.py'] = (test_dir.parent.parent / 'tools/stage_v2_network.py').read_bytes()
        inputs['v2_network_start_extract.py'] = (test_dir.parent / 'v2_network_start_extract.py').read_bytes()
        paths = list(args.network.glob('*.c'))
        paths += list((args.network / 'include').glob('*.h'))
        paths += list((args.network / 'portable/Compiler/GCC').glob('*.h'))
        paths.append(args.network / 'portable/BufferManagement/BufferAllocation_2.c')
        for path in sorted(paths):
            inputs['network/' + str(path.relative_to(args.network))] = path.read_bytes()
        config = inputs['network/include/FreeRTOSIPConfig.h']
        if digest(config) != 'b9f723d5c64efdce1aab7ce6e30070a601c8c9c6fc041663768db9f2ee640e67':
            raise ValueError('unsupported firmware network configuration')
        for name in ('tap_frame_io.cpp', 'tap_frame_io.h', 'tap_link.h', 'v2_freertos_network.cpp', 'v2_freertos_network.h',
                     'v2_network_identity.cpp', 'v2_network_identity.h', 'v2_network_entropy.cpp',
                     'v2_network_address.cpp', 'mac_address.h', 'network_status.h',
                     'network_status_codec.cpp', 'network_status_codec.h', 'network_status_snapshot.cpp',
                     'network_status_snapshot.h', 'network_status_transport.cpp', 'network_status_transport.h'):
            inputs[name] = (test_dir.parent.parent / 'host/network' / name).read_bytes()
        for name in ('v2_host_startup.cpp', 'v2_host_startup.h', 'v2_rtos_heap.cpp', 'v2_network_report.cpp', 'v2_network_report.h', 'v2_bench_stream.cpp', 'v2_bench_stream.h', 'bench_wire.h'):
            inputs[name] = (test_dir.parent.parent / 'host' / name).read_bytes()
    if args.network is not None:
        inputs['frame_tap_ioctl_fixture.cpp'] = (test_dir.parent / 'frame_tap_ioctl_fixture.cpp').read_bytes()
    if args.volume:
        inputs['stage_v2_fatfs.py'] = (test_dir.parent.parent / 'tools/stage_v2_fatfs.py').read_bytes()
        for name in ('v2_sd_volume.cpp', 'v2_sd_volume.h', 'v2_fatfs_directory.cpp', 'v2_fatfs_enumeration.cpp', 'v2_fatfs_file.cpp', 'v2_sd_stdio.cpp', 'v2_sd_stdio.h', 'v2_sd_stream.cpp', 'v2_sd_stream.h', 'v2_fatfs_internal.h', 'sd_open.cpp', 'sd_open.h',
                     'v2_fatfs_paths.cpp', 'v2_fatfs_paths.h'):
            inputs[name] = (test_dir.parent.parent / 'host/storage' / name).read_bytes()
        inputs['v2_rtos_heap.cpp'] = (test_dir.parent.parent / 'host/v2_rtos_heap.cpp').read_bytes()
        for name in ('ff.h', 'ffconf.h', 'integer.h'):
            inputs['fatfs/' + name] = (args.rtos.parent / 'Hal/sdmmc/fatfs' / name).read_bytes()
    if args.output.exists():
        raise FileExistsError(f'output already exists: {args.output}')
    args.output.mkdir(parents=True)
    for name, data in inputs.items():
        target = args.output / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    (args.output / 'inputs.json').write_text(json.dumps({k: digest(v) for k, v in inputs.items()}, indent=2, sort_keys=True) + '\n')
    shutil.copyfile(args.output / 'test_inputs/FreeRTOSConfig.h', args.output / 'kernel/include/FreeRTOSConfig.h')
    shutil.copyfile(args.output / 'port/portmacro.h', args.output / 'kernel/include/portmacro.h')
    shutil.copyfile(args.output / 'test_inputs/kernel_test.c', args.output / 'test.c')
    shutil.copyfile(args.output / 'test_inputs/Makefile', args.output / 'Makefile')
    if args.volume:
        adaptation = args.output / 'fatfs-adaptation'
        subprocess.run([sys.executable, str(args.output / 'stage_v2_fatfs.py'),
                        '--source', str(args.output / 'fatfs'), '--output', str(adaptation)], check=True)
        shutil.copyfile(adaptation / 'integer.h', args.output / 'fatfs/integer.h')
        for name in ('sd_volume_test.c', 'sd_stream_test.cpp', 'Makefile.volume'):
            shutil.copyfile(args.output / 'test_inputs' / name, args.output / name)
    adapt(args.output)
    if args.network is not None:
        subprocess.run([sys.executable, str(args.output / 'stage_v2_network.py'),
                        '--source', str(args.output / 'firmware_network'),
                        '--output', str(args.output / 'network-start-stage')], check=True)
        subprocess.run([sys.executable, str(args.output / 'v2_network_start_extract.py'),
                        str(args.output / 'network-start-stage/Network.cpp'),
                        str(args.output / 'network_start.inc')], check=True)
        config_path = args.output / 'network/include/FreeRTOSIPConfig.h'
        config = config_path.read_text()
        names = ['ipconfigDHCP_REGISTER_HOSTNAME']
        if not args.static_fallback:
            names.append('ipconfigUSE_DHCP_HOOK')
        config = adapt_config(config, names)
        config_path.write_text(config)
        with (args.output / 'kernel/include/FreeRTOSConfig.h').open('a') as config_file:
            config_file.write('\n#define INCLUDE_vTaskDelayUntil 1\n#define INCLUDE_uxTaskPriorityGet 1\n'
                              '#define INCLUDE_vTaskPrioritySet 1\n#define INCLUDE_xTaskGetCurrentTaskHandle 1\n'
                              '#define INCLUDE_eTaskGetState 1\n#define configUSE_TASK_NOTIFICATIONS 1\n'
                              '#define configSTACK_DEPTH_TYPE uint32_t\n')
        for source, destination in (('network_test.c', 'network_test.c'),
                                    ('network_start_test.cpp', 'network_start_test.cpp'),
                                    ('Makefile.network', 'Makefile.network')):
            shutil.copyfile(args.output / 'test_inputs' / source, args.output / destination)

if __name__ == '__main__':
    main()
