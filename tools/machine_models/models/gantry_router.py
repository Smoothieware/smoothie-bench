"""Parametric moving-gantry CNC router shared by the named routers: a table with a spoilboard, two side rails, a gantry on
ball screws or rack drives, an X carriage and a Z slide with a router or spindle and a dust shoe. As in the generic 1300
router the tool tip is at (0, 0, -40) with Z at 0, the table top is `zt` below the tip, the gantry travels towards -Y over a
fixed table that spans part y -deep..0. `rotate=True` turns the whole machine a quarter turn for routers whose gantry travels
along the long axis: the table then spans x 0..long, y -across..0 and Y runs along the beam."""
import math
from dataclasses import dataclass

import parts as p
from models import mill_frame as m
from models.common import merge, prismatic


@dataclass
class Router:
    wide: float  # beam length across the table (base X)
    deep: float  # gantry travel (base Y)
    zt: float
    drop: float = 330.0  # table top to floor
    body: tuple = (0.05, 0.055, 0.065)
    accent: tuple = (0.03, 0.12, 0.50)
    tool_r: float = 40.0
    tool_h: float = 170.0
    shoe: float = 62.0
    spoil: tuple = p.MDF
    heavy: bool = False  # steel box frame on legs instead of side beams
    rotate: bool = False
    round_rails: bool = False
    hybrid_table: bool = False

    @property
    def table_z(self) -> float:
        return m.TIP_Z - self.zt


