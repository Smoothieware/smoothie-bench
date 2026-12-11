#!/usr/bin/env python3
"""Assemble the existing V2 host adaptations into a fingerprinted overlay.

The overlay is not a complete firmware tree or a build. Each adaptation runs
against a single copied input snapshot; no firmware checkout is modified.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


STAGES = (
    ('leds', 'stage_v2_leds.py', 'Hal/src', ('Hal/src/leds.cpp',)),
    ('ftp', 'stage_v2_ftp.py', 'Hal/network/services', ('Hal/network/services/FreeRTOS_FTP_server.c',)),
    ('network_storage', 'stage_v2_network_storage.py', 'Hal/network/services', ('Hal/network/services/ff_stdio.h',)),
    ('player', 'stage_v2_player.py', 'src/modules/utils/player', ('src/modules/utils/player/Player.cpp', 'src/modules/utils/player/Player.h')),
    ('zprobe_files', 'stage_v2_file_consumers.py', 'src/modules/tools/zprobe',
     ('src/modules/tools/zprobe/CartGridStrategy.cpp', 'src/modules/tools/zprobe/DeltaGridStrategy.cpp')),
    ('wget_files', 'stage_v2_file_consumers.py', 'src/modules/utils/network/wget', ('src/modules/utils/network/wget/wget.cpp',)),
    ('library_files', 'stage_v2_file_consumers.py', 'src/libs', ('src/libs/ymodem.cpp', 'src/libs/ecce.cpp')),
    ('fatfs', 'stage_v2_fatfs.py', 'Hal/sdmmc/fatfs', ('Hal/sdmmc/fatfs/integer.h',)),
    ('registry', 'stage_v2_registry.py', 'src', ('src/Module.h', 'src/main.cpp')),
    ('shell', 'stage_v2_command_safety.py', 'src', ('src/CommandShell.cpp',)),
    ('console', 'stage_v2_console.py', 'src', ('src/Consoles.cpp',)),
    ('stream_accounting', 'stage_v2_stream_accounting.py', 'src/libs',
     ('src/libs/OutputStream.h', 'src/libs/OutputStream.cpp', 'src/libs/MessageQueue.cpp')),
    ('memory_pool', 'stage_v2_memory_pool.py', 'src/libs',
     ('src/libs/MemoryPool.cpp', 'src/libs/MemoryPool.h')),
    ('slowticker', 'stage_v2_slowticker.py', 'src/libs', ('src/libs/SlowTicker.cpp',)),
    ('temperature', 'stage_v2_temperature.py', 'src/modules/tools/temperaturecontrol',
     ('src/modules/tools/temperaturecontrol/TemperatureControl.cpp',)),
    ('shell_lifetime', 'stage_v2_shell_lifetime.py', 'src/modules/utils/network',
     ('src/modules/utils/network/Shell.cpp',)),
    ('network', 'stage_v2_network.py', 'src/modules/utils/network',
     ('src/modules/utils/network/Network.cpp',)),
    ('http', 'stage_v2_http.py', 'Hal/network/services',
     ('Hal/network/services/FreeRTOS_HTTP_server.c',)),
    ('websocket', 'stage_v2_websocket.py', 'Hal/network/src',
     ('Hal/network/src/web_socket.cpp',)),
    ('netstat', 'stage_v2_netstat.py', 'Hal/network/src', ('Hal/network/src/netstat.cpp',)),
)

HOST_INPUTS = (
    'host/v2_module_registry.cpp',
    'host/v2_module_registry.h',
    'host/v2_host_startup.cpp',
    'host/v2_host_startup.h',
    'host/network/mac_address.h',
    'host/storage/sd_open.cpp',
    'host/storage/sd_open.h',
    'host/storage/v2_sd_stdio.cpp',
    'host/storage/v2_sd_stdio.h',
    'host/storage/v2_sd_stream.cpp',
    'host/storage/v2_sd_stream.h',
    'host/storage/sd_sandbox.cpp',
    'host/storage/sd_sandbox.h',
    'host/storage/v2_fatfs_directory.cpp',
    'host/storage/v2_fatfs_enumeration.cpp',
    'host/storage/v2_fatfs_file.cpp',
    'host/storage/v2_fatfs_internal.h',
    'host/storage/v2_fatfs_paths.cpp',
    'host/storage/v2_fatfs_paths.h',
    'host/storage/v2_sd_volume.cpp',
    'host/storage/v2_sd_volume.h',
    'host/v2_host_identity.cpp',
    'host/v2_host_sd_setup.cpp',
    'host/v2_host_printf.cpp',
    'host/v2_host_board_state.cpp',
    'host/v2_host_timer_driver.cpp',
    'host/v2_host_timer_driver.h',
    'host/thermal_model.cpp',
    'host/thermal_model.h',
    'host/v2_thermal_runtime.cpp',
    'host/v2_thermal_runtime.h',
    'host/v2_thermal_config.cpp',
    'host/v2_thermal_config.h',
    'host/v2_thermal_startup.cpp',
    'host/v2_thermal_startup.h',
    'host/v2_adc3_unsupported.cpp',
    'host/v2_uart_unsupported.cpp',
    'host/v2_memory_pool_bootstrap.cpp',
    'host/v2_rtc.cpp',
    'host/v2_rtos_heap.cpp',
    'host/network/tap_frame_io.cpp',
    'host/network/tap_frame_io.h',
    'host/network/tap_link.h',
    'host/network/v2_freertos_network.cpp',
    'host/network/v2_freertos_network.h',
    'host/network/v2_network_address.cpp',
    'host/network/v2_network_entropy.cpp',
    'host/network/v2_network_identity.cpp',
    'host/network/v2_network_identity.h',
    'host/network/network_status.h',
    'host/network/network_status_codec.cpp',
    'host/network/network_status_codec.h',
    'host/network/network_status_snapshot.cpp',
    'host/network/network_status_snapshot.h',
    'host/network/network_status_transport.cpp',
    'host/network/network_status_transport.h',
    'host/v2_network_report.cpp',
    'host/v2_network_report.h',
    'host/bench_wire.h',
    'host/v2_bench_stream.cpp',
    'host/v2_bench_stream.h',
)
REGISTRY_INPUTS = dict(zip(
    ('registry_adapter', 'registry_header', 'startup_adapter', 'startup_header', 'mac_parser', 'sd_open_adapter', 'sd_open_header'),
    HOST_INPUTS,
))


def input_path(project, name):
    return project / name


def key(project, path):
    base = project
    return path.relative_to(base).as_posix()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--firmware', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    firmware, output = args.firmware.resolve(), args.output.resolve()
    if output == firmware or firmware in output.parents:
        raise ValueError('output must be outside the firmware source tree')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    if not output.parent.is_dir():
        raise FileNotFoundError(f'output parent does not exist: {output.parent}')

    tools = Path(__file__).resolve().parent
    project = tools.parent
    tool_paths = [Path(__file__).resolve(), *(tools / stage[1] for stage in STAGES),
                  *(input_path(project, name) for name in HOST_INPUTS)]
    tool_inputs = {key(project, path): digest(path.read_bytes()) for path in tool_paths}
    inputs, outputs, stage_manifests = {}, {}, {}
    with tempfile.TemporaryDirectory(prefix='.v2-host-stage-', dir=output.parent) as temp:
        root = Path(temp)
        snapshot = root / 'snapshot'
        for _, _, _, files in STAGES:
            for name in files:
                raw = (firmware / name).read_bytes()
                target = snapshot / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(raw)
                inputs[name] = digest(raw)
        for stage, tool, source, files in STAGES:
            staged = root / stage
            subprocess.run([sys.executable, str(tools / tool), '--source', str(snapshot / source),
                            '--output', str(staged)], check=True)
            stage_manifests[stage] = json.loads((staged / 'inputs.json').read_text())
            if stage_manifests[stage].get('stager') != tool_inputs[(tools / tool).relative_to(project).as_posix()]:
                raise ValueError(f'stager changed during assembly: {tool}')
            if stage == 'registry' and any(stage_manifests[stage].get(key) != tool_inputs[path]
                                           for key, path in REGISTRY_INPUTS.items()):
                raise ValueError('host adapter changed during registry staging')
            for name in files:
                raw = (staged / Path(name).name).read_bytes()
                target = root / 'overlay' / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(raw)
                outputs[name] = digest(raw)
        if any(digest(path.read_bytes()) != tool_inputs[key(project, path)] for path in tool_paths):
            raise ValueError('host staging tool or adapter changed during assembly')
        manifest = {'inputs': inputs, 'outputs': outputs, 'stages': stage_manifests,
                    'tool_inputs': tool_inputs, 'assembler': tool_inputs[Path(__file__).resolve().relative_to(project).as_posix()]}
        # mkdir is exclusive: never overwrite a concurrently created output.
        output.mkdir()
        for name in outputs:
            target = output / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(root / 'overlay' / name, target)
        # The manifest is written last, so incomplete outputs cannot look valid.
        (output / 'manifest.json').write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
