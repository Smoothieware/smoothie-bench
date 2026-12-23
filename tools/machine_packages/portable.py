"""Offline ZIP transport to a new installation. Run with the matching release CLI."""
import argparse
import ctypes
import fcntl
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile
import tomllib
import zipfile

from migrate import checksum, DOCUMENTS, inventory, sync
from mesh_assets import mesh_assets

MAX_BYTES = 64 * 1024**3 + 64 * 1024**2
CONFIG = ('config.ini', 'simulation.ini')


def member(name, seen):
    parts = name.split('/')
    if (len(parts) > 24 or len(name.encode()) > 1024 or name.casefold() in seen
            or any(not p or p.startswith('.') or p.endswith((' ', '.')) or len(p.encode()) > 255
                   or any(ord(c) < 32 or c in ':\\' for c in p) for p in parts)):
        raise ValueError(f'unsafe or duplicate entry: {name!r}')
    seen.add(name.casefold())


def identity(value):
    if not re.fullmatch('[a-z][a-z0-9_]{0,47}', value):
        raise ValueError('invalid machine identity')
    return value


def board_text(spec, key, machine, image):
    if (not re.fullmatch('board(0|[1-9][0-9]{0,2})', key) or int(key[5:]) > 255
            or spec['machine_id'] != machine or spec['board_id'] != key):
        raise ValueError('unexpected board binding')
    lines = [f'board_id = "{key}"', f'machine_id = "{machine}"',
             'name = ' + json.dumps(spec['name'], ensure_ascii=False), 'autostart = false', '', '[sd]']
    if image:
        size = spec['sd']['size_mib']
        if type(size) is not int or not 33 <= size <= 65536:
            raise ValueError('invalid image size')
        lines.extend(['kind = "image"', f'size_mib = {size}'])
    else:
        lines.append('kind = "folder"')
    lines.extend(['', '[ports]', 'bind = "127.0.0.1"'])
    base = 9014 + int(key[5:]) * 2
    for i, name in enumerate(('http', 'ws')):
        lines.extend(['', '[[ports.redirects]]', f'name = "{name}"', f'host_port = {base+i}', 'guest_port = 80'])
    return '\n'.join(lines) + '\n'


def unpack_image(cli, image, dest):
    subprocess.run([cli, 'sd', 'extract', '--image', image, '--to', dest],
                   check=True, stdout=subprocess.DEVNULL)


def snapshot(root, cli, machine, mode, temp):
    source = root / 'machines' / machine
    legacy = source.with_suffix('.toml')
    if source.is_symlink() or legacy.is_symlink() or source.is_dir() == legacy.is_file():
        raise ValueError('missing or ambiguous definition')
    if legacy.exists():
        source = temp / 'package'
        subprocess.run([cli, 'package', 'split', legacy, source], check=True, stdout=subprocess.DEVNULL)
    info = json.loads(subprocess.check_output([cli, 'package', 'check', source]))
    if info['machine_id'] != machine:
        raise ValueError('definition identity mismatch')
    unknown = {p.name for p in source.iterdir()} - set(DOCUMENTS) - {'cache'}
    if unknown:
        raise ValueError(f'additional assets need provenance and redistribution review: {sorted(unknown)}')
    files = {name: source / name for name in DOCUMENTS}
    for name, path in mesh_assets(source, root, machine).items():
        staged = temp / name
        staged.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, staged)
        files[name] = staged
    mesh_assets(source, temp, machine)
    if mode == 'design':
        return files
    for path in sorted((root / 'fleet').glob('*/board.toml')):
        board = path.parent
        if board.is_symlink() or path.is_symlink():
            raise ValueError('invalid board path')
        spec = tomllib.loads(path.read_text())
        if spec['machine_id'] != machine:
            continue
        key = board.name
        prefix = f'boards/{key}/'
        image = spec['sd']['kind'] == 'image'
        if spec['sd']['kind'] not in ('folder', 'image'):
            raise ValueError('unsupported SD backing')
        text = board_text(spec, key, machine, image and mode == 'full')
        local = temp / (key + '.toml')
        local.write_text(text)
        files[prefix + 'board.toml'] = local
        card = board / 'sd'
        if image:
            state = board / 'sd.image-state'
            raw = board / 'sd.img'
            if state.is_symlink() or state.read_text().strip() != 'synced':
                raise ValueError(f'{key}: synchronize the image before export')
            if raw.is_symlink() or raw.stat().st_size != spec['sd']['size_mib'] * 1024**2:
                raise ValueError('wrong image size')
            if mode == 'full':
                files[prefix + 'sd.img'] = raw
                files[prefix + 'sd.image-state'] = state
                continue
            card = temp / key
            unpack_image(cli, raw, card)
        if card.is_symlink() or not card.is_dir():
            raise ValueError('missing card folder')
        names = inventory(card) if mode == 'full' else CONFIG
        for relative in names:
            item = card / relative
            if item.is_file():
                files[prefix + 'sd/' + relative] = item
            elif mode == 'full' and item.is_dir():
                files[prefix + 'sd/' + relative] = item
    return files


