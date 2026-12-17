"""Geometry and motion regressions. Run with python3 tools/machine_models/test_named_models.py."""
import math
import tomllib
import unittest
from itertools import product

from bounds import ROOT, size
from generate import TEMPLATES, render

NAMED = """prusa_mk4s prusa_core_one ultimaker_s5 glowforge_pro epilog_zing_24 universal_vls660 trotec_speedy_400 haas_mini_mill haas_vf2 tormach_pcnc_1100 shapeoko_5_pro onefinity_journeyman shopbot_prsalpha""".split()
WALL = set(NAMED[7:]) | {
    "mill_3axis_300", "mill_atc_300", "mill_5axis_head", "mill_5axis_trunnion",
    "hybrid_mill_extruder", "router_1300",
}


class MachineGeometry(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.definitions = {name: tomllib.loads((TEMPLATES / name / "machine.toml").read_text())
                           for name in set(NAMED) | WALL}

    def test_reproducible_and_positive(self):
        for name, definition in self.definitions.items():
            with self.subTest(model=name):
                self.assertEqual(render(name), (TEMPLATES / name / "machine.toml").read_text())
                for link in definition["tree"]["links"]:
                    for part in link.get("visual", []):
                        dims = next(iter(part["shape"].values()))
                        for value in dims.get("size", dims.values()):
                            self.assertTrue(math.isfinite(value) and value > 0, part)

    def test_limits_and_catalogue(self):
        families = tomllib.loads((ROOT / "crates/bench_workshop/catalogue/machines.toml").read_text())["family"]
        for name in NAMED:
            with self.subTest(model=name):
                definition = self.definitions[name]
                entry = next(row for row in families if row["id"] == name)
                self.assertEqual(size(definition), entry["size_mm"])
                travel = {a["axis_id"]: [a["min"], a["max"]] for a in definition["axes"]}
                driven = set()
                for joint in definition["tree"]["joints"]:
                    if joint["kind"] != "prismatic":
                        continue
                    source = joint["value_source"]
                    axis = source["axis"]["axis"] if "axis" in source else source["solver_output"]["joint"]
                    self.assertEqual(joint["limits"], travel[axis])
                    driven.add(axis)
                self.assertEqual(driven, {"x","y","z"})

    def test_wall_is_independent(self):
        for name, definition in self.definitions.items():
            with self.subTest(model=name):
                links = definition["tree"]["links"]
                panels = [link for link in links if link["link_id"] == "wall_equipment"]
                self.assertEqual(len(panels), int(name in WALL))
                for panel in panels:
                    self.assertEqual(panel["parent_joint"], "wall_mount")
                    self.assertEqual(panel["visual"][0]["material_name"], "wall")
                    self.assertGreater(len(panel["visual"]), 10)

    def test_tool_relative_to_stock_at_every_travel_corner(self):
        # The table mills and transverse gantry routers cut toward negative Y.
        negative_y = {"haas_mini_mill", "haas_vf2", "tormach_pcnc_1100",
                      "shapeoko_5_pro", "onefinity_journeyman"}
        for name in NAMED:
            definition = self.definitions[name]
            axes = {a["axis_id"]: (a["min"], a["max"]) for a in definition["axes"]}
            tree = definition["tree"]
            links = {link["link_id"]: link for link in tree["links"]}
            joints = {joint["joint_id"]: joint for joint in tree["joints"]}
            mounts = {kind: (link, mount) for link in links.values()
                      for attachment in link.get("attachments", [])
                      for kind, mount in attachment.items()}
            for x, y, z in product(axes["x"], axes["y"], axes["z"]):
                with self.subTest(model=name, position=(x, y, z)):
                    coordinates = dict(x=x, y=y, z=z)
                    tip = mount_position(*mounts["tool_mount"], links, joints, coordinates)
                    stock = mount_position(*mounts["workpiece_mount"], links, joints, coordinates)
                    self.assertEqual([a-b for a, b in zip(tip, stock)],
                                     [x, -y if name in negative_y else y, z-axes["z"][0]])


def mount_position(link, mount, links, joints, coordinates):
    """Follow a linear machine's parent chain, including fixed offsets."""
    position = list(mount.get("offset", {}).get("translation", [0, 0, 0]))
    for _ in range(len(links)):
        origin = link.get("origin", {})
        if any(origin.get("rotation_euler_deg", [])):
            raise ValueError("Rotated link requires a full transform")
        for i, delta in enumerate(origin.get("translation", [])):
            position[i] += delta
        if not link.get("parent_joint"):
            return position
        joint = joints[link["parent_joint"]]
        if joint["kind"] == "prismatic":
            source = joint["value_source"]
            axis = source["axis"]["axis"] if "axis" in source else source["solver_output"]["joint"]
            for i, direction in enumerate(joint["axis_in_parent"]):
                position[i] += coordinates[axis] * direction
        elif joint["kind"] != "fixed":
            raise ValueError(joint["kind"])
        link = links[joint["parent_link"]]
    raise ValueError("Cycle in machine tree")


if __name__ == "__main__":
    unittest.main()
