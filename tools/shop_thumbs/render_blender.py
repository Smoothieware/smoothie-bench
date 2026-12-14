"""Renders shop thumbnails with Blender (Cycles, CPU). Run: blender -b -P render_blender.py -- ENTRIES.json OUT_DIR SHARD SHARDS

Each entry is built from the same shape vocabulary as ui/src/three/workshop/item_visual.ts, with bevels, metal and
plastic materials, a studio floor and soft lights. The model is scaled so its longest side is 1 unit, so a 3 mm cutter
and a 2 m table fill the frame alike.
"""
import json
import math
import sys
from pathlib import Path

import bpy
from mathutils import Vector

W, H, SAMPLES = 480, 330, 48


def rgb(hex_colour):
    h = hex_colour.lstrip("#")
    lin = lambda c: ((c / 255 + 0.055) / 1.055) ** 2.4 if c / 255 > 0.04045 else c / 255 / 12.92
    return (lin(int(h[0:2], 16)), lin(int(h[2:4], 16)), lin(int(h[4:6], 16)), 1)


def material(name, colour, rough, metal=0.0):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = colour
    bsdf.inputs["Roughness"].default_value = rough
    bsdf.inputs["Metallic"].default_value = metal
    return mat


def finish(obj, mat, bevel=0.0, smooth=True):
    obj.data.materials.append(mat)
    if smooth:
        bpy.ops.object.shade_smooth()
    if bevel > 0:
        mod = obj.modifiers.new("bevel", "BEVEL")
        mod.width = bevel
        mod.segments = 3
        mod.limit_method = "ANGLE"
    return obj


def box(size, loc, mat, bevel_frac=0.04):
    bpy.ops.mesh.primitive_cube_add(size=1, location=loc)
    o = bpy.context.object
    o.scale = size
    bpy.ops.object.transform_apply(scale=True)
    return finish(o, mat, min(size) * bevel_frac, smooth=False)


def cyl(r, depth, loc, mat, axis="Z", verts=48, bevel_frac=0.04):
    bpy.ops.mesh.primitive_cylinder_add(radius=r, depth=depth, vertices=verts, location=loc)
    o = bpy.context.object
    if axis == "X":
        o.rotation_euler = (0, math.pi / 2, 0)
    elif axis == "Y":
        o.rotation_euler = (math.pi / 2, 0, 0)
    return finish(o, mat, min(r, depth / 2) * bevel_frac * 2)


