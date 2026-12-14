#!/usr/bin/env python3
"""Registers named machines (those with `models/<id>.py` defining SPEC and CATALOGUE) in the Rust template table,
the template test lists and the shop catalogue. Idempotent. Usage: register.py ID ..."""
import importlib
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
ROOT = Path(__file__).resolve().parents[2]
RUST = ROOT / "crates/bench_config/src/machine_templates.rs"
TEMPLATE_TEST = ROOT / "crates/bench_config/tests/definition/templates.rs"
CAT_TEST = ROOT / "crates/bench_workshop/tests/catalogue.rs"
CATALOGUE = ROOT / "crates/bench_workshop/catalogue/machines.toml"


def toml_value(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return str(v)
    if isinstance(v, (list, tuple)):
        return "[" + ", ".join(toml_value(x) for x in v) + "]"
    return json.dumps(v)


ORDER = ["id", "name", "category", "subcategory", "blurb", "tags", "kind", "compat", "size_mm", "mass_g", "places", "support",
         "template", "extruder", "class", "shape", "color", "accent"]

for ident in sys.argv[1:]:
    module = importlib.import_module(f"models.{ident}")
    cat = {"category": "machines", "kind": "machine", "support": "simulated", "shape": "machine", "template": ident} | module.CATALOGUE
    cat["id"] = cat.get("id", ident)
    has_sim = (ROOT / f"crates/bench_config/templates/{ident}/simulation.ini").exists() or module.CATALOGUE.get("heated", False)
    cat.pop("heated", None)
    text = RUST.read_text()
    if f'template_id: "{ident}"' not in text:
        sim = f'Some(include_str!("../templates/{ident}/simulation.ini"))' if has_sim else "None"
        entry = (f'    MachineTemplate {{\n        template_id: "{ident}",\n        machine_toml: include_str!("../templates/{ident}/machine.toml"),\n'
                 f'        config_ini: include_str!("../templates/{ident}/config.ini"),\n        simulation_ini: {sim},\n    }},\n];')
        idx = text.rindex("\n];")
        text = text[:idx + 1] + entry + text[idx + 3:]
        RUST.write_text(text)
    t = TEMPLATE_TEST.read_text()
    if f'"{ident}"' not in t:
        t = t.replace('"pick_place_gantry", "prusa_mk4s"', '"pick_place_gantry", "prusa_mk4s"') if False else t
        marker = '"prusa_mk4s"' if '"prusa_mk4s"' in t else '"pick_place_gantry"'
        t = t.replace(marker, f'{marker}, "{ident}"', 1)
        TEMPLATE_TEST.write_text(t)
    c = CAT_TEST.read_text()
    if f'"{ident}",' not in c:
        c = c.replace('        "pick_place_gantry",\n', f'        "pick_place_gantry",\n        "{ident}",\n', 1)
        CAT_TEST.write_text(c)
    cattext = CATALOGUE.read_text()
    if f'\nid = "{cat["id"]}"\n' not in cattext:
        lines = ["", "[[family]]"] + [f"{k} = {toml_value(cat[k])}" for k in ORDER if k in cat]
        CATALOGUE.write_text(cattext.rstrip("\n") + "\n" + "\n".join(lines) + "\n")
    print(json.dumps({"type": "result", "registered": ident}))
