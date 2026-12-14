#!/usr/bin/env python3
"""Writes `config.ini` and `simulation.ini` of templates from the output of the ignored Rust test
`print_generated_template_pairs` (JSON Lines on stdin or in the file given). Only the templates named on the command
line are written (all with --all). Usage: copy_generated_pairs.py [--all] [--file F] [TEMPLATE_ID ...]"""
import argparse
import json
import sys
from pathlib import Path

TEMPLATES = Path(__file__).resolve().parents[2] / "crates/bench_config/templates"

parser = argparse.ArgumentParser()
parser.add_argument("--all", action="store_true")
parser.add_argument("--file")
parser.add_argument("ids", nargs="*")
args = parser.parse_args()
source = open(args.file) if args.file else sys.stdin
seen = set()
for line in source:
    line = line.strip()
    if not line.startswith("{"):
        continue
    try:
        item = json.loads(line)
    except ValueError:
        continue
    if item.get("type") != "artifact" or not (args.all or item["template"] in args.ids):
        continue
    folder = TEMPLATES / item["template"]
    (folder / "config.ini").write_text(item["config_ini"])
    simulation = folder / "simulation.ini"
    if item.get("simulation_ini"):
        simulation.write_text(item["simulation_ini"])
    elif simulation.exists():
        simulation.unlink()
    seen.add(item["template"])
    print(json.dumps({"type": "result", "template": item["template"], "simulation": bool(item.get("simulation_ini"))}))
missing = set(args.ids) - seen
if missing:
    print(json.dumps({"type": "error", "missing": sorted(missing)}))
    sys.exit(1)
