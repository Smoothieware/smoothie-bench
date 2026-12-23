"""Offline Linux machine directory conversion. Never move the fleet or workshop."""
import argparse
import ctypes
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib


DOCUMENTS = ('machine.toml', 'geometry.toml', 'collision.toml', 'manifest.toml')


def checksum(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f'expected regular file: {path}')
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def inventory(folder):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError(f'expected directory: {folder}')
    records = {}
    for item in sorted(folder.rglob('*')):
        if item.is_symlink():
            raise ValueError(f'unexpected link: {item}')
        records[str(item.relative_to(folder))] = None if item.is_dir() else checksum(item)
    return records


def plan(root):
    folder = root / 'machines'
    inputs = inventory(folder)
    boards = {}
    for entry in sorted((root / 'fleet').glob('*/board.toml')):
        if entry.parent.is_symlink() or entry.is_symlink():
            raise ValueError(f'unexpected board link: {entry}')
        spec = tomllib.loads(entry.read_text())
        if spec['board_id'] != entry.parent.name:
            raise ValueError(f'board identity mismatch: {entry}')
        boards.setdefault(spec['machine_id'], []).append(spec['board_id'])
    machines = []
    for path in sorted(folder.glob('*.toml')):
        key = path.stem
        if not re.fullmatch('[a-z][a-z0-9_]{0,47}', key) or (folder / key).exists():
            raise ValueError(f'invalid or duplicate identity: {key}')
        doc = tomllib.loads(path.read_text())
        if doc['machine_id'] != key:
            raise ValueError(f'wrong identity: {path}')
        meta = path.with_suffix('.meta.json')
        if meta.exists():
            record = json.loads(meta.read_text())
            if (not isinstance(record, dict) or type(record.get('revision')) is not int
                    or not 0 <= record['revision'] < 2**64 - 1
                    or not re.fullmatch('[a-f0-9]{64}', str(record.get('hash')))):
                raise ValueError(f'invalid revision: {meta}')
        for link in doc['tree']['links']:
            for entry in link.get('visual', []) + link.get('collision', []):
                ref = entry.get('shape', {}).get('mesh_file')
                if ref:
                    mesh = root / 'meshes' / ref['path']
                    if not mesh.resolve().is_relative_to((root / 'meshes').resolve()):
                        raise ValueError(f'invalid mesh path: {mesh}')
                    checksum(mesh)
        machines.append(dict(id=key, source=str(path), destination=str(folder / key),
                             digest=inputs[path.name], boards=boards.pop(key, [])))
    for key in boards:
        if not re.fullmatch('[a-z][a-z0-9_]{0,47}', key) or not (folder / key / 'manifest.toml').is_file():
            raise ValueError(f'unresolved board binding: {key}')
    estimate = sum((folder / p).stat().st_size for p, h in inputs.items() if h) * 3 + 65536 * len(machines)
    return dict(type='result', machines=machines, inputs=inputs, estimated_bytes=estimate,
                available_bytes=shutil.disk_usage(folder).free)


def sync(path):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def exchange(a, b):
    # Both names remain present even if power is lost during the index switch.
    rename = ctypes.CDLL(None, use_errno=True).renameat2
    if rename(-100, os.fsencode(a), -100, os.fsencode(b), 2):
        number = ctypes.get_errno()
        raise OSError(number, os.strerror(number))
    sync(a.parent)
    sync(b.parent)


def save(path, state, phase, checkpoint):
    state['phase'] = phase
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
        stream.write(json.dumps(state, sort_keys=True).encode())
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(stream.name, path)
    sync(path.parent)
    checkpoint(phase)


def revision(folder):
    result = hashlib.sha256()
    for name in DOCUMENTS:
        content = (folder / name).read_bytes()
        result.update(len(content).to_bytes(8, 'little'))
        result.update(content)
    return result.hexdigest()


