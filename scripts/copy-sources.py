#!/usr/bin/env python3
"""One-shot copier with provenance (plan 13 AB-01). Usage: copy-sources.py [--set NAME] [--dry-run]. JSONL output.
Deviation from the plan: Python instead of Bun (fewer moving parts for a one-shot text copier)."""
import argparse, hashlib, json, os, shutil, subprocess, sys, time
HOME = os.path.expanduser("~/dev/smoothieware")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REV = {}
def rev(p):
    d = os.path.join(HOME, p)
    if not os.path.isdir(os.path.join(d, ".git")): return None, False
    r = subprocess.run(["git", "-C", d, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    dirty = bool(subprocess.run(["git", "-C", d, "status", "--porcelain"], capture_output=True, text=True).stdout.strip())
    return r, dirty
def files(project, rel, pattern=None):
    base = os.path.join(HOME, project, rel)
    if os.path.isfile(base): yield rel; return
    for dp, dn, fn in os.walk(base):
        dn[:] = sorted(d for d in dn if d != "__pycache__")
        for f in sorted(fn):
            if f.endswith(".pyc"): continue
            yield os.path.relpath(os.path.join(dp, f), os.path.join(HOME, project))
LS, SS, SM, SIM = "lib-smoothie", "smoothie-server", "smoothie-server", "smoothie-sim"
def glob(project, rel_dir, names=None, prefix=None):
    base = os.path.join(HOME, project, rel_dir)
    for f in sorted(os.listdir(base)):
        p = os.path.join(base, f)
        if os.path.isfile(p) and (names is None or f in names) and (prefix is None or f.startswith(prefix)):
            yield os.path.join(rel_dir, f)
def sets():
    s = {}
    s["host"] = (LS, list(files(LS, "host")), lambda r: "firmware/host/" + r[len("host/"):], "GPL-2.0-or-later")
    s["shared-lib"] = (LS, list(files(LS, "include/smoothie")) + list(files(LS, "src")),
        lambda r: "firmware/shared/" + r, "GPL-2.0-or-later")
    s["storage"] = (SS, list(files(SS, "src/storage")), lambda r: "firmware/host/storage/" + os.path.basename(r), "GPL-2.0-or-later")
    s["network"] = (SS, list(files(SS, "src/network")), lambda r: "firmware/host/network/" + os.path.basename(r), "GPL-2.0-or-later")
    s["shared-sim"] = (SIM, list(files(SIM, "sim")) + list(files(SIM, "shim")), lambda r: "firmware/shared/" + r, "GPL-2.0-or-later")
    tools = [("smoothie-server", t) for t in glob(SS, "tools", prefix="stage_v2_")] + [("smoothie-server", "tools/v2_freertos_compat.py")]
    s["tools-server"] = (SS, [t for _, t in tools], lambda r: "firmware/tools/" + os.path.basename(r), "GPL-2.0-or-later")
    s["tools-lib"] = (LS, ["tools/stage_v2.py", "tools/stage_v2_patch.py"], lambda r: "firmware/tools/" + os.path.basename(r), "GPL-2.0-or-later")
    tn = [f for f in glob(SS, "tests") if os.path.basename(f).startswith(("test_stage_v2_", "test_freertos_stage"))]
    tn += [f for f in glob(SS, "tests", names={"bench_wire.mk", "bench_wire_test.cpp", "sd_open.mk", "sd_open_test.cpp", "sd_sandbox.mk", "sd_sandbox_test.cpp", "thermal_model_test.cpp", "thermal_model_test.mk"})]
    tn += list(files(SS, "tests/freertos_host"))
    s["tests"] = (SS, tn, lambda r: "firmware/tests/" + r[len("tests/"):], "GPL-2.0-or-later")
    lic = [(LS, "LICENSE"), (LS, "NOTICE.md"), (SIM, "LICENSE"), (SIM, "overlay/COPYING"), (SIM, "overlay/LICENSE-NOTE.md"), (SIM, "documentation/acknowledgements.md")]
    s["licenses"] = lic
    s["rust-wire"] = (LS, ["crates/smoothie-contract/src/bench_wire.rs"], lambda r: "crates/bench_wire/src/bench_wire_orig.rs", "GPL-2.0-or-later")
    s["rust-fat32"] = (SS, ["rust/crates/smoothie-fat32/src/lib.rs"], lambda r: "crates/bench_fat32/src/fat32_orig.rs", "GPL-2.0-or-later (assumed: author's own code)")
    sup = ["mac", "paths", "validation", "identity", "storage", "sandbox", "sd_image", "child", "user_network", "fleet", "bench_hub"]
    s["rust-supervisor"] = (SS, ["rust/crates/smoothie-supervisor/src/%s.rs" % n for n in sup], lambda r: "crates/bench_boards/src/orig_" + os.path.basename(r), "GPL-2.0-or-later (assumed: author's own code)")
    return s
def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--set"); ap.add_argument("--dry-run", action="store_true"); a = ap.parse_args()
    entries = []; all_sets = sets()
    for name, spec in all_sets.items():
        if a.set and a.set != name: continue
        if name == "licenses":
            items = [(p, r, "firmware/shared/licenses/%s-%s" % (p, r.replace("/", "_")), "n/a") for p, r in spec]
        else:
            project, rels, mapper, lic = spec
            items = [(project, r, mapper(r), lic) for r in rels]
        for project, r, dest, lic in items:
            src = os.path.join(HOME, project, r)
            if os.path.islink(src) or not os.path.isfile(src): print(json.dumps({"type": "warning", "message": "skipped non-regular " + src})); continue
            data = open(src, "rb").read(); sha = hashlib.sha256(data).hexdigest()
            if project not in REV: REV[project] = rev(project)
            rv, dirty = REV[project]
            entries.append({"path": dest, "set": name, "origin_project": project, "origin_path": r, "origin_revision": rv, "origin_dirty": dirty, "sha256_as_copied": sha, "license": lic})
            if not a.dry_run:
                os.makedirs(os.path.join(ROOT, os.path.dirname(dest)), exist_ok=True)
                with open(os.path.join(ROOT, dest), "wb") as f: f.write(data)
                shutil.copymode(src, os.path.join(ROOT, dest))
    if not a.dry_run and not a.set:
        pj = os.path.join(ROOT, "firmware/provenance.json")
        stamp = time.strftime("%Y-%m-%d %H:%M:%S")
        for e in entries: e["copied_at"] = stamp
        json.dump({"format": 1, "removed": [], "files": entries}, open(pj, "w"), indent=1)
    print(json.dumps({"type": "summary", "files": len(entries), "bytes_sets": {n: sum(1 for e in entries if e["set"] == n) for n in all_sets}}))
main()
