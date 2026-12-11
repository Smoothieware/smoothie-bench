#!/usr/bin/env python3
"""Usage: check-provenance.py [--update]   Checks firmware/provenance.json against the tree (plan 13 AB-01 item 5).
Every recorded file must exist; its hash may differ from sha256_as_copied only when it is listed in firmware/patches/*
(adapted copy), recorded as sha256_current. Every file under firmware/ must be recorded, except README.md, recipe/,
patches/, tests/, tools/, closure.txt and provenance.json. --update refreshes sha256_current and lists bench-authored files (not copies) under `authored`. JSONL output."""
import hashlib, json, os, sys
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
path = os.path.join(root, "firmware/provenance.json")
data = json.load(open(path))
update = "--update" in sys.argv
def sha(p): return hashlib.sha256(open(p, "rb").read()).hexdigest()
problems, adapted = [], 0
recorded = set()
authored = set(data.get('authored', []))
for item in list(data["files"]):
    recorded.add(item["path"]); full = os.path.join(root, item["path"])
    if not os.path.isfile(full):
        if update: item["gone"] = True
        else: problems.append(f"missing: {item['path']}")
        continue
    now = sha(full)
    if now != item["sha256_as_copied"]:
        adapted += 1
        if update: item["sha256_current"] = now
        elif item.get("sha256_current") != now: problems.append(f"changed without record: {item['path']}")
    elif "sha256_current" in item and update: del item["sha256_current"]
skip_dirs = {"recipe", "patches", "tests", "tools"}; skip_files = {"README.md", "closure.txt", "provenance.json"}
for dp, dn, fn in os.walk(os.path.join(root, "firmware")):
    dn[:] = [d for d in dn if not (dp.endswith("/firmware") and d in skip_dirs)]
    for f in fn:
        rel = os.path.relpath(os.path.join(dp, f), root)
        if rel.startswith("firmware/") and rel.count("/") == 1 and f in skip_files: continue
        if rel in recorded: continue
        if update: authored.add(rel)
        elif rel not in authored: problems.append(f"unrecorded: {rel}")
if update:
    data['removed'] = data.get('removed', []) + [i for i in data['files'] if i.get('gone')]
    data['files'] = [i for i in data['files'] if not i.get('gone')]
if update: data['authored'] = sorted(authored)
if update: json.dump(data, open(path, "w"), indent=1); open(path, "a").write("\n")
for p in problems: print(json.dumps({"type": "error", "message": p}))
print(json.dumps({"type": "summary", "ok": not problems, "recorded": len(recorded), "adapted": adapted, "problems": len(problems)}))
sys.exit(1 if problems else 0)
