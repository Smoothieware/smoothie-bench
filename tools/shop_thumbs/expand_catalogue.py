#!/usr/bin/env python3
"""Expands crates/bench_workshop/catalogue/*.toml like catalogue.rs does and writes the shop entries as JSON.

Usage: expand_catalogue.py OUT.json
Mirrors `expand`/`build` of catalogue.rs for the fields a thumbnail needs (id, name, size, shape, colours, bore).
"""
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FILES = ["core", "machines", "computers", "cutting", "holding", "stock", "process", "shop_floor", "kits"]


def slug(text: str) -> str:
    out = ""
    for c in text:
        if c.isascii() and c.isalnum():
            out += c.lower()
        elif not out.endswith("_") and out:
            out += "_"
    return out.rstrip("_")


def accent_of(color: str) -> str:
    ch = [int(color[1 + i * 2:3 + i * 2], 16) * 3 // 4 for i in range(3)]
    return "#%02x%02x%02x" % tuple(ch)


def machine_view(template: str) -> dict:
    """Supply the same optional transform defaults as the machine definition loader."""
    path = ROOT / "crates/bench_config/templates" / template / "machine.toml"
    definition = tomllib.loads(path.read_text())
    tree = definition["tree"]
    for link in tree["links"]:
        link.setdefault("attachments", [])
        transforms = [link.setdefault("origin", {})]
        for attachment in link["attachments"]:
            for key in ("workpiece_mount", "tool_mount"):
                if key in attachment:
                    transforms.append(attachment[key].setdefault("offset", {}))
        for visual in link.setdefault("visual", []):
            transforms.append(visual.setdefault("offset", {}))
            visual.setdefault("color", [0.7, 0.7, 0.7, 1])
        for transform in transforms:
            transform.setdefault("translation", [0, 0, 0])
            transform.setdefault("rotation_euler_deg", [0, 0, 0])
    for joint in tree["joints"]:
        joint.setdefault("axis_in_parent", [0, 0, 0])
        if joint["kind"] == "fixed":
            joint.setdefault("value_source", {"constant": {"value": 0}})
    geometry = definition["kinematics"]
    if geometry["type"] == "delta":
        geometry.setdefault("effector_offset", [0, 0])
        geometry.setdefault("tower_angle_trim_deg", [0, 0, 0])
        geometry.setdefault("tower_radius_trim", [0, 0, 0])
    # Stage a product photo rather than using unscaled actuator values.
    axes = {a["axis_id"]: a for a in definition["axes"]}
    positions = []
    for joint in tree["joints"]:
        source = joint["value_source"]
        axis_id = source.get("axis", {}).get("axis") or source.get("solver_output", {}).get("joint")
        axis = axes.get(axis_id)
        position = 0
        if axis and axis_id in ("x", "y") and geometry["type"] not in ("delta", "scara"):
            position = (axis["min"] + axis["max"]) / 2
        positions.append(position)
    return {"machine_id": template, "tree": tree, "kinematics": geometry, "photo_joints": positions}


def main() -> None:
    entries = []
    for name in FILES:
        data = tomllib.loads((ROOT / "crates/bench_workshop/catalogue" / f"{name}.toml").read_text())
        for fam in data["family"]:
            variants = fam.get("variants") or [None]
            for var in variants:
                detail = var if isinstance(var, dict) else {}
                label = detail.get("v") if detail else var
                color = detail.get("color", fam["color"])
                kind = fam["kind"]
                sale = fam.get("sale", kind != "parcel" and fam["support"] != "planned")
                entries.append({
                    "id": f"{fam['id']}_{slug(label)}" if label else fam["id"],
                    "name": fam["name"].replace("{v}", label) if label else fam["name"],
                    "category": fam["category"],
                    "kind": kind,
                    "for_sale": sale,
                    "size_mm": detail.get("size_mm", fam["size_mm"]),
                    "bore_mm": detail.get("bore_mm"),
                    "shape": detail.get("shape", fam["shape"]),
                    "color": color,
                    "accent": fam.get("accent") or accent_of(color),
                })
                if sale and kind == "machine":
                    entries[-1]["machine"] = machine_view(fam["template"])
    ids = [e["id"] for e in entries]
    assert len(ids) == len(set(ids)), "duplicate ids"
    Path(sys.argv[1]).write_text(json.dumps(entries, separators=(",", ":")))
    print(f"{len(entries)} entries, {sum(e['for_sale'] for e in entries)} for sale")


main()
