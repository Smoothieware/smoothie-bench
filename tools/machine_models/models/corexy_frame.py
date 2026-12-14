"""CoreXY motion in an extrusion cube: two motors at the back, crossed belts, X beam on two Y rails. The tool carried
by `printhead` has its tip at (x, y, 0); `bed` moves down by Z from its top at z = 0."""
import parts as p
import panel
from models.common import merge


def build(definition: dict, travel: tuple, head: list, bed: list, extra: list, accent: tuple, depth_below: float = 360.0,
          enclosure: bool = True, panel_buttons: list | None = None) -> dict:
    wide, deep = travel
    x0, x1, y0, y1 = -85.0, wide + 85.0, -75.0, deep + 95.0
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    # At full Z travel the bed carrier (54 mm under the bed top) must stay above the base ring and Z motors, which take
    # the lowest 120 mm of the frame: grow the frame to the template's Z travel.
    z_max = next((a.get("max", 0.0) for a in definition.get("axes", []) if a["axis_id"] == "z"), 0.0)
    top, bottom = 155.0, -max(depth_below, z_max + 180.0)
    frame = []
    for x in (x0, x1):
        for y in (y0, y1):
            frame += p.extrusion("z", top - bottom, (x, y, (top + bottom) / 2))
            frame += p.foot((x, y, bottom - 8))
    for z in (bottom + 10, bottom + 110, top - 10):
        for y in (y0, y1):
            frame += p.extrusion("x", x1 - x0 - 20, (cx, y, z))
        for x in (x0, x1):
            frame += p.extrusion("y", y1 - y0 - 20, (x, cy, z))
    # Y rails on the top side members, motors and idlers at the corners.
    for x in (x0 + 22, x1 - 22):
        frame += p.rail("y", y1 - y0 - 40, (x, cy, top - 22), face="z", width=12)
        frame += p.box((24, y1 - y0 - 40, 8), (x, cy, top - 30), p.ALU)
    for x, side in ((x0 + 8, -1), (x1 - 8, 1)):
        frame += p.motor((x, y1 - 8, top - 2), shaft="z", direction=1, size=42, length=40)
        frame += p.box((52, 52, 6), (x, y1 - 8, top - 3), accent)
        frame += p.idler((x - side * 6, y0 + 6, top + 14), axis="z")
        frame += p.box((40, 30, 8), (x, y0 + 4, top + 2), accent)
    z_belt = top + 14
    for dz, color in ((-4, p.BLACK), (4, (0.06, 0.02, 0.02))):
        frame += p.belt([(x0 + 8, y1 - 8, z_belt + dz), (x0 + 2, y0 + 6, z_belt + dz), (x1 - 2, y0 + 6, z_belt + dz), (x1 - 8, y1 - 8, z_belt + dz)],
                        color=color, closed=False)
        frame += p.belt([(x0 + 8, y1 + 4, z_belt + dz), (x1 - 8, y1 + 4, z_belt + dz)], color=color)
    frame += p.switch((x1 - 40, y1 - 30, top + 4), axis="y")
    # Electronics bay in the base, front panel with display and stop button.
    frame += p.box((x1 - x0 - 10, y1 - y0 - 10, 3), (cx, cy, bottom + 22), p.CHARCOAL)
    frame += p.smoothieboard((cx - 60, cy, bottom + 34))
    frame += p.psu((cx + 100, cy, bottom + 49), size=(95, 190, 45))
    frame += p.fan((x1 + 4, cy, bottom + 60), axis="x", size=60, tag="spin:power")
    if panel_buttons is None:
        frame += p.box((x1 - x0 - 20, 4, 80), (cx, y0 - 11, bottom + 60), p.CHARCOAL)
        frame += p.display((cx - 30, y0 - 15, bottom + 62), size=(92, 6, 50))
    else:
        # Control panel on the front of the base, in front of the lower front member, left of the stop button.
        frame += panel.control_panel(((x0 + 10 + x1 - 80) / 2, y0 - 16, bottom + 66), x1 - x0 - 90, 96, panel_buttons)
    frame += p.estop((x1 - 45, y0 - 24, bottom + 55))
    if enclosure:
        height = top - bottom - 120
        z = bottom + 120 + height / 2
        for x in (x0 - 11, x1 + 11):
            frame += p.panel((3, y1 - y0, height), (x, cy, z))
        frame += p.panel((x1 - x0, 3, height), (cx, y1 + 11, z))
        frame += p.panel((x1 - x0, y1 - y0, 3), (cx, cy, top + 62), (0.35, 0.45, 0.55, 0.1))
        for x in (x0, x1):
            for y in (y0, y1):
                frame += p.extrusion("z", 60, (x, y, top + 30))
        for y in (y0, y1):
            frame += p.extrusion("x", x1 - x0 - 20, (cx, y, top + 55))
    # Z: two screws at the back, two guide rods per side, motors in the base.
    for x in (x0 + 35, x1 - 35):
        z_len = top - bottom - 150
        z_mid = bottom + 125 + z_len / 2
        frame += p.lead_screw("z", z_len, (x, y1 - 22, z_mid), radius=4, tag="turn:joint_z:45")
        frame += p.coupler("z", (x, y1 - 22, bottom + 112))
        frame += p.motor((x, y1 - 22, bottom + 98), shaft="z", direction=1, length=34, pulley=False)
        for offset in (-30, 30):
            frame += p.cyl(5, z_len, (x + offset, y1 - 22, z_mid), p.STEEL)
        frame += p.bearing_block((x, y1 - 22, top - 60))
    # The X beam travels in Y.
    beam = []
    beam += p.extrusion("x", x1 - x0 - 55, (cx, 24, top - 6))
    beam += p.rail("x", x1 - x0 - 75, (cx, 10, top - 6), face="y", width=12)
    for x in (x0 + 22, x1 - 22):
        beam += p.rail_carriage("y", (x, 18, top - 20), face="z")
        beam += p.box((40, 52, 14), (x, 18, top - 3), accent) + p.idler((x, 6, top + 14), axis="z", radius=8) + p.idler((x, 30, top + 14), axis="z", radius=8)
    beam += p.cable_chain([(x0 + 40, 40, top + 10), (cx, 40, top + 10)])
    carriage = p.box((46, 12, top - 40), (0, 2, (top - 40) / 2 + 28), p.ALU)
    carriage += p.box((50, 22, 40), (0, 4, top - 8), accent)
    carriage += p.screws([(sx * 16, -6, z) for sx in (-1, 1) for z in (top - 30, 60)], axis="y")
    visuals = {"frame": frame + extra, "y_carriage": beam, "printhead": carriage + head, "bed": bed}
    return merge(definition, visuals)


def moving_platform(travel: tuple, plate: list, accent: tuple) -> list:
    """The bed carrier below a plate: arms to the Z screws and rods."""
    wide, deep = travel
    out = list(plate)
    for x in (wide * 0.12, wide * 0.88):
        out += p.extrusion("y", deep + 40, (x, deep / 2 + 20, -22))
    out += p.extrusion("x", wide + 150, (wide / 2, deep + 55, -34), section=(20, 40))
    for x in (-50, wide + 50):
        out += p.box((84, 34, 34), (x, deep + 70, -34), accent) + p.cyl(11, 40, (x, deep + 73, -34), p.BRASS)
    return out


def corner_clips(travel: tuple, z: float = 1.0) -> list:
    wide, deep = travel
    out = []
    for x in (6, wide - 6):
        for y in (-2, deep + 2):
            out += p.box((22, 10, 3), (x, y, z), p.BLACK)
    return out
