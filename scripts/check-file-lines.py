#!/usr/bin/env python3
"""Fails when an authored source file is longer than 600 lines (project rule; nothing else enforces it).

Usage: check-file-lines.py [--max N]
Prints one JSON object per offending file and a summary line; exit 1 when any file is over the limit.
Checked: .rs, .ts, .vue, .py, .sh, .cpp, .h under crates/, ui/src/, scripts/, firmware/ and tests/.
Skipped: generated contracts (shared-types/generated), dependencies and build output.
"""
import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TREES = ["crates", "ui/src", "scripts", "firmware", "tests"]
SUFFIXES = {".rs", ".ts", ".vue", ".py", ".sh", ".cpp", ".h"}
SKIP_PARTS = {"node_modules", "target", "dist", "generated", "third_party", "out"}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--max", type=int, default=600, help="largest allowed line count (default 600)")
    args = parser.parse_args()
    checked = 0
    over = []
    for tree in TREES:
        base = ROOT / tree
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*")):
            if not path.is_file() or path.suffix not in SUFFIXES:
                continue
            if SKIP_PARTS.intersection(path.relative_to(ROOT).parts):
                continue
            checked += 1
            with path.open("rb") as f:
                lines = sum(1 for _ in f)
            if lines > args.max:
                over.append((str(path.relative_to(ROOT)), lines))
    for name, lines in over:
        print(json.dumps({"type": "error", "file": name, "lines": lines, "max": args.max}))
    print(json.dumps({"type": "summary", "checked": checked, "over_limit": len(over), "ok": not over}))
    return 1 if over else 0


if __name__ == "__main__":
    sys.exit(main())
