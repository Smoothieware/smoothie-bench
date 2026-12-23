"""Renders shop thumbnails of named machines from their detailed machine template (the primitive-shape tree in
`crates/bench_config/templates/<id>/machine.toml`), with the studio lighting and camera of render_glb.py.

Run: blender -b -P render_template.py -- TEMPLATES_DIR OUT_DIR ID [ID ...]
The shop's own product builders (ui/src/three/workshop/models/machines.ts) are stylised stand-ins; the named machines
have a full model in their template, so their thumbnails come from that model. Axes are the machine's (Z up); the
tree is posed within travel so the cutter, nozzle and work surface are visible.
"""
import math
import sys
import tomllib
from pathlib import Path

import bpy
from mathutils import Euler, Vector

HERE = Path(__file__).resolve().parent
# Reuse the scene, framing and lighting helpers of render_glb.py without running its main().
source = (HERE / "render_glb.py").read_text().rstrip()
assert source.endswith("main()")
exec(compile(source[: -len("main()")], "render_glb.py", "exec"))

MM = 0.001


def material(color):
    key = tuple(round(c, 3) for c in color)
    name = f"m{key}"
    found = bpy.data.materials.get(name)
    if found:
        return found
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    bsdf = m.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*color[:3], 1.0)
    bsdf.inputs["Roughness"].default_value = 0.45
    alpha = color[3] if len(color) > 3 else 1.0
    bsdf.inputs["Alpha"].default_value = alpha
    return m


def add_shape(shape, offset, color):
    translation = Vector(offset.get("translation", (0, 0, 0))) * MM
    rotation = Euler([math.radians(a) for a in offset.get("rotation_euler_deg", (0, 0, 0))], "XYZ")
    if "box" in shape:
        bpy.ops.mesh.primitive_cube_add(size=1)
        obj = bpy.context.object
        obj.scale = Vector(shape["box"]["size"]) * MM
    elif "cylinder" in shape:
        s = shape["cylinder"]
        bpy.ops.mesh.primitive_cylinder_add(radius=1, depth=1, vertices=24)
        obj = bpy.context.object
        obj.scale = (s["radius"] * MM, s["radius"] * MM, s["height"] * MM)
    elif "sphere" in shape:
        r = shape["sphere"]["radius"] * MM
        bpy.ops.mesh.primitive_uv_sphere_add(radius=1, segments=24, ring_count=12)
        obj = bpy.context.object
        obj.scale = (r, r, r)
    elif "triangle_prism" in shape:
        # Same solid as ui/src/three/shapes.ts: a three-sided cylinder of circumradius side / sqrt(3).
        s = shape["triangle_prism"]
        radius = s["side"] * MM / math.sqrt(3)
        bpy.ops.mesh.primitive_cylinder_add(radius=radius, depth=s["height"] * MM, vertices=3)
        obj = bpy.context.object
        obj.rotation_euler = Euler((0, 0, math.radians(90)))
        bpy.ops.object.transform_apply(rotation=True)
    else:
        raise SystemExit(f"unsupported shape {list(shape)}")
    obj.location = translation
    obj.rotation_euler = rotation
    obj.data.materials.append(material(color))
    for polygon in obj.data.polygons:
        polygon.use_smooth = "box" not in shape
    return obj


def studio_pose(tree):
    """Translations for the named Cartesian trees, including moving tables."""
    links = {link["link_id"]: link for link in tree["links"]}
    joints = {joint["joint_id"]: joint for joint in tree["joints"]}

    def position(link):
        at = Vector(link.get("origin", {}).get("translation", (0,0,0)))
        if "parent_joint" not in link:
            return at
        joint = joints[link["parent_joint"]]
        if joint["kind"] == "prismatic":
            constant = joint.get("value_source", {}).get("constant", {}).get("value", 0)
            low, high = joint.get("limits", (constant, constant))
            axis = Vector(joint["axis_in_parent"])
            fraction = 0.42 if axis.z == 0 else 0.33
            at += axis * (low + fraction*(high-low))
        return at + position(links[joint["parent_link"]])

    return {name: position(link) for name, link in links.items()}


def main():
    templates, out_dir, *ids = sys.argv[sys.argv.index("--") + 1:]
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    for machine_id in ids:
        target = out / f"{machine_id}.png"
        if target.exists():
            continue
        tree = tomllib.loads((Path(templates) / machine_id / "machine.toml").read_text())["tree"]
        scene_setup()
        count = 0
        positions = studio_pose(tree)
        for link in tree["links"]:
            if link["link_id"] == "wall_equipment":
                continue
            for visual in link.get("visual", []):
                obj = add_shape(visual["shape"], visual["offset"], visual["color"])
                obj.location += positions[link["link_id"]] * MM
                count += 1
        # Thin panels already encode optical opacity in their material alpha.
        bpy.context.view_layer.update()
        low_profile = "y_gantry" in positions or any("laser" in str(link.get("attachments")) for link in tree["links"])
        # Look down into the gaps between fork jaws, above the back plate.
        has_forks = any(v.get("material_name") == "fork:drawbar"
                        for link in tree["links"] for v in link.get("visual", []))
        frame_and_light({"az": 32 if machine_id in ("shopbot_prsalpha", "prusa_mk4s") else 27 if "bed" in positions else -29,
                         "el": 38 if has_forks else 32 if low_profile else 18})
        bpy.context.scene.render.filepath = str(target)
        bpy.ops.render.render(write_still=True)
        print(f'{{"type": "progress", "id": "{machine_id}", "shapes": {count}}}', flush=True)


main()