def build(e):
    """Z is up; the box is w (x), d (y), h (z) in metres."""
    w, d, h = (v / 1000 for v in e["size_mm"])
    main = material("main", rgb(e["color"]), 0.38, 0.15)
    metal = material("metal", rgb(e["color"]), 0.22, 0.85)
    accent = material("accent", rgb(e["accent"]), 0.35, 0.2)
    dark = material("dark", (0.02, 0.022, 0.026, 1), 0.5)
    shape = e["shape"]
    z0 = h / 2
    if shape == "cylinder":
        r = min(w, d) / 2
        cyl(r, h, (0, 0, z0), metal if e["kind"] in ("stock", "tool") else main)
        if e["kind"] in ("tool", "accessory", "consumable") and h > r * 3:
            cyl(r * 1.02, h * 0.25, (0, 0, h * 0.88), accent)
    elif shape == "tube":
        r = min(w, d) / 2
        bore = min(r * 0.9, (e.get("bore_mm") or 0) / 2000)
        cyl(r, h, (0, 0, z0), metal)
        cyl(bore, h * 1.02, (0, 0, z0), dark, bevel_frac=0)
    elif shape == "rod":
        r = min(d, h) / 2
        cyl(r, w, (0, 0, h / 2), metal, axis="X")
    elif shape == "sheet":
        box((w, d, h * 0.8), (0, 0, h * 0.4), main)
        box((w * 0.99, d * 0.99, h * 0.22), (0, 0, h * 0.9), accent, 0.1)
    elif shape == "cone":
        bpy.ops.mesh.primitive_cone_add(radius1=min(w, d) / 2, radius2=0, depth=h, vertices=48, location=(0, 0, z0))
        finish(bpy.context.object, metal)
    elif shape == "sphere":
        bpy.ops.mesh.primitive_uv_sphere_add(radius=min(w, d, h) / 2, location=(0, 0, z0), segments=48, ring_count=24)
        finish(bpy.context.object, main)
    elif shape == "laptop":
        base_h = max(h * 0.12, 0.012)
        box((w, d, base_h), (0, 0, base_h / 2), main, 0.1)
        folding = h < d / 2
        tall = d - 0.012 if folding else h - base_h - 0.011
        # shown opened a little so the screen is visible; the lid hinges on the back edge
        t = math.radians(18)
        pivot = Vector((0, d / 2 - 0.005, base_h))
        up = Vector((0, math.sin(t), math.cos(t)))
        normal = Vector((0, -math.cos(t), math.sin(t)))
        for size_y, offset, mat_ in ((0.01, 0.0, dark), (0.004, -0.007, accent)):
            width = w if mat_ is dark else w * 0.9
            length = tall if mat_ is dark else tall - 0.02
            o = box((width, size_y, length), (0, 0, 0), mat_, 0.1)
            o.rotation_euler = (-t, 0, 0)
            o.location = pivot + up * (tall / 2) + normal * offset
    elif shape == "machine" and "delta" in e["id"]:
        base_h = h * 0.06
        cyl(min(w, d) * 0.45, base_h, (0, 0, base_h / 2), dark, bevel_frac=0.1)
        cyl(min(w, d) * 0.3, h * 0.02, (0, 0, base_h + h * 0.01), accent)
        rr = min(w, d) * 0.42
        for k in range(3):
            a = math.radians(90 + k * 120)
            cyl(min(w, d) * 0.025, h * 0.9, (rr * math.cos(a), rr * math.sin(a), h * 0.5), main)
            box((min(w, d) * 0.08, min(w, d) * 0.08, h * 0.05), (rr * math.cos(a), rr * math.sin(a), h * 0.95), dark)
        cyl(min(w, d) * 0.08, h * 0.04, (0, 0, h * 0.45), accent)
        cyl(min(w, d) * 0.015, h * 0.12, (0, 0, h * 0.39), metal)
    elif shape == "machine" and "scara" in e["id"]:
        base_h = h * 0.15
        box((w, d, base_h), (0, 0, base_h / 2), dark, 0.05)
        cyl(min(w, d) * 0.1, h * 0.5, (-w * 0.25, 0, base_h + h * 0.25), main)
        box((w * 0.5, min(w, d) * 0.12, h * 0.1), (0, 0, base_h + h * 0.5), main, 0.2)
        box((w * 0.4, min(w, d) * 0.1, h * 0.09), (w * 0.2, d * 0.12, base_h + h * 0.62), accent, 0.2)
        cyl(min(w, d) * 0.02, h * 0.35, (w * 0.4, d * 0.12, base_h + h * 0.45), metal)
        box((w * 0.5, d * 0.5, h * 0.03), (w * 0.15, d * 0.1, base_h + h * 0.015), accent, 0.1)
    elif shape == "machine":
        base_h = h * 0.12
        box((w, d, base_h), (0, 0, base_h / 2), dark, 0.05)
        box((w * 0.7, d * 0.7, h * 0.05), (0, 0, base_h + h * 0.025), accent, 0.08)
        post = min(w, d) * 0.06
        for sx in (-1, 1):
            box((post, post, h * 0.8), (sx * (w / 2 - post), -d / 2 + post, base_h + h * 0.4), main, 0.08)
        box((w - post * 2, post, post), (0, -d / 2 + post, h - post), main, 0.1)
        box((post * 1.6, post * 1.6, h * 0.22), (0, -d / 2 + post * 2, h - post * 3.4), accent, 0.1)
        cyl(post * 0.25, h * 0.2, (0, -d / 2 + post * 2, h * 0.6), metal)
    elif shape == "spool":
        r = min(w, h) / 2
        for sy in (-1, 1):
            cyl(r, d * 0.08, (0, sy * d * 0.46, h / 2), main, axis="Y")
        cyl(r * 0.55, d * 0.84, (0, 0, h / 2), accent, axis="Y")
        cyl(r * 0.22, d * 0.9, (0, 0, h / 2), dark, axis="Y", bevel_frac=0)
    elif shape == "vise":
        box((w, d, h * 0.5), (0, 0, h * 0.25), main, 0.05)
        box((w * 0.12, d, h * 0.5), (-w * 0.12, 0, h * 0.75), accent)
        box((w * 0.12, d, h * 0.5), (w * 0.12, 0, h * 0.75), accent)
        cyl(d * 0.08, w * 0.4, (w * 0.3, 0, h * 0.4), dark, axis="X")
    elif shape == "pendant":
        box((w, d, h), (0, 0, h / 2), main, 0.1)
        box((w * 0.8, 0.004, h * 0.22), (0, -d / 2 - 0.002, h * 0.8), accent, 0.1)
        cyl(min(w, h) * 0.3, d * 0.4, (0, -d * 0.3, h * 0.35), dark, axis="Y")
    elif shape == "parcel":
        box((w, d, h), (0, 0, h / 2), material("card", (0.55, 0.38, 0.2, 1), 0.85), 0.03)
        box((w * 0.12, d * 1.01, h * 1.01), (0, 0, h / 2), accent, 0.0)
    elif shape == "handle":
        grip = min(h, d) * 0.9
        box((w * 0.6, grip, grip), (-w * 0.2, 0, grip / 2), main, 0.2)
        box((w * 0.4, grip * 0.35, grip * 0.35), (w * 0.3, 0, grip / 2), metal, 0.1)
    else:
        box((w, d, h), (0, 0, z0), main, 0.04)


