#!/usr/bin/env python3
"""Rewrites the `[tree]` section of the built-in machine templates with the detailed models in `models/`.

Everything else in each machine.toml is untouched. Attachments and collision shapes of links that already exist are
kept (they carry the simulation's mounts); a model returns the visuals, and may replace links or joints.
Usage: generate.py [--check] [TEMPLATE_ID ...]     JSON Lines on stdout; --check exits 1 if a file would change.
"""
import argparse
import importlib
import json
import re
import sys
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from emit import tree_toml  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = ROOT / "crates/bench_config/templates"
SECTION = re.compile(r"^\[\[?([A-Za-z_]+)", re.M)


def split_tree(text: str) -> tuple[str, str]:
    """The text before `[tree]` and the text from the first section after the tree."""
    start = text.index("\n[tree]\n") + 1
    for found in SECTION.finditer(text, start + 6):
        if found.group(1) != "tree":
            end = found.start()
            return text[:start], text[end:]
    return text[:start], ""


def render(template_id: str) -> str:
    path = TEMPLATES / template_id / "machine.toml"
    text = path.read_text()
    definition = tomllib.loads(text)
    model = importlib.import_module(f"models.{template_id}")
    tree = model.build(definition)
    head, tail = split_tree(text)
    return head + tree_toml(tree) + tail


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("templates", nargs="*")
    options = parser.parse_args()
    names = options.templates or sorted(p.stem for p in (Path(__file__).parent / "models").glob("*.py") if (TEMPLATES / p.stem).is_dir())
    stale = 0
    for name in names:
        out = render(name)
        path = TEMPLATES / name / "machine.toml"
        changed = out != path.read_text()
        stale += changed
        if changed and not options.check:
            path.write_text(out)
        tree = tomllib.loads(out)["tree"]
        print(json.dumps({"type": "result", "template": name, "changed": changed, "links": len(tree["links"]),
                          "visuals": sum(len(link.get("visual", [])) for link in tree["links"])}))
    return 1 if options.check and stale else 0


if __name__ == "__main__":
    sys.exit(main())
