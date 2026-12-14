"""Open-frame bed-slinger printer: the heated bed runs in Y on the base, the X gantry climbs two uprights on twin screws."""
import parts as p
import panel
from models.common import merge, prismatic

WIDE = DEEP = 220.0
ACCENT = p.ORANGE


def bed() -> list:
    out = p.box((WIDE + 8, DEEP + 8, 3), (WIDE / 2, DEEP / 2, -1.5), p.PEI)
    out += p.box((WIDE + 4, DEEP + 4, 2), (WIDE / 2, DEEP / 2, -4), (0.8, 0.12, 0.01), tag="glow:bed_heater")
    out += p.box((WIDE + 14, DEEP + 14, 4), (WIDE / 2, DEEP / 2, -7), p.ALU)
    out += p.screws([(x, y, -4.5) for x in (4, WIDE - 4) for y in (4, DEEP - 4)])
    for x in (10, WIDE - 10):
        for y in (10, DEEP - 10):
            out += p.cyl(8, 12, (x, y, -15), p.BRASS)
    out += p.box((170, 170, 6), (WIDE / 2, DEEP / 2, -24), p.CHARCOAL)
    return out


def frame() -> list:
    y0, y1 = -DEEP - 20, DEEP + 20
    out = []
    for x in (60, 160):
        out += p.extrusion("y", y1 - y0, (x, (y0 + y1) / 2 + DEEP / 2 - 20, -62), section=(20, 40))
        out += p.rail("y", y1 - y0 - 20, (x, (y0 + y1) / 2 + DEEP / 2 - 20, -40), width=12)
    mid = DEEP / 2 - 20
    for y in (y0 + mid + 10, y1 + mid - 10):
        out += p.extrusion("x", 360, (WIDE / 2, y, -92), section=(20, 40))
        for x in (-60, WIDE + 60):
            out += p.foot((x, y, -120))
    out += p.motor((WIDE / 2, y1 + mid - 20, -52), shaft="y", direction=-1, size=42, length=34)
    out += p.belt([(WIDE / 2, y0 + mid + 20, -48), (WIDE / 2, y1 + mid - 30, -48)], plane="y")
    for x in (-50, WIDE + 50):
        out += p.extrusion("z", 400, (x, 55, 108), section=(20, 40))
        out += p.lead_screw("z", 330, (x, 32, 105), radius=4, tag="turn:joint_z:45")
        out += p.motor((x, 32, -80), shaft="z", direction=1, size=42, length=34, pulley=False) + p.coupler("z", (x, 32, -62))
    out += p.extrusion("x", WIDE + 120, (WIDE / 2, 55, 318), section=(20, 40))
    out += p.spool((WIDE / 2, 55, 425), axis="x", radius=90, width=62, color=p.ORANGE, tag="spin:extruder")
    out += p.cyl(5, 90, (WIDE / 2, 55, 425), p.STEEL, axis="x") + p.box((8, 20, 100), (WIDE / 2 - 48, 55, 375), p.CHARCOAL)
    out += p.box((90, 170, 55), (WIDE + 130, 40, -80), p.CHARCOAL) + p.smoothieboard((WIDE + 130, 40, -48))
    out += p.psu((-120, 60, -80), size=(110, 200, 50))
    out += p.estop((WIDE + 130, -76, -100))
    # Control panel on the front cross member of the base, below the bed's reach, left of the stop button.
    out += panel.control_panel((110, -156, -92), 340, 56, ["BED", "LIGHT", "FAN", "PAUSE"])
    return out


def gantry() -> list:
    out = p.extrusion("x", WIDE + 130, (WIDE / 2, 34, 62), section=(20, 40))
    out += p.rail("x", WIDE + 90, (WIDE / 2, 21, 62), face="y", width=12)
    for x in (-50, WIDE + 50):
        out += p.box((46, 40, 60), (x, 38, 62), ACCENT) + p.screws([(x, 17.5, z) for z in (42, 82)], axis="y")
    out += p.motor((-62, 18, 62), shaft="y", direction=-1, size=42, length=34)
    out += p.belt([(-50, 14, 62), (WIDE + 60, 14, 62)], plane="z")
    return out


def head() -> list:
    out = p.hotend((0, -8, 0))
    out += p.box((48, 14, 56), (0, 12, 62), ACCENT) + p.box((40, 28, 36), (0, -8, 78), p.BLACK)
    out += p.motor((0, -36, 78), shaft="y", direction=1, size=36, length=22, pulley=False)
    out += p.cyl(2, 70, (0, -6, 130), p.WHITE) + p.fan((26, -8, 30), axis="x", size=30, tag="spin:part_fan")
    return out


def build(definition: dict) -> dict:
    joints = [
        prismatic("joint_y", "frame", (0, -1, 0), {"solver_output": {"joint": "y"}}, (0.0, DEEP)),
        prismatic("joint_z", "frame", (0, 0, 1), {"solver_output": {"joint": "z"}}, (0.0, 250.0)),
        prismatic("joint_x", "y_carriage", (1, 0, 0), {"solver_output": {"joint": "x"}}, (0.0, WIDE)),
    ]
    links = [("bed", "joint_y"), ("y_carriage", "joint_z")]
    return merge(definition, {"frame": frame(), "bed": bed(), "y_carriage": gantry(), "printhead": head()}, links=links, joints=joints)
