#!/usr/bin/env python3
"""Size (width, depth, height, mm) of each built-in template's model at joint zero, for the shop catalogue's `size_mm`.
`--write` stores them in the catalogue. JSON Lines on stdout."""
import json
import math
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def matrix(deg):
    a, b, c = (math.radians(v) for v in deg)
    rx = [[1, 0, 0], [0, math.cos(a), -math.sin(a)], [0, math.sin(a), math.cos(a)]]
    ry = [[math.cos(b), 0, math.sin(b)], [0, 1, 0], [-math.sin(b), 0, math.cos(b)]]
    rz = [[math.cos(c), -math.sin(c), 0], [math.sin(c), math.cos(c), 0], [0, 0, 1]]
    mul = lambda m, n: [[sum(m[i][k] * n[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    return mul(mul(rx, ry), rz)


def half(shape):
    kind, s = next(iter(shape.items()))
    if kind == "box":
        return [v / 2 for v in s["size"]]
    if kind == "cylinder":
        return [s["radius"], s["radius"], s["height"] / 2]
    if kind == "sphere":
        return [s["radius"]] * 3
    if kind == "triangle_prism":
        return [s["side"] / 2, s["side"] / 2, s["height"] / 2]
    raise ValueError(kind)


def size(definition):
    tree = definition["tree"]
    links = {l["link_id"]: l for l in tree["links"]}
    joints = {j["joint_id"]: j for j in tree.get("joints", [])}

    def origin(link):
        at = list(link.get("origin", {}).get("translation", (0, 0, 0)))
        if "parent_joint" in link:
            up = origin(links[joints[link["parent_joint"]]["parent_link"]])
            at = [a + b for a, b in zip(at, up)]
        return at

    low, high = [math.inf] * 3, [-math.inf] * 3
    for link in tree["links"]:
        if link["link_id"] == "wall_equipment":
            continue
        base = origin(link)
        for v in link.get("visual", []):
            m = matrix(v["offset"].get("rotation_euler_deg", (0, 0, 0)))
            h = half(v["shape"])
            for i in range(3):
                reach = sum(abs(m[i][k]) * h[k] for k in range(3))
                centre = base[i] + v["offset"]["translation"][i]
                low[i], high[i] = min(low[i], centre - reach), max(high[i], centre + reach)
    return [math.ceil(h - l) for l, h in zip(low, high)]


def main():
    catalogue = ROOT / "crates/bench_workshop/catalogue/machines.toml"
    text = catalogue.read_text()
    for path in sorted((ROOT / "crates/bench_config/templates").glob("*/machine.toml")):
        template = path.parent.name
        if len(sys.argv) > 1 and any(not arg.startswith("--") for arg in sys.argv[1:]) and template not in sys.argv[1:]:
            continue
        dims = size(tomllib.loads(path.read_text()))
        entries = re.split(r"(?=^\[\[)", text, flags=re.M)
        for i, entry in enumerate(entries):
            if re.search(rf'template *= *"{template}"', entry):
                entries[i], count = re.subn(r"size_mm *= *\[[^\]]*\]", f"size_mm = [{', '.join(map(str, dims))}]", entry)
        text = "".join(entries)
        print(json.dumps({"type": "result", "template": template, "size_mm": dims}))
    if "--write" in sys.argv[1:]:
        catalogue.write_text(text)


if __name__ == "__main__":
    main()
