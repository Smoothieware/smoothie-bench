"""Generate a private, read-only machine inventory. Reports are exclusive-create."""
import argparse
import json
import subprocess
from pathlib import Path
from discovery import ROOT, digest, files, installation, templates
from scenarios import cases, compare_results


def workspace_changes():
    """Include staged, unstaged, deleted and untracked inputs relative to HEAD."""
    names = set()
    for query in (['diff', '--name-only', '-z', 'HEAD', '--'],
                  ['ls-files', '-z', '--others', '--exclude-standard']):
        names.update(subprocess.check_output(['git', *query], cwd=ROOT).decode().split('\0'))
    result = {}
    for name in sorted(names - {''}):
        source = ROOT / name
        if source.is_symlink():
            result[name] = dict(link=str(source.readlink()))
        elif source.is_dir():
            result[name] = dict(submodule=subprocess.check_output(
                ['git', 'rev-parse', 'HEAD'], cwd=source, text=True).strip())
        else:
            result[name] = digest(source) if source.exists() else None
    return result


def consumers():
    roots = ['crates', 'ui/src', 'tests', 'scripts', 'tools', 'xtask']
    terms = {
        'storage': r'machine\.toml|machines/|machine_templates|definition_library|definition_bundle|MeshFile|mesh_file',
        'geometry': r'tree\.links|\.visual\b|\.collision\b|machine_rough|model_bake|thumbnail',
    }
    return {key: sorted(subprocess.check_output(['rg', '-l', pattern, *roots],
                                                 cwd=ROOT, text=True).splitlines())
            for key, pattern in terms.items()}


def inventory(root):
    source = list(templates())
    live = installation(root)
    products = {p: t['id'] for t in source for p in t['products']}
    machines = {x['id'] for x in live['machines']}
    for placement in live['placements']:
        key = placement['machine']
        if key not in machines or placement['product'] not in products:
            raise ValueError(f'unresolved workshop machine: {key}')
        placement['template'] = products[placement['product']]
        for board in placement['boards']:
            if live['boards'].get(board, {}).get('machine') != key:
                raise ValueError(f'wrong board {board} for {key}')
    return dict(templates=source, installed=live, firmware=digest(ROOT / 'firmware.lock'),
                changes=workspace_changes(), consumers=consumers(),
                generated=files(ROOT / 'shared-types/generated'),
                designer=files(ROOT / 'crates/bench_design/catalogue'),
                revision=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    selection = parser.add_mutually_exclusive_group(required=True)
    selection.add_argument('--inventory', action='store_true')
    selection.add_argument('--all', action='store_true')
    selection.add_argument('--machine')
    parser.add_argument('--mode', choices=['exact', 'fast', 'both'], default='both')
    parser.add_argument('--stage', choices=['baseline', 'compare'])
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--results', type=Path)
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--report', type=Path, required=True)
    args = parser.parse_args()
    try:
        if args.report.resolve().is_relative_to(args.root.resolve()):
            raise ValueError('report must be outside installation')
        if args.inventory and args.stage or not args.inventory and not args.stage:
            parser.error('choose --inventory or a selection with --stage')
        print(json.dumps(dict(type='progress', message='Reading machine and dependency identities')), flush=True)
        report = inventory(args.root)
        if args.stage:
            required = list(cases(report, args.machine, args.mode))
            report['required'] = required
            if args.stage == 'compare':
                if not args.baseline or not args.results:
                    parser.error('comparison requires --baseline and --results')
                baseline = json.loads(args.baseline.read_bytes())
                if baseline['required'] != required:
                    raise ValueError('baseline or selected dependencies changed')
                with args.results.open() as stream:
                    rows = [json.loads(line) for line in stream]
                report['verified'] = compare_results(required, rows)
        with args.report.open('x', encoding='utf8') as output:
            json.dump(report, output, sort_keys=True, indent=2)
        print(json.dumps(dict(type='artifact', path=str(args.report), templates=len(report['templates']),
                              installed=len(report['installed']['machines']), designer=len(report['designer']))))
        if args.stage:
            print(json.dumps(dict(type='summary', stage=args.stage, required=len(required),
                                  verified=report.get('verified', 0))))
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        print(json.dumps(dict(type='error', message=str(error))))
        return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