def export(root, cli, machine, mode, output=None):
    identity(machine)
    if mode not in ('design', 'config', 'full') or root.is_symlink() or (root / 'fleet').is_symlink():
        raise ValueError('invalid source or mode')
    if output is not None and output.resolve().is_relative_to(root.resolve()):
        raise ValueError('choose a destination outside the fleet')
    with os.fdopen(os.open(root / 'fleet/.lock', os.O_RDONLY | os.O_NOFOLLOW), 'rb') as lock:
        fcntl.flock(lock, fcntl.LOCK_SH | fcntl.LOCK_NB)
        with tempfile.TemporaryDirectory(dir=output.parent if output else None) as folder:
            temp = Path(folder)
            files = snapshot(root, cli, machine, mode, temp)
            total = sum(p.stat().st_size for p in files.values() if p.is_file())
            if total > MAX_BYTES or len(files) > 65536:
                raise ValueError('export exceeds archive budget')
            report = dict(type='result', machine=machine, mode=mode, files=sorted(files), bytes=total)
            if output is None:
                return report
            if output.exists() or output.is_symlink():
                raise FileExistsError(output)
            manifest = files.pop('manifest.toml').read_text()
            seen = set()
            archive = temp / 'machine.zip'
            with zipfile.ZipFile(archive, 'x', compression=zipfile.ZIP_STORED) as target:
                for name, path in sorted(files.items()):
                    member(name, seen)
                    if path.is_dir():
                        target.mkdir(name + '/')
                        continue
                    before = checksum(path)
                    target.write(path, name)
                    if before != checksum(path):
                        raise ValueError(f'changed during export: {name}')
                    if name not in DOCUMENTS:
                        manifest += (f'\n[dependencies.{json.dumps(name, ensure_ascii=False)}]\n'
                                     f'size = {path.stat().st_size}\nsha256 = "{before}"\n')
                target.writestr('manifest.toml', manifest)
            sync(archive)
            output.hardlink_to(archive)
            sync(output.parent)
            return dict(report, path=str(output))


def extract(archive, stage):
    seen = set()
    left = MAX_BYTES
    with zipfile.ZipFile(archive) as source:
        if len(source.infolist()) > 65536:
            raise ValueError('too many files')
        for entry in source.infolist():
            name = entry.orig_filename.removesuffix('/') if entry.is_dir() else entry.orig_filename
            member(name, seen)
            if name not in DOCUMENTS and not re.fullmatch(
                    r'boards/board[0-9]+/(board\.toml|sd\.img|sd\.image-state|sd/.+)'
                    r'|meshes/[a-z][a-z0-9_]{0,47}/[0-9a-f]{32}\.(glb|rights\.toml)', name):
                raise ValueError(f'unsupported asset {name}')
            if entry.is_dir():
                if (not re.fullmatch(r'boards/board[0-9]+/sd/.+', name) or entry.file_size
                        or stat.S_IFMT(entry.external_attr >> 16) not in (0, stat.S_IFDIR)):
                    raise ValueError('invalid card directory')
                (stage / name).mkdir(parents=True, exist_ok=True)
                continue
            if (stat.S_IFMT(entry.external_attr >> 16) not in (0, stat.S_IFREG)
                    or entry.file_size > 1500 * entry.compress_size or entry.file_size > left
                    or (not name.endswith('/sd.img') and entry.file_size > 64 << 20)):
                raise ValueError('unsupported member or expansion budget exceeded')
            target = stage / name
            target.parent.mkdir(parents=True, exist_ok=True)
            with source.open(entry) as reader, target.open('xb') as writer:
                while block := reader.read(1024**2):
                    left -= len(block)
                    if left < 0:
                        raise ValueError('excessive expansion')
                    writer.write(block)
            if target.stat().st_size != entry.file_size:
                raise ValueError('incorrect expanded size')
    manifest = tomllib.loads((stage / 'manifest.toml').read_text())
    dependencies = manifest.get('dependencies', {})
    actual = {k: v for k, v in inventory(stage).items() if v is not None and k not in DOCUMENTS}
    if set(dependencies) != set(actual):
        raise ValueError('unresolved dependencies')
    for name, digest in actual.items():
        path = stage / name
        if dependencies[name] != dict(size=path.stat().st_size, sha256=digest):
            raise ValueError(f'damaged dependency: {name}')
    return manifest


