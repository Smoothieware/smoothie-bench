"""Catalogue coverage and six-fork geometry, independent of the model generator."""

import math
import tomllib
import unittest
from pathlib import Path

CRATES = Path(__file__).resolve().parents[2] / "crates"
POCKETS = {
    "mill_atc_300": 6,
    "haas_mini_mill": 10,
    "haas_vf2": 20,
    "makera_carvera": 7,
    "makera_a1s_atc": 13,
}
DESIGNS = {
    "atc_carousel_side_swing_arm",
    "atc_carousel_umbrella",
    "atc_chain_magazine",
    "atc_drawer_magazine",
    "atc_fork_rack_moving_gantry",
    "atc_linear_rack_tool_posts",
    "atc_rapid_change_threaded_collet",
    "atc_turret_head",
}


class ToolChangers(unittest.TestCase):
    def test_equipped_templates_and_workshop_products(self):
        sizes = {}
        for path in (CRATES / "bench_config/templates").glob("*/machine.toml"):
            machine = tomllib.loads(path.read_text())
            for device in machine.get("peripherals", []):
                if device["type"] != "tool_changer":
                    continue
                self.assertNotIn(path.parent.name, sizes, f"add a multi-changer case for {path}")
                sizes[path.parent.name] = len(device["slots"])
                self.assertEqual(len({s["slot_id"] for s in device["slots"]}), len(device["slots"]))
        self.assertEqual(sizes, POCKETS)
        catalogue = CRATES / "bench_workshop/catalogue/machines.toml"
        products = tomllib.loads(catalogue.read_text())["family"]
        self.assertCountEqual(
            [(p["id"], p["template"]) for p in products if p.get("template") in sizes],
            [(name, name) for name in POCKETS],
        )

    def test_designer_inventory(self):
        paths = (CRATES / "bench_design/catalogue/changer").glob("atc_*.toml")
        self.assertCountEqual([tomllib.loads(p.read_text())["id"] for p in paths], DESIGNS)

    def test_drawbar_socket_clears_the_taper_and_pull_stud(self):
        path = CRATES / "bench_config/templates/mill_atc_300/machine.toml"
        machine = tomllib.loads(path.read_text())
        (rack,) = [p for p in machine["peripherals"] if p["type"] == "tool_changer"]
        (slide,) = [link for link in machine["tree"]["links"] if link["link_id"] == "z_slide"]
        rings = {}
        for part in slide["visual"]:
            x, y, z = part["offset"]["translation"]
            z += 40  # slide origin above the nominal tool point
            if "cylinder" in part["shape"]:
                cylinder = part["shape"]["cylinder"]
                if math.hypot(x, y) < cylinder["radius"] + 9:
                    self.assertGreater(z - cylinder["height"] / 2, 99)
            if part.get("material_name") != "socket:drawbar":
                continue
            width, _, height = part["shape"]["box"]["size"]
            bottom = z - height / 2
            bore = math.hypot(x, y) - width / 2
            # The taper contracts from radius 13 to 9 between 51 and 80 mm.
            taper = 13 - 4 * (min(bottom, 80) - 51) / 29
            self.assertGreater(bore - taper, rack["slot_tolerance_mm"])
            rings.setdefault((bottom, bottom + height), []).append(math.atan2(y, x))
        self.assertEqual(sorted(rings), [(51, 60), (60, 68), (68, 80), (80, 101)])
        for angles in rings.values():
            self.assertEqual(len(set(angles)), 24)
        self.assertGreater(rack["fork"]["withdraw_mm"], 99 - 51)
        self.assertGreater(rack["fork"]["escape_mm"], 37 / 2 - 3 + 19)

    def test_empty_forks_have_two_jaws_and_no_permanent_tool(self):
        path = CRATES / "bench_config/templates/mill_atc_300/machine.toml"
        machine = tomllib.loads(path.read_text())
        (rack,) = [p for p in machine["peripherals"] if p["type"] == "tool_changer"]
        self.assertEqual(rack["attached_to"], "y_carriage")
        (table,) = [link for link in machine["tree"]["links"] if link["link_id"] == "y_carriage"]
        jaws = [p for p in table["visual"] if p.get("material_name") == "fork:drawbar"]
        self.assertEqual(len(jaws), 12)
        for index, slot in enumerate(rack["slots"]):
            x = 40 + 44 * index
            self.assertEqual(slot["position_mm"], [x, 285, -92])
            self.assertFalse(slot.get("occupied", False))
            for side in (-1, 1):
                (jaw,) = [p for p in jaws if p["offset"]["translation"] == [x + 17 * side, -288, -46]]
                self.assertEqual(jaw["shape"]["box"]["size"], [5, 37, 4])
            for part in table["visual"]:
                if "cylinder" in part["shape"]:
                    px, py, pz = part["offset"]["translation"]
                    self.assertFalse(px == x and py == -285 and pz >= -92, part)


if __name__ == "__main__":
    unittest.main()
