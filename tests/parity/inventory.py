"""Index source registrations and template inputs. Static evidence never implies runtime support."""
import hashlib
import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def templates():
    config = ROOT / 'crates/bench_config'
    registry = (config / 'src/machine_templates.rs').read_text()
    names = re.findall(r'template_id: "([^"]+)"', registry)
    folders = {p.name for p in (config / 'templates').iterdir() if p.is_dir()}
    if set(names) != folders or len(set(names)) != len(names):
        raise ValueError('Template directory and registry mismatch')
    for name in names:
        folder = config / 'templates' / name
        model = tomllib.loads((folder / 'machine.toml').read_text())
        yield dict(id=name, kinematics=model['kinematics']['type'], tools=model.get('tools', []),
                   inputs=model.get('inputs', []), peripherals=model.get('peripherals', []),
                   sections=re.findall(r'^\[(.+?)\]', (folder / 'config.ini').read_text(), re.M),
                   files={p.name: digest(p) for p in sorted(folder.iterdir()) if p.is_file()})


def registrations():
    pattern = re.compile(r'->add_handler\(\s*(?:Dispatcher::([GM])CODE_HANDLER,\s*)?([^,]+),')
    for relative in (ROOT / 'firmware/closure.txt').read_text().splitlines():
        if not relative.endswith('.cpp'):
            continue
        path = ROOT / relative
        for line_no, line in enumerate(path.read_text(errors='replace').splitlines(), 1):
            code = line.partition('//')[0]
            if '->add_handler(' not in code:
                continue
            match = pattern.search(code)
            key = 'unresolved'
            if match:
                prefix, arg = match.groups()
                key = (prefix or '') + arg.strip().strip('"')
            yield dict(command=key, source=relative, line=line_no, text=code.strip())


def fast_sites():
    """Keep dynamic handlers visible even where no literal code can be inferred."""
    root = ROOT / 'crates/bench_fastboard/src'
    for path in sorted(root.rglob('*.rs')):
        if 'tests' in path.parts or path.name == 'tests.rs':
            continue
        for i, line in enumerate(path.read_text().splitlines(), 1):
            code = line.partition('//')[0].strip()
            if not code:
                continue
            if not (re.search(r'CommandLetter::|gc\.code\b|gc\.is_[mg]\b', code)
                    or (path.name == 'shell.rs' and '"' in code and 'print' not in code)):
                continue
            keys = []
            for letter, numbers in re.findall(r'CommandLetter::([GM]),\s*([\d |]+)', code):
                keys.extend(letter + n for n in re.findall(r'\d+', numbers))
            if path.name == 'shell.rs':
                keys.extend(re.findall(r'"([\w$#-]+)"', code))
            yield dict(source=str(path.relative_to(ROOT)), line=i, text=code, literals=keys)


def actions(relative, name):
    path = ROOT / relative
    before, after = path.read_text().split('pub enum ' + name + ' {', 1)
    body = after.split('\n}', 1)[0]
    start = before.count('\n') + 1
    for i, line in enumerate(body.splitlines(), start):
        if match := re.match(r'^    ([A-Z]\w*)\b', line):
            yield dict(action=match[1], source=str(path.relative_to(ROOT)), line=i)


if __name__ == '__main__':
    library = ROOT / 'crates/bench_config/assets/tools.toml'
    print(json.dumps(dict(type='result', templates=list(templates()), registrations=list(registrations()),
                          tools=tomllib.loads(library.read_text())['tool'],
                          workshop=list(actions('crates/bench_workshop/src/command.rs', 'Command')),
                          session=list(actions('crates/bench_types/src/snapshot/part.rs', 'ControlCommand')),
                          resolution=list(actions('crates/bench_types/src/resolution/api.rs', 'ResolutionCommand')),
                          fast=list(fast_sites()),
                          firmware_lock=digest(ROOT / 'firmware.lock')), indent=2))