def scene_setup():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    sc.cycles.device = "CPU"
    sc.cycles.samples = SAMPLES
    sc.cycles.use_denoising = True
    sc.render.resolution_x, sc.render.resolution_y = W, H
    sc.render.film_transparent = False
    sc.view_settings.view_transform = "AgX"
    world = bpy.data.worlds.new("w")
    world.use_nodes = True
    bg = world.node_tree.nodes["Background"]
    bg.inputs["Color"].default_value = (0.6, 0.65, 0.75, 1)
    bg.inputs["Strength"].default_value = 0.5
    sc.world = world


def frame_and_light():
    sc = bpy.context.scene
    objs = [o for o in sc.objects if o.type == "MESH"]
    lo = Vector((1e9,) * 3)
    hi = Vector((-1e9,) * 3)
    for o in objs:
        for corner in o.bound_box:
            p = o.matrix_world @ Vector(corner)
            lo = Vector(map(min, lo, p))
            hi = Vector(map(max, hi, p))
    size = max(hi - lo)
    scale = 1 / size
    # scale every object about the origin, then drop the model onto the floor at z = 0
    for o in objs:
        o.location *= scale
        o.scale *= scale
    bpy.context.view_layer.update()
    centre = (lo + hi) / 2 * scale
    for o in objs:
        o.location.x -= centre.x
        o.location.y -= centre.y
        o.location.z -= lo.z * scale
    bpy.context.view_layer.update()
    # floor
    bpy.ops.mesh.primitive_plane_add(size=40, location=(0, 0, -0.0005))
    floor = bpy.context.object
    floor.data.materials.append(material("floor", (0.35, 0.37, 0.4, 1), 0.7))
    # camera: three-quarter view, from the front-left and above
    ext = (hi - lo) * scale
    target = Vector((0, 0, ext.z * 0.45))
    reach = max(ext.x, ext.y, ext.z) * 0.5 + math.hypot(ext.x, ext.y) * 0.25
    dist = 2.7 + reach * 1.5
    cam_data = bpy.data.cameras.new("cam")
    cam_data.lens = 70
    cam = bpy.data.objects.new("cam", cam_data)
    sc.collection.objects.link(cam)
    az, el = math.radians(-38), math.radians(24)
    cam.location = target + Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * dist
    look = target - cam.location
    cam.rotation_euler = look.to_track_quat("-Z", "Y").to_euler()
    sc.camera = cam
    for name, loc, energy, sz in (("key", (-2.5, -3, 4), 220, 3), ("fill", (4, -2, 2), 60, 4), ("rim", (1, 4, 3), 110, 2)):
        ld = bpy.data.lights.new(name, "AREA")
        ld.energy = energy
        ld.size = sz
        lo_ = bpy.data.objects.new(name, ld)
        lo_.location = loc
        lo_.rotation_euler = (target - Vector(loc)).to_track_quat("-Z", "Y").to_euler()
        sc.collection.objects.link(lo_)


def main():
    entries_path, out_dir, shard, shards = sys.argv[sys.argv.index("--") + 1:][:4]
    entries = json.loads(Path(entries_path).read_text())
    entries = [e for e in entries if e["for_sale"]][int(shard)::int(shards)]
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    for e in entries:
        target = out / f"{e['id']}.png"
        if target.exists():
            continue
        scene_setup()
        build(e)
        frame_and_light()
        bpy.context.scene.render.filepath = str(target)
        bpy.ops.render.render(write_still=True)
        print(json.dumps({"type": "progress", "id": e["id"]}), flush=True)


main()
