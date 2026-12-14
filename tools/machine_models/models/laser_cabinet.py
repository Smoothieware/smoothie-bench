"""Parametric enclosed CO2 laser cutter shared by the named laser models: cabinet with a lid and front window, bed lifted by
two screws, honeycomb bed, flying-optics gantry with a laser head, tube, exhaust and electronics. `z = 0` is the bed top
at its highest; the nozzle sits over the front-left corner of the work area at joint zero."""
from dataclasses import dataclass

import parts as p
from models.common import merge


@dataclass
class Laser:
    wide: float
    deep: float
    z_max: float
    margin_x: float = 110.0
    front: float = 80.0
    back: float = 150.0
    drop: float = 100.0  # floor of the cabinet below the lowest bed position
    top: float = 108.0  # lid height above the bed top
    sill: float = -130.0  # top of the solid front wall
    legs: float = 0.0  # stand height under the cabinet
    case: tuple = (0.75, 0.76, 0.78)
    accent: tuple = p.ALU
    window: tuple = (0.9, 0.45, 0.02, 0.2)
    tube_len: float = 0.0  # 0: as wide as the work area
    pass_through: bool = False


def cabinet(c: Laser) -> list:
    x0, x1, y0, y1 = -c.margin_x, c.wide + c.margin_x, -c.front, c.deep + c.back
    cx, cy, w, d = (x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0
    floor = -(c.z_max + c.drop)
    wall = c.top - floor
    out = p.box((w, d, 8), (cx, cy, floor), p.CHARCOAL)
    for x in (x0, x1):
        out += p.box((8, d, wall), (x, cy, floor + wall / 2), c.case)
    front = c.sill - floor
    out += p.box((w, 8, wall), (cx, y1, floor + wall / 2), c.case) + p.box((w, 8, front), (cx, y0, floor + front / 2), c.case)
    for x in (c.wide * 0.05, c.wide * 0.95):
        length = -36.0 - (floor + 4)
        out += p.lead_screw("z", length, (x, c.deep / 2, floor + 4 + length / 2), radius=6, tag="turn:joint_z:45")
        out += p.motor((x, c.deep / 2, floor + 34), shaft="z", direction=1, size=42, length=30, pulley=False)
    glass_h = c.top - 30 - (c.sill + 10)
    out += p.panel((w, 3, glass_h), (cx, y0, c.sill + 10 + glass_h / 2), (0.4, 0.5, 0.55, 0.18))
    out += p.panel((w, d - 130, 3), (cx, cy - 65, c.top - 3), c.window)
    out += p.box((w, 130, 8), (cx, y1 - 65, c.top), c.case) + p.box((min(180, w * 0.3), 12, 14), (cx, y0 + 8, c.top), c.accent)
    if c.pass_through:
        out += p.box((w * 0.6, 6, 18), (cx, y0 - 2, c.sill + 4), p.BLACK)
    # Tube, hoses and mirrors at the back.
    ty = c.deep + c.back * 0.7
    tube = c.tube_len or c.wide * 0.8
    out += p.cyl(28, tube, (cx + 20, ty, 40), (0.55, 0.75, 0.85, 0.35), axis="x")
    out += p.cyl(9, tube - 30, (cx + 20, ty, 40), (0.75, 0.35, 0.9), axis="x", tag="glow:laser")
    for x in (cx + 20 - tube / 2 - 6, cx + 20 + tube / 2 + 6):
        out += p.box((18, 70, 70), (x, ty, 30), p.ALU_DARK) + p.cyl(4, 90, (x, ty + 30, -5), (0.1, 0.35, 0.8))
    out += p.box((30, 30, 44), (x0 + 30, ty, 36), p.BRASS) + p.cyl(11, 3, (x0 + 30, ty, 41), p.STEEL, axis="y")
    for x in (-40, c.wide + 40):
        out += p.rail("y", c.deep + 60, (x, c.deep / 2, 14), width=15) + p.box((30, c.deep + 80, 20), (x, c.deep / 2, 0), p.ALU)
    out += p.cyl(55, 90, (cx, y1 + 45, floor + 90), c.case, axis="y") + p.fan((cx, y1 + 92, floor + 90), axis="y", size=90, tag="spin:laser")
    out += p.smoothieboard((x1 - 130, cy - 40, floor + 18)) + p.psu((x1 - 140, cy + 50, floor + 40), size=(150, 100, 55))
    out += p.display((x1 - 150, y0 - 8, c.sill - 24), size=(110, 8, 66)) + p.estop((x1 - 60, y0 - 18, c.sill - 24))
    out += p.box((34, 4, 30), (x0 + 70, y0 - 5, c.sill - 24), p.YELLOW)
    if c.legs:
        for x in (x0 + 40, x1 - 40):
            for y in (y0 + 40, y1 - 40):
                out += p.box((50, 50, c.legs), (x, y, floor - c.legs / 2), p.CHARCOAL) + p.foot((x, y, floor - c.legs - 8))
        for y in (y0 + 40, y1 - 40):
            out += p.box((w - 80, 30, 30), (cx, y, floor - c.legs * 0.75), p.CHARCOAL)
        out += p.box((w - 60, d - 60, 12), (cx, cy, floor - c.legs * 0.75 - 22), c.accent)
    return out


def bed(c: Laser) -> list:
    out = p.box((c.wide + 30, c.deep + 30, 4), (c.wide / 2, c.deep / 2, -20), p.ALU_DARK)
    for i in range(int(c.wide // 24) + 1):
        out += p.box((1.4, c.deep + 10, 15), (i * 24, c.deep / 2, -10), p.STEEL)
    for i in range(int(c.deep // 24) + 1):
        out += p.box((c.wide + 10, 1.4, 15), (c.wide / 2, i * 24, -10), p.ALU)
    for x in (c.wide * 0.05, c.wide * 0.95):
        out += p.cyl(13, 16, (x, c.deep / 2, -30), p.BRASS) + p.box((40, 40, 6), (x, c.deep / 2, -24), p.ALU_DARK)
    return out


def gantry(c: Laser) -> list:
    out = p.extrusion("x", c.wide + 90, (c.wide / 2, 34, 42), section=(20, 40), color=p.ALU)
    out += p.rail("x", c.wide + 60, (c.wide / 2, 22, 42), face="y", width=12)
    for x in (-40, c.wide + 40):
        out += p.rail_carriage("y", (x, 34, 20), width=30, length=50)
    out += p.box((32, 32, 40), (-40, 34, 56), p.BRASS) + p.cyl(11, 3, (-24, 34, 58), p.STEEL, axis="x")
    out += p.motor((c.wide + 55, 34, 76), shaft="z", direction=-1, size=42, length=34)
    out += p.belt([(-30, 20, 56), (c.wide + 55, 20, 56)])
    return out


def head(c: Laser) -> list:
    out = p.box((44, 10, 70), (0, 14, 52), p.ALU_DARK) + p.box((30, 30, 30), (0, 0, 66), p.BRASS)
    out += p.cyl(10, 40, (0, 0, 32), p.CHARCOAL) + p.cyl(6, 10, (0, 0, 9), p.BRASS)
    out += p.cyl(1.2, 4, (0, 0, 2), (1.0, 0.1, 0.1, 0.8), tag="glow:laser") + p.cyl(2.5, 34, (14, 0, 30), c.accent)
    return out


def build(definition: dict, c: Laser) -> dict:
    return merge(definition, {"frame": cabinet(c), "bed": bed(c), "y_carriage": gantry(c), "printhead": head(c)})


def laser_replacements(c: Laser, watts: float, spot: float = 0.15) -> list:
    return [
        ("max_power_w = 60.0", f"max_power_w = {watts}"),
        ("spot_diameter_mm = 0.15", f"spot_diameter_mm = {spot}"),
        ("footprint = { box = { size = [250.0, 250.0, 6.0] } }", f"footprint = {{ box = {{ size = [{c.wide}, {c.deep}, 6.0] }} }}"),
        ("offset = { translation = [125.0, -350.0, 250.0], rotation_euler_deg = [60.0, 0.0, 0.0] }",
         f"offset = {{ translation = [{c.wide / 2}, {-c.deep * 0.9 - 150}, {c.deep * 0.5 + 200}], rotation_euler_deg = [60.0, 0.0, 0.0] }}"),
    ]
