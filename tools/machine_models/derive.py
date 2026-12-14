#!/usr/bin/env python3
"""Creates the template folder of a named (real-product) machine from the generic template it is based on.

Each `models/<template_id>.py` of a named machine defines `SPEC` (see `Spec`): the generic base, the new id, name and
description, and edits to the base's `machine.toml` (axes, actuators, power-on positions, any single value). This tool
applies the edits to the base text and writes `crates/bench_config/templates/<template_id>/machine.toml`; `generate.py`
then writes the model into its `[tree]`, and the Rust generator's `config.ini` and `simulation.ini` are copied from the
template test's output (see `docs/design-machine-models.md`).
Usage: derive.py [--check] TEMPLATE_ID ...     JSON Lines on stdout. Existing files are only rewritten with --force.
"""
import argparse
import importlib
import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = ROOT / "crates/bench_config/templates"
HEADER = re.compile(r"^\[\[?[A-Za-z_.]+\]\]?$", re.M)


@dataclass
class Spec:
    """What makes a named machine different from its generic base. Edits are applied in the order given."""

    base: str
    template_id: str
    name: str
    description: str
    comment: str
    axes: dict = field(default_factory=dict)  # axis_id -> {key: toml value text}
    actuators: dict = field(default_factory=dict)  # actuator number -> {key: toml value text}
    power_on_positions: str | None = None  # the text after `actuator_positions = `
    replace: list = field(default_factory=list)  # (old, new) text pairs, each old unique in the base


def block_bounds(text: str, header: str, identity: str) -> tuple[int, int]:
    """Start and end of the `header` table whose body contains the line `identity`."""
    for match in re.finditer(re.escape(header) + r"\n", text):
        start = match.end()
        following = HEADER.search(text, start)
        end = following.start() if following else len(text)
        if identity in text[start:end].splitlines():
            return start, end
    raise ValueError(f"no {header} with {identity}")


def set_keys(text: str, header: str, identity: str, values: dict) -> str:
    start, end = block_bounds(text, header, identity)
    body = text[start:end]
    for key, value in values.items():
        body, count = re.subn(rf"^{re.escape(key)} = .*$", f"{key} = {value}", body, count=1, flags=re.M)
        if count != 1:
            raise ValueError(f"{header} {identity}: no key {key}")
    return text[:start] + body + text[end:]


def derive(spec: Spec) -> str:
    text = (TEMPLATES / spec.base / "machine.toml").read_text()
    lines = text.split("\n")
    if not lines[0].startswith("#"):
        raise ValueError(f"{spec.base}: first line is not a comment")
    lines[0] = f"# {spec.comment}"
    text = "\n".join(lines)
    for old, new in [
        (f'machine_id = "{spec.base}"\n', f'machine_id = "{spec.template_id}"\n'),
        (re.search(r'^name = ".*"$', text, re.M).group(0), f'name = "{spec.name}"'),
        (re.search(r'^description = ".*"$', text, re.M).group(0), f'description = "{spec.description}"'),
    ]:
        if text.count(old) < 1:
            raise ValueError(f"{spec.base}: {old!r} not found")
        text = text.replace(old, new, 1)
    for axis_id, values in spec.axes.items():
        text = set_keys(text, "[[axes]]", f'axis_id = "{axis_id}"', values)
    for number, values in spec.actuators.items():
        text = set_keys(text, "[[actuators]]", f"actuator = {number}", values)
    if spec.power_on_positions is not None:
        text, count = re.subn(r"^actuator_positions = .*$", f"actuator_positions = {spec.power_on_positions}", text, count=1, flags=re.M)
        if count != 1:
            raise ValueError(f"{spec.base}: no power-on positions")
    for old, new in spec.replace:
        if text.count(old) != 1:
            raise ValueError(f"{spec.base}: {text.count(old)} matches for {old!r}")
        text = text.replace(old, new)
    return text


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--force", action="store_true")
    parser.add_argument("templates", nargs="+")
    options = parser.parse_args()
    for template_id in options.templates:
        spec = importlib.import_module(f"models.{template_id}").SPEC
        folder = TEMPLATES / template_id
        target = folder / "machine.toml"
        if target.exists() and not options.force:
            print(json.dumps({"type": "warning", "template": template_id, "message": "exists; use --force to derive again"}))
            continue
        folder.mkdir(exist_ok=True)
        target.write_text(derive(spec))
        print(json.dumps({"type": "result", "template": template_id, "base": spec.base, "path": str(target.relative_to(ROOT))}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