def stage(root, cli, state):
    original = root / 'machines'
    dest = root / state['stage']
    # Preserve interrupted stages for inspection. Never merge partial files.
    if dest.exists():
        previous = Path(tempfile.mkdtemp(dir=root, prefix='.incomplete-'))
        dest.rename(previous / 'stage')
    dest.mkdir(mode=0o700)
    for name, value in state['inputs'].items():
        target = dest / name
        if value is None:
            target.mkdir()
        elif name not in {m['id'] + '.toml' for m in state['machines']}:
            shutil.copy2(original / name, target)
    for machine in state['machines']:
        key = machine['id']
        source = original / (key + '.toml')
        package = dest / key
        subprocess.run([cli, 'package', 'split', source, package], stdout=subprocess.DEVNULL, check=True)
        meta = dest / (key + '.meta.json')
        info = json.loads(meta.read_text()) if meta.exists() else dict(revision=0, hash='')
        if info['hash'] != machine['digest']:
            info['revision'] += 1
        info['hash'] = revision(package)
        meta.write_text(json.dumps(info, sort_keys=True))
    for child in sorted(dest.rglob('*'), reverse=True):
        sync(child)
    sync(dest)
    sync(root)
    state['outputs'] = inventory(dest)


def validate(cli, original, converted, state):
    if inventory(original) != state['inputs'] or inventory(converted) != state['outputs']:
        raise ValueError('machine files changed during migration')
    for machine in state['machines']:
        key = machine['id']
        def pose(path):
            return subprocess.check_output([cli, 'package', 'pose', path])
        if pose(original / (key + '.toml')) != pose(converted / key):
            raise ValueError(f'pose changed for {key}')


def transition(root, cli, action, checkpoint):
    journal = root / '.machine-migration.json'
    live = root / 'machines'
    if journal.is_symlink():
        raise ValueError('invalid migration journal')
    state = json.loads(journal.read_text()) if journal.exists() else None
    if state is None or (action == 'apply' and state['phase'] == 'rolled_back'):
        if action != 'apply':
            raise ValueError('no migration to roll back')
        state = plan(root)
        if not state['machines']:
            return dict(type='result', phase='unchanged', machines=[])
        if state['estimated_bytes'] > state['available_bytes']:
            raise OSError('insufficient free space')
        state.update(stage='.machine-revision-' + os.urandom(16).hex(), cli=checksum(cli))
        save(journal, state, 'planned', checkpoint)
    if not re.fullmatch(r'\.machine-revision-[a-f0-9]{32}', state['stage']):
        raise ValueError('invalid revision directory')
    for machine in state['machines']:
        if not re.fullmatch('[a-z][a-z0-9_]{0,47}', machine['id']):
            raise ValueError('invalid journal identity')
    other = root / state['stage']
    if state['phase'] in ('planned', 'staged'):
        if plan(root)['inputs'] != state['inputs']:
            raise ValueError('input changed before publication')
        if action == 'rollback':
            save(journal, state, 'rolled_back', checkpoint)
            return state
        if checksum(cli) != state['cli']:
            raise ValueError('converter changed')
        if state['phase'] == 'planned':
            stage(root, cli, state)
            save(journal, state, 'staged', checkpoint)
        validate(cli, live, other, state)
        save(journal, state, 'validated', checkpoint)
    if state['phase'] == 'rolled_back':
        return state
    current, saved = inventory(live), inventory(other)
    original = current == state['inputs'] and saved == state['outputs']
    converted = current == state['outputs'] and saved == state['inputs']
    if not (original or converted):
        raise ValueError('machine files changed, preserve both revisions and review edits')
    if action == 'rollback' or state['phase'] == 'reverting':
        save(journal, state, 'reverting', checkpoint)
        if converted:
            exchange(live, other)
        if inventory(live) != state['inputs']:
            raise ValueError('rollback mismatch')
        save(journal, state, 'rolled_back', checkpoint)
    elif state['phase'] != 'verified':
        if original:
            exchange(live, other)
        save(journal, state, 'published', checkpoint)
        validate(cli, other, live, state)
        save(journal, state, 'verified', checkpoint)
    return state


def execute(root, cli, action, checkpoint=lambda phase: None):
    if root.is_symlink() or (root / 'fleet').is_symlink():
        raise ValueError('expected local installation directories')
    if action == 'preview':
        return plan(root)
    if action not in ('apply', 'rollback'):
        raise ValueError('unknown migration action')
    # The server holds this exact lock through shutdown. Never force it.
    with os.fdopen(os.open(root / 'fleet/.lock', os.O_RDWR | os.O_NOFOLLOW | os.O_CREAT, 0o600), 'r+') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return transition(root, cli, action, checkpoint)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['preview', 'apply', 'rollback'])
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--cli', type=Path, required=True)
    args = parser.parse_args()
    try:
        print(json.dumps(execute(args.root.absolute(), args.cli.absolute(), args.action)))
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        print(json.dumps(dict(type='error', message=str(error))))
        raise SystemExit(1)