def restore(archive, cli, destination):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(destination)
    with tempfile.TemporaryDirectory(dir=destination.parent) as folder:
        work = Path(folder)
        stage = work / 'source'
        stage.mkdir()
        manifest = extract(archive, stage)
        machine = identity(manifest['machine_id'])
        result = work / 'installation'
        package = result / 'machines' / machine
        package.mkdir(parents=True)
        for name in DOCUMENTS:
            if name != 'manifest.toml':
                (stage / name).rename(package / name)
        if set(manifest) - {'files', 'package_version', 'machine_id', 'dependencies'}:
            raise ValueError('unknown manifest fields')
        if manifest['package_version'] != 1 or set(manifest['files']) != set(DOCUMENTS[:-1]):
            raise ValueError('unsupported manifest')
        lines = ['package_version = 1', f'machine_id = "{machine}"', '', '[files]']
        for name in sorted(DOCUMENTS[:-1]):
            digest = checksum(package / name)
            if digest != manifest['files'][name]:
                raise ValueError(f'damaged {name}')
            lines.append(f'"{name}" = "{digest}"')
        (package / 'manifest.toml').write_text('\n'.join(lines) + '\n')
        subprocess.run([cli, 'package', 'check', package], stdout=subprocess.DEVNULL, check=True)
        assets = mesh_assets(package, stage, machine)
        if set(assets) != {name for name in manifest.get('dependencies', {}) if name.startswith('meshes/')}:
            raise ValueError('unexpected mesh dependencies')
        if assets:
            (stage / 'meshes').rename(result / 'meshes')
        fleet = result / 'fleet'
        fleet.mkdir()
        (fleet / '.lock').touch(mode=0o600)
        for board in (stage / 'boards').glob('*'):
            spec = tomllib.loads((board / 'board.toml').read_text())
            image = spec['sd']['kind'] == 'image'
            if spec['sd']['kind'] not in ('folder', 'image'):
                raise ValueError('unknown card type')
            text = board_text(spec, board.name, machine, image)
            (board / 'board.toml').write_text(text)
            if image:
                raw = board / 'sd.img'
                if ((board / 'sd.image-state').read_text().strip() != 'synced'
                        or raw.stat().st_size != spec['sd']['size_mib'] * 1024**2):
                    raise ValueError('inconsistent image')
                unpack_image(cli, raw, board / 'sd')
            else:
                if (board / 'sd.img').exists() or (board / 'sd.image-state').exists():
                    raise ValueError('unexpected image')
                (board / 'sd').mkdir(exist_ok=True)
            board.rename(fleet / board.name)
        for child in sorted(result.rglob('*'), reverse=True):
            sync(child)
        sync(result)
        rename = ctypes.CDLL(None, use_errno=True).renameat2
        if rename(-100, os.fsencode(result), -100, os.fsencode(destination), 1):
            number = ctypes.get_errno()
            raise OSError(number, os.strerror(number))
        sync(destination.parent)
        return dict(type='result', machine=machine, path=str(destination))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', type=Path, required=True)
    commands = parser.add_subparsers(dest='action', required=True)
    for action in ('preview', 'export'):
        cmd = commands.add_parser(action)
        cmd.add_argument('root', type=Path)
        cmd.add_argument('machine')
        cmd.add_argument('--mode', choices=['design', 'config', 'full'], default='config')
        if action == 'export':
            cmd.add_argument('output', type=Path)
    cmd = commands.add_parser('restore')
    cmd.add_argument('archive', type=Path)
    cmd.add_argument('destination', type=Path)
    args = parser.parse_args()
    try:
        if args.action == 'restore':
            result = restore(args.archive, args.cli, args.destination)
        else:
            result = export(args.root, args.cli, args.machine, args.mode, getattr(args, 'output', None))
        print(json.dumps(result))
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        print(json.dumps(dict(type='error', message=str(error))))
        raise SystemExit(1)
