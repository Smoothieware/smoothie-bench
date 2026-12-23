#!/usr/bin/env python3
"""Stage a complete V2 source snapshot using the simulator's source stager.

This prepares inputs; it does not compile or implement a firmware process.
"""
import argparse
import difflib
import hashlib
import json
import re
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile


def digest_file(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(root):
    result = {}
    for name in ('src', 'Hal', 'RTOS'):
        directory = root / name
        if directory.is_symlink() or not directory.is_dir():
            raise ValueError(f'missing firmware directory: {name}')
        for path in sorted(directory.rglob('*')):
            mode = path.lstat().st_mode
            if stat.S_ISLNK(mode):
                raise ValueError(f'symlink in firmware snapshot: {path.relative_to(root)}')
            if stat.S_ISREG(mode):
                result[path.relative_to(root).as_posix()] = digest_file(path)
            elif not stat.S_ISDIR(mode):
                raise ValueError(f'non-regular firmware input: {path.relative_to(root)}')
    return result


def inventory_digest(files):
    value = hashlib.sha256()
    for name, checksum in files.items():
        value.update(name.encode() + b'\0' + bytes.fromhex(checksum))
    return value.hexdigest()


def reconcile_simulator_player(base, instrumented):
    """Replace known simulator-only player adapters with host-owned equivalents."""
    original = base.decode('utf-8')
    text = instrumented.decode('utf-8')
    replacements = (
        ('#include "Player.h"\n#include "v2_player_files.h"\n#include "v2_task.h"', '#include "Player.h"'),
        ('                    abort_command(cmd, nullos);\n                    if (!sim_v2_join_aborted_player()) { gcode.set_error("player task did not stop"); return true; }',
         '                    abort_command(cmd, nullos);'),
        ('sim_v2_player_fopen(this->filename.c_str(), "r")', 'fopen( this->filename.c_str(), "r")'),
        ('sim_v2_player_stat(filename.c_str(), &buf)', 'stat(filename.c_str(), &buf)'),
    )
    if not all(text.count(new) == 1 and original.count(old) == 1 for new, old in replacements):
        return instrumented, []
    for new, old in replacements:
        text = text.replace(new, old, 1)
    return text.encode('utf-8'), ['cooperative-player-join', 'simulator-player-file-adapter']


def merge_instrumentation(base, host, instrumented, name):
    """Combine independent line edits; refuse ambiguous or overlapping edits."""
    original = base.decode('utf-8').splitlines(keepends=True)
    def changes(updated):
        lines = updated.decode('utf-8').splitlines(keepends=True)
        return [(a, b, tuple(lines[c:d])) for op, a, b, c, d in
                difflib.SequenceMatcher(None, original, lines, autojunk=False).get_opcodes()
                if op != 'equal']

    host_changes = changes(host)
    combined = list(host_changes)
    for edit in changes(instrumented):
        if edit in host_changes:
            continue
        start, end, replacement = edit
        combined_headers = False
        for other_start, other_end, other_replacement in host_changes:
            if (start == end == other_start == other_end and replacement and other_replacement
                    and all(re.fullmatch(r'\s*#include\s+[<"][^>"\n]+[>"]\s*', line)
                            for line in replacement + other_replacement)):
                combined.remove((other_start, other_end, other_replacement))
                combined.append((start, end, other_replacement + replacement))
                combined_headers = True
                continue
            if (start == end == other_start and other_start < other_end and start > 0
                    and original[start - 1].rstrip().endswith('{') and len(replacement) == 1
                    and re.fullmatch(r'\s*SimV2HandlerMethodScope sim_handler_scope\("[A-Za-z_][A-Za-z_0-9:]*"\);\s*', replacement[0])):
                continue
            if start == end and other_start == other_end:
                overlap = start == other_start
            elif start == end:
                overlap = other_start <= start <= other_end
            elif other_start == other_end:
                overlap = start <= other_start <= end
            else:
                overlap = max(start, other_start) < min(end, other_end)
            if overlap:
                raise ValueError(f'conflicting host and simulator adaptations: {name}')
        if not combined_headers:
            combined.append(edit)
    for start, end, replacement in sorted(combined, key=lambda edit: (edit[0], edit[1]), reverse=True):
        original[start:end] = replacement
    return ''.join(original).encode('utf-8')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--firmware', type=Path, required=True)
    parser.add_argument('--source-stager', type=Path, required=True,
                        help='existing simulator or shared-library V2 source stager')
    parser.add_argument('--instrumentation-stager', type=Path,
                        help='optional simulator patcher applied before host overlays')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    firmware = args.firmware.resolve()
    stager = args.source_stager.resolve(strict=True)
    output = args.output.resolve()
    if output == firmware or firmware in output.parents:
        raise ValueError('output must be outside the firmware source tree')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    if not output.parent.is_dir():
        raise FileNotFoundError(f'output parent does not exist: {output.parent}')
    stager_digest = digest_file(stager)
    instrumentation = args.instrumentation_stager.resolve(strict=True) if args.instrumentation_stager else None
    instrumentation_digest = digest_file(instrumentation) if instrumentation else None
    firmware_root = firmware / 'Firmware' if (firmware / 'Firmware').is_dir() else firmware
    before = inventory(firmware_root)
    with tempfile.TemporaryDirectory(prefix='.v2-firmware-stage-', dir=output.parent) as temp:
        root = Path(temp)
        source = root / 'source'
        overlay = root / 'overlay'
        subprocess.run([sys.executable, str(stager), str(firmware), str(source)], check=True)
        if digest_file(stager) != stager_digest:
            raise ValueError('source stager changed during staging')
        inputs = inventory(source)
        if inputs != before or inventory(firmware_root) != before:
            raise ValueError('firmware source changed or the staged snapshot is incomplete')
        subprocess.run([sys.executable, str(Path(__file__).with_name('stage_v2_host.py')),
                        '--firmware', str(source), '--output', str(overlay)], check=True)
        adaptations = json.loads((overlay / 'manifest.json').read_text())
        base_outputs = {name: (source / name).read_bytes() for name in adaptations['outputs']}
        instrumented = inputs
        if instrumentation:
            subprocess.run([sys.executable, str(instrumentation), str(source / 'src')], check=True)
            if digest_file(instrumentation) != instrumentation_digest:
                raise ValueError('instrumentation stager changed during staging')
            instrumented = inventory(source)
            if instrumented.keys() != inputs.keys() or any(
                    instrumented[name] != inputs[name] for name in inputs if not name.startswith('src/')):
                raise ValueError('instrumentation changed firmware file inventory or non-source inputs')
        merged = []
        superseded = {}
        for name in adaptations['outputs']:
            if instrumented[name] != inputs[name]:
                patched = (source / name).read_bytes()
                if name == 'src/modules/utils/player/Player.cpp':
                    patched, replaced = reconcile_simulator_player(base_outputs[name], patched)
                    if replaced:
                        superseded[name] = replaced
                combined = merge_instrumentation(base_outputs[name], (overlay / name).read_bytes(),
                                                 patched, name)
                (source / name).write_bytes(combined)
                merged.append(name)
            else:
                shutil.copyfile(overlay / name, source / name)
        outputs = inventory(source)
        manifest = {'source_digest': inventory_digest(inputs), 'source_files': inputs,
                    'staged_digest': inventory_digest(outputs), 'staged_files': outputs,
                    'source_stager': stager_digest, 'instrumentation_stager': instrumentation_digest,
                    'instrumented_digest': inventory_digest(instrumented),
                    'instrumentation_overlaid_files': [],
                    'instrumentation_merged_files': sorted(merged),
                    'superseded_simulator_adaptations': superseded,
                    'host_adaptations': adaptations,
                    'assembler': digest_file(Path(__file__))}
        # Publish the manifest last: an interrupted copy cannot appear complete.
        output.mkdir()
        for name in ('src', 'Hal', 'RTOS'):
            # The bundled stager made independent copies. External stagers may use hard links.
            if stager == Path(__file__).resolve().with_name('stage_v2.py'):
                (source / name).rename(output / name)
            else:
                shutil.copytree(source / name, output / name)
        (output / 'host-stage-manifest.json').write_text(
            json.dumps(manifest, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
