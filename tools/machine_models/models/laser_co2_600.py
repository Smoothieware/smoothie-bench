"""Enclosed CO2 laser: steel cabinet with a smoked lid, glass tube at the back, three mirrors, honeycomb bed."""
import parts as p
import panel
import panel
from models.common import merge

WIDE, DEEP = 600.0, 400.0
CASE = (0.75, 0.76, 0.78)


def cabinet(z_max: float) -> list:
    x0, x1, y0, y1 = -110.0, WIDE + 110, -80.0, DEEP + 150
    cx, cy, w, d = (x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0
    # Deep enough for the bed at full Z travel above the electronics on the floor.
    floor = -(z_max + 100.0)
    wall = 10.0 - floor
    out = p.box((w, d, 8), (cx, cy, floor), p.CHARCOAL)
    for x in (x0, x1):
        out += p.box((8, d, wall), (x, cy, floor + wall / 2), CASE)
    front = -130.0 - floor
    out += p.box((w, 8, wall), (cx, y1, floor + wall / 2), CASE) + p.box((w, 8, front), (cx, y0, floor + front / 2), CASE)
    # Bed lift: two lead screws from the floor, the bed rides on their nuts.
    for x in (30, WIDE - 30):
        length = -36.0 - (floor + 4)
        out += p.lead_screw("z", length, (x, DEEP / 2, floor + 4 + length / 2), radius=6, tag="turn:joint_z:45")
        out += p.motor((x, DEEP / 2, floor + 34), shaft="z", direction=1, size=42, length=30, pulley=False)
    out += p.panel((w, 3, 150), (cx, y0, -45), (0.4, 0.5, 0.55, 0.18))
    out += p.panel((w, d - 130, 3), (cx, cy - 65, 105), (0.9, 0.45, 0.02, 0.2))
    out += p.box((w, 130, 8), (cx, y1 - 65, 108), CASE) + p.box((180, 12, 14), (cx, y0 + 8, 108), p.ALU)
    for x in (x0 + 25, x1 - 25):
        for y in (y0 + 25, y1 - 25):
            out += p.cyl(24, 40, (x, y, floor - 22), p.BLACK)
    # The tube with its water hoses, and the first two mirrors of the beam path.
    ty = DEEP + 105
    out += p.cyl(28, w - 150, (cx + 20, ty, 55), (0.55, 0.75, 0.85, 0.35), axis="x")
    out += p.cyl(9, w - 180, (cx + 20, ty, 55), (0.75, 0.35, 0.9), axis="x", tag="glow:laser")
    for x in (x0 + 110, x1 - 80):
        out += p.box((18, 70, 70), (x, ty, 40), p.ALU_DARK) + p.cyl(4, 90, (x, ty + 30, -5), (0.1, 0.35, 0.8))
    out += p.box((30, 30, 44), (-70, ty, 50), p.BRASS) + p.cyl(11, 3, (-70, ty, 55), p.STEEL, axis="y")
    for x in (-40, WIDE + 40):
        out += p.rail("y", DEEP + 60, (x, DEEP / 2, 14), width=15) + p.box((30, DEEP + 80, 20), (x, DEEP / 2, 0), p.ALU)
    out += p.cyl(55, 90, (cx, y1 + 45, floor + 140), CASE, axis="y") + p.fan((cx, y1 + 92, floor + 140), axis="y", size=90, tag="spin:laser")
    out += p.smoothieboard((x1 - 130, cy - 150, floor + 18)) + p.psu((x1 - 140, cy + 90, floor + 40), size=(150, 100, 55))
    out += p.estop((WIDE + 75, y0 - 18, -110))
    out += p.box((34, 4, 30), (-40, y0 - 5, -200), p.YELLOW)
    # Control panel on the lower front wall, just under the lid window, left of the stop button.
    out += panel.control_panel((260, y0 - 4 - 6, -145 - 55), 520, 110, ["AIR", "EXHAUST", "LIGHT", "LASER"])
    return out


def bed() -> list:
    out = p.box((WIDE + 30, DEEP + 30, 4), (WIDE / 2, DEEP / 2, -20), p.ALU_DARK)
    for i in range(int(WIDE // 24) + 1):
        out += p.box((1.4, DEEP + 10, 15), (i * 24, DEEP / 2, -10), p.STEEL)
    for i in range(int(DEEP // 24) + 1):
        out += p.box((WIDE + 10, 1.4, 15), (WIDE / 2, i * 24, -10), p.ALU)
    for x in (30, WIDE - 30):
        out += p.cyl(13, 16, (x, DEEP / 2, -30), p.BRASS) + p.box((40, 40, 6), (x, DEEP / 2, -24), p.ALU_DARK)
    return out


def gantry() -> list:
    out = p.extrusion("x", WIDE + 90, (WIDE / 2, 34, 42), section=(20, 40), color=p.ALU)
    out += p.rail("x", WIDE + 60, (WIDE / 2, 22, 42), face="y", width=12)
    for x in (-40, WIDE + 40):
        out += p.rail_carriage("y", (x, 34, 20), width=30, length=50)
    out += p.box((32, 32, 40), (-40, 34, 56), p.BRASS) + p.cyl(11, 3, (-24, 34, 58), p.STEEL, axis="x")
    out += p.motor((WIDE + 55, 34, 76), shaft="z", direction=-1, size=42, length=34)
    out += p.belt([(-30, 20, 56), (WIDE + 55, 20, 56)])
    return out


def head() -> list:
    out = p.box((44, 10, 70), (0, 14, 52), p.ALU_DARK) + p.box((30, 30, 30), (0, 0, 66), p.BRASS)
    out += p.cyl(10, 40, (0, 0, 32), p.CHARCOAL) + p.cyl(6, 10, (0, 0, 9), p.BRASS)
    out += p.cyl(1.2, 4, (0, 0, 2), (1.0, 0.1, 0.1, 0.8), tag="glow:laser") + p.cyl(2.5, 34, (14, 0, 30), p.BLUE)
    return out


def build(definition: dict) -> dict:
    return merge(definition, {"frame": cabinet(next(a["max"] for a in definition["axes"] if a["axis_id"] == "z")), "bed": bed(), "y_carriage": gantry(), "printhead": head()})
