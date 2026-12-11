#!/usr/bin/env python3
"""Writes the golden format fixtures printed by `cargo test -p bench_workpiece --test golden -- --ignored
--nocapture print_goldens` (one `golden <place> <name> <hex>` line per file) into `fixtures/formats/` and, for
place `fixtures+ui`, `ui/src/test/golden/`.

usage: scripts/write-goldens.py LOG [--repo DIR]
Prints one JSONL line per written file and a summary line.
"""
import argparse
import json
import re
import sys
from pathlib import Path

LINE = re.compile(r"golden (fixtures|fixtures\+ui) ([a-z0-9_]+\.bin) ([0-9a-f]+)\s*$")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("log", type=Path)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parent.parent)
    args = parser.parse_args()
    written = 0
    for raw in args.log.read_text(errors="replace").splitlines():
        match = LINE.search(raw)
        if not match:
            continue
        place, name, hex_bytes = match.groups()
        data = bytes.fromhex(hex_bytes)
        dirs = [args.repo / "fixtures/formats"]
        if place == "fixtures+ui":
            dirs.append(args.repo / "ui/src/test/golden")
        for folder in dirs:
            folder.mkdir(parents=True, exist_ok=True)
            path = folder / name
            path.write_bytes(data)
            written += 1
            print(json.dumps({"type": "artifact", "path": str(path), "bytes": len(data)}))
    print(json.dumps({"type": "summary", "written": written}))
    if written == 0:
        print(json.dumps({"type": "error", "message": "no golden lines found in " + str(args.log)}), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
