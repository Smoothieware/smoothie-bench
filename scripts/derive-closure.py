#!/usr/bin/env python3
"""Usage: derive-closure.py --stage STAGE_DIR --deps DEPS_DIR [--write]

Derives firmware/closure.txt (AB-02) from the compiler's own dependency files: every file the firmware build read,
mapped from the staged layout back to this repository (firmware/... or third_party/...). Prints JSONL: `missing`
(read by the compiler, no repository origin found), `unused_copied` (copied under firmware/ but never read), `summary`.
"""
import argparse, json, os, sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
SKIP_DIRS = {"recipe", "patches", "tests", "tools"}
SKIP_FILES = {"README.md", "closure.txt", "provenance.json"}


def parse_deps(text: str) -> list[str]:
    out = []
    for token in text.replace("\\\n", " ").split():
        if token.endswith(":") or token.endswith(".o:") or token.endswith(".o"):
            continue
        out.append(token)
    return out


def origin(stage_rel: str) -> str | None:
    """Maps a path relative to stage/ to a repository path, or None."""
    p = stage_rel
    if p.startswith("firmware_host/"):
        cand = "firmware/host/" + p[len("firmware_host/"):]
    elif p.startswith("storage/"):
        cand = "firmware/host/storage/" + p[len("storage/"):]
    elif p.startswith("network/"):
        cand = "firmware/host/network/" + p[len("network/"):]
    elif p.startswith("smoothie-sim/shared/"):
        cand = "firmware/shared/" + p[len("smoothie-sim/shared/"):]
    elif p.startswith("smoothie-sim/"):
        cand = "firmware/shared/" + p[len("smoothie-sim/"):]
    elif p.startswith("firmware/"):
        cand = "third_party/SmoothieV2/Firmware/" + p[len("firmware/"):]
    else:
        cand = p
    return cand if (root / cand).exists() else None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--stage", required=True)
    ap.add_argument("--deps", required=True)
    ap.add_argument("--write", action="store_true")
    a = ap.parse_args()
    stage = Path(a.stage).resolve()
    sim = stage / "smoothie-sim"
    seen: set[str] = set()
    generated: set[str] = set()
    missing: list[str] = []
    for d in sorted(Path(a.deps).iterdir()):
        for token in parse_deps(d.read_text()):
            if token.startswith("/"):
                continue
            resolved = Path(os.path.normpath(sim / token))
            try:
                rel = resolved.relative_to(stage).as_posix()
            except ValueError:
                continue
            if rel in seen or rel in generated:
                continue
            found = origin(rel)
            if found:
                seen.add(found)
            elif (stage / rel).exists():
                generated.add(rel)  # produced by the staging tools (generated headers, rewritten sources)
            else:
                missing.append(rel)
    for m in missing:
        print(json.dumps({"type": "missing", "path": m}))
    copied = set()
    base = root / "firmware"
    for path in base.rglob("*"):
        if not path.is_file():
            continue
        rel = path.relative_to(root)
        parts = rel.parts
        if parts[1] in SKIP_DIRS or path.name in SKIP_FILES:
            continue
        copied.add(rel.as_posix())
    # Files the compiler never opens but the staging tools, make or the recipe name (licences, Makefile.v2, the
    # canonical copies the stagers overwrite) are staging inputs, not unused.
    texts = ""
    for folder in ("firmware/tools", "firmware/recipe"):
        for f in (root / folder).rglob("*"):
            if f.is_file():
                texts += f.read_text(errors="ignore")
    texts += (root / "firmware/host/Makefile.v2").read_text()
    staging_inputs = {c for c in copied - seen if Path(c).name in texts or Path(c).name == ".keep"}
    for c in sorted(staging_inputs):
        print(json.dumps({"type": "staging_input", "path": c}))
    unused = sorted(copied - seen - staging_inputs)
    for u in unused:
        print(json.dumps({"type": "unused_copied", "path": u}))
    lines = sorted(seen)
    print(json.dumps({"type": "summary", "read_by_compiler": len(seen), "generated": len(generated), "missing": len(missing), "staging_inputs": len(staging_inputs), "unused_copied": len(unused)}))
    if a.write:
        (root / "firmware" / "closure.txt").write_text("\n".join(lines) + "\n")
    return 1 if missing else 0


sys.exit(main())