def table(r: Router) -> list:
    w, d, tz = r.wide, r.deep, r.table_z
    out = p.box((w + 40, d + 40, 22), (w / 2, -d / 2, tz - 11), r.spoil)
    if r.hybrid_table:
        for i in range(1, 6):
            x = i*w/6
            out += p.box((18, d+40, 1), (x, -d/2, tz-0.4), p.ALU)
            out += p.box((7, d+40, 1), (x, -d/2, tz-0.3), p.BLACK)
    cols, rows = min(max(int(w // 110), 3), 10), min(max(int(d // 110), 3), 12)
    for i in range(cols):
        for j in range(rows):
            out += p.cyl(4, 0.4, (60 + i * (w - 120) / max(cols - 1, 1), -d + 65 + j * (d - 130) / max(rows - 1, 1), tz + 0.2), p.BLACK)
    for i in range(int(w // 100) + 1):
        out += p.extrusion("y", d + 40, (i * w / int(w // 100 or 1), -d / 2, tz - 40), section=(80, 36), color=p.ALU)
    return out


def base(r: Router) -> list:
    w, d, tz = r.wide, r.deep, r.table_z
    out = []
    y0, y1 = -d - 130, 130.0
    floor = tz - max(120, r.drop)
    xs = (-95, w + 95)
    for x in xs:
        side = -1 if x < 0 else 1
        out += p.box((60, y1 - y0, 90), (x, (y0 + y1) / 2, tz - 75), r.body)
        out += p.rail("y", y1 - y0 - 40, (x, (y0 + y1) / 2, tz - 24), face="z", width=25)
        drive = x + side*45
        if r.heavy:
            out += p.box((24, y1-y0, 24), (drive, -d/2, tz-70), p.STEEL)
        else:
            out += p.lead_screw("y", y1-y0-32, (drive, -d/2, tz-70), radius=8, tag="turn:joint_y:36")
            out += p.motor((drive, y1+4, tz-70), shaft="y", direction=-1, size=56, length=80, pulley=False)
        for y in (y0 + 40, (y0 + y1) / 2, y1 - 40):
            leg = 110 if r.heavy else 70
            if r.drop > 120:
                out += p.box((leg, leg, tz - 120 - floor), (x, y, (tz - 120 + floor) / 2), r.body)
            out += p.foot((x, y, floor - 8))
        out += p.switch((x, y1 - 30, tz - 8), axis="y")
    for y in (y0 + 40, (y0 + y1) / 2, y1 - 40):
        out += p.box((w + 190, 50, 60), (w / 2, y, tz - 90), r.body)
    if r.heavy:
        out += p.box((w + 190, y1 - y0, 12), (w / 2, (y0 + y1) / 2, tz - 150), r.body)
    if r.heavy:
        for x in xs:
            out += p.box((75, d+180, 90), (x, -d/2, floor+150), r.accent)
    if not r.rotate:
        out += m.wall_electronics(w+340, w+600, y1+220, floor, max(900.0, tz-floor+250))
    return out


def gantry(r: Router) -> list:
    w, tz = r.wide, r.table_z
    out = m.columns(-95, w + 95, 62, tz - 24, 250, color=r.accent)
    if r.round_rails:
        for z in (102, 198):
            out += p.cyl(25, w+206, (w/2, 88, z), p.STEEL, axis="x")
            out += p.cyl(20, w+208, (w/2, 88, z), p.BLACK, axis="x")
        out += p.lead_screw("x", w+190, (w/2, 86, 150), radius=8, tag="turn:joint_x:36")
        out += p.motor((w+104, 86, 150), shaft="x", direction=-1, size=56, length=60, pulley=False)
    elif r.heavy:
        out += p.box((w+190, 64, 130), (w/2, 98, 150), r.body)
        for z in (98, 202):
            out += p.rail("x", w+190, (w/2, 64, z), face="y", width=20)
        out += p.box((w+190, 20, 18), (w/2, 62, 150), p.STEEL)
    else:
        out += m.beam(-95, w+95, 74, 150, height=130)
    for x in (-95, w + 95):
        side = -1 if x < 0 else 1
        if r.heavy:
            out += p.motor((x+side*45, 80, tz+6), shaft="z", direction=-1, size=72, length=86, pulley=False)
        out += p.rail_carriage("y", (x, 40, tz - 12), width=48, length=70) + p.rail_carriage("y", (x, 88, tz - 12), width=48, length=70)
        out += p.box((50, 60, 60), (x + side * 45, 90, tz - 62), p.ALU)
    out += p.box((w + 150, 20, 80), (w / 2, 128, 150), r.accent)
    return out


def tool(r: Router) -> list:
    out = p.spindle((0, 0, m.TIP_Z), body_radius=r.tool_r, body_height=r.tool_h) + p.dust_shoe((0, 0, m.TIP_Z + 4), radius=r.shoe)
    out += p.cyl(5, 90, (-r.tool_r + 14, 0, r.tool_h + 80), r.accent) + p.cyl(7, 20, (-r.tool_r + 14, 0, r.tool_h + 38), p.BRASS)
    return out


def rotated(visuals: list, width: float) -> list:
    """Quarter turn of a visual list: base (x, y) becomes (-y, x - width); sizes and axes follow."""
    try:
        return turned(visuals, width)
    except ValueError:  # a part with a rotation the shortcuts below do not know: turn everything rigidly instead
        return m.rigid(visuals, (0, 0, 90), (0, -width, 0))


def turned(visuals: list, width: float) -> list:
    out = []
    for v in visuals:
        shape, off = v["shape"], dict(v["offset"])
        x, y, z = off["translation"]
        off["translation"] = [round(-y, 3), round(x - width, 3), z]
        rot = off.get("rotation_euler_deg", [0, 0, 0])
        if "box" in shape:
            a, b, c = shape["box"]["size"]
            a_, b_, c_ = rot
            shape = {"box": {"size": [b, a, c]}}
            if b_ == 0 and c_ == 0:
                rot = [0, a_, 0]  # a tilt about x becomes one about y
            elif a_ == 0 and c_ == 0:
                rot = [-b_, 0, 0]
            elif a_ == 0 and b_ == 0:
                rot = [0, 0, c_]
            else:
                raise ValueError(f"cannot turn a box with rotation {rot}")
        elif "cylinder" in shape:
            if rot == [0, 90, 0]:
                rot = [-90, 0, 0]
            elif rot == [-90, 0, 0]:
                rot = [0, 90, 0]
            elif rot != [0, 0, 0]:
                raise ValueError(f"cannot turn a cylinder with rotation {rot}")
        elif "sphere" not in shape:
            raise ValueError(f"cannot turn shape {shape}")
        if any(rot):
            off["rotation_euler_deg"] = rot
        else:
            off.pop("rotation_euler_deg", None)
        out.append({**v, "shape": shape, "offset": off})
    return out


def build(definition: dict, r: Router) -> dict:
    visuals = {"frame": base(r), "y_carriage": table(r), "y_gantry": gantry(r), "x_gantry": m.x_carriage(74, 150),
               "z_slide": m.z_slide(tool(r), width=120, accent=r.accent)}
    joints = [
        {"joint_id": "joint_table", "parent_link": "frame", "kind": "fixed", "axis_in_parent": [0.0, 0.0, 1.0]},
        prismatic("joint_z", "x_gantry", (0, 0, 1), {"axis": {"axis": "z"}}, (-r.zt, 0.0)),
    ]
    if not r.rotate:
        joints += [prismatic("joint_y", "frame", (0, -1, 0), {"axis": {"axis": "y"}}, (0.0, r.deep)),
                   prismatic("joint_x", "y_gantry", (1, 0, 0), {"axis": {"axis": "x"}}, (0.0, r.wide))]
        return merge(definition, visuals, links=[("y_carriage", "joint_table"), ("y_gantry", "joint_y")], joints=joints)
    # Quarter turn: the gantry (`y_gantry`, parent joint_x) runs along x, its carriage (`x_gantry`, parent joint_y) across.
    # Translate the gantry origin once. Child geometry and tool mounts
    # must share the same local origin, including the simulation cutter.
    visuals = {k: rotated(v, r.wide if k in ("frame", "y_carriage") else 0) for k, v in visuals.items()}
    visuals["frame"] += m.wall_electronics(r.deep+340, r.deep+600, 360, r.table_z-r.drop, r.drop+360)
    joints = [
        {"joint_id": "joint_table", "parent_link": "frame", "kind": "fixed", "axis_in_parent": [0.0, 0.0, 1.0]},
        prismatic("joint_z", "x_gantry", (0, 0, 1), {"axis": {"axis": "z"}}, (-r.zt, 0.0)),
        prismatic("joint_x", "frame", (1, 0, 0), {"axis": {"axis": "x"}}, (0.0, r.deep)),
        prismatic("joint_y", "y_gantry", (0, 1, 0), {"axis": {"axis": "y"}}, (0.0, r.wide)),
    ]
    tree = merge(definition, visuals, links=[("y_carriage", "joint_table"), ("y_gantry", "joint_x"), ("x_gantry", "joint_y")], joints=joints)
    beam = next(link for link in tree["links"] if link["link_id"] == "y_gantry")
    beam["origin"] = {"translation":[0.0, -r.wide, 0.0]}
    return tree


def spec_edits(r: Router, rpm: float, watts: float, camera: tuple, long_x: bool = False) -> list:
    """Edits of the router_1300 text; the axes are set by the spec itself."""
    mount_y = -r.wide if r.rotate else 0.0
    size = (r.deep, r.wide) if r.rotate else (r.wide, r.deep)
    return [
        ("rpm_at_full_duty = 24000.0", f"rpm_at_full_duty = {rpm}"),
        ("max_rpm = 24000.0", f"max_rpm = {rpm}"),
        ("min_rpm = 1200.0", "min_rpm = 1000.0"),
        ("power_watts = 2200.0", f"power_watts = {watts}"),
        ("footprint = { box = { size = [1250.0, 850.0, 20.0] } }", f"footprint = {{ box = {{ size = [{size[0]}, {size[1]}, 20.0] }} }}"),
        ("mount_offset = { translation = [0.0, 0.0, -120.0] }", f"mount_offset = {{ translation = [0.0, {mount_y}, {r.table_z}] }}"),
        ("{ workpiece_mount = { mount_id = \"table_mount\", offset = { translation = [0.0, 0.0, -120.0] } } }",
         f"{{ workpiece_mount = {{ mount_id = \"table_mount\", offset = {{ translation = [0.0, {mount_y}, {r.table_z}] }} }} }}"),
        ("offset = { translation = [650.0, -1400.0, 900.0], rotation_euler_deg = [60.0, 0.0, 0.0] }",
         f"offset = {{ translation = [{camera[0]}, {camera[1]}, {camera[2]}], rotation_euler_deg = [60.0, 0.0, 0.0] }}"),
    ]
