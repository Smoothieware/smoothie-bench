"""Renders shop thumbnails from .glb models exported by ui/scripts/export_shop_models.ts (the same builders the room uses).

Run: blender -b -P render_glb.py -- GLB_DIR OUT_DIR SHARD SHARDS [ID_SUBSTRING]
Each model's wrapper node carries extras.pose = {az, el, zoom} (degrees) for flat or tall things that need another view.
"""
import json
import math
import sys
from pathlib import Path

import bpy
from mathutils import Vector

import os
W, H, SAMPLES = 480, 330, int(os.environ.get("THUMB_SAMPLES", "64"))


def scene_setup():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    sc.cycles.device = "CPU"
    sc.cycles.samples = SAMPLES
    sc.cycles.use_denoising = True
    sc.render.resolution_x, sc.render.resolution_y = W, H
    sc.view_settings.view_transform = "AgX"
    world = bpy.data.worlds.new("w")
    world.use_nodes = True
    bg = world.node_tree.nodes["Background"]
    bg.inputs["Color"].default_value = (0.62, 0.67, 0.76, 1)
    bg.inputs["Strength"].default_value = 0.55
    sc.world = world


def bounds(objs):
    lo = Vector((1e9,) * 3)
    hi = Vector((-1e9,) * 3)
    for o in objs:
        for corner in o.bound_box:
            p = o.matrix_world @ Vector(corner)
            lo = Vector(map(min, lo, p))
            hi = Vector(map(max, hi, p))
    return lo, hi


def fix_materials():
    for m in bpy.data.materials:
        if m.use_nodes and "Principled BSDF" in m.node_tree.nodes:
            b = m.node_tree.nodes["Principled BSDF"]
            if b.inputs["Alpha"].default_value < 0.99:
                b.inputs["Roughness"].default_value = 0.05
                b.inputs["Transmission Weight"].default_value = 0.0
                b.inputs["Specular IOR Level"].default_value = 0.2


def frame_and_light(pose):
    sc = bpy.context.scene
    meshes = [o for o in sc.objects if o.type == "MESH"]
    # bevel-free smooth shading keeps the exported normals
    lo, hi = bounds(meshes)
    size = max(hi - lo)
    k = 1 / size
    root = [o for o in sc.objects if o.parent is None]
    for o in root:
        o.scale *= k
        o.location *= k
    bpy.context.view_layer.update()
    lo, hi = bounds(meshes)
    shift = Vector(((lo.x + hi.x) / -2, (lo.y + hi.y) / -2, -lo.z))
    for o in root:
        o.location += shift
    bpy.context.view_layer.update()
    lo, hi = bounds(meshes)
    ext = hi - lo
    bpy.ops.mesh.primitive_plane_add(size=40, location=(0, 0, -0.0005))
    floor = bpy.context.object
    fm = bpy.data.materials.new("floor")
    fm.use_nodes = True
    fm.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.36, 0.38, 0.42, 1)
    fm.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.75
    floor.data.materials.append(fm)
    target = Vector((0, 0, ext.z * 0.5))
    az, el, zoom = math.radians(pose.get("az", -38)), math.radians(pose.get("el", 24)), pose.get("zoom", 1.0)
    slender = ext.z > 2.6 * max(ext.x, ext.y)
    if slender:
        el = max(el, math.radians(26))
    reach = max(ext.x, ext.y, ext.z) * 0.5 + math.hypot(ext.x, ext.y) * 0.25
    dist = (2.7 + reach * 1.5) / zoom
    cam_data = bpy.data.cameras.new("cam")
    cam_data.lens = 70
    cam = bpy.data.objects.new("cam", cam_data)
    sc.collection.objects.link(cam)
    cam.location = target + Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * dist
    cam.rotation_euler = (target - cam.location).to_track_quat("-Z", "Y").to_euler()
    sc.camera = cam
    # a long thin tool would fill only a sliver of the wide frame: roll the camera so it lies diagonally
    if slender:
        cam.rotation_euler.rotate_axis("Z", math.radians(-58))
    # fit: move the camera along its view line until the model's bounds fill ~84% of the frame
    from bpy_extras.object_utils import world_to_camera_view
    direction = (cam.location - target).normalized()
    corners = [Vector((x, y, z)) for x in (lo.x, hi.x) for y in (lo.y, hi.y) for z in (lo.z, hi.z)]
    near, far = 0.2, 40.0
    for _ in range(30):
        mid = (near + far) / 2
        cam.location = target + direction * mid
        bpy.context.view_layer.update()
        pts = [world_to_camera_view(sc, cam, c) for c in corners]
        margin = max(0.045, 0.08 - (zoom - 1) * 0.08)
        fits = all(p.z > 0 and margin <= p.x <= 1-margin and margin <= p.y <= 1-margin for p in pts)
        if fits: far = mid
        else: near = mid
    cam.location = target + direction * far
    for name, loc, energy, sz in (("key", (-2.5, -3, 4), 260, 3), ("fill", (4, -2, 2), 70, 4), ("rim", (1, 4, 3), 130, 2)):
        ld = bpy.data.lights.new(name, "AREA")
        ld.energy = energy
        ld.size = sz
        lo_ = bpy.data.objects.new(name, ld)
        lo_.location = loc
        lo_.rotation_euler = (target - Vector(loc)).to_track_quat("-Z", "Y").to_euler()
        sc.collection.objects.link(lo_)


def main():
    glb_dir, out_dir, shard, shards = sys.argv[sys.argv.index("--") + 1:][:4]
    only = (sys.argv[sys.argv.index("--") + 1:] + [""])[4:5][0]
    files = sorted(p for p in Path(glb_dir).glob("*.glb") if only in p.stem)[int(shard)::int(shards)]
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    for f in files:
        target = out / f"{f.stem}.png"
        if target.exists():
            continue
        scene_setup()
        bpy.ops.import_scene.gltf(filepath=str(f))
        fix_materials()
        pose = {}
        for o in bpy.context.scene.objects:
            if o.name.startswith("visual:") and "pose" in o.keys():
                pose = json.loads(o["pose"]) if isinstance(o["pose"], str) else o["pose"].to_dict()
        frame_and_light(pose)
        bpy.context.scene.render.filepath = str(target)
        bpy.ops.render.render(write_still=True)
        print(json.dumps({"type": "progress", "id": f.stem}), flush=True)


main()
