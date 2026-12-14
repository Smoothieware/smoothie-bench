"""The linear delta frame shared by the delta printer and the delta spindle: three towers with rails, motors, belts and
carriages, triangle rings top and bottom, the effector plate and the electronics under the bed."""
import math

import parts as p
import panel
from models.common import merge, prismatic

TOWER_DEG = (210, 330, 90)
# Effector plate side; the rods meet it on its inradius and the carriages sit that much outside the tower radius.
PLATE_SIDE = 90.0
LIFT = 36.0
TOP = 610.0
BASE = -78.0


def towers(radius: float):
    r = radius + PLATE_SIDE * math.sqrt(3) / 6
    for degrees in TOWER_DEG:
        a = math.radians(degrees)
        yield degrees, (r * math.cos(a), r * math.sin(a)), (math.cos(a), math.sin(a))


def build(definition: dict, accent: tuple, head: list, bed: list, extra: list, panel_buttons: list) -> dict:
    radius = definition["kinematics"]["tower_radius"]
    frame, links, joints, carriages = [], [], [], {}
    corner = []
    for index, (degrees, (x, y), (cx, cy)) in enumerate(towers(radius)):
        out_x, out_y = x + cx * 24, y + cy * 24
        corner.append((out_x, out_y))
        yaw = degrees - 90
        height = TOP - BASE
        frame += p.box((40, 20, height), (out_x, out_y, (TOP + BASE) / 2), p.ALU_DARK, rot=(0, 0, yaw))
        for offset in (-10, 10):
            frame += p.box((5, 0.5, height - 8), (out_x + offset * math.cos(math.radians(yaw)) - cx * 10.2,
                                                    out_y + offset * math.sin(math.radians(yaw)) - cy * 10.2, (TOP + BASE) / 2), p.BLACK, rot=(0, 0, yaw))
        rx, ry = x + cx * 11, y + cy * 11
        frame += p.box((12, 6, height - 80), (rx, ry, (TOP + BASE) / 2 + 20), p.STEEL, rot=(0, 0, yaw))
        # Corner blocks, top pulley, bottom motor and belt.
        for z, tall in ((BASE + 34, 68), (TOP - 18, 36)):
            frame += p.box((62, 40, tall), (out_x, out_y, z), accent, rot=(0, 0, yaw))
        frame += p.idler((x, y, TOP - 44), axis="x" if degrees == 90 else "y", radius=8)
        frame += p.motor((out_x - cx * 30, out_y - cy * 30, BASE + 40), shaft="z", direction=-1, size=42, length=38, pulley=False)
        frame += p.cyl(7, 8, (x, y, BASE + 52), p.STEEL)
        for side in (-5, 5):
            bx, by = x + side * math.cos(math.radians(yaw)), y + side * math.sin(math.radians(yaw))
            frame += p.box((1.6, 6, TOP - BASE - 96), (bx, by, (TOP + BASE) / 2 + 8), p.BLACK, rot=(0, 0, yaw))
        frame += p.switch((rx, ry, TOP - 36), axis="x")
        carriage = f"carriage_{index + 1}"
        joint = f"joint_{carriage}"
        links.append((carriage, joint))
        joints.append(prismatic(joint, "frame", (0, 0, 1), {"delta_carriage": {"tower": index}}))
        body = p.box((44, 14, 40), (x + cx * 4, y + cy * 4, LIFT), accent, rot=(0, 0, yaw))
        body += p.box((30, 16, 28), (x + cx * 9, y + cy * 9, LIFT), p.STEEL, rot=(0, 0, yaw))
        body += p.box((64, 8, 12), (x, y, LIFT), p.BLACK, rot=(0, 0, yaw))
        tx, ty = -math.sin(math.radians(degrees)), math.cos(math.radians(degrees))
        for side in (-1, 1):
            body += p.ball(5, (x + side * tx * PLATE_SIDE * 0.3, y + side * ty * PLATE_SIDE * 0.3, LIFT), p.STEEL)
        body += p.screws([(x - cx * 3 + sx * tx * 14, y - cy * 3 + sx * ty * 14, LIFT + 20.5) for sx in (-1, 1)])
        carriages[carriage] = body
    # Triangle rings joining the towers, top and bottom.
    for (ax, ay), (bx, by) in zip(corner, corner[1:] + corner[:1]):
        mid = ((ax + bx) / 2, (ay + by) / 2)
        length = math.hypot(bx - ax, by - ay) - 40
        yaw = math.degrees(math.atan2(by - ay, bx - ax))
        for z in (BASE + 16, BASE + 56, TOP - 18):
            frame += p.box((length, 20, 20), (mid[0], mid[1], z), p.ALU_DARK, rot=(0, 0, yaw))
            frame += p.box((length - 4, 0.5, 5), (mid[0], mid[1], z + 10.2), p.BLACK, rot=(0, 0, yaw))
    # Electronics under the bed, behind the front ring.
    frame += p.box((190, 150, 3), (0, 0, BASE + 6), p.ALU_DARK)
    frame += p.smoothieboard((0, -5, BASE + 12))
    frame += p.psu((0, 78, BASE + 34), size=(170, 58, 40))
    bed_mount = [(radius * 0.9 * math.cos(math.radians(a)), radius * 0.9 * math.sin(math.radians(a))) for a in (30, 150, 270)]
    for x, y in bed_mount:
        frame += p.box((24, 24, 8), (x, y, -16), accent) + p.cyl(4, 14, (x, y, BASE + 66), p.ALU)
    # Control panel on the front ring between the two front towers, under the bed (the bed edge is at y = -112, z > -14).
    front_y = corner[0][1] - 10 - 6
    frame += panel.control_panel((0, front_y, BASE + 29), 220, 56, panel_buttons)
    for x, y in corner:
        frame += p.foot((x, y, BASE - 7))
    frame += extra
    visuals = {"frame": frame, "bed": bed, "effector": head, **carriages}
    return merge(definition, visuals, links=links, joints=joints)


def effector(accent: tuple) -> list:
    out = p.prism(PLATE_SIDE, 8, (0, 0, LIFT), accent)
    out[0]["material_name"] = f"hinge_spacing:{PLATE_SIDE * 0.6:g}"
    out += p.prism(PLATE_SIDE * 0.62, 9, (0, 0, LIFT), p.BLACK)
    for degrees in TOWER_DEG:
        a = math.radians(degrees)
        r = PLATE_SIDE * math.sqrt(3) / 6
        for side in (-1, 1):
            x = r * math.cos(a) - side * math.sin(a) * PLATE_SIDE * 0.3
            y = r * math.sin(a) + side * math.cos(a) * PLATE_SIDE * 0.3
            out += p.ball(5, (x, y, LIFT), p.STEEL)
            out += p.cyl(2, 9, (x * 0.9, y * 0.9, LIFT), p.BLACK)
    return out
