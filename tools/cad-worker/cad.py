"""Offline geometry conversion. Emit one JSON result for each invocation."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

from components import expand, vendor
from worker import from_recipe, import_mesh, resolve


def execute(args):
    if args.action == 'import':
        if args.source.suffix.lower() not in ('.step', '.stp'):
            return import_mesh(args.source, args.output, args.unit, args.asset)
        if args.asset:
            raise ValueError('STEP does not accept OBJ sidecars')
        args.output.mkdir(exist_ok=True)
        return resolve({}, {}, args.output, master=args.source)
    if args.action == 'recipe':
        if args.source.stat().st_size > 16 << 20 or args.output.exists() or args.output.is_symlink():
            raise ValueError('expected a bounded source and a new destination')
        authored = args.source.read_bytes()
        recipe = tomllib.loads(authored.decode())
        with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
            stage = Path(tmp) / 'result'
            expanded = expand(recipe, args.components)
            frames = {entry['link']: {} for entry in expanded['occurrences']}
            report = from_recipe(expanded, frames, stage, args.source.parent / 'models')
            if recipe.get('components'):
                folder = stage / 'components'
                folder.mkdir()
                vendor(recipe, folder, args.components)
            (stage / 'geometry.toml').write_bytes(authored)
            stage.rename(args.output)
            return dict(report, path=str(args.output))
    raw = sys.stdin.buffer.read((16 << 20) + 1)
    if len(raw) > 16 << 20:
        raise ValueError('oversized pose input')
    data = json.loads(raw)
    if data['type'] != 'pose':
        raise ValueError('pipe package pose output into build')
    args.output.mkdir(exist_ok=True)
    return resolve(data['links'], data['frames'], args.output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='action', required=True)
    build = commands.add_parser('build', help='read package pose JSON from standard input')
    build.add_argument('output', type=Path)
    for name in ('recipe','import'):
        command = commands.add_parser(name)
        command.add_argument('source', type=Path)
        command.add_argument('output', type=Path)
        if name == 'import':
            command.add_argument('--unit', choices=['mm','cm','m','in'])
            command.add_argument('--asset', type=Path, action='append', default=[])
        else:
            command.add_argument('--components', type=Path)
    try:
        print(json.dumps(execute(parser.parse_args())))
    except (OSError, ValueError, KeyError, TypeError, subprocess.TimeoutExpired) as error:
        print(json.dumps(dict(type='error', message=str(error))))
        return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
